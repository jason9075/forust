//! Real baked litter textures shared by the terrain, without runtime asset conversion.
use crate::gpu::Gpu;
use anyhow::Result;
use bytemuck::{Pod, Zeroable};
use forest_asset::{MappedAsset, NO_TEXTURE};
use std::path::Path;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    factor: [f32; 4],
    controls: [f32; 4],
}
pub(crate) struct ForestFloor {
    pub layout: wgpu::BindGroupLayout,
    pub group: wgpu::BindGroup,
}
impl ForestFloor {
    pub fn new(gpu: &Gpu) -> Self {
        let d = &gpu.device;
        let mut entries = vec![wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }];
        for binding in 1..=3 {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            });
        }
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 4,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        });
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("forest-floor"),
            entries: &entries,
        });
        let fallback = Self::fallback(gpu);
        let group = Self::bind(
            gpu,
            &layout,
            [&fallback[0], &fallback[1], &fallback[2]],
            Params {
                factor: [1.0; 4],
                controls: [0.0, 0.0, 0.0, 0.0],
            },
        );
        Self { layout, group }
    }
    fn fallback(gpu: &Gpu) -> [wgpu::TextureView; 3] {
        [[90, 65, 40, 255], [128, 128, 255, 255], [255, 230, 0, 255]].map(|bytes| {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("floor-fallback"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            gpu.queue.write_texture(
                texture.as_image_copy(),
                &bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                texture.size(),
            );
            texture.create_view(&Default::default())
        })
    }
    fn bind(
        gpu: &Gpu,
        layout: &wgpu::BindGroupLayout,
        views: [&wgpu::TextureView; 3],
        p: Params,
    ) -> wgpu::BindGroup {
        let params = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("forest-floor"),
                contents: bytemuck::bytes_of(&p),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("forest-floor-repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("forest-floor"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(views[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        })
    }
    pub fn load(&mut self, gpu: &Gpu, baked: &Path) -> Result<()> {
        let path = baked.join("dead_leaves_01.fasset");
        if !path.exists()
            || !gpu
                .features
                .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
        {
            return Ok(());
        }
        let map = MappedAsset::open(&path).map_err(|e| anyhow::anyhow!("{e}"))?;
        let a = map.view().map_err(|e| anyhow::anyhow!("{e}"))?;
        let materials = a.materials().map_err(|e| anyhow::anyhow!("{e}"))?;
        let Some(m) = materials
            .iter()
            .find(|m| m.base_color_texture != NO_TEXTURE)
        else {
            return Ok(());
        };
        let textures = crate::textures::upload(gpu, &path)?;
        let views: Vec<_> = textures
            .iter()
            .map(|t| t.create_view(&Default::default()))
            .collect();
        let fallback = Self::fallback(gpu);
        let view = |id: u32, i: usize| {
            if id == NO_TEXTURE {
                &fallback[i]
            } else {
                &views[id as usize]
            }
        };
        self.group = Self::bind(
            gpu,
            &self.layout,
            [
                view(m.base_color_texture, 0),
                view(m.normal_texture, 1),
                view(m.orm_texture, 2),
            ],
            Params {
                factor: m.base_color_factor,
                controls: [
                    1.0,
                    f32::from(m.normal_texture != NO_TEXTURE),
                    f32::from(m.orm_texture != NO_TEXTURE),
                    m.roughness_factor,
                ],
            },
        );
        eprintln!("forest floor: {}", path.display());
        Ok(())
    }
}
