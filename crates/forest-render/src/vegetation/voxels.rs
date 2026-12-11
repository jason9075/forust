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
        let hull_packed = f32::from_bits(pack_convex_hull(
            bytemuck::cast_slice(view.cells()),
            n,
            h.bounds_min,
            h.bounds_max,
        ));
        let info = VoxelInfo {
            minimum: [h.bounds_min[0], h.bounds_min[1], h.bounds_min[2], 0.0],
            maximum: [
                h.bounds_max[0],
                h.bounds_max[1],
                h.bounds_max[2],
                hull_packed,
            ],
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

/// Conservative 3-ring convex hull (bottom at z_lo, waist 1.0 at z_mid, top at z_hi)
/// enclosing all non-empty (`alpha > 0`) cells:
/// bits 0..6 = z_lo (/63), bits 6..12 = z_mid (/63), bits 12..18 = z_hi (/63),
/// bits 18..25 = s_bot (/127), bits 25..32 = s_top (/127).
fn pack_convex_hull(cells: &[u8], n: [u32; 3], lo: [f32; 3], hi: [f32; 3]) -> u32 {
    let default_full = 0u32 | (31u32 << 6) | (63u32 << 12) | (127u32 << 18) | (127u32 << 25);
    if n[0] == 0 || n[1] == 0 || n[2] == 0 {
        return default_full;
    }
    let _ = (lo, hi);
    let nx = n[0] as f32;
    let ny = n[1] as f32;
    let nz = n[2] as f32;
    let cell_r = |x: u32, y: u32| -> f32 {
        let x0 = (x as f32 / nx) * 2.0 - 1.0;
        let x1 = ((x + 1) as f32 / nx) * 2.0 - 1.0;
        let y0 = (y as f32 / ny) * 2.0 - 1.0;
        let y1 = ((y + 1) as f32 / ny) * 2.0 - 1.0;
        x0.abs().max(x1.abs()).max(y0.abs()).max(y1.abs())
    };
    // Per Z-slice maximum radial extent of non-empty cells.
    let mut slice_r = vec![0.0f32; n[2] as usize];
    let (mut z_min_c, mut z_max_c) = (n[2], 0u32);
    for z in 0..n[2] {
        let mut r_max = 0.0f32;
        for y in 0..n[1] {
            for x in 0..n[0] {
                if cells[(((z * n[1] + y) * n[0] + x) * 4 + 3) as usize] > 0 {
                    r_max = r_max.max(cell_r(x, y));
                }
            }
        }
        if r_max > 0.0 {
            z_min_c = z_min_c.min(z);
            z_max_c = z_max_c.max(z);
            slice_r[z as usize] = r_max;
        }
    }
    if z_min_c > z_max_c {
        return default_full;
    }
    let z_lo_q = ((z_min_c as f32 / nz) * 63.0).floor().clamp(0.0, 61.0) as u32;
    let z_hi_q = (((z_max_c + 1) as f32 / nz) * 63.0)
        .ceil()
        .clamp((z_lo_q + 2) as f32, 63.0) as u32;
    let z_lo = z_lo_q as f32 / 63.0;
    let z_hi = z_hi_q as f32 / 63.0;

    let mut best_area = f32::INFINITY;
    let mut best_bits = default_full;
    for z_mid_q in (z_lo_q + 1)..z_hi_q {
        let z_mid = z_mid_q as f32 / 63.0;
        let dz_lo = (z_mid - z_lo).max(1e-4);
        let dz_hi = (z_hi - z_mid).max(1e-4);
        let mut s_bot_f = 0.04f32;
        let mut s_top_f = 0.04f32;
        for z in z_min_c..=z_max_c {
            let r = slice_r[z as usize];
            if r <= 0.0 {
                continue;
            }
            let cz0 = z as f32 / nz;
            let cz1 = (z + 1) as f32 / nz;
            // Lower corner cz0 may lie in the lower frustum [z_lo, z_mid], where bound increases with z.
            if cz0 < z_mid {
                let t = ((cz0 - z_lo) / dz_lo).clamp(0.0, 0.995);
                let req = ((r - t) / (1.0 - t)).min(1.0);
                s_bot_f = s_bot_f.max(req);
            }
            // Upper corner cz1 may lie in the upper frustum [z_mid, z_hi], where bound decreases with z.
            if cz1 > z_mid {
                let t = ((cz1 - z_mid) / dz_hi).clamp(0.005, 1.0);
                let req = ((r - (1.0 - t)) / t).min(1.0);
                s_top_f = s_top_f.max(req);
            }
        }
        let s_bot_q = (s_bot_f * 127.0).ceil().clamp(1.0, 127.0) as u32;
        let s_top_q = (s_top_f * 127.0).ceil().clamp(1.0, 127.0) as u32;
        let sb = s_bot_q as f32 / 127.0;
        let st = s_top_q as f32 / 127.0;
        let area = (sb + 1.0) * dz_lo + (1.0 + st) * dz_hi;
        if area < best_area {
            best_area = area;
            best_bits =
                z_lo_q | (z_mid_q << 6) | (z_hi_q << 12) | (s_bot_q << 18) | (s_top_q << 25);
        }
    }
    best_bits
}

#[cfg(test)]
mod crown_centre_tests {
    use super::{crown_centre, pack_convex_hull};

    #[test]
    fn convex_hull_encloses_every_non_empty_voxel_and_tapers_trunk() {
        let n = [8, 8, 8];
        let mut cells = vec![0u8; 8 * 8 * 8 * 4];
        let set = |cells: &mut [u8], x: u32, y: u32, z: u32| {
            cells[(((z * 8 + y) * 8 + x) * 4 + 3) as usize] = 200;
        };
        // Thin trunk at z = 1..4 in the middle, wide crown at z = 5..7.
        for z in 1..5 {
            set(&mut cells, 3, 3, z);
            set(&mut cells, 4, 4, z);
        }
        for z in 5..8 {
            for y in 0..8 {
                for x in 0..8 {
                    set(&mut cells, x, y, z);
                }
            }
        }
        let bits = pack_convex_hull(&cells, n, [-4.0, -4.0, 0.0], [4.0, 4.0, 16.0]);
        let z_lo = (bits & 63) as f32 / 63.0;
        let z_mid = ((bits >> 6) & 63) as f32 / 63.0;
        let z_hi = ((bits >> 12) & 63) as f32 / 63.0;
        let s_bot = ((bits >> 18) & 127) as f32 / 127.0;
        let s_top = ((bits >> 25) & 127) as f32 / 127.0;
        assert!(z_lo > 0.0 && z_lo <= 1.0 / 8.0 + 1e-4, "z_lo={z_lo}");
        assert!(z_mid > z_lo && z_mid < z_hi, "z_mid={z_mid}");
        assert!((z_hi - 1.0).abs() < 1e-4, "z_hi={z_hi}");
        assert!(
            s_bot < 0.35,
            "trunk base should taper tightly: s_bot={s_bot}"
        );
        assert!((s_top - 1.0).abs() < 1e-4, "s_top={s_top}");
        // Every non-empty cell corner must lie inside the 3-ring convex hull.
        for z in 0..8u32 {
            for y in 0..8u32 {
                for x in 0..8u32 {
                    if cells[(((z * 8 + y) * 8 + x) * 4 + 3) as usize] == 0 {
                        continue;
                    }
                    for cz in [z as f32 / 8.0, (z + 1) as f32 / 8.0] {
                        assert!(cz >= z_lo - 1e-5 && cz <= z_hi + 1e-5);
                        let bound = if cz <= z_mid {
                            let t = ((cz - z_lo) / (z_mid - z_lo)).clamp(0.0, 1.0);
                            s_bot + (1.0 - s_bot) * t
                        } else {
                            let t = ((cz - z_mid) / (z_hi - z_mid)).clamp(0.0, 1.0);
                            1.0 + (s_top - 1.0) * t
                        };
                        for cx in [x as f32 / 4.0 - 1.0, (x + 1) as f32 / 4.0 - 1.0] {
                            for cy in [y as f32 / 4.0 - 1.0, (y + 1) as f32 / 4.0 - 1.0] {
                                assert!(
                                    cx.abs().max(cy.abs()) <= bound + 1e-3,
                                    "cell ({x},{y},{z}) corner ({cx},{cy},{cz}) > bound {bound}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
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
