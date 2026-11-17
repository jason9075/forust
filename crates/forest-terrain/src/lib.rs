//! CPU 端程序化地形與植被散佈遮罩。純資料、無 GPU 依賴。
//!
//! 座標：Z-up、公尺。`heights[y * size + x]` 對應世界座標
//! `(x * meters_per_texel, y * meters_per_texel)`，原點在地形一角。

use rayon::prelude::*;

pub mod mountain;
pub mod reconstruction;
pub mod trail;
pub mod water;
pub mod zones;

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
        Self {
            seed: 1,
            size: 4096,
            meters_per_texel: 2.0,
            relief_m: 900.0,
        }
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
    /// Surface normals in Z-up world space, unit length.
    pub normals: Vec<[f32; 3]>,
    /// Slope angle in radians, 0..=pi/2.
    pub slopes: Vec<f32>,
    /// Relative drainage moisture, 0..=1, spatially filtered over ~10 m.
    /// Artificially filled flats are capped before filtering; not water depth.
    pub moisture: Vec<f32>,
    /// Channel exposure, 0..=1; one denotes the river bed.
    pub channels: Vec<f32>,
    /// Smooth clearing openness, 0 (forest) to 1 (clearing). The target is
    /// about 4–5% of the mountain above 0.5, before channel and steep-slope
    /// exposure are added.
    pub clearing_openness: Vec<f32>,
    /// Vegetation-scale slope in radians, from heights filtered over ~24 m.
    /// Geometric `slopes` and rendering normals retain their original detail.
    pub vegetation_slopes: Vec<f32>,
    /// Large-scale forest-character selector, 0..=1, with patches a few
    /// hundred metres across. Renderers can use this to vary tree species or
    /// leaf palettes while retaining the same terrain and scatter layout.
    pub forest_character: Vec<f32>,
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

// Integer hash avoids platform RNG state and parallel reduction ordering.
fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374761393) ^ (y as u32).wrapping_mul(668265263) ^ seed;
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h = (h ^ (h >> 16)).wrapping_mul(2246822519);
    ((h ^ (h >> 13)) >> 8) as f32 / 16777215.0
}

// Quintic gradient noise, rotated between octaves: no value-noise plateaus.
fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (u, v) = (x - x.floor(), y - y.floor());
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let dot = |xx, yy, dx, dy| {
        let k = (hash(xx, yy, seed) * 8.0) as usize % 8;
        let (gx, gy) = [
            (1.0, 0.0),
            (-1.0, 0.0),
            (0.0, 1.0),
            (0.0, -1.0),
            (0.707, 0.707),
            (-0.707, 0.707),
            (0.707, -0.707),
            (-0.707, -0.707),
        ][k];
        gx * dx + gy * dy
    };
    let a = dot(ix, iy, u, v) * (1.0 - fade(u)) + dot(ix + 1, iy, u - 1.0, v) * fade(u);
    let b = dot(ix, iy + 1, u, v - 1.0) * (1.0 - fade(u))
        + dot(ix + 1, iy + 1, u - 1.0, v - 1.0) * fade(u);
    0.5 + 0.8 * (a * (1.0 - fade(v)) + b * fade(v))
}

fn fbm(mut x: f32, mut y: f32, seed: u32, octaves: u32) -> f32 {
    let mut sum = 0.0;
    let mut amplitude = 0.5;
    for k in 0..octaves {
        sum += amplitude * (noise(x, y, seed.wrapping_add(k * 101)) - 0.5) * 2.0;
        (x, y) = (1.62 * x - 1.28 * y + 13.7, 1.28 * x + 1.62 * y + 9.2);
        amplitude *= 0.5;
    }
    sum
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn sample(a: &[f32], n: usize, x: f32, y: f32) -> f32 {
    let (x, y) = (x.clamp(0.0, (n - 1) as f32), y.clamp(0.0, (n - 1) as f32));
    let (ix, iy) = (x as usize, y as usize);
    let (jx, jy) = ((ix + 1).min(n - 1), (iy + 1).min(n - 1));
    let (u, v) = (x - ix as f32, y - iy as f32);
    (a[iy * n + ix] * (1.0 - u) + a[iy * n + jx] * u) * (1.0 - v)
        + (a[jy * n + ix] * (1.0 - u) + a[jy * n + jx] * u) * v
}

const NEIGHBORS: [(isize, isize, f32); 8] = [
    (-1, -1, std::f32::consts::FRAC_1_SQRT_2),
    (0, -1, 1.0),
    (1, -1, std::f32::consts::FRAC_1_SQRT_2),
    (-1, 0, 1.0),
    (1, 0, 1.0),
    (-1, 1, std::f32::consts::FRAC_1_SQRT_2),
    (0, 1, 1.0),
    (1, 1, std::f32::consts::FRAC_1_SQRT_2),
];

struct Drainage {
    filled: Vec<f32>,
    flow: Vec<f32>,
    order: Vec<usize>,
}

// Priority-flood with a FIFO pit queue. Monotonic one-ULP slopes drain flats;
// deterministic index tie breaks keep both filling and accumulation repeatable.
fn elevation_key(value: f32) -> u32 {
    let bits = value.to_bits();
    if bits & 0x8000_0000 != 0 {
        !bits
    } else {
        bits ^ 0x8000_0000
    }
}

fn drainage(h: &[f32], n: usize) -> Drainage {
    use std::cmp::Reverse;
    use std::collections::{BinaryHeap, VecDeque};
    let mut filled = h.to_vec();
    let mut visited = vec![false; h.len()];
    let mut heap = BinaryHeap::new();
    for y in 0..n {
        for x in 0..n {
            if x == 0 || y == 0 || x == n - 1 || y == n - 1 {
                let i = y * n + x;
                visited[i] = true;
                heap.push(Reverse((elevation_key(filled[i]), i)));
            }
        }
    }
    let mut queue = VecDeque::new();
    let mut order = Vec::with_capacity(h.len());
    while !heap.is_empty() || !queue.is_empty() {
        let i = if let Some(i) = queue.pop_front() {
            i
        } else {
            heap.pop().unwrap().0.1
        };
        order.push(i);
        let (x, y) = ((i % n) as isize, (i / n) as isize);
        for (dx, dy, _) in NEIGHBORS {
            let (xx, yy) = (x + dx, y + dy);
            if xx < 0 || yy < 0 || xx >= n as isize || yy >= n as isize {
                continue;
            }
            let j = yy as usize * n + xx as usize;
            if visited[j] {
                continue;
            }
            visited[j] = true;
            if filled[j] <= filled[i] {
                filled[j] = filled[i].next_up();
                queue.push_back(j);
            } else {
                heap.push(Reverse((elevation_key(filled[j]), j)));
            }
        }
    }
    // Pit FIFO elevations can overtake a neighboring heap cell by a few ULPs.
    // Sorting makes the MFD DAG explicit, including these filled-flat cells.
    order.sort_unstable_by(|&a, &b| filled[b].total_cmp(&filled[a]).then(a.cmp(&b)));
    let mut flow = vec![1.0; h.len()];
    for &i in &order {
        let (x, y) = (i % n, i / n);
        if x == 0 || y == 0 || x == n - 1 || y == n - 1 {
            continue;
        }
        let mut weights = [0.0; 8];
        let mut total = 0.0;
        for (k, (dx, dy, distance)) in NEIGHBORS.iter().enumerate() {
            let j = (y as isize + dy) as usize * n + (x as isize + dx) as usize;
            let slope = ((filled[i] - filled[j]) * distance).max(0.0);
            // MFD exponent 1.25, avoiding a single winning grid direction.
            weights[k] = slope * slope.sqrt().sqrt();
            total += weights[k];
        }
        if total > 0.0 {
            for (k, (dx, dy, _)) in NEIGHBORS.iter().enumerate() {
                let j = (y as isize + dy) as usize * n + (x as isize + dx) as usize;
                flow[j] += flow[i] * (weights[k] / total);
            }
        }
    }
    Drainage {
        filled,
        flow,
        order,
    }
}

fn blur(layer: &mut [f32], n: usize, rounds: usize) {
    for _ in 0..rounds {
        let old = layer.to_vec();
        for y in 0..n {
            for x in 0..n {
                let i = y * n + x;
                let mut sum = old[i] * 4.0;
                let mut weight = 4.0;
                for (dx, dy, _) in NEIGHBORS {
                    let (xx, yy) = (x as isize + dx, y as isize + dy);
                    if xx >= 0 && yy >= 0 && xx < n as isize && yy < n as isize {
                        sum += old[yy as usize * n + xx as usize];
                        weight += 1.0;
                    }
                }
                layer[i] = sum / weight;
            }
        }
    }
}

// Separable box filter with normalized, truncated footprints at the boundary.
// Sliding sums are f64 to avoid drift creating directional density bands.
fn spatial_blur(values: &mut [f32], n: usize, radius: usize, rounds: usize) {
    let radius = radius.min(n.saturating_sub(1));
    if radius == 0 {
        return;
    }
    let mut temp = vec![0.0; values.len()];
    for _ in 0..rounds {
        for y in 0..n {
            let mut sum: f64 = values[y * n..y * n + radius + 1]
                .iter()
                .map(|&v| v as f64)
                .sum();
            for x in 0..n {
                temp[y * n + x] =
                    (sum / ((x + radius).min(n - 1) - x.saturating_sub(radius) + 1) as f64) as f32;
                if x >= radius {
                    sum -= values[y * n + x - radius] as f64;
                }
                if x + radius + 1 < n {
                    sum += values[y * n + x + radius + 1] as f64;
                }
            }
        }
        for x in 0..n {
            let mut sum: f64 = (0..=radius).map(|y| temp[y * n + x] as f64).sum();
            for y in 0..n {
                values[y * n + x] =
                    (sum / ((y + radius).min(n - 1) - y.saturating_sub(radius) + 1) as f64) as f32;
                if y >= radius {
                    sum -= temp[(y - radius) * n + x] as f64;
                }
                if y + radius + 1 < n {
                    sum += temp[(y + radius + 1) * n + x] as f64;
                }
            }
        }
    }
}

fn moisture_layer(h: &[f32], d: &Drainage, n: usize, cell: f32) -> Vec<f32> {
    let mut wet: Vec<_> = d
        .flow
        .iter()
        .zip(h)
        .zip(&d.filled)
        .map(|((&area, &bed), &filled)| {
            let raw = smooth(0.0, 10.0, (area * cell * cell).ln());
            // Filled flats encode an artificial routing surface, not a measured wet
            // fan. Cap that contribution before spatial filtering, retaining rivers
            // on the actual bed and damp valley bottoms without saturated polygons.
            let artificial = smooth(0.002, 0.04, (filled - bed).max(0.0));
            raw + (raw.min(0.48) - raw) * artificial
        })
        .collect();
    spatial_blur(&mut wet, n, (5.0 / cell).ceil() as usize, 2);
    wet
}

fn environmental_layers(n: usize, meters_per_texel: f32, seed: u32) -> (Vec<f32>, Vec<f32>) {
    if n == 1 {
        return (vec![0.0], vec![0.5]);
    }
    let extent = (n - 1) as f32 * meters_per_texel;
    // These layers describe hundreds-of-metres forest patches. Evaluating their
    // noise at the 4096² output resolution wastes work and adds no useful detail.
    let grid_n = ((extent / 32.0).ceil() as usize + 1).clamp(2, n.min(512));
    let grid_cell = extent / (grid_n - 1) as f32;
    let mut openings = vec![0.0; grid_n * grid_n];
    let mut character = vec![0.0; grid_n * grid_n];
    openings
        .par_chunks_mut(grid_n)
        .zip(character.par_chunks_mut(grid_n))
        .enumerate()
        .for_each(|(y, (opening_row, character_row))| {
            let wy = y as f32 * grid_cell;
            for x in 0..grid_n {
                let wx = x as f32 * grid_cell;
                let warp_x = wx
                    + 100.0
                        * fbm(
                            wx * 0.0014 + 2.8,
                            wy * 0.0014 + 8.1,
                            seed.wrapping_add(302),
                            3,
                        );
                let warp_y = wy
                    + 100.0
                        * fbm(
                            wx * 0.0014 + 9.3,
                            wy * 0.0014 + 3.5,
                            seed.wrapping_add(401),
                            3,
                        );
                opening_row[x] = fbm(
                    warp_x * 0.0026 + 3.2,
                    warp_y * 0.0026 + 7.1,
                    seed.wrapping_add(99),
                    4,
                ) + 0.12 * noise(wx * 0.006, wy * 0.006, seed.wrapping_add(789));
                character_row[x] = (0.5
                    + 0.48
                        * fbm(
                            wx * 0.0017 + 14.1,
                            wy * 0.0017 + 6.3,
                            seed.wrapping_add(803),
                            4,
                        ))
                .clamp(0.0, 1.0);
            }
        });

    let mut sorted = openings.clone();
    sorted.sort_unstable_by(f32::total_cmp);
    let quantile = ((sorted.len() as f32 * 0.04).floor() as usize).min(sorted.len() - 1);
    let threshold = sorted[quantile];
    openings
        .par_iter_mut()
        .for_each(|value| *value = 1.0 - smooth(threshold - 0.10, threshold + 0.10, *value));

    let mut full_openings = vec![0.0; n * n];
    let mut full_character = vec![0.0; n * n];
    let scale = (grid_n - 1) as f32 / (n - 1) as f32;
    full_openings
        .par_chunks_mut(n)
        .zip(full_character.par_chunks_mut(n))
        .enumerate()
        .for_each(|(y, (opening_row, character_row))| {
            for x in 0..n {
                let (gx, gy) = (x as f32 * scale, y as f32 * scale);
                opening_row[x] = sample(&openings, grid_n, gx, gy);
                character_row[x] = sample(&character, grid_n, gx, gy);
            }
        });
    (full_openings, full_character)
}

/// Generate a forested Taiwan-style mountain range with a sharp, meandering V valley,
/// layered spurs, drainage exposure and forest-character patches. Hydrology uses
/// priority-flood depression filling, MFD accumulation and four stream-power/talus
/// iterations at a 1024² core plus a 16-cell halo for large inputs (native core
/// resolution for smaller inputs). Independent output texels are generated in
/// parallel; all reductions are order-independent for reproducibility.
/// Panics for zero size, nonpositive/nonfinite texel spacing or negative relief.
pub fn generate(params: &TerrainParams) -> Terrain {
    generate_with_trail(params).0
}

/// Generate the same terrain as [`generate`], retaining the shared footpath
/// centreline and row-major compacted-tread mask (0..=1). This additive entry
/// point keeps `Terrain` and existing renderer buffer layouts unchanged.
pub fn generate_with_trail(params: &TerrainParams) -> (Terrain, trail::Trail, Vec<f32>) {
    let mut terrain = generate_ungraded(params);
    let (trail, path_mask) = trail::carve(&mut terrain, params.seed);
    (terrain, trail, path_mask)
}

fn generate_ungraded(params: &TerrainParams) -> Terrain {
    assert!(
        params.size > 0
            && params.meters_per_texel.is_finite()
            && params.meters_per_texel > 0.0
            && params.relief_m.is_finite()
            && params.relief_m >= 0.0
    );
    let n = params.size as usize;
    let halo = if n > 1 { 16 } else { 0 };
    let core = n.min(1024);
    let c = core + 2 * halo;
    let seed = params.seed;
    let mut h = vec![0.0; c * c];
    h.par_chunks_mut(c).enumerate().for_each(|(y, row)| {
        for (x, value) in row.iter_mut().enumerate() {
            let (u, v) = (
                (x as f32 - halo as f32) / (core - 1).max(1) as f32,
                (y as f32 - halo as f32) / (core - 1).max(1) as f32,
            );
            let wx = u + 0.09 * fbm(u * 3.1 + 4.2, v * 3.1 + 2.7, seed, 3);
            let wy = v + 0.09 * fbm(u * 3.1 + 7.1, v * 3.1 + 5.3, seed.wrapping_add(11), 3);
            let center = 0.49 + 0.14 * (wy * 6.4 + 0.5).sin() + 0.035 * (wy * 15.0).sin();
            let distance = (wx - center).abs();
            // A narrow V-shaped trunk valley separates folded, densely forested ridges.
            let valley = 1.0 - (-(distance / 0.075)).exp();
            // A connected zero-contour crest, rather than rounded noise maxima.
            // The second fold branches the crest at half the catchment scale;
            // a meandering trunk valley cuts through both without a flat shelf.
            let fold = |frequency, offset, salt| {
                (1.0 - (2.0
                    * noise(
                        wx * frequency + offset,
                        wy * frequency + 8.1,
                        seed.wrapping_add(salt),
                    )
                    - 1.0)
                    .abs())
                .max(0.0)
                .powf(1.4)
            };
            let ridge = fold(5.0, 4.3, 44);
            let spurs = fold(10.0, 7.7, 27);
            let mountain = valley * (0.12 + 0.68 * ridge + 0.17 * spurs);
            *value = params.relief_m
                * (mountain
                    + 0.13 * wy
                    + 0.025 * fbm(wx * 30.0, wy * 30.0, seed.wrapping_add(61), 3) * valley);
        }
    });
    let cell = params.meters_per_texel * (n - 1).max(1) as f32 / (core - 1).max(1) as f32;
    for _ in 0..4 {
        let d = drainage(&h, c);
        // Implicit stream power, area in square metres. Filled surface determines
        // routing; actual bed erosion never deposits artificial filled plateaus.
        for &i in d.order.iter().rev() {
            let (x, y) = (i % c, i / c);
            if x == 0 || y == 0 || x == c - 1 || y == c - 1 {
                continue;
            }
            let mut target = 0.0;
            let mut total = 0.0;
            for (dx, dy, inv) in NEIGHBORS {
                let j = (y as isize + dy) as usize * c + (x as isize + dx) as usize;
                let w = ((d.filled[i] - d.filled[j]) * inv).max(0.0);
                target += h[j] * w;
                total += w;
            }
            if total > 0.0 {
                let drop = (h[i] - target / total).max(0.0);
                let k = 0.22 * (d.flow[i] * cell * cell).sqrt() / cell;
                h[i] -= (drop * k / (1.0 + k)).min(params.relief_m * 0.028);
            }
        }
        let mut delta = vec![0.0; h.len()];
        for y in 0..c {
            for x in 0..c {
                let i = y * c + x;
                for j in [
                    if x + 1 < c { i + 1 } else { i },
                    if y + 1 < c { i + c } else { i },
                ] {
                    let diff = h[i] - h[j];
                    let transfer = (diff.abs() - cell * 1.1).max(0.0) * 0.16 * diff.signum();
                    delta[i] -= transfer;
                    delta[j] += transfer;
                }
            }
        }
        for (z, change) in h.iter_mut().zip(delta) {
            *z += change;
        }
    }
    let d = drainage(&h, c);
    let wet = moisture_layer(&h, &d, c, cell);
    let mut broad_height = h.clone();
    spatial_blur(&mut broad_height, c, (12.0 / cell).ceil() as usize, 3);
    let mut channel: Vec<_> = d
        .flow
        .iter()
        .map(|a| smooth(7.8, 11.8, (a * cell * cell).ln()))
        .collect();

    blur(&mut channel, c, 2);
    let mut broad_channel = channel.clone();
    spatial_blur(&mut broad_channel, c, (4.0 / cell).ceil() as usize, 2);
    let (clearing_openness, forest_character) =
        environmental_layers(n, params.meters_per_texel, seed);
    let mut terrain = Terrain {
        size: params.size,
        meters_per_texel: params.meters_per_texel,
        heights: vec![0.0; n * n],
        scatter_masks: vec![[0; 4]; n * n],
        normals: vec![[0.0; 3]; n * n],
        slopes: vec![0.0; n * n],
        moisture: vec![0.0; n * n],
        channels: vec![0.0; n * n],
        clearing_openness,
        vegetation_slopes: vec![0.0; n * n],
        forest_character,
    };
    let scale = (core - 1) as f32 / (n - 1).max(1) as f32;
    terrain
        .heights
        .par_chunks_mut(n)
        .zip(terrain.moisture.par_chunks_mut(n))
        .zip(terrain.channels.par_chunks_mut(n))
        .enumerate()
        .for_each(|(y, ((height_row, moisture_row), channel_row))| {
            for x in 0..n {
                let (u, v) = (
                    x as f32 * scale + halo as f32,
                    y as f32 * scale + halo as f32,
                );
                height_row[x] = sample(&h, c, u, v);
                moisture_row[x] = sample(&wet, c, u, v);
                channel_row[x] = sample(&channel, c, u, v);
            }
        });
    let low = terrain
        .heights
        .par_iter()
        .copied()
        .reduce(|| f32::INFINITY, f32::min);
    let high = terrain
        .heights
        .par_iter()
        .copied()
        .reduce(|| f32::NEG_INFINITY, f32::max);
    terrain.heights.par_iter_mut().for_each(|z| {
        *z = (*z - low) / (high - low).max(1e-6) * params.relief_m;
    });
    let gain = params.relief_m / (high - low).max(1e-6);
    let mut broad_slopes = vec![0.0; c * c];
    broad_slopes
        .par_chunks_mut(c)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, value) in row.iter_mut().enumerate() {
                let (xl, xr, yb, yt) = (
                    x.saturating_sub(1),
                    (x + 1).min(c - 1),
                    y.saturating_sub(1),
                    (y + 1).min(c - 1),
                );
                let gx = (broad_height[y * c + xr] - broad_height[y * c + xl]) * gain
                    / ((xr - xl).max(1) as f32 * cell);
                let gy = (broad_height[yt * c + x] - broad_height[yb * c + x]) * gain
                    / ((yt - yb).max(1) as f32 * cell);
                *value = (gx * gx + gy * gy).sqrt().atan();
            }
        });

    let Terrain {
        heights,
        moisture,
        clearing_openness,
        normals,
        slopes,
        vegetation_slopes,
        scatter_masks,
        ..
    } = &mut terrain;
    let heights: &[f32] = heights.as_slice();
    let moisture: &[f32] = moisture.as_slice();
    let clearing_openness: &[f32] = clearing_openness.as_slice();
    normals
        .par_chunks_mut(n)
        .zip(slopes.par_chunks_mut(n))
        .zip(vegetation_slopes.par_chunks_mut(n))
        .zip(scatter_masks.par_chunks_mut(n))
        .enumerate()
        .for_each(
            |(y, (((normal_row, slope_row), vegetation_slope_row), mask_row))| {
                for x in 0..n {
                    let i = y * n + x;
                    let dx = if n == 1 {
                        0.0
                    } else if x == 0 {
                        (heights[i + 1] - heights[i]) / params.meters_per_texel
                    } else if x + 1 == n {
                        (heights[i] - heights[i - 1]) / params.meters_per_texel
                    } else {
                        (heights[i + 1] - heights[i - 1]) / (2.0 * params.meters_per_texel)
                    };
                    let dy = if n == 1 {
                        0.0
                    } else if y == 0 {
                        (heights[i + n] - heights[i]) / params.meters_per_texel
                    } else if y + 1 == n {
                        (heights[i] - heights[i - n]) / params.meters_per_texel
                    } else {
                        (heights[i + n] - heights[i - n]) / (2.0 * params.meters_per_texel)
                    };
                    let normal = glam::Vec3::new(-dx, -dy, 1.0).normalize();
                    let slope = (dx * dx + dy * dy).sqrt().atan();
                    normal_row[x] = normal.to_array();
                    slope_row[x] = slope;
                    let (u, v) = (
                        x as f32 * scale + halo as f32,
                        y as f32 * scale + halo as f32,
                    );
                    let broad_slope = sample(&broad_slopes, c, u, v);
                    vegetation_slope_row[x] = broad_slope;
                    let wetness = moisture[i];
                    let drainage = sample(&broad_channel, c, u, v);
                    // Broken, progressively sparse forest margins around dry
                    // erosion scars. Preserve the exact empty/full endpoints;
                    // actual Water root clearances are applied after this.
                    let px = x as f32 * params.meters_per_texel;
                    let py = y as f32 * params.meters_per_texel;
                    let edge_noise = noise(px / 29.0, py / 29.0, params.seed ^ 431) * 0.7
                        + noise(px / 113.0, py / 113.0, params.seed ^ 791) * 0.3;
                    let edge = drainage + edge_noise * 0.4 * 4.0 * drainage * (1.0 - drainage);
                    // Drainage is potential flow, not an unvegetated river or
                    // landslide. Ordinary 45–60° valley slopes carry forest;
                    // the Water pass below owns actual channel clearances.
                    let cliff = smooth(60.0_f32.to_radians(), 78.0_f32.to_radians(), broad_slope);
                    let river = smooth(0.15, 0.95, edge) * cliff;
                    let opening = clearing_openness[i];
                    let clearing = smooth(0.25, 0.72, opening);
                    let edge = 4.0 * clearing * (1.0 - clearing);
                    let suitable =
                        1.0 - smooth(60.0_f32.to_radians(), 78.0_f32.to_radians(), broad_slope);
                    let altitude = heights[i] / params.relief_m.max(1e-6);
                    let ridge = 1.0 - 0.10 * smooth(0.82, 0.99, altitude);
                    let habitat =
                        (1.0 - smooth(0.12, 0.48, altitude)).max(smooth(0.40, 0.68, wetness));
                    let trees = (0.90 + 0.07 * habitat)
                        * suitable
                        * (1.0 - river)
                        * (1.0 - clearing)
                        * ridge;
                    let shrubs = (0.38 + 0.16 * edge + 0.10 * wetness + 0.08 * clearing)
                        * suitable
                        * (1.0 - river);
                    let grass = (0.24
                        + 0.62 * clearing
                        + 0.12 * edge
                        + 0.10 * smooth(42.0_f32.to_radians(), 62.0_f32.to_radians(), broad_slope))
                        * (1.0 - river);
                    // Drainage alone is not bare ground. Keep ordinary forested
                    // valleys intact; actual cliffs and clearings remain open.
                    let bare = (smooth(0.25, 0.82, drainage) * 0.65 * cliff)
                        .max(1.0 - suitable)
                        .max(clearing);
                    mask_row[x] = [trees, shrubs, grass, bare]
                        .map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8);
                }
            },
        );
    terrain
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filled_flats_do_not_become_saturated_fans() {
        let n = 64;
        let mut h = vec![10.0; n * n];
        for y in 1..n - 1 {
            for x in 1..n - 1 {
                h[y * n + x] = 0.0;
            }
        }
        h[32] = 1.0;
        let d = drainage(&h, n);
        let wet = moisture_layer(&h, &d, n, 1.0);
        for y in 16..n - 16 {
            for x in 16..n - 16 {
                assert!(wet[y * n + x] <= 0.481, "artificial fan {}", wet[y * n + x]);
            }
        }
        assert!(wet.iter().all(|v| (0.0..=1.0).contains(v)));
    }
    #[test]
    fn spatial_filter_preserves_constant_and_removes_microdetail() {
        let n = 32;
        let mut constant = vec![0.42; n * n];
        spatial_blur(&mut constant, n, 5, 3);
        assert!(constant.iter().all(|v| (*v - 0.42).abs() < 1e-6));
        let mut checker: Vec<_> = (0..n * n).map(|i| ((i % n + i / n) % 2) as f32).collect();
        spatial_blur(&mut checker, n, 5, 3);
        assert!(checker.iter().all(|v| (*v - 0.5).abs() < 0.01));
    }
    #[test]
    fn default_forest_coverage() {
        let defaults = TerrainParams::default();
        assert_eq!(defaults.size, 4096);
        assert_eq!(defaults.meters_per_texel, 2.0);
        assert_eq!(defaults.relief_m, 900.0);
        // Keep this test modest while preserving the default physical sampling.
        let t = generate(&TerrainParams {
            size: 2048,
            meters_per_texel: 4.0,
            ..defaults
        });
        let count = t.scatter_masks.len() as f64;
        let mean = |k: usize| {
            t.scatter_masks
                .iter()
                .map(|m| m[k] as f64 / 255.0)
                .sum::<f64>()
                / count
        };
        let cover = t.scatter_masks.iter().filter(|m| m[0] > 127).count() as f64 / count;
        let slope_exclusion = t
            .vegetation_slopes
            .iter()
            .filter(|&&slope| slope > 55.0_f32.to_radians())
            .count() as f64
            / count;
        assert!(
            slope_exclusion < 0.05,
            "area above 55 degrees {slope_exclusion}"
        );
        let bare_cover = t.scatter_masks.iter().filter(|m| m[3] > 127).count() as f64 / count;
        assert!(
            (0.03..=0.06).contains(&bare_cover),
            "bare cover {bare_cover}"
        );
        assert!(mean(0) >= 0.85, "tree mean {}", mean(0));
        assert!(cover >= 0.90, "tree coverage {cover}");
        assert!((0.30..=0.55).contains(&mean(1)), "shrub mean {}", mean(1));
        let clearing_coverage = t
            .clearing_openness
            .iter()
            .filter(|&&value| value > 0.5)
            .count() as f64
            / count;
        assert!(
            (0.03..=0.06).contains(&clearing_coverage),
            "clearings {clearing_coverage}"
        );
        assert!(
            t.forest_character
                .iter()
                .all(|value| (0.0..=1.0).contains(value))
        );
        let n = t.size as usize;
        let variation = |field: &[f32]| {
            (0..n * n - 1)
                .filter(|i| i % n < n - 1)
                .map(|i| (field[i] - field[i + 1]).abs() as f64)
                .sum::<f64>()
        };
        let slope_variation_ratio = variation(&t.vegetation_slopes) / variation(&t.slopes);
        assert!(
            slope_variation_ratio < 0.55,
            "vegetation slope variation ratio {slope_variation_ratio}"
        );
        let exposed_steep: Vec<_> = t
            .vegetation_slopes
            .iter()
            .zip(&t.scatter_masks)
            .zip(&t.clearing_openness)
            .filter(|((slope, mask), opening)| {
                **slope >= 40.0_f32.to_radians()
                    && **slope <= 55.0_f32.to_radians()
                    && **opening < 0.15
                    && mask[3] < 32
            })
            .map(|((_, mask), _)| mask[0] as f64 / 255.0)
            .collect();
        let drained_forest: Vec<_> = t
            .vegetation_slopes
            .iter()
            .zip(&t.channels)
            .zip(&t.clearing_openness)
            .zip(&t.scatter_masks)
            .filter(|(((slope, channel), opening), _)| {
                (45.0..=60.0).contains(&slope.to_degrees()) && **channel > 0.35 && **opening < 0.1
            })
            .map(|(_, mask)| mask[0] as f64 / 255.0)
            .collect();
        assert!(
            !drained_forest.is_empty(),
            "no steep drained forest fixture"
        );
        let drained_mean = drained_forest.iter().sum::<f64>() / drained_forest.len() as f64;
        assert!(
            drained_mean >= 0.80,
            "drainage must not clear forestable hillsides: {drained_mean}"
        );
        assert!(!exposed_steep.is_empty(), "no forested 40–55 degree slopes");
        let steep_mean = exposed_steep.iter().sum::<f64>() / exposed_steep.len() as f64;
        assert!(
            steep_mean >= 0.85,
            "tree density on steep slopes {steep_mean}"
        );
    }
    #[test]
    fn masks_do_not_acquire_a_black_border() {
        let n = 192;
        let t = generate(&TerrainParams {
            size: n as u32,
            meters_per_texel: 2048.0 / n as f32,
            ..Default::default()
        });
        for side in 0..4 {
            let mut edge = 0.0;
            let mut adjacent = 0.0;
            for k in 1..n - 1 {
                let (a, b) = match side {
                    0 => (k, n + k),
                    1 => ((n - 1) * n + k, (n - 2) * n + k),
                    2 => (k * n, k * n + 1),
                    _ => (k * n + n - 1, k * n + n - 2),
                };
                edge += t.scatter_masks[a][1] as f32 + t.scatter_masks[a][2] as f32;
                adjacent += t.scatter_masks[b][1] as f32 + t.scatter_masks[b][2] as f32;
            }
            let ratio = edge / adjacent;
            assert!((0.65..1.5).contains(&ratio), "side {side}, ratio {ratio}");
        }
    }
    #[test]
    fn noise_has_no_lattice_seams() {
        for seed in [1, 42, u32::MAX] {
            for k in -8..8 {
                for v in 0..20 {
                    let other = v as f32 * 0.137;
                    let k = k as f32;
                    assert!(
                        (noise(k - 1e-4, other, seed) - noise(k + 1e-4, other, seed)).abs() < 0.001
                    );
                    assert!(
                        (noise(other, k - 1e-4, seed) - noise(other, k + 1e-4, seed)).abs() < 0.001
                    );
                }
            }
        }
    }
    #[test]
    fn flood_handles_negative_elevations_and_flat_borders() {
        let n = 16;
        let mut h = vec![-2.0; n * n];
        for y in 1..n - 1 {
            for x in 1..n - 1 {
                h[y * n + x] = -10.0;
            }
        }
        h[8] = -3.0;
        let d = drainage(&h, n);
        assert!(d.filled[8 * n + 8] > -3.0 && d.filled[8 * n + 8] < -2.99);
        assert_eq!(d.filled[8], -3.0);
        let total: f32 = (0..n * n)
            .filter(|i| i % n == 0 || i % n == n - 1 || i / n == 0 || i / n == n - 1)
            .map(|i| d.flow[i])
            .sum();
        assert!((total - (n * n) as f32).abs() < 0.01);
    }
    #[test]
    fn clearing_coverage_and_smoothness() {
        for seed in [1, 42, u32::MAX] {
            let n = 2048;
            let (field, character) = environmental_layers(n, 8192.0 / (n - 1) as f32, seed);
            let coverage = field.iter().filter(|&&v| v > 0.5).count() as f32 / field.len() as f32;
            assert!((0.03..=0.06).contains(&coverage), "coverage {coverage}");
            assert!(character.iter().all(|value| (0.0..=1.0).contains(value)));
            for y in 0..n - 1 {
                for x in 0..n - 1 {
                    let i = y * n + x;
                    assert!(
                        (field[i] - field[i + 1]).abs() < 0.24,
                        "seed={seed} at {x},{y}: {} {}",
                        field[i],
                        field[i + 1]
                    );
                    assert!(
                        (field[i] - field[i + n]).abs() < 0.24,
                        "seed={seed} at {x},{y}: {} {}",
                        field[i],
                        field[i + n]
                    );
                }
            }
        }
    }
    #[test]
    fn mfd_conserves_rain_and_follows_oblique_plane() {
        let n = 48;
        let h: Vec<_> = (0..n * n)
            .map(|i| 1.0 + (i % n) as f32 * 0.31 + (i / n) as f32 * 0.73)
            .collect();
        let d = drainage(&h, n);
        let sum: f32 = (0..n * n)
            .filter(|i| i % n == 0 || i % n == n - 1 || i / n == 0 || i / n == n - 1)
            .map(|i| d.flow[i])
            .sum();
        assert!((sum - (n * n) as f32).abs() < 0.02);
        assert!(d.flow[1] > 1.0 && d.flow[n] > 1.0);
        assert_eq!(d.filled, h);
    }
    #[test]
    fn enclosed_basin_drains_to_boundary() {
        let n = 32;
        let mut h = vec![10.0; n * n];
        for y in 1..n - 1 {
            for x in 1..n - 1 {
                h[y * n + x] = 0.0;
            }
        }
        h[16] = 1.0;
        let flow = drainage(&h, n).flow;
        let discharged: f32 = (0..n * n)
            .filter(|i| i % n == 0 || i % n == n - 1 || i / n == 0 || i / n == n - 1)
            .map(|i| flow[i])
            .sum();
        assert!(
            discharged >= (n * n) as f32 * 0.99,
            "trapped rainfall: {discharged}"
        );
    }
    #[test]
    fn deterministic_ranges_and_ecology() {
        let p = TerrainParams {
            size: 192,
            ..Default::default()
        };
        let (a, trail_a, mask_a) = generate_with_trail(&p);
        let (b, trail_b, mask_b) = generate_with_trail(&p);
        assert_eq!(a.heights, b.heights);
        assert_eq!(trail_a, trail_b);
        assert_eq!(mask_a, mask_b);
        assert!(mask_a.iter().all(|v| (0.0..=1.0).contains(v)));
        assert_eq!(a.scatter_masks, b.scatter_masks);
        assert_eq!(a.moisture, b.moisture);
        assert_eq!(a.normals, b.normals);
        assert_eq!(a.vegetation_slopes, b.vegetation_slopes);
        assert_eq!(a.forest_character, b.forest_character);
        assert_eq!(a.clearing_openness, b.clearing_openness);
        assert_eq!(a.heights.len(), 192 * 192);
        assert!(
            a.heights
                .iter()
                .all(|h| h.is_finite() && *h >= 0.0 && *h <= p.relief_m)
        );
        assert!(
            a.moisture
                .iter()
                .chain(&a.channels)
                .all(|v| (0.0..=1.0).contains(v))
        );
        assert!(
            a.normals
                .iter()
                .all(|v| (glam::Vec3::from_array(*v).length() - 1.0).abs() < 1e-5)
        );
        let mean = |steep: bool| {
            let values: Vec<_> = a
                .vegetation_slopes
                .iter()
                .zip(&a.scatter_masks)
                .filter(|(s, _)| if steep { **s > 0.65 } else { **s < 0.2 })
                .map(|(_, m)| m[0] as f32)
                .collect();
            assert!(!values.is_empty());
            values.iter().sum::<f32>() / values.len() as f32
        };
        assert!(mean(true) < mean(false) * 0.4);
        assert_eq!(a.height_at(-1.0, -1.0), a.heights[0]);
        assert_eq!(a.extent_m(), 384.0);
    }
    #[test]
    fn single_flat_texel() {
        let a = generate(&TerrainParams {
            size: 1,
            relief_m: 0.0,
            ..Default::default()
        });
        assert_eq!(a.heights, vec![0.0]);
        assert_eq!(a.normals, vec![[0.0, 0.0, 1.0]]);
    }
}
