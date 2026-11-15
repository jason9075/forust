//! Export review maps and renderer-ready little-endian R32Float sidecars.
use forest_terrain::{TerrainParams, generate, zones::elevation_layers};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::PathBuf,
    time::Instant,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "out/t10-a/zones".into()),
    );
    let size = std::env::args()
        .nth(2)
        .map(|v| v.parse::<u32>())
        .transpose()?
        .unwrap_or(1024);
    fs::create_dir_all(&out)?;
    let params = TerrainParams {
        size,
        meters_per_texel: 8192.0 / size as f32,
        ..Default::default()
    };
    let start = Instant::now();
    let terrain = generate(&params);
    println!("terrain {}² {:.3}s", size, start.elapsed().as_secs_f64());
    let colours = [
        [112., 158., 48.],
        [39., 127., 47.],
        [22., 88., 62.],
        [20., 61., 54.],
        [56., 85., 81.],
        [144., 142., 116.],
    ];
    let boundaries = [500., 1500., 2500., 3100., 3600.];
    for base in [300., 1900., 2900.] {
        let start = Instant::now();
        let layers = elevation_layers(&terrain, base, params.seed);
        println!(
            "base {base}: layer {:.3}s, persistent {} bytes",
            start.elapsed().as_secs_f64(),
            layers.equivalent_elevation.len() * 8
        );
        let mut raw = BufWriter::new(File::create(
            out.join(format!("equivalent-{base:.0}.r32f")),
        )?);
        let mut pixels = Vec::with_capacity((size * size * 3) as usize);
        for &z in &layers.equivalent_elevation {
            raw.write_all(&z.to_le_bytes())?;
            let mut colour = colours[0];
            for (k, &boundary) in boundaries.iter().enumerate() {
                let t = ((z - boundary + 125.) / 250.).clamp(0., 1.);
                let t = t * t * (3. - 2. * t);
                for c in 0..3 {
                    colour[c] += (colours[k + 1][c] - colour[c]) * t;
                }
            }
            pixels.extend(colour.map(|c| c.round() as u8));
        }
        raw.flush()?;
        let mut encoder = png::Encoder::new(
            BufWriter::new(File::create(out.join(format!("zones-{base:.0}.png")))?),
            size,
            size,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&pixels)?;
    }
    Ok(())
}
