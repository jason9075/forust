//! T52: list open grass slope sites (ADR 0011) for camera placement.
//! `tools/capped 12 -- cargo run --release -p forest-render --example grassland_sites -- [BASE_ELEVATION] [SEED]`
fn main() {
    let mut args = std::env::args().skip(1);
    let base: f32 = args.next().map_or(1900.0, |s| s.parse().unwrap());
    let mut p = forest_terrain::TerrainParams::default();
    if let Some(seed) = args.next() {
        p.seed = seed.parse().unwrap();
    }
    let (t, trail, _, _) = forest_terrain::water::generate_with_water(&p);
    let layers = forest_terrain::zones::elevation_layers(&t, base, p.seed);
    let map = forest_render::zones::ZoneMap::build(&t, &layers, p.seed);
    let extent = t.extent_m();
    // Trail bounding box: the exact distance is only needed near the trail.
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for q in &trail.points {
        lo = [lo[0].min(q[0]), lo[1].min(q[1])];
        hi = [hi[0].max(q[0]), hi[1].max(q[1])];
    }
    let step = 16.0;
    let (mut total, mut open) = (0usize, 0.0f64);
    let mut sites = Vec::new();
    let mut y = step * 0.5;
    while y < extent {
        let mut x = step * 0.5;
        while x < extent {
            let h = t.height_at(x, y);
            let z = map.sample(extent, [x, y]);
            let td = if (x - lo[0]).min(hi[0] - x).min(y - lo[1]).min(hi[1] - y) > -20.0 {
                trail.nearest([x, y]).map_or(f32::INFINITY, |n| n.0)
            } else {
                f32::INFINITY
            };
            let g = forest_render::zones::grassland(base + h + z[0], z[1], z[0], td, [x, y]);
            total += 1;
            open += g as f64;
            if g > 0.95 {
                let d = if td.is_finite() {
                    td
                } else {
                    trail.nearest([x, y]).map_or(f32::INFINITY, |n| n.0)
                };
                sites.push((d, x, y, h, base + h + z[0]));
            }
            x += step;
        }
        y += step;
    }
    println!(
        "base {base} m: grass slope covers {:.1}% of the map, {} core samples",
        open / total as f64 * 100.0,
        sites.len()
    );
    // Exposure along the trail: where a trail-side grass stretch can appear.
    let mut along = Vec::new();
    let mut lined = Vec::new();
    for q in trail.points.iter() {
        let z = map.sample(extent, [q[0], q[1]]);
        let f = z[1] + (-z[0] / 200.0).clamp(-1.0, 1.0) * 0.12;
        along.push(f);
        let e = base + t.height_at(q[0], q[1]) + z[0];
        let g = forest_render::zones::grassland(e, z[1], z[0], 0.0, [q[0], q[1]]);
        if g > 0.5 {
            lined.push((q[0], q[1], t.height_at(q[0], q[1])));
        }
    }
    println!(
        "trail through grass slope: {} of {} samples; first {:?}",
        lined.len(),
        along.len(),
        lined.iter().take(4).collect::<Vec<_>>()
    );
    along.sort_by(f32::total_cmp);
    if !along.is_empty() {
        let pct = |k: f32| along[((along.len() - 1) as f32 * k) as usize];
        println!(
            "trail exposure (field + sun) p10 {:.2} p50 {:.2} p90 {:.2} max {:.2}",
            pct(0.1),
            pct(0.5),
            pct(0.9),
            pct(1.0)
        );
    }
    // Optional probe: `grassland_sites BASE SEED X Y` prints the weight at (X, Y).
    if let (Some(x), Some(y)) = (args.next(), args.next()) {
        let (x, y): (f32, f32) = (x.parse().unwrap(), y.parse().unwrap());
        let z = map.sample(extent, [x, y]);
        let td = trail.nearest([x, y]).map_or(f32::INFINITY, |n| n.0);
        let e = base + t.height_at(x, y) + z[0];
        println!(
            "probe {x},{y}: equiv elev {e:.0} field {:.2} correction {:.0} trail {td:.1} m -> grass slope {:.2}",
            z[1],
            z[0],
            forest_render::zones::grassland(e, z[1], z[0], td, [x, y])
        );
    }
    sites.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (d, x, y, h, e) in sites.iter().take(12) {
        println!("trail {d:7.1} m  pos {x:7.1},{y:7.1}  ground z {h:6.1}  equiv elev {e:6.0}");
    }
}
