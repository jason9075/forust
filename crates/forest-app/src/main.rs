//! forest-app：視窗模式（自由相機）與 headless 模式（截圖 + GPU 計時，benchmark 唯一入口）。
//!
//! ```text
//! forest-app [--camera ground|mid|aerial|closeup|river|lake] [--tuning FILE.toml] [--weather clear|cloudy|foggy|sea-of-clouds] [--pos X,Y,Z] [--look X,Y,Z] [--size WxH]
//! forest-app --headless --camera <ground|mid|aerial> --size 2560x1440 --frames N \
//!            --out out/x.png --timings out/x.json
//! ```

mod capture_path;
mod census;
mod headless;
mod panel;
mod scene_cache;
mod travel;
mod water_cache;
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
    /// Headless: raw reversed-Z f32 dump of the last frame.
    pub depth_out: Option<String>,
    pub sun_azimuth: Option<f32>,
    pub sun_elevation: Option<f32>,
    pub ev100: Option<f32>,
    pub seed: Option<u32>,
    /// 烘焙資產目錄（預設 `FOREST_BAKED` 或 `baked/`）。
    pub baked: Option<String>,
    /// 植被 manifest（預設 assets/forest.toml）。
    pub manifest: Option<String>,
    pub vegetation: bool,
    /// 覆寫 preset 相機方向（度）。
    pub yaw: Option<f32>,
    pub pitch: Option<f32>,
    /// 植被 LOD 螢幕誤差預算（像素）。
    pub lod_px: Option<f32>,
    pub hiz: bool,
    pub voxels: bool,
    /// 植被 pass 4× MSAA + alpha-to-coverage（覆寫調參檔）。
    pub veg_msaa: bool,
    pub terrain_prepass: bool,
    pub clouds: bool,
    pub shadow_tiles: bool,
    pub main_tiles: bool,
    pub freeze_time: bool,
    pub auto_exposure: bool,
    pub taa: bool,
    pub gi: bool,
    pub motion_test: bool,
    pub no_wind: bool,
    /// Understorey mist and light shafts (`--no-air` turns them off).
    pub air: bool,
    pub capture_frames: bool,
    pub capture_path: Option<capture_path::Kind>,
    /// Fixed world-space diagnostic target, independent of scattering changes.
    pub capture_target: Option<glam::Vec3>,
    /// Asset id prefix the diagnostic target must match.
    pub capture_species: Option<String>,
    pub scene_cache: Option<String>,
    pub walk_distance: Option<f32>,
    /// Metres along the walk path where `--walk-distance` begins.
    pub walk_start: f32,
    /// Elevation above sea level of terrain z = 0 (vegetation belts).
    pub base_elevation: f32,
    /// Free-camera position override (world metres, Z-up).
    pub pos: Option<[f32; 3]>,
    /// Point the camera at this world position (overrides yaw / pitch).
    pub look: Option<[f32; 3]>,
    /// Headless: use entry N of the F2 quick-travel list (printed to stderr).
    pub travel: Option<usize>,
    /// Headless: write a whole-terrain species census to PREFIX.{json,counts.u16,env.f32} and exit.
    pub species_census: Option<String>,
    /// 調參檔（TOML，`RenderTuning`）。命令列的其他旗標在它之上覆寫。
    pub tuning: Option<String>,
    /// 天氣預設組（clear / cloudy / foggy / sea-of-clouds），套在調參檔之後。
    pub weather: Option<forest_render::Weather>,
    /// `--base-elevation` 是否由命令列指定（否則取調參檔的值）。
    pub base_elevation_set: bool,
}

const USAGE: &str = "用法: forest-app [--headless] [--camera ground|mid|aerial|closeup|river|lake] [--size WxH] \
[--tuning FILE.toml] [--weather clear|cloudy|foggy|sea-of-clouds] [--frames N] [--out x.png] [--timings x.json] [--depth-out x.f32] [--sun-azimuth 度] [--sun-elevation 度] [--ev100 EV] [--seed N] [--baked DIR] [--manifest TOML] [--no-veg] [--no-hiz] [--voxels] [--no-clouds] [--no-shadow-tiles] [--no-main-tiles] [--freeze-time] [--no-wind] [--no-air] [--no-auto-exposure] [--no-terrain-prepass] [--no-taa] [--veg-msaa] [--no-gi] [--motion-test] [--capture-frames] [--capture-path walk|fern|tree|sky|handoff|shrub|riverbed|wind|wind-fern|wind-fixed|pan|approach] [--capture-target X,Y,Z] [--capture-species ID前綴] [--scene-cache FILE] [--walk-distance METRES] [--walk-start METRES] [--base-elevation METRES] [--pos X,Y,Z] [--look X,Y,Z] [--yaw 度] [--pitch 度] [--travel N] [--species-census PREFIX] [--lod-px N]";

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Args> {
    let mut a = Args {
        headless: false,
        camera: CameraPreset::Mid,
        size: (1920, 1080),
        frames: 120,
        out: None,
        timings: None,
        depth_out: None,
        sun_azimuth: None,
        sun_elevation: None,
        ev100: None,
        seed: None,
        baked: None,
        manifest: None,
        vegetation: true,
        yaw: None,
        pitch: None,
        lod_px: None,
        hiz: true,
        voxels: true,
        veg_msaa: false,
        terrain_prepass: true,
        clouds: true,
        shadow_tiles: true,
        main_tiles: true,
        freeze_time: false,
        auto_exposure: true,
        taa: true,
        gi: true,
        motion_test: false,
        no_wind: false,
        air: true,
        capture_frames: false,
        capture_path: None,
        capture_target: None,
        capture_species: None,
        scene_cache: None,
        walk_distance: None,
        walk_start: 0.0,
        base_elevation: forest_terrain::zones::ZonedTerrainParams::default().base_elevation,
        pos: None,
        look: None,
        travel: None,
        species_census: None,
        tuning: None,
        weather: None,
        base_elevation_set: false,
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
            "--no-wind" => a.no_wind = true,
            "--no-air" => a.air = false,
            "--capture-target" => a.capture_target = Some(parse_vec3(&val()?)?.into()),
            "--capture-species" => a.capture_species = Some(val()?),
            "--capture-path" => a.capture_path = Some(capture_path::Kind::parse(&val()?)?),
            "--frames" => a.frames = val()?.parse()?,
            "--out" => a.out = Some(val()?),
            "--timings" => a.timings = Some(val()?),
            "--depth-out" => a.depth_out = Some(val()?),
            "--sun-azimuth" => a.sun_azimuth = Some(val()?.parse()?),
            "--sun-elevation" => a.sun_elevation = Some(val()?.parse()?),
            "--ev100" => a.ev100 = Some(val()?.parse()?),
            "--seed" => a.seed = Some(val()?.parse()?),
            "--baked" => a.baked = Some(val()?),
            "--manifest" => a.manifest = Some(val()?),
            "--no-veg" => a.vegetation = false,
            "--yaw" => a.yaw = Some(val()?.parse()?),
            "--pitch" => a.pitch = Some(val()?.parse()?),
            "--lod-px" => a.lod_px = Some(val()?.parse()?),
            "--no-hiz" => a.hiz = false,
            "--voxels" => a.voxels = true,
            "--no-voxels" => a.voxels = false,
            "--veg-msaa" => a.veg_msaa = true,
            "--clouds" => a.clouds = true,
            "--no-clouds" => a.clouds = false,
            "--no-shadow-tiles" => a.shadow_tiles = false,
            "--no-main-tiles" => a.main_tiles = false,
            "--freeze-time" => a.freeze_time = true,
            "--no-auto-exposure" => a.auto_exposure = false,
            "--no-terrain-prepass" => a.terrain_prepass = false,
            "--no-taa" => a.taa = false,
            "--no-gi" => a.gi = false,
            "--motion-test" => a.motion_test = true,
            "--capture-frames" => a.capture_frames = true,
            "--scene-cache" => a.scene_cache = Some(val()?),
            "--walk-distance" => {
                let distance: f32 = val()?.parse()?;
                anyhow::ensure!(
                    distance.is_finite() && distance >= 0.0,
                    "walk distance must be finite and nonnegative"
                );
                a.walk_distance = Some(distance);
            }
            "--walk-start" => {
                a.walk_start = val()?.parse()?;
                anyhow::ensure!(
                    a.walk_start.is_finite() && a.walk_start >= 0.0,
                    "walk start must be finite and nonnegative"
                );
            }
            "--tuning" => a.tuning = Some(val()?),
            "--weather" => {
                let v = val()?;
                a.weather = Some(
                    forest_render::Weather::parse(&v).with_context(|| format!("未知天氣 {v}"))?,
                );
            }
            "--base-elevation" => {
                a.base_elevation_set = true;
                a.base_elevation = val()?.parse()?;
                anyhow::ensure!(
                    a.base_elevation.is_finite() && (-500.0..=6000.0).contains(&a.base_elevation),
                    "base elevation must be within -500..6000 m"
                );
            }
            "--pos" => a.pos = Some(parse_vec3(&val()?)?),
            "--look" => a.look = Some(parse_vec3(&val()?)?),
            "--species-census" => a.species_census = Some(val()?),
            "--travel" => a.travel = Some(val()?.parse().context("--travel 需要清單編號")?),
            "-h" | "--help" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            other => bail!("未知參數 {other}\n{USAGE}"),
        }
    }
    // 調參檔的植物帶海拔在啟動時生效；命令列明確指定時以命令列為準。
    if !a.base_elevation_set
        && let Some(path) = &a.tuning
    {
        a.base_elevation =
            forest_render::RenderTuning::load(std::path::Path::new(path))?.base_elevation_m;
    }
    Ok(a)
}

fn parse_vec3(v: &str) -> Result<[f32; 3]> {
    let p: Vec<f32> = v
        .split(',')
        .map(|c| c.trim().parse::<f32>())
        .collect::<Result<_, _>>()
        .with_context(|| format!("expected X,Y,Z metres: {v}"))?;
    anyhow::ensure!(
        p.len() == 3 && p.iter().all(|c| c.is_finite()),
        "expected X,Y,Z metres: {v}"
    );
    Ok([p[0], p[1], p[2]])
}

/// 依參數加入植被；找不到烘焙目錄時只警告（地形照常渲染）。
pub fn add_vegetation(renderer: &mut forest_render::Renderer, args: &Args) -> Result<()> {
    if !args.vegetation {
        return Ok(());
    }
    let mut v = forest_render::vegetation::VegetationSettings::default();
    if let Some(b) = &args.baked {
        v.baked_dir = b.into();
    }
    if let Some(m) = &args.manifest {
        v.manifest = m.into();
    }
    v.hiz = args.hiz;
    v.voxels = args.voxels;
    v.shadow_tile_culling = args.shadow_tiles;
    v.main_tile_culling = args.main_tiles;
    if !v.baked_dir.exists() {
        eprintln!(
            "警告：找不到烘焙目錄 {}，略過植被（用 --baked 指定）",
            v.baked_dir.display()
        );
        return Ok(());
    }
    let t0 = std::time::Instant::now();
    renderer.add_vegetation(v)?;
    eprintln!("植被載入 {:.2} s", t0.elapsed().as_secs_f32());
    Ok(())
}

pub fn preset_camera(
    preset: CameraPreset,
    terrain: &forest_terrain::Terrain,
    trail: &forest_render::trail::Trail,
    water: Option<&forest_terrain::water::Water>,
    relief: forest_render::tuning::MicroReliefTuning,
) -> forest_render::Camera {
    let mut c = preset.camera_with_surface(terrain, trail, water, relief);
    let recommended = water.and_then(|w| match preset {
        CameraPreset::River => w.river_camera.as_ref(),
        CameraPreset::Lake => w.lake_camera.as_ref(),
        _ => None,
    });
    if let Some(v) = recommended {
        c.fov_y = 2.0 * ((65.0_f32.to_radians() * 0.5).tan() / (16.0 / 9.0)).atan();
        c.position = v.position.into();
        c.look_at(c.position + glam::Vec3::from_array(v.forward));
    }
    c
}

/// preset 相機，套用 `--yaw` / `--pitch` 覆寫。
pub fn camera_from(
    args: &Args,
    terrain: &forest_terrain::Terrain,
    trail: &forest_render::trail::Trail,
    water: Option<&forest_terrain::water::Water>,
    relief: forest_render::tuning::MicroReliefTuning,
) -> forest_render::Camera {
    let mut c = preset_camera(args.camera, terrain, trail, water, relief);
    if let Some(p) = args.pos {
        c.position = p.into();
    }
    if let Some(y) = args.yaw {
        c.yaw = y.to_radians();
    }
    if let Some(p) = args.pitch {
        c.pitch = p.to_radians();
    }
    if let Some(t) = args.look {
        c.look_at(t.into());
    }
    c
}

/// 調參檔 → 天氣預設 → 命令列旗標，依序覆寫。
pub fn settings_from(args: &Args) -> Result<RenderSettings> {
    let mut s = RenderSettings::default();
    let t = &mut s.tuning;
    if let Some(path) = &args.tuning {
        *t = forest_render::RenderTuning::load(std::path::Path::new(path))?;
    }
    if let Some(w) = args.weather {
        w.apply(t);
    }
    t.base_elevation_m = args.base_elevation;
    if let Some(v) = args.sun_azimuth {
        t.sun.azimuth_deg = v;
        t.sun.use_time = false;
    }
    if let Some(v) = args.sun_elevation {
        t.sun.elevation_deg = v;
        t.sun.use_time = false;
    }
    if let Some(v) = args.ev100 {
        t.exposure.ev100 = v;
    }
    if let Some(px) = args.lod_px {
        t.vegetation.lod_px = px;
    }
    if args.no_wind {
        t.vegetation.wind_strength = 0.0;
    }
    t.vegetation.msaa |= args.veg_msaa;
    // 開關類旗標只會關掉東西：調參檔裡已關的維持關。
    t.exposure.auto &= args.auto_exposure;
    t.clouds.enabled &= args.clouds;
    t.air.enabled &= args.air;
    t.taa &= args.taa;
    t.gi.enabled &= args.gi;
    s.terrain_depth_prepass = args.terrain_prepass;
    if args.headless || args.freeze_time {
        s.fixed_time_step = Some(if args.freeze_time { 0.0 } else { 1.0 / 60.0 });
    }
    Ok(s)
}

fn terrain_params(args: &Args) -> forest_terrain::TerrainParams {
    let mut p = forest_terrain::TerrainParams::default();
    if let Some(seed) = args.seed {
        p.seed = seed;
    }
    p
}

pub fn make_terrain(
    args: &Args,
) -> (
    forest_terrain::Terrain,
    forest_render::trail::Trail,
    Option<forest_terrain::water::Water>,
) {
    let p = terrain_params(args);
    let t0 = std::time::Instant::now();
    if let Some(path) = &args.scene_cache
        && std::path::Path::new(path).exists()
    {
        let (t, trail) =
            scene_cache::load(std::path::Path::new(path), &p).expect("load diagnostic scene cache");
        let sidecar = std::path::Path::new(path).with_extension("water");
        let water = sidecar
            .exists()
            .then(|| water_cache::load(&sidecar, t.heights.len()).expect("load water cache"));
        if water.is_none() {
            eprintln!(
                "Legacy diagnostic replay: no water sidecar; water disabled rather than mixing terrain."
            );
        }
        return (t, trail, water);
    }
    let (t, trail, _, water) = forest_terrain::water::generate_with_water(&p);
    eprintln!(
        "地形 {}² @ {} m/texel 生成 {:.2} s",
        t.size,
        t.meters_per_texel,
        t0.elapsed().as_secs_f32()
    );
    let trail = forest_render::trail::Trail::new(trail);
    if let Some(path) = &args.scene_cache {
        scene_cache::save(std::path::Path::new(path), &p, &t, &trail)
            .expect("save diagnostic scene cache");
        water_cache::save(&std::path::Path::new(path).with_extension("water"), &water)
            .expect("save water cache");
    }
    (t, trail, Some(water))
}

/// Vegetation belts for `--base-elevation`: one-off CPU pass over the terrain.
pub fn make_zones(args: &Args, terrain: &forest_terrain::Terrain) -> forest_render::zones::ZoneMap {
    let t0 = std::time::Instant::now();
    let seed = terrain_params(args).seed;
    let layers = forest_terrain::zones::elevation_layers(terrain, args.base_elevation, seed);
    let map = forest_render::zones::ZoneMap::build(terrain, &layers, seed);
    eprintln!(
        "植物帶：地形最低點海拔 {} m，等效海拔圖層 {:.2} s",
        args.base_elevation,
        t0.elapsed().as_secs_f32()
    );
    map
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
        assert_eq!(a.base_elevation, 1900.0);
        assert_eq!(
            parse("--base-elevation 2900").unwrap().base_elevation,
            2900.0
        );
        assert!(parse("--base-elevation 9000").is_err());
    }

    #[test]
    fn parses_free_camera_and_closeup() {
        let a = parse("--camera closeup --pos 10,20.5,-3 --look 1,2,3").unwrap();
        assert_eq!(a.camera, CameraPreset::Closeup);
        assert_eq!(a.pos, Some([10.0, 20.5, -3.0]));
        assert_eq!(a.look, Some([1.0, 2.0, 3.0]));
        assert!(parse("--pos 1,2").is_err());
        assert!(parse("--pos a,b,c").is_err());
        let a =
            parse("--capture-path handoff --capture-target 4666.3657,3986.8948,563.7218").unwrap();
        assert_eq!(a.capture_path, Some(capture_path::Kind::Handoff));
        assert_eq!(
            a.capture_target,
            Some(glam::Vec3::new(4666.3657, 3986.8948, 563.7218))
        );
        assert!(parse("--capture-target 1,2").is_err());
        let a = parse("--capture-path shrub --capture-species taiwan_sapling").unwrap();
        assert_eq!(a.capture_path, Some(capture_path::Kind::Shrub));
        assert_eq!(a.capture_species.as_deref(), Some("taiwan_sapling"));
    }

    #[test]
    fn rejects_bad_arguments() {
        assert!(parse("--camera sideways").is_err());
        assert!(parse("--proxy").is_err());
        assert!(parse("--no-proxy").is_err());
        assert!(parse("--size 100").is_err());
        assert!(parse("--frames").is_err());
        assert!(parse("--bogus").is_err());
        assert!(parse("--veg-msaa").unwrap().veg_msaa);
    }

    #[test]
    fn settings_overrides() {
        let a = parse("--sun-azimuth 90 --sun-elevation 10 --ev100 12").unwrap();
        let s = settings_from(&a).unwrap().tuning;
        assert_eq!(s.sun.azimuth_deg, 90.0);
        assert_eq!(s.sun.elevation_deg, 10.0);
        assert_eq!(s.exposure.ev100, 12.0);
        assert!(s.clouds.enabled && s.taa);
        let a = parse("--no-clouds --no-wind --lod-px 40 --weather foggy").unwrap();
        let s = settings_from(&a).unwrap().tuning;
        assert!(!s.clouds.enabled);
        assert_eq!(s.vegetation.wind_strength, 0.0);
        assert_eq!(s.vegetation.lod_px, 40.0);
        assert!(s.valley_fog.density_per_km > 0.0);
        assert!(parse("--weather hail").is_err());
    }

    #[test]
    fn tuning_file_is_loaded_and_flags_override_it() {
        let dir = std::env::temp_dir().join(format!("forest-tuning-{}", std::process::id()));
        let path = dir.join("t.toml");
        let mut t = forest_render::RenderTuning::default();
        t.sun.azimuth_deg = 33.0;
        t.clouds.coverage = 0.7;
        t.base_elevation_m = 2900.0;
        t.save(&path).unwrap();
        let a = parse(&format!("--tuning {} --sun-azimuth 90", path.display())).unwrap();
        assert_eq!(a.base_elevation, 2900.0);
        let s = settings_from(&a).unwrap().tuning;
        assert_eq!(s.sun.azimuth_deg, 90.0);
        assert_eq!(s.clouds.coverage, 0.7);
        let a = parse(&format!("--tuning {} --base-elevation 300", path.display())).unwrap();
        assert_eq!(settings_from(&a).unwrap().tuning.base_elevation_m, 300.0);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(parse("--tuning /nonexistent/x.toml").is_err());
    }
}
