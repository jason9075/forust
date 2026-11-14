//! Low-resolution directional integration of clouds, independent of the main
//! screen resolution. Surface shadows sample the same moving density field.
use crate::{
    frame::{FrameCtx, Shared},
    gpu::Gpu,
    shaders,
};
pub(crate) struct Clouds {
    pipeline: wgpu::ComputePipeline,
    frame: wgpu::BindGroup,
    output: wgpu::BindGroup,
}
impl Clouds {
    pub fn new(gpu: &Gpu, shared: &Shared) -> Self {
        let module = shaders::module(&gpu.device, "cloud-sky", &shaders::cloud_sky());
        let pipeline = gpu
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("clouds"),
                layout: None,
                module: &module,
                entry_point: Some("generate"),
                compilation_options: Default::default(),
                cache: None,
            });
        let frame = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cloud-frame"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: shared.frame_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: shared.sky_buffer.as_entire_binding(),
                },
            ],
        });
        let output = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cloud-output"),
            layout: &pipeline.get_bind_group_layout(1),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&shared.cloud_view),
            }],
        });
        Self {
            pipeline,
            frame,
            output,
        }
    }
    pub fn record(&self, ctx: &mut FrameCtx) {
        let mut pass = ctx.begin_compute("clouds");
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.frame, &[]);
        pass.set_bind_group(1, &self.output, &[]);
        pass.dispatch_workgroups(512 / 8, 256 / 8, 1);
    }
}
