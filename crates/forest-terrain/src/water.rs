//! Optional CPU hydrology. Existing terrain entry points remain unchanged.
//! Z-up metres; all image layers use the terrain's vertex grid, row-major.
use crate::{NEIGHBORS, Terrain, TerrainParams, smooth, trail::Trail};
use glam::{Vec2, Vec3};
use rayon::prelude::*;

/// Independent SoA layers; no GPU struct ABI or baked asset format is implied.
#[derive(Debug)]
pub struct Water {
    /// Metres; dry vertices contain the bed height. Test depth before drawing.
    pub surface_m: Vec<f32>,
    pub depth_m: Vec<f32>,
    /// World XY velocity in m/s, zero on dry ground and in lakes.
    pub velocity_mps: Vec<[f32; 2]>,
    /// UNORM8 [bank moisture, riparian vegetation, bare cobbles, cascade].
    pub banks: Vec<[u8; 4]>,
    /// Lake membership (0 = not a lake, 1-based index into `lakes`).
    pub lake_id: Vec<u16>,
    pub lakes: Vec<Lake>,
    pub crossings: Vec<Crossing>,
    pub river_camera: Option<Camera>,
    pub lake_camera: Option<Camera>,
}

#[derive(Clone, Debug)]
pub struct Lake {
    pub surface_m: f32,
    pub area_m2: f32,
    /// River vertex on the open downstream lip, in world metres.
    pub outlet: [f32; 3],
    pub center: [f32; 3],
}

#[derive(Clone, Debug)]
pub struct Camera {
    pub position: [f32; 3],
    /// Unit world-space look vector, Z-up. No Euler convention assumed.
    pub forward: [f32; 3],
}

#[derive(Clone, Debug)]
pub struct Crossing {
    /// Bank-to-bank deck endpoints in world metres. Renderer must supply a
    /// footbridge here; earthworks never dam the channel. Approaches follow
    /// the returned trail. Unsupported wide crossings terminate the trail.
    pub endpoints: [[f32; 3]; 2],
    pub clearance_m: f32,
}

/// Generate terrain, trail, tread mask and hydrology. The legacy generators
/// deliberately retain their bit-identical terrain until callers opt in here.
pub fn generate_with_water(params: &TerrainParams) -> (Terrain, Trail, Vec<f32>, Water) {
    let (mut t, mut trail, mut tread) = crate::generate_with_trail(params);
    let mut water = carve(&mut t);
    water.crossings = adapt_trail(&t, &water, &mut trail, &mut tread);
    (t, trail, tread, water)
}

// Lexicographic priority flood: spill elevation first, valley travel cost second.
// A FIFO over filled depressions creates straight rays across hills. The cost
// tie-break follows low terrain to the lowest spill instead; parents form a DAG.
fn routes(h: &[f32], n: usize, cell: f32) -> (Vec<f32>, Vec<u32>, Vec<f32>, Vec<usize>) {
    use std::{cmp::Reverse, collections::BinaryHeap};
    let mut filled = vec![f32::INFINITY; h.len()];
    let mut cost = vec![f32::INFINITY; h.len()];
    let mut next: Vec<u32> = (0..h.len() as u32).collect();
    let mut heap = BinaryHeap::new();
    let mut order = Vec::with_capacity(h.len());
    for y in 0..n {
        for x in 0..n {
            if x == 0 || y == 0 || x + 1 == n || y + 1 == n {
                let i = y * n + x;
                filled[i] = h[i];
                cost[i] = 0.0;
                heap.push(Reverse((crate::elevation_key(h[i]), 0u32, i)));
            }
        }
    }
    while let Some(Reverse((level_key, cost_bits, i))) = heap.pop() {
        if level_key != crate::elevation_key(filled[i]) || cost_bits != cost[i].to_bits() {
            continue;
        }
        order.push(i);
        let (x, y) = ((i % n) as isize, (i / n) as isize);
        for (dx, dy, inv) in NEIGHBORS {
            let (xx, yy) = (x + dx, y + dy);
            if xx < 0 || yy < 0 || xx >= n as isize || yy >= n as isize {
                continue;
            }
            let j = yy as usize * n + xx as usize;
            let level = filled[i].max(h[j]);
            let travel = cost[i] + cell / inv * (1.0 + (h[j].max(0.0) / 80.0).powi(2));
            if level < filled[j] || (level == filled[j] && travel < cost[j]) {
                filled[j] = level;
                cost[j] = travel;
                next[j] = i as u32;
                heap.push(Reverse((crate::elevation_key(level), travel.to_bits(), j)));
            }
        }
    }
    order.reverse();
    let mut area = vec![cell * cell; h.len()];
    for &i in &order {
        let j = next[i] as usize;
        if i != j {
            area[j] += area[i];
        }
    }
    (filled, next, area, order)
}

fn camera(t: &Terrain, target: Vec3, flow: Vec2, min_distance: f32) -> Camera {
    let mut best = (f32::INFINITY, target + Vec3::Z * 8.0);
    let base = flow.normalize_or_zero();
    for radius in [50.0, 70.0, 180.0, 320.0, 500.0] {
        if radius < min_distance {
            continue;
        }
        for k in 0..32 {
            let side = Vec2::from_angle(k as f32 * std::f32::consts::TAU / 32.0);
            let xy = (target.truncate() + side * radius).clamp(
                Vec2::ZERO,
                Vec2::splat((t.size - 1) as f32 * t.meters_per_texel),
            );
            let pos = xy
                .extend((t.height_at(xy.x, xy.y) + 8.0).max(target.z + 8.0_f32.max(radius * 0.4)));
            // Keep the water within a 65-degree horizontal / 16:9 frame,
            // with the look direction about eight degrees below the horizon.
            if (pos.z - target.z) / radius > 0.44 {
                continue;
            }
            // Reject a bank/ridge that hides the actual water surface.
            let visible = (1..20).all(|j| {
                let p = pos.lerp(target, j as f32 / 20.0);
                p.z > t.height_at(p.x, p.y) + 0.1
            });
            if !visible {
                continue;
            }
            let heading = (target.truncate() - xy).normalize_or_zero();
            let mut horizon = 0.0_f32;
            for j in 1..=60 {
                let distance = j as f32 * 50.0;
                let p = xy + heading * distance;
                if p.min_element() < 0.0
                    || p.max_element() > (t.size - 1) as f32 * t.meters_per_texel
                {
                    break;
                }
                horizon = horizon.max(((t.height_at(p.x, p.y) - pos.z) / distance).atan());
            }
            let score = horizon * 3.0
                + radius * 0.0005
                + (pos.z - target.z) / radius * 0.1
                + (1.0 - side.dot(base)) * 0.03;
            if score < best.0 {
                best = (score, pos);
            }
        }
    }
    Camera {
        position: best.1.to_array(),
        forward: (target
            + Vec3::Z
                * ((best.1.z - target.z) - best.1.truncate().distance(target.truncate()) * 0.14)
                    .max(0.0)
            - best.1)
            .try_normalize()
            .unwrap_or(-Vec3::Z)
            .to_array(),
    }
}

// Source area 0.08 km²: mountain streams, not every rainfall rill.
const STREAM_AREA: f32 = 80_000.0;

fn river_radius(area: f32, cell: f32) -> f32 {
    (6.0 + (area / STREAM_AREA).sqrt() * 0.65)
        .min(11.0)
        .max(cell * 0.72)
}

fn profile(
    original: &[f32],
    filled: &mut [f32],
    next: &[u32],
    area: &[f32],
    order: &[usize],
    n: usize,
    cell: f32,
) {
    for (i, z) in filled.iter_mut().enumerate() {
        *z = original[i] - 0.15;
        if area[i] < STREAM_AREA {
            continue;
        }
        // Catchment admission uses the original narrow routing stencil.
        // Widening the rendered valley must not reject an existing catchment.
        let radius = (2.5 + (area[i] / STREAM_AREA).sqrt() * 0.95)
            .min(11.0)
            .max(cell * 0.72);
        let r = (radius / cell).ceil() as isize;
        for dy in -r..=r {
            for dx in -r..=r {
                if (dx as f32).hypot(dy as f32) * cell > radius {
                    continue;
                }
                let (x, y) = ((i % n) as isize + dx, (i / n) as isize + dy);
                if x >= 0 && y >= 0 && x < n as isize && y < n as isize {
                    *z = z.min(original[y as usize * n + x as usize] - 0.15);
                }
            }
        }
    }
    for &i in order {
        let j = next[i] as usize;
        if area[i] >= STREAM_AREA && i != j {
            filled[j] = filled[j].min(filled[i] - 0.002);
        }
    }
}

// A directed, bounded-grade profile rather than independently lowered disks.
// Work downstream-to-upstream: lowering an upstream node cannot introduce a
// dam below it. The following forward sweep removes any remaining confluence
// rise. Four one-sided low-pass passes remove grid-scale grade oscillations.
const MAX_STREAM_GRADE: f32 = 0.65;
const MAX_BANK_GRADE: f32 = 1.3; // 52.4 degrees, measured across the valley.
fn smooth_profile(z: &mut [f32], next: &[u32], area: &[f32], order: &[usize], n: usize, cell: f32) {
    for &i in order.iter().rev() {
        let j = next[i] as usize;
        if i == j || area[i] < STREAM_AREA {
            continue;
        }
        let distance = Vec2::new(
            (i % n) as f32 - (j % n) as f32,
            (i / n) as f32 - (j / n) as f32,
        )
        .length()
            * cell;
        z[i] = z[i].min(z[j] + MAX_STREAM_GRADE * distance);
    }
    for _ in 0..4 {
        // Reading downstream values before changing them makes this independent
        // of tributary enumeration and avoids a full-grid scratch allocation.
        for &i in order {
            let j = next[i] as usize;
            let k = next[j] as usize;
            if area[i] >= STREAM_AREA && i != j && j != k {
                z[i] = z[i].min((z[i] + 2.0 * z[j] + z[k]) * 0.25);
            }
        }
    }
    for &i in order {
        let j = next[i] as usize;
        if area[i] >= STREAM_AREA && i != j {
            z[j] = z[j].min(z[i] - 0.002);
        }
    }
    // The low-pass changes downstream nodes too; reapply the grade constraint
    // after it, not just before it.
    for &i in order.iter().rev() {
        let j = next[i] as usize;
        if i == j || area[i] < STREAM_AREA {
            continue;
        }
        let distance = Vec2::new(
            (i % n) as f32 - (j % n) as f32,
            (i / n) as f32 - (j / n) as f32,
        )
        .length()
            * cell;
        z[i] = z[i].min(z[j] + MAX_STREAM_GRADE * distance);
    }
}

// Lower-envelope propagation gives banks a bounded cross-section instead of
// stopping a four-metre excavation abruptly at a nearly vertical wall. Only
// lowered cells enter the queue; no whole-grid heap or extra height copy.
fn grade_banks(t: &mut Terrain, w: &mut Water) {
    use std::{cmp::Reverse, collections::BinaryHeap};
    let n = t.size as usize;
    let mut heap = BinaryHeap::new();
    for (i, bank) in w.banks.iter().enumerate() {
        // Every existing low point in the corridor must be a source. Otherwise
        // propagation stops at an already-low dry shelf, leaving the next wet
        // platform untouched (the lake inlet in the accepted 8 km scene).
        if bank[0] > 0 || w.depth_m[i] > 0.0 {
            let z = t.heights[i];
            heap.push(Reverse((crate::elevation_key(z), i, z.to_bits())));
        }
    }
    while let Some(Reverse((_, i, bits))) = heap.pop() {
        let z = f32::from_bits(bits);
        if z > t.heights[i] + 0.001 {
            continue;
        }
        let (x, y) = ((i % n) as isize, (i / n) as isize);
        for (dx, dy, inv) in NEIGHBORS {
            let (x, y) = (x + dx, y + dy);
            if x < 0 || y < 0 || x >= n as isize || y >= n as isize {
                continue;
            }
            let j = y as usize * n + x as usize;
            // A wet tributary is not an immutable barrier: widening the lake
            // can put its bed many metres below that neighbouring platform.
            let cap = z + MAX_BANK_GRADE * t.meters_per_texel / inv;
            if t.heights[j] > cap + 0.001 {
                t.heights[j] = cap;
                w.banks[j][0] = w.banks[j][0].max(64);
                heap.push(Reverse((crate::elevation_key(cap), j, cap.to_bits())));
            }
        }
    }
}

// A shared wet-cell field, not independent nearest-segment planes. The lower
// envelope bounds the cross-channel discontinuity at a confluence as well as
// the longitudinal grade. A second, lake-seeded upper envelope pins reservoirs
// exactly while extending their outlet smoothly into the downstream channel.
const MAX_WATER_GRADE: f32 = 0.50;
fn continuous_water(t: &mut Terrain, w: &mut Water) {
    use std::{cmp::Reverse, collections::BinaryHeap};
    let n = t.size as usize;
    let wet: Vec<_> = (0..n * n).filter(|&i| w.depth_m[i] > 0.0).collect();
    let neighbours = |i: usize| {
        let (x, y) = ((i % n) as isize, (i / n) as isize);
        NEIGHBORS.into_iter().filter_map(move |(dx, dy, inv)| {
            let (xx, yy) = (x + dx, y + dy);
            (xx >= 0 && yy >= 0 && xx < n as isize && yy < n as isize)
                .then(|| (yy as usize * n + xx as usize, inv))
        })
    };
    // Diffuse height and depth at the same physical scale. Only opposing wet
    // pairs contribute, so affine reaches stay affine and dry heights never
    // enter a shore. Lake surface/depth remain fixed boundary conditions.
    let mut depths = w.depth_m.clone();
    for &i in &wet {
        if w.lake_id[i] == 0 {
            depths[i] = depths[i].clamp(0.12, 1.8);
        }
    }
    let mut updates = Vec::with_capacity(wet.len());
    let passes = (24.0 / t.meters_per_texel).ceil().clamp(4.0, 24.0) as usize;
    for _ in 0..passes {
        updates.clear();
        for &i in &wet {
            if w.lake_id[i] > 0 {
                continue;
            }
            let mut z = w.surface_m[i];
            let mut d = depths[i];
            let mut count = 1.0;
            let (x, y) = (i % n, i / n);
            for (dx, dy) in [(1isize, 0isize), (0, 1), (1, 1), (1, -1)] {
                let (a, b) = (
                    (x as isize + dx, y as isize + dy),
                    (x as isize - dx, y as isize - dy),
                );
                if [a, b]
                    .iter()
                    .any(|&(x, y)| x < 0 || y < 0 || x >= n as isize || y >= n as isize)
                {
                    continue;
                }
                let (a, b) = (
                    a.1 as usize * n + a.0 as usize,
                    b.1 as usize * n + b.0 as usize,
                );
                if w.depth_m[a] > 0.0 && w.depth_m[b] > 0.0 {
                    z += (w.surface_m[a] + w.surface_m[b]) * 0.5;
                    d += (depths[a] + depths[b]) * 0.5;
                    count += 1.0;
                }
            }
            updates.push((i, z / count, d / count));
        }
        for &(i, z, d) in &updates {
            w.surface_m[i] = z;
            depths[i] = d;
        }
    }
    let mut levels = w.surface_m.clone();
    for (i, z) in levels.iter_mut().enumerate() {
        if w.depth_m[i] <= 0.0 {
            *z = f32::INFINITY;
        }
    }
    let mut heap = BinaryHeap::new();
    for &i in &wet {
        let z = levels[i];
        heap.push(Reverse((crate::elevation_key(z), i, z.to_bits())));
    }
    while let Some(Reverse((_, i, bits))) = heap.pop() {
        let z = f32::from_bits(bits);
        if z > levels[i] + 1e-5 {
            continue;
        }
        for (j, inv) in neighbours(i) {
            let cap = z + MAX_WATER_GRADE * t.meters_per_texel / inv;
            if (w.depth_m[j] > 0.0 || w.banks[j][0] > 0)
                && w.lake_id[j] == 0
                && levels[j] > cap + 1e-5
            {
                levels[j] = cap;
                heap.push(Reverse((crate::elevation_key(cap), j, cap.to_bits())));
            }
        }
    }
    for &i in &wet {
        if w.lake_id[i] > 0 {
            let z = w.lakes[w.lake_id[i] as usize - 1].surface_m;
            levels[i] = z;
            heap.push(Reverse((crate::elevation_key(-z), i, z.to_bits())));
        }
    }
    while let Some(Reverse((_, i, bits))) = heap.pop() {
        let z = f32::from_bits(bits);
        if z < levels[i] - 1e-5 {
            continue;
        }
        for (j, inv) in neighbours(i) {
            let floor = z - MAX_WATER_GRADE * t.meters_per_texel / inv;
            if (w.depth_m[j] > 0.0 || w.banks[j][0] > 0) && levels[j] < floor - 1e-5 {
                levels[j] = floor;
                heap.push(Reverse((crate::elevation_key(-floor), j, floor.to_bits())));
            }
        }
    }
    // Grading bends and tributaries can leave small enclosed pits even
    // though the original centreline drains. Priority-flood only the wet
    // footprint from open boundaries and fixed lake levels. One float step
    // breaks spill flats without imposing visible stairs. Each discovered
    // cell has a strictly lower predecessor, so any downhill choice drains.
    let mut seen = vec![false; n * n];
    for &i in &wet {
        let (x, y) = (i % n, i / n);
        if w.lake_id[i] != 0 || x == 0 || y == 0 || x + 1 == n || y + 1 == n {
            seen[i] = true;
            heap.push(Reverse((crate::elevation_key(levels[i]), i, 0)));
        }
    }
    while let Some(Reverse((_, i, _))) = heap.pop() {
        for (j, _) in neighbours(i) {
            if !seen[j] && w.depth_m[j] > 0.0 {
                seen[j] = true;
                levels[j] = levels[j].max(levels[i].next_up());
                heap.push(Reverse((crate::elevation_key(levels[j]), j, 0)));
            }
        }
    }
    drop(seen);
    // The nearest-segment cross section leaves half-metre depths at its
    // outermost wet vertex. Resolve a shallow stream apron, too: an abrupt
    // deep wet/dry wedge makes subpixel all-sky SSR at distant outlets.
    // Inward distance is conservative on diagonals; it never deepens a bed.
    let mut shore_distance = vec![u16::MAX; n * n];
    let mut shore_queue = std::collections::VecDeque::new();
    for &i in &wet {
        if neighbours(i).any(|(j, _)| w.depth_m[j] == 0.0) {
            shore_distance[i] = 0;
            shore_queue.push_back(i);
        }
    }
    while let Some(i) = shore_queue.pop_front() {
        for (j, _) in neighbours(i) {
            if w.depth_m[j] > 0.0 && shore_distance[j] == u16::MAX {
                shore_distance[j] = shore_distance[i] + 1;
                shore_queue.push_back(j);
            }
        }
    }
    for &i in &wet {
        if w.lake_id[i] == 0 {
            let apron = 0.08 + shore_distance[i] as f32 * t.meters_per_texel * 0.20;
            depths[i] = depths[i].min(apron);
        }
    }
    for (i, &z) in levels.iter().enumerate() {
        if w.depth_m[i] > 0.0 {
            w.surface_m[i] = z;
            if w.lake_id[i] == 0 {
                t.heights[i] = z - depths[i].clamp(0.08, 1.8);
            }
            w.depth_m[i] = z - t.heights[i];
        }
    }
    // Keep dry neighbours above the local surface, not an entire valley fill.
    // Grade any required fill outwards as well as grading excavation: merely
    // lifting the immediate bank would transfer the cliff to its outer edge.
    for (i, bank) in w.banks.iter_mut().enumerate() {
        if w.depth_m[i] > 0.0 {
            continue;
        }
        let target = neighbours(i)
            .filter(|&(j, _)| w.depth_m[j] > 0.0)
            .map(|(j, _)| w.surface_m[j] + 0.15)
            .fold(f32::INFINITY, f32::min);
        if target.is_finite() && target > t.heights[i] {
            t.heights[i] = target;
            bank[0] = bank[0].max(64);
            heap.push(Reverse((
                crate::elevation_key(-target),
                i,
                target.to_bits(),
            )));
        }
    }
    while let Some(Reverse((_, i, bits))) = heap.pop() {
        let z = f32::from_bits(bits);
        if z < t.heights[i] - 0.001 {
            continue;
        }
        for (j, inv) in neighbours(i) {
            let floor = z - MAX_BANK_GRADE * t.meters_per_texel / inv;
            if w.depth_m[j] == 0.0 && t.heights[j] < floor - 0.001 {
                t.heights[j] = floor;
                w.banks[j][0] = w.banks[j][0].max(64);
                heap.push(Reverse((crate::elevation_key(-floor), j, floor.to_bits())));
            }
        }
    }
}

// Fit a local current after lake excavation and surface grading. The original
// centreline guides nearly flat reaches, but cannot push water up a bank.
// Blend only adjacent compass directions so interpolation cannot cut across
// a dry or uphill direction separating two arms of a confluence.
fn surface_current(w: &Water, i: usize, n: usize, cell: f32) -> (Vec2, u8) {
    let route = Vec2::from_array(w.velocity_mps[i]);
    let mut steps = [(Vec2::ZERO, 0.0, 0.0); 8];
    let mut best = 0;
    for (k, (dx, dy, inv)) in NEIGHBORS.into_iter().enumerate() {
        let x = (i % n).wrapping_add_signed(dx);
        let y = (i / n).wrapping_add_signed(dy);
        if x >= n || y >= n {
            continue;
        }
        let j = y * n + x;
        let drop = w.surface_m[i] - w.surface_m[j];
        if w.depth_m[j] <= 0.0 || drop <= 0.0 {
            continue;
        }
        let dir = Vec2::new(dx as f32, dy as f32) * inv;
        let grade = drop * inv / cell;
        // A 3% grade has the same influence as full route alignment.
        let alignment = dir.dot(route).max(0.0);
        let score = grade + 0.03 * alignment.powi(2);
        steps[k] = (dir, grade, score);
        if score > steps[best].2 {
            best = k;
        }
    }
    let (dir, grade, score) = steps[best];
    if score == 0.0 {
        return (Vec2::ZERO, 0);
    }
    // Both flanks contribute symmetrically on a straight reach. Restrict
    // the blend to the best direction and its two 45° neighbours.
    let mut heading = Vec2::ZERO;
    for (axis, _, weight) in steps {
        if axis.dot(dir) > 0.7 {
            heading += axis * (weight / score).powi(2);
        }
    }
    let speed = (0.35 + 4.0 * grade.sqrt()).min(5.0);
    let flow = heading.normalize_or_zero() * speed;
    (flow, (smooth(0.12, 0.45, grade) * 255.0) as u8)
}

fn accumulate(area: &mut [f32], open: &[bool], next: &[u32], order: &[usize], cell: f32) {
    for (i, a) in area.iter_mut().enumerate() {
        *a = if open[i] { cell * cell } else { 0.0 };
    }
    for &i in order {
        let j = next[i] as usize;
        if i != j {
            area[j] += area[i];
        }
    }
}

// D8 can route two catchments down parallel diagonals on the same hillside.
// At a new headwater, look for an established stream just uphill that can
// drain into it directly. Only join long parallel runs, never cross a ridge
// or reverse a priority-flood edge (the order is reused for accumulation).
fn join_parallel_heads(
    h: &[f32],
    next: &mut [u32],
    area: &[f32],
    order: &[usize],
    n: usize,
    cell: f32,
) -> bool {
    let mut rank = vec![0u32; h.len()];
    let mut incoming = vec![false; h.len()];
    for (k, &i) in order.iter().enumerate() {
        rank[i] = k as u32;
        if area[i] >= STREAM_AREA {
            incoming[next[i] as usize] = true;
        }
    }
    let pos = |i: usize| Vec2::new((i % n) as f32, (i / n) as f32) * cell;
    let mut changed = false;
    for &i in order {
        if area[i] < STREAM_AREA || incoming[i] {
            continue;
        }
        for (dx, dy, inv) in NEIGHBORS {
            let mut j = i;
            for _ in 0..(60.0 * inv / cell) as usize {
                let x = (j % n).wrapping_add_signed(dx);
                let y = (j / n).wrapping_add_signed(dy);
                if x >= n || y >= n {
                    break;
                }
                let k = y * n + x;
                if h[k] <= h[j] || rank[k] >= rank[j] {
                    break;
                }
                j = k;
                if area[j] < STREAM_AREA {
                    continue;
                }
                let separation = pos(j) - pos(i);
                let mut a = i;
                let mut b = j;
                for _ in 0..(100.0 / cell).ceil() as usize {
                    a = next[a] as usize;
                    b = next[b] as usize;
                }
                let run = pos(a) - pos(i);
                if a == b
                    || run.length() < 80.0
                    || separation.length() < 14.0
                    || run.normalize().dot(separation.normalize()).abs() > 0.8
                    || (pos(b) - pos(a) - separation).length() > 18.0
                {
                    break;
                }
                while j != i {
                    let k = j.wrapping_add_signed(-dy * n as isize - dx);
                    next[j] = k as u32;
                    j = k;
                }
                changed = true;
                break;
            }
        }
    }
    changed
}

// D8 alternates diagonal and axial steps on oblique slopes. Average
// symmetric pairs of centreline points over a short reach before
// sweeping the banks. Stop at forks and leave all outlets in place.
fn channel_offset(
    k: usize,
    next: &[u32],
    area: &[f32],
    joined: &[bool],
    n: usize,
    cell: f32,
) -> Vec2 {
    let pos = |j: usize| Vec2::new((j % n) as f32, (j / n) as f32) * cell;
    let xy = pos(k);
    let mut up = k;
    let mut down = k;
    let mut shift = Vec2::ZERO;
    let mut weight = 1.0;
    for _ in 0..(18.0 / cell).min(10.0) as usize {
        if next[down] as usize == down {
            break;
        }
        let mut incoming = NEIGHBORS.iter().filter_map(|&(dx, dy, _)| {
            let x = (up % n).wrapping_add_signed(dx);
            let y = (up / n).wrapping_add_signed(dy);
            if x >= n || y >= n {
                return None;
            }
            let j = y * n + x;
            (area[j] >= STREAM_AREA && next[j] as usize == up).then_some(j)
        });
        let Some(j) = incoming.next() else {
            break;
        };
        if incoming.next().is_some() {
            break;
        }
        up = j;
        down = next[down] as usize;
        shift += pos(up) + pos(down) - 2.0 * xy;
        weight += 2.0;
    }
    shift /= weight;
    if joined[k] {
        shift += 7.0
            * Vec2::new(
                crate::noise(xy.x / 62.0, xy.y / 62.0, 731) - 0.5,
                crate::noise(xy.x / 62.0, xy.y / 62.0, 732) - 0.5,
            );
    }
    // Keep even the narrowest channel over its routed centreline.
    shift.clamp_length_max(3.5)
}

fn carve(t: &mut Terrain) -> Water {
    let n = t.size as usize;
    let cell = t.meters_per_texel;
    let len = n * n;
    let mut w = Water {
        surface_m: t.heights.clone(),
        depth_m: vec![0.0; len],
        velocity_mps: vec![[0.0; 2]; len],
        banks: vec![[0; 4]; len],
        lake_id: vec![0; len],
        lakes: Vec::new(),
        crossings: Vec::new(),
        river_camera: None,
        lake_camera: None,
    };
    if n < 3 || t.heights.iter().all(|h| *h == t.heights[0]) {
        return w;
    }
    let original = t.heights.clone();
    let (mut filled, mut next, mut area, order) = routes(&original, n, cell);
    // Breach the outlet sill, rather than drawing elevated water across the
    // artificial flood fill. Confluences take the lowest incoming profile.
    // The routing fill is scratch storage, reused for actual water elevations.
    profile(&original, &mut filled, &next, &area, &order, n, cell);
    // The mountain generator contains deep closed basins. Do not force them to
    // discharge through hundreds of metres of ridge: render only catchments
    // with an open, shallow-breachable outlet. Reaccumulate their actual area,
    // so a rejected basin cannot create a source halfway down a hillside.
    let mut open = vec![false; len];
    for &i in order.iter().rev() {
        let j = next[i] as usize;
        open[i] = (i == j || open[j]) && original[i] - filled[i] <= 8.0;
    }
    accumulate(&mut area, &open, &next, &order, cell);
    // Reuse the profile scratch for the new accumulation. Only widen
    // reaches that gained runoff, ending at the old confluence.
    let mut joined = open;
    if join_parallel_heads(&original, &mut next, &area, &order, n, cell) {
        accumulate(&mut filled, &joined, &next, &order, cell);
        for (i, gained) in joined.iter_mut().enumerate() {
            *gained = filled[i] > area[i];
        }
        std::mem::swap(&mut filled, &mut area);
    } else {
        joined.fill(false);
    }
    profile(&original, &mut filled, &next, &area, &order, n, cell);
    smooth_profile(&mut filled, &next, &area, &order, n, cell);
    let mut closest = vec![f32::INFINITY; len];
    let mut owner = vec![u32::MAX; len];
    let mut river_target = None;
    let mut pool_candidate = None;
    let mut pool_score = f32::INFINITY;
    for &i in &order {
        if area[i] < STREAM_AREA {
            continue;
        }
        let j = next[i] as usize;
        let p = Vec2::new((i % n) as f32, (i / n) as f32) * cell;
        let q = Vec2::new((j % n) as f32, (j / n) as f32) * cell;
        let shift = channel_offset(i, &next, &area, &joined, n, cell);
        let span = q - p + channel_offset(j, &next, &area, &joined, n, cell) - shift;
        let length = span.length();
        let v = span.normalize_or_zero();
        let slope = ((filled[i] - filled[j]) / length.max(1e-5)).max(0.0);
        let mut radius = river_radius(area[i], cell);
        if joined[i] {
            radius = (radius + 3.0 * (crate::noise(p.x / 25.0, p.y / 25.0, 733) - 0.5)).max(6.0);
        }
        let depth = (0.25 + 0.12 * (area[i] / STREAM_AREA).sqrt()).min(1.8);
        // Keep the routed profile continuous. A fixed-height disk at each D8
        // vertex makes even a gently sloping stream into a flight of stairs.
        let centre_z = filled[i];
        let bend = 0.5 + 0.5 * (p.x * 0.031 + (p.y * 0.047).sin() * 1.7).sin();
        let beach =
            (4.0 + 2.0 * (area[i] / STREAM_AREA).sqrt()).clamp(6.0, 20.0) * (0.8 + 0.5 * bend);
        let r = ((radius + beach + 12.0 + shift.length()) / cell).ceil() as isize;
        for dy in -r..=r {
            for dx in -r..=r {
                let (x, y) = ((i % n) as isize + dx, (i / n) as isize + dy);
                if x < 0 || y < 0 || x >= n as isize || y >= n as isize {
                    continue;
                }
                let k = y as usize * n + x as usize;
                let delta = Vec2::new(dx as f32, dy as f32) * cell - shift;
                let along = delta.dot(v).clamp(0.0, length);
                let dist = (delta - v * along).length();
                let z = centre_z - slope * along;
                let bank = (1.0 - smooth(radius, radius + beach + 12.0, dist))
                    * (1.0 - smooth(1.0, 9.0, (t.heights[k] - filled[i]).max(0.0)));
                w.banks[k][0] = w.banks[k][0].max((bank * 255.0) as u8);
                if dist <= radius + beach {
                    let cobble = 1.0 - smooth(radius, radius + beach, dist);
                    // Narrow channels sit in the bottom, with a dry cobble bench.
                    if dist <= radius {
                        let bed = z - depth * (1.0 - 0.7 * (dist / radius).powi(2));
                        if dist < closest[k]
                            || (dist == closest[k] && (bed < t.heights[k] || k == i))
                        {
                            closest[k] = dist;
                            owner[k] = i as u32;
                            t.heights[k] = original[k].min(bed);
                            w.surface_m[k] = z;
                            // Until the final grading pass this holds the route only.
                            w.velocity_mps[k] = v.to_array();
                        }
                        w.depth_m[k] = (w.surface_m[k] - t.heights[k]).max(0.0);
                    } else if w.depth_m[k] == 0.0 {
                        // Dry flood bench: shallow grade, bounded excavation on steep banks.
                        let bench = z + 0.15 + (dist - radius).max(0.0) * 0.04;
                        let join = smooth(radius, radius + beach, dist);
                        let grade = bench * (1.0 - join) + original[k] * join;
                        t.heights[k] = t.heights[k].min(grade.max(original[k] - 4.0));
                    }
                    w.banks[k][2] = w.banks[k][2].max(
                        (cobble * (1.0 - smooth(2.0, 7.0, (t.heights[k] - z).max(0.0))) * 255.0)
                            as u8,
                    );
                }
            }
        }
        let margin = 80.0_f32.max(cell * 3.0);
        let interior = p.min_element() > margin && p.max_element() < (n - 1) as f32 * cell - margin;
        if interior && area[i] > STREAM_AREA * 8.0 {
            if river_target.is_none() && slope > 0.04 && slope < 0.3 {
                river_target = Some((i, v));
            }
            // Choose a widening in a low-gradient main channel. Explicitly carve
            // a small connected basin, opening its downstream lip to this river.
            let cross = v.perp() * 12.0;
            let side_height =
                crate::sample(&original, n, (p.x + cross.x) / cell, (p.y + cross.y) / cell).max(
                    crate::sample(&original, n, (p.x - cross.x) / cell, (p.y - cross.y) / cell),
                );
            let score = slope
                + (side_height - original[i]).max(0.0) * 0.003
                + (original[i] - filled[i]).max(0.0) * 0.02
                + original[i] * 0.00003;
            if score < pool_score {
                pool_score = score;
                pool_candidate = Some(i);
            }
        }
    }
    drop((closest, joined));
    // A channel-widening lake is intentional: avoids treating priority-flood
    // routing fill as a physically horizontal reservoir across entire valleys.
    if let Some(i) = pool_candidate {
        widen_lake(t, &mut w, i, &next);
    }
    // The lake is excavated after routing. Feed its boundary levels back into
    // the DAG before sampling tributary planes; otherwise the pre-lake profile
    // remains suspended above the new reservoir. Ownership records only the
    // generating centreline segment, not a persistent instance/asset format.
    let before_lake = filled.clone();
    for &i in &order {
        if w.lake_id[i] > 0 && area[i] >= STREAM_AREA {
            filled[i] = filled[i].min(w.surface_m[i]);
        }
    }
    for &i in order.iter().rev() {
        let j = next[i] as usize;
        if i == j || area[i] < STREAM_AREA {
            continue;
        }
        let distance = Vec2::new(
            (i % n) as f32 - (j % n) as f32,
            (i / n) as f32 - (j / n) as f32,
        )
        .length()
            * cell;
        filled[i] = filled[i].min(filled[j] + MAX_WATER_GRADE * distance);
    }
    for &i in &order {
        let j = next[i] as usize;
        if i != j && area[i] >= STREAM_AREA {
            filled[j] = filled[j].min(filled[i] - 0.002);
        }
    }
    for (k, &source) in owner.iter().enumerate() {
        if source != u32::MAX && w.depth_m[k] > 0.0 && w.lake_id[k] == 0 {
            let drop = (before_lake[source as usize] - filled[source as usize]).max(0.0);
            w.surface_m[k] -= drop;
            t.heights[k] -= drop;
        }
    }
    drop((owner, before_lake));
    continuous_water(t, &mut w);
    // Lake widening excavates its own banks too; grade after both operations.
    grade_banks(t, &mut w);
    drop((filled, next, area, order));
    for i in 0..len {
        if w.depth_m[i] > 0.0 {
            w.depth_m[i] = (w.surface_m[i] - t.heights[i]).max(0.0);
            if w.lake_id[i] == 0 {
                let (flow, cascade) = surface_current(&w, i, n, cell);
                w.velocity_mps[i] = flow.to_array();
                w.banks[i][3] = cascade;
            }
            w.banks[i][0] = 255;
            t.scatter_masks[i] = [0, 0, 0, 255];
            t.channels[i] = 1.0;
        } else {
            w.surface_m[i] = t.heights[i];
            w.velocity_mps[i] = [0.0; 2];
            let wet = w.banks[i][0] as f32 / 255.0;
            let bare = w.banks[i][2] as f32 / 255.0;
            w.banks[i][1] = (wet * (1.0 - bare) * 255.0) as u8;
            t.scatter_masks[i][0] = (t.scatter_masks[i][0] as f32 * (1.0 - bare)) as u8;
            t.scatter_masks[i][1] = t.scatter_masks[i][1].max(w.banks[i][1]);
            t.scatter_masks[i][3] = t.scatter_masks[i][3].max(w.banks[i][2]);
        }
        t.moisture[i] = t.moisture[i].max(w.banks[i][0] as f32 / 255.0);
    }
    // Leave room for mature crowns, not just their roots: a 10 m open margin.
    let clearance = 10.0_f32.max(cell * 1.5);
    let halo = (clearance / cell).ceil() as isize;
    for i in 0..len {
        if w.depth_m[i] <= 0.0 {
            continue;
        }
        for dy in -halo..=halo {
            for dx in -halo..=halo {
                if (dx as f32).hypot(dy as f32) * cell > clearance {
                    continue;
                }
                let (x, y) = ((i % n) as isize + dx, (i / n) as isize + dy);
                if x >= 0 && y >= 0 && x < n as isize && y < n as isize {
                    t.scatter_masks[y as usize * n + x as usize][0] = 0;
                }
            }
        }
    }
    // Carving changes geometry; leave vegetation-scale mountain slopes intact.
    t.normals
        .par_iter_mut()
        .zip(t.slopes.par_iter_mut())
        .enumerate()
        .for_each(|(i, (normal, slope))| {
            let (x, y) = (i % n, i / n);
            let (l, r, b, u) = (
                x.saturating_sub(1),
                (x + 1).min(n - 1),
                y.saturating_sub(1),
                (y + 1).min(n - 1),
            );
            let dx = (t.heights[y * n + r] - t.heights[y * n + l]) / ((r - l).max(1) as f32 * cell);
            let dy = (t.heights[u * n + x] - t.heights[b * n + x]) / ((u - b).max(1) as f32 * cell);
            *normal = Vec3::new(-dx, -dy, 1.0).normalize().to_array();
            *slope = dx.hypot(dy).atan();
        });
    if let Some((i, v)) = river_target {
        w.river_camera = Some(camera(
            t,
            Vec3::new((i % n) as f32 * cell, (i / n) as f32 * cell, w.surface_m[i]),
            v,
            500.0, // Overview: do not move inside the newly opened channel.
        ));
    }
    if let Some(lake) = w.lakes.first() {
        w.lake_camera = Some(camera(t, Vec3::from_array(lake.center), Vec2::Y, 0.0));
    }
    w
}

fn widen_lake(t: &mut Terrain, w: &mut Water, i: usize, next: &[u32]) {
    let n = t.size as usize;
    let cell = t.meters_per_texel;
    let center = Vec2::new((i % n) as f32, (i / n) as f32) * cell;
    let downstream = next[i] as usize;
    let neighbor = Vec2::new((downstream % n) as f32, (downstream / n) as f32) * cell;
    let axis = (center - neighbor).normalize_or_zero();
    if axis == Vec2::ZERO {
        return;
    }
    // A small valley lake must remain legible from mountain viewpoints.
    // Bound the widening locally; the existing downstream lip stays open.
    let radius = 500.0_f32.max(cell * 2.0);
    let mut lip = downstream;
    for _ in 0..n * n {
        let p = Vec2::new((lip % n) as f32, (lip / n) as f32) * cell - center;
        let d =
            ((p.dot(axis) / radius).powi(2) + (p.dot(axis.perp()) / (radius * 0.7)).powi(2)).sqrt();
        if d > 1.0 || next[lip] as usize == lip {
            break;
        }
        lip = next[lip] as usize;
    }
    let outlet = Vec2::new((lip % n) as f32, (lip / n) as f32) * cell;
    let level = w.surface_m[lip].min(w.surface_m[i]);
    let r = (radius / cell).ceil() as isize;
    let mut count = 0;
    // Flood from the channel through a bounded ellipse: a single connected lake
    // with a level lip at the downstream channel vertex, never disconnected dots.
    let mut queue = std::collections::VecDeque::from([i]);
    let mut visited = std::collections::BTreeSet::from([i]);
    while let Some(k) = queue.pop_front() {
        let p = Vec2::new((k % n) as f32, (k / n) as f32) * cell - center;
        let d =
            ((p.dot(axis) / radius).powi(2) + (p.dot(axis.perp()) / (radius * 0.7)).powi(2)).sqrt();
        // Low-frequency coves break the ellipse without disconnected pools.
        let coves = 0.035 * (p.x * 0.019).sin() + 0.025 * (p.y * 0.027 + p.x * 0.009).sin();
        if d > 1.0 + coves || t.heights[k] > level + 4.0 {
            continue;
        }
        let bed = level - (0.35 + 7.5 * (1.0 - d * d)).max(0.12);
        t.heights[k] = t.heights[k].min(bed);
        w.surface_m[k] = level;
        w.depth_m[k] = level - t.heights[k];
        w.velocity_mps[k] = [0.0; 2];
        w.lake_id[k] = 1;
        w.banks[k][3] = 0;
        count += 1;
        for (dx, dy, _) in NEIGHBORS {
            let (x, y) = ((k % n) as isize + dx, (k / n) as isize + dy);
            if x < 0 || y < 0 || x >= n as isize || y >= n as isize {
                continue;
            }
            let j = y as usize * n + x as usize;
            if visited.insert(j) {
                queue.push_back(j);
            }
        }
    }
    if count == 0 {
        return;
    }
    // Distance from the actual irregular shoreline, rather than the ellipse,
    // controls the shallow shelf and the dry transition back to the old slope.
    let mut shore_distance = vec![u16::MAX; n * n];
    let mut shore_queue = std::collections::VecDeque::new();
    for &k in &visited {
        if w.lake_id[k] == 0 {
            continue;
        }
        let edge = NEIGHBORS.iter().any(|&(dx, dy, _)| {
            let (x, y) = ((k % n) as isize + dx, (k / n) as isize + dy);
            x < 0
                || y < 0
                || x >= n as isize
                || y >= n as isize
                || w.lake_id[y as usize * n + x as usize] == 0
        });
        if edge {
            shore_distance[k] = 0;
            shore_queue.push_back(k);
        }
    }
    while let Some(k) = shore_queue.pop_front() {
        let distance = shore_distance[k] as f32 * cell;
        if w.lake_id[k] > 0 {
            let depth = (0.12 + distance * 0.12).min(7.85);
            t.heights[k] = t.heights[k].max(level - depth);
            w.depth_m[k] = level - t.heights[k];
            w.banks[k][2] = ((1.0 - smooth(0.0, 8.0, distance)) * 255.0) as u8;
        } else {
            if distance > 20.0 {
                continue;
            }
            let blend = smooth(0.0, 20.0, distance);
            let shelf = level + 0.12 + distance * 0.14;
            // Do not change other wet channels or close the downstream outlet.
            if w.depth_m[k] == 0.0 {
                t.heights[k] = t.heights[k].min(shelf * (1.0 - blend) + t.heights[k] * blend);
                w.banks[k][0] = w.banks[k][0].max(((1.0 - blend) * 255.0) as u8);
                w.banks[k][2] =
                    w.banks[k][2].max(((1.0 - smooth(2.0, 9.0, distance)) * 210.0) as u8);
            }
        }
        for &(dx, dy, _) in &NEIGHBORS {
            let (x, y) = ((k % n) as isize + dx, (k / n) as isize + dy);
            if x < 0 || y < 0 || x >= n as isize || y >= n as isize {
                continue;
            }
            let j = y as usize * n + x as usize;
            if shore_distance[j] == u16::MAX {
                shore_distance[j] = shore_distance[k] + 1;
                shore_queue.push_back(j);
            }
        }
    }
    // Damp, bare transition ring without a hard vegetation edge.
    for dy in -r - 8..=r + 8 {
        for dx in -r - 8..=r + 8 {
            let (x, y) = ((i % n) as isize + dx, (i / n) as isize + dy);
            if x < 0 || y < 0 || x >= n as isize || y >= n as isize {
                continue;
            }
            let k = y as usize * n + x as usize;
            let p = Vec2::new(dx as f32, dy as f32) * cell;
            let d = ((p.dot(axis) / radius).powi(2)
                + (p.dot(axis.perp()) / (radius * 0.7)).powi(2))
            .sqrt();
            let wet = (1.0 - smooth(1.0, 1.45, d))
                * (1.0 - smooth(1.0, 7.0, (t.heights[k] - level).max(0.0)));
            w.banks[k][0] = w.banks[k][0].max((wet * 255.0) as u8);
        }
    }
    w.lakes.push(Lake {
        surface_m: level,
        area_m2: count as f32 * cell * cell,
        outlet: outlet.extend(level).to_array(),
        center: center.extend(level).to_array(),
    });
}

fn adapt_trail(t: &Terrain, w: &Water, trail: &mut Trail, tread: &mut [f32]) -> Vec<Crossing> {
    let n = t.size as usize;
    let index = |p: [f32; 3]| {
        ((p[1] / t.meters_per_texel).round() as usize).min(n - 1) * n
            + ((p[0] / t.meters_per_texel).round() as usize).min(n - 1)
    };
    let mut crossings = Vec::new();
    let mut k = 0;
    while k < trail.points.len() {
        if w.depth_m[index(trail.points[k])] == 0.0 {
            k += 1;
            continue;
        }
        let start = k.saturating_sub(2);
        let mut end = k;
        let mut level = f32::NEG_INFINITY;
        while end < trail.points.len() && w.depth_m[index(trail.points[end])] > 0.0 {
            level = level.max(w.surface_m[index(trail.points[end])]);
            end += 1;
        }
        end = (end + 1).min(trail.points.len() - 1);
        let a = Vec3::from_array(trail.points[start]);
        let b = Vec3::from_array(trail.points[end]);
        if start == 0 || end + 1 >= trail.points.len() || a.truncate().distance(b.truncate()) > 16.0
        {
            trail.points.truncate(start);
            break;
        }
        let deck = trail.points[start..=end]
            .iter()
            .map(|p| p[2])
            .fold(level + 1.0, f32::max);
        for p in &mut trail.points[start..=end] {
            p[2] = p[2].max(deck);
        }
        // Grade-limited approaches on either side of the deck.
        for j in (0..start).rev() {
            let distance = Vec2::new(
                trail.points[j][0] - trail.points[j + 1][0],
                trail.points[j][1] - trail.points[j + 1][1],
            )
            .length();
            trail.points[j][2] =
                trail.points[j][2].max(trail.points[j + 1][2] - crate::trail::MAX_GRADE * distance);
        }
        for j in end + 1..trail.points.len() {
            let distance = Vec2::new(
                trail.points[j][0] - trail.points[j - 1][0],
                trail.points[j][1] - trail.points[j - 1][1],
            )
            .length();
            trail.points[j][2] =
                trail.points[j][2].max(trail.points[j - 1][2] - crate::trail::MAX_GRADE * distance);
        }
        crossings.push(Crossing {
            endpoints: [trail.points[start], trail.points[end]],
            clearance_m: 1.0,
        });
        k = end + 1;
    }
    for (i, value) in tread.iter_mut().enumerate() {
        if *value > 0.0
            && (w.depth_m[i] > 0.0
                || trail.mask_at([
                    (i % n) as f32 * t.meters_per_texel,
                    (i / n) as f32 * t.meters_per_texel,
                ]) == 0.0)
        {
            *value = 0.0;
        }
    }
    crossings
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_tracks_the_graded_surface_and_avoids_dry_banks() {
        let mut t = crate::generate(&TerrainParams {
            size: 32,
            meters_per_texel: 2.0,
            relief_m: 0.0,
            ..Default::default()
        });
        t.heights.fill(20.0);
        let mut w = carve(&mut t);
        let i = 16 * 32 + 16;
        w.velocity_mps[i] = Vec2::X.to_array();
        w.depth_m[i] = 0.5;
        w.depth_m[i + 1] = 0.5;
        w.surface_m[i + 1] = 20.2; // original route now points uphill
        w.surface_m[i - 1] = 10.0; // low but dry
        assert_eq!(surface_current(&w, i, 32, 2.0), (Vec2::ZERO, 0));
        w.depth_m[i + 32] = 0.5;
        w.surface_m[i + 32] = 19.0;
        let (steep, foam) = surface_current(&w, i, 32, 2.0);
        assert!(steep.y > 0.0 && steep.x == 0.0);
        assert_eq!(foam, 255);
        w.surface_m[i + 32] = 19.98;
        let (gentle, foam) = surface_current(&w, i, 32, 2.0);
        assert!(gentle.y > 0.0 && gentle.y < steep.y);
        assert_eq!(foam, 0);
        w.velocity_mps[i] = Vec2::Y.to_array();
        for j in [i + 31, i + 33] {
            w.depth_m[j] = 0.5;
            w.surface_m[j] = 19.98;
        }
        let (straight, _) = surface_current(&w, i, 32, 2.0);
        assert!(straight.x.abs() < 1e-6 && straight.y > 0.0);
    }

    #[test]
    fn every_interior_stream_current_has_a_strictly_lower_wet_successor() {
        let n = 512;
        let (_, _, _, w) = generate_with_water(&TerrainParams {
            size: n as u32,
            meters_per_texel: 16.0,
            ..Default::default()
        });
        let mut checked = 0;
        for i in 0..n * n {
            let (x, y) = (i % n, i / n);
            let flow = Vec2::from_array(w.velocity_mps[i]);
            if w.depth_m[i] <= 0.0 || w.lake_id[i] != 0 {
                assert_eq!(flow, Vec2::ZERO);
                assert_eq!(w.banks[i][3], 0);
            } else if x > 0 && y > 0 && x + 1 < n && y + 1 < n {
                assert!(flow.length() > 0.0, "stalled at {i}");
                let (dx, dy, _) = NEIGHBORS
                    .into_iter()
                    .max_by_key(|&(dx, dy, inv)| {
                        crate::elevation_key(flow.dot(Vec2::new(dx as f32, dy as f32)) * inv)
                    })
                    .unwrap();
                let j = y.wrapping_add_signed(dy) * n + x.wrapping_add_signed(dx);
                assert!(w.depth_m[j] > 0.0, "dry successor at {i}");
                assert!(w.surface_m[j] < w.surface_m[i], "pool or cycle at {i}");
                checked += 1;
            }
        }
        assert!(checked > 1000);
    }

    #[test]
    fn routed_profile_is_monotone_and_has_bounded_grade() {
        let n = 64usize;
        let mut z: Vec<_> = (0..n * n)
            .map(|i| (i / n) as f32 * 0.4 + if i / n > 30 { 12.0 } else { 0.0 })
            .collect();
        let next: Vec<_> = (0..n * n).map(|i| i.saturating_sub(n) as u32).collect();
        let area = vec![STREAM_AREA; n * n];
        let order: Vec<_> = (0..n * n).rev().collect();
        smooth_profile(&mut z, &next, &area, &order, n, 2.0);
        for i in n..n * n {
            let drop = z[i] - z[next[i] as usize];
            assert!(drop >= 0.0, "uphill stream at {i}: {drop}");
            assert!(
                drop <= 2.0 * MAX_STREAM_GRADE + 0.0001,
                "grid-scale waterfall at {i}: {drop}"
            );
            // A constant-depth bed shares the monotone surface profile.
            assert!(z[i] - 0.37 >= z[next[i] as usize] - 0.37);
        }
    }

    #[test]
    fn channel_cross_section_resolves_at_least_six_cells() {
        assert!(river_radius(STREAM_AREA, 2.0) * 2.0 >= 12.0);
        let p = TerrainParams {
            size: 32,
            meters_per_texel: 2.0,
            relief_m: 0.0,
            ..Default::default()
        };
        let mut t = crate::generate(&p);
        t.heights.fill(100.0);
        let mut w = carve(&mut t);
        let center = 16 * 32 + 16;
        w.surface_m[center] = 20.0;
        w.depth_m[center] = 0.5;
        t.heights[center] = 19.5;
        grade_banks(&mut t, &mut w);
        assert!(t.heights[16 * 32 + 17] <= 20.15 + 2.0 * MAX_BANK_GRADE + 0.001);
        for x in 18..31 {
            let rise = t.heights[16 * 32 + x] - t.heights[16 * 32 + x - 1];
            assert!(rise <= 2.0 * MAX_BANK_GRADE + 0.001, "wall at {x}: {rise}");
        }
    }

    /// A tributary is wet too: skipping wet neighbours leaves its elevated
    /// platform hanging over the widened lake, even after dry banks are graded.
    #[test]
    fn widened_lake_grades_a_wet_tributary_platform() {
        let mut t = crate::generate(&TerrainParams {
            size: 32,
            meters_per_texel: 2.0,
            relief_m: 0.0,
            ..Default::default()
        });
        t.heights.fill(16.0);
        let mut w = carve(&mut t);
        w.depth_m.fill(0.0);
        w.lake_id.fill(0);
        for x in 8..24 {
            let i = 16 * 32 + x;
            let z = if x < 16 { 0.0 } else { 12.0 };
            t.heights[i] = z;
            w.surface_m[i] = z + 0.5;
            w.depth_m[i] = 0.5;
            w.lake_id[i] = u16::from(x < 16);
        }
        grade_banks(&mut t, &mut w);
        for y in 1..31 {
            for x in 1..31 {
                let i = y * 32 + x;
                for j in [i + 1, i + 32] {
                    assert!(
                        (t.heights[i] - t.heights[j]).abs() <= 2.601,
                        "wet platform cliff at {x},{y}: {}",
                        (t.heights[i] - t.heights[j]).abs()
                    );
                }
            }
        }
    }

    #[test]
    fn low_dry_shelf_does_not_block_bank_grading() {
        let mut t = crate::generate(&TerrainParams {
            size: 32,
            meters_per_texel: 2.0,
            relief_m: 0.0,
            ..Default::default()
        });
        t.heights.fill(16.0);
        let mut w = carve(&mut t);
        w.depth_m.fill(0.0);
        w.banks.fill([255, 0, 0, 0]);
        t.heights[16 * 32 + 16] = 0.0; // Already lower than an incoming envelope.
        grade_banks(&mut t, &mut w);
        assert!(t.heights[16 * 32 + 17] <= 2.601);
    }

    #[test]
    fn tributaries_converge_without_pool_steps_and_lake_stays_level() {
        let n = 32;
        let mut t = crate::generate(&TerrainParams {
            size: n as u32,
            meters_per_texel: 2.0,
            relief_m: 0.0,
            ..Default::default()
        });
        let mut w = carve(&mut t);
        w.lakes.push(Lake {
            surface_m: 10.0,
            area_m2: 0.0,
            center: [16.0, 32.0, 10.0],
            outlet: [16.0, 30.0, 10.0],
        });
        for y in 0..n {
            for x in 0..n {
                let i = y * n + x;
                // Two differently elevated tributaries, a 1.8m stair every
                // three cells, and a fixed lake between upstream and outlet.
                let z = 10.0
                    + (y as f32 - 16.0) * 0.65
                    + if x > 16 { 4.0 } else { 0.0 }
                    + ((y as f32 - 16.0) / 3.0).floor() * 1.8;
                w.surface_m[i] = z;
                w.depth_m[i] = 0.5;
                t.heights[i] = z - 0.5;
                if (14..=17).contains(&y) {
                    w.lake_id[i] = 1;
                    w.surface_m[i] = 10.0;
                    t.heights[i] = 9.5;
                }
            }
        }
        continuous_water(&mut t, &mut w);
        for y in 0..n {
            for x in 0..n {
                let i = y * n + x;
                if w.lake_id[i] > 0 {
                    assert_eq!(w.surface_m[i], 10.0);
                }
                assert!(w.depth_m[i] > 0.0);
                for j in [
                    if x + 1 < n { i + 1 } else { i },
                    if y + 1 < n { i + n } else { i },
                ] {
                    assert!(
                        (w.surface_m[i] - w.surface_m[j]).abs() <= 1.0001,
                        "water step at {x},{y}"
                    );
                    assert!(
                        (t.heights[i] - t.heights[j]).abs() <= 1.0001,
                        "bed step at {x},{y}"
                    );
                }
            }
        }
        assert!(w.surface_m[13 * n + 16] <= 10.0, "outlet blocked");
        assert!(w.surface_m[18 * n + 16] >= 10.0, "inlet below lake");
    }

    /// Full-resolution regression: the reported cliff only exists after the
    /// 8km lake widening, not in a coarse or hand-authored routing fixture.
    #[test]
    fn mountain_corridors_have_no_cliffs_or_water_stairs() {
        let (t, _, _, w) = generate_with_water(&TerrainParams::default());
        let n = t.size as usize;
        // Lake's NE inlet used to have two ruler-straight parallel channels
        // in the same valley for over 400 m (default 2 m terrain).
        for y in (2540..2850).step_by(2) {
            let start = y / 2 * n + (y + 1780) / 2;
            let sections = w.depth_m[start..start + 55]
                .windows(2)
                .filter(|pair| pair[0] == 0.0 && pair[1] > 0.0)
                .count();
            assert_eq!(sections, 1, "lake inlet at y={y}");
        }
        let mut corridor_edges = 0;
        let mut outer_cliffs = 0;
        let mut wet_edges = 0;
        for y in 0..n {
            for x in 0..n {
                let i = y * n + x;
                assert!(w.depth_m[i] >= 0.0);
                if w.lake_id[i] > 0 {
                    assert!(w.depth_m[i] > 0.0);
                    assert_eq!(w.surface_m[i], w.lakes[w.lake_id[i] as usize - 1].surface_m);
                }
                if w.depth_m[i] > 0.0 && w.lake_id[i] == 0 {
                    let edge = NEIGHBORS.iter().any(|&(dx, dy, _)| {
                        let (xx, yy) = (x as isize + dx, y as isize + dy);
                        xx >= 0
                            && yy >= 0
                            && xx < n as isize
                            && yy < n as isize
                            && w.depth_m[yy as usize * n + xx as usize] == 0.0
                    });
                    if edge {
                        assert!(
                            w.depth_m[i] <= 0.082,
                            "deep wet/dry reflection wedge at {x},{y}: {}",
                            w.depth_m[i]
                        );
                    }
                }
                for j in [
                    if x + 1 < n { i + 1 } else { i },
                    if y + 1 < n { i + n } else { i },
                ] {
                    if i == j {
                        continue;
                    }
                    let step = (t.heights[i] - t.heights[j]).abs();
                    if w.banks[i][0] > 0 && w.banks[j][0] > 0 {
                        corridor_edges += 1;
                        assert!(
                            step <= MAX_BANK_GRADE * t.meters_per_texel + 0.002,
                            "corridor cliff at {x},{y}: {step}"
                        );
                    } else if (w.banks[i][0] > 0 || w.banks[j][0] > 0) && step > 5.0 {
                        outer_cliffs += 1;
                    }
                    if w.depth_m[i] > 0.0 && w.depth_m[j] > 0.0 {
                        wet_edges += 1;
                        assert!(
                            (w.surface_m[i] - w.surface_m[j]).abs()
                                <= MAX_WATER_GRADE * t.meters_per_texel + 0.002,
                            "water stair at {x},{y}"
                        );
                    }
                }
            }
        }
        assert!(corridor_edges > 100_000 && wet_edges > 10_000);
        // Also audit the outer edge against untouched terrain, outside the
        // graded corridor. T31 had >850 cliffs inside the corridor alone.
        assert!(outer_cliffs <= 4, "outer apron cliffs: {outer_cliffs}");
    }

    #[test]
    fn gentle_stream_does_not_turn_into_level_steps() {
        let n = 512;
        let mut t = crate::generate(&TerrainParams {
            size: n as u32,
            meters_per_texel: 2.0,
            relief_m: 0.0,
            ..Default::default()
        });
        // A straight, gently descending V valley. The centreline has a 3 cm
        // drop per cell, not a succession of 65 cm bedrock waterfalls.
        t.heights = (0..n * n)
            .map(|i| ((i % n) as f32 - 256.0).abs() * 0.6 + (i / n) as f32 * 0.03 + 20.0)
            .collect();
        let w = carve(&mut t);
        let mut drops = Vec::new();
        // Exclude the open boundary, whose zero-length outlet has no tangent.
        for y in 16..n - 16 {
            let a = y * n + 256;
            let b = a + n;
            if w.depth_m[a] > 0.0 && w.depth_m[b] > 0.0 && w.lake_id[a] == 0 && w.lake_id[b] == 0 {
                assert!(
                    t.heights[b] >= t.heights[a] - 0.0001,
                    "uphill centreline bed"
                );
                assert!(w.surface_m[b] >= w.surface_m[a] - 0.0001, "uphill surface");
                let drop = (w.surface_m[a] - w.surface_m[b]).abs();
                drops.push(drop);
            }
        }
        assert!(drops.len() > 10, "fixture must contain an open stream");
        let largest = drops.iter().copied().fold(0.0_f32, f32::max);
        assert!(
            largest < 0.08,
            "gentle stream has artificial {largest:.3} m steps"
        );
        assert!(
            drops.iter().filter(|&&d| d > 0.005).count() * 2 > drops.len(),
            "gentle stream consists of level pools"
        );
    }
    #[test]
    fn confluence_keeps_the_deepening_main_bed_monotone() {
        let n = 512;
        let mut t = crate::generate(&TerrainParams {
            size: n as u32,
            meters_per_texel: 2.0,
            relief_m: 0.0,
            ..Default::default()
        });
        t.heights = (0..n * n)
            .map(|i| {
                let x = (i % n) as f32;
                let y = (i / n) as f32;
                let branch = 256.0 + (y - 200.0).max(0.0) * 0.25;
                (x - 256.0).abs().min((x - branch).abs()) * 0.6 + y * 0.03 + 20.0
            })
            .collect();
        let w = carve(&mut t);
        let mut checked = 0;
        for y in 32..n - 32 {
            let i = y * n + 256;
            let j = i + n;
            if w.depth_m[i] > 0.0 && w.depth_m[j] > 0.0 && w.lake_id[i] == 0 && w.lake_id[j] == 0 {
                assert!(
                    t.heights[i] <= t.heights[j] + 0.0001,
                    "confluence bed rises at {y}"
                );
                assert!(
                    w.surface_m[i] <= w.surface_m[j] + 0.0001,
                    "confluence surface rises at {y}"
                );
                checked += 1;
            }
        }
        assert!(
            checked > 100,
            "fixture must exercise a real accumulating stream"
        );
    }

    #[test]
    fn oblique_stream_smooths_the_grid_steps_but_keeps_its_endpoints() {
        let n = 40;
        let reach: Vec<_> = (0..32).map(|x| (x / 2 + 2) * n + x).collect();
        let mut next: Vec<_> = (0..(n * n) as u32).collect();
        let mut area = vec![0.0; n * n];
        for pair in reach.windows(2) {
            next[pair[0]] = pair[1] as u32;
            area[pair[0]] = STREAM_AREA;
        }
        let joined = vec![false; n * n];
        let offset = |i| channel_offset(i, &next, &area, &joined, n, 2.0);
        assert_eq!(offset(reach[0]), Vec2::ZERO);
        assert_eq!(offset(reach[31]), Vec2::ZERO);
        for x in 10..20 {
            let step = offset(reach[x + 1]).y - offset(reach[x]).y + 2.0 * (x % 2) as f32;
            assert!((step - 1.0).abs() < 0.1);
        }
    }

    #[test]
    fn parallel_streams_only_join_along_a_downhill_path() {
        let n = 64;
        let cell = 4.0;
        let head = 4 * n + 10;
        let upper = head + 9;
        let mut area = vec![0.0; n * n];
        let mut next: Vec<_> = (0..(n * n) as u32).collect();
        let mut h: Vec<_> = (0..n * n)
            .map(|i| (i % n) as f32 - (i / n) as f32)
            .collect();
        for i in [head, upper] {
            for k in (i..n * n).step_by(n) {
                area[k] = STREAM_AREA;
                if k + n < n * n {
                    next[k] = (k + n) as u32;
                }
            }
        }
        let mut order: Vec<_> = (0..n * n).collect();
        order.sort_by(|&a, &b| h[b].total_cmp(&h[a]));
        h[head + 4] += 10.0;
        assert!(!join_parallel_heads(&h, &mut next, &area, &order, n, cell));
        h[head + 4] -= 10.0;
        assert!(join_parallel_heads(&h, &mut next, &area, &order, n, cell));
        for (k, &downstream) in (head..upper).zip(&next[head + 1..=upper]) {
            assert_eq!(downstream as usize, k);
        }
        assert_eq!(next[head] as usize, head + n);
    }

    #[test]
    fn accumulation_conserves_area_and_never_breaks_a_tributary() {
        let n = 96;
        let h: Vec<_> = (0..n * n)
            .map(|i| ((i % n) as f32 - 48.0).abs() * 0.4 + (i / n) as f32 * 0.2)
            .collect();
        let (filled, next, area, _) = routes(&h, n, 2.0);
        let discharge: f32 = (0..n * n)
            .filter(|&i| next[i] as usize == i)
            .map(|i| area[i])
            .sum();
        assert!((discharge - (n * n * 4) as f32).abs() < 0.01);
        for i in 0..n * n {
            let j = next[i] as usize;
            if i != j {
                assert!(filled[i] >= filled[j]);
                assert!(area[j] >= area[i]);
            }
        }
    }
    #[test]
    fn water_has_level_connected_lake_open_outlet_and_valid_masks() {
        let p = TerrainParams {
            size: 512,
            meters_per_texel: 16.0,
            ..Default::default()
        };
        let (t, _, _, w) = generate_with_water(&p);
        assert!(!w.lakes.is_empty());
        assert!(w.river_camera.is_some() && w.lake_camera.is_some());
        let lake = &w.lakes[0];
        let outlet = ((lake.outlet[1] / 16.0).round() as usize) * 512
            + (lake.outlet[0] / 16.0).round() as usize;
        assert!(w.depth_m[outlet] > 0.0);
        assert!(w.surface_m[outlet] <= lake.surface_m);
        let mut count = 0;
        for i in 0..t.heights.len() {
            assert!(w.depth_m[i].is_finite() && w.depth_m[i] >= 0.0);
            if w.lake_id[i] == 0 {
                assert!(
                    w.depth_m[i] <= 1.801,
                    "hanging water column {} at {i}",
                    w.depth_m[i]
                );
            }
            if w.depth_m[i] > 0.0 {
                assert_eq!(t.scatter_masks[i][0], 0);
                assert!((w.surface_m[i] - t.heights[i] - w.depth_m[i]).abs() < 1e-4);
            }
            if w.lake_id[i] > 0 {
                count += 1;
                assert_eq!(w.surface_m[i], lake.surface_m);
                assert_eq!(w.velocity_mps[i], [0.0; 2]);
                let shore = NEIGHBORS.iter().any(|&(dx, dy, _)| {
                    let (x, y) = ((i % 512) as isize + dx, (i / 512) as isize + dy);
                    x < 0
                        || y < 0
                        || x >= 512
                        || y >= 512
                        || w.lake_id[y as usize * 512 + x as usize] == 0
                });
                if shore {
                    assert!(
                        w.depth_m[i] <= 0.121,
                        "shore must grade through a shallow shelf"
                    );
                }
            }
        }
        assert!(count > 1);
        let seed = w.lake_id.iter().position(|&id| id > 0).unwrap();
        let mut seen = std::collections::BTreeSet::from([seed]);
        let mut queue = std::collections::VecDeque::from([seed]);
        while let Some(i) = queue.pop_front() {
            for (dx, dy, _) in NEIGHBORS {
                let (x, y) = ((i % 512) as isize + dx, (i / 512) as isize + dy);
                if x < 0 || y < 0 || x >= 512 || y >= 512 {
                    continue;
                }
                let j = y as usize * 512 + x as usize;
                if w.lake_id[j] > 0 && seen.insert(j) {
                    queue.push_back(j);
                }
            }
        }
        assert_eq!(seen.len(), count);
        // Every wet component must connect to an open map outlet; no isolated
        // blue dots from width thresholds or from widening the lake.
        let mut visited = vec![false; w.depth_m.len()];
        for seed in 0..visited.len() {
            if visited[seed] || w.depth_m[seed] == 0.0 {
                continue;
            }
            let mut outlet = false;
            let mut queue = std::collections::VecDeque::from([seed]);
            visited[seed] = true;
            while let Some(i) = queue.pop_front() {
                let (x, y) = (i % 512, i / 512);
                outlet |= x == 0 || y == 0 || x == 511 || y == 511;
                for (dx, dy, _) in NEIGHBORS {
                    let (xx, yy) = (x as isize + dx, y as isize + dy);
                    if xx < 0 || yy < 0 || xx >= 512 || yy >= 512 {
                        continue;
                    }
                    let j = yy as usize * 512 + xx as usize;
                    if !visited[j] && w.depth_m[j] > 0.0 {
                        visited[j] = true;
                        queue.push_back(j);
                    }
                }
            }
            assert!(outlet, "disconnected water component at {seed}");
        }
        assert!(w.banks.iter().any(|b| b[1] > 0));
        assert!(w.banks.iter().any(|b| b[2] > 0));
        assert!(w.banks.iter().any(|b| b[3] > 0));
    }
    #[test]
    fn bridges_preserve_flow_and_have_level_decks_and_gentle_approaches() {
        let (t, _, _, mut w) = generate_with_water(&TerrainParams {
            size: 64,
            relief_m: 0.0,
            ..Default::default()
        });
        for y in 0..64 {
            for x in 30..=32 {
                let i = y * 64 + x;
                w.depth_m[i] = 0.8;
                w.surface_m[i] = 0.8;
            }
        }
        let mut trail = Trail {
            points: (0..64).map(|x| [x as f32 * 2.0, 64.0, 0.0]).collect(),
        };
        let mut tread = vec![1.0; 64 * 64];
        let bridges = adapt_trail(&t, &w, &mut trail, &mut tread);
        assert_eq!(bridges.len(), 1);
        let b = &bridges[0];
        assert_eq!(b.endpoints[0][2], b.endpoints[1][2]);
        assert!(b.endpoints[0][2] >= 1.8);
        for p in trail.points.windows(2) {
            assert!((p[0][2] - p[1][2]).abs() / 2.0 <= crate::trail::MAX_GRADE + 1e-5);
        }
        assert!(
            tread
                .iter()
                .zip(&w.depth_m)
                .all(|(&m, &d)| d == 0.0 || m == 0.0)
        );
        for y in 0..64 {
            for x in 20..=40 {
                w.depth_m[y * 64 + x] = 1.0;
            }
        }
        let mut trail = Trail {
            points: (0..64).map(|x| [x as f32 * 2.0, 64.0, 0.0]).collect(),
        };
        assert!(adapt_trail(&t, &w, &mut trail, &mut tread).is_empty());
        assert!(trail.points.last().unwrap()[0] < 40.0);
    }

    #[test]
    fn hydrology_is_repeatable_and_degenerate_inputs_remain_dry() {
        let p = TerrainParams {
            size: 192,
            meters_per_texel: 42.0,
            ..Default::default()
        };
        let (a, _, _, wa) = generate_with_water(&p);
        let (b, _, _, wb) = generate_with_water(&p);
        assert_eq!(a.heights, b.heights);
        assert_eq!(wa.surface_m, wb.surface_m);
        assert_eq!(wa.velocity_mps, wb.velocity_mps);
        assert_eq!(wa.banks, wb.banks);
        for size in [1, 2, 32] {
            let (t, _, _, w) = generate_with_water(&TerrainParams {
                size,
                relief_m: 0.0,
                ..Default::default()
            });
            assert!(w.depth_m.iter().all(|&d| d == 0.0));
            assert_eq!(w.surface_m, t.heights);
        }
    }
}
