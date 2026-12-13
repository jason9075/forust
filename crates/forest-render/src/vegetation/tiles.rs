//! 相機周圍的 tile 視窗與 slot 配置。CPU 只在相機跨 tile 時搬動 slot（工作量 = 視窗大小，與實例數無關）。

use std::collections::HashMap;

/// 一層的視窗：以相機所在 tile 為中心、半徑 `radius` 個 tile 的正方形。
pub struct TileWindow {
    pub radius: i32,
    pub tiles_per_side: i32,
    slots: HashMap<(i32, i32), u32>,
    free: Vec<u32>,
    center: Option<(i32, i32)>,
}

impl TileWindow {
    /// `tiles_per_side`：地形每邊 tile 數（只在地形範圍內配置）。
    pub fn new(radius: i32, tiles_per_side: i32) -> Self {
        let n = (2 * radius + 1) * (2 * radius + 1);
        Self {
            radius,
            tiles_per_side,
            slots: HashMap::new(),
            free: (0..n as u32).rev().collect(),
            center: None,
        }
    }

    pub fn slot_count(&self) -> u32 {
        ((2 * self.radius + 1) * (2 * self.radius + 1)) as u32
    }

    /// 移動中心；回傳需要（重新）生成的 (tile, slot)。被移出視窗的 tile 的 slot 會被重用。
    pub fn update(&mut self, center: (i32, i32)) -> Vec<((i32, i32), u32)> {
        if self.center == Some(center) {
            return Vec::new();
        }
        self.center = Some(center);
        let r = self.radius;
        let inside = |t: &(i32, i32)| {
            (t.0 - center.0).abs() <= r
                && (t.1 - center.1).abs() <= r
                && t.0 >= 0
                && t.1 >= 0
                && t.0 < self.tiles_per_side
                && t.1 < self.tiles_per_side
        };
        let leaving: Vec<_> = self.slots.keys().filter(|t| !inside(t)).copied().collect();
        for t in leaving {
            let s = self.slots.remove(&t).unwrap();
            self.free.push(s);
        }
        let mut out = Vec::new();
        for y in center.1 - r..=center.1 + r {
            for x in center.0 - r..=center.0 + r {
                let t = (x, y);
                if !inside(&t) || self.slots.contains_key(&t) {
                    continue;
                }
                let s = self.free.pop().expect("視窗 slot 數足夠");
                self.slots.insert(t, s);
                out.push((t, s));
            }
        }
        out
    }

    pub(super) fn slot_at(&self, tile: (i32, i32)) -> Option<u32> {
        self.slots.get(&tile).copied()
    }

    pub(super) fn active_tiles(&self) -> impl Iterator<Item = ((i32, i32), u32)> + '_ {
        self.slots.iter().map(|(&t, &s)| (t, s))
    }

    /// 已配置的 slot 中，沒有對應 tile 的（需要清空）。
    pub fn free_slots(&self) -> &[u32] {
        &self.free
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_moves_incrementally() {
        let mut w = TileWindow::new(2, 64);
        let first = w.update((10, 10));
        assert_eq!(first.len(), 25);
        assert!(w.update((10, 10)).is_empty());
        // 往 +x 移一格：只生成新的一列 5 個 tile，重用離開的 slot。
        let next = w.update((11, 10));
        assert_eq!(next.len(), 5);
        assert!(next.iter().all(|(t, _)| t.0 == 13));
        let mut slots: Vec<u32> = w.slots.values().copied().collect();
        slots.sort();
        slots.dedup();
        assert_eq!(slots.len(), 25, "slot 不重複");
    }

    #[test]
    fn window_clips_to_terrain() {
        let mut w = TileWindow::new(2, 64);
        assert_eq!(w.update((0, 0)).len(), 9);
        assert_eq!(w.free_slots().len(), 16);
        // 跳到遠處：全部重新生成。
        assert_eq!(w.update((40, 40)).len(), 25);
    }
}
