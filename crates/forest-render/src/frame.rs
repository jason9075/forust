//! Pass 之間的接縫：共用 GPU 資源、render target、每幀 view 狀態與 [`RenderFeature`]。

use glam::{Mat4, Vec3, Vec4};

use crate::camera::Camera;
use crate::gpu::Gpu;
use crate::shadow::Cascade;
use crate::timing::GpuTimer;
use crate::uniforms::{CascadeIndex, FrameUniforms, SHADOW_CASCADES, ShadowUniforms, SkyLighting};

/// 場景 HDR 色彩（pre-exposed 輻射亮度）。
pub const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// 主深度，reverse-Z（清成 0，比較用 `Greater` / `GreaterEqual`）。
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Shadow map，一般 Z（清成 1，比較用 `LessEqual`）。
pub const SHADOW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// G-buffer：漫反射 albedo（rgb，sRGB 編碼）+ 天空可見度（a），給延遲的環境光 / GI 用。
pub const GBUF_ALBEDO_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// G-buffer：xy 八面體法線，zw motion vector（uv，prev - cur）。
pub const GBUF_NORMAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// 不透明 pass 的 color target（HDR 直接光、albedo、法線 + motion）。
pub const OPAQUE_TARGETS: [Option<wgpu::ColorTargetState>; 3] = [
    Some(wgpu::ColorTargetState {
        format: HDR_FORMAT,
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    }),
    Some(wgpu::ColorTargetState {
        format: GBUF_ALBEDO_FORMAT,
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    }),
    Some(wgpu::ColorTargetState {
        format: GBUF_NORMAL_FORMAT,
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    }),
];
/// 主相機 pass 的深度比較函式。
pub const DEPTH_COMPARE: wgpu::CompareFunction = wgpu::CompareFunction::GreaterEqual;

/// A surface target for explicit offline close-approach diagnostics.
#[derive(Clone, Debug)]
pub struct VegetationTarget {
    pub point: glam::Vec3,
    pub normal: glam::Vec3,
    pub species: String,
}

/// 一個可插入的渲染功能（地形、植被…）。各 hook 自己用 `FrameCtx::begin_*` 開 pass，
/// 每個 pass 自帶 timestamp 標籤。同一標籤在一幀內可出現多次（例如每個 cascade 一次），結果會加總。
pub trait RenderFeature {
    fn capture_target(
        &self,
        _gpu: &Gpu,
        _around: glam::Vec3,
        _layer: u32,
        _species: &str,
    ) -> Option<VegetationTarget> {
        None
    }
    fn sync_stats(&mut self, _gpu: &Gpu) {}
    /// Offline whole-terrain species census (lod-viewer distribution map).
    fn species_census(&self, _gpu: &Gpu) -> Option<crate::vegetation::census::SpeciesCensus> {
        None
    }

    /// 用於除錯。timestamp 標籤由各 pass 自行決定。
    fn name(&self) -> &str;
    /// 調參改變時由 renderer 每幀呼叫（便宜：沒變就不做事）。
    fn tune(&mut self, _gpu: &Gpu, _tuning: &crate::tuning::RenderTuning) {}
    /// 視窗大小改變。
    fn resize(&mut self, _gpu: &Gpu, _targets: &Targets) {}
    /// 陰影與不透明 pass 之前：上傳、GPU 散佈、剔除等 compute。
    fn prepare(&mut self, _ctx: &mut FrameCtx) {}
    /// 把遮擋物畫進第 `cascade` 層 shadow map（用 `ctx.begin_shadow`）。
    fn shadow(&mut self, _ctx: &mut FrameCtx, _cascade: u32) {}
    /// 不透明幾何寫入 HDR + 深度（用 `ctx.begin_opaque`）。
    fn opaque(&mut self, _ctx: &mut FrameCtx) {}
    /// 上一幀的統計（例如畫了幾個節點），寫進 benchmark JSON。
    fn stats(&self, _out: &mut Vec<(String, f64)>) {}
    fn debug_overdraw(&self, _ctx: &mut FrameCtx) {}
    /// Eye and target for the close-up preset (blocking readback; see vegetation).
    fn closeup(
        &self,
        _gpu: &Gpu,
        _around: glam::Vec3,
        _sun: glam::Vec3,
    ) -> Option<(glam::Vec3, glam::Vec3)> {
        None
    }
}

/// 依視窗大小配置的 target。
pub struct Targets {
    pub size: (u32, u32),
    pub hdr: wgpu::Texture,
    pub hdr_view: wgpu::TextureView,
    pub depth: wgpu::Texture,
    pub depth_view: wgpu::TextureView,
    pub albedo: wgpu::Texture,
    pub albedo_view: wgpu::TextureView,
    pub normal: wgpu::Texture,
    pub normal_view: wgpu::TextureView,
    /// TAA 輸出（之後的曝光測光與 tonemap 讀它）。
    pub resolved: wgpu::Texture,
    pub resolved_view: wgpu::TextureView,
}

impl Targets {
    pub fn new(device: &wgpu::Device, size: (u32, u32)) -> Self {
        let extent = wgpu::Extent3d {
            width: size.0.max(1),
            height: size.1.max(1),
            depth_or_array_layers: 1,
        };
        let hdr = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hdr"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        });
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let tex = |label, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let rt = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let albedo = tex("gbuf-albedo", GBUF_ALBEDO_FORMAT, rt);
        let normal = tex("gbuf-normal", GBUF_NORMAL_FORMAT, rt);
        let resolved = tex(
            "taa-resolved",
            HDR_FORMAT,
            wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        Self {
            size,
            hdr_view: hdr.create_view(&Default::default()),
            depth_view: depth.create_view(&Default::default()),
            albedo_view: albedo.create_view(&Default::default()),
            normal_view: normal.create_view(&Default::default()),
            resolved_view: resolved.create_view(&Default::default()),
            hdr,
            depth,
            albedo,
            normal,
            resolved,
        }
    }
}

/// 所有 pass 共用的 buffer、bind group layout 與 sampler。
pub struct Shared {
    pub frame_buffer: wgpu::Buffer,
    pub shadow_buffer: wgpu::Buffer,
    pub sky_buffer: wgpu::Buffer,
    pub cloud_view: wgpu::TextureView,
    cloud_texture: wgpu::Texture,
    cloud_source: crate::clouds::CloudSource,
    cloud_coverage: f32,
    cascade_buffers: Vec<wgpu::Buffer>,
    /// 不透明 / 後製 pass 的 `@group(0)`（見 `shaders/frame_bindings.wgsl`）。
    pub frame_layout: wgpu::BindGroupLayout,
    pub frame_bind_group: wgpu::BindGroup,
    /// Shadow pass 的 `@group(0)`：binding 0 frame、1 shadow、7 cascade index。
    pub shadow_pass_layout: wgpu::BindGroupLayout,
    shadow_pass_bind_groups: Vec<wgpu::BindGroup>,
    pub shadow_map: wgpu::Texture,
    shadow_layer_views: Vec<wgpu::TextureView>,
    pub linear_clamp: wgpu::Sampler,
    /// 支援 `DEPTH_CLIP_CONTROL`：shadow pipeline 可設 `unclipped_depth = true`（pancaking）。
    pub unclipped_depth: bool,
    pub shadow_map_size: u32,
}

impl Shared {
    pub fn new(
        gpu: &Gpu,
        transmittance_view: &wgpu::TextureView,
        shadow_map_size: u32,
        trail_view: &wgpu::TextureView,
    ) -> Self {
        let device = &gpu.device;
        let uniform = |label, size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let frame_buffer = uniform("frame-uniforms", size_of::<FrameUniforms>());
        let shadow_buffer = uniform("shadow-uniforms", size_of::<ShadowUniforms>());
        let sky_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sky-lighting"),
            size: size_of::<SkyLighting>() as u64,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let cascade_buffers: Vec<_> = (0..SHADOW_CASCADES as u32)
            .map(|i| {
                use wgpu::util::DeviceExt;
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("cascade-index"),
                    contents: bytemuck::bytes_of(&CascadeIndex {
                        index: i,
                        _pad: [0; 3],
                    }),
                    usage: wgpu::BufferUsages::UNIFORM,
                })
            })
            .collect();

        let shadow_map = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow-map"),
            size: wgpu::Extent3d {
                width: shadow_map_size,
                height: shadow_map_size,
                depth_or_array_layers: SHADOW_CASCADES as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SHADOW_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_array_view = shadow_map.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let shadow_layer_views = (0..SHADOW_CASCADES as u32)
            .map(|i| {
                shadow_map.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: i,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();

        let linear_clamp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear-clamp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow-compare"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        let (cloud_texture, cloud_source) = crate::clouds::create_field_texture(device, &gpu.queue);
        let linear_repeat = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear-repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let cloud_view = cloud_texture.create_view(&Default::default());
        let vis_all = wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE;
        let ubo = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: vis_all,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 10,
                    visibility: vis_all,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 9,
                    visibility: vis_all,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: vis_all,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                ubo(0),
                ubo(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: vis_all,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: vis_all,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: vis_all,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: vis_all,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: vis_all,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let frame_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame-bind-group"),
            layout: &frame_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(trail_view),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::Sampler(&linear_repeat),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&cloud_view),
                },
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: frame_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: shadow_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&shadow_array_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: sky_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&linear_clamp),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(transmittance_view),
                },
            ],
        });

        let shadow_pass_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("shadow-pass-layout"),
                entries: &[ubo(0), ubo(1), ubo(7)],
            });
        let shadow_pass_bind_groups = cascade_buffers
            .iter()
            .map(|cb| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("shadow-pass-bind-group"),
                    layout: &shadow_pass_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: frame_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: shadow_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: cb.as_entire_binding(),
                        },
                    ],
                })
            })
            .collect();

        Self {
            frame_buffer,
            shadow_buffer,
            sky_buffer,
            cloud_view,
            cloud_texture,
            cloud_source,
            cloud_coverage: crate::clouds::COVERAGE,
            cascade_buffers,
            frame_layout,
            frame_bind_group,
            shadow_pass_layout,
            shadow_pass_bind_groups,
            shadow_map,
            shadow_layer_views,
            linear_clamp,
            unclipped_depth: gpu.features.contains(wgpu::Features::DEPTH_CLIP_CONTROL),
            shadow_map_size,
        }
    }

    /// Shadow pass 的 `@group(0)`，cascade index 已綁好。
    /// 雲的覆蓋率（0..1）。變了才重建雲場貼圖（數毫秒的 CPU 工作 + 上傳）。
    pub fn set_cloud_coverage(&mut self, gpu: &Gpu, coverage: f32) {
        let coverage = coverage.clamp(0.0, 1.0);
        if (coverage - self.cloud_coverage).abs() < 1e-4 {
            return;
        }
        self.cloud_coverage = coverage;
        self.cloud_source
            .upload(&gpu.queue, &self.cloud_texture, coverage);
    }

    pub fn shadow_bind_group(&self, cascade: u32) -> &wgpu::BindGroup {
        &self.shadow_pass_bind_groups[cascade as usize]
    }

    pub fn cascade_count(&self) -> usize {
        self.cascade_buffers.len()
    }

    /// 建議的 shadow pipeline 深度狀態（slope-scaled bias）。
    pub fn shadow_depth_state(&self) -> wgpu::DepthStencilState {
        wgpu::DepthStencilState {
            format: SHADOW_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: wgpu::DepthBiasState {
                constant: 0,
                slope_scale: 1.5,
                clamp: 0.0,
            },
        }
    }

    /// 主相機 pass 的深度狀態（reverse-Z）。
    pub fn opaque_depth_state(&self) -> wgpu::DepthStencilState {
        wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(DEPTH_COMPARE),
            stencil: Default::default(),
            bias: Default::default(),
        }
    }
}

/// 每幀的 CPU 端 view 狀態（features 用來做 CPU 端剔除或上傳）。
#[derive(Clone, Debug)]
pub struct ViewState {
    pub camera: Camera,
    pub size: (u32, u32),
    pub view: Mat4,
    pub proj: Mat4,
    pub view_proj: Mat4,
    /// 主相機 frustum 平面（法向朝內）。
    pub frustum: [Vec4; 6],
    pub cascades: [Cascade; SHADOW_CASCADES],
    /// 指向太陽。
    pub sun_dir: Vec3,
    pub frame_index: u64,
}

/// 一幀的錄製環境。features 透過 `begin_*` 開 pass：第一個開某 target 的 pass 會負責清除。
pub struct FrameCtx<'a> {
    pub gpu: &'a Gpu,
    pub shared: &'a Shared,
    pub targets: &'a Targets,
    pub view: &'a ViewState,
    pub encoder: &'a mut wgpu::CommandEncoder,
    pub(crate) timer: &'a mut GpuTimer,
    pub(crate) shadow_cleared: [bool; SHADOW_CASCADES],
    pub(crate) opaque_cleared: bool,
}

impl FrameCtx<'_> {
    pub fn begin_compute(&mut self, label: &str) -> wgpu::ComputePass<'_> {
        let ts = self.timer.compute_writes(label);
        self.encoder
            .begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(label),
                timestamp_writes: ts,
            })
    }

    /// HDR + G-buffer + 深度（reverse-Z）的不透明 pass。
    pub fn begin_opaque(&mut self, label: &str) -> wgpu::RenderPass<'_> {
        let clear = !self.opaque_cleared;
        self.opaque_cleared = true;
        let ts = self.timer.render_writes(label);
        let att = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: if clear {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[
                att(&self.targets.hdr_view),
                att(&self.targets.albedo_view),
                att(&self.targets.normal_view),
            ],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.targets.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: if clear {
                        wgpu::LoadOp::Clear(0.0)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: ts,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    /// 第 `cascade` 層 shadow map 的深度 pass。呼叫端需綁 `shared.shadow_bind_group(cascade)`。
    pub fn begin_shadow(&mut self, label: &str, cascade: u32) -> wgpu::RenderPass<'_> {
        let c = cascade as usize;
        let clear = !self.shadow_cleared[c];
        self.shadow_cleared[c] = true;
        let ts = self.timer.render_writes(label);
        self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.shared.shadow_layer_views[c],
                depth_ops: Some(wgpu::Operations {
                    load: if clear {
                        wgpu::LoadOp::Clear(1.0)
                    } else {
                        wgpu::LoadOp::Load
                    },
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: ts,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    /// 只寫 HDR（無深度附件）的 pass，例如後製或全螢幕合成。
    pub fn begin_hdr(&mut self, label: &str) -> wgpu::RenderPass<'_> {
        let ts = self.timer.render_writes(label);
        self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.targets.hdr_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: ts,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    /// 疊在已經畫好的輸出上（保留內容），列入 GPU 計時。調參面板用。
    pub fn begin_overlay(&mut self, label: &str, view: &wgpu::TextureView) -> wgpu::RenderPass<'_> {
        let ts = self.timer.render_writes(label);
        self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: ts,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    /// 寫到任意 color target（tonemap 輸出）。
    pub fn begin_output(&mut self, label: &str, view: &wgpu::TextureView) -> wgpu::RenderPass<'_> {
        let ts = self.timer.render_writes(label);
        self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: ts,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }
}
