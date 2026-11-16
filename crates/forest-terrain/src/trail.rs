//! Terrain-following footpath, shared by earthworks and all output masks.
use glam::Vec2;

use crate::{Terrain, smooth};

pub const BED_HALF_WIDTH: f32 = 0.65;
pub const SHOULDER_WIDTH: f32 = 0.75;
/// Maximum designed rise/run (about 10 degrees); routing aims below this.
pub const MAX_GRADE: f32 = 0.18;
/// Maximum vertical excavation or embankment relative to the original surface.
pub const MAX_EARTHWORK: f32 = 1.5;
const PREFERRED_CROSS_SLOPE: f32 = 0.577_350_26; // tan(30 degrees)

/// Polyline in Z-up metres. Heights are the designed roadbed elevations.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trail {
    pub points: Vec<[f32; 3]>,
}

impl Trail {
    /// Exact distance to the finite centreline and its interpolated elevation.
    pub fn nearest(&self, p: [f32; 2]) -> Option<(f32, f32)> {
        let p = Vec2::from_array(p);
        self.points
            .windows(2)
            .map(|pair| {
                let a = Vec2::new(pair[0][0], pair[0][1]);
                let b = Vec2::new(pair[1][0], pair[1][1]);
                let t = ((p - a).dot(b - a) / a.distance_squared(b).max(1e-12)).clamp(0.0, 1.0);
                (
                    p.distance(a.lerp(b, t)),
                    pair[0][2] + t * (pair[1][2] - pair[0][2]),
                )
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Compacted tread, with a smooth vegetated shoulder. Zero beyond 1.4 m.
    pub fn mask_at(&self, p: [f32; 2]) -> f32 {
        self.nearest(p).map_or(0.0, |(d, _)| {
            1.0 - smooth(BED_HALF_WIDTH, BED_HALF_WIDTH + SHOULDER_WIDTH, d)
        })
    }
}

// Same candidate region and scoring as the existing ground benchmark. Run on
// unmodified terrain so roadbed flattening cannot feed back into route selection.
fn ground_anchor(t: &Terrain) -> Vec2 {
    let e = t.extent_m();
    let mask = |p: Vec2| {
        let x = ((p.x / t.meters_per_texel) as u32).min(t.size - 1);
        let y = ((p.y / t.meters_per_texel) as u32).min(t.size - 1);
        t.scatter_masks[(y * t.size + x) as usize][0] as f32 / 255.0
    };
    let mut best = (f32::MIN, Vec2::splat(e * 0.5));
    for iy in 0..=16 {
        for ix in 0..=16 {
            let p = Vec2::new(
                e * 0.3 + ix as f32 * e / 48.0,
                e * 0.3 + iy as f32 * e / 48.0,
            );
            let density = (0..8)
                .map(|k| mask(p + Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_4) * 30.0))
                .sum::<f32>()
                / 8.0;
            let slope = gradient(t, p, 2.0).length();
            let score =
                density + mask(p) - slope * 3.0 - p.distance(Vec2::splat(e * 0.5)) / e * 0.5;
            if score > best.0 {
                best = (score, p);
            }
        }
    }
    best.1
}

fn gradient(t: &Terrain, p: Vec2, d: f32) -> Vec2 {
    Vec2::new(
        t.height_at(p.x + d, p.y) - t.height_at(p.x - d, p.y),
        t.height_at(p.x, p.y + d) - t.height_at(p.x, p.y - d),
    ) / (2.0 * d)
}

fn route(t: &Terrain, seed: u32) -> Trail {
    if t.size < 4 {
        return Trail::default();
    }
    let anchor = ground_anchor(t);
    let mut best = route_from(t, seed, anchor);
    let length = |trail: &Trail| {
        trail
            .points
            .windows(2)
            .map(|p| Vec2::new(p[1][0] - p[0][0], p[1][1] - p[0][1]).length())
            .sum::<f32>()
    };
    // A smooth isolated saddle may have no sufficiently long walkable exit.
    // Retry nearby gentle starts, preserving every grade/earthwork constraint.
    if length(&best) < 80.0_f32.min(t.extent_m() * 0.2) {
        for k in 0..16 {
            let a = k as f32 * std::f32::consts::FRAC_PI_4;
            let p = anchor + Vec2::from_angle(a) * if k < 8 { 32.0 } else { 64.0 };
            if p.min_element() < 4.0
                || p.max_element() > t.extent_m() - 4.0
                || gradient(t, p, 2.0).length() > 0.45
            {
                continue;
            }
            let candidate = route_from(t, seed, p);
            if length(&candidate) > length(&best) {
                best = candidate;
            }
            if length(&best) > 80.0 {
                break;
            }
        }
    }
    best
}

fn route_from(t: &Terrain, seed: u32, anchor: Vec2) -> Trail {
    let grad = gradient(t, anchor, 6.0);
    let mut dir = if grad.length() > 1e-5 {
        grad.perp().normalize()
    } else {
        Vec2::from_angle(0.63)
    };
    let h = |p: Vec2| t.height_at(p.x, p.y);
    if (h(anchor - dir * 60.0) - h(anchor)).abs() < (h(anchor + dir * 60.0) - h(anchor)).abs() {
        dir = -dir;
    }
    // Start at the old benchmark curve at s=0. Consumers should use the
    // returned polyline for the camera: re-scoring after earthworks can move it.
    // Keep the selected gentle site: a fixed side offset can land across a
    // newly sharpened ridge and invalidate the route's earthwork assumptions.
    let center = anchor;
    let local_gradient = gradient(t, center, 1.0);
    if local_gradient.length() > 1e-5 {
        let tangent = local_gradient.perp().normalize();
        dir = tangent * tangent.dot(dir).signum();
    }
    let allow_steep = gradient(t, center, 2.0).length() > PREFERRED_CROSS_SLOPE;
    let step = 2.0_f32.min(t.extent_m() / 64.0);
    let length = 420.0_f32.min(t.extent_m() * 0.25);
    let start = center.extend(t.height_at(center.x, center.y)).to_array();
    let mut halves = [vec![start], vec![start]];
    let clearance =
        2.0 * (BED_HALF_WIDTH + std::f32::consts::SQRT_2 * t.meters_per_texel + SHOULDER_WIDTH);
    let adjacent = (clearance / step).ceil() as usize + 3;
    for side in 0..2 {
        let (previous, remaining) = halves.split_at_mut(side);
        let half = &mut remaining[0];
        let mut heading = dir * if side == 0 { -1.0 } else { 1.0 };
        for k in 0..(length / step) as usize {
            let a = *half.last().unwrap();
            let p = Vec2::new(a[0], a[1]);
            // Bends vary over tens of metres; steep ground forces contouring.
            let wander = 0.08 * (k as f32 * step * 0.039 + seed as f32 * 0.17).sin();
            let mut best = None;
            for turn in -20..=20 {
                let angle = turn as f32 * 0.04;
                let v = Vec2::from_angle(angle).rotate(heading);
                let q = p + v * step;
                let margin = (t.meters_per_texel * 2.0).min(t.extent_m() * 0.05);
                if q.min_element() < margin
                    || q.max_element() > (t.size - 1) as f32 * t.meters_per_texel - margin
                {
                    continue;
                }
                let raw = t.height_at(q.x, q.y);
                let z =
                    a[2] + (raw - a[2]).clamp(-MAX_GRADE * 0.45 * step, MAX_GRADE * 0.45 * step);
                let grade = (z - a[2]) / step;
                // Route around steep terrain rather than clipping an arbitrarily
                // steep centreline into a deep trench. Reserve grade headroom for
                // interpolation on the sampled heightfield.
                if (raw - z).abs() > 0.6 {
                    continue;
                }
                if half
                    .iter()
                    .take(half.len().saturating_sub(adjacent))
                    .chain(
                        previous
                            .iter()
                            .flat_map(|points| points.iter().skip(adjacent)),
                    )
                    .any(|b| q.distance(Vec2::new(b[0], b[1])) < clearance)
                {
                    continue;
                }
                let ahead = q + v * 8.0;
                let future_grade = (t.height_at(ahead.x, ahead.y) - z) / 8.0;
                let cross = gradient(t, q, 2.0).dot(v.perp()).abs();
                let ahead_cross = gradient(t, ahead, 2.0).dot(v.perp()).abs();
                if !allow_steep && cross > PREFERRED_CROSS_SLOPE {
                    continue;
                }
                if !allow_steep && !supports_tread(t, q, v, z) {
                    continue;
                }
                // Prefer gentler traverses. An unavoidable steep reach remains
                // banked by the earthwork cap, rather than excavating a wall.
                let bank_cost = (cross - PREFERRED_CROSS_SLOPE).max(0.0).powi(2)
                    + (ahead_cross - PREFERRED_CROSS_SLOPE).max(0.0).powi(2);
                let cost = 20.0 * bank_cost
                    + 0.06 * (angle - wander).powi(2)
                    + 6.0 * (grade - 0.04).powi(2)
                    + 2.0 * future_grade.powi(2)
                    + 0.8 * (raw - z).powi(2);
                if best.as_ref().is_none_or(|(old, _, _)| cost < *old) {
                    best = Some((cost, q, z));
                }
            }
            let Some((_, q, z)) = best else {
                break;
            };
            heading = (q - p).normalize();
            half.push(q.extend(z).to_array());
        }
    }
    let [mut backward, forward] = halves;
    backward.reverse();
    backward.extend_from_slice(&forward[1..]);
    Trail { points: backward }
}

// A gentle centreline derivative alone misses a sharp crest inside a bilinear
// support cell. Reject these steps before the earthwork clamp leaves a tilted bed.
fn supports_tread(t: &Terrain, p: Vec2, heading: Vec2, z: f32) -> bool {
    let n = t.size as usize;
    for offset in [-BED_HALF_WIDTH, 0.0, BED_HALF_WIDTH] {
        let q = (p + heading.perp() * offset) / t.meters_per_texel;
        let x = (q.x.floor().max(0.0) as usize).min(n - 2);
        let y = (q.y.floor().max(0.0) as usize).min(n - 2);
        for i in [
            y * n + x,
            y * n + x + 1,
            (y + 1) * n + x,
            (y + 1) * n + x + 1,
        ] {
            if (t.heights[i] - z).abs() > MAX_EARTHWORK - 0.1 {
                return false;
            }
        }
    }
    true
}

pub(crate) fn carve(t: &mut Terrain, seed: u32) -> (Trail, Vec<f32>) {
    let trail = route(t, seed);
    let n = t.size as usize;
    let cell = t.meters_per_texel;
    let mut path_mask = vec![0.0; n * n];
    // Flatten exactly the vertices supporting cells touched by the physical
    // tread, not a uniform SQRT_2-cell-radius disc around the route. On the
    // 2 m grid this removes unnecessary rows of earthworks while retaining
    // bilinear support under the mask. Fine grids retain the 0.75 m shoulder.
    let support = BED_HALF_WIDTH + std::f32::consts::SQRT_2 * cell;
    let radius = support + SHOULDER_WIDTH;
    let mut bed_vertices = std::collections::BTreeSet::new();
    for pair in trail.points.windows(2) {
        let a = Vec2::new(pair[0][0], pair[0][1]);
        let b = Vec2::new(pair[1][0], pair[1][1]);
        let side = (b - a).normalize().perp();
        let steps = (a.distance(b) / (cell * 0.125)).ceil().max(1.0) as usize;
        for k in 0..=steps {
            for offset in [-BED_HALF_WIDTH, 0.0, BED_HALF_WIDTH] {
                let p = a.lerp(b, k as f32 / steps as f32) + side * offset;
                let x = (p.x / cell).floor().clamp(0.0, (n - 2) as f32) as usize;
                let y = (p.y / cell).floor().clamp(0.0, (n - 2) as f32) as usize;
                bed_vertices.extend([
                    y * n + x,
                    y * n + x + 1,
                    (y + 1) * n + x,
                    (y + 1) * n + x + 1,
                ]);
            }
        }
    }
    // Rasterize only segment bounds, keeping work proportional to trail length,
    // rather than querying every terrain texel against every segment.
    let mut affected = std::collections::BTreeSet::new();
    for pair in trail.points.windows(2) {
        let lo =
            Vec2::new(pair[0][0].min(pair[1][0]), pair[0][1].min(pair[1][1])) - Vec2::splat(radius);
        let hi =
            Vec2::new(pair[0][0].max(pair[1][0]), pair[0][1].max(pair[1][1])) + Vec2::splat(radius);
        for y in
            (lo.y / cell).floor().max(0.0) as usize..=((hi.y / cell).ceil() as usize).min(n - 1)
        {
            for x in
                (lo.x / cell).floor().max(0.0) as usize..=((hi.x / cell).ceil() as usize).min(n - 1)
            {
                affected.insert(y * n + x);
            }
        }
    }
    for &i in &affected {
        let p = [(i % n) as f32 * cell, (i / n) as f32 * cell];
        let Some((d, z)) = trail.nearest(p) else {
            continue;
        };
        let on_bed = bed_vertices.contains(&i);
        let blend = if on_bed {
            1.0
        } else {
            1.0 - smooth(BED_HALF_WIDTH, BED_HALF_WIDTH + SHOULDER_WIDTH, d)
        };
        // Leave the unresolved remainder as crossfall on unavoidable steep
        // terrain. Never force a horizontal bench through metres of hillside.
        let delta = (z - t.heights[i]).clamp(-MAX_EARTHWORK, MAX_EARTHWORK);
        t.heights[i] += delta * blend;
        let mask = trail.mask_at(p);
        path_mask[i] = mask;
        // Trees have clearance at the edge; herbs and ferns survive on the
        // shoulder, outside the compacted bed. Do not label the trail as rock.
        let tree_keep = if on_bed {
            0.0
        } else {
            smooth(BED_HALF_WIDTH, BED_HALF_WIDTH + SHOULDER_WIDTH, d)
        };
        let understory_keep = smooth(BED_HALF_WIDTH, BED_HALF_WIDTH + 0.35, d);
        for (k, keep) in [tree_keep, understory_keep, understory_keep]
            .into_iter()
            .enumerate()
        {
            t.scatter_masks[i][k] = (t.scatter_masks[i][k] as f32 * keep).round() as u8;
        }
    }
    // Recompute geometric normals and slopes, including adjacent stencils.
    let mut normals = affected.clone();
    for &i in &affected {
        for (dx, dy) in [(0_isize, -1_isize), (0, 1), (-1, 0), (1, 0)] {
            let (x, y) = ((i % n) as isize + dx, (i / n) as isize + dy);
            if x >= 0 && y >= 0 && x < n as isize && y < n as isize {
                normals.insert(y as usize * n + x as usize);
            }
        }
    }
    for i in normals {
        let (x, y) = (i % n, i / n);
        let (xl, xr, yb, yt) = (
            x.saturating_sub(1),
            (x + 1).min(n - 1),
            y.saturating_sub(1),
            (y + 1).min(n - 1),
        );
        let dx = (t.heights[y * n + xr] - t.heights[y * n + xl]) / ((xr - xl).max(1) as f32 * cell);
        let dy = (t.heights[yt * n + x] - t.heights[yb * n + x]) / ((yt - yb).max(1) as f32 * cell);
        t.normals[i] = glam::Vec3::new(-dx, -dy, 1.0).normalize().to_array();
        t.slopes[i] = dx.hypot(dy).atan();
    }
    (trail, path_mask)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TerrainParams, generate};

    fn hillside(cell: f32, n: u32) -> Terrain {
        let mut t = generate(&TerrainParams {
            size: n,
            meters_per_texel: cell,
            relief_m: 0.0,
            seed: 42,
        });
        t.heights.iter_mut().enumerate().for_each(|(i, h)| {
            let x = (i % n as usize) as f32 * cell;
            let y = (i / n as usize) as f32 * cell;
            *h = 20.0 + 0.55 * x + 1.8 * (y * 0.08).sin();
        });
        t.scatter_masks.fill([230, 160, 140, 0]);
        t
    }

    #[test]
    fn default_route_earthworks_audit() {
        let mut terrain = crate::generate_ungraded(&TerrainParams::default());
        let raw = terrain.heights.clone();
        let (trail, _) = carve(&mut terrain, TerrainParams::default().seed);
        let maximum = raw
            .iter()
            .zip(&terrain.heights)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        let mut cross_max = 0.0_f32;
        let mut steep = 0;
        for pair in trail.points.windows(2) {
            let a = Vec2::new(pair[0][0], pair[0][1]);
            let b = Vec2::new(pair[1][0], pair[1][1]);
            let p = a.lerp(b, 0.5);
            let v = (b - a).normalize().perp();
            let h = |p: Vec2| {
                crate::sample(
                    &raw,
                    terrain.size as usize,
                    p.x / terrain.meters_per_texel,
                    p.y / terrain.meters_per_texel,
                )
            };
            let cross = (h(p + v) - h(p - v)).abs() * 0.5;
            cross_max = cross_max.max(cross);
            steep += usize::from(cross > PREFERRED_CROSS_SLOPE);
        }
        println!(
            "default earthwork max={maximum}, cross max={} degrees, steep={steep}/{}",
            cross_max.atan().to_degrees(),
            trail.points.len()
        );
        assert!(maximum <= MAX_EARTHWORK + 0.0001);
        assert!(cross_max.atan().to_degrees() < 32.0);
        assert!(steep * 10 < trail.points.len());
    }

    #[test]
    fn earthworks_never_cut_or_fill_more_than_one_and_a_half_metres() {
        for slope in [0.55, 0.73, 1.2] {
            let mut t = hillside(2.0, 256);
            for (i, h) in t.heights.iter_mut().enumerate() {
                *h = 20.0 + slope * (i % 256) as f32 * 2.0;
            }
            let old = t.heights.clone();
            let (trail, _) = carve(&mut t, 42);
            assert!(trail.points.len() > 20, "steep terrain must retain a route");
            let maximum = old
                .iter()
                .zip(&t.heights)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0_f32, f32::max);
            assert!(maximum <= 1.5001, "slope {slope}: earthworks {maximum} m");
        }
    }

    #[test]
    fn roadbed_is_level_across_slope_and_cuts_and_fills() {
        for cell in [0.25, 2.0] {
            let mut t = hillside(cell, 256);
            let old = t.heights.clone();
            let (trail, _) = carve(&mut t, 42);
            assert!(trail.points.len() > 20);
            assert!(trail.points.windows(2).all(|p| {
                let distance = Vec2::new(p[1][0] - p[0][0], p[1][1] - p[0][1]).length();
                (p[1][2] - p[0][2]).abs() <= distance * MAX_GRADE
            }));
            let tree_density: Vec<_> = t.scatter_masks.iter().map(|m| m[0] as f32).collect();
            let mut before_cross_max = 0.0_f32;
            let mut cross_max = 0.0_f32;
            let mut grade_max = 0.0_f32;
            let mut center_error = 0.0_f32;
            for pair in trail.points.windows(2).skip(2).take(trail.points.len() - 5) {
                let a = Vec2::new(pair[0][0], pair[0][1]);
                let b = Vec2::new(pair[1][0], pair[1][1]);
                let p = a.lerp(b, 0.5);
                let across = (b - a).normalize().perp() * 0.5;
                let h = |v: Vec2| t.height_at(v.x, v.y);
                let before = |v: Vec2| crate::sample(&old, t.size as usize, v.x / cell, v.y / cell);
                before_cross_max =
                    before_cross_max.max((before(p + across) - before(p - across)).abs());
                assert_eq!(
                    crate::sample(&tree_density, t.size as usize, p.x / cell, p.y / cell),
                    0.0,
                    "tree on interpolated bed"
                );
                cross_max = cross_max.max((h(p + across) - h(p - across)).abs());
                grade_max = grade_max.max((h(b) - h(a)).abs() / a.distance(b));
                center_error = center_error.max((h(p) - (pair[0][2] + pair[1][2]) * 0.5).abs());
            }
            println!(
                "cell={cell}: cross grade before={before_cross_max:.5} after={cross_max:.5}, longitudinal={grade_max:.5}, centre error={center_error:.5} m"
            );
            assert!(cross_max < 0.08, "cross slope {cross_max}");
            assert!(
                grade_max <= MAX_GRADE + 0.005,
                "longitudinal slope {grade_max}"
            );
            assert!(
                center_error < 0.12,
                "mask/bed elevation error {center_error}"
            );
            assert!(
                old.iter().zip(&t.heights).any(|(a, b)| a - b > 0.05),
                "no uphill cut"
            );
            assert!(
                old.iter().zip(&t.heights).any(|(a, b)| b - a > 0.05),
                "no downhill fill"
            );
        }
    }

    #[test]
    fn route_contours_steep_ground_is_curved_and_not_grid_aligned() {
        let mut t = hillside(0.5, 256);
        let anchor = ground_anchor(&t);
        let (trail, _) = carve(&mut t, 42);
        assert!(trail.nearest(anchor.to_array()).unwrap().0 < 10.0);
        let mut oblique = 0;
        let mut turn = 0.0_f32;
        let mut last = None;
        for pair in trail.points.windows(2) {
            let d = Vec2::new(pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]);
            let grade = (pair[1][2] - pair[0][2]).abs() / d.length();
            assert!(grade <= MAX_GRADE);
            let dir = d.normalize();
            if dir.x.abs().min(dir.y.abs()) > 0.05 {
                oblique += 1;
            }
            if let Some(prev) = last {
                turn += dir.angle_to(prev).abs();
            }
            last = Some(dir);
        }
        assert!(oblique > trail.points.len() / 2, "grid-aligned route");
        assert!(turn > 0.5, "straight route");
        let start = trail.points.first().unwrap();
        let end = trail.points.last().unwrap();
        assert!(
            (end[0] - start[0]).abs() < (end[1] - start[1]).abs() * 0.7,
            "route climbs the fall line"
        );
    }

    #[test]
    fn mask_matches_bed_and_preserves_understory_on_shoulders() {
        let mut t = hillside(0.25, 256);
        let before = t.heights.clone();
        let (trail, path_mask) = carve(&mut t, 42);
        let mut beds = 0;
        let mut shoulders = 0;
        let mut max_jump = 0.0_f32;
        for (i, &mask) in path_mask.iter().enumerate() {
            let p = [
                (i % t.size as usize) as f32 * t.meters_per_texel,
                (i / t.size as usize) as f32 * t.meters_per_texel,
            ];
            let (d, bed) = trail.nearest(p).unwrap();
            assert_eq!(mask, trail.mask_at(p));
            if d <= BED_HALF_WIDTH {
                beds += 1;
                assert!((t.heights[i] - bed).abs() < 1e-4);
                assert_eq!(&t.scatter_masks[i][..3], &[0, 0, 0]);
            }
            if (1.05..1.4).contains(&d) {
                shoulders += 1;
                assert_eq!(t.scatter_masks[i][1], 160);
                assert_eq!(t.scatter_masks[i][2], 140);
            }
            if d > BED_HALF_WIDTH + std::f32::consts::SQRT_2 * t.meters_per_texel + SHOULDER_WIDTH {
                assert_eq!(t.heights[i], before[i]);
            }
            if i % t.size as usize + 1 < t.size as usize {
                let delta_a = t.heights[i] - before[i];
                let delta_b = t.heights[i + 1] - before[i + 1];
                max_jump = max_jump.max((delta_a - delta_b).abs());
            }
        }
        assert!(beds > 50 && shoulders > 50);
        assert!(max_jump < 0.8, "discontinuous earthworks {max_jump}");
    }

    #[test]
    fn generated_mountain_roadbeds_remain_walkable() {
        for (size, relief_m, seed) in [
            (1024, 225.0, 1),
            (1024, 225.0, 42),
            (1024, 225.0, u32::MAX),
            (4096, 900.0, u32::MAX),
        ] {
            let (t, trail, _) = crate::generate_with_trail(&TerrainParams {
                size,
                meters_per_texel: 2.0,
                relief_m,
                seed,
            });
            let length: f32 = trail
                .points
                .windows(2)
                .map(|p| Vec2::new(p[1][0] - p[0][0], p[1][1] - p[0][1]).length())
                .sum();
            assert!(length > 40.0, "seed {seed}: no usable trail {length}");
            for pair in trail.points.windows(2) {
                let a = Vec2::new(pair[0][0], pair[0][1]);
                let b = Vec2::new(pair[1][0], pair[1][1]);
                let p = a.lerp(b, 0.5);
                let side = (b - a).normalize().perp() * 0.5;
                let h = |q: Vec2| t.height_at(q.x, q.y);
                assert!(
                    (h(p + side) - h(p - side)).abs() < 0.08,
                    "seed {seed}: banked tread {} at {p:?}",
                    (h(p + side) - h(p - side)).abs()
                );
                assert!(
                    (h(b) - h(a)).abs() / a.distance(b) < MAX_GRADE + 0.005,
                    "seed {seed}: steep tread"
                );
                assert!(
                    (h(p) - (pair[0][2] + pair[1][2]) * 0.5).abs() < 0.12,
                    "seed {seed}: mask leaves tread"
                );
            }
        }
    }

    #[test]
    fn finite_end_caps_and_empty_trail() {
        let trail = Trail {
            points: vec![[0.0, 0.0, 2.0], [3.0, 4.0, 2.5]],
        };
        assert_eq!(trail.nearest([6.0, 8.0]), Some((5.0, 2.5)));
        assert_eq!(trail.mask_at([6.0, 8.0]), 0.0);
        assert_eq!(Trail::default().mask_at([0.0, 0.0]), 0.0);
    }
}
