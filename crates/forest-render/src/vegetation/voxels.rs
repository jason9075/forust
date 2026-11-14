//! Optional M5 volumes. Invalid/missing source hashes retain the geometry path.
use super::library::{Layer, VegLibraryData};
use crate::gpu::Gpu;
use anyhow::Result;
use bytemuck::{Pod, Zeroable};
use forest_asset::{MappedAsset, representation::MappedVoxelVolume};
use std::path::Path;
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct VoxelInfo {
    minimum: [f32; 4],
    maximum: [f32; 4],
}
pub(super) struct Voxels {
    pub infos: Vec<VoxelInfo>,
    pub views: Vec<wgpu::TextureView>,
    pub available: Vec<bool>,
}
impl Voxels {
    pub fn load(gpu: &Gpu, lib: &VegLibraryData, enabled: bool) -> Result<Self> {
        let mut infos = Vec::new();
        let mut views = Vec::new();
        let mut available = Vec::new();
        for asset in &lib.assets {
            let path = asset.path.with_extension("fvox");
            let volume = if enabled && asset.layer == Layer::Tree && path.exists() {
                match Self::upload(gpu, &path, &asset.path) {
                    Ok(v) => Some(v),
                    Err(e) => {
                        eprintln!("voxel fallback {}: {e}", asset.id);
                        None
                    }
                }
            } else {
                None
            };
            if let Some((mut info, view)) = volume {
                info.minimum[3] = views.len() as f32;
                infos.push(info);
                views.push(view);
                available.push(true);
            } else {
                infos.push(VoxelInfo {
                    minimum: [0.0, 0.0, 0.0, -1.0],
                    maximum: [1.0; 4],
                });
                available.push(false);
            }
        }
        if views.is_empty() {
            views.push(
                gpu.device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("empty-voxel"),
                        size: wgpu::Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D3,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default()),
            );
        }
        eprintln!(
            "voxel volumes: {}",
            available.iter().filter(|&&v| v).count()
        );
        Ok(Self {
            infos,
            views,
            available,
        })
    }
    fn upload(gpu: &Gpu, path: &Path, source: &Path) -> Result<(VoxelInfo, wgpu::TextureView)> {
        let asset = MappedAsset::open(source).map_err(|e| anyhow::anyhow!("{e}"))?;
        let asset = asset.view().map_err(|e| anyhow::anyhow!("{e}"))?;
        let map = MappedVoxelVolume::open(path).map_err(|e| anyhow::anyhow!("{e}"))?;
        let view = map.view().map_err(|e| anyhow::anyhow!("{e}"))?;
        anyhow::ensure!(
            view.matches_asset(&asset.header().input_hash),
            "stale source hash"
        );
        let h = view.header();
        let n = h.dimensions;
        anyhow::ensure!(
            n.iter()
                .all(|&v| v <= gpu.device.limits().max_texture_dimension_3d),
            "volume exceeds device limits"
        );
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("tree-voxel"),
            size: wgpu::Extent3d {
                width: n[0],
                height: n[1],
                depth_or_array_layers: n[2],
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            texture.as_image_copy(),
            bytemuck::cast_slice(view.cells()),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(n[0] * 4),
                rows_per_image: Some(n[1]),
            },
            texture.size(),
        );
        let info = VoxelInfo {
            minimum: [h.bounds_min[0], h.bounds_min[1], h.bounds_min[2], 0.0],
            maximum: [h.bounds_max[0], h.bounds_max[1], h.bounds_max[2], 0.0],
        };
        Ok((info, texture.create_view(&Default::default())))
    }
}
