//! forest-app：視窗模式（自由相機）與 headless 模式（截圖 + GPU 計時，benchmark 唯一入口）。
//!
//! ```text
//! forest-app [--camera ground|mid|aerial] [--size WxH]
//! forest-app --headless --camera <ground|mid|aerial> --size 2560x1440 --frames N \
//!            --out out/x.png --timings out/x.json
//! ```

mod headless;
mod window;

use anyhow::{Context, Result, bail};
use forest_render::{CameraPreset, RenderSettings};

pub struct Args {
    pub headless: bool,
    pub camera: CameraPreset,
    pub size: (u32, u32),
    pub frames: u32,
    pub out: Option<String>,
    pub timings: Option<String>,
    pub sun_azimuth: Option<f32>,
    pub sun_elevation: Option<f32>,
    pub ev100: Option<f32>,
    pub seed: Option<u32>,
}

const USAGE: &str = "用法: forest-app [--headless] [--camera ground|mid|aerial] [--size WxH] \
[--frames N] [--out x.png] [--timings x.json] [--sun-azimuth 度] [--sun-elevation 度] [--ev100 EV] [--seed N]";

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Args> {
    let mut a = Args {
        headless: false,
        camera: CameraPreset::Mid,
        size: (1920, 1080),
        frames: 120,
        out: None,
        timings: None,
        sun_azimuth: None,
        sun_elevation: None,
        ev100: None,
        seed: None,
    };
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let mut val = || {
            it.next()
                .with_context(|| format!("{arg} 缺少參數\n{USAGE}"))
        };
        match arg.as_str() {
            "--headless" => a.headless = true,
            "--camera" => {
                let v = val()?;
                a.camera = CameraPreset::parse(&v).with_context(|| format!("未知相機 {v}"))?;
            }
            "--size" => {
                let v = val()?;
                let (w, h) = v
                    .split_once('x')
                    .with_context(|| format!("尺寸格式應為 WxH：{v}"))?;
                a.size = (w.parse()?, h.parse()?);
            }
            "--frames" => a.frames = val()?.parse()?,
            "--out" => a.out = Some(val()?),
            "--timings" => a.timings = Some(val()?),
            "--sun-azimuth" => a.sun_azimuth = Some(val()?.parse()?),
            "--sun-elevation" => a.sun_elevation = Some(val()?.parse()?),
            "--ev100" => a.ev100 = Some(val()?.parse()?),
            "--seed" => a.seed = Some(val()?.parse()?),
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            other => bail!("未知參數 {other}\n{USAGE}"),
        }
    }
    Ok(a)
}

pub fn settings_from(args: &Args) -> RenderSettings {
    let mut s = RenderSettings::default();
    if let Some(v) = args.sun_azimuth {
        s.sun_azimuth_deg = v;
    }
    if let Some(v) = args.sun_elevation {
        s.sun_elevation_deg = v;
    }
    if let Some(v) = args.ev100 {
        s.ev100 = v;
    }
    s
}

pub fn make_terrain(args: &Args) -> forest_terrain::Terrain {
    let mut p = forest_terrain::TerrainParams::default();
    if let Some(seed) = args.seed {
        p.seed = seed;
    }
    let t0 = std::time::Instant::now();
    let t = forest_terrain::generate(&p);
    eprintln!(
        "地形 {}² @ {} m/texel 生成 {:.2} s",
        t.size,
        t.meters_per_texel,
        t0.elapsed().as_secs_f32()
    );
    t
}

fn main() -> Result<()> {
    let args = parse_args(std::env::args().skip(1))?;
    if args.headless {
        headless::run(&args)
    } else {
        window::run(&args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<Args> {
        parse_args(s.split_whitespace().map(String::from))
    }

    #[test]
    fn parses_headless_benchmark_command() {
        let a = parse(
            "--headless --camera aerial --size 2560x1440 --frames 300 --out out/a.png --timings out/a.json",
        )
        .unwrap();
        assert!(a.headless);
        assert_eq!(a.camera, CameraPreset::Aerial);
        assert_eq!(a.size, (2560, 1440));
        assert_eq!(a.frames, 300);
        assert_eq!(a.out.as_deref(), Some("out/a.png"));
        assert_eq!(a.timings.as_deref(), Some("out/a.json"));
    }

    #[test]
    fn rejects_bad_arguments() {
        assert!(parse("--camera sideways").is_err());
        assert!(parse("--size 100").is_err());
        assert!(parse("--frames").is_err());
        assert!(parse("--bogus").is_err());
    }

    #[test]
    fn settings_overrides() {
        let a = parse("--sun-azimuth 90 --sun-elevation 10 --ev100 12").unwrap();
        let s = settings_from(&a);
        assert_eq!(s.sun_azimuth_deg, 90.0);
        assert_eq!(s.sun_elevation_deg, 10.0);
        assert_eq!(s.ev100, 12.0);
    }
}
