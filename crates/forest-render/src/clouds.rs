//! 積雲的靜態場：一張可平鋪的貼圖，天空的逐像素 ray march 與地面雲影取樣同一份資料。
//!
//! - R：雲頂高度場（相對雲底的比例 0..1；0 = 無雲）。雲底是平的，雲頂是一團團鼓起的圓頂。
//! - G：花椰菜狀的細節（反相 Worley fbm），侵蝕雲的側面與邊緣。
//! - B：較細的絮狀細節。
//! - A：柔和的天氣覆蓋／邊緣密度。
//!
//! 貼圖在世界中的週期是 [`FIELD_TILE_M`]；G / B 以較小的週期重複取樣。

use rayon::prelude::*;

/// 高度場貼圖邊長（texel）。
pub const FIELD_SIZE: u32 = 1024;
/// 高度場在世界中的平鋪週期（公尺）。與 `shaders/clouds.wgsl` 的 `CLOUD_TILE` 相同（有測試比對）。
pub const FIELD_TILE_M: f32 = 32_000.0;
/// 有雲的面積比例（高度場 > 0）。
pub const COVERAGE: f32 = 0.40;

fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as u32).wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(2_246_822_519));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

fn hash01(x: i32, y: i32, seed: u32) -> f32 {
    (hash(x, y, seed) & 0x00ff_ffff) as f32 / 16_777_216.0
}

/// 週期為 `period` 個 cell 的梯度噪聲，約 -1..1。
fn perlin(x: f32, y: f32, period: i32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let grad = |cx: i32, cy: i32, dx: f32, dy: f32| {
        let a = hash01(cx.rem_euclid(period), cy.rem_euclid(period), seed) * std::f32::consts::TAU;
        (a.cos() * dx + a.sin() * dy) * std::f32::consts::SQRT_2
    };
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (u, v) = (fade(fx), fade(fy));
    let a = grad(xi, yi, fx, fy);
    let b = grad(xi + 1, yi, fx - 1.0, fy);
    let c = grad(xi, yi + 1, fx, fy - 1.0);
    let d = grad(xi + 1, yi + 1, fx - 1.0, fy - 1.0);
    (a + (b - a) * u) + ((c + (d - c) * u) - (a + (b - a) * u)) * v
}

/// 週期為 `period` 個 cell 的 Worley 噪聲：到最近特徵點距離的平方，0..1。
fn worley(x: f32, y: f32, period: i32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let mut best = f32::MAX;
    for oy in -1..=1 {
        for ox in -1..=1 {
            let (cx, cy) = (xi + ox, yi + oy);
            let (wx, wy) = (cx.rem_euclid(period), cy.rem_euclid(period));
            let px = cx as f32 + hash01(wx, wy, seed);
            let py = cy as f32 + hash01(wx, wy, seed ^ 0x9e37_79b9);
            best = best.min((px - x).powi(2) + (py - y).powi(2));
        }
    }
    // 1 - d²：特徵點處是圓頂而不是尖錐。回傳「到圓頂的落差」0..1。
    best.min(1.0)
}

fn fbm(
    u: f32,
    v: f32,
    base: i32,
    octaves: u32,
    seed: u32,
    f: fn(f32, f32, i32, u32) -> f32,
) -> f32 {
    let (mut sum, mut amp, mut norm, mut period) = (0.0, 1.0, 0.0, base);
    for o in 0..octaves {
        sum += f(u * period as f32, v * period as f32, period, seed + o * 101) * amp;
        norm += amp;
        amp *= 0.5;
        period *= 2;
    }
    sum / norm
}

/// 直方圖等化成 0..1 的均勻分佈（之後的門檻值就等於覆蓋率）。
fn equalize(values: &mut [f32]) {
    let mut order: Vec<u32> = (0..values.len() as u32).collect();
    order.sort_unstable_by(|&a, &b| values[a as usize].total_cmp(&values[b as usize]));
    let n = (values.len() - 1).max(1) as f32;
    for (rank, &i) in order.iter().enumerate() {
        values[i as usize] = rank as f32 / n;
    }
}

/// 與覆蓋率無關的噪聲場：算一次，之後改覆蓋率只需重跑便宜的 [`CloudSource::field`]。
pub struct CloudSource {
    size: u32,
    cover: Vec<f32>,
    /// `cover` 由小到大排序（覆蓋率 → 門檻值）。
    sorted: Vec<f32>,
    billow: Vec<f32>,
    detail: Vec<f32>,
    wisps: Vec<f32>,
}

impl CloudSource {
    pub fn new(size: u32) -> Self {
        let n = size as usize;
        let coord = |i: usize| ((i % n) as f32 / n as f32, (i / n) as f32 / n as f32);
        let map = |f: &(dyn Fn(f32, f32) -> f32 + Sync)| -> Vec<f32> {
            (0..n * n)
                .into_par_iter()
                .map(|i| {
                    let (u, v) = coord(i);
                    f(u, v)
                })
                .collect()
        };
        // Weather spans 2–16 km; finer fields break it into irregular banks and
        // scattered fragments. No feature-cell centres or fixed number of puffs.
        let cover = map(&|u, v| {
            fbm(u, v, 2, 3, 901, perlin) * 0.40
                + fbm(u, v, 7, 4, 117, perlin) * 0.38
                + fbm(u, v, 21, 3, 119, perlin) * 0.22
        });
        // Rounded, irregularly sized lobes (jittered Worley domes over three octaves):
        // the cloud top is a pile of domes, the gaps between them stay as a low grey deck.
        let mut billow = map(&|u, v| 1.0 - fbm(u, v, 13, 3, 311, worley));
        equalize(&mut billow);
        let mut sorted = cover.clone();
        sorted.par_sort_unstable_by(f32::total_cmp);
        let mut detail = map(&|u, v| 1.0 - fbm(u, v, 6, 4, 47, worley));
        equalize(&mut detail);
        let mut wisps = map(&|u, v| fbm(u, v, 12, 4, 71, perlin));
        equalize(&mut wisps);
        Self {
            size,
            cover,
            sorted,
            billow,
            detail,
            wisps,
        }
    }

    /// `coverage`（有雲的面積比例 0..1）下的 RGBA8 雲場（row-major）。
    pub fn field(&self, coverage: f32) -> Vec<[u8; 4]> {
        let n = self.size as usize;
        let last = self.sorted.len() - 1;
        let rank = (self.sorted.len() as f32 * (1.0 - coverage.clamp(0.0, 1.0))) as usize;
        // 覆蓋率 0：門檻在最大值之上，整張沒有雲。
        let threshold = if rank > last {
            f32::MAX
        } else {
            self.sorted[rank]
        };
        (0..n * n)
            .into_par_iter()
            .map(|i| {
                let (u, v) = ((i % n) as f32 / n as f32, (i / n) as f32 / n as f32);
                let d = (self.cover[i] - threshold).max(0.0);
                let dome = (d / 0.16).clamp(0.0, 1.0).sqrt();
                let depth = (0.5 + perlin(u * 3.0, v * 3.0, 3, 701)).clamp(0.0, 1.0);
                let lobe = self.billow[i] * self.billow[i];
                let h = dome * (0.16 + 0.84 * lobe * (0.45 + 0.55 * depth));
                let opacity = (d / 0.055).clamp(0.0, 1.0);
                let opacity = opacity * opacity * (3.0 - 2.0 * opacity);
                let q = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
                [q(h), q(self.detail[i]), q(self.wisps[i]), q(opacity)]
            })
            .collect()
    }

    /// 把 `coverage` 的雲場（含 mip）寫進 `texture`。
    pub fn upload(&self, queue: &wgpu::Queue, texture: &wgpu::Texture, coverage: f32) {
        let mips = mip_chain(self.field(coverage), self.size);
        for (level, data) in mips.iter().enumerate() {
            let w = (self.size >> level).max(1);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(data),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: Some(w),
                },
                wgpu::Extent3d {
                    width: w,
                    height: w,
                    depth_or_array_layers: 1,
                },
            );
        }
    }
}

/// 產生 `size`² 的 RGBA8 雲場（row-major），預設覆蓋率。
#[cfg_attr(not(test), allow(dead_code))]
pub fn cloud_field(size: u32) -> Vec<[u8; 4]> {
    CloudSource::new(size).field(COVERAGE)
}

/// 2×2 平均的 mip chain（含第 0 級）。
pub fn mip_chain(base: Vec<[u8; 4]>, size: u32) -> Vec<Vec<[u8; 4]>> {
    let mut mips = vec![base];
    let mut n = size as usize;
    while n > 1 {
        let m = n / 2;
        let src = mips.last().unwrap();
        let mut out = Vec::with_capacity(m * m);
        for y in 0..m {
            for x in 0..m {
                let mut acc = [0u32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let t = src[(y * 2 + dy) * n + x * 2 + dx];
                    for k in 0..4 {
                        acc[k] += t[k] as u32;
                    }
                }
                out.push(acc.map(|v| ((v + 2) / 4) as u8));
            }
        }
        mips.push(out);
        n = m;
    }
    mips
}

/// 建立雲場貼圖（`@group(0) @binding(8)`）並上傳預設覆蓋率的內容。
pub fn create_field_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> (wgpu::Texture, CloudSource) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("cloud-field"),
        size: wgpu::Extent3d {
            width: FIELD_SIZE,
            height: FIELD_SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: FIELD_SIZE.ilog2() + 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let source = CloudSource::new(FIELD_SIZE);
    source.upload(queue, &texture, COVERAGE);
    (texture, source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_tiles_and_matches_target_coverage() {
        let n = 128u32;
        let f = cloud_field(n);
        let covered = f.iter().filter(|t| t[0] > 0).count() as f32 / f.len() as f32;
        assert!(
            (covered - COVERAGE).abs() < 0.03,
            "覆蓋率 {covered} 應接近 {COVERAGE}"
        );
        // 可平鋪：跨過邊界的相鄰 texel 差異與內部相鄰 texel 同量級。
        let at = |x: u32, y: u32| f[(y * n + x) as usize][1] as f32;
        let seam: f32 = (0..n).map(|y| (at(0, y) - at(n - 1, y)).abs()).sum::<f32>() / n as f32;
        let inner: f32 = (0..n).map(|y| (at(60, y) - at(61, y)).abs()).sum::<f32>() / n as f32;
        assert!(seam < inner * 2.5 + 4.0, "接縫 {seam} vs 內部 {inner}");
        assert!(f.iter().any(|t| t[0] > 180), "應該有高聳的雲頂");
        let source = CloudSource::new(n);
        let share =
            |c: f32| source.field(c).iter().filter(|t| t[0] > 0).count() as f32 / (n * n) as f32;
        assert_eq!(share(0.0), 0.0);
        assert!((share(0.8) - 0.8).abs() < 0.03 && share(1.0) > 0.97);
    }

    #[test]
    fn shader_uses_the_same_tile_period() {
        let expect = format!("const CLOUD_TILE: f32 = {FIELD_TILE_M:.1};");
        assert!(crate::shaders::FRAME_PRELUDE.contains(&expect), "{expect}");
    }

    #[test]
    fn mip_chain_ends_at_one_texel() {
        let mips = mip_chain(vec![[8, 16, 32, 255]; 16], 4);
        assert_eq!(mips.len(), 3);
        assert_eq!(mips[2], vec![[8, 16, 32, 255]]);
    }
}
