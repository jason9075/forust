//! CPU 端程序化地形與植被散佈遮罩。純資料、無 GPU 依賴。
//!
//! 座標：Z-up、公尺。`heights[y * size + x]` 對應世界座標
//! `(x * meters_per_texel, y * meters_per_texel)`，原點在地形一角。

/// 地形生成參數。相同參數必須產生逐位元相同的結果（benchmark 可重現）。
#[derive(Clone, Debug)]
pub struct TerrainParams {
    pub seed: u32,
    /// 每邊 texel 數。
    pub size: u32,
    pub meters_per_texel: f32,
    /// 最低點到最高點的大致落差（公尺）。
    pub relief_m: f32,
}

impl Default for TerrainParams {
    fn default() -> Self {
        Self { seed: 1, size: 2048, meters_per_texel: 1.0, relief_m: 220.0 }
    }
}

/// 生成結果。所有圖層都是 `size * size`、row-major。
#[derive(Clone, Debug)]
pub struct Terrain {
    pub size: u32,
    pub meters_per_texel: f32,
    /// 高度（公尺）。
    pub heights: Vec<f32>,
    /// 散佈遮罩，每個 texel 四個 0..=255 的密度：
    /// `[樹, 灌木/蕨類, 草/地被, 裸岩或水邊（不長植被）]`。
    pub scatter_masks: Vec<[u8; 4]>,
}

impl Terrain {
    pub fn extent_m(&self) -> f32 {
        self.size as f32 * self.meters_per_texel
    }

    pub fn height_at_texel(&self, x: u32, y: u32) -> f32 {
        let x = x.min(self.size - 1);
        let y = y.min(self.size - 1);
        self.heights[(y * self.size + x) as usize]
    }

    /// 世界座標 (公尺) 的雙線性取樣高度。
    pub fn height_at(&self, wx: f32, wy: f32) -> f32 {
        let fx = (wx / self.meters_per_texel).clamp(0.0, (self.size - 1) as f32);
        let fy = (wy / self.meters_per_texel).clamp(0.0, (self.size - 1) as f32);
        let (x0, y0) = (fx.floor() as u32, fy.floor() as u32);
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let h = |x, y| self.height_at_texel(x, y);
        let a = h(x0, y0) * (1.0 - tx) + h(x0 + 1, y0) * tx;
        let b = h(x0, y0 + 1) * (1.0 - tx) + h(x0 + 1, y0 + 1) * tx;
        a * (1.0 - ty) + b * ty
    }
}

/// 生成地形。目前是佔位實作（平滑起伏、全域均勻遮罩），API 是穩定契約。
pub fn generate(params: &TerrainParams) -> Terrain {
    let n = params.size as usize;
    let mut heights = vec![0.0f32; n * n];
    let s = params.meters_per_texel;
    let phase = params.seed as f32 * 0.37;
    for y in 0..n {
        for x in 0..n {
            let (wx, wy) = (x as f32 * s, y as f32 * s);
            let h = (wx * 0.004 + phase).sin() * (wy * 0.003).cos() * 0.5
                + (wx * 0.013).sin() * (wy * 0.011 + phase).sin() * 0.15;
            heights[y * n + x] = (h * 0.5 + 0.5) * params.relief_m;
        }
    }
    Terrain {
        size: params.size,
        meters_per_texel: s,
        heights,
        scatter_masks: vec![[160, 120, 220, 0]; n * n],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_and_sized() {
        let p = TerrainParams { size: 64, ..Default::default() };
        let (a, b) = (generate(&p), generate(&p));
        assert_eq!(a.heights, b.heights);
        assert_eq!(a.heights.len(), 64 * 64);
        assert_eq!(a.scatter_masks.len(), 64 * 64);
    }
}
