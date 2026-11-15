//! 程序化林間小徑：一條穿過 ground 視角位置、沿等高線蜿蜒的解析曲線。
//! 地形著色、GPU 散佈與相機 preset 共用同一條曲線（`shaders/common_types.wgsl` 的
//! `trail_distance` 與這裡的 [`Trail::offset`] 必須是同一個函式）。

use glam::Vec2;

/// 小徑在中心點兩側延伸的長度（公尺）；超出後淡出。
pub const TRAIL_HALF_LENGTH: f32 = 420.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trail {
    /// 曲線參數 s = 0 的參考點（世界 xy，公尺）。
    pub center: Vec2,
    /// 小徑的大方向（單位向量）。
    pub dir: Vec2,
}

impl Trail {
    /// 由地形決定：通過林內的 ground 點，方向取該處的等高線方向（橫切坡面）。
    pub fn for_terrain(t: &forest_terrain::Terrain) -> Self {
        let center = crate::presets::ground_spot(t);
        let d = 6.0;
        let grad = Vec2::new(
            t.height_at(center.x + d, center.y) - t.height_at(center.x - d, center.y),
            t.height_at(center.x, center.y + d) - t.height_at(center.x, center.y - d),
        );
        let mut dir = if grad.length() > 1e-3 {
            grad.perp().normalize()
        } else {
            Vec2::X
        };
        // 兩個方向中選前方 60 m 高度變化較小的。
        let cost = |v: Vec2| {
            let q = center + v * 60.0;
            (t.height_at(q.x, q.y) - t.height_at(center.x, center.y)).abs()
        };
        if cost(-dir) < cost(dir) {
            dir = -dir;
        }
        Self { center, dir }
    }

    /// 側向偏移（公尺）與其對 s 的導數。與 WGSL `trail_offset` 相同。
    pub fn offset(s: f32) -> (f32, f32) {
        let f = 9.0 * (s * 0.021 + 0.7).sin()
            + 4.0 * (s * 0.057 + 2.1).sin()
            + 1.2 * (s * 0.17 + 4.0).sin();
        let df = 9.0 * 0.021 * (s * 0.021 + 0.7).cos()
            + 4.0 * 0.057 * (s * 0.057 + 2.1).cos()
            + 1.2 * 0.17 * (s * 0.17 + 4.0).cos();
        (f, df)
    }

    /// 曲線上參數 s（沿 `dir` 的公尺數）的世界座標。
    pub fn point(&self, s: f32) -> Vec2 {
        self.center + self.dir * s + self.dir.perp() * Self::offset(s).0
    }

    /// 世界座標到小徑中心線的近似距離（公尺）。
    pub fn distance(&self, p: Vec2) -> f32 {
        let q = p - self.center;
        let s = q.dot(self.dir);
        let (f, df) = Self::offset(s);
        let d = (q.dot(self.dir.perp()) - f).abs() / (1.0 + df * df).sqrt();
        d + (s.abs() - TRAIL_HALF_LENGTH).max(0.0)
    }

    pub fn gpu(&self) -> [f32; 4] {
        [self.center.x, self.center.y, self.dir.x, self.dir.y]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_lie_on_trail() {
        let t = Trail {
            center: Vec2::new(100.0, 200.0),
            dir: Vec2::new(0.6, 0.8),
        };
        for i in -20..=20 {
            let s = i as f32 * 13.0;
            assert!(t.distance(t.point(s)) < 1e-2);
            let side = t.point(s) + t.dir.perp() * 5.0;
            let d = t.distance(side);
            assert!(d > 3.5 && d <= 5.01, "{d}");
        }
        assert!(t.distance(t.point(TRAIL_HALF_LENGTH + 50.0)) > 49.0);
    }
}
