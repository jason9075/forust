//! Diagnostic: top-down PNG of clearings (red), channels (blue), height (grey) and
//! the trail (white), 2 texels per pixel, to locate a camera position by eye.
//! `scene_map out.png [X,Y ...]` also prints the ground height at each X,Y.
use std::io::BufWriter;
fn main() -> anyhow::Result<()> {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "out/scene-map.png".into());
    let p = forest_terrain::TerrainParams::default();
    let (t, trail, _) = forest_terrain::generate_with_trail(&p);
    let n = t.size / 2;
    let (lo, hi) = t
        .heights
        .iter()
        .fold((f32::MAX, f32::MIN), |a, &h| (a.0.min(h), a.1.max(h)));
    let mut rgb = vec![0u8; (n * n * 3) as usize];
    for y in 0..n {
        for x in 0..n {
            let i = ((y * 2) * t.size + x * 2) as usize;
            let g = (t.heights[i] - lo) / (hi - lo) * 160.0;
            // North (+Y) up.
            let o = (((n - 1 - y) * n + x) * 3) as usize;
            rgb[o] = (g + t.clearing_openness[i] * 95.0) as u8;
            rgb[o + 1] = g as u8;
            rgb[o + 2] = (g + t.channels[i] * 95.0) as u8;
        }
    }
    for w in trail.points.windows(2) {
        for k in 0..=8 {
            let f = k as f32 / 8.0;
            let x = (w[0][0] + (w[1][0] - w[0][0]) * f) / t.meters_per_texel / 2.0;
            let y = (w[0][1] + (w[1][1] - w[0][1]) * f) / t.meters_per_texel / 2.0;
            let (x, y) = (x as u32, y as u32);
            if x < n && y < n {
                let o = (((n - 1 - y) * n + x) * 3) as usize;
                rgb[o..o + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
    }
    let mut enc = png::Encoder::new(BufWriter::new(std::fs::File::create(&out)?), n, n);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&rgb)?;
    println!("{out}: {n}x{n}, 4 m per pixel, +Y up");
    // Extra arguments `X,Y`: print the ground height there (to place a camera).
    for q in std::env::args().skip(2) {
        if let Some((x, y)) = q.split_once(',')
            && let (Ok(x), Ok(y)) = (x.parse::<f32>(), y.parse::<f32>())
        {
            println!("height({x}, {y}) = {:.1}", t.height_at(x, y));
        }
    }
    Ok(())
}
