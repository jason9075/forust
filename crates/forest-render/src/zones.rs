//! T10 vegetation belts: the GPU side of `forest_terrain::zones`.
//!
//! The terrain crate produces an equivalent elevation per height texel. Everything
//! in it except the height itself is smooth (12 m and wider filters), so the GPU
//! gets only the *correction* at 8 m per texel and adds the full-resolution height
//! and the base elevation back in the shader:
//!
//! `equivalent = FrameUniforms.zone.x + height(xy) + zone_tex(xy).r`
//!
//! One filterable 1024² Rg16Float (about 5.6 MiB with mips) then serves the
//! compute scatter, the terrain / proxy shading and any later consumer, instead
//! of a 64 MiB unfilterable R32Float. The belt palette lives in
//! `shaders/common_types.wgsl`; `tests::palette_matches_belts_toml` keeps it equal
//! to `assets/zones/belts.toml`.

use forest_terrain::zones::ElevationLayers;

/// Elevation used when a caller supplies no zone layers: the warm-temperate
/// broadleaf belt, i.e. the look the renderer had before belts existed.
pub const LEGACY_BASE_ELEVATION: f32 = 1000.0;
const MAX_SIZE: u32 = 1024;

/// CPU zone map, full mip chain. Texel = (correction in metres, meadow field 0..1).
pub struct ZoneMap {
    /// Elevation above sea level of terrain z = 0, metres.
    pub base_elevation: f32,
    pub size: u32,
    pub mips: Vec<Vec<[f32; 2]>>,
}

fn hash(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x
        .wrapping_mul(0x9e37_79b9)
        .wrapping_add(y.wrapping_mul(0x85eb_ca6b))
        ^ seed.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    (h >> 8) as f32 / 16_777_216.0
}

fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (ix, iy) = (ix as i32 as u32, iy as i32 as u32);
    let a = hash(ix, iy, seed);
    let b = hash(ix.wrapping_add(1), iy, seed);
    let c = hash(ix, iy.wrapping_add(1), seed);
    let d = hash(ix.wrapping_add(1), iy.wrapping_add(1), seed);
    (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uy
}

impl ZoneMap {
    /// No aspect / moisture correction: belts follow the actual elevation only.
    pub fn flat(base_elevation: f32) -> Self {
        Self {
            base_elevation,
            size: 1,
            mips: vec![vec![[0.0, 0.0]]],
        }
    }

    /// Box-filter the terrain crate's layers down to at most 1024².
    pub fn build(terrain: &forest_terrain::Terrain, layers: &ElevationLayers, seed: u32) -> Self {
        let n = terrain.size as usize;
        assert_eq!(layers.equivalent_elevation.len(), n * n);
        assert_eq!(layers.ridge_exposure.len(), n * n);
        let size = terrain.size.clamp(1, MAX_SIZE) as usize;
        let cell_m = terrain.extent_m() / size as f32;
        let mut top = vec![[0.0f32; 2]; size * size];
        for (j, out) in top.iter_mut().enumerate() {
            let (x, y) = (j % size, j / size);
            let (x0, x1) = (x * n / size, ((x + 1) * n / size).max(x * n / size + 1));
            let (y0, y1) = (y * n / size, ((y + 1) * n / size).max(y * n / size + 1));
            let (mut correction, mut ridge) = (0.0f64, 0.0f64);
            for ty in y0..y1 {
                for tx in x0..x1 {
                    let i = ty * n + tx;
                    correction += (layers.equivalent_elevation[i]
                        - layers.base_elevation
                        - terrain.heights[i]) as f64;
                    ridge += layers.ridge_exposure[i] as f64;
                }
            }
            let count = ((x1 - x0) * (y1 - y0)) as f64;
            // Meadow field: exposed ridges, broken up by ~160 m and ~45 m noise so the
            // arrow-bamboo grassland has irregular edges instead of following contours.
            let (wx, wy) = ((x as f32 + 0.5) * cell_m, (y as f32 + 0.5) * cell_m);
            let noise = value_noise(wx / 160.0, wy / 160.0, seed ^ 0x5eed_0a11) * 0.65
                + value_noise(wx / 45.0, wy / 45.0, seed ^ 0x0bad_cafe) * 0.35;
            *out = [
                (correction / count) as f32,
                ((ridge / count) as f32 * 0.8 + (noise - 0.5) * 0.7 + 0.1).clamp(0.0, 1.0),
            ];
        }
        let mut mips = vec![top];
        let mut m = size;
        while m > 1 {
            let prev = mips.last().unwrap();
            let h = m / 2;
            let mut next = Vec::with_capacity(h * h);
            for y in 0..h {
                for x in 0..h {
                    let at = |dx: usize, dy: usize| prev[(y * 2 + dy) * m + x * 2 + dx];
                    let (a, b, c, d) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
                    next.push([
                        (a[0] + b[0] + c[0] + d[0]) * 0.25,
                        (a[1] + b[1] + c[1] + d[1]) * 0.25,
                    ]);
                }
            }
            mips.push(next);
            m = h;
        }
        Self {
            base_elevation: layers.base_elevation,
            size: size as u32,
            mips,
        }
    }

    pub(crate) fn upload(&self, gpu: &crate::Gpu) -> wgpu::TextureView {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("terrain-zones"),
            size: wgpu::Extent3d {
                width: self.size,
                height: self.size,
                depth_or_array_layers: 1,
            },
            mip_level_count: self.mips.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (level, data) in self.mips.iter().enumerate() {
            let w = (self.size >> level).max(1);
            let half: Vec<u16> = data
                .iter()
                .flat_map(|v| v.map(crate::terrain::f32_to_f16))
                .collect();
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&half),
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
        texture.create_view(&Default::default())
    }
}

/// Equivalent-elevation range of the T52 open grass slopes (ADR 0011).
pub const GRASSLAND_RANGE: [f32; 2] = [300.0, 2500.0];

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn edge_hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_216.0
}

/// CPU mirror of `edge_noise` in `common_types.wgsl`.
pub fn edge_noise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (cx, cy) = (ix as i32, iy as i32);
    let a = edge_hash(cx, cy);
    let b = edge_hash(cx + 1, cy);
    let c = edge_hash(cx, cy + 1);
    let d = edge_hash(cx + 1, cy + 1);
    let lo = a + (b - a) * ux;
    let hi = c + (d - c) * ux;
    lo + (hi - lo) * uy
}

/// CPU mirror of `zone_grassland` (`common_types.wgsl`): open grass slope weight
/// 0..1 for an equivalent elevation, meadow field, zone correction (`zone_tex.r`),
/// raw trail distance and world position.
pub fn grassland(elevation: f32, field: f32, correction: f32, trail_d: f32, p: [f32; 2]) -> f32 {
    let [lo, hi] = GRASSLAND_RANGE;
    let belt = smoothstep(lo - 150.0, lo + 150.0, elevation)
        * (1.0 - smoothstep(hi - 150.0, hi + 150.0, elevation));
    if belt <= 0.0 {
        return 0.0;
    }
    let f = field + (-correction / 200.0).clamp(-1.0, 1.0) * 0.12;
    let mut trail_open = 0.0;
    if trail_d < 16.0 {
        trail_open = (1.0 - smoothstep(5.0, 16.0, trail_d))
            * smoothstep(
                0.38,
                0.52,
                edge_noise(p[0] / 240.0 + 51.3, p[1] / 240.0 + 51.3),
            )
            * smoothstep(45.0, 0.0, correction);
    }
    if f <= 0.26 && (trail_open <= 0.0 || f <= -0.14) {
        return 0.0;
    }
    let patches = edge_noise(p[0] / 520.0 + 23.7, p[1] / 520.0 + 23.7) * 0.75
        + edge_noise(p[0] / 150.0 + 7.3, p[1] / 150.0 + 7.3) * 0.25;
    if patches <= 0.39 && trail_open <= 0.0 {
        return 0.0;
    }
    let ragged = (edge_noise(p[0] / 26.0 + 3.1, p[1] / 26.0 + 3.1) - 0.5) * 0.16;
    let slope_open = smoothstep(0.34, 0.62, f + ragged) * smoothstep(0.47, 0.64, patches + ragged);
    belt * slope_open.max(trail_open * smoothstep(-0.06, 0.10, f + ragged))
}

impl ZoneMap {
    /// Bilinear top-mip sample at a world position, like the shaders' `zone_tex`
    /// lookup: (equivalent-elevation correction, meadow field).
    pub fn sample(&self, extent_m: f32, p: [f32; 2]) -> [f32; 2] {
        let n = self.size as usize;
        let top = &self.mips[0];
        let fx = (p[0] / extent_m * n as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        let fy = (p[1] / extent_m * n as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(n - 1), (y0 + 1).min(n - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let mut out = [0.0; 2];
        for (k, v) in out.iter_mut().enumerate() {
            let a = top[y0 * n + x0][k] + (top[y0 * n + x1][k] - top[y0 * n + x0][k]) * tx;
            let b = top[y1 * n + x0][k] + (top[y1 * n + x1][k] - top[y1 * n + x0][k]) * tx;
            *v = a + (b - a) * ty;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn correction_survives_downsampling() {
        let params = forest_terrain::TerrainParams {
            size: 256,
            meters_per_texel: 8.0,
            ..Default::default()
        };
        let terrain = forest_terrain::generate(&params);
        let layers = forest_terrain::zones::elevation_layers(&terrain, 1900.0, params.seed);
        let map = ZoneMap::build(&terrain, &layers, params.seed);
        assert_eq!((map.size, map.base_elevation), (256, 1900.0));
        assert_eq!(map.mips.last().unwrap().len(), 1);
        // size <= 1024: one zone texel per height texel, so the shader's
        // base + height + correction reproduces the CPU layer exactly.
        let mut varied = false;
        for (i, texel) in map.mips[0].iter().enumerate() {
            let rebuilt = 1900.0 + terrain.heights[i] + texel[0];
            assert!((rebuilt - layers.equivalent_elevation[i]).abs() < 0.01);
            assert!(texel[0].abs() <= 400.01 && (0.0..=1.0).contains(&texel[1]));
            varied |= texel[0].abs() > 50.0;
        }
        assert!(varied, "aspect / moisture correction should move the belts");
    }

    /// The WGSL palette is a hand-written mirror of the asset-side belt table.
    #[test]
    fn palette_matches_belts_toml() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/zones/belts.toml");
        let text = std::fs::read_to_string(path).expect("assets/zones/belts.toml");
        let table: toml::Value = toml::from_str(&text).unwrap();
        let wgsl = crate::shaders::COMMON_TYPES;
        let fade = table["elevation_fade_m"].as_float().unwrap();
        assert!(wgsl.contains(&format!("const ZONE_FADE: f32 = {fade:.1};")));
        let belts = table["belts"].as_array().unwrap();
        assert_eq!(belts.len(), 6);
        let number = |v: &toml::Value| v.as_float().or(v.as_integer().map(|i| i as f64)).unwrap();
        for (i, belt) in belts.iter().enumerate() {
            for (key, name) in [
                ("canopy_linear_rgb", "ZONE_CANOPY"),
                ("ground_linear_rgb", "ZONE_GROUND"),
            ] {
                let c: Vec<f64> = belt[key].as_array().unwrap().iter().map(number).collect();
                let line = format!(
                    "const {name}_{i}: vec3<f32> = vec3<f32>({}, {}, {});",
                    c[0], c[1], c[2]
                );
                assert!(wgsl.contains(&line), "common_types.wgsl lacks `{line}`");
            }
            let height = number(&belt["canopy_height_m"]);
            let line = format!("const ZONE_HEIGHT_{i}: f32 = {height:.1};");
            assert!(wgsl.contains(&line), "common_types.wgsl lacks `{line}`");
            let range = belt["elevation"].as_array().unwrap();
            if i > 0 {
                let line = format!("const ZONE_EDGE_{}: f32 = {:.1};", i - 1, number(&range[0]));
                assert!(wgsl.contains(&line), "common_types.wgsl lacks `{line}`");
                assert_eq!(number(&range[0]), number(&belts[i - 1]["elevation"][1]));
            }
        }
    }

    /// `grassland` is the CPU mirror of `zone_grassland`; keep their constants equal.
    #[test]
    fn grassland_mirror_matches_wgsl() {
        let wgsl = crate::shaders::COMMON_TYPES;
        let [lo, hi] = GRASSLAND_RANGE;
        assert!(wgsl.contains(&format!("const GRASSLAND_LO: f32 = {lo:.1};")));
        assert!(wgsl.contains(&format!("const GRASSLAND_HI: f32 = {hi:.1};")));
        let start = wgsl.find("fn zone_grassland").unwrap();
        let body = &wgsl[start..start + wgsl[start..].find("\n}").unwrap()];
        for term in [
            "let f = field + clamp(-correction / 200.0, -1.0, 1.0) * 0.12;",
            "(1.0 - smoothstep(5.0, 16.0, trail_d)) * smoothstep(0.38, 0.52, edge_noise(p / 240.0 + 51.3))\n            * smoothstep(45.0, 0.0, correction);",
            "if f <= 0.26 && (trail_open <= 0.0 || f <= -0.14) { return 0.0; }",
            "if patches <= 0.39 && trail_open <= 0.0 { return 0.0; }",
            "edge_noise(p / 520.0 + 23.7) * 0.75 + edge_noise(p / 150.0 + 7.3) * 0.25",
            "(edge_noise(p / 26.0 + 3.1) - 0.5) * 0.16",
            "smoothstep(0.34, 0.62, f + ragged) * smoothstep(0.47, 0.64, patches + ragged)",
            "belt * max(slope_open, trail_open * smoothstep(-0.06, 0.10, f + ragged))",
        ] {
            assert!(body.contains(term), "zone_grassland lost `{term}`");
        }
    }

    #[test]
    fn grassland_stays_in_its_belt_and_early_outs_are_exact() {
        let mut rng = 0x1234_5678u32;
        let mut next = || {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            rng as f32 / u32::MAX as f32
        };
        let mut open = 0;
        for _ in 0..20_000 {
            let p = [next() * 8000.0, next() * 8000.0];
            let field = next();
            let g = grassland(1200.0, field, 0.0, 100.0, p);
            assert!((0.0..=1.0).contains(&g));
            open += usize::from(g > 0.5);
            assert_eq!(
                grassland(GRASSLAND_RANGE[0] - 151.0, field, 0.0, 0.0, p),
                0.0
            );
            assert_eq!(
                grassland(GRASSLAND_RANGE[1] + 151.0, field, 0.0, 0.0, p),
                0.0
            );
            // The early outs only skip points the full expression maps to zero.
            if field <= 0.26 {
                assert_eq!(g, 0.0);
            }
            // A sunny, dry slope (negative correction) is never less open.
            assert!(grassland(1200.0, field, -150.0, 100.0, p) >= g);
            // The trail only ever adds grass slope.
            assert!(grassland(1200.0, field, 0.0, 2.0, p) >= g);
        }
        // Some, not all, exposed ground in the belt is grass slope.
        assert!(open > 200 && open < 8000, "{open}");
    }
}
