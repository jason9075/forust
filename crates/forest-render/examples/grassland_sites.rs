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
    let step = 16.0;
    let (mut total, mut open) = (0usize, 0.0f64);
    let mut sites = Vec::new();
    let mut y = step * 0.5;
    while y < extent {
        let mut x = step * 0.5;
        while x < extent {
            let h = t.height_at(x, y);
            let z = map.sample(extent, [x, y]);
            let g = forest_render::zones::grassland(base + h + z[0], z[1], [x, y]);
            total += 1;
            open += g as f64;
            if g > 0.95 {
                let d = trail.nearest([x, y]).map_or(f32::INFINITY, |n| n.0);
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
    sites.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (d, x, y, h, e) in sites.iter().take(12) {
        println!("trail {d:7.1} m  pos {x:7.1},{y:7.1}  ground z {h:6.1}  equiv elev {e:6.0}");
    }
}
