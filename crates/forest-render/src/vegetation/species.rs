//! 物種分佈規則：依資產種類決定濕度 / 遮蔭 / 坡度 / 海拔偏好與縮放。權重來自 manifest 的密度。

use super::gpu_types::{LayerInfoGpu, SpeciesGpu};
use super::library::{Layer, VegAsset};

/// 每層的散佈設定。
#[derive(Clone, Copy, Debug)]
pub struct LayerConfig {
    /// 每邊 jittered-grid cell 數（tile 32 m）。
    pub cells: u32,
    /// 每 tile slot 數。
    pub capacity: u32,
    /// 遮罩 = 1、適性 = 1 時的每平方公尺密度。
    pub target_density: f32,
    pub sink: f32,
}

pub const TILE_SIZE: f32 = 32.0;

pub fn layer_config(layer: Layer) -> LayerConfig {
    match layer {
        // ~1 棵 / 110 m²：樹冠寬 12–20 m 的中模樹可以連成樹冠而不過度重疊。
        Layer::Tree => LayerConfig {
            cells: 5,
            capacity: 32,
            target_density: 0.019,
            sink: 0.15,
        },
        Layer::Understory => LayerConfig {
            cells: 32,
            capacity: 1024,
            target_density: 0.8,
            sink: 0.03,
        },
        Layer::Groundcover => LayerConfig {
            cells: 44,
            capacity: 1936,
            target_density: 1.8,
            sink: 0.02,
        },
    }
}

fn rule(a: &VegAsset) -> SpeciesGpu {
    let mut s = SpeciesGpu {
        asset: 0,
        layer: a.layer.index(),
        weight: a.density_per_m2,
        clump_scale: 20.0,
        moist_lo: -0.3,
        moist_hi: 1.3,
        shade: 0.0,
        slope_max: 1.3,
        alt_lo: -0.3,
        alt_hi: 1.3,
        scale_min: 0.9,
        scale_max: 1.2,
    };
    match (a.kind.as_str(), a.id.as_str()) {
        ("hero", id) if !id.contains("bamboo") && !id.contains("palm") && a.height() < 8.0 => {
            // The subtropical medlar/willow sources are 2.4–7.3m plants,
            // whereas this layer's spacing assumes 12–20m broadleaf crowns.
            // Match crown width to that canopy role without adding instances.
            let width = (a.bounds_max.x - a.bounds_min.x)
                .max(a.bounds_max.y - a.bounds_min.y)
                .max(0.5);
            s.scale_min = (10.5 / width).clamp(0.8, 5.0);
            s.scale_max = (15.0 / width).clamp(s.scale_min, 6.0);
            s.clump_scale = 70.0;
        }
        ("hero", _) => {
            s.clump_scale = 70.0;
        }
        ("medium_tree", id) => {
            s.clump_scale = 70.0;
            s.scale_min = 0.75;
            s.scale_max = 1.1;
            s.slope_max = 1.3;
            if id.ends_with("02") {
                // 大樹：谷地、濕潤處。
                s.moist_lo = 0.25;
                s.alt_hi = 0.65;
            } else if id.ends_with("05") {
                // 矮樹：高處、較乾。
                s.moist_hi = 0.65;
                s.alt_lo = 0.35;
            }
        }
        ("seedling", _) => {
            s.shade = -0.4;
            s.clump_scale = 10.0;
            s.scale_min = 0.8;
            s.scale_max = 1.5;
        }
        ("sapling", _) => {
            s.shade = -0.2;
            s.clump_scale = 14.0;
            s.scale_min = 0.9;
            s.scale_max = 1.7;
        }
        ("fern", id) if id.starts_with("beech") => {
            s.moist_lo = 0.3;
            s.shade = 0.8;
            s.clump_scale = 9.0;
            s.scale_min = 1.6;
            s.scale_max = 2.6;
        }
        ("fern", _) => {
            s.moist_lo = 0.45;
            s.shade = 0.6;
            s.clump_scale = 12.0;
            s.scale_min = 0.9;
            s.scale_max = 1.5;
        }
        ("grass", id) if id.contains("tall") => {
            s.shade = -0.6;
            s.moist_lo = 0.25;
            s.clump_scale = 9.0;
            s.scale_min = 0.9;
            s.scale_max = 1.5;
        }
        ("grass", _) => {
            s.shade = -0.9;
            s.moist_hi = 0.9;
            s.clump_scale = 7.0;
            s.scale_min = 0.8;
            s.scale_max = 1.3;
        }
        ("leaf_litter", _) => {
            // 林床落葉堆：林下的主要地被。
            s.weight *= 5.0;
            s.shade = 1.0;
            s.clump_scale = 6.0;
            s.scale_min = 0.8;
            s.scale_max = 1.4;
        }
        ("groundcover", _) => {
            s.shade = 0.6;
            s.moist_lo = 0.3;
            s.moist_hi = 1.0;
            s.clump_scale = 5.0;
            s.scale_min = 1.0;
            s.scale_max = 1.8;
        }
        ("dead_wood", _) | ("stump", _) => {
            s.shade = 0.9;
            s.clump_scale = 30.0;
            s.slope_max = 0.45;
            s.scale_min = 0.8;
            s.scale_max = 1.25;
        }
        ("shrub", _) => {
            s.weight *= 2.5;
            s.shade = 0.3;
            s.moist_lo = 0.15;
            s.clump_scale = 18.0;
            s.scale_min = 1.0;
            s.scale_max = 1.8;
        }
        _ => {}
    }
    s
}

/// 依層排序的物種表與每層的 LayerInfo（slot_base 由呼叫端填）。
pub fn build_species(assets: &[VegAsset]) -> (Vec<SpeciesGpu>, [LayerInfoGpu; 3]) {
    let mut out = Vec::new();
    let mut infos = [LayerInfoGpu::default(); 3];
    for layer in [Layer::Tree, Layer::Understory, Layer::Groundcover] {
        let first = out.len() as u32;
        for (i, a) in assets.iter().enumerate() {
            if a.layer == layer {
                let mut s = rule(a);
                s.asset = i as u32;
                out.push(s);
            }
        }
        let c = layer_config(layer);
        infos[layer.index() as usize] = LayerInfoGpu {
            first_species: first,
            species_count: out.len() as u32 - first,
            cells: c.cells,
            capacity: c.capacity,
            slot_base: 0,
            target_density: c.target_density,
            sink: c.sink,
            _pad: 0.0,
        };
    }
    (out, infos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_covers_all_cells_at_full_density() {
        for l in [Layer::Tree, Layer::Understory, Layer::Groundcover] {
            let c = layer_config(l);
            let cell = TILE_SIZE / c.cells as f32;
            let p = c.target_density * cell * cell;
            assert!(p <= 1.0, "{l:?} 接受機率 {p} > 1");
            // 最壞情況期望值不超過容量。
            assert!((c.cells * c.cells) as f32 * p <= c.capacity as f32, "{l:?}");
        }
    }
}
