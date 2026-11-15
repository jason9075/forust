//! 積雲的靜態場：一張可平鋪的貼圖，天空的逐像素 ray march 與地面雲影取樣同一份資料。
//!
//! - R：雲頂高度場（相對雲底的比例 0..1；0 = 無雲）。雲底是平的，雲頂是一團團鼓起的圓頂。
//! - G：花椰菜狀的細節（反相 Worley fbm），侵蝕雲的側面與邊緣。
//! - B：較細的絮狀細節。
//! - A：保留（255）。
//!
//! 貼圖在世界中的週期是 [`FIELD_TILE_M`]；G / B 以較小的週期重複取樣。

use rayon::prelude::*;

/// 高度場貼圖邊長（texel）。
pub const FIELD_SIZE: u32 = 1024;
/// 高度場在世界中的平鋪週期（公尺）。與 `shaders/clouds.wgsl` 的 `CLOUD_TILE` 相同（有測試比對）。
#[cfg_attr(not(test), allow(dead_code))]
pub const FIELD_TILE_M: f32 = 32_000.0;
/// 有雲的面積比例（高度場 > 0）。
pub const COVERAGE: f32 = 0.27;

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

// Overlapping spherical caps with periodic feature centres. Ranking is used only
// to choose the footprint radius; it never reshapes the height of a round peak.
fn caps(u: f32, v: f32, cutoff: f32) -> (f32, f32) {
    let x = u * 16.0;
    let y = v * 16.0;
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (mut nearest, mut top) = (f32::MAX, 0.0f32);
    for oy in -1..=1 {
        for ox in -1..=1 {
            let (cx, cy) = (ix + ox, iy + oy);
            let (wx, wy) = (cx.rem_euclid(16), cy.rem_euclid(16));
            let weather = 0.5 + perlin(wx as f32 / 4.0, wy as f32 / 4.0, 4, 901) * 0.4;
            if hash01(wx, wy, 903) > 0.25 + weather * 0.5 {
                continue;
            }
            let px = cx as f32 + 0.15 + 0.7 * hash01(wx, wy, 905);
            let py = cy as f32 + 0.15 + 0.7 * hash01(wx, wy, 907);
            // A broad low body and four intersecting taller caps form a pile,
            // instead of one isolated hemispherical mushroom per weather cell.
            for child in 0..5u32 {
                let seed = 919 + child * 31;
                let (qx, qy, radius, height) = if child == 0 {
                    (
                        px,
                        py,
                        0.45 + 0.18 * hash01(wx, wy, 909),
                        0.34 + 0.20 * hash01(wx, wy, 911),
                    )
                } else {
                    (
                        px + (hash01(wx, wy, seed) - 0.5) * 0.65,
                        py + (hash01(wx, wy, seed + 2) - 0.5) * 0.65,
                        0.23 + 0.17 * hash01(wx, wy, seed + 4),
                        0.60 + 0.40 * hash01(wx, wy, seed + 6),
                    )
                };
                let d = ((x - qx).powi(2) + (y - qy).powi(2)) / (radius * radius);
                nearest = nearest.min(d);
                top = top.max((1.0 - d / cutoff.max(1e-5)).max(0.0).sqrt() * height);
            }
        }
    }
    (nearest, top)
}

/// 產生 `size`² 的 RGBA8 雲場（row-major）。
pub fn cloud_field(size: u32) -> Vec<[u8; 4]> {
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
    let mut distances = map(&|u, v| caps(u, v, 1.0).0);
    distances.par_sort_unstable_by(f32::total_cmp);
    let cutoff = distances[(distances.len() as f32 * COVERAGE) as usize];
    drop(distances);
    let mut detail = map(&|u, v| 1.0 - fbm(u, v, 6, 4, 47, worley));
    equalize(&mut detail);
    let mut wisps = map(&|u, v| fbm(u, v, 12, 4, 71, perlin));
    equalize(&mut wisps);
    (0..n * n)
        .into_par_iter()
        .map(|i| {
            let (u, v) = coord(i);
            // Unranked squared-distance billows keep rounded local peaks and add
            // small cauliflower lobes instead of an entirely smooth plaster dome.
            let billow = 1.0 - worley(u * 100.0, v * 100.0, 100, 117);
            let fine = 1.0 - worley(u * 200.0, v * 200.0, 200, 119);
            let h = caps(u, v, cutoff).1 * (0.78 + 0.17 * billow + 0.05 * fine);
            let q = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
            [q(h), q(detail[i]), q(wisps[i]), 255]
        })
        .collect()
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

/// 建立並上傳雲場貼圖（`@group(0) @binding(8)`）。
pub fn create_field_texture(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::Texture {
    let mips = mip_chain(cloud_field(FIELD_SIZE), FIELD_SIZE);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("cloud-field"),
        size: wgpu::Extent3d {
            width: FIELD_SIZE,
            height: FIELD_SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: mips.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, data) in mips.iter().enumerate() {
        let w = (FIELD_SIZE >> level).max(1);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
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
    texture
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
        assert!(f.iter().any(|t| t[0] > 200), "應該有高聳的雲頂");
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
