//! 端到端 GPU 測試（需要 GPU 與烘焙資產；缺少時略過）。用 `tools/capped` 執行。
//!
//! 資產目錄：`FOREST_BAKED`（預設 `out/t4-baked`）；manifest：`FOREST_MANIFEST`（預設 `out/t4/forest-dev.toml`，
//! 不存在時用 `assets/forest.toml`）。

use std::path::PathBuf;

use forest_render::vegetation::VegetationSettings;
use forest_render::{Camera, CameraPreset, Gpu, RenderSettings, Renderer};

const W: u32 = 480;
const H: u32 = 270;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn veg_settings(hiz: bool) -> Option<VegetationSettings> {
    let r = root();
    let baked = std::env::var_os("FOREST_BAKED")
        .map(PathBuf::from)
        .unwrap_or_else(|| r.join("out/t4-baked"));
    let mut manifest = std::env::var_os("FOREST_MANIFEST")
        .map(PathBuf::from)
        .unwrap_or_else(|| r.join("out/t4/forest-dev.toml"));
    if !manifest.exists() {
        manifest = r.join("assets/forest.toml");
    }
    if !baked.exists() {
        return None;
    }
    Some(VegetationSettings {
        manifest,
        baked_dir: baked,
        hiz,
        wind: [1.0, 0.0, 0.0],
        ..Default::default()
    })
}

fn renderer(t: &forest_terrain::Terrain, hiz: bool, voxels: bool) -> Option<Renderer> {
    renderer_with_culling(t, hiz, voxels, true, true)
}

fn renderer_with_culling(
    t: &forest_terrain::Terrain,
    hiz: bool,
    voxels: bool,
    main_tiles: bool,
    shadow_tiles: bool,
) -> Option<Renderer> {
    renderer_config(
        t,
        hiz,
        voxels,
        main_tiles,
        shadow_tiles,
        forest_render::trail::Trail::default(),
    )
}

fn renderer_config(
    t: &forest_terrain::Terrain,
    hiz: bool,
    voxels: bool,
    main_tiles: bool,
    shadow_tiles: bool,
    trail: forest_render::trail::Trail,
) -> Option<Renderer> {
    let mut veg = veg_settings(hiz)?;
    veg.voxels = voxels;
    veg.shadow_tile_culling = shadow_tiles;
    veg.main_tile_culling = main_tiles;
    let gpu = Gpu::headless().ok()?;
    let settings = RenderSettings {
        fixed_time_step: Some(0.0),
        tuning: forest_render::RenderTuning {
            exposure: forest_render::tuning::ExposureTuning {
                auto: false,
                ..Default::default()
            },
            taa: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut r = Renderer::new_with_trail(gpu, (W, H), t, settings, trail).unwrap();
    r.add_vegetation(veg).unwrap();
    Some(r)
}

fn render(r: &mut Renderer, cam: &Camera) -> Vec<u8> {
    let (w, h) = r.targets().size;
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let device = &r.gpu().device;
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    r.render(cam, &view, format);
    r.poll_timings(true);
    let gpu = r.gpu();
    let row = (w * 4).next_multiple_of(256);
    let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        tex.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(h),
            },
        },
        tex.size(),
    );
    gpu.queue.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    let data = buf.slice(..).get_mapped_range().unwrap();
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h as usize {
        out.extend_from_slice(&data[y * row as usize..y * row as usize + (w * 4) as usize]);
    }
    out
}

fn differing_fraction(a: &[u8], b: &[u8]) -> f64 {
    let n = a
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .filter(|(p, q)| {
            p.iter()
                .zip(q.iter())
                .take(3)
                .any(|(x, y)| x.abs_diff(*y) > 10)
        })
        .count();
    n as f64 / (W * H) as f64
}

/// 兩階段 Hi-Z：相機在一幀內急轉 150°，新進入畫面的實例不在上一幀可見集合中，
/// phase 2 必須把它們補畫出來——結果要與不做遮擋剔除的參考畫面一致。
fn check_hiz_fast_turn(voxels: bool) {
    let t = forest_terrain::generate(&forest_terrain::TerrainParams {
        size: 512,
        ..Default::default()
    });
    let mut cam = CameraPreset::Ground.camera(&t);
    cam.pitch = 0.05;
    let Some(mut with_hiz) = renderer(&t, true, voxels) else {
        eprintln!("沒有 GPU 或烘焙資產，略過");
        return;
    };
    let mut reference = renderer(&t, false, voxels).unwrap();
    if voxels {
        with_hiz.resize((W + 1, H + 1));
        reference.resize((W + 1, H + 1));
        render(&mut with_hiz, &cam);
        render(&mut reference, &cam);
        with_hiz.resize((W, H));
        reference.resize((W, H));
    }
    // 讓散佈完成並建立可見集合。
    for _ in 0..3 {
        render(&mut with_hiz, &cam);
        render(&mut reference, &cam);
    }
    let mut turned = cam;
    turned.yaw += 150f32.to_radians();
    let a = render(&mut with_hiz, &turned);
    let b = render(&mut reference, &turned);
    let stats = with_hiz.stats();
    let get = |k: &str| {
        stats
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| *v)
            .unwrap_or(0.0)
    };
    eprintln!(
        "phase1 {} phase2 {}",
        get("veg_instances_phase1"),
        get("veg_instances_phase2")
    );
    let diff = differing_fraction(&a, &b);
    eprintln!("差異像素比例 {diff:.5}");
    assert!(diff < 0.002, "Hi-Z 急轉後與參考畫面差 {:.3}%", diff * 100.0);
    // 參考畫面確實有植被（不是兩張空畫面互比）。
    assert!(get("veg_instances_main") > 0.0);
}

#[test]
fn hiz_fast_turn_matches_reference() {
    check_hiz_fast_turn(false);
}

#[test]
fn voxel_hiz_fast_turn_matches_reference() {
    let Some(settings) = veg_settings(true) else {
        return;
    };
    if !settings.baked_dir.join("japanese_medlar_a.fvox").exists() {
        eprintln!("No M5 sidecars; skip voxel turn comparison");
        return;
    }
    check_hiz_fast_turn(true);
}

#[test]
fn terrain_prepass_preserves_visible_shading() {
    let t = forest_terrain::generate(&forest_terrain::TerrainParams {
        size: 512,
        ..Default::default()
    });
    let Some(mut optimized) = renderer(&t, true, false) else {
        return;
    };
    let mut reference = renderer(&t, true, false).unwrap();
    reference.settings.terrain_depth_prepass = false;
    let camera = CameraPreset::Ground.camera(&t);
    for _ in 0..3 {
        render(&mut optimized, &camera);
        render(&mut reference, &camera);
    }
    let a = render(&mut optimized, &camera);
    let b = render(&mut reference, &camera);
    assert!(
        differing_fraction(&a, &b) < 0.0001,
        "terrain depth prepass changed visible shading"
    );
}

#[test]
fn shadow_tiles_preserve_shadow_receivers() {
    let t = forest_terrain::generate(&forest_terrain::TerrainParams {
        size: 1024,
        ..Default::default()
    });
    let Some(mut optimized) = renderer_with_culling(&t, true, false, true, true) else {
        return;
    };
    let mut reference = renderer_with_culling(&t, true, false, true, false).unwrap();
    let camera = CameraPreset::Ground.camera(&t);
    for _ in 0..3 {
        render(&mut optimized, &camera);
        render(&mut reference, &camera);
    }
    let a = render(&mut optimized, &camera);
    let b = render(&mut reference, &camera);
    assert!(
        differing_fraction(&a, &b) < 0.0001,
        "regional shadow work changed visible receivers"
    );
}

#[test]
fn main_tiles_preserve_all_camera_presets() {
    let t = forest_terrain::generate(&forest_terrain::TerrainParams {
        size: 1024,
        ..Default::default()
    });
    let Some(mut optimized) = renderer_with_culling(&t, true, false, true, true) else {
        return;
    };
    let mut reference = renderer_with_culling(&t, true, false, false, true).unwrap();
    for preset in [
        CameraPreset::Ground,
        CameraPreset::Mid,
        CameraPreset::Aerial,
    ] {
        let camera = preset.camera(&t);
        for _ in 0..3 {
            render(&mut optimized, &camera);
            render(&mut reference, &camera);
        }
        let a = render(&mut optimized, &camera);
        let b = render(&mut reference, &camera);
        assert!(
            differing_fraction(&a, &b) < 0.0001,
            "regional main cull changed visible shading"
        );
    }
}

#[test]
fn carved_trail_preserves_prepass_and_tile_culling() {
    let (t, source, _) = forest_terrain::generate_with_trail(&forest_terrain::TerrainParams {
        size: 512,
        meters_per_texel: 2.0,
        relief_m: 90.0,
        seed: 1,
    });
    let trail = forest_render::trail::Trail::new(source);
    let camera = CameraPreset::Ground.camera_with_trail(&t, &trail);
    let Some(mut culled) = renderer_config(&t, true, false, true, true, trail.clone()) else {
        eprintln!("沒有 GPU 或烘焙資產，略過");
        return;
    };
    let mut reference = renderer_config(&t, false, false, false, false, trail).unwrap();
    reference.settings.terrain_depth_prepass = false;
    for _ in 0..3 {
        render(&mut culled, &camera);
        render(&mut reference, &camera);
    }
    let a = render(&mut culled, &camera);
    let b = render(&mut reference, &camera);
    assert!(
        differing_fraction(&a, &b) < 0.005,
        "trail/tilted-card culling changed visible shading"
    );
}

#[test]
fn frozen_clouds_stay_stable_on_the_display_grid() {
    let Ok(gpu) = Gpu::headless() else {
        return;
    };
    let t = forest_terrain::generate(&forest_terrain::TerrainParams {
        size: 32,
        relief_m: 0.0,
        ..Default::default()
    });
    let mut r = Renderer::new(
        gpu,
        (W, H),
        &t,
        RenderSettings {
            fixed_time_step: Some(0.0),
            tuning: forest_render::RenderTuning {
                exposure: forest_render::tuning::ExposureTuning {
                    auto: false,
                    ..Default::default()
                },
                taa: true,
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();
    let mut camera = Camera {
        position: glam::Vec3::new(3927.7, 4701.7, 249.8),
        ..Default::default()
    };
    camera.look_at(camera.position + glam::Vec3::new(1.0, 0.0, 0.25));
    let mut previous: Vec<u8> = Vec::new();
    let mut maximum = 0.0_f64;
    for frame in 0..72 {
        let pixels = render(&mut r, &camera);
        if frame >= 40 && !previous.is_empty() {
            let n = (W * H / 4) as usize;
            let sum: u64 = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .zip(previous.as_chunks::<4>().0)
                .take(n)
                .map(|(a, b)| (0..3).map(|c| a[c].abs_diff(b[c]) as u64).sum::<u64>())
                .sum();
            maximum = maximum.max(sum as f64 / (n * 3) as f64);
        }
        previous = pixels;
    }
    assert!(maximum < 0.3, "frozen cloud flicker {maximum} RGB8/pixel");
}

/// T10-B regression: walking beside a steep sunlit cut bank kilometres from the
/// world origin. Screen-space contact shadows used to rebuild positions from
/// world-space unprojection, lost centimetres to f32 cancellation and blacked
/// out the whole bank on some camera positions (one frame in ~10).
#[test]
fn steep_bank_lighting_is_stable_while_walking() {
    let Ok(gpu) = Gpu::headless() else {
        return;
    };
    let mut t = forest_terrain::generate(&forest_terrain::TerrainParams {
        size: 2048,
        meters_per_texel: 4.0,
        relief_m: 0.0,
        ..Default::default()
    });
    let n = t.size as usize;
    for (i, h) in t.heights.iter_mut().enumerate() {
        // 68° bank rising towards -x, facing the default sun.
        let x = (i % n) as f32 * t.meters_per_texel;
        *h = ((3964.0 - x) * 2.5).clamp(0.0, 40.0);
    }
    t.scatter_masks.fill([0, 0, 0, 255]);
    let mut r = Renderer::new(
        gpu,
        (W, H),
        &t,
        RenderSettings {
            fixed_time_step: Some(0.0),
            tuning: forest_render::RenderTuning {
                exposure: forest_render::tuning::ExposureTuning {
                    auto: false,
                    ..Default::default()
                },
                taa: false,
                clouds: forest_render::tuning::CloudTuning {
                    enabled: false,
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();
    let mut levels = Vec::new();
    for step in 0..48 {
        let mut camera = Camera {
            position: glam::Vec3::new(
                3967.0 + step as f32 * 0.0171,
                4827.9 + step as f32 * 0.1657,
                1.6,
            ),
            ..Default::default()
        };
        camera.look_at(camera.position + glam::Vec3::new(0.1, 1.0, -0.05));
        let pixels = render(&mut r, &camera);
        // Mean luminance of the bank: left third of the frame, middle rows.
        let mut sum = 0u64;
        let mut count = 0u64;
        for y in H / 4..H * 3 / 4 {
            for x in 0..W / 3 {
                let p = &pixels[((y * W + x) * 4) as usize..][..3];
                sum += p[0] as u64 + p[1] as u64 + p[2] as u64;
                count += 3;
            }
        }
        levels.push(sum as f64 / count as f64);
    }
    let mean = levels.iter().sum::<f64>() / levels.len() as f64;
    assert!(mean > 40.0, "bank should be sunlit, mean {mean}");
    for (step, pair) in levels.windows(2).enumerate().skip(2) {
        assert!(
            (pair[1] - pair[0]).abs() < 0.06 * mean,
            "bank brightness jumped at step {step}: {levels:.1?}"
        );
    }
}

/// Opposite walls cancel a central-difference normal; roots still need a
/// supporting triangle. Broad ecological slopes deliberately remain flat.
#[test]
fn narrow_slots_do_not_support_rooted_vegetation() {
    let mut t = forest_terrain::generate(&forest_terrain::TerrainParams {
        size: 128,
        meters_per_texel: 2.0,
        relief_m: 0.0,
        ..Default::default()
    });
    for (i, h) in t.heights.iter_mut().enumerate() {
        *h = if i % 2 == 0 { 0.0 } else { 16.0 };
    }
    t.scatter_masks.fill([255, 255, 255, 0]);
    t.vegetation_slopes.fill(0.0);
    let Some(mut r) = renderer(&t, false, true) else {
        return;
    };
    let len = t.heights.len();
    r.add_water(
        &t,
        &forest_terrain::water::Water {
            surface_m: t.heights.clone(),
            depth_m: vec![0.0; len],
            velocity_mps: vec![[0.0; 2]; len],
            banks: vec![[255, 0, 0, 0]; len],
            lake_id: vec![0; len],
            lakes: vec![],
            crossings: vec![],
            river_camera: None,
            lake_camera: None,
        },
    );
    let mut cam = Camera {
        position: glam::Vec3::new(128.0, 128.0, 24.0),
        ..Default::default()
    };
    cam.look_at(glam::Vec3::new(128.0, 180.0, 8.0));
    for _ in 0..4 {
        render(&mut r, &cam);
    }
    r.synchronize_statistics();
    let stats = r.stats();
    let instances = stats
        .iter()
        .find(|(k, _)| k == "veg_instances_main")
        .unwrap()
        .1;
    assert_eq!(
        instances, 0.0,
        "plants survived on unsupported canyon walls"
    );
}

/// Low clouds must affect geometry and an inside-cloud camera, then disappear fully on reset.
#[test]
fn weather_volumes_occlude_geometry_and_reset_without_stale_fog() {
    let Ok(gpu) = Gpu::headless() else {
        return;
    };
    let terrain = forest_terrain::generate(&forest_terrain::TerrainParams {
        size: 32,
        meters_per_texel: 64.0,
        relief_m: 0.0,
        ..Default::default()
    });
    let mut settings = RenderSettings {
        fixed_time_step: Some(0.0),
        ..Default::default()
    };
    settings.tuning.exposure.auto = false;
    settings.tuning.exposure.ev100 = 10.0;
    settings.tuning.taa = false;
    settings.tuning.gi.enabled = false;
    settings.tuning.air.enabled = false;
    settings.tuning.clouds.enabled = false;
    let mut renderer = Renderer::new(gpu, (W, H), &terrain, settings).unwrap();
    let mut camera = Camera {
        position: glam::Vec3::new(1024.0, 1024.0, 120.0),
        ..Default::default()
    };
    camera.look_at(glam::Vec3::new(1800.0, 1024.0, 0.0));
    let clear = render(&mut renderer, &camera);
    let difference = |pixels: &[u8]| {
        // Lower third contains geometry, so changing only sky cannot pass.
        let start = (W * H * 2 / 3 * 4) as usize;
        clear[start..]
            .iter()
            .zip(&pixels[start..])
            .enumerate()
            .filter(|(i, _)| i % 4 != 3)
            .map(|(_, (a, b))| a.abs_diff(*b) as f64)
            .sum::<f64>()
            / (W * (H / 3) * 3) as f64
    };
    renderer.settings.tuning.valley_fog.density_per_km = 30.0;
    renderer.settings.tuning.valley_fog.top_m = 280.0;
    assert!(
        difference(&render(&mut renderer, &camera)) > 2.0,
        "valley fog must obscure terrain"
    );
    renderer.settings.tuning = settings.tuning;
    renderer.settings.tuning.mist.density_per_km = 40.0;
    renderer.settings.tuning.mist.height_m = 150.0;
    renderer.settings.tuning.mist.windward = 0.0;
    assert!(
        difference(&render(&mut renderer, &camera)) > 2.0,
        "slope mist must obscure terrain"
    );
    renderer.settings.tuning = settings.tuning;
    renderer.settings.tuning.clouds.enabled = true;
    renderer.settings.tuning.clouds.base_m = 20.0;
    renderer.settings.tuning.clouds.depth_m = 2000.0;
    renderer.settings.tuning.clouds.coverage = 1.0;
    renderer.settings.tuning.clouds.density_per_km = 20.0;
    assert!(
        difference(&render(&mut renderer, &camera)) > 2.0,
        "inside-cloud camera must obscure terrain"
    );
    renderer.settings.tuning = settings.tuning;
    assert!(
        difference(&render(&mut renderer, &camera)) < 0.5,
        "reset must remove all weather volumes"
    );
}

#[test]
fn live_relief_gain_and_shape_update_terrain_and_root_cache() {
    let t = forest_terrain::generate(&forest_terrain::TerrainParams {
        size: 128,
        meters_per_texel: 2.0,
        relief_m: 20.0,
        ..Default::default()
    });
    let Some(mut r) = renderer(&t, false, false) else {
        return;
    };
    let mut c = CameraPreset::Ground.camera(&t);
    c.pitch = -0.45;
    let has_scatter = |r: &Renderer| {
        r.timer()
            .last()
            .passes
            .iter()
            .any(|(name, _)| name == "veg:scatter")
    };
    render(&mut r, &c);
    r.settings.tuning.micro_relief.gain = 0.0;
    let flat = render(&mut r, &c);
    assert!(!has_scatter(&r), "gain reuses the cached normalized bands");

    r.settings.tuning.micro_relief.gain = 1.7;
    r.settings.tuning.micro_relief.wavelength_m = 2.25;
    r.settings.tuning.micro_relief.litter_m = 0.49;
    let edited = render(&mut r, &c);
    assert!(
        has_scatter(&r),
        "shape edits refresh the occupied tiles in the same frame"
    );
    assert!(differing_fraction(&flat, &edited) > 0.01);
    render(&mut r, &c);
    assert!(
        !has_scatter(&r),
        "a stationary camera reuses its refreshed tiles"
    );

    c.position.x += 64.0;
    render(&mut r, &c);
    assert!(
        has_scatter(&r),
        "a newly approached tile refreshes the stale shape"
    );
}

#[test]
fn clod_renders_near_trunks_with_active_clusters() {
    let t = forest_terrain::generate(&forest_terrain::TerrainParams {
        size: 128,
        meters_per_texel: 2.0,
        relief_m: 20.0,
        ..Default::default()
    });
    let Some(mut r) = renderer(&t, true, true) else {
        return;
    };
    let c = CameraPreset::Ground.camera(&t);
    let _ = render(&mut r, &c);
    let img = render(&mut r, &c);
    r.synchronize_statistics();
    let stats = r.stats();
    let clusters = stats
        .iter()
        .find(|(k, _)| k == "veg_clod_clusters_main")
        .map(|(_, v)| *v)
        .unwrap_or(0.0);
    let tris = stats
        .iter()
        .find(|(k, _)| k == "veg_clod_triangles_main")
        .map(|(_, v)| *v)
        .unwrap_or(0.0);
    assert!(
        clusters > 0.0 && tris > 0.0,
        "expected M4 CLOD clusters > 0 in ground view, got clusters={clusters}, tris={tris}"
    );
    assert!(img.iter().any(|&b| b > 0));
}

#[test]
fn vis_buffer_matches_direct_shading() {
    let t = forest_terrain::generate(&forest_terrain::TerrainParams {
        size: 128,
        meters_per_texel: 2.0,
        relief_m: 20.0,
        ..Default::default()
    });
    let build_renderer = |use_vis: bool| -> Option<Renderer> {
        let mut veg = veg_settings(true)?;
        veg.voxels = true;
        veg.vis_buffer = use_vis;
        let gpu = Gpu::headless().ok()?;
        let settings = RenderSettings {
            fixed_time_step: Some(0.0),
            tuning: forest_render::RenderTuning {
                exposure: forest_render::tuning::ExposureTuning {
                    auto: false,
                    ..Default::default()
                },
                taa: false,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut r = Renderer::new(gpu, (W, H), &t, settings).unwrap();
        r.add_vegetation(veg).unwrap();
        Some(r)
    };
    let (Some(mut r_direct), Some(mut r_vis)) = (build_renderer(false), build_renderer(true))
    else {
        return;
    };
    let c = CameraPreset::Ground.camera(&t);
    // Frame 0 primes Hi-Z visibility bits; Frames 1-2 execute full phase-1 VisBuffer + phase-2 direct shading.
    let _ = render(&mut r_direct, &c);
    let _ = render(&mut r_direct, &c);
    let direct_img = render(&mut r_direct, &c);
    let _ = render(&mut r_vis, &c);
    let _ = render(&mut r_vis, &c);
    let vis_img = render(&mut r_vis, &c);

    let diff = differing_fraction(&direct_img, &vis_img);
    assert!(
        diff < 0.02,
        "M7 Visibility Buffer output diverged from direct forward shading: differing_fraction={diff:.4}"
    );
}

#[test]
fn canopy_voxel_gi_updates_across_frames_and_density_changes() {
    let t = forest_terrain::generate(&forest_terrain::TerrainParams {
        size: 128,
        meters_per_texel: 2.0,
        relief_m: 20.0,
        ..Default::default()
    });
    let r_root = root();
    let full_baked = r_root.join("baked");
    let full_manifest = r_root.join("assets/forest.toml");
    let mut r = if full_baked.exists() && full_manifest.exists() {
        let Ok(gpu) = Gpu::headless() else {
            return;
        };
        let settings = RenderSettings {
            fixed_time_step: Some(0.0),
            tuning: forest_render::RenderTuning {
                exposure: forest_render::tuning::ExposureTuning {
                    auto: false,
                    ..Default::default()
                },
                taa: false,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut r = Renderer::new(gpu, (W, H), &t, settings).unwrap();
        r.add_vegetation(VegetationSettings {
            manifest: full_manifest,
            baked_dir: full_baked,
            hiz: true,
            voxels: true,
            wind: [1.0, 0.0, 0.0],
            ..Default::default()
        })
        .unwrap();
        r
    } else {
        let Some(r) = renderer(&t, true, true) else {
            return;
        };
        r
    };
    let c = CameraPreset::Ground.camera(&t);
    // Warmup frames build and sample the 3D canopy voxel GI volume, then reuse the cached grid.
    let _ = render(&mut r, &c);
    let forested = render(&mut r, &c);
    let forested_cached = render(&mut r, &c);
    assert!(
        differing_fraction(&forested, &forested_cached) < 0.005,
        "cached stationary canopy voxel GI volume must stay temporally stable"
    );

    r.settings.tuning.vegetation.density = [0.0, 1.0, 1.0];
    let _ = render(&mut r, &c);
    let cleared = render(&mut r, &c);
    assert!(
        differing_fraction(&forested_cached, &cleared) > 0.02,
        "clearing overhead trees must update canopy voxel GI and view"
    );
}
