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
            [0, 16, 32, 48, 64]
        );
    }
}
