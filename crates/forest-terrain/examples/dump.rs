//! Run from the workspace root: cargo run --release -p forest-terrain --example dump
use forest_terrain::{TerrainParams, generate};
use std::{fs::File, io::BufWriter, path::Path, time::Instant};

fn write(name: &str, n: u32, pixels: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let path = Path::new("out/terrain").join(format!("{name}.png"));
    encode(path, n, n, pixels)
}

fn encode(
    path: impl AsRef<Path>,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path)?), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(pixels)?;
    Ok(())
}

// Box-average each source footprint; no nearest-neighbor preview artifacts.
fn tile(overview: &mut [u8], pixels: &[u8], n: usize, index: usize) {
    let size = 512;
    let factor = n / size;
    for y in 0..size {
        for x in 0..size {
            for k in 0..3 {
                let mut sum = 0u32;
                for dy in 0..factor {
                    for dx in 0..factor {
                        sum += pixels[((y * factor + dy) * n + x * factor + dx) * 3 + k] as u32;
                    }
                }
                overview[(((index / 4 * size + y) * size * 4) + index % 4 * size + x) * 3 + k] =
                    (sum / (factor * factor) as u32) as u8;
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all("out/terrain")?;
    let start = Instant::now();
    let t = generate(&TerrainParams::default());
    println!(
        "{}² @ {:.1} m generation: {:.3} s",
        t.size,
        t.meters_per_texel,
        start.elapsed().as_secs_f64()
    );
    let clear_fraction =
        t.clearing_openness.iter().filter(|&&v| v > 0.5).count() as f64 / t.heights.len() as f64;
    let min = t.heights.iter().copied().fold(f32::INFINITY, f32::min);
    let max = t.heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    println!(
        "height: {min:.2}..{max:.2} m; clearings: {:.2}%",
        clear_fraction * 100.0
    );
    for (k, name) in ["trees", "shrubs", "grass", "bare"].iter().enumerate() {
        let mean = t
            .scatter_masks
            .iter()
            .map(|m| m[k] as f64 / 255.0)
            .sum::<f64>()
            / t.heights.len() as f64;
        let coverage =
            t.scatter_masks.iter().filter(|m| m[k] > 127).count() as f64 / t.heights.len() as f64;
        println!("{name}: mean {mean:.4}, >0.5 {:.2}%", coverage * 100.0);
    }
    let bare_coverage =
        t.scatter_masks.iter().filter(|mask| mask[3] > 127).count() as f64 / t.heights.len() as f64;
    let (steep_sum, steep_count) = t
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
        .fold((0.0, 0usize), |(sum, count), value| {
            (sum + value, count + 1)
        });
    let steep_mean = steep_sum / steep_count.max(1) as f64;
    let over_55 = t
        .vegetation_slopes
        .iter()
        .filter(|&&slope| slope > 55.0_f32.to_radians())
        .count() as f64
        / t.heights.len() as f64;
    let moderate_slopes = t
        .vegetation_slopes
        .iter()
        .filter(|&&slope| slope >= 30.0_f32.to_radians() && slope <= 45.0_f32.to_radians())
        .count() as f64
        / t.heights.len() as f64;
    println!(
        "exposed bare: {:.2}%; 30–45° slopes: {:.2}%; >55° slopes: {:.2}%; tree mean on clear 40–55° slopes: {:.4}",
        bare_coverage * 100.0,
        moderate_slopes * 100.0,
        over_55 * 100.0,
        steep_mean
    );
    let mut overview = vec![0; 2048 * 1024 * 3];
    let light = glam::Vec3::new(-0.5, -0.4, 0.76).normalize();
    let mut pixels = Vec::with_capacity(t.heights.len() * 3);
    let relief_m = TerrainParams::default().relief_m;
    for (h, normal) in t.heights.iter().zip(&t.normals) {
        let shade = 0.25 + 0.75 * glam::Vec3::from_array(*normal).dot(light).max(0.0);
        let z = h / relief_m;
        pixels.extend([
            ((65.0 + z * 130.0) * shade) as u8,
            ((95.0 + z * 100.0) * shade) as u8,
            ((55.0 + z * 135.0) * shade) as u8,
        ]);
    }
    write("height-hillshade", t.size, &pixels)?;
    tile(&mut overview, &pixels, t.size as usize, 0);
    for (k, name) in ["trees", "shrubs", "grass", "bare"].iter().enumerate() {
        pixels.clear();
        for m in &t.scatter_masks {
            pixels.extend([m[k]; 3]);
        }
        write(name, t.size, &pixels)?;
        tile(&mut overview, &pixels, t.size as usize, k + 1);
    }
    pixels.clear();
    for v in &t.moisture {
        pixels.extend([(*v * 255.0) as u8; 3]);
    }
    write("moisture", t.size, &pixels)?;
    tile(&mut overview, &pixels, t.size as usize, 5);
    pixels.clear();
    for value in &t.forest_character {
        let selector = (*value * 255.0).round() as u8;
        pixels.extend([selector; 3]);
    }
    write("forest-character", t.size, &pixels)?;
    tile(&mut overview, &pixels, t.size as usize, 6);
    encode("out/terrain/overview.png", 2048, 1024, &overview)?;
    Ok(())
}
