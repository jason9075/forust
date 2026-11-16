//! Temporal resolve; history colour is pre-exposed and depth is linear metres.
use crate::{
    frame::{FrameCtx, Targets},
    gpu::Gpu,
    shaders,
};
use glam::Mat4;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    inverse: [[f32; 4]; 4],
    previous: [[f32; 4]; 4],
    controls: [f32; 4],
    jitter: [f32; 4],
    sky_camera: [f32; 4],
    cloud: [f32; 4],
}

pub(crate) fn jitter(frame: u64) -> [f32; 2] {
    fn halton(mut i: u64, base: u64) -> f32 {
        let mut f = 1.0;
        let mut v = 0.0;
        while i > 0 {
            f /= base as f32;
            v += f * (i % base) as f32;
            i /= base;
        }
        v - 0.5
    }
    let i = frame % 16 + 1;
    [halton(i, 2), halton(i, 3)]
}

pub struct Taa {
    pipeline: wgpu::ComputePipeline,
    groups: [wgpu::BindGroup; 2],
    params: wgpu::Buffer,
    history: wgpu::Texture,
    depth: [wgpu::Texture; 2],
    valid: bool,
    index: usize,
    previous_exposure: f32,
    previous_jitter: [f32; 2],
}
impl Taa {
    pub fn new(gpu: &Gpu, t: &Targets) -> Self {
        let d = &gpu.device;
        let module = shaders::module(d, "taa", &shaders::taa());
        let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("taa"),
            layout: None,
            module: &module,
            entry_point: Some("resolve"),
            compilation_options: Default::default(),
            cache: None,
        });
        let params = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("taa-params"),
            contents: bytemuck::bytes_of(&Params::zeroed()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let texture = |label, format, usage| {
            d.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: t.size.0,
                    height: t.size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let history = texture(
            "taa-history",
            wgpu::TextureFormat::Rgba16Float,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let depth = std::array::from_fn(|_| {
            texture(
                "taa-depth",
                wgpu::TextureFormat::R32Float,
                wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
            )
        });
        let groups =
            std::array::from_fn(|i| {
                let history_view = history.create_view(&Default::default());
                let old_depth = depth[i].create_view(&Default::default());
                let new_depth = depth[1 - i].create_view(&Default::default());
                let textures = [
                    &t.hdr_view,
                    &t.normal_view,
                    &t.depth_view,
                    &history_view,
                    &old_depth,
                    &t.resolved_view,
                    &new_depth,
                ];
                let mut entries = vec![wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                }];
                entries.extend(textures.into_iter().enumerate().map(|(i, v)| {
                    wgpu::BindGroupEntry {
                        binding: i as u32 + 1,
                        resource: wgpu::BindingResource::TextureView(v),
                    }
                }));
                d.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("taa"),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &entries,
                })
            });
        Self {
            pipeline,
            groups,
            params,
            history,
            depth,
            valid: false,
            index: 0,
            previous_exposure: 1.0,
            previous_jitter: [0.0; 2],
        }
    }
    pub fn record(
        &mut self,
        ctx: &mut FrameCtx,
        previous: Mat4,
        jitter: [f32; 2],
        temporal: [f32; 5],
        enabled: bool,
        cut: bool,
    ) {
        // 曝光、dt、雲層高度、雲層自上一幀的位移 xy（公尺）。
        let [exposure, delta_time, cloud_height, cloud_dx, cloud_dy] = temporal;
        let params = Params {
            inverse: (ctx.view.view.inverse() * ctx.view.proj.inverse()).to_cols_array_2d(),
            previous: previous.to_cols_array_2d(),
            controls: [
                f32::from(enabled && self.valid && !cut),
                exposure / self.previous_exposure,
                ctx.view.camera.near,
                delta_time,
            ],
            sky_camera: ctx.view.camera.position.extend(cloud_height).to_array(),
            cloud: [cloud_dx, cloud_dy, 0.0, 0.0],
            jitter: [
                jitter[0],
                jitter[1],
                self.previous_jitter[0],
                self.previous_jitter[1],
            ],
        };
        ctx.gpu
            .queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
        let size = ctx.view.size;
        {
            let mut pass = ctx.begin_compute("taa");
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.groups[self.index], &[]);
            pass.dispatch_workgroups(size.0.div_ceil(8), size.1.div_ceil(8), 1);
        }
        ctx.encoder.copy_texture_to_texture(
            ctx.targets.resolved.as_image_copy(),
            self.history.as_image_copy(),
            wgpu::Extent3d {
                width: ctx.view.size.0,
                height: ctx.view.size.1,
                depth_or_array_layers: 1,
            },
        );
        self.index = 1 - self.index;
        self.valid = enabled;
        self.previous_exposure = exposure;
        self.previous_jitter = jitter;
        // Keep depth textures alive alongside their bind groups.
        let _ = &self.depth;
    }
}
use bytemuck::Zeroable;
#[cfg(test)]
mod tests {
    #[test]
    fn temporal_params_match_wgsl() {
        let (size, members) = crate::shaders::wgsl_struct_layout(&crate::shaders::taa(), "Params");
        assert_eq!(size as usize, std::mem::size_of::<super::Params>());
        assert_eq!(
            members.last().unwrap().1 as usize,
            std::mem::offset_of!(super::Params, cloud)
        );
    }

    #[test]
    fn jitter_is_bounded_and_centered() {
        let mut sum = [0.0; 2];
        for f in 0..16 {
            let j = super::jitter(f);
            for k in 0..2 {
                assert!(j[k].abs() <= 0.5);
                sum[k] += j[k];
            }
        }
        assert!(sum.iter().all(|s| s.abs() < 1.0));
    }
}
