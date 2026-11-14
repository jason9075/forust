//! Benchmark 相機 preset：由地形高度與遮罩決定，相同地形必得相同相機。

use glam::Vec2;

use crate::camera::Camera;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraPreset {
    /// 地面、茂密森林處、人眼高度。
    Ground,
    /// 中景：林冠上方數十公尺，看向谷地。
    Mid,
    /// 高空鳥瞰：俯視整片地形。
    Aerial,
}

impl CameraPreset {
    pub const ALL: [CameraPreset; 3] = [Self::Ground, Self::Mid, Self::Aerial];

    pub fn name(self) -> &'static str {
        match self {
            Self::Ground => "ground",
            Self::Mid => "mid",
            Self::Aerial => "aerial",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == s)
    }

    pub fn camera(self, t: &forest_terrain::Terrain) -> Camera {
        let e = t.extent_m();
        let h = |p: Vec2| t.height_at(p.x, p.y);
        let ground = ground_spot(t);
        let mut cam = Camera::default();
        match self {
            Self::Ground => {
                let yaw = open_direction(t, ground, 150.0);
                cam.position = ground.extend(h(ground) + 1.7);
                cam.yaw = yaw;
                cam.pitch = (-3.0f32).to_radians();
            }
            Self::Mid => {
                // 從高處約 380 m 外俯視地形中央附近最大的空地：看得到林緣與空地。
                let target = clearing_spot(t);
                let mut best = (f32::MIN, target);
                for k in 0..12 {
                    let dir =
                        Vec2::from_angle(k as f32 / 12.0 * std::f32::consts::TAU).rotate(Vec2::X);
                    let p =
                        (target + dir * 380.0).clamp(Vec2::splat(0.05 * e), Vec2::splat(0.95 * e));
                    if h(p) > best.0 {
                        best = (h(p), p);
                    }
                }
                let p = best.1;
                let peak = (0..=10)
                    .map(|i| h(p.lerp(target, i as f32 / 10.0)))
                    .fold(f32::MIN, f32::max);
                cam.position = p.extend(peak.max(h(p)) + 55.0);
                cam.look_at(target.extend(h(target)));
                cam.pitch = cam.pitch.min((-6.0f32).to_radians());
            }
            Self::Aerial => {
                let center = Vec2::splat(e * 0.5);
                let max_h = t.heights.iter().copied().fold(f32::MIN, f32::max);
                let dir = Vec2::new(-0.8, -0.6);
                let p = center + dir * e * 0.45;
                cam.position = p.extend(max_h + 560.0);
                // 看向中心再過去一些，畫面上方保留地平線。
                let target = center - dir * e * 0.25;
                cam.look_at(target.extend(h(target)));
            }
        }
        cam
    }
}

/// 地形中央區域中，周圍樹密度最高且坡度平緩的點。
fn ground_spot(t: &forest_terrain::Terrain) -> Vec2 {
    let e = t.extent_m();
    let step = e / 48.0;
    let mut best = (f32::MIN, Vec2::splat(e * 0.5));
    let mask = |p: Vec2| -> f32 {
        let s = t.meters_per_texel;
        let x = ((p.x / s) as u32).min(t.size - 1);
        let y = ((p.y / s) as u32).min(t.size - 1);
        t.scatter_masks[(y * t.size + x) as usize][0] as f32 / 255.0
    };
    for iy in 0..=16 {
        for ix in 0..=16 {
            let p = Vec2::new(e * 0.3 + ix as f32 * step, e * 0.3 + iy as f32 * step);
            let mut dens = 0.0;
            for k in 0..8 {
                let o =
                    Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_4).rotate(Vec2::X) * 30.0;
                dens += mask(p + o);
            }
            let d = 2.0;
            let slope = Vec2::new(
                t.height_at(p.x + d, p.y) - t.height_at(p.x - d, p.y),
                t.height_at(p.x, p.y + d) - t.height_at(p.x, p.y - d),
            )
            .length()
                / (2.0 * d);
            // 偏好中央：同分時距中心較近者勝。
            let center_pen = p.distance(Vec2::splat(e * 0.5)) / e * 0.5;
            let score = dens / 8.0 + mask(p) - slope * 3.0 - center_pen;
            if score > best.0 {
                best = (score, p);
            }
        }
    }
    best.1
}

/// 地形中央區域中，周圍空地程度（`clearing_openness`）最高的點。
fn clearing_spot(t: &forest_terrain::Terrain) -> Vec2 {
    let e = t.extent_m();
    let open = |p: Vec2| -> f32 {
        let s = t.meters_per_texel;
        let x = ((p.x / s).max(0.0) as u32).min(t.size - 1);
        let y = ((p.y / s).max(0.0) as u32).min(t.size - 1);
        t.clearing_openness
            .get((y * t.size + x) as usize)
            .copied()
            .unwrap_or(0.0)
    };
    let mut best = (f32::MIN, Vec2::splat(e * 0.5));
    for iy in 0..=24 {
        for ix in 0..=24 {
            let p = Vec2::new(
                e * 0.25 + ix as f32 * e / 48.0,
                e * 0.25 + iy as f32 * e / 48.0,
            );
            let mut o = open(p);
            for k in 0..8 {
                o += open(
                    p + Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_4).rotate(Vec2::X)
                        * 35.0,
                );
            }
            let score = o / 9.0 - p.distance(Vec2::splat(e * 0.5)) / e * 0.3;
            if score > best.0 {
                best = (score, p);
            }
        }
    }
    best.1
}

/// 從 p 出發、`dist` 公尺外高度變化最小的方向（避免正對山壁）。
fn open_direction(t: &forest_terrain::Terrain, p: Vec2, dist: f32) -> f32 {
    let h0 = t.height_at(p.x, p.y);
    let mut best = (f32::MAX, 0.0);
    for k in 0..16 {
        let yaw = k as f32 / 16.0 * std::f32::consts::TAU;
        let q = p + Vec2::from_angle(yaw).rotate(Vec2::X) * dist;
        let mut cost = (t.height_at(q.x, q.y) - h0).abs();
        // 盡量看向地形內部而不是邊界外。
        let e = t.extent_m();
        if q.x < 0.0 || q.y < 0.0 || q.x > e || q.y > e {
            cost += 1000.0;
        }
        if cost < best.0 {
            best = (cost, yaw);
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_reproducible_and_above_ground() {
        let t = forest_terrain::generate(&forest_terrain::TerrainParams {
            size: 256,
            ..Default::default()
        });
        for p in CameraPreset::ALL {
            let a = p.camera(&t);
            let b = p.camera(&t);
            assert_eq!(a, b);
            let g = t.height_at(a.position.x, a.position.y);
            assert!(a.position.z > g + 1.0, "{} 相機在地面下", p.name());
            assert_eq!(CameraPreset::parse(p.name()), Some(p));
        }
        let aerial = CameraPreset::Aerial.camera(&t);
        assert!(aerial.pitch < -0.2);
    }
}
