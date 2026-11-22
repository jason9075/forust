//! Optional 4× MSAA for the vegetation opaque passes (alpha-to-coverage on
//! leaves). The rest of the frame stays single-sample: each vegetation phase
//! loads the opaque targets into private MSAA targets, draws, and resolves back
//! (radiance/albedo averaged, depth/normal/motion from the nearest sample).
use crate::{
    frame::{
        DEPTH_FORMAT, FrameCtx, GBUF_ALBEDO_FORMAT, GBUF_NORMAL_FORMAT, HDR_FORMAT, OPAQUE_TARGETS,
        Shared,
    },
    gpu::Gpu,
};

pub const SAMPLES: u32 = 4;

struct MsTargets {
    size: (u32, u32),
    hdr: wgpu::TextureView,
    albedo: wgpu::TextureView,
    normal: wgpu::TextureView,
    depth: wgpu::TextureView,
}

impl MsTargets {
    fn new(device: &wgpu::Device, size: (u32, u32)) -> Self {
        let view = |label, format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size.0.max(1),
                        height: size.1.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: SAMPLES,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        Self {
            size,
            hdr: view("veg-msaa-hdr", HDR_FORMAT),
            albedo: view("veg-msaa-albedo", GBUF_ALBEDO_FORMAT),
            normal: view("veg-msaa-normal", GBUF_NORMAL_FORMAT),
            depth: view("veg-msaa-depth", DEPTH_FORMAT),
        }
    }
}

/// Multisample state for the vegetation main pipelines.
pub fn multisample(alpha_to_coverage: bool) -> wgpu::MultisampleState {
    wgpu::MultisampleState {
        count: SAMPLES,
        mask: !0,
        alpha_to_coverage_enabled: alpha_to_coverage,
    }
}

pub(super) struct VegMsaa {
    targets: Option<MsTargets>,
    load: wgpu::RenderPipeline,
    resolve: wgpu::RenderPipeline,
}

impl VegMsaa {
    pub fn new(gpu: &Gpu, shared: &Shared) -> Self {
        let device = &gpu.device;
        let always = wgpu::DepthStencilState {
            depth_compare: Some(wgpu::CompareFunction::Always),
            ..shared.opaque_depth_state()
        };
        let pipeline = |label: &str, source: String, multisample: wgpu::MultisampleState| {
            let module = crate::shaders::module(device, label, &source);
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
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
                depth_stencil: Some(always.clone()),
                primitive: Default::default(),
                multisample,
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            targets: None,
            load: pipeline(
                "veg-msaa-load",
                crate::shaders::veg_msaa_load(),
                multisample(false),
            ),
            resolve: pipeline(
                "veg-msaa-resolve",
                crate::shaders::veg_msaa_resolve(),
                Default::default(),
            ),
        }
    }

    fn group(
        &self,
        device: &wgpu::Device,
        pipeline: &wgpu::RenderPipeline,
        views: [&wgpu::TextureView; 4],
    ) -> wgpu::BindGroup {
        let entries: Vec<_> = views
            .iter()
            .enumerate()
            .map(|(i, v)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: wgpu::BindingResource::TextureView(v),
            })
            .collect();
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("veg-msaa"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        })
    }

    /// Loads the current opaque targets into the MSAA targets (allocated on
    /// first use and on resize). Call before every [`Self::pass`]: other
    /// passes (voxel bands) write the single-sample targets in between.
    pub fn load(&mut self, ctx: &mut FrameCtx, label: &str) {
        if !ctx.opaque_cleared {
            drop(ctx.begin_opaque("veg:msaa-clear"));
        }
        let t = ctx.targets;
        if self.targets.as_ref().is_none_or(|m| m.size != t.size) {
            self.targets = Some(MsTargets::new(&ctx.gpu.device, t.size));
        }
        let ms = self.targets.as_ref().expect("allocated above");
        let group = self.group(
            &ctx.gpu.device,
            &self.load,
            [&t.hdr_view, &t.albedo_view, &t.normal_view, &t.depth_view],
        );
        let mut pass = Self::open(ctx, ms, label);
        pass.set_pipeline(&self.load);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// The multisampled vegetation pass over the loaded targets.
    pub fn pass<'a>(&'a self, ctx: &'a mut FrameCtx, label: &str) -> wgpu::RenderPass<'a> {
        let ms = self.targets.as_ref().expect("load() allocates the targets");
        Self::open(ctx, ms, label)
    }

    /// Writes the multisampled result back to the single-sample opaque targets.
    pub fn resolve(&self, ctx: &mut FrameCtx, label: &str) {
        let ms = self.targets.as_ref().expect("load() allocates the targets");
        let group = self.group(
            &ctx.gpu.device,
            &self.resolve,
            [&ms.hdr, &ms.albedo, &ms.normal, &ms.depth],
        );
        let mut pass = ctx.begin_opaque(label);
        pass.set_pipeline(&self.resolve);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }

    fn open<'a>(ctx: &'a mut FrameCtx, ms: &'a MsTargets, label: &str) -> wgpu::RenderPass<'a> {
        let ts = ctx.timer.render_writes(label);
        let attachment = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        ctx.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[
                attachment(&ms.hdr),
                attachment(&ms.albedo),
                attachment(&ms.normal),
            ],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &ms.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: ts,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }
}
