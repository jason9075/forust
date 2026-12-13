//! Hybrid GI: half-resolution screen-space diffuse transport + M8 world-space canopy voxel GI (ADR 0015).
use crate::{
    frame::{FrameCtx, HDR_FORMAT, Shared, Targets},
    gpu::{Gpu, VEGETATION_FEATURES},
    shaders,
    terrain::TerrainGpu,
};
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

const CANOPY_GI_XY: u32 = 128;
const CANOPY_GI_Z: u32 = 32;
const CANOPY_CELL_XY: f32 = 4.0;
const CANOPY_CELL_Z: f32 = 1.5;
const CANOPY_EXTENT_XY: f32 = CANOPY_GI_XY as f32 * CANOPY_CELL_XY; // 512 m
const CANOPY_EXTENT_Z: f32 = CANOPY_GI_Z as f32 * CANOPY_CELL_Z; // 48 m
const CANOPY_Z_REL_MIN: f32 = -3.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    half_size: [f32; 4],
    trace: [f32; 4],
    contact: [f32; 4],
    misc: [f32; 4],
    jitter: [f32; 4],
    canopy_origin: [f32; 4],
    canopy_z: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CanopyGiParams {
    origin: [f32; 4],
    grid_info: [u32; 4],
    world_info: [f32; 4],
}

/// Shared Pillar-2 GPU tree + `.fvox` buffers exposed by `VegetationFeature` for M8 canopy light propagation.
#[derive(Clone)]
pub(crate) struct CanopyGiSources {
    pub instances: wgpu::Buffer,
    pub assets: wgpu::Buffer,
    pub voxel_info: wgpu::Buffer,
    pub voxel_views: Vec<wgpu::TextureView>,
    pub tiles_per_side: u32,
    pub tree_slot_base: u32,
    pub tree_capacity: u32,
    pub tile_size_m: u32,
}

struct CanopyGiState {
    sources: CanopyGiSources,
    params_buf: wgpu::Buffer,
    gi_view: wgpu::TextureView,
    inject_pipe: wgpu::ComputePipeline,
    propagate_pipe: wgpu::ComputePipeline,
    inject_bg: wgpu::BindGroup,
    propagate_bg: wgpu::BindGroup,
    last_origin: [f32; 2],
    last_sun: [f32; 3],
    last_density: f32,
    warmup_builds: u8,
}

pub(crate) struct Gi {
    compute: [wgpu::ComputePipeline; 3],
    layouts: [wgpu::BindGroupLayout; 4],
    groups: [[wgpu::BindGroup; 2]; 4],
    geo: [wgpu::TextureView; 2],
    accum: [wgpu::TextureView; 2],
    fallback_canopy_view: wgpu::TextureView,
    canopy: Option<CanopyGiState>,
    resolve: wgpu::RenderPipeline,
    params: wgpu::Buffer,
    size: (u32, u32),
    index: usize,
    valid: bool,
    previous_jitter: [f32; 2],
}
impl Gi {
    fn make_fallback_canopy(d: &wgpu::Device, q: &wgpu::Queue) -> wgpu::TextureView {
        let tex = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("gi-canopy-fallback"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        // Rgba16Float (0.0, 0.0, 0.0, 1.0): 1.0 in f16 is 0x3c00.
        let neutral_f16: [u16; 4] = [0, 0, 0, 0x3c00];
        q.write_texture(
            tex.as_image_copy(),
            bytemuck::bytes_of(&neutral_f16),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8),
                rows_per_image: Some(1),
            },
            tex.size(),
        );
        tex.create_view(&Default::default())
    }

    #[allow(clippy::too_many_arguments)]
    fn build_resolve_groups(
        d: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        params: &wgpu::Buffer,
        targets: &Targets,
        geo: &[wgpu::TextureView; 2],
        accum: &[wgpu::TextureView; 2],
        canopy_view: &wgpu::TextureView,
        terrain_height: &wgpu::TextureView,
    ) -> [wgpu::BindGroup; 2] {
        std::array::from_fn(|i| {
            let entries = [
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&targets.depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&targets.normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&targets.albedo_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&geo[i]),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(&accum[i]),
                },
                wgpu::BindGroupEntry {
                    binding: 15,
                    resource: wgpu::BindingResource::TextureView(canopy_view),
                },
                wgpu::BindGroupEntry {
                    binding: 16,
                    resource: wgpu::BindingResource::TextureView(terrain_height),
                },
            ];
            d.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("gi-resolve"),
                layout,
                entries: &entries,
            })
        })
    }

    pub fn new(gpu: &Gpu, shared: &Shared, targets: &Targets, terrain: &TerrainGpu) -> Self {
        let d = &gpu.device;
        let fallback_canopy_view = Self::make_fallback_canopy(d, &gpu.queue);
        let size = (targets.size.0.div_ceil(2), targets.size.1.div_ceil(2));
        let texture = |label| {
            d.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default())
        };
        let geo = [texture("gi-geo-0"), texture("gi-geo-1")];
        let accum = [texture("gi-accum-0"), texture("gi-accum-1")];
        let rad = texture("gi-radiance");
        let trace = texture("gi-trace");
        let params = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("gi-params"),
            contents: bytemuck::bytes_of(&Params::zeroed()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        // Each stage binds only its inputs/outputs, so no texture is simultaneously
        // sampled and written, including the HDR resolve attachment.
        let bindings: [&[u32]; 4] = [
            &[0, 1, 2, 3, 4, 11, 12],
            &[0, 5, 6, 13],
            &[0, 2, 5, 7, 8, 9, 14],
            &[0, 1, 2, 3, 5, 10, 15, 16],
        ];
        let layouts: [wgpu::BindGroupLayout; 4] = std::array::from_fn(|stage| {
            let entries: Vec<_> = bindings[stage]
                .iter()
                .map(|&binding| wgpu::BindGroupLayoutEntry {
                    binding,
                    visibility: wgpu::ShaderStages::COMPUTE | wgpu::ShaderStages::FRAGMENT,
                    ty: match binding {
                        0 => wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        11..=14 => wgpu::BindingType::StorageTexture {
                            access: wgpu::StorageTextureAccess::WriteOnly,
                            format: HDR_FORMAT,
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        15 => wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D3,
                            multisampled: false,
                        },
                        _ => wgpu::BindingType::Texture {
                            sample_type: if binding == 1 {
                                wgpu::TextureSampleType::Depth
                            } else {
                                wgpu::TextureSampleType::Float { filterable: true }
                            },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                    },
                    count: None,
                })
                .collect();
            d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("gi-stage"),
                entries: &entries,
            })
        });
        let pipeline_layouts: [wgpu::PipelineLayout; 4] = std::array::from_fn(|s| {
            d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("gi"),
                bind_group_layouts: &[Some(&shared.frame_layout), Some(&layouts[s])],
                immediate_size: 0,
            })
        });
        let module = shaders::module(d, "gi", &shaders::gi());
        let compute = std::array::from_fn(|s| {
            d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(["gi:prep", "gi:trace", "gi:temporal"][s]),
                layout: Some(&pipeline_layouts[s]),
                module: &module,
                entry_point: Some(["prep", "trace", "temporal"][s]),
                compilation_options: Default::default(),
                cache: None,
            })
        });
        let resolve = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("gi:resolve"),
            layout: Some(&pipeline_layouts[3]),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_fullscreen"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_resolve"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    // dst contains direct light; contact visibility only multiplies
                    // that contribution, while ambient enters independently.
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::SrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent::REPLACE,
                    }),
                    write_mask: wgpu::ColorWrites::RED
                        | wgpu::ColorWrites::GREEN
                        | wgpu::ColorWrites::BLUE,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let groups = std::array::from_fn(|s| {
            if s == 3 {
                return Self::build_resolve_groups(
                    d,
                    &layouts[3],
                    &params,
                    targets,
                    &geo,
                    &accum,
                    &fallback_canopy_view,
                    &terrain.height_view,
                );
            }
            std::array::from_fn(|i| {
                let entries: Vec<_> = bindings[s]
                    .iter()
                    .map(|&binding| wgpu::BindGroupEntry {
                        binding,
                        resource: if binding == 0 {
                            params.as_entire_binding()
                        } else {
                            wgpu::BindingResource::TextureView(match binding {
                                1 => &targets.depth_view,
                                2 => &targets.normal_view,
                                3 => &targets.albedo_view,
                                4 => &targets.hdr_view,
                                5 | 11 => &geo[i],
                                6 | 12 => &rad,
                                7 | 13 => &trace,
                                8 => &accum[1 - i],
                                9 => &geo[1 - i],
                                10 | 14 => &accum[i],
                                _ => unreachable!(),
                            })
                        },
                    })
                    .collect();
                d.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("gi"),
                    layout: &layouts[s],
                    entries: &entries,
                })
            })
        });
        Self {
            compute,
            layouts,
            groups,
            geo,
            accum,
            fallback_canopy_view,
            canopy: None,
            resolve,
            params,
            size,
            index: 0,
            valid: false,
            previous_jitter: [0.0; 2],
        }
    }

    pub fn resize(&mut self, gpu: &Gpu, shared: &Shared, targets: &Targets, terrain: &TerrainGpu) {
        let saved_sources = self.canopy.as_ref().map(|c| c.sources.clone());
        *self = Self::new(gpu, shared, targets, terrain);
        if let Some(sources) = saved_sources {
            self.set_canopy_sources(gpu, shared, targets, terrain, sources);
        }
    }

    pub fn set_canopy_sources(
        &mut self,
        gpu: &Gpu,
        shared: &Shared,
        targets: &Targets,
        terrain: &TerrainGpu,
        sources: CanopyGiSources,
    ) {
        if !gpu.features.contains(VEGETATION_FEATURES) || sources.voxel_views.is_empty() {
            return;
        }
        let d = &gpu.device;
        let vol_tex = |label| {
            d.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: CANOPY_GI_XY,
                    height: CANOPY_GI_XY,
                    depth_or_array_layers: CANOPY_GI_Z,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default())
        };
        let density_view = vol_tex("gi-canopy-density");
        let gi_view = vol_tex("gi-canopy-radiance");
        let params_buf = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("gi-canopy-params"),
            contents: bytemuck::bytes_of(&CanopyGiParams::zeroed()),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let cs = wgpu::ShaderStages::COMPUTE;
        let ro_buf = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: cs,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let height_entry = wgpu::BindGroupLayoutEntry {
            binding: 5,
            visibility: cs,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let voxel_count = sources.voxel_views.len() as u32;
        let inject_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gi-canopy-inject"),
            entries: &[
                ro_buf(0),
                ro_buf(1),
                ro_buf(2),
                ro_buf(3),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: cs,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: std::num::NonZeroU32::new(voxel_count),
                },
                height_entry,
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: cs,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: HDR_FORMAT,
                        view_dimension: wgpu::TextureViewDimension::D3,
                    },
                    count: None,
                },
            ],
        });
        let propagate_layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gi-canopy-propagate"),
            entries: &[
                ro_buf(0),
                height_entry,
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: cs,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: cs,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: HDR_FORMAT,
                        view_dimension: wgpu::TextureViewDimension::D3,
                    },
                    count: None,
                },
            ],
        });
        let module = shaders::module(d, "gi-canopy", &shaders::gi_canopy(voxel_count));
        let inject_pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("gi-canopy-inject"),
            bind_group_layouts: &[Some(&shared.frame_layout), Some(&inject_layout)],
            immediate_size: 0,
        });
        let propagate_pl = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("gi-canopy-propagate"),
            bind_group_layouts: &[Some(&shared.frame_layout), Some(&propagate_layout)],
            immediate_size: 0,
        });
        let inject_pipe = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("canopy_inject"),
            layout: Some(&inject_pl),
            module: &module,
            entry_point: Some("canopy_inject"),
            compilation_options: Default::default(),
            cache: None,
        });
        let propagate_pipe = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("canopy_propagate"),
            layout: Some(&propagate_pl),
            module: &module,
            entry_point: Some("canopy_propagate"),
            compilation_options: Default::default(),
            cache: None,
        });
        let voxel_refs: Vec<&wgpu::TextureView> = sources.voxel_views.iter().collect();
        let inject_bg = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gi-canopy-inject"),
            layout: &inject_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: sources.instances.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: sources.assets.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: sources.voxel_info.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureViewArray(&voxel_refs),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&terrain.height_view),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&density_view),
                },
            ],
        });
        let propagate_bg = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gi-canopy-propagate"),
            layout: &propagate_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&terrain.height_view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&density_view),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&gi_view),
                },
            ],
        });
        self.groups[3] = Self::build_resolve_groups(
            d,
            &self.layouts[3],
            &self.params,
            targets,
            &self.geo,
            &self.accum,
            &gi_view,
            &terrain.height_view,
        );
        self.canopy = Some(CanopyGiState {
            sources,
            params_buf,
            gi_view,
            inject_pipe,
            propagate_pipe,
            inject_bg,
            propagate_bg,
            last_origin: [f32::NAN; 2],
            last_sun: [f32::NAN; 3],
            last_density: f32::NAN,
            warmup_builds: 2,
        });
    }

    pub fn record(
        &mut self,
        ctx: &mut FrameCtx,
        tuning: &crate::tuning::GiTuning,
        tree_density: f32,
        cut: bool,
        jitter: [f32; 2],
    ) {
        let enabled = tuning.enabled;
        let cam = ctx.view.camera.position;
        let sun = ctx.view.sun_dir;
        let mut canopy_origin = [0.0f32; 4];
        let canopy_z = [CANOPY_Z_REL_MIN, 1.0 / CANOPY_EXTENT_Z, 175.0, 235.0];
        let mut rebuild_canopy = false;

        if enabled && let Some(c) = &mut self.canopy {
            let snap = (c.sources.tile_size_m.max(1)) as f32;
            let ox = (cam.x / snap).floor() * snap - CANOPY_EXTENT_XY * 0.5;
            let oy = (cam.y / snap).floor() * snap - CANOPY_EXTENT_XY * 0.5;
            canopy_origin = [ox, oy, 1.0 / CANOPY_EXTENT_XY, 1.0];
            if cut {
                c.warmup_builds = c.warmup_builds.max(1);
            }
            let sun_arr = sun.to_array();
            let sun_diff = (sun_arr[0] - c.last_sun[0]).abs()
                + (sun_arr[1] - c.last_sun[1]).abs()
                + (sun_arr[2] - c.last_sun[2]).abs();
            let density_diff = (tree_density - c.last_density).abs();
            if c.warmup_builds > 0
                || ox != c.last_origin[0]
                || oy != c.last_origin[1]
                || !sun_diff.is_finite()
                || sun_diff >= 0.004
                || !density_diff.is_finite()
                || density_diff >= 0.005
            {
                rebuild_canopy = true;
                c.last_origin = [ox, oy];
                c.last_sun = sun_arr;
                c.last_density = tree_density;
                c.warmup_builds = c.warmup_builds.saturating_sub(1);
                let cp = CanopyGiParams {
                    origin: [ox, oy, CANOPY_CELL_XY, CANOPY_CELL_Z],
                    grid_info: [
                        c.sources.tiles_per_side,
                        c.sources.tree_slot_base,
                        c.sources.tree_capacity,
                        c.sources.tile_size_m,
                    ],
                    world_info: [
                        CANOPY_Z_REL_MIN,
                        tree_density,
                        1.0 / CANOPY_EXTENT_XY,
                        1.0 / CANOPY_EXTENT_Z,
                    ],
                };
                ctx.gpu
                    .queue
                    .write_buffer(&c.params_buf, 0, bytemuck::bytes_of(&cp));
            }
        }
        let _ = &self.fallback_canopy_view;

        let p = Params {
            half_size: [
                self.size.0 as f32,
                self.size.1 as f32,
                1.0 / self.size.0 as f32,
                1.0 / self.size.1 as f32,
            ],
            trace: [tuning.radius_m.max(0.05), 0.15, 0.5, f32::from(enabled)],
            contact: [tuning.contact_m.max(0.0), 0.08, f32::from(enabled), 8.0],
            misc: [f32::from(!self.valid || cut), 0.15, 0.02, 0.0],
            jitter: [
                jitter[0],
                jitter[1],
                self.previous_jitter[0],
                self.previous_jitter[1],
            ],
            canopy_origin,
            canopy_z,
        };
        ctx.gpu
            .queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&p));
        if enabled {
            for s in 0..3 {
                let shared = &ctx.shared.frame_bind_group;
                let mut pass = ctx.begin_compute(["gi:prep", "gi:trace", "gi:temporal"][s]);
                if s == 0
                    && rebuild_canopy
                    && let Some(c) = &self.canopy
                {
                    let _ = &c.gi_view;
                    let wg_xy = CANOPY_GI_XY.div_ceil(8);
                    pass.set_bind_group(0, shared, &[]);
                    pass.set_pipeline(&c.inject_pipe);
                    pass.set_bind_group(1, &c.inject_bg, &[]);
                    pass.dispatch_workgroups(wg_xy, wg_xy, 1);
                    pass.set_pipeline(&c.propagate_pipe);
                    pass.set_bind_group(1, &c.propagate_bg, &[]);
                    pass.dispatch_workgroups(wg_xy, wg_xy, 1);
                }
                let wg_size = if s == 0 { 16 } else { 8 };
                pass.set_pipeline(&self.compute[s]);
                pass.set_bind_group(0, shared, &[]);
                pass.set_bind_group(1, &self.groups[s][self.index], &[]);
                pass.dispatch_workgroups(
                    self.size.0.div_ceil(wg_size),
                    self.size.1.div_ceil(wg_size),
                    1,
                );
            }
        }
        let shared = &ctx.shared.frame_bind_group;
        let mut pass = ctx.begin_hdr("gi:resolve");
        pass.set_pipeline(&self.resolve);
        pass.set_bind_group(0, shared, &[]);
        pass.set_bind_group(1, &self.groups[3][self.index], &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.index = 1 - self.index;
        self.valid = enabled;
        self.previous_jitter = jitter;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canopy_contact_window_is_nonempty_on_the_gpu() {
        let Ok(gpu) = Gpu::headless() else { return };
        // Execute the production WGSL helper, rather than a Rust copy of its
        // distance formula. An empty far depth window used to disable shadows.
        let source = format!(
            "{}\n{}",
            shaders::gi(),
            r#"
@group(2) @binding(0) var<storage, read_write> probe: array<vec4<f32>>;
@compute @workgroup_size(1)
fn probe_span(@builtin(global_invocation_id) id: vec3<u32>) {
    let depths = array<f32, 8>(0.0, 20.0, 40.0, 80.0, 120.0, 200.0, 1000.0, 2000.0);
    let vz = depths[id.x];
    probe[id.x] = vec4<f32>(contact_span(vz), CONTACT_DEPTH_BIAS * vz);
    let ao = array<f32, 8>(0.02, 0.10, 0.25, 0.50, 0.0, 1.0, 0.10, 0.10)[id.x];
    let near_depth = array<f32, 8>(0.0, 8.0, 15.0, 25.0, 5.0, 5.0, 40.0, 2000.0)[id.x];
    probe[8u+id.x] = vec4<f32>(near_ambient_visibility(ao, near_depth), ao, near_depth, 0.0);
}
"#
        );
        let d = &gpu.device;
        let module = shaders::module(d, "contact-window-probe", &source);
        let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("contact-window-probe"),
            layout: None,
            module: &module,
            entry_point: Some("probe_span"),
            compilation_options: Default::default(),
            cache: None,
        });
        let mut values = Params::zeroed();
        values.contact = [0.6, 0.08, 1.0, 8.0];
        let params = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::bytes_of(&values),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let output = d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 256,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback = d.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 256,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let groups: Vec<_> = [None, Some(&params), Some(&output)]
            .into_iter()
            .enumerate()
            .map(|(i, buffer)| {
                let entries: Vec<_> = buffer
                    .into_iter()
                    .map(|b| wgpu::BindGroupEntry {
                        binding: 0,
                        resource: b.as_entire_binding(),
                    })
                    .collect();
                d.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &pipeline.get_bind_group_layout(i as u32),
                    entries: &entries,
                })
            })
            .collect();
        let mut encoder = d.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            for (i, group) in groups.iter().enumerate() {
                pass.set_bind_group(i as u32, group, &[]);
            }
            pass.dispatch_workgroups(8, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, 256);
        gpu.queue.submit([encoder.finish()]);
        readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        d.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = readback.slice(..).get_mapped_range().unwrap();
        let spans: &[[f32; 4]] = bytemuck::cast_slice(&bytes);
        for (span, expected) in spans[..3]
            .iter()
            .zip([[0.6, 0.08], [0.84, 0.096], [1.08, 0.112]])
        {
            assert!((span[0] - expected[0]).abs() < 1e-5);
            assert!((span[1] - expected[1]).abs() < 1e-5);
            assert_eq!(span[2], 0.0, "near contact confidence must be preserved");
        }
        for span in &spans[3..8] {
            assert!(span[1] > span[3], "empty depth window: {span:?}");
            assert!((3.0..=15.0 + 1e-5).contains(&span[0]), "{span:?}");
            assert!((0.0..=1.0).contains(&span[2]));
        }
        // Thin foreground leaves must retain some multi-bounce sky visibility,
        // without changing contact shadows or far crown gaps. Execute the actual
        // resolve helper: source material audits cannot catch this black crush.
        for row in &spans[8..11] {
            assert!(row[0] > row[1] * 1.1, "foreground AO crush: {row:?}");
            assert!(row[0] <= 1.0);
        }
        assert!(spans[11][0] > spans[11][1]);
        for row in &spans[12..] {
            assert_eq!(row[0], row[1], "zero/open/far visibility changed: {row:?}");
        }
    }

    #[test]
    fn params_match_wgsl() {
        let (size, fields) = crate::shaders::wgsl_struct_layout(&crate::shaders::gi(), "GiParams");
        assert_eq!(size as usize, size_of::<super::Params>());
        assert_eq!(
            fields.iter().map(|(_, offset)| *offset).collect::<Vec<_>>(),
            [0, 16, 32, 48, 64, 80, 96]
        );
        let (csize, cfields) =
            crate::shaders::wgsl_struct_layout(&crate::shaders::gi_canopy(1), "CanopyGiParams");
        assert_eq!(csize as usize, size_of::<super::CanopyGiParams>());
        assert_eq!(
            cfields
                .iter()
                .map(|(_, offset)| *offset)
                .collect::<Vec<_>>(),
            [0, 16, 32]
        );
    }
}
