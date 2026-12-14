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

/// `ZONE_CONIFER_TINT` in `common_types.wgsl` (checked by a test below).
pub const CONIFER_TINT: f32 = 0.68;
/// Needle / scale-leaved tree forms in the manifest ids.
const CONIFERS: [&str; 7] = [
    "hemlock", "spruce", "fir", "cypress", "hinoki", "taiwania", "pine",
];

/// Upper limit (equivalent elevation, metres) of the broadleaf canopy; see `rule`.
pub const BROADLEAF_CANOPY_TOP: f32 = 2950.0;

pub fn is_conifer(id: &str) -> bool {
    CONIFERS.iter().any(|k| id.contains(k))
}

/// T47 species hue around `CONIFER_RGB` (common_types.wgsl), packed RGB8 with
/// 100 = 1.0. Abies and Taiwania are glaucous blue-green, Picea grey blue-green,
/// Tsuga a darker plain green, the Chamaecyparis cypresses yellower, pines
/// grey-green. The mean stays near 1 so the zone-level far canopy matches.
pub fn conifer_hue(id: &str) -> u32 {
    let rgb: [f32; 3] = match () {
        _ if id.contains("fir") => [1.00, 1.00, 1.10],
        _ if id.contains("spruce") => [1.05, 1.00, 1.15],
        _ if id.contains("hemlock") => [0.95, 1.00, 0.90],
        _ if id.contains("taiwania") => [1.00, 1.00, 1.20],
        _ if id.contains("cypress") || id.contains("hinoki") => [1.05, 1.02, 0.75],
        _ if id.contains("pine") => [1.08, 1.00, 0.95],
        _ => return 0,
    };
    let c = |v: f32| (v * 100.0).round().clamp(0.0, 255.0) as u32;
    c(rgb[0]) | (c(rgb[1]) << 8) | (c(rgb[2]) << 16)
}

pub fn layer_config(layer: Layer) -> LayerConfig {
    match layer {
        // Flat forest: 0.027 trees/m²; the 8² grid also resolves twice that
        // density on steep hillsides without saturating the candidate grid.
        Layer::Tree => LayerConfig {
            cells: 8,
            capacity: 64,
            target_density: 0.027,
            sink: 0.15,
        },
        // 林下（蕨、姑婆芋、小棕櫚）：manifest 密度是成片區內的株 / m²，這裡只是上限。
        Layer::Understory => LayerConfig {
            cells: 56,
            capacity: 3392,
            target_density: 3.0,
            sink: 0.03,
        },
        // 貼地的低蕨 / 匍匐草本：單株寬 0.2–0.4 m，要 6–8 株 / m² 才連成毯。
        Layer::Groundcover => LayerConfig {
            cells: 88,
            capacity: 8768,
            target_density: 7.5,
            sink: 0.01,
        },
    }
}

/// T52 (ADR 0011): suitability multiplier at the centre of an open grass slope.
/// Silvergrass forms the sward; other grasses and rocks stay;
/// forest-floor plants (ferns, litter, dead wood, shade herbs) mostly disappear.
/// T57: woody understorey (small trees, palms, shrubs, juniper, rhododendron)
/// is absent from the core: at 0.12-0.45, then multiplied by the forest-edge
/// thicket boost, it dotted the silvergrass with round crowns.
pub fn grassland_preference(a: &VegAsset) -> f32 {
    grassland_weight(a.layer, &a.kind, &a.id, a.riparian)
}

fn grassland_weight(layer: Layer, kind: &str, id: &str, riparian: bool) -> f32 {
    // Trees thin through `zone_tree_cover` instead, consistently with the far canopy.
    if riparian || layer == Layer::Tree {
        return 1.0;
    }
    if kind == "grass" && id.contains("miscanthus") {
        return GRASSLAND_SILVERGRASS;
    }
    // The lower silvergrass belt overlaps the bamboo fade. Leave scattered
    // bamboo here, without attenuating the separate high meadow (grass = 0).
    if id.contains("arrow_bamboo") {
        return 0.12;
    }
    if matches!(kind, "grass" | "rock") {
        return 1.0;
    }
    // Woody plants of the understorey layer, including tree-hosted attachments.
    let woody = matches!(
        kind,
        "medium_tree" | "shrub" | "liana" | "root" | "epiphyte"
    ) || ["juniper", "rhododendron"].iter().any(|k| id.contains(k));
    if woody {
        return 0.0;
    }
    0.12
}

/// Silvergrass boost on a grass slope: about one tussock per m² (ADR 0011).
pub const GRASSLAND_SILVERGRASS: f32 = 4.0;

fn rule(a: &VegAsset) -> SpeciesGpu {
    let mut s = SpeciesGpu {
        asset: 0,
        layer: a.layer.index(),
        weight: a.density_per_m2,
        clump_scale: 20.0,
        moist_lo: -0.3,
        moist_hi: 1.3,
        shade: 0.0,
        // Radians. Trees read the smoothed vegetation slope; understorey and ground
        // cover read the real surface, so ferns and herbs also clothe cut banks.
        slope_max: if a.layer == Layer::Tree { 1.3 } else { 1.45 },
        // No manifest range: every elevation (the fade keeps the band open).
        elev_lo: -1.0e5,
        elev_hi: 1.0e5,
        scale_min: 0.9,
        scale_max: 1.2,
        height: a.height(),
        floor_detail: match a.kind.as_str() {
            "dead_wood" | "stump" => 1,
            "rock" => 2,
            "epiphyte" => 4,
            "liana" => 5,
            "root" => 6,
            // Rosette ferns double as epiphytes on broadleaf trunks (veg_scatter.wgsl).
            "fern" if a.layer == Layer::Understory && a.id.starts_with("fern_") => 3,
            _ => 0,
        },
        elev_fade: a.elevation_fade_m.unwrap_or(125.0).max(1.0),
        // Understorey trees and shrubs between 1.8 and 8 m hide the trunks beside
        // the trail; herbaceous stands of that height (arrow bamboo) are the
        // ground layer of their belt and stay dense.
        mid_layer: f32::from(
            a.layer == Layer::Understory
                && matches!(
                    a.kind.as_str(),
                    "medium_tree" | "shrub" | "sapling" | "hero"
                )
                && a.height() > 1.8
                && a.height() < 8.0,
        ),
        bank_class: 0,
        leaf_tint: if a.layer == Layer::Tree && is_conifer(&a.id) {
            CONIFER_TINT
        } else {
            1.0
        },
        leaf_hue: if a.layer == Layer::Tree {
            conifer_hue(&a.id)
        } else {
            0
        },
        grassland: grassland_preference(a),
    };
    // Attachments use dedicated host quotas, never ordinary ground density.
    if s.floor_detail >= 4 {
        s.weight = 0.0;
    }
    if let Some([lo, hi]) = a.elevation {
        (s.elev_lo, s.elev_hi) = (lo, hi);
    }
    // Broadleaf canopy trees whose manifest range stops at the 2500 m belt edge keep
    // growing to BROADLEAF_CANOPY_TOP: conifers only take over gradually above 2800 m
    // (`zone_conifer`), so the oak canopy must still be there for them to emerge from.
    if a.layer == Layer::Tree
        && s.leaf_tint == 1.0
        && (2400.0..BROADLEAF_CANOPY_TOP).contains(&s.elev_hi)
    {
        s.elev_hi = BROADLEAF_CANOPY_TOP;
    }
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
        ("medium_tree", _) => {
            // 小型棕櫚（原生 1.4–2.5 m）：潮濕林緣 2–5 株的小群。
            s.clump_scale = 6.0;
            s.moist_lo = 0.35;
            s.scale_min = 0.85;
            s.scale_max = 1.15;
        }
        ("fern", id) if id.starts_with("beech") => {
            // 低蕨毯（原生高 0.2 m）。
            s.weight *= 1.5;
            s.shade = 0.6;
            s.clump_scale = 5.0;
            s.scale_min = 0.8;
            s.scale_max = 1.25;
        }
        ("fern", id) => {
            // 林下的主角：成片蓋滿林床，各變體的片區交錯。實測冠幅約 1 m，
            // 片區倍率 3.2、層上限 3 株 / m²，保留低蕨叢並控制 alpha overdraw。
            s.weight *= 3.2;
            s.shade = 0.6;
            s.clump_scale = if id.ends_with("05") { 11.0 } else { 8.0 };
            s.scale_min = 0.85;
            s.scale_max = 1.15;
        }
        ("leaf_litter", _) => {
            // 貼地的落葉卡片：蕨叢之間的空隙與路緣，1 m 上下的小堆。
            s.shade = 0.8;
            s.clump_scale = 2.5;
            s.scale_min = 0.8;
            s.scale_max = 1.25;
        }
        ("groundcover", id) if id.starts_with("taro") => {
            // 姑婆芋：只在濕凹處 3–8 株成群。
            s.shade = 0.6;
            s.moist_lo = 0.45;
            s.weight *= 2.3;
            s.mid_layer = -1.0; // low-stature wet herb margin, like arrow bamboo
            s.elev_hi = 2200.0;
            s.clump_scale = 4.0;
            s.scale_min = 0.85;
            s.scale_max = 1.15;
        }
        ("groundcover", _) => {
            // 匍匐闊葉毯。
            s.weight *= 1.5;
            s.shade = 0.5;
            s.clump_scale = 4.0;
            s.scale_min = 0.8;
            s.scale_max = 1.25;
        }
        ("rock", _) => {
            s.weight *= 2.0;
            s.shade = 0.5;
            s.clump_scale = 4.0;
            s.slope_max = 1.0;
            s.scale_min = 0.85;
            s.scale_max = 1.15;
        }
        ("dead_wood", _) | ("stump", _) => {
            s.shade = 0.5;
            s.weight *= 3.0;
            s.clump_scale = 9.0;
            s.slope_max = 0.6;
            s.scale_min = 0.85;
            s.scale_max = 1.15;
        }
        _ => {}
    }
    // Low juvenile stems and broadleaf shrubs fill gaps between fern clumps.
    // Their size is fixed at scatter time, never scaled by camera proximity.
    if a.id.starts_with("taiwan_sapling") || a.kind == "shrub" && s.elev_hi < 2700.0 {
        s.scale_min = 0.65 / a.height().max(0.1);
        s.scale_max = 1.8 / a.height().max(0.1);
        s.mid_layer = 0.0;
        s.weight *= 2.4;
        s.clump_scale = 4.5;
        s.shade = 0.35;
    }
    if a.id == "floor_seedling" {
        s.weight *= 2.5;
        s.clump_scale = 3.5;
        s.scale_min = 0.75;
        s.scale_max = 1.3;
    }
    // Alpine and subalpine shrubs / arrow bamboo: open-ground plants forming
    // metres-wide mats and thickets, not shade-loving forest-floor herbs.
    if ["juniper", "rhododendron", "arrow_bamboo"]
        .iter()
        .any(|k| a.id.contains(k))
    {
        s.weight = a.density_per_m2;
        s.shade = -0.35;
        s.clump_scale = if a.id.contains("arrow_bamboo") {
            26.0
        } else {
            9.0
        };
        s.scale_min = 0.8;
        s.scale_max = 1.25;
    }
    if a.id.contains("arrow_bamboo") {
        // Keep the open-site weight near 1.2 per m² for a 0.9 stand,
        // but let ferns dominate in shade. Retain the broad clumps above.
        s.weight *= 2.0;
        s.mid_layer = -1.0; // tall herbaceous bamboo, kept low along the trail
    }
    if a.id.contains("bamboo_grove") {
        s.weight *= 12.0;
        s.clump_scale = 25.0;
    }
    if a.id == "lowland_shell_ginger" {
        s.weight *= 3.5;
        s.shade = 0.5;
        s.clump_scale = 4.0;
        s.scale_min = 0.7 / a.height().max(0.1);
        s.scale_max = 1.7 / a.height().max(0.1);
    }
    if a.kind == "leaf_litter" {
        s.elev_hi = s.elev_hi.min(2550.0);
    }
    // T52: silvergrass is a sun plant of grass slopes and forest edges, not
    // a shade herb; under a closed canopy its pale plumes read as litter.
    if a.kind == "grass" && a.id.contains("miscanthus") && !a.riparian {
        s.shade = -0.6;
        // Like arrow bamboo: 2 m plumes at the trail edge sweep through the
        // walking camera (temporal suite walk spikes since T51); keep them low there.
        s.mid_layer = -1.0;
    }
    // The manifest's habitat data overrides the per-kind defaults.
    if let Some([lo, hi]) = a.moisture_preference {
        (s.moist_lo, s.moist_hi) = (lo, hi);
    }
    if a.riparian && a.id.starts_with("riparian_") {
        s.bank_class = if a.id.contains("cobbles") {
            1
        } else if a.id.contains("boulder") {
            2
        } else if a.id.contains("miscanthus") {
            3
        } else if a.id.contains("reed") {
            4
        } else {
            5
        };
        // T36-B repairs the four ADR 0007 stones. Keep the optional, unrebaked
        // second boulder out of the pool until its pole fan is repaired too.
        s.weight = if a.id == "riparian_moss_boulder_02" {
            0.0
        } else if s.bank_class >= 3 {
            // Bank herbs share the 0.18 / m² candidate pool in veg_scatter.
            // A full family has weight one, like the bank-eligible taro.
            a.density_per_m2 / 0.18
        } else {
            1.0
        };
        s.scale_min = 0.9;
        s.scale_max = 1.0;
        s.clump_scale = 6.0;
    }
    // Close the upper canopy using existing mature broadleaf crowns rather than
    // extra stems. Keep this in the species scale bounds so tile/frustum padding,
    // attachment hosts and all representations see the same growth distribution.
    if a.layer == Layer::Tree && s.leaf_tint == 1.0 && a.height() > 8.0 {
        s.scale_min *= 1.10;
        s.scale_max *= 1.10;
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
                if a.riparian && a.id == "taro_02" {
                    s.bank_class = 6;
                    s.weight = 1.0;
                    s.scale_min = 0.85;
                    s.scale_max = 1.1;
                    out.push(s);
                }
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
    fn conifer_hues_pack_and_stay_near_the_zone_mean() {
        assert_eq!(conifer_hue("taiwan_banyan_01"), 0);
        let ids = [
            "fir",
            "spruce",
            "hemlock",
            "taiwania",
            "red_cypress",
            "pine_two",
        ];
        let mut mean = [0.0f32; 3];
        for id in ids {
            let h = conifer_hue(id);
            assert_ne!(h, 0, "{id}");
            for (i, m) in mean.iter_mut().enumerate() {
                *m += ((h >> (8 * i)) & 255) as f32 / 100.0 / ids.len() as f32;
            }
        }
        // Far canopy uses CONIFER_RGB alone: the species average must be close.
        assert!(mean.iter().all(|m| (m - 1.0).abs() < 0.05), "{mean:?}");
    }

    #[test]
    fn conifer_tint_matches_wgsl() {
        assert!(
            crate::shaders::COMMON_TYPES
                .contains(&format!("const ZONE_CONIFER_TINT: f32 = {CONIFER_TINT};"))
        );
    }

    /// Conifers only become the canopy above 2800 m; below that they are groves, and the
    /// broadleaf canopy they emerge from has to reach past the start of the transition.
    #[test]
    fn conifer_transition_matches_wgsl() {
        let src = crate::shaders::COMMON_TYPES;
        assert!(src.contains("const ZONE_CONIFER_START: f32 = 2800.0;"));
        assert!(src.contains("const ZONE_CONIFER_FULL: f32 = 3050.0;"));
        assert!((2800.0..3050.0).contains(&BROADLEAF_CANOPY_TOP));
        assert!(is_conifer("taiwan_red_cypress_01") && !is_conifer("taiwan_dominant_02"));
    }

    /// Plants must not vanish when the camera stands inside or hovers over them: the
    /// coverage function used to fade every non-tree plant out within 0.8 radii of the
    /// camera (horizontally), which removed ferns and shrubs under a close-up camera.
    #[test]
    fn coverage_has_no_camera_proximity_fade() {
        let src = crate::shaders::VEG_COMMON;
        // T53: the pixel ramp lives in `mesh_coverage`; `vegetation_coverage` wraps it.
        let start = src.find("fn mesh_coverage").unwrap();
        let body = &src[start..start + src[start..].find("\n}").unwrap()];
        assert!(!body.contains("camera.xy"), "{body}");
        assert!(body.trim_end().ends_with("return far;"), "{body}");
    }

    #[test]
    fn attachment_capacity_covers_host_quotas() {
        let t = layer_config(Layer::Tree);
        let u = layer_config(Layer::Understory);
        let g = layer_config(Layer::Groundcover);
        assert!(u.capacity >= u.cells * u.cells + 3 * t.cells * t.cells);
        // The shader permits a rock epiphyte only for every eighth ground cell.
        assert!(g.capacity >= g.cells * g.cells + (g.cells * g.cells).div_ceil(8));
    }

    #[test]
    fn tree_grid_resolves_hillside_surface_density() {
        let tree = layer_config(Layer::Tree);
        let candidates = (tree.cells * tree.cells) as f32;
        assert!(candidates / (TILE_SIZE * TILE_SIZE) >= 2.0 * tree.target_density);
        assert!(tree.capacity >= tree.cells * tree.cells);
    }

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

    fn bamboo_asset() -> VegAsset {
        VegAsset {
            id: "taiwan_arrow_bamboo_01".into(),
            kind: "groundcover".into(),
            layer: Layer::Understory,
            density_per_m2: 0.9,
            riparian: false,
            elevation: Some([2400.0, 3800.0]),
            elevation_fade_m: Some(175.0),
            moisture_preference: Some([0.15, 0.85]),
            bounds_min: Default::default(),
            bounds_max: glam::Vec3::Z * 2.0,
            sphere: [0.0; 4],
            lods: vec![],
            first_vertex: 0,
            vertex_count: 0,
            path: Default::default(),
            texture_base: 0,
            near_lods: 0,
            clod_first: 0,
            clod_count: 0,
            clod_bound_radius: 0.0,
            clod_replaces_v1_opaque: false,
        }
    }

    #[test]
    fn bank_herb_variants_share_the_family_weight() {
        for (id, kind, class) in [
            ("riparian_reed", "grass", 4),
            ("riparian_sword_fern", "fern", 5),
        ] {
            let mut asset = VegAsset {
                id: id.into(),
                kind: kind.into(),
                riparian: true,
                density_per_m2: 0.18,
                ..bamboo_asset()
            };
            assert_eq!(rule(&asset).weight, 1.0);
            asset.density_per_m2 = 0.06;
            let mut sum = 0.0;
            for suffix in ["", "_02", "_03"] {
                asset.id = format!("{id}{suffix}");
                let herb = rule(&asset);
                assert_eq!(herb.bank_class, class);
                sum += herb.weight;
            }
            assert!((sum - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn arrow_bamboo_prefers_open_meadows_to_closed_forest() {
        let bamboo = rule(&bamboo_asset());
        // Endpoints of the shade factor in veg_scatter::suitability.
        let shaded = 0.5 * (bamboo.shade + 1.0);
        let weight = |light| bamboo.weight * (0.97 * light + 0.03);
        let meadow = weight(1.0 - shaded);
        assert!((1.0..1.5).contains(&meadow));
        assert!(weight(shaded) < 0.6 * meadow);
        assert!(bamboo.grassland * meadow < weight(shaded));
        assert!(bamboo.clump_scale > 16.0);
        assert!(bamboo.mid_layer < 0.0);
    }

    #[test]
    fn grass_slope_species_roles() {
        let wgsl = crate::shaders::veg_scatter();
        assert!(wgsl.contains("suit *= mix(1.0, sp.grassland, grass)"));
        let u = Layer::Understory;
        let w = |kind, id| grassland_weight(u, kind, id, false);
        assert_eq!(w("grass", "miscanthus_bloom"), GRASSLAND_SILVERGRASS);
        assert_eq!(w("groundcover", "taiwan_arrow_bamboo_01"), 0.12);
        assert_eq!(w("rock", "floor_moss_rock"), 1.0);
        // T57: no woody understorey in the core of a grass slope.
        for (kind, id) in [
            ("medium_tree", "taiwan_sapling_01"),
            ("medium_tree", "taiwan_shade_tree_01"),
            ("medium_tree", "areca_palm_01"),
            ("shrub", "elderberry_03"),
            ("groundcover", "taiwan_juniper_01"),
            ("groundcover", "taiwan_rhododendron_01"),
        ] {
            assert_eq!(w(kind, id), 0.0, "{id}");
        }
        assert_eq!(w("fern", "fern_04"), 0.12);
        assert_eq!(grassland_weight(Layer::Tree, "hero", "x", false), 1.0);
        assert_eq!(grassland_weight(u, "medium_tree", "x", true), 1.0);
        assert!(wgsl.contains("* (1.0 - grassland);"), "treeless grass core");
    }
}
