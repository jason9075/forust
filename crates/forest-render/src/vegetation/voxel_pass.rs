//! Half-resolution volume rasterization and depth-aware G-buffer upsampling.
use crate::{
    frame::{FrameCtx, OPAQUE_TARGETS, Shared, Targets},
    gpu::Gpu,
};
pub(super) struct VoxelPass {
    targets: Targets,
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    frame_buffer: wgpu::Buffer,
    pub hiz_layout: wgpu::BindGroupLayout,
    pub hiz_group: wgpu::BindGroup,
}
impl VoxelPass {
    pub fn new(gpu: &Gpu, shared: &Shared, targets: &Targets, hiz: &wgpu::TextureView) -> Self {
        let half = Targets::new(
            &gpu.device,
            (targets.size.0.div_ceil(2), targets.size.1.div_ceil(2)),
        );
        let module = crate::shaders::module(
            &gpu.device,
            "voxel-resolve",
            &crate::shaders::voxel_resolve(),
        );
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("voxel-resolve"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &OPAQUE_TARGETS,
                }),
                depth_stencil: Some(shared.opaque_depth_state()),
                primitive: Default::default(),
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            });
        let group = Self::group(&gpu.device, &pipeline, &half, &shared.frame_buffer);
        let hiz_layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("voxel-hiz"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                }],
            });
        let hiz_group = Self::hiz_group(&gpu.device, &hiz_layout, hiz);
        Self {
            targets: half,
            pipeline,
            group,
            frame_buffer: shared.frame_buffer.clone(),
            hiz_layout,
            hiz_group,
        }
    }
    fn group(
        d: &wgpu::Device,
        pipeline: &wgpu::RenderPipeline,
        t: &Targets,
        frame: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        let views = [&t.depth_view, &t.hdr_view, &t.albedo_view, &t.normal_view];
        let mut entries: Vec<_> = views
            .iter()
            .enumerate()
            .map(|(i, v)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: wgpu::BindingResource::TextureView(v),
            })
            .collect();
        entries.push(wgpu::BindGroupEntry {
            binding: 4,
            resource: frame.as_entire_binding(),
        });
        d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel-resolve"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        })
    }
    fn hiz_group(
        d: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxel-hiz"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            }],
        })
    }
    pub fn resize(&mut self, gpu: &Gpu, targets: &Targets, hiz: &wgpu::TextureView) {
        self.targets = Targets::new(
            &gpu.device,
            (targets.size.0.div_ceil(2), targets.size.1.div_ceil(2)),
        );
        self.group = Self::group(
            &gpu.device,
            &self.pipeline,
            &self.targets,
            &self.frame_buffer,
        );
        self.hiz_group = Self::hiz_group(&gpu.device, &self.hiz_layout, hiz);
    }
    pub fn begin<'a>(&'a self, ctx: &'a mut FrameCtx, label: &str) -> wgpu::RenderPass<'a> {
        let ts = ctx.timer.render_writes(label);
        let attachment = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        ctx.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[
                attachment(&self.targets.hdr_view),
                attachment(&self.targets.albedo_view),
                attachment(&self.targets.normal_view),
            ],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.targets.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: ts,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }
    pub fn resolve(&self, ctx: &mut FrameCtx, label: &str) {
        let mut pass = ctx.begin_opaque(label);
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.draw(0..3, 0..1);
    }
}
