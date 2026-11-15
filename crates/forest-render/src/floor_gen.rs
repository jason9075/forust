//! 程序化林床材質（備援）：`baked/ground.*` 不存在時，在 CPU 產生四層可無縫平鋪的
//! 貼圖（濕落葉、腐植土、苔蘚、踩實的小徑），佈局與烘焙版相同，著色器的機制不變。
//!
//! 每層 `SIZE`² 涵蓋 [`TILE_M`] 公尺；輸出線性 albedo + 高度，以及法線 / 粗糙度 / AO。

pub const SIZE: usize = 512;
pub const TILE_M: f32 = 2.0;
pub const LAYERS: usize = 4;
pub const LAYER_LITTER: usize = 0;
pub const LAYER_SOIL: usize = 1;
pub const LAYER_MOSS: usize = 2;
pub const LAYER_TRAIL: usize = 3;

/// 一層材質的 mip chain（皆 RGBA8），通道與 `forest_asset::ground` 的烘焙版相同：
/// `base`（sRGB albedo）、`normal`（切線空間 xy，+Y = v 增加方向）、`arhm`（AO、粗糙度、高度、金屬 = 0）。
pub struct LayerMips {
    pub base: Vec<Vec<u8>>,
    pub normal: Vec<Vec<u8>>,
    pub arhm: Vec<Vec<u8>>,
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32) / (1u64 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

fn hash(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x
        .wrapping_mul(0x9e37_79b1)
        .wrapping_add(y.wrapping_mul(0x85eb_ca77))
        .wrapping_add(seed.wrapping_mul(0xc2b2_ae3d));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// 週期性 value noise：`period` 個格點繞一圈，u, v ∈ [0,1)。
fn pnoise(u: f32, v: f32, period: u32, seed: u32) -> f32 {
    let x = u * period as f32;
    let y = v * period as f32;
    let (xi, yi) = (x.floor(), y.floor());
    let (fx, fy) = (x - xi, y - yi);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (x0, y0) = (xi as u32 % period, yi as u32 % period);
    let (x1, y1) = ((x0 + 1) % period, (y0 + 1) % period);
    let a = hash(x0, y0, seed);
    let b = hash(x1, y0, seed);
    let c = hash(x0, y1, seed);
    let d = hash(x1, y1, seed);
    a + (b - a) * sx + (c - a) * sy + (a - b - c + d) * sx * sy
}

fn pfbm(u: f32, v: f32, period: u32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut norm, mut p) = (0.0, 0.5, 0.0, period);
    for o in 0..octaves {
        sum += amp * pnoise(u, v, p, seed + o * 17);
        norm += amp;
        amp *= 0.5;
        p *= 2;
    }
    sum / norm
}

struct Canvas {
    color: Vec<[f32; 3]>,
    height: Vec<f32>,
    rough: Vec<f32>,
}

impl Canvas {
    fn new(f: impl Fn(f32, f32) -> ([f32; 3], f32, f32)) -> Self {
        let n = SIZE * SIZE;
        let mut c = Self {
            color: Vec::with_capacity(n),
            height: Vec::with_capacity(n),
            rough: Vec::with_capacity(n),
        };
        for y in 0..SIZE {
            for x in 0..SIZE {
                let (col, h, r) = f(x as f32 / SIZE as f32, y as f32 / SIZE as f32);
                c.color.push(col);
                c.height.push(h);
                c.rough.push(r);
            }
        }
        c
    }

    /// 蓋上一片葉子（尖卵形，中肋與側脈，微微捲翹）。座標為 texel，可跨邊界。
    #[allow(clippy::too_many_arguments)]
    fn leaf(
        &mut self,
        cx: f32,
        cy: f32,
        angle: f32,
        a: f32,
        b: f32,
        col: [f32; 3],
        base_h: f32,
        rough: f32,
        seed: u32,
    ) {
        let (sn, cs) = angle.sin_cos();
        let r = a.ceil() as i32 + 1;
        let tilt = hash(seed, 1, 7) - 0.5;
        let curl = hash(seed, 2, 7) - 0.3;
        for dy in -r..=r {
            for dx in -r..=r {
                let (px, py) = (dx as f32, dy as f32);
                let u = (px * cs + py * sn) / a;
                let v = -px * sn + py * cs;
                if u.abs() >= 1.0 {
                    continue;
                }
                // 尖卵形輪廓：基部寬、先端尖。
                let w = b * (1.0 - u * u).powf(0.65) * (1.0 - 0.28 * u);
                let e = v.abs() / w.max(1e-3);
                if e >= 1.0 {
                    continue;
                }
                let x = (cx as i32 + dx).rem_euclid(SIZE as i32) as usize;
                let y = (cy as i32 + dy).rem_euclid(SIZE as i32) as usize;
                let i = y * SIZE + x;
                let mottle = hash(x as u32 / 3, y as u32 / 3, seed) * 0.3 + 0.85;
                let mut k = mottle * (1.0 - 0.25 * e * e);
                // 中肋與側脈（顏色略淺）。
                if v.abs() < 0.7 {
                    k *= 1.3;
                } else if ((u * a * 0.55 + e * 2.2).fract() - 0.5).abs() < 0.08 {
                    k *= 1.12;
                }
                // 邊緣腐黑的斑。
                if e > 0.8 && hash(x as u32 / 2, y as u32 / 2, seed + 9) > 0.55 {
                    k *= 0.6;
                }
                self.color[i] = [col[0] * k, col[1] * k, col[2] * k];
                self.height[i] = base_h + 0.07 * (1.0 - e * e) + 0.06 * tilt * u + 0.05 * curl * e;
                self.rough[i] = rough + 0.12 * (mottle - 1.0);
            }
        }
    }

    fn twig(&mut self, rng: &mut Rng) {
        let (mut x, mut y) = (rng.range(0.0, SIZE as f32), rng.range(0.0, SIZE as f32));
        let mut ang = rng.range(0.0, std::f32::consts::TAU);
        let len = rng.range(50.0, 190.0) as usize;
        let half = rng.range(0.8, 2.0);
        let col = [0.05, 0.036, 0.027].map(|c| c * rng.range(0.7, 1.5));
        for step in 0..len {
            ang += rng.range(-0.04, 0.04);
            x += ang.cos();
            y += ang.sin();
            let t = half * (1.0 - 0.6 * step as f32 / len as f32);
            let r = t.ceil() as i32;
            for dy in -r..=r {
                for dx in -r..=r {
                    let d = ((dx * dx + dy * dy) as f32).sqrt();
                    if d > t {
                        continue;
                    }
                    let px = (x as i32 + dx).rem_euclid(SIZE as i32) as usize;
                    let py = (y as i32 + dy).rem_euclid(SIZE as i32) as usize;
                    let i = py * SIZE + px;
                    let k = 1.0 - 0.4 * d / t;
                    self.color[i] = col.map(|c| c * k);
                    self.height[i] = self.height[i].max(0.55) + 0.1 * k;
                    self.rough[i] = 0.85;
                }
            }
        }
    }

    fn pebble(&mut self, rng: &mut Rng, col: [f32; 3]) {
        let (cx, cy) = (rng.range(0.0, SIZE as f32), rng.range(0.0, SIZE as f32));
        let rad = rng.range(1.0, 3.5);
        let k = rng.range(0.6, 1.4);
        let r = rad.ceil() as i32;
        for dy in -r..=r {
            for dx in -r..=r {
                let d = ((dx * dx + dy * dy) as f32).sqrt() / rad;
                if d > 1.0 {
                    continue;
                }
                let x = (cx as i32 + dx).rem_euclid(SIZE as i32) as usize;
                let y = (cy as i32 + dy).rem_euclid(SIZE as i32) as usize;
                let i = y * SIZE + x;
                let s = k * (1.0 - 0.3 * d);
                self.color[i] = col.map(|c| c * s);
                self.height[i] += 0.12 * (1.0 - d * d);
                self.rough[i] = 0.7;
            }
        }
    }

    fn leaves(&mut self, rng: &mut Rng, count: usize, size: (f32, f32), h: (f32, f32), fade: f32) {
        // 線性色：紅褐、橘褐、深褐、黃褐、暗紅、腐葉、少數剛落下的綠葉。
        const PALETTE: [([f32; 3], f32); 7] = [
            ([0.200, 0.068, 0.036], 0.24),
            ([0.270, 0.115, 0.050], 0.20),
            ([0.105, 0.050, 0.028], 0.20),
            ([0.300, 0.190, 0.085], 0.12),
            ([0.150, 0.038, 0.028], 0.12),
            ([0.060, 0.040, 0.028], 0.09),
            ([0.070, 0.105, 0.028], 0.03),
        ];
        for n in 0..count {
            let mut pick = rng.next();
            let mut col = PALETTE[0].0;
            for (c, w) in PALETTE {
                col = c;
                if pick < w {
                    break;
                }
                pick -= w;
            }
            // 濕落葉：彩度壓低、往腐褐色收斂，葉與葉之間的對比才不會像彩色紙屑。
            let luma = 0.3 * col[0] + 0.6 * col[1] + 0.1 * col[2];
            let col = [0, 1, 2].map(|i| {
                let brown = luma * [1.35, 0.92, 0.66][i];
                brown + (col[i] - brown) * 0.55
            });
            let v = rng.range(0.75, 1.25) * fade;
            let col = [
                col[0] * v * rng.range(0.9, 1.1),
                col[1] * v,
                col[2] * v * rng.range(0.9, 1.1),
            ];
            let a = rng.range(size.0, size.1);
            let b = a * rng.range(0.34, 0.5);
            let t = n as f32 / count as f32;
            self.leaf(
                rng.range(0.0, SIZE as f32),
                rng.range(0.0, SIZE as f32),
                rng.range(0.0, std::f32::consts::TAU),
                a,
                b,
                col,
                h.0 + (h.1 - h.0) * t,
                rng.range(0.5, 0.75),
                n as u32 * 31 + 5,
            );
        }
    }

    /// 凹處變暗（葉片交疊的陰影），回傳 AO。
    fn occlude(&mut self, strength: f32) -> Vec<f32> {
        let n = SIZE as i32;
        let mut blur = self.height.clone();
        for _ in 0..2 {
            let src = blur.clone();
            for y in 0..n {
                for x in 0..n {
                    let mut s = 0.0;
                    for d in -3..=3 {
                        s += src[(y * n + (x + d).rem_euclid(n)) as usize];
                    }
                    blur[(y * n + x) as usize] = s / 7.0;
                }
            }
            let src = blur.clone();
            for y in 0..n {
                for x in 0..n {
                    let mut s = 0.0;
                    for d in -3..=3 {
                        s += src[((y + d).rem_euclid(n) * n + x) as usize];
                    }
                    blur[(y * n + x) as usize] = s / 7.0;
                }
            }
        }
        let mut ao = vec![1.0; self.height.len()];
        for i in 0..ao.len() {
            let a = (1.0 - strength * (blur[i] - self.height[i]).max(0.0)).clamp(0.3, 1.0);
            ao[i] = a;
            let k = 0.45 + 0.55 * a;
            self.color[i] = self.color[i].map(|c| c * k);
        }
        ao
    }

    /// `relief`：高度 0..1 對應的實際起伏（公尺），決定法線強度。
    fn finish(mut self, ao_strength: f32, relief: f32) -> LayerMips {
        let ao = self.occlude(ao_strength);
        let n = SIZE as i32;
        let texel = TILE_M / SIZE as f32;
        let mut data = Vec::with_capacity(SIZE * SIZE);
        for y in 0..n {
            for x in 0..n {
                let h = |dx: i32, dy: i32| {
                    self.height[((y + dy).rem_euclid(n) * n + (x + dx).rem_euclid(n)) as usize]
                };
                let s = relief / (2.0 * texel);
                let nx = -(h(1, 0) - h(-1, 0)) * s;
                let ny = -(h(0, 1) - h(0, -1)) * s;
                let inv = 1.0 / (nx * nx + ny * ny + 1.0).sqrt();
                let i = (y * n + x) as usize;
                let c = self.color[i];
                data.push([
                    c[0],
                    c[1],
                    c[2],
                    self.height[i].clamp(0.0, 1.0),
                    nx * inv,
                    ny * inv,
                    self.rough[i].clamp(0.2, 1.0),
                    ao[i],
                ]);
            }
        }
        let mut out = LayerMips {
            base: Vec::new(),
            normal: Vec::new(),
            arhm: Vec::new(),
        };
        let mut size = SIZE;
        loop {
            let srgb = |c: f32| {
                let c = c.clamp(0.0, 1.0);
                let s = if c <= 0.003_130_8 {
                    c * 12.92
                } else {
                    1.055 * c.powf(1.0 / 2.4) - 0.055
                };
                (s * 255.0 + 0.5) as u8
            };
            let unorm = |c: f32| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            out.base.push(
                data.iter()
                    .flat_map(|p| [srgb(p[0]), srgb(p[1]), srgb(p[2]), 255])
                    .collect(),
            );
            out.normal.push(
                data.iter()
                    .flat_map(|p| [unorm(p[4] * 0.5 + 0.5), unorm(p[5] * 0.5 + 0.5), 255, 255])
                    .collect(),
            );
            out.arhm.push(
                data.iter()
                    .flat_map(|p| [unorm(p[7]), unorm(p[6]), unorm(p[3]), 0])
                    .collect(),
            );
            if size == 1 {
                break;
            }
            let half = size / 2;
            let mut next = Vec::with_capacity(half * half);
            for y in 0..half {
                for x in 0..half {
                    let mut acc = [0.0f32; 8];
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let p = data[(y * 2 + dy) * size + x * 2 + dx];
                        for k in 0..8 {
                            acc[k] += p[k] * 0.25;
                        }
                    }
                    next.push(acc);
                }
            }
            data = next;
            size = half;
        }
        out
    }
}

fn soil_base(
    dark: [f32; 3],
    light: [f32; 3],
    seed: u32,
) -> impl Fn(f32, f32) -> ([f32; 3], f32, f32) {
    move |u, v| {
        let n = pfbm(u, v, 6, 5, seed);
        let grit = pnoise(u, v, 160, seed + 91);
        let fine = pnoise(u, v, 256, seed + 131);
        let t = (n * 1.3 - 0.15 + (grit - 0.5) * 0.35).clamp(0.0, 1.0);
        let k = 0.8 + 0.4 * fine;
        (
            [0, 1, 2].map(|i| (dark[i] + (light[i] - dark[i]) * t) * k),
            0.12 + 0.2 * n + 0.08 * grit,
            0.82 + 0.1 * fine,
        )
    }
}

pub fn generate(layer: usize) -> LayerMips {
    let mut rng =
        Rng(0x9e37_79b9_7f4a_7c15 ^ (layer as u64 + 1).wrapping_mul(0xd1b5_4a32_d192_ed03));
    match layer {
        LAYER_LITTER => {
            let mut c = Canvas::new(soil_base([0.022, 0.016, 0.012], [0.05, 0.036, 0.025], 11));
            c.leaves(&mut rng, 1500, (9.0, 17.0), (0.3, 0.6), 0.42);
            for _ in 0..14 {
                c.twig(&mut rng);
            }
            c.leaves(&mut rng, 1500, (10.0, 20.0), (0.55, 0.9), 0.62);
            for _ in 0..8 {
                c.twig(&mut rng);
            }
            c.finish(4.5, 0.035)
        }
        LAYER_SOIL => {
            let mut c = Canvas::new(soil_base([0.020, 0.014, 0.010], [0.062, 0.044, 0.030], 23));
            for _ in 0..260 {
                c.pebble(&mut rng, [0.07, 0.062, 0.052]);
            }
            c.leaves(&mut rng, 90, (5.0, 11.0), (0.3, 0.45), 0.55);
            for _ in 0..6 {
                c.twig(&mut rng);
            }
            c.finish(3.0, 0.02)
        }
        LAYER_MOSS => {
            let mut c = Canvas::new(|u, v| {
                let cushion = pfbm(u, v, 10, 3, 37);
                let tuft = pnoise(u, v, 128, 41) * 0.6 + pnoise(u, v, 256, 43) * 0.4;
                let t = (cushion * 0.7 + tuft * 0.5 - 0.1).clamp(0.0, 1.0);
                let bare = ((0.36 - cushion) * 7.0).clamp(0.0, 1.0);
                let moss = [0, 1, 2].map(|i| {
                    let (d, l) = ([0.014, 0.030, 0.008][i], [0.060, 0.115, 0.022][i]);
                    d + (l - d) * t * t
                });
                let dirt = [0.035, 0.026, 0.018];
                (
                    [0, 1, 2].map(|i| moss[i] + (dirt[i] - moss[i]) * bare),
                    (0.25 + 0.5 * cushion + 0.2 * tuft) * (1.0 - 0.5 * bare),
                    0.95,
                )
            });
            c.leaves(&mut rng, 70, (7.0, 15.0), (0.7, 0.85), 0.9);
            for _ in 0..3 {
                c.twig(&mut rng);
            }
            c.finish(2.5, 0.03)
        }
        LAYER_TRAIL => {
            let mut c = Canvas::new(soil_base([0.030, 0.022, 0.016], [0.075, 0.054, 0.037], 53));
            for _ in 0..140 {
                c.pebble(&mut rng, [0.085, 0.074, 0.062]);
            }
            // 踩碎的葉片：小、暗、壓平。
            c.leaves(&mut rng, 1700, (3.5, 9.0), (0.3, 0.5), 0.42);
            c.leaves(&mut rng, 260, (8.0, 15.0), (0.5, 0.62), 0.55);
            for _ in 0..5 {
                c.twig(&mut rng);
            }
            c.finish(3.0, 0.014)
        }
        _ => unreachable!("林床只有 {LAYERS} 層"),
    }
}

/// Renderer-local conifer litter, 0.7 m per tile; no change to fground format.
pub fn needle_litter() -> LayerMips {
    let mut rng = Rng(0x4e45_4544_4c45_5331);
    let mut c = Canvas::new(soil_base([0.018, 0.012, 0.008], [0.065, 0.041, 0.019], 211));
    for i in 0..4500 {
        let value = rng.range(0.5, 1.4);
        c.leaf(
            rng.range(0.0, SIZE as f32),
            rng.range(0.0, SIZE as f32),
            rng.range(0.0, std::f32::consts::TAU),
            rng.range(5.0, 17.0),
            rng.range(0.5, 1.0),
            [0.12 * value, 0.064 * value, 0.019 * value],
            rng.range(0.3, 0.7),
            0.86,
            i,
        );
    }
    for _ in 0..14 {
        c.twig(&mut rng);
    }
    c.finish(2.0, 0.006)
}

/// 散落在林床表面的完整落葉（RGBA8 mip chain：sRGB 葉色 + 覆蓋率 alpha），疊在四層材質上：
/// 烘焙材質的葉片細碎，近看需要幾片看得出形狀的 8–12 cm 闊葉。
pub fn leaf_overlay() -> Vec<Vec<u8>> {
    let mut rng = Rng(0x51ed_270b_9f3c_a1d7);
    let mut c = Canvas::new(|_, _| ([0.0; 3], -1.0, 0.7));
    // 剛落下還沒腐爛的葉：黃、橘、淡綠、淺褐，夾幾根枯枝。各片保有自己的顏色，
    // 著色器以低頻遮罩決定哪裡成群出現（terrain.wgsl 的 fresh_a / fresh_b）。
    const FRESH: [([f32; 3], f32); 6] = [
        ([0.400, 0.260, 0.030], 0.28),
        ([0.380, 0.130, 0.025], 0.26),
        ([0.170, 0.210, 0.035], 0.10),
        ([0.260, 0.150, 0.060], 0.18),
        ([0.230, 0.060, 0.025], 0.12),
        ([0.430, 0.330, 0.060], 0.06),
    ];
    for n in 0..330u32 {
        if n % 24 == 7 {
            c.twig(&mut rng);
        }
        let mut pick = rng.next();
        let mut col = FRESH[0].0;
        for (f, w) in FRESH {
            col = f;
            if pick < w {
                break;
            }
            pick -= w;
        }
        let v = rng.range(0.7, 1.15);
        let col = [
            col[0] * v * rng.range(0.9, 1.1),
            col[1] * v,
            col[2] * v * rng.range(0.85, 1.15),
        ];
        let a = rng.range(11.0, 20.0);
        let b = a * rng.range(0.34, 0.5);
        c.leaf(
            rng.range(0.0, SIZE as f32),
            rng.range(0.0, SIZE as f32),
            rng.range(0.0, std::f32::consts::TAU),
            a,
            b,
            col,
            0.4 + 0.5 * n as f32 / 330.0,
            0.6,
            n * 31 + 5,
        );
    }
    let mut data: Vec<[f32; 4]> = c
        .color
        .iter()
        .zip(&c.height)
        .map(|(col, &h)| {
            let a = f32::from(h >= 0.0);
            [col[0] * a, col[1] * a, col[2] * a, a]
        })
        .collect();
    let mut out = Vec::new();
    let mut size = SIZE;
    loop {
        out.push(
            data.iter()
                .flat_map(|p| {
                    let inv = 1.0 / p[3].max(1e-3);
                    let srgb =
                        |c: f32| ((c * inv).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0 + 0.5) as u8;
                    [
                        srgb(p[0]),
                        srgb(p[1]),
                        srgb(p[2]),
                        (p[3] * 255.0 + 0.5) as u8,
                    ]
                })
                .collect(),
        );
        if size == 1 {
            break;
        }
        let half = size / 2;
        let mut next = Vec::with_capacity(half * half);
        for y in 0..half {
            for x in 0..half {
                let mut acc = [0.0f32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = data[(y * 2 + dy) * size + x * 2 + dx];
                    for k in 0..4 {
                        acc[k] += p[k] * 0.25;
                    }
                }
                next.push(acc);
            }
        }
        data = next;
        size = half;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_are_seamless_and_distinct() {
        let mut means = Vec::new();
        for layer in 0..=LAYERS {
            let m = if layer == LAYERS {
                needle_litter()
            } else {
                generate(layer)
            };
            assert_eq!(m.base.len(), 10);
            assert_eq!(m.base[0].len(), SIZE * SIZE * 4);
            assert_eq!(m.normal[9].len(), 4);
            // 無縫：跨左右邊界的相鄰 texel 差異不比內部相鄰 texel 大。
            let px = |x: usize, y: usize| m.arhm[0][(y * SIZE + x) * 4 + 2] as f32;
            let (mut seam, mut inner) = (0.0, 0.0);
            for y in 0..SIZE {
                seam += (px(SIZE - 1, y) - px(0, y)).abs();
                inner += (px(SIZE / 2, y) - px(SIZE / 2 + 1, y)).abs();
            }
            assert!(
                seam < inner * 2.0 + 64.0,
                "layer {layer}: {seam} vs {inner}"
            );
            means.push(m.base[9][..3].to_vec());
        }
        let overlay = leaf_overlay();
        let cover = overlay[9][3] as f32 / 255.0;
        assert!((0.15..0.6).contains(&cover), "落葉覆蓋率 {cover}");
        assert_ne!(means[LAYER_LITTER], means[LAYER_MOSS]);
        // 落葉偏紅褐、苔偏綠。
        assert!(means[LAYER_LITTER][0] > means[LAYER_LITTER][1]);
        assert!(means[LAYER_MOSS][1] > means[LAYER_MOSS][0]);
    }
}
