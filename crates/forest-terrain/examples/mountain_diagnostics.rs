//! Capped release diagnostic/benchmark; output directory and size are optional.
use forest_terrain::{TerrainParams, generate_with_trail};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
    time::Instant,
};

fn png(path: &Path, n: usize, pixels: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path)?), n as u32, n as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(pixels)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let out = Path::new(
        args.get(1)
            .map(String::as_str)
            .unwrap_or("out/t16-terrain/current"),
    );
    std::fs::create_dir_all(out)?;
    let n: usize = args.get(2).map(|v| v.parse()).transpose()?.unwrap_or(4096);
    let params = TerrainParams {
        size: n as u32,
        meters_per_texel: 8192.0 / n as f32,
        ..Default::default()
    };
    let start = Instant::now();
    let (t, trail, _) = generate_with_trail(&params);
    let seconds = start.elapsed().as_secs_f64();
    let memory = std::fs::read_to_string("/proc/self/status")?
        .lines()
        .find(|l| l.starts_with("VmHWM:"))
        .unwrap_or("")
        .to_owned();
    let mut bins = [0usize; 18];
    let mut slope_sum = 0.0f64;
    for &s in &t.slopes {
        bins[((s.to_degrees() / 5.0) as usize).min(17)] += 1;
        slope_sum += s.to_degrees() as f64;
    }
    let mut csv = File::create(out.join("slope-histogram.csv"))?;
    writeln!(csv, "degrees,count,fraction")?;
    for (i, count) in bins.iter().enumerate() {
        writeln!(
            csv,
            "{},{},{}",
            i * 5,
            count,
            *count as f64 / (n * n) as f64
        )?;
    }
    let lo = t.heights.iter().copied().fold(f32::INFINITY, f32::min);
    let hi = t.heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let length: f32 = trail
        .points
        .windows(2)
        .map(|p| glam::Vec2::new(p[1][0] - p[0][0], p[1][1] - p[0][1]).length())
        .sum();
    let stats = format!(
        "size={n}\ncell_m={}\ngeneration_s={seconds:0.4}\n{memory}\nheight_min_m={lo}\nheight_max_m={hi}\nmean_slope_deg={}\ntrail_length_m={length}\n",
        params.meters_per_texel,
        slope_sum / (n * n) as f64
    );
    print!("{stats}");
    std::fs::write(out.join("metrics.txt"), stats)?;
    let m = n.min(1024);
    let light = glam::Vec3::new(-0.5, -0.4, 0.76).normalize();
    let mut raw = BufWriter::new(File::create(out.join("heights.f32"))?);
    for y in 0..m {
        for x in 0..m {
            raw.write_all(&t.heights[y * n / m * n + x * n / m].to_le_bytes())?;
        }
    }
    let exposure = forest_terrain::mountain::exposure_layers(&t);
    for kind in ["hillshade", "slopes", "masks", "exposure"] {
        let mut pixels = Vec::with_capacity(m * m * 3);
        for y in 0..m {
            for x in 0..m {
                let i = y * n / m * n + x * n / m;
                let shade = 0.2 + 0.8 * glam::Vec3::from_array(t.normals[i]).dot(light).max(0.0);
                let s = t.slopes[i].to_degrees();
                let c = match kind {
                    "hillshade" => [shade * 180., shade * 195., shade * 170.],
                    "slopes" => [
                        (s / 65.).clamp(0., 1.) * 255.,
                        (1. - (s - 35.).abs() / 35.).max(0.) * 210.,
                        (1. - s / 40.).max(0.) * 190.,
                    ],
                    "exposure" => [exposure[i][0] as f32, exposure[i][1] as f32, 0.0],
                    _ => [
                        t.scatter_masks[i][3] as f32,
                        t.scatter_masks[i][0] as f32,
                        t.scatter_masks[i][1] as f32 * 0.6,
                    ],
                };
                pixels.extend(c.map(|v| v as u8));
            }
        }
        png(&out.join(format!("{kind}.png")), m, &pixels)?;
    }
    Ok(())
}
