//! CPU-only audit: tools/capped -- cargo run --release -p forest-terrain --example trail_profile
use forest_terrain::{TerrainParams, generate_with_trail};
use glam::Vec2;
use std::{fs::File, io::BufWriter, time::Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let start = Instant::now();
    let seed = std::env::args()
        .nth(1)
        .map(|s| s.parse())
        .transpose()?
        .unwrap_or(1);
    let (t, trail, _) = generate_with_trail(&TerrainParams {
        seed,
        ..Default::default()
    });
    let elapsed = start.elapsed();
    let mut cross_max = 0.0_f32;
    let mut grade_max = 0.0_f32;
    let mut error_max = 0.0_f32;
    let mut length = 0.0;
    for pair in trail.points.windows(2) {
        let a = Vec2::new(pair[0][0], pair[0][1]);
        let b = Vec2::new(pair[1][0], pair[1][1]);
        let p = a.lerp(b, 0.5);
        let side = (b - a).normalize().perp() * 0.5;
        let h = |p: Vec2| t.height_at(p.x, p.y);
        cross_max = cross_max.max((h(p + side) - h(p - side)).abs());
        grade_max = grade_max.max((h(b) - h(a)).abs() / a.distance(b));
        error_max = error_max.max((h(p) - (pair[0][2] + pair[1][2]) * 0.5).abs());
        length += a.distance(b);
    }
    println!(
        "generation_s={:.4} length_m={length:.2} points={} cross_grade_max={cross_max:.5} longitudinal_grade_max={grade_max:.5} centre_height_error_m={error_max:.5}",
        elapsed.as_secs_f64(),
        trail.points.len()
    );
    assert!(length > 200.0, "route too short");
    assert!(cross_max < 0.08);
    assert!(grade_max < forest_terrain::trail::MAX_GRADE + 0.005);
    assert!(error_max < 0.12);

    // Hillshade and compacted tread, 600 m square around the route midpoint.
    let c = trail.points[trail.points.len() / 2];
    let n = 1000;
    let mut pixels = vec![0; n * n * 3];
    for y in 0..n {
        for x in 0..n {
            let p = [
                c[0] + (x as f32 / n as f32 - 0.5) * 600.0,
                c[1] + (y as f32 / n as f32 - 0.5) * 600.0,
            ];
            let h = |dx, dy| t.height_at(p[0] + dx, p[1] + dy);
            let normal = glam::Vec3::new(
                -(h(1.0, 0.0) - h(-1.0, 0.0)) * 0.5,
                -(h(0.0, 1.0) - h(0.0, -1.0)) * 0.5,
                1.0,
            )
            .normalize();
            let shade = 0.4 + 0.6 * normal.dot(glam::Vec3::new(-0.4, -0.5, 0.76)).max(0.0);
            let mask = trail.mask_at(p);
            for (k, (ground, path)) in [(60.0, 170.0), (110.0, 115.0), (55.0, 65.0)]
                .into_iter()
                .enumerate()
            {
                pixels[(y * n + x) * 3 + k] = ((ground * (1.0 - mask) + path * mask) * shade) as u8;
            }
        }
    }
    std::fs::create_dir_all("out/t9-b")?;
    let mut encoder = png::Encoder::new(
        BufWriter::new(File::create("out/t9-b/trail-hillshade.png")?),
        n as u32,
        n as u32,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&pixels)?;
    Ok(())
}
