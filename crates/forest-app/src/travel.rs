//! F2 快速旅行：啟動時依地形、步道、植物帶算出一組視角，在清單中點選即瞬移。
//!
//! 視角依目前的 `--base-elevation` 計算（植物帶在啟動時固定），所以「芒草草坡」
//! 「高海拔針葉林」等點會跟著換。找不到的類別（例如該海拔沒有草坡）就不列出。

use forest_render::CameraPreset;
use forest_render::trail::Trail;
use forest_render::tuning::MicroReliefTuning;
use forest_render::zones::ZoneMap;
use forest_terrain::Terrain;
use forest_terrain::water::Water;
use glam::{Vec2, Vec3};

#[derive(Clone, Debug)]
pub enum Target {
    /// 內建 benchmark preset（數字鍵 1–6 的同一組）。
    Preset(CameraPreset),
    Spot {
        position: Vec3,
        look: Vec3,
    },
}

#[derive(Clone, Debug)]
pub struct Viewpoint {
    pub group: &'static str,
    pub name: String,
    pub target: Target,
}

const EYE: f32 = 1.6;
/// 搜尋格距（公尺）。8 km 地圖約 6.4 萬點，啟動時數十毫秒。
const STEP: f32 = 32.0;

struct Sample {
    p: Vec2,
    h: f32,
    elevation: f32,
    grass: f32,
    forest: f32,
    slope: f32,
}

pub fn viewpoints(
    terrain: &Terrain,
    trail: &Trail,
    water: Option<&Water>,
    zones: &ZoneMap,
    relief: MicroReliefTuning,
) -> Vec<Viewpoint> {
    let mut out = Vec::new();
    let presets = [
        (CameraPreset::Ground, "地面步道（1）"),
        (CameraPreset::Mid, "中景（2）"),
        (CameraPreset::Aerial, "高空鳥瞰（3）"),
        (CameraPreset::Closeup, "近景葉片（4）"),
        (CameraPreset::River, "溪流（5）"),
        (CameraPreset::Lake, "湖泊（6）"),
    ];
    for (p, name) in presets {
        if water.is_none() && matches!(p, CameraPreset::River | CameraPreset::Lake) {
            continue;
        }
        out.push(Viewpoint {
            group: "基準視角",
            name: name.to_owned(),
            target: Target::Preset(p),
        });
    }

    let e = terrain.extent_m();
    let surface = |p: Vec2| {
        forest_render::micro_relief::ground_height_tuned(terrain, trail, water, p, relief)
    };
    let h = |p: Vec2| terrain.height_at(p.x, p.y);
    let elevation = |p: Vec2| zones.base_elevation + h(p) + zones.sample(e, p.into())[0];
    // `above`: eye height above the ground. Dense understorey (arrow bamboo,
    // taro, 2-3 m silvergrass) hides everything from 1.6 m at a random spot.
    let spot_at = |p: Vec2, ahead: Vec2, above: f32| Target::Spot {
        position: p.extend(surface(p) + above),
        look: ahead.extend(surface(ahead) + above * 0.8),
    };
    let eye_spot = |p: Vec2, ahead: Vec2| spot_at(p, ahead, EYE);

    // 步道：沿線四段，各自看向前方 15 m。
    if trail.source.points.len() > 1 {
        let length = trail.length();
        for (k, f) in [0.15f32, 0.35, 0.65, 0.85].into_iter().enumerate() {
            let s = length * f;
            let p = trail.point(s);
            out.push(Viewpoint {
                group: "步道",
                name: format!("步道第 {} 段（{:.0} m）", k + 1, elevation(p)),
                target: eye_spot(p, trail.point(s + 15.0)),
            });
        }
    }

    let samples = sample_grid(terrain, trail, zones);

    // 芒草草坡：草坡核心點中，周圍 ±2 格也是核心最多的（最大片的那一塊）。
    let core: Vec<&Sample> = samples.iter().filter(|s| s.grass > 0.95).collect();
    if let Some(center) = core
        .iter()
        .max_by_key(|s| {
            core.iter()
                .filter(|o| o.p.distance(s.p) < STEP * 2.5)
                .count()
        })
        .copied()
    {
        let down = downhill(terrain, center.p);
        out.push(Viewpoint {
            group: "植物帶",
            name: format!("芒草草坡：草叢上方（{:.0} m）", center.elevation),
            target: spot_at(center.p, center.p + down * 40.0, 3.2),
        });
        // 從坡上方往下看整片草坡。
        let back = center.p - down * 90.0;
        out.push(Viewpoint {
            group: "植物帶",
            name: format!("芒草草坡：坡上俯瞰（{:.0} m）", center.elevation),
            target: Target::Spot {
                position: back.extend(h(back).max(center.h) + 35.0),
                look: center.p.extend(center.h),
            },
        });
    }
    // 步道穿過草坡的那一段。
    if trail.source.points.len() > 1 {
        let length = trail.length();
        let mut s = 0.0;
        while s < length {
            let p = trail.point(s);
            let z = zones.sample(e, p.into());
            if forest_render::zones::grassland(elevation(p), z[1], z[0], 0.0, p.into()) > 0.6 {
                out.push(Viewpoint {
                    group: "植物帶",
                    name: format!("步道旁芒草（{:.0} m）", elevation(p)),
                    target: eye_spot(p, trail.point(s + 15.0)),
                });
                break;
            }
            s += 8.0;
        }
    }

    // 森林：林木密、坡緩、非草坡的點，取等效海拔最高與最低者。
    let forest = |s: &&Sample| s.forest > 0.6 && s.grass < 0.05 && s.slope < 0.6;
    let by_elevation = |a: &&Sample, b: &&Sample| a.elevation.total_cmp(&b.elevation);
    if let Some(s) = samples.iter().filter(forest).max_by(by_elevation) {
        out.push(Viewpoint {
            group: "植物帶",
            name: format!("高海拔森林，離地 6 m（{:.0} m）", s.elevation),
            target: spot_at(s.p, s.p + downhill(terrain, s.p) * 25.0, 6.0),
        });
    }
    if let Some(s) = samples.iter().filter(forest).min_by(by_elevation) {
        out.push(Viewpoint {
            group: "植物帶",
            name: format!("低海拔森林，離地 6 m（{:.0} m）", s.elevation),
            target: spot_at(s.p, s.p + downhill(terrain, s.p).perp() * 25.0, 6.0),
        });
    }

    // 地形：最高峰、最陡處、林冠上方。
    if let Some(peak) = samples.iter().max_by(|a, b| a.h.total_cmp(&b.h)) {
        let center = Vec2::splat(e * 0.5);
        let dir = (center - peak.p).normalize_or(Vec2::X);
        let target = peak.p + dir * 1500.0;
        out.push(Viewpoint {
            group: "地形",
            name: format!("最高峰眺望（{:.0} m）", peak.elevation),
            target: Target::Spot {
                // Above the summit forest's crowns.
                position: peak.p.extend(surface(peak.p) + 45.0),
                look: target.extend(h(target).max(peak.h - 150.0)),
            },
        });
    }
    if let Some(cliff) = samples.iter().max_by(|a, b| a.slope.total_cmp(&b.slope)) {
        // 站在坡腳對面 250 m、同高處看整面陡坡。
        let down = downhill(terrain, cliff.p);
        let p = cliff.p + down * 250.0;
        out.push(Viewpoint {
            group: "地形",
            name: format!("最陡山壁（坡度 {:.0}°）", cliff.slope.atan().to_degrees()),
            target: Target::Spot {
                position: p.extend(h(p).max(cliff.h) + 20.0),
                look: cliff.p.extend(cliff.h),
            },
        });
    }
    // Above the canopy: of the dense forest samples (every 4th) and eight
    // headings each, the pair whose terrain rises least above the eye within
    // 1.5 km -- an open view across the crowns, not into a valley wall.
    let headings: Vec<Vec2> = (0..8)
        .map(|k| Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_4).rotate(Vec2::X))
        .collect();
    let rise = |p: Vec2, eye: f32, d: Vec2| {
        (1..=15)
            .map(|i| h(p + d * (i as f32 * 100.0)) - eye)
            .fold(f32::MIN, f32::max)
    };
    let open = samples
        .iter()
        .filter(|s| s.forest > 0.8 && s.grass < 0.05)
        .step_by(4)
        .flat_map(|s| headings.iter().map(move |d| (s, *d)))
        .min_by(|a, b| rise(a.0.p, a.0.h + 70.0, a.1).total_cmp(&rise(b.0.p, b.0.h + 70.0, b.1)));
    if let Some((s, along)) = open {
        let eye = s.h + 70.0;
        let ahead = s.p + along * 800.0;
        out.push(Viewpoint {
            group: "地形",
            name: "林冠上方 70 m".to_owned(),
            target: Target::Spot {
                position: s.p.extend(eye),
                look: ahead.extend(h(ahead) + 20.0),
            },
        });
    }
    // 另外兩個方向的高空鳥瞰（基準鳥瞰從西南看）。
    let max_h = terrain.heights.iter().copied().fold(f32::MIN, f32::max);
    for (name, dir) in [
        ("高空鳥瞰：東北", Vec2::new(0.8, 0.6)),
        ("高空鳥瞰：西北", Vec2::new(-0.8, 0.6)),
    ] {
        let center = Vec2::splat(e * 0.5);
        let p = center + dir * e * 0.45;
        let target = center - dir * e * 0.25;
        out.push(Viewpoint {
            group: "地形",
            name: name.to_owned(),
            target: Target::Spot {
                position: p.extend(max_h + 560.0),
                look: target.extend(h(target)),
            },
        });
    }
    out
}

fn sample_grid(terrain: &Terrain, trail: &Trail, zones: &ZoneMap) -> Vec<Sample> {
    let e = terrain.extent_m();
    let s = terrain.meters_per_texel;
    // 步道外框：只有框附近才需要精確的步道距離。
    let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
    for q in &trail.source.points {
        lo = lo.min(Vec2::new(q[0], q[1]));
        hi = hi.max(Vec2::new(q[0], q[1]));
    }
    let mut out = Vec::new();
    let mut y = e * 0.05;
    while y < e * 0.95 {
        let mut x = e * 0.05;
        while x < e * 0.95 {
            let p = Vec2::new(x, y);
            let h = terrain.height_at(x, y);
            let z = zones.sample(e, [x, y]);
            let elevation = zones.base_elevation + h + z[0];
            let near_trail =
                p.cmpge(lo - Vec2::splat(40.0)).all() && p.cmple(hi + Vec2::splat(40.0)).all();
            let td = if near_trail {
                trail.source.nearest([x, y]).map_or(f32::INFINITY, |n| n.0)
            } else {
                f32::INFINITY
            };
            let grass = forest_render::zones::grassland(elevation, z[1], z[0], td, [x, y]);
            let ix = ((x / s) as u32).min(terrain.size - 1);
            let iy = ((y / s) as u32).min(terrain.size - 1);
            let forest = terrain.scatter_masks[(iy * terrain.size + ix) as usize][0] as f32 / 255.0;
            let d = 4.0;
            let slope = Vec2::new(
                terrain.height_at(x + d, y) - terrain.height_at(x - d, y),
                terrain.height_at(x, y + d) - terrain.height_at(x, y - d),
            )
            .length()
                / (2.0 * d);
            out.push(Sample {
                p,
                h,
                elevation,
                grass,
                forest,
                slope,
            });
            x += STEP;
        }
        y += STEP;
    }
    out
}

/// 水平方向的下坡單位向量（平地時給 +X）。
fn downhill(terrain: &Terrain, p: Vec2) -> Vec2 {
    let d = 6.0;
    let g = Vec2::new(
        terrain.height_at(p.x + d, p.y) - terrain.height_at(p.x - d, p.y),
        terrain.height_at(p.x, p.y + d) - terrain.height_at(p.x, p.y - d),
    );
    (-g).normalize_or(Vec2::X)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewpoints_stand_above_the_ground_and_look_somewhere() {
        let p = forest_terrain::TerrainParams {
            size: 512,
            ..Default::default()
        };
        let t = forest_terrain::generate(&p);
        let trail = Trail::default();
        let layers = forest_terrain::zones::elevation_layers(&t, 1900.0, p.seed);
        let zones = ZoneMap::build(&t, &layers, p.seed);
        let list = viewpoints(&t, &trail, None, &zones, MicroReliefTuning::default());
        // Four presets without water, then the computed spots.
        assert!(list.len() > 6, "{list:?}");
        for v in &list {
            if let Target::Spot { position, look } = v.target {
                let g = t.height_at(position.x, position.y);
                assert!(position.z > g + 1.0, "{} below ground", v.name);
                assert!(position.distance(look) > 1.0, "{} looks at itself", v.name);
                assert!(position.is_finite() && look.is_finite(), "{}", v.name);
            }
        }
    }
}
