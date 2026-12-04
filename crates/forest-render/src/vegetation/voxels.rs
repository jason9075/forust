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
    /// T47 crown centre per asset as a fraction of the volume height (0 = none).
    pub crown_center: Vec<f32>,
}
impl Voxels {
    pub fn load(gpu: &Gpu, lib: &VegLibraryData, enabled: bool) -> Result<Self> {
        let mut infos = Vec::new();
        let mut views = Vec::new();
        let mut available = Vec::new();
        let mut crown_center = Vec::new();
        for asset in &lib.assets {
            let path = asset.path.with_extension("fvox");
            // T53: understorey volumes exist only for plants the baker chose
            // (tall, not dense mats); see forest-bake `understory_voxel_candidate`.
            let layer_ok = matches!(asset.layer, Layer::Tree | Layer::Understory);
            let volume = if enabled && layer_ok && path.exists() {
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
            if let Some((mut info, view, centre)) = volume {
                crown_center.push(centre);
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
                crown_center.push(0.0);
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
            crown_center,
        })
    }
    fn upload(
        gpu: &Gpu,
        path: &Path,
        source: &Path,
    ) -> Result<(VoxelInfo, wgpu::TextureView, f32)> {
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
        let centre = crown_centre(
            bytemuck::cast_slice(view.cells()),
            n,
            h.bounds_min,
            h.bounds_max,
        );
        let info = VoxelInfo {
            minimum: [h.bounds_min[0], h.bounds_min[1], h.bounds_min[2], 0.0],
            maximum: [h.bounds_max[0], h.bounds_max[1], h.bounds_max[2], 0.0],
        };
        Ok((info, texture.create_view(&Default::default()), centre))
    }
}

/// Leaf-mass centre height as a fraction of the volume height: opacity-weighted
/// mean z of cells more than 0.5 m from the trunk axis (asset origin), so the
/// trunk column does not pull the centre down. 0 when the volume is empty.
fn crown_centre(cells: &[u8], n: [u32; 3], lo: [f32; 3], hi: [f32; 3]) -> f32 {
    let size = [
        (hi[0] - lo[0]) / n[0] as f32,
        (hi[1] - lo[1]) / n[1] as f32,
        (hi[2] - lo[2]) / n[2] as f32,
    ];
    let (mut zw, mut w) = (0.0f64, 0.0f64);
    for z in 0..n[2] {
        let zc = lo[2] + (z as f32 + 0.5) * size[2];
        for y in 0..n[1] {
            let yc = lo[1] + (y as f32 + 0.5) * size[1];
            for x in 0..n[0] {
                let xc = lo[0] + (x as f32 + 0.5) * size[0];
                if xc * xc + yc * yc < 0.25 {
                    continue;
                }
                let a = cells[(((z * n[1] + y) * n[0] + x) * 4 + 3) as usize] as f64;
                zw += a * zc as f64;
                w += a;
            }
        }
    }
    if w <= 0.0 || hi[2] <= 0.0 {
        return 0.0;
    }
    (zw / w / hi[2] as f64).clamp(0.2, 0.9) as f32
}

#[cfg(test)]
mod crown_centre_tests {
    use super::crown_centre;
    #[test]
    fn trunk_column_is_ignored_and_centre_follows_leaf_mass() {
        // 5x5x4 volume over [-2.5,2.5]^2 x [0,4]: a trunk column on the axis at
        // every height, leaves only in the top layer (cell centre z = 3.5).
        let n = [5, 5, 4];
        let mut cells = vec![0u8; 5 * 5 * 4 * 4];
        let idx = |x: u32, y: u32, z: u32| (((z * 5 + y) * 5 + x) * 4 + 3) as usize;
        for z in 0..4 {
            cells[idx(2, 2, z)] = 255;
        }
        cells[idx(0, 0, 3)] = 255;
        cells[idx(4, 1, 3)] = 255;
        let c = crown_centre(&cells, n, [-2.5, -2.5, 0.0], [2.5, 2.5, 4.0]);
        assert!((c - 3.5 / 4.0).abs() < 1e-5, "{c}");
        let empty = vec![0u8; cells.len()];
        assert_eq!(
            crown_centre(&empty, n, [-2.5, -2.5, 0.0], [2.5, 2.5, 4.0]),
            0.0
        );
    }
}
