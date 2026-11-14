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

fn renderer(t: &forest_terrain::Terrain, hiz: bool) -> Option<Renderer> {
    let veg = veg_settings(hiz)?;
    let gpu = Gpu::headless().ok()?;
    let settings = RenderSettings {
        auto_exposure: false,
        taa: false,
        ..Default::default()
    };
    let mut r = Renderer::new(gpu, (W, H), t, settings).unwrap();
    r.add_vegetation(veg).unwrap();
    Some(r)
}

fn render(r: &mut Renderer, cam: &Camera) -> Vec<u8> {
    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let device = &r.gpu().device;
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: W,
            height: H,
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
    let row = (W * 4).next_multiple_of(256);
    let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (row * H) as u64,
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
                rows_per_image: Some(H),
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
    let mut out = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H as usize {
        out.extend_from_slice(&data[y * row as usize..y * row as usize + (W * 4) as usize]);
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
#[test]
fn hiz_fast_turn_matches_reference() {
    let t = forest_terrain::generate(&forest_terrain::TerrainParams {
        size: 512,
        ..Default::default()
    });
    let mut cam = CameraPreset::Ground.camera(&t);
    cam.pitch = 0.05;
    let Some(mut with_hiz) = renderer(&t, true) else {
        eprintln!("沒有 GPU 或烘焙資產，略過");
        return;
    };
    let mut reference = renderer(&t, false).unwrap();
    // 讓散佈完成並建立可見集合。
    for _ in 0..3 {
        render(&mut with_hiz, &cam);
    }
    let mut turned = cam;
    turned.yaw += 150f32.to_radians();
    let a = render(&mut with_hiz, &turned);
    render(&mut reference, &turned);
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
