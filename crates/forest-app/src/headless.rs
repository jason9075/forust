//! 離屏渲染 N 幀、存 PNG、輸出各 pass 平均 GPU 毫秒（JSON）。

use std::fmt::Write as _;
use std::io::Write as IoWrite;
use std::path::Path;

use anyhow::{Context, Result};
use forest_render::{FrameTimings, Gpu, Renderer};

use crate::Args;

const OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

pub fn run(args: &Args) -> Result<()> {
    let (terrain, trail, water) = crate::make_terrain(args);
    let gpu = Gpu::headless()?;
    let adapter = gpu.adapter_name();
    eprintln!("adapter: {adapter}");
    let zones = crate::make_zones(args, &terrain);
    let mut renderer = Renderer::new_with_zones(
        gpu,
        args.size,
        &terrain,
        crate::settings_from(args)?,
        trail.clone(),
        &zones,
    )?;
    if let Some(w) = &water {
        renderer.add_water(&terrain, w);
    }
    crate::add_vegetation(&mut renderer, args)?;
    if let Some(prefix) = &args.species_census {
        let manifest = args.manifest.as_deref().unwrap_or("assets/forest.toml");
        return crate::census::write(&renderer, prefix, manifest, args.base_elevation);
    }
    anyhow::ensure!(
        renderer.timer().enabled(),
        "adapter 不支援 TIMESTAMP_QUERY，無法量測"
    );
    let relief = renderer.settings.tuning.micro_relief;
    let mut camera = crate::camera_from(args, &terrain, &trail, water.as_ref(), relief);
    if let Some(i) = args.travel {
        let list = crate::travel::viewpoints(&terrain, &trail, water.as_ref(), &zones, relief);
        for (k, v) in list.iter().enumerate() {
            eprintln!("travel {k:2}: [{}] {}", v.group, v.name);
        }
        match list.get(i).map(|v| v.target.clone()) {
            Some(crate::travel::Target::Preset(p)) => {
                camera = crate::preset_camera(p, &terrain, &trail, water.as_ref(), relief);
            }
            Some(crate::travel::Target::Spot { position, look }) => {
                camera.fov_y = forest_render::Camera::default().fov_y;
                camera.position = position;
                camera.look_at(look);
            }
            None => anyhow::bail!("--travel {i} 超出清單（共 {} 項）", list.len()),
        }
    }
    eprintln!(
        "camera {}: pos {:.1?} yaw {:.1}° pitch {:.1}°",
        args.camera.name(),
        camera.position.to_array(),
        camera.yaw.to_degrees(),
        camera.pitch.to_degrees()
    );

    eprintln!(
        "camera_pose: position={:?} forward={:?} fov_y={}",
        camera.position.to_array(),
        camera.forward().to_array(),
        camera.fov_y
    );

    let (w, h) = args.size;
    let device = &renderer.gpu().device;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("headless-output"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: OUTPUT_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());

    if args.camera == forest_render::CameraPreset::Closeup && args.pos.is_none() {
        // The leaf cluster comes from the GPU-scattered trees: scatter them first.
        renderer.render(&camera, &view, OUTPUT_FORMAT);
        renderer.poll_timings(true);
        camera = renderer
            .closeup_camera(&camera)
            .context("closeup preset needs vegetation with a broadleaf tree nearby")?;
        eprintln!(
            "closeup: pos {:.2?} yaw {:.1}° pitch {:.1}°",
            camera.position.to_array(),
            camera.yaw.to_degrees(),
            camera.pitch.to_degrees()
        );
    }
    let diagnostic = if let Some(kind) = args.capture_path {
        renderer.render(&camera, &view, OUTPUT_FORMAT);
        renderer.poll_timings(true);
        let mut path = crate::capture_path::Path::new(
            kind,
            &renderer,
            camera,
            args.capture_species.as_deref().unwrap_or(""),
        )?;
        if let Some(target) = args.capture_target {
            anyhow::ensure!(
                matches!(
                    kind,
                    crate::capture_path::Kind::Handoff
                        | crate::capture_path::Kind::Flyin
                        | crate::capture_path::Kind::Shrub
                ),
                "--capture-target requires handoff, flyin or shrub"
            );
            path.target = target;
        }
        Some(path)
    } else {
        None
    };
    if let Some(path) = &diagnostic {
        let (start, _) = path.camera(0.0, &terrain, &trail, water.as_ref(), relief);
        for _ in 0..40 {
            renderer.render(&start, &view, OUTPUT_FORMAT);
            renderer.poll_timings(true);
            renderer.synchronize_statistics();
        }
        eprintln!(
            "capture {} target {:?} species {}",
            path.kind.name(),
            path.target,
            path.species
        );
    }
    let mut trace = if diagnostic.is_some() {
        args.out
            .as_ref()
            .map(|p| {
                let path = Path::new(p).with_extension("jsonl");
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                std::fs::File::create(path).map(std::io::BufWriter::new)
            })
            .transpose()?
    } else {
        None
    };
    let frames = args.frames.max(1);
    let warmup = (frames / 5).min(30);
    let cpu_start = std::time::Instant::now();
    let mut cpu_measured = std::time::Duration::ZERO;
    for i in 0..frames {
        let t0 = std::time::Instant::now();
        let mut moving = camera;
        let mut progress = 0.0;
        if let Some(path) = &diagnostic {
            (moving, progress) = path.camera(
                i as f32 / (frames - 1).max(1) as f32,
                &terrain,
                &trail,
                water.as_ref(),
                relief,
            );
        } else if let Some(distance) = args.walk_distance {
            anyhow::ensure!(
                trail.length() >= args.walk_start + distance + 12.0,
                "trail is too short for requested walk"
            );
            let f = i as f32 / (frames - 1).max(1) as f32;
            let start = trail
                .camera_distance()
                .min(trail.length() - 200.0 - 12.0)
                .max(0.0)
                + args.walk_start;
            let start = start.min(trail.length() - distance - 12.0);
            let p = trail.point(start + distance * f);
            let q = trail.point(start + distance * f + 12.0);
            let h = |xy| {
                forest_render::micro_relief::ground_height_tuned(
                    &terrain,
                    &trail,
                    water.as_ref(),
                    xy,
                    relief,
                )
            };
            moving.position = p.extend(h(p) + 1.6);
            moving.look_at(q.extend(h(q) + 1.0));
        } else if args.motion_test {
            let f = i as f32 / (frames - 1).max(1) as f32;
            moving.position += camera.right() * 3.0 * f + camera.forward() * 0.5 * f;
        }
        renderer.render(&moving, &view, OUTPUT_FORMAT);
        renderer.poll_timings(true);
        if let Some(file) = &mut trace {
            renderer.synchronize_statistics();
            let stats = renderer.stats();
            let mut row = format!(
                "{{\"frame\":{i},\"path\":\"{}\",\"progress_m\":{progress},\"camera\":{:?},\"target\":{:?},\"species\":\"{}\",\"stats\":{{",
                diagnostic.as_ref().unwrap().kind.name(),
                moving.position.to_array(),
                diagnostic.as_ref().unwrap().target.to_array(),
                diagnostic.as_ref().unwrap().species
            );
            for (j, (name, value)) in stats.iter().enumerate() {
                use std::fmt::Write;
                let _ = write!(row, "{}\"{name}\":{value}", if j == 0 { "" } else { "," });
            }
            let depth = centre_depth(&renderer, moving.near)?;
            let _ = writeln!(row, "}},\"centre_depth_m\":{depth}}}");
            file.write_all(row.as_bytes())?;
        }
        if (args.capture_frames
            || (args.motion_test
                && [
                    0,
                    (frames / 2).saturating_sub(1),
                    frames / 2,
                    frames.saturating_sub(2),
                    frames - 1,
                ]
                .contains(&i)))
            && let Some(out) = &args.out
        {
            let path = Path::new(out);
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            save_png(
                &renderer,
                &target,
                &path.with_file_name(format!("{stem}-{i:03}.png")),
            )?;
        }
        if i >= warmup {
            cpu_measured += t0.elapsed();
        }
        if i + 1 == warmup {
            renderer.timer_mut().reset_averages();
        }
    }
    let measured = frames - warmup;
    let avg = renderer.timer().averages();
    eprintln!(
        "{} 幀（warm-up {}）共 {:.2} s",
        frames,
        warmup,
        cpu_start.elapsed().as_secs_f32()
    );
    print_timings(&avg);

    if let Some(out) = &args.out {
        save_png(&renderer, &target, Path::new(out))?;
        eprintln!("截圖 → {out}");
    }
    if let Some(path) = &args.depth_out {
        // Raw reversed-Z of the last frame (little-endian f32 rows, z = near /
        // view distance): geometric evidence for image checkers.
        let depth = read_depth(&renderer)?;
        write_file(Path::new(path), bytemuck::cast_slice(&depth))?;
        eprintln!("深度 → {path}");
    }
    if let Some(path) = &args.timings {
        let json = timings_json(
            args,
            &adapter,
            &avg,
            measured,
            renderer.timer().averaged_frames(),
            cpu_measured.as_secs_f64() * 1e3 / measured.max(1) as f64,
            &renderer.stats(),
        );
        let mut report: serde_json::Value = serde_json::from_str(&json)?;
        report["tuning"] = serde_json::to_value(renderer.settings.tuning)?;
        write_file(Path::new(path), &serde_json::to_vec_pretty(&report)?)?;
        eprintln!("計時 → {path}");
    }
    Ok(())
}

fn print_timings(t: &FrameTimings) {
    for (label, ms) in &t.passes {
        eprintln!("  {label:<20} {ms:7.3} ms");
    }
    eprintln!("  {:<20} {:7.3} ms", "gpu frame", t.total_ms);
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, bytes).with_context(|| format!("寫入 {} 失敗", path.display()))
}

fn timings_json(
    args: &Args,
    adapter: &str,
    t: &FrameTimings,
    frames: u32,
    gpu_frames: u64,
    cpu_frame_ms: f64,
    stats: &[(String, f64)],
) -> String {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let mut s = String::new();
    let _ = writeln!(s, "{{");
    let _ = writeln!(s, "  \"camera\": \"{}\",", args.camera.name());
    let _ = writeln!(s, "  \"size\": [{}, {}],", args.size.0, args.size.1);
    let _ = writeln!(s, "  \"adapter\": \"{}\",", esc(adapter));
    let _ = writeln!(s, "  \"frames\": {frames},");
    let _ = writeln!(s, "  \"requested_frames\": {},", args.frames);
    let _ = writeln!(
        s,
        "  \"walk_distance_m\": {},",
        args.walk_distance.unwrap_or(0.0)
    );
    let _ = writeln!(s, "  \"gpu_frames_averaged\": {gpu_frames},");
    let _ = writeln!(
        s,
        "  \"settings\": {{\"taa\": {}, \"gi\": {}, \"voxels\": {}, \"clouds\": {}, \"terrain_prepass\": {}, \"main_tiles\": {}, \"shadow_tiles\": {}, \"freeze_time\": {}, \"auto_exposure\": {}, \"motion_test\": {}}},",
        args.taa,
        args.gi,
        args.voxels,
        args.clouds,
        args.terrain_prepass,
        args.main_tiles,
        args.shadow_tiles,
        args.freeze_time,
        args.auto_exposure,
        args.motion_test
    );
    let _ = writeln!(s, "  \"stats\": {{");
    for (i, (k, v)) in stats.iter().enumerate() {
        let comma = if i + 1 < stats.len() { "," } else { "" };
        let _ = writeln!(s, "    \"{}\": {v}{comma}", esc(k));
    }
    let _ = writeln!(s, "  }},");
    let _ = writeln!(s, "  \"gpu_frame_ms\": {:.4},", t.total_ms);
    let _ = writeln!(s, "  \"cpu_frame_ms_blocking\": {cpu_frame_ms:.4},");
    let _ = writeln!(s, "  \"passes_ms\": {{");
    for (i, (label, ms)) in t.passes.iter().enumerate() {
        let comma = if i + 1 < t.passes.len() { "," } else { "" };
        let _ = writeln!(s, "    \"{}\": {ms:.4}{comma}", esc(label));
    }
    let _ = writeln!(s, "  }}");
    let _ = writeln!(s, "}}");
    s
}

/// 讀回 8-bit RGBA / BGRA 貼圖存成 PNG。
pub(crate) fn save_png(renderer: &Renderer, texture: &wgpu::Texture, path: &Path) -> Result<()> {
    let gpu = renderer.gpu();
    let (w, h) = (texture.width(), texture.height());
    let row = w * 4;
    let padded =
        row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (padded * h) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(h),
            },
        },
        texture.size(),
    );
    gpu.queue.submit([enc.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .context("等待 readback 失敗")?;
    let mut pixels = Vec::with_capacity((row * h) as usize);
    {
        let data = slice
            .get_mapped_range()
            .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        for y in 0..h as usize {
            let start = y * padded as usize;
            pixels.extend_from_slice(&data[start..start + row as usize]);
        }
    }
    buffer.unmap();
    if matches!(
        texture.format(),
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
    ) {
        for p in pixels.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
    }

    let mut bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut bytes, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut writer = enc.write_header()?;
        writer.write_image_data(&pixels)?;
    }
    write_file(path, &bytes)
}

fn centre_depth(renderer: &Renderer, near: f32) -> Result<f32> {
    let texture = &renderer.targets().depth;
    let z = read_depth(renderer)?
        [(texture.width() * (texture.height() / 2) + texture.width() / 2) as usize];
    Ok(near / z.max(1e-9))
}

/// Reversed-Z depth of the last rendered frame, row-major.
fn read_depth(renderer: &Renderer) -> Result<Vec<f32>> {
    let gpu = renderer.gpu();
    let texture = &renderer.targets().depth;
    let (w, h) = (texture.width() as usize, texture.height() as usize);
    let row = (w * 4).div_ceil(256) * 256;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sequence-depth"),
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::DepthOnly,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row as u32),
                rows_per_image: Some(h as u32),
            },
        },
        texture.size(),
    );
    gpu.queue.submit([enc.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let bytes = buffer
        .slice(..)
        .get_mapped_range()
        .context("capture depth")?;
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        out.extend(
            bytes[y * row..y * row + w * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| f32::from_le_bytes(*c)),
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timings_json_is_well_formed() {
        let args = crate::parse_args(["--camera".to_string(), "ground".to_string()]).unwrap();
        let t = FrameTimings {
            passes: vec![("terrain".into(), 0.5), ("tone\"map".into(), 0.25)],
            total_ms: 1.0,
        };
        let j = timings_json(&args, "GPU \"x\"", &t, 10, 10, 2.0, &[("n".into(), 3.0)]);
        assert!(j.contains("\"camera\": \"ground\""));
        assert!(j.contains("\"terrain\": 0.5000"));
        assert!(j.contains("\"tone\\\"map\": 0.2500"));
        assert!(j.contains("\"gpu_frame_ms\": 1.0000"));
        // 括號配對、最後一個項目沒有尾逗號。
        assert_eq!(j.matches('{').count(), j.matches('}').count());
        assert!(!j.contains(",\n  }"));
    }
}
