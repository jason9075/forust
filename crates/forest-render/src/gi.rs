//! Half-resolution screen-space diffuse transport; ambient is composed once.
use crate::{
    frame::{FrameCtx, HDR_FORMAT, Shared, Targets},
    gpu::Gpu,
    shaders,
};
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    half_size: [f32; 4],
    trace: [f32; 4],
    contact: [f32; 4],
    misc: [f32; 4],
    jitter: [f32; 4],
}

pub(crate) struct Gi {
    compute: [wgpu::ComputePipeline; 3],
    groups: [[wgpu::BindGroup; 2]; 4],
    resolve: wgpu::RenderPipeline,
    params: wgpu::Buffer,
    size: (u32, u32),
    index: usize,
    valid: bool,
    previous_jitter: [f32; 2],
}
impl Gi {
    pub fn new(gpu: &Gpu, shared: &Shared, targets: &Targets) -> Self {
        let d = &gpu.device;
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
            &[0, 1, 2, 3, 5, 10],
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
            groups,
            resolve,
            params,
            size,
            index: 0,
            valid: false,
            previous_jitter: [0.0; 2],
        }
    }
    pub fn record(
        &mut self,
        ctx: &mut FrameCtx,
        tuning: &crate::tuning::GiTuning,
        cut: bool,
        jitter: [f32; 2],
    ) {
        let enabled = tuning.enabled;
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
        };
        ctx.gpu
            .queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&p));
        if enabled {
            for s in 0..3 {
                let shared = &ctx.shared.frame_bind_group;
                let mut pass = ctx.begin_compute(["gi:prep", "gi:trace", "gi:temporal"][s]);
                pass.set_pipeline(&self.compute[s]);
                pass.set_bind_group(0, shared, &[]);
                pass.set_bind_group(1, &self.groups[s][self.index], &[]);
                pass.dispatch_workgroups(self.size.0.div_ceil(8), self.size.1.div_ceil(8), 1);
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
    #[test]
    fn params_match_wgsl() {
        let (size, fields) = crate::shaders::wgsl_struct_layout(&crate::shaders::gi(), "GiParams");
        assert_eq!(size as usize, size_of::<super::Params>());
        assert_eq!(
            fields.iter().map(|(_, offset)| *offset).collect::<Vec<_>>(),
            [0, 16, 32, 48, 64]
        );
    }
}
