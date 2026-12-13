//! Capped release diagnostic/benchmark; optional arguments: output directory, grid size, seed.
use forest_terrain::{TerrainParams, water::generate_with_water};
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
            .unwrap_or("out/t16-terrain/after-c"),
    );
    std::fs::create_dir_all(out)?;
    let n: usize = args.get(2).map(|v| v.parse()).transpose()?.unwrap_or(4096);
    let seed = args
        .get(3)
        .map(|v| v.parse())
        .transpose()?
        .unwrap_or_else(|| TerrainParams::default().seed);
    let params = TerrainParams {
        seed,
        size: n as u32,
        meters_per_texel: 8192.0 / n as f32,
        ..Default::default()
    };
    let start = Instant::now();
    let (t, trail, _, water) = generate_with_water(&params);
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
        "size={n}\nseed={seed}\ncell_m={}\ngeneration_s={seconds:0.4}\n{memory}\nheight_min_m={lo}\nheight_max_m={hi}\nmean_slope_deg={}\ntrail_length_m={length}\n",
        params.meters_per_texel,
        slope_sum / (n * n) as f64
    );
    let wet = water.depth_m.iter().filter(|&&d| d > 0.0).count();
    let stats = format!(
        "{stats}water_area_m2={}\nlakes={:?}\nriver_camera={:?}\nlake_camera={:?}\ncrossings={:?}\n",
        wet as f32 * params.meters_per_texel.powi(2),
        water.lakes,
        water.river_camera,
        water.lake_camera,
        water.crossings
    );
    // Compare the nearest compass step to the final wet footprint and level.
    let mut uphill = 0;
    let mut dry = 0;
    let mut moving = 0;
    let mut still = 0;
    // Strict descent throughout the interior rules out both cycles and
    // stalled pools. Lakes and the outer boundary are valid terminals.
    let mut blocked = 0;
    let mut flow = BufWriter::new(File::create(out.join("velocity-xy.f32"))?);
    for (i, &[vx, vy]) in water.velocity_mps.iter().enumerate() {
        flow.write_all(&vx.to_le_bytes())?;
        flow.write_all(&vy.to_le_bytes())?;
        if water.depth_m[i] <= 0.0 || water.lake_id[i] != 0 {
            continue;
        }
        let interior = i % n > 0 && i % n + 1 < n && i / n > 0 && i / n + 1 < n;
        let dir = glam::Vec2::new(vx, vy).normalize_or_zero();
        if dir == glam::Vec2::ZERO {
            still += 1;
            blocked += usize::from(interior);
            continue;
        }
        moving += 1;
        // Each D8 sector extends 22.5 degrees either side of its axis.
        let delta = (dir / (2.0 * std::f32::consts::FRAC_PI_8.sin()))
            .round()
            .as_ivec2();
        let x = (i % n) as i32 + delta.x;
        let y = (i / n) as i32 + delta.y;
        if x < 0 || y < 0 || x >= n as i32 || y >= n as i32 {
            continue;
        }
        let j = y as usize * n + x as usize;
        if interior && (water.depth_m[j] <= 0.0 || water.surface_m[j] >= water.surface_m[i]) {
            blocked += 1;
        }
        if water.depth_m[j] <= 0.0 {
            dry += 1;
        } else if water.surface_m[j] > water.surface_m[i] + 0.001 {
            uphill += 1;
        }
    }
    let stats = format!(
        "{stats}moving={moving}\nstill={still}\nflow_to_dry={dry}\nflow_uphill={uphill}\nblocked_interior={blocked}\n"
    );
    print!("{stats}");
    std::fs::write(out.join("metrics.txt"), stats)?;
    for (name, layer) in [
        ("water-depth.f32", &water.depth_m),
        ("water-surface.f32", &water.surface_m),
    ] {
        let mut file = BufWriter::new(File::create(out.join(name))?);
        for value in layer {
            file.write_all(&value.to_le_bytes())?;
        }
    }
    let mut file = BufWriter::new(File::create(out.join("lake-id.u16"))?);
    for value in &water.lake_id {
        file.write_all(&value.to_le_bytes())?;
    }
    let mut file = BufWriter::new(File::create(out.join("bed.f32"))?);
    for value in &t.heights {
        file.write_all(&value.to_le_bytes())?;
    }
    let m = n.min(1024);
    let light = glam::Vec3::new(-0.5, -0.4, 0.76).normalize();
    let mut raw = BufWriter::new(File::create(out.join("heights.f32"))?);
    for y in 0..m {
        for x in 0..m {
            raw.write_all(&t.heights[y * n / m * n + x * n / m].to_le_bytes())?;
        }
    }

    for kind in ["hillshade", "rivers", "depth", "banks", "lake"] {
        let mut pixels = Vec::with_capacity(m * m * 3);
        for y in 0..m {
            for x in 0..m {
                // Max-depth representative preserves narrow tributaries at overview scale.
                let mut i = y * n / m * n + x * n / m;
                for yy in y * n / m..((y + 1) * n / m).max(y * n / m + 1) {
                    for xx in x * n / m..((x + 1) * n / m).max(x * n / m + 1) {
                        let j = yy * n + xx;
                        if water.depth_m[j] > water.depth_m[i] {
                            i = j;
                        }
                    }
                }
                let shade = 0.2 + 0.8 * glam::Vec3::from_array(t.normals[i]).dot(light).max(0.0);
                let c = match kind {
                    "hillshade" => [shade * 180., shade * 195., shade * 170.],
                    "rivers" | "lake" if water.depth_m[i] > 0.0 => {
                        if water.lake_id[i] > 0 {
                            [25.0, 180.0, 245.0]
                        } else {
                            [30.0, 110.0, 230.0]
                        }
                    }
                    "depth" if water.depth_m[i] > 0.0 => {
                        [20.0, 220.0 - water.depth_m[i].min(4.0) * 45.0, 250.0]
                    }
                    "banks" if water.banks[i][0] > 0 => [
                        water.banks[i][2] as f32,
                        water.banks[i][1] as f32,
                        water.banks[i][0] as f32,
                    ],
                    _ => [shade * 180.0, shade * 195.0, shade * 170.0],
                };
                pixels.extend(c.map(|v| v as u8));
            }
        }
        png(&out.join(format!("{kind}.png")), m, &pixels)?;
    }
    Ok(())
}
