//! 物理大氣：LUT 生成（compute）、天空環境光 SH、天空 / aerial perspective / 高度霧合成。

use crate::frame::{FrameCtx, HDR_FORMAT, Shared, Targets};
use crate::gpu::Gpu;
use crate::shaders;

const TRANSMITTANCE_SIZE: (u32, u32) = (256, 64);
const MS_SIZE: u32 = 32;
const SKYVIEW_SIZE: (u32, u32) = (288, 180);
const AP_SIZE: u32 = 32;
const LUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

fn lut_texture(
    device: &wgpu::Device,
    label: &str,
    size: (u32, u32, u32),
    dim: wgpu::TextureDimension,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: size.2,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: dim,
        format: LUT_FORMAT,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    (tex, view)
}

fn compute_pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    entry: &str,
) -> wgpu::ComputePipeline {
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(entry),
        layout: None,
        module,
        entry_point: Some(entry),
        compilation_options: Default::default(),
        cache: None,
    })
}

fn bind(
    device: &wgpu::Device,
    pipeline: &wgpu::ComputePipeline,
    entries: &[(u32, wgpu::BindingResource<'_>)],
) -> wgpu::BindGroup {
    let entries: Vec<_> = entries
        .iter()
        .map(|(b, r)| wgpu::BindGroupEntry {
            binding: *b,
            resource: r.clone(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}

/// 與幀無關的 LUT（transmittance、multi-scattering），建立時就算好。
pub struct AtmosphereLuts {
    _transmittance: wgpu::Texture,
    pub transmittance_view: wgpu::TextureView,
    _ms: wgpu::Texture,
    pub ms_view: wgpu::TextureView,
    module: wgpu::ShaderModule,
    sampler: wgpu::Sampler,
    /// `AtmoParams`（`@binding(10)`）：散射倍率與太陽染色。
    params: wgpu::Buffer,
    current: [f32; 8],
    static_passes: [(wgpu::ComputePipeline, wgpu::BindGroup, (u32, u32)); 2],
}

impl AtmosphereLuts {
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let module = shaders::module(device, "atmosphere-luts", &shaders::atmosphere_luts());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("atmo-linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let (t_tex, t_view) = lut_texture(
            device,
            "transmittance-lut",
            (TRANSMITTANCE_SIZE.0, TRANSMITTANCE_SIZE.1, 1),
            wgpu::TextureDimension::D2,
        );
        let (ms_tex, ms_view) = lut_texture(
            device,
            "multiscatter-lut",
            (MS_SIZE, MS_SIZE, 1),
            wgpu::TextureDimension::D2,
        );
        let t_pipe = compute_pipeline(device, &module, "transmittance");
        let ms_pipe = compute_pipeline(device, &module, "multiscatter");
        let current = [1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0];
        let params = wgpu::util::DeviceExt::create_buffer_init(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("atmo-params"),
                contents: bytemuck::cast_slice(&current),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            },
        );
        let t_bg = bind(
            device,
            &t_pipe,
            &[
                (8, wgpu::BindingResource::TextureView(&t_view)),
                (10, params.as_entire_binding()),
            ],
        );
        let ms_bg = bind(
            device,
            &ms_pipe,
            &[
                (1, wgpu::BindingResource::TextureView(&t_view)),
                (3, wgpu::BindingResource::Sampler(&sampler)),
                (9, wgpu::BindingResource::TextureView(&ms_view)),
                (10, params.as_entire_binding()),
            ],
        );
        let luts = Self {
            params,
            current,
            static_passes: [
                (
                    t_pipe,
                    t_bg,
                    (
                        TRANSMITTANCE_SIZE.0.div_ceil(8),
                        TRANSMITTANCE_SIZE.1.div_ceil(8),
                    ),
                ),
                (ms_pipe, ms_bg, (MS_SIZE.div_ceil(8), MS_SIZE.div_ceil(8))),
            ],
            _transmittance: t_tex,
            transmittance_view: t_view,
            _ms: ms_tex,
            ms_view,
            module,
            sampler,
        };
        luts.recompute(gpu);
        luts
    }

    fn recompute(&self, gpu: &Gpu) {
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        for (pipe, group, (x, y)) in &self.static_passes {
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, group, &[]);
            pass.dispatch_workgroups(*x, *y, 1);
        }
        gpu.queue.submit([enc.finish()]);
    }

    /// 散射倍率與太陽染色。倍率變了才重算 transmittance / multi-scattering LUT。
    pub fn set_params(&mut self, gpu: &Gpu, rayleigh: f32, mie: f32, sun_tint: [f32; 3]) {
        let next = [
            rayleigh,
            mie,
            0.0,
            0.0,
            sun_tint[0],
            sun_tint[1],
            sun_tint[2],
            0.0,
        ];
        if next == self.current {
            return;
        }
        gpu.queue
            .write_buffer(&self.params, 0, bytemuck::cast_slice(&next));
        if next[..2] != self.current[..2] {
            self.recompute(gpu);
        }
        self.current = next;
    }
}

/// 每幀的大氣工作：sky-view / aerial perspective LUT、環境光 SH，以及全螢幕合成。
pub struct Atmosphere {
    luts: AtmosphereLuts,
    _skyview: wgpu::Texture,
    skyview_view: wgpu::TextureView,
    _ap: wgpu::Texture,
    ap_view: wgpu::TextureView,
    skyview_pipe: wgpu::ComputePipeline,
    ap_pipe: wgpu::ComputePipeline,
    sh_pipe: wgpu::ComputePipeline,
    skyview_bg: wgpu::BindGroup,
    ap_bg: wgpu::BindGroup,
    sh_bg: wgpu::BindGroup,
    composite_layout: wgpu::BindGroupLayout,
    composite_pipe: wgpu::RenderPipeline,
    composite_bg: wgpu::BindGroup,
}

impl Atmosphere {
    pub fn new(
        gpu: &Gpu,
        shared: &Shared,
        targets: &Targets,
        luts: AtmosphereLuts,
        air: &wgpu::TextureView,
    ) -> Self {
        let device = &gpu.device;
        let (sv_tex, sv_view) = lut_texture(
            device,
            "skyview-lut",
            (SKYVIEW_SIZE.0, SKYVIEW_SIZE.1, 1),
            wgpu::TextureDimension::D2,
        );
        let (ap_tex, ap_view) = lut_texture(
            device,
            "aerial-perspective-lut",
            (AP_SIZE, AP_SIZE, AP_SIZE),
            wgpu::TextureDimension::D3,
        );
        let skyview_pipe = compute_pipeline(device, &luts.module, "skyview");
        let ap_pipe = compute_pipeline(device, &luts.module, "aerial");
        let sh_pipe = compute_pipeline(device, &luts.module, "sky_sh");
        use wgpu::BindingResource as R;
        let frame = shared.frame_buffer.as_entire_binding();
        let skyview_bg = bind(
            device,
            &skyview_pipe,
            &[
                (0, frame.clone()),
                (1, R::TextureView(&luts.transmittance_view)),
                (2, R::TextureView(&luts.ms_view)),
                (3, R::Sampler(&luts.sampler)),
                (4, R::TextureView(&sv_view)),
                (10, luts.params.as_entire_binding()),
            ],
        );
        let ap_bg = bind(
            device,
            &ap_pipe,
            &[
                (0, frame.clone()),
                (1, R::TextureView(&luts.transmittance_view)),
                (2, R::TextureView(&luts.ms_view)),
                (3, R::Sampler(&luts.sampler)),
                (5, R::TextureView(&ap_view)),
                (10, luts.params.as_entire_binding()),
            ],
        );
        let sh_bg = bind(
            device,
            &sh_pipe,
            &[
                (0, frame),
                (1, R::TextureView(&luts.transmittance_view)),
                (3, R::Sampler(&luts.sampler)),
                (6, shared.sky_buffer.as_entire_binding()),
                (7, R::TextureView(&sv_view)),
                (10, luts.params.as_entire_binding()),
            ],
        );

        let tex_entry = |binding, sample_type, dim| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: dim,
                multisampled: false,
            },
            count: None,
        };
        let float = wgpu::TextureSampleType::Float { filterable: true };
        let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("composite-layout"),
            entries: &[
                tex_entry(
                    0,
                    wgpu::TextureSampleType::Depth,
                    wgpu::TextureViewDimension::D2,
                ),
                tex_entry(1, float, wgpu::TextureViewDimension::D2),
                tex_entry(2, float, wgpu::TextureViewDimension::D3),
                tex_entry(3, float, wgpu::TextureViewDimension::D2),
            ],
        });
        let module = shaders::module(device, "sky", &shaders::sky());
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("composite"),
            bind_group_layouts: &[Some(&shared.frame_layout), Some(&composite_layout)],
            immediate_size: 0,
        });
        let composite_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("atmosphere-composite"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_fullscreen"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_composite"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::SrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let composite_bg =
            Self::make_composite_bg(device, &composite_layout, targets, &sv_view, &ap_view, air);
        Self {
            luts,
            _skyview: sv_tex,
            skyview_view: sv_view,
            _ap: ap_tex,
            ap_view,
            skyview_pipe,
            ap_pipe,
            sh_pipe,
            skyview_bg,
            ap_bg,
            sh_bg,
            composite_layout,
            composite_pipe,
            composite_bg,
        }
    }

    fn make_composite_bg(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        targets: &Targets,
        sv: &wgpu::TextureView,
        ap: &wgpu::TextureView,
        air: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("composite-bg"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&targets.depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(sv),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(ap),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(air),
                },
            ],
        })
    }

    pub fn resize(&mut self, gpu: &Gpu, targets: &Targets, air: &wgpu::TextureView) {
        self.composite_bg = Self::make_composite_bg(
            &gpu.device,
            &self.composite_layout,
            targets,
            &self.skyview_view,
            &self.ap_view,
            air,
        );
    }

    pub fn transmittance_view(&self) -> &wgpu::TextureView {
        &self.luts.transmittance_view
    }

    /// Sky-view、aerial perspective LUT 與環境光 SH。在其他 pass 之前執行。
    pub fn set_params(&mut self, gpu: &Gpu, rayleigh: f32, mie: f32, sun_tint: [f32; 3]) {
        self.luts.set_params(gpu, rayleigh, mie, sun_tint);
    }

    pub fn compute(&self, ctx: &mut FrameCtx) {
        let mut pass = ctx.begin_compute("atmosphere-luts");
        pass.set_pipeline(&self.skyview_pipe);
        pass.set_bind_group(0, &self.skyview_bg, &[]);
        pass.dispatch_workgroups(SKYVIEW_SIZE.0.div_ceil(8), SKYVIEW_SIZE.1.div_ceil(8), 1);
        pass.set_pipeline(&self.ap_pipe);
        pass.set_bind_group(0, &self.ap_bg, &[]);
        pass.dispatch_workgroups(AP_SIZE.div_ceil(8), AP_SIZE.div_ceil(8), 1);
        pass.set_pipeline(&self.sh_pipe);
        pass.set_bind_group(0, &self.sh_bg, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }

    /// 天空 + aerial perspective + 高度霧，疊到 HDR。在所有不透明 pass 之後執行。
    pub fn composite(&self, ctx: &mut FrameCtx) {
        let shared = ctx.shared;
        let frame_bg = &shared.frame_bind_group;
        let mut pass = ctx.begin_hdr("sky+atmosphere");
        pass.set_pipeline(&self.composite_pipe);
        pass.set_bind_group(0, frame_bg, &[]);
        pass.set_bind_group(1, &self.composite_bg, &[]);
        pass.draw(0..3, 0..1);
    }
}
