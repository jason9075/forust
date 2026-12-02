//! CPU mirror of the world-locked relief kernel in micro_relief.wgsl.

use glam::{Vec2, Vec3, Vec4};

pub(crate) const REACH: f32 = 27.0;
pub(crate) const SPACING: f32 = 0.125;
use crate::tuning::MicroReliefTuning;

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct MicroReliefGpu {
    pub layers: [f32; 4],
    pub shape: [f32; 4],
}

impl MicroReliefGpu {
    pub fn new(tuning: MicroReliefTuning) -> Self {
        let range = |x: f32, min: f32, max: f32, default: f32| {
            if x.is_finite() {
                x.clamp(min, max)
            } else {
                default
            }
        };
        let defaults = MicroReliefTuning::default();
        Self {
            layers: [
                range(tuning.litter_m, 0.0, 0.5, defaults.litter_m),
                range(tuning.moss_m, 0.0, 0.5, defaults.moss_m),
                range(tuning.trail_m, 0.0, 0.08, defaults.trail_m),
                range(tuning.shoulder_m, 0.0, 0.35, defaults.shoulder_m),
            ],
            shape: [
                range(tuning.gain, 0.0, 2.0, defaults.gain),
                range(tuning.wavelength_m, 1.5, 4.5, defaults.wavelength_m),
                range(tuning.persistence, 0.0, 0.65, defaults.persistence),
                mix(
                    0.05,
                    0.012,
                    range(tuning.bank_buffer, 0.0, 1.0, defaults.bank_buffer),
                ),
            ],
        }
    }

    pub fn peak(self) -> f32 {
        Vec4::from_array(self.layers).max_element().max(0.001)
    }

    pub fn cull(self) -> [f32; 2] {
        [self.peak() * self.shape[0], (self.shape[1] / 3.0).min(1.0)]
    }

    pub fn cache_matches(self, old: Self) -> bool {
        self.layers == old.layers && self.shape[1..] == old.shape[1..]
    }
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smooth(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn bits(mut h: u32) -> u32 {
    h = (h ^ (h >> 16)).wrapping_mul(0x7feb352d);
    h = (h ^ (h >> 15)).wrapping_mul(0x846ca68b);
    h ^ (h >> 16)
}

fn noise(p: Vec2, seed: u32) -> f32 {
    let i = p.floor();
    let t = p - i;
    let u = t * t * (3.0 - 2.0 * t);
    let x = i.x as i32;
    let y = i.y as i32;
    let h = |x: i32, y: i32| {
        (bits(x as u32 ^ bits(y as u32 ^ seed)) >> 8) as f32 * (2.0 / 16777215.0) - 1.0
    };
    mix(
        mix(h(x, y), h(x + 1, y), u.x),
        mix(h(x, y + 1), h(x + 1, y + 1), u.x),
        u.y,
    )
}

pub(crate) fn bands(distance_m: f32, limit: f32) -> Vec3 {
    let spacing = SPACING + ((distance_m - 15.0) / (REACH - 15.0)).clamp(0.0, 1.0) * 0.875;
    Vec3::new(
        1.0 - smooth(0.50 * limit, limit, spacing),
        1.0 - smooth(0.25 * limit, 0.50 * limit, spacing),
        1.0 - smooth(0.125 * limit, 0.25 * limit, spacing),
    )
}

pub(crate) fn micro_height(
    p: Vec2,
    tread: f32,
    moisture: f32,
    water: f32,
    cfg: MicroReliefGpu,
) -> Vec3 {
    let trail = 1.0 - smooth(0.55, 2.85, tread);
    let moss = smooth(0.48, 0.75, moisture);
    let cover = 1.0 - smooth(0.0, cfg.shape[3], water);
    let r = cfg.shape[2] * mix(1.0, 0.55, moss);
    let f = cfg.shape[1].recip();
    let n = Vec3::new(
        noise(p * f, 0x4d21),
        noise(p * (f * 2.0), 0x9b39),
        noise(p * (f * 4.0), 0x7dc1),
    );
    let amp = mix(
        mix(cfg.layers[0], cfg.layers[1], moss),
        cfg.layers[2],
        trail,
    );
    let mut h = n * Vec3::new(1.0, r, r * r) * (amp / (1.0 + r + r * r));
    let drain = 1.0 - smooth(0.0, 0.50, (tread - 1.05).abs());
    let berm = 1.0 - smooth(0.0, 0.65, (tread - 2.20).abs());
    h.y += cfg.layers[3] * (berm * (0.16 + 0.06 * n.x) - 0.26 * drain);
    h * cover
}

pub(crate) fn root_offset(p: Vec3, packed: u32, eye: Vec3, cfg: MicroReliefGpu) -> f32 {
    let distance = p.distance(eye);
    if distance >= REACH || packed == 0 {
        return 0.0;
    }
    let [a, b, c, _] = packed.to_le_bytes();
    let unpack = |v: u8| (v as i8 as f32 / 127.0).max(-1.0);
    let [peak, limit] = cfg.cull();
    (Vec3::new(unpack(a), unpack(b), unpack(c)) * peak).dot(bands(distance, limit))
}

pub(crate) fn triangle(p: Vec2, spacing: f32) -> [(Vec2, f32); 3] {
    let cell = (p / spacing).floor();
    let q = cell * spacing;
    let f = p / spacing - cell;
    let x = Vec2::X * spacing;
    let y = Vec2::Y * spacing;
    if (cell.x as i32 + cell.y as i32) % 2 == 0 {
        if f.y <= f.x {
            return [(q, 1.0 - f.x), (q + x, f.x - f.y), (q + x + y, f.y)];
        }
        return [(q, 1.0 - f.y), (q + x + y, f.x), (q + y, f.y - f.x)];
    }
    if f.x + f.y <= 1.0 {
        return [(q, 1.0 - f.x - f.y), (q + x, f.x), (q + y, f.y)];
    }
    [
        (q + x, 1.0 - f.y),
        (q + x + y, f.x + f.y - 1.0),
        (q + y, 1.0 - f.x),
    ]
}

fn linear(p: Vec2, sample: impl Fn(u32, u32) -> f32) -> f32 {
    let f = p - p.floor();
    let [x, y] = p.floor().as_uvec2().to_array();
    mix(
        mix(sample(x, y), sample(x + 1, y), f.x),
        mix(sample(x, y + 1), sample(x + 1, y + 1), f.x),
        f.y,
    )
}

fn half_distance(x: f32) -> f32 {
    // All distances are nonnegative and no greater than 32 m.
    let value = crate::terrain::f32_to_f16(x);
    let exponent = (value >> 10) as i32;
    let mantissa = (value & 1023) as f32 / 1024.0;
    if exponent == 0 {
        mantissa * 2.0_f32.powi(-14)
    } else {
        (1.0 + mantissa) * 2.0_f32.powi(exponent - 15)
    }
}

fn tread_distance(p: Vec2, trail: &crate::trail::Trail) -> f32 {
    if trail.source.points.len() < 2 {
        return 32.0;
    }
    let [x, y, w, h] = trail.gpu();
    let origin = Vec2::new(x, y);
    let size = Vec2::new(w, h);
    let local = p - origin;
    let clipped = local.clamp(Vec2::ZERO, size);
    let end = size * 4.0 - 1.0;
    let grid = (clipped * 4.0 - 0.5).clamp(Vec2::ZERO, end);
    (local - clipped).length()
        + linear(grid, |x, y| {
            let q = Vec2::new(x as f32, y as f32).min(end);
            let pos = origin + (q + 0.5) * 0.25;
            half_distance(trail.source.nearest(pos.to_array()).unwrap().0.min(32.0))
        })
}

/// Surface below a ground-following camera, at the fully resolved footprint.
/// Outdoor free-flight cameras and far-view presets use their explicit poses.
pub fn ground_height(
    terrain: &forest_terrain::Terrain,
    trail: &crate::trail::Trail,
    water: Option<&forest_terrain::water::Water>,
    p: Vec2,
) -> f32 {
    ground_height_tuned(terrain, trail, water, p, MicroReliefTuning::default())
}

pub fn ground_height_tuned(
    terrain: &forest_terrain::Terrain,
    trail: &crate::trail::Trail,
    water: Option<&forest_terrain::water::Water>,
    p: Vec2,
    tuning: MicroReliefTuning,
) -> f32 {
    let cfg = MicroReliefGpu::new(tuning);
    let weights = bands(0.0, cfg.cull()[1]) * cfg.shape[0];
    let spacing = terrain.meters_per_texel;
    if spacing != 2.0 || p.min_element() < 0.0 || p.max_element() >= terrain.extent_m() {
        return terrain.height_at(p.x, p.y);
    }

    let index = |x: u32, y: u32| {
        (y.min(terrain.size - 1) * terrain.size + x.min(terrain.size - 1)) as usize
    };
    let parent = |p: Vec2| {
        triangle(p, spacing)
            .into_iter()
            .map(|(q, w)| {
                let [x, y] = (q / spacing).as_uvec2().to_array();
                terrain.height_at_texel(x, y) * w
            })
            .sum::<f32>()
    };
    let bank = |q: Vec2| {
        water.map_or(0.0, |w| {
            linear(q / spacing, |x, y| w.banks[index(x, y)][0] as f32 / 255.0)
        })
    };
    triangle(p, SPACING)
        .into_iter()
        .map(|(q, weight)| {
            let mut bed = parent(q);
            let wet = bank(q);
            let wet_depth =
                water.map_or(0.0, |w| linear(q / spacing, |x, y| w.depth_m[index(x, y)]));
            let mut corridor = 0.0;
            if water.is_some() {
                for (v, w) in triangle(q, 0.5) {
                    let k = smooth(0.05, 0.25, bank(v)) * w;
                    if k > 0.0 {
                        let r = v / spacing;
                        let h = forest_terrain::reconstruction::sample_c1(
                            &terrain.heights,
                            terrain.size as usize,
                            r.x,
                            r.y,
                        );
                        bed += (h - parent(v)) * k;
                        corridor += k;
                    }
                }
            }
            let relief = if wet_depth > 0.0 || corridor > 0.0 || wet >= cfg.shape[3] {
                0.0
            } else {
                let moisture = linear(q / spacing, |x, y| {
                    (terrain
                        .moisture
                        .get(index(x, y))
                        .copied()
                        .unwrap_or(0.0)
                        .clamp(0.0, 1.0)
                        * 255.0)
                        .round()
                        / 255.0
                });
                micro_height(q, tread_distance(q, trail), moisture, wet, cfg).dot(weights)
            };
            (bed + relief) * weight
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shoulder_lobes_stay_shallow_at_maximum_gain() {
        let cfg = MicroReliefGpu::new(MicroReliefTuning {
            gain: 2.0,
            shoulder_m: 0.35,
            wavelength_m: 1.5,
            ..Default::default()
        });
        let mut without_shoulder = cfg;
        without_shoulder.layers[3] = 0.0;
        for y in [-3.0, 0.0, 9.0] {
            let shoulder = |tread| {
                let p = Vec2::new(tread, y);
                (micro_height(p, tread, 0.0, 0.0, cfg)
                    - micro_height(p, tread, 0.0, 0.0, without_shoulder))
                    * cfg.shape[0]
            };
            assert_eq!(shoulder(0.55), Vec3::ZERO);
            assert_eq!(shoulder(1.55), Vec3::ZERO);
            assert_eq!(shoulder(2.85), Vec3::ZERO);
            assert!(shoulder(1.05).y < -0.18);
            assert!(shoulder(2.20).y > 0.06);
            for i in 0..=300 {
                let x = i as f32 * 0.01;
                let delta = shoulder(x + 0.01) - shoulder(x);
                assert!(delta.y.abs() <= 0.55 * 0.01, "crossfall at {x}: {delta}");
            }
            assert_eq!(shoulder(1.05).dot(bands(21.0, 1.0)), 0.0);
        }
    }
}
