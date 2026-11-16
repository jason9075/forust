//! M6 chunked forest-envelope proxy generated from terrain layers only.

use anyhow::{Context, Result, bail};
use forest_asset::proxy_recipe::proxy_recipe_hash;
use forest_asset::representation::{ProxyChunkWriteData, ProxyWriteData, encode_forest_proxy};
use forest_terrain::{Terrain, TerrainParams};
use std::{fs::File, path::Path};

const CELL_SIZE_M: f32 = 16.0;
const CHUNK_CELLS: u32 = 16;

#[derive(Clone, Copy)]
struct SurfaceSample {
    ground_height: f32,
    tree_density: f32,
    moisture: f32,
    character: f32,
}

pub(super) fn build_default() -> Result<Vec<u8>> {
    let params = TerrainParams::default();
    let terrain = forest_terrain::water::generate_with_water(&params).0;
    build_from_terrain(&terrain, &params)
}

fn build_from_terrain(terrain: &Terrain, params: &TerrainParams) -> Result<Vec<u8>> {
    if terrain.size == 0 || terrain.meters_per_texel <= 0.0 || params.relief_m <= 0.0 {
        bail!("terrain dimensions must be positive for a forest proxy");
    }
    let extent = terrain.extent_m();
    let grid_cells = [
        (extent / CELL_SIZE_M).ceil() as u32,
        (extent / CELL_SIZE_M).ceil() as u32,
        (params.relief_m / CELL_SIZE_M).ceil() as u32,
    ];
    let plane_count = (grid_cells[0] as usize)
        .checked_mul(grid_cells[1] as usize)
        .context("proxy surface sample count overflow")?;
    let source_size = terrain.size as usize;
    let mut surface = Vec::with_capacity(plane_count);
    for y in 0..grid_cells[1] {
        let wy = (y as f32 + 0.5) * CELL_SIZE_M;
        let sy = ((wy / terrain.meters_per_texel).round() as u32).min(terrain.size - 1);
        for x in 0..grid_cells[0] {
            let wx = (x as f32 + 0.5) * CELL_SIZE_M;
            let sx = ((wx / terrain.meters_per_texel).round() as u32).min(terrain.size - 1);
            let index = sy as usize * source_size + sx as usize;
            surface.push(SurfaceSample {
                ground_height: terrain.heights[index],
                tree_density: terrain.scatter_masks[index][0] as f32 / 255.0,
                moisture: terrain.moisture[index].clamp(0.0, 1.0),
                character: terrain.forest_character[index].clamp(0.0, 1.0),
            });
        }
    }

    encode_surface(surface, grid_cells, params)
}

// Diagnostic cache input is mmap'd: only 512² coarse samples are copied. The
// replay stays an app diagnostic, never a new permanent engine asset format.
pub(super) fn build_cached(path: &Path) -> Result<Vec<u8>> {
    let file = File::open(path)?;
    // SAFETY: the accepted replay is immutable during baking; mapping is read-only.
    let map = unsafe { memmap2::MmapOptions::new().map(&file)? };
    anyhow::ensure!(
        map.len() >= 24 && &map[..8] == b"T9REPLAY",
        "invalid scene replay"
    );
    let word = |offset: usize| u32::from_le_bytes(map[offset..offset + 4].try_into().unwrap());
    let params = TerrainParams {
        size: word(8),
        meters_per_texel: f32::from_bits(word(12)),
        seed: word(16),
        relief_m: f32::from_bits(word(20)),
    };
    anyhow::ensure!(
        params.size > 0
            && params.size <= 8192
            && params.meters_per_texel.is_finite()
            && params.meters_per_texel > 0.0
            && params.relief_m.is_finite()
            && params.relief_m > 0.0,
        "invalid scene dimensions"
    );
    let n = params.size as usize * params.size as usize;
    anyhow::ensure!(map.len() >= 24 + n * 44 + 4, "truncated scene layers");
    anyhow::ensure!(
        path.with_extension("water").exists(),
        "accepted scene needs its water sidecar"
    );
    let width = (params.size as f32 * params.meters_per_texel / CELL_SIZE_M).ceil() as u32;
    anyhow::ensure!(width <= 2048, "proxy surface exceeds safety limit");
    let grid = [width, width, (params.relief_m / CELL_SIZE_M).ceil() as u32];
    let mut surface = Vec::with_capacity(width as usize * width as usize);
    for y in 0..width {
        let sy = (((y as f32 + 0.5) * CELL_SIZE_M / params.meters_per_texel).round() as u32)
            .min(params.size - 1);
        for x in 0..width {
            let sx = (((x as f32 + 0.5) * CELL_SIZE_M / params.meters_per_texel).round() as u32)
                .min(params.size - 1);
            let i = sy as usize * params.size as usize + sx as usize;
            surface.push(SurfaceSample {
                ground_height: f32::from_bits(word(24 + i * 4)),
                tree_density: map[24 + n * 4 + i * 4] as f32 / 255.0,
                moisture: f32::from_bits(word(24 + n * 24 + i * 4)).clamp(0.0, 1.0),
                character: f32::from_bits(word(24 + n * 40 + i * 4)).clamp(0.0, 1.0),
            });
        }
    }
    eprintln!(
        "proxy input: {} (water-carved {}² @ {} m)",
        path.display(),
        params.size,
        params.meters_per_texel
    );
    encode_surface(surface, grid, &params)
}

fn encode_surface(
    surface: Vec<SurfaceSample>,
    grid_cells: [u32; 3],
    params: &TerrainParams,
) -> Result<Vec<u8>> {
    let chunks_per_axis = grid_cells.map(|cells| cells.div_ceil(CHUNK_CELLS));
    let mut chunks = Vec::new();
    // This order is the on-disk (z,y,x) order required by the reader.
    for cz in 0..chunks_per_axis[2] {
        for cy in 0..chunks_per_axis[1] {
            for cx in 0..chunks_per_axis[0] {
                let mut cells = vec![[0u8; 4]; (CHUNK_CELLS * CHUNK_CELLS * CHUNK_CELLS) as usize];
                let mut occupied = false;
                for lz in 0..CHUNK_CELLS {
                    let gz = cz * CHUNK_CELLS + lz;
                    if gz >= grid_cells[2] {
                        continue;
                    }
                    let world_z = (gz as f32 + 0.5) * CELL_SIZE_M;
                    for ly in 0..CHUNK_CELLS {
                        let gy = cy * CHUNK_CELLS + ly;
                        if gy >= grid_cells[1] {
                            continue;
                        }
                        for lx in 0..CHUNK_CELLS {
                            let gx = cx * CHUNK_CELLS + lx;
                            if gx >= grid_cells[0] {
                                continue;
                            }
                            let sample =
                                surface[gy as usize * grid_cells[0] as usize + gx as usize];
                            let relative_height = world_z - sample.ground_height;
                            let profile = canopy_profile(relative_height);
                            let occupancy = sample.tree_density * profile;
                            if occupancy <= 0.015 {
                                continue;
                            }
                            let index = (lz as usize * CHUNK_CELLS as usize + ly as usize)
                                * CHUNK_CELLS as usize
                                + lx as usize;
                            cells[index] = [
                                (sample.character * 255.0).round() as u8,
                                (sample.moisture * 255.0).round() as u8,
                                (sample.tree_density * 255.0).round() as u8,
                                (occupancy.clamp(0.0, 1.0) * 255.0).round() as u8,
                            ];
                            occupied = true;
                        }
                    }
                }
                if occupied {
                    chunks.push(ProxyChunkWriteData {
                        coord: [cx, cy, cz],
                        cells,
                    });
                }
            }
        }
    }
    if chunks.is_empty() {
        bail!("terrain produced an empty forest proxy");
    }
    let data = ProxyWriteData {
        input_hash: terrain_hash(params),
        origin: [0.0; 3],
        cell_size: [CELL_SIZE_M; 3],
        chunk_cells: [CHUNK_CELLS; 3],
        grid_cells,
        chunks,
    };
    encode_forest_proxy(&data).map_err(Into::into)
}

fn canopy_profile(height: f32) -> f32 {
    smooth(2.0, 7.0, height) * (1.0 - smooth(22.0, 28.0, height))
}

fn smooth(start: f32, end: f32, value: f32) -> f32 {
    let t = ((value - start) / (end - start)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn terrain_hash(params: &TerrainParams) -> [u8; 32] {
    proxy_recipe_hash(
        params.seed,
        params.size,
        params.meters_per_texel,
        params.relief_m,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use forest_asset::representation::ProxyView;

    #[test]
    fn canopy_profile_covers_a_tall_crown_and_fades_outside_it() {
        assert!(canopy_profile(8.0) > 0.8);
        assert!(canopy_profile(24.0) > 0.5);
        assert_eq!(canopy_profile(0.0), 0.0);
        assert_eq!(canopy_profile(40.0), 0.0);
    }

    #[test]
    fn terrain_proxy_uses_sparse_chunks_without_instance_records() {
        let params = TerrainParams {
            seed: 17,
            size: 64,
            meters_per_texel: 16.0,
            relief_m: 128.0,
        };
        let terrain = forest_terrain::water::generate_with_water(&params).0;
        let encoded = build_from_terrain(&terrain, &params).unwrap();
        let view = ProxyView::from_bytes(&encoded).unwrap();
        assert!(view.matches_input(&terrain_hash(&params)));
        assert_eq!(view.header().cell_size, [16.0; 3]);
        assert_eq!(view.header().grid_cells, [64, 64, 8]);
        assert!(!view.chunks().is_empty());
        for chunk in view.chunks() {
            assert!(
                view.chunk_cells(chunk)
                    .unwrap()
                    .iter()
                    .any(|cell| cell[3] > 0)
            );
        }
    }
    #[test]
    fn mapped_replay_matches_water_carved_terrain_and_rejects_truncation() {
        use std::io::Write;
        let p = TerrainParams {
            size: 32,
            meters_per_texel: 16.0,
            relief_m: 128.0,
            ..Default::default()
        };
        let t = forest_terrain::water::generate_with_water(&p).0;
        let path = std::env::temp_dir().join(format!("proxy-replay-{}.bin", std::process::id()));
        let mut f = File::create(&path).unwrap();
        f.write_all(b"T9REPLAY").unwrap();
        for w in [
            p.size,
            p.meters_per_texel.to_bits(),
            p.seed,
            p.relief_m.to_bits(),
        ] {
            f.write_all(&w.to_le_bytes()).unwrap();
        }
        f.write_all(bytemuck::cast_slice(&t.heights)).unwrap();
        f.write_all(bytemuck::cast_slice(&t.scatter_masks)).unwrap();
        f.write_all(bytemuck::cast_slice(&t.normals)).unwrap();
        for layer in [
            &t.slopes,
            &t.moisture,
            &t.channels,
            &t.clearing_openness,
            &t.vegetation_slopes,
            &t.forest_character,
        ] {
            f.write_all(bytemuck::cast_slice(layer)).unwrap();
        }
        f.write_all(&0u32.to_le_bytes()).unwrap();
        drop(f);
        std::fs::write(path.with_extension("water"), []).unwrap();
        assert_eq!(
            build_cached(&path).unwrap(),
            build_from_terrain(&t, &p).unwrap()
        );
        std::fs::write(&path, b"T9REPLAY").unwrap();
        assert!(build_cached(&path).is_err());
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(path.with_extension("water")).unwrap();
    }
}
