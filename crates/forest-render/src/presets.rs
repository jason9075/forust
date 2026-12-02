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
    /// 0.3–0.5 m from a leaf cluster. Needs the scattered trees, so this starts from
    /// the ground camera and `Renderer::closeup_camera` moves it after one frame.
    Closeup,
    River,
    Lake,
}

impl CameraPreset {
    pub const ALL: [CameraPreset; 6] = [
        Self::Ground,
        Self::Mid,
        Self::Aerial,
        Self::Closeup,
        Self::River,
        Self::Lake,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Ground => "ground",
            Self::Mid => "mid",
            Self::Aerial => "aerial",
            Self::Closeup => "closeup",
            Self::River => "river",
            Self::Lake => "lake",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == s)
    }

    pub fn camera(self, t: &forest_terrain::Terrain) -> Camera {
        self.camera_with_trail(t, &crate::trail::Trail::default())
    }

    pub fn camera_with_trail(
        self,
        t: &forest_terrain::Terrain,
        trail: &crate::trail::Trail,
    ) -> Camera {
        self.camera_with_surface(t, trail, None, Default::default())
    }

    pub fn camera_with_surface(
        self,
        t: &forest_terrain::Terrain,
        trail: &crate::trail::Trail,
        water: Option<&forest_terrain::water::Water>,
        relief: crate::tuning::MicroReliefTuning,
    ) -> Camera {
        let e = t.extent_m();
        let h = |p: Vec2| t.height_at(p.x, p.y);
        let mut cam = Camera::default();
        match self {
            Self::Ground | Self::Closeup | Self::River | Self::Lake => {
                // 站在小徑上、沿小徑往林內看（構圖對齊 in_forest.JPG）。
                let s = trail.camera_distance();
                let p = if trail.source.points.len() > 1 {
                    trail.point(s)
                } else {
                    ground_spot(t)
                };
                let ahead = if trail.source.points.len() > 1 {
                    trail.point(s + 12.0)
                } else {
                    p + Vec2::X * 12.0
                };
                let surface =
                    |p| crate::micro_relief::ground_height_tuned(t, trail, water, p, relief);
                cam.position = p.extend(surface(p) + 1.6);
                cam.look_at(ahead.extend(surface(ahead) + 1.0));
                cam.pitch = cam
                    .pitch
                    .clamp((-12.0f32).to_radians(), (4.0f32).to_radians());
            }
            Self::Mid => {
                // 隨地形尺度退到山腰，朝林冠密集區保留山勢與地平線。
                let target = ground_spot(t);
                let overlook_distance = (e * 0.18).clamp(380.0, 1800.0);
                let mut best = (f32::MIN, target);
                for k in 0..12 {
                    let dir =
                        Vec2::from_angle(k as f32 / 12.0 * std::f32::consts::TAU).rotate(Vec2::X);
                    let p = (target + dir * overlook_distance)
                        .clamp(Vec2::splat(0.05 * e), Vec2::splat(0.95 * e));
                    if h(p) > best.0 {
                        best = (h(p), p);
                    }
                }
                let p = best.1;
                let peak = (0..=10)
                    .map(|i| h(p.lerp(target, i as f32 / 10.0)))
                    .fold(f32::MIN, f32::max);
                cam.position = p.extend(peak.max(h(p)) + 90.0);
                cam.look_at(target.extend(h(target)));
                cam.pitch = cam
                    .pitch
                    .clamp((-18.0f32).to_radians(), (-8.0f32).to_radians());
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
pub(crate) fn ground_spot(t: &forest_terrain::Terrain) -> Vec2 {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_camera_stands_on_carved_polyline_and_looks_along_it() {
        let (t, source, _) = forest_terrain::generate_with_trail(&forest_terrain::TerrainParams {
            size: 512,
            meters_per_texel: 2.0,
            relief_m: 90.0,
            seed: 1,
        });
        let trail = crate::trail::Trail::new(source);
        let c = CameraPreset::Ground.camera_with_trail(&t, &trail);
        let p = c.position.truncate();
        assert!(trail.source.nearest(p.to_array()).unwrap().0 < 0.001);
        assert!(
            (c.position.z - crate::micro_relief::ground_height(&t, &trail, None, p) - 1.6).abs()
                < 0.001
        );
        let ahead = trail.point(trail.camera_distance() + 12.0);
        assert!(
            c.forward()
                .truncate()
                .normalize()
                .dot((ahead - p).normalize())
                > 0.999
        );
    }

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
            let g = crate::micro_relief::ground_height(
                &t,
                &crate::trail::Trail::default(),
                None,
                a.position.truncate(),
            );
            assert!(a.position.z > g + 1.0, "{} 相機在地面下", p.name());
            assert_eq!(CameraPreset::parse(p.name()), Some(p));
        }
        let aerial = CameraPreset::Aerial.camera(&t);
        assert!(aerial.pitch < -0.2);
    }
}
