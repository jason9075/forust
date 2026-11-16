//! HDR → 顯示輸出（ACES filmic），依輸出格式快取 pipeline。

use std::collections::HashMap;

use crate::frame::{FrameCtx, Targets};
use crate::gpu::Gpu;
use crate::shaders;

pub struct Tonemap {
    module: wgpu::ShaderModule,
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    bind_group: wgpu::BindGroup,
    /// x = 對比，y = 飽和度。
    grade: wgpu::Buffer,
}

impl Tonemap {
    pub fn new(gpu: &Gpu, targets: &Targets) -> Self {
        let device = &gpu.device;
        let module = shaders::module(device, "tonemap", &shaders::tonemap());
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tonemap-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let grade = wgpu::util::DeviceExt::create_buffer_init(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("tonemap-grade"),
                contents: bytemuck::cast_slice(&[1.0f32, 1.0, 0.0, 0.0]),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            },
        );
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tonemap"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let bind_group = Self::make_bg(device, &layout, targets, &grade);
        Self {
            module,
            layout,
            pipeline_layout,
            pipelines: HashMap::new(),
            bind_group,
            grade,
        }
    }

    fn make_bg(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        targets: &Targets,
        grade: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tonemap-bg"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&targets.resolved_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: grade.as_entire_binding(),
                },
            ],
        })
    }

    pub fn resize(&mut self, gpu: &Gpu, targets: &Targets) {
        self.bind_group = Self::make_bg(&gpu.device, &self.layout, targets, &self.grade);
    }

    /// 先為輸出格式建立 pipeline（錄製前呼叫）。
    pub fn ensure_format(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) {
        if self.pipelines.contains_key(&format) {
            return;
        }
        let p = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("tonemap"),
                layout: Some(&self.pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &self.module,
                    entry_point: Some("vs_fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.module,
                    entry_point: Some("fs_tonemap"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            });
        self.pipelines.insert(format, p);
    }

    pub fn run(
        &self,
        ctx: &mut FrameCtx,
        output: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        grade: [f32; 3],
    ) {
        ctx.gpu.queue.write_buffer(
            &self.grade,
            0,
            bytemuck::cast_slice(&[grade[0], grade[1], grade[2], 0.0]),
        );
        let mut pass = ctx.begin_output("tonemap", output);
        pass.set_pipeline(&self.pipelines[&format]);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
