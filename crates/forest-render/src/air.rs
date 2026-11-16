//! 林下空氣：半解析度的薄霧與樹冠縫隙的光束（`shaders/air.wgsl`）。
//! 沿視線步進，光照可見度直接讀既有的 CSM；結果由大氣合成 pass 上採樣疊到 HDR。

use crate::{
    frame::{FrameCtx, HDR_FORMAT, Shared, Targets},
    gpu::Gpu,
    shaders,
    terrain::TerrainGpu,
};
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

/// 林下霧的參數。濃度隨植物帶變化：霧林帶用 `extinction`，帶外乘 `outside_belt`。
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AirSettings {
    pub enabled: bool,
    /// 霧林帶地表的消光係數（1/m）。
    pub extinction: f32,
    /// 離地高度尺度（公尺）：霧貼著林床，往樹冠變薄。
    pub scale_height: f32,
    /// 步進的最遠距離（公尺）。
    pub reach: f32,
    /// 霧林帶以外（低海拔、高山）的濃度比例。
    pub outside_belt: f32,
}

impl Default for AirSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            // Clear forest air retains contrast over tens of metres. Valley fog
            // and cloud weather have independent density controls.
            extinction: 0.00065,
            scale_height: 16.0,
            reach: 160.0,
            outside_belt: 0.18,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    size: [f32; 4],
    fog: [f32; 4],
}

pub(crate) struct Air {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    group: wgpu::BindGroup,
    params: wgpu::Buffer,
    view: wgpu::TextureView,
    size: (u32, u32),
}

impl Air {
    pub fn new(gpu: &Gpu, shared: &Shared, targets: &Targets, terrain: &TerrainGpu) -> Self {
        let d = &gpu.device;
        let texture = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("air"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(1, wgpu::TextureSampleType::Depth),
                texture(2, wgpu::TextureSampleType::Float { filterable: true }),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: HDR_FORMAT,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("air"),
            bind_group_layouts: &[Some(&shared.frame_layout), Some(&layout)],
            immediate_size: 0,
        });
        let module = shaders::module(d, "air", &shaders::air());
        let pipeline = d.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("air:march"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("march"),
            compilation_options: Default::default(),
            cache: None,
        });
        let params = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("air-params"),
            contents: bytemuck::bytes_of(&Params::zeroed()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let (view, size, group) = Self::targets(gpu, &layout, &params, targets, terrain);
        Self {
            pipeline,
            layout,
            group,
            params,
            view,
            size,
        }
    }

    fn targets(
        gpu: &Gpu,
        layout: &wgpu::BindGroupLayout,
        params: &wgpu::Buffer,
        targets: &Targets,
        terrain: &TerrainGpu,
    ) -> (wgpu::TextureView, (u32, u32), wgpu::BindGroup) {
        let size = (targets.size.0.div_ceil(2), targets.size.1.div_ceil(2));
        let view = gpu
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("air"),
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
            .create_view(&Default::default());
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("air"),
            layout,
            entries: &[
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
                    resource: wgpu::BindingResource::TextureView(&terrain.height_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
            ],
        });
        (view, size, group)
    }

    pub fn resize(&mut self, gpu: &Gpu, targets: &Targets, terrain: &TerrainGpu) {
        (self.view, self.size, self.group) =
            Self::targets(gpu, &self.layout, &self.params, targets, terrain);
    }

    /// 半解析度結果（rgb 內散射、a 透射率），給大氣合成 pass。
    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// 在所有不透明 pass 之後、大氣合成之前執行。關閉時把消光係數設為 0（輸出「沒有霧」）。
    pub fn record(&self, ctx: &mut FrameCtx, s: &AirSettings) {
        let p = Params {
            size: [self.size.0 as f32, self.size.1 as f32, 0.0, 0.0],
            fog: [
                if s.enabled { s.extinction } else { 0.0 },
                s.scale_height.max(0.1),
                s.reach,
                s.outside_belt,
            ],
        };
        ctx.gpu
            .queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&p));
        let frame = &ctx.shared.frame_bind_group;
        let mut pass = ctx.begin_compute("air");
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, &self.group, &[]);
        pass.dispatch_workgroups(self.size.0.div_ceil(8), self.size.1.div_ceil(8), 1);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn params_match_wgsl() {
        let (size, fields) =
            crate::shaders::wgsl_struct_layout(&crate::shaders::air(), "AirParams");
        assert_eq!(size as usize, size_of::<super::Params>());
        assert_eq!(
            fields.iter().map(|(_, offset)| *offset).collect::<Vec<_>>(),
            [0, 16]
        );
    }
}
