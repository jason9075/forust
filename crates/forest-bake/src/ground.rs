//! USD-only ground material import and BC texture array bake.
use crate::bake::{compress_bc5, compress_bc7};
use anyhow::{Context, Result, bail};
use forest_asset::ground::{
    GROUND_LAYER_NAMES, GROUND_LAYERS, GROUND_MAGIC, GroundHeader, MappedGround,
};
use image::{
    Rgba, RgbaImage,
    imageops::{self, FilterType},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    process::Command,
};

#[derive(Deserialize)]
struct Source {
    base_color: String,
    normal: String,
    roughness: String,
    height: String,
    tile_size_m: f32,
    height_scale_m: f32,
}

fn dimensions(sources: &[Source]) -> Result<(f32, f32)> {
    let first = sources
        .first()
        .context("ground requires material dimensions")?;
    let tile = first.tile_size_m;
    let relief = first.height_scale_m;
    if !tile.is_finite() || tile <= 0.0 || !relief.is_finite() || relief <= 0.0 {
        bail!("ground tile size and height scale must be positive finite metres");
    }
    if sources
        .iter()
        .any(|s| s.tile_size_m != tile || s.height_scale_m != relief)
    {
        bail!("ground v1 layers must share tile size and height scale");
    }
    Ok((tile, relief))
}

pub fn bake(source: &Path, out: &Path) -> Result<()> {
    let extractor = crate::project_root().join("tools/extract_ground.py");
    let result = Command::new("python3")
        .arg(&extractor)
        .arg(source)
        .output()?;
    if !result.status.success() {
        bail!(
            "ground USD extraction: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    let sources: Vec<Source> = serde_json::from_slice(&result.stdout)?;
    if sources.len() != 4 {
        bail!("ground requires four materials");
    }
    let (tile_size_m, height_scale_m) = dimensions(&sources)?;
    let mut hash = Sha256::new();
    hash.update(fs::read(&extractor)?);
    hash.update(include_bytes!("ground.rs"));
    hash.update(include_bytes!("../../forest-asset/src/ground.rs"));
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let mut file = File::create(out.with_extension("fground.tmp"))?;
    let mut header = GroundHeader {
        magic: GROUND_MAGIC,
        version: 1,
        resolution: 2048,
        mip_count: 12,
        layer_count: GROUND_LAYERS,
        tile_size_m,
        height_scale_m,
        file_bytes: 0,
        input_hash: [0; 32],
        reserved: [0; 2],
    };
    file.write_all(bytemuck::bytes_of(&header))?;
    let mut written = 80u64;
    for (layer, source_material) in sources.iter().enumerate() {
        hash.update(fs::read(
            source.join(format!("{}.usda", GROUND_LAYER_NAMES[layer])),
        )?);
        let mut maps = Vec::new();
        for path in [
            &source_material.base_color,
            &source_material.normal,
            &source_material.roughness,
            &source_material.height,
        ] {
            hash.update(fs::read(path)?);
            let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(2048);
            limits.max_image_height = Some(2048);
            reader.limits(limits);
            let img = reader
                .decode()
                .with_context(|| format!("decode {path}"))?
                .into_rgba8();
            if img.dimensions() != (2048, 2048) {
                bail!("ground source must be 2048 square: {path}");
            }
            maps.push(img);
        }
        let mut arhm = RgbaImage::new(2048, 2048);
        for (x, y, p) in arhm.enumerate_pixels_mut() {
            *p = Rgba([
                255,
                maps[2].get_pixel(x, y)[0],
                maps[3].get_pixel(x, y)[0],
                0,
            ]);
        }
        for (channel, original) in [maps[0].clone(), maps[1].clone(), arhm]
            .into_iter()
            .enumerate()
        {
            let mut current = original;
            for level in 0..12 {
                let bytes = if channel == 1 {
                    compress_bc5(&current)?
                } else {
                    compress_bc7(&current, channel == 2)?
                };
                file.write_all(&bytes)?;
                written += bytes.len() as u64;
                if level < 11 {
                    current = downsample(&current, channel);
                }
            }
        }
    }
    header.file_bytes = written;
    header.input_hash = hash.finalize().into();
    use std::io::{Seek, SeekFrom};
    file.seek(SeekFrom::Start(0))?;
    file.write_all(bytemuck::bytes_of(&header))?;
    file.sync_all()?;
    let tmp = out.with_extension("fground.tmp");
    let mapped = MappedGround::open(&tmp)?;
    let view = mapped.view()?;
    println!(
        "ground: {} layers, {} mips, {} bytes",
        view.header().layer_count,
        view.header().mip_count,
        written
    );
    drop(mapped);
    fs::rename(tmp, out)?;
    Ok(())
}

fn downsample(image: &RgbaImage, channel: usize) -> RgbaImage {
    // Box-filter in linear light for albedo; vectors renormalize after averaging.
    let size = (image.width() / 2).max(1);
    if channel == 2 {
        return imageops::resize(image, size, size, FilterType::Triangle);
    }
    RgbaImage::from_fn(size, size, |x, y| {
        let mut v = [0.0f32; 3];
        for dy in 0..2 {
            for dx in 0..2 {
                let p = image.get_pixel(x * 2 + dx, y * 2 + dy);
                for i in 0..3 {
                    let c = p[i] as f32 / 255.0;
                    v[i] += if channel == 0 {
                        if c <= 0.04045 {
                            c / 12.92
                        } else {
                            ((c + 0.055) / 1.055).powf(2.4)
                        }
                    } else {
                        c * 2.0 - 1.0
                    };
                }
            }
        }
        for c in &mut v {
            *c /= 4.0;
        }
        if channel == 1 {
            let len = v.iter().map(|c| c * c).sum::<f32>().sqrt().max(1e-6);
            for c in &mut v {
                *c = (*c / len) * 0.5 + 0.5;
            }
        } else {
            for c in &mut v {
                *c = if *c <= 0.0031308 {
                    *c * 12.92
                } else {
                    1.055 * c.powf(1.0 / 2.4) - 0.055
                };
            }
        }
        Rgba([
            (v[0] * 255.0).round() as u8,
            (v[1] * 255.0).round() as u8,
            (v[2] * 255.0).round() as u8,
            255,
        ])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn material_scale_reaches_header_and_rejects_incompatible_layers() {
        let source = |tile, relief| Source {
            base_color: String::new(),
            normal: String::new(),
            roughness: String::new(),
            height: String::new(),
            tile_size_m: tile,
            height_scale_m: relief,
        };
        assert_eq!(dimensions(&[source(1.5, 0.02)]).unwrap(), (1.5, 0.02));
        assert!(dimensions(&[source(2.0, 0.04), source(1.5, 0.04)]).is_err());
        assert!(dimensions(&[source(2.0, 0.04), source(2.0, 0.02)]).is_err());
        assert!(dimensions(&[source(f32::NAN, 0.04)]).is_err());
        assert!(dimensions(&[source(2.0, 0.0)]).is_err());
        assert!(dimensions(&[]).is_err());
    }
    #[test]
    fn albedo_mips_filter_in_linear_light() {
        let image = RgbaImage::from_fn(2, 2, |x, _| {
            if x == 0 {
                Rgba([0, 0, 0, 255])
            } else {
                Rgba([255, 255, 255, 255])
            }
        });
        let mip = downsample(&image, 0);
        assert_eq!(mip.get_pixel(0, 0).0, [188, 188, 188, 255]);
    }
    #[test]
    fn normal_mips_remain_unit_length_and_data_mips_stay_linear() {
        let image = RgbaImage::from_fn(2, 2, |x, _| {
            if x == 0 {
                Rgba([218, 128, 218, 0])
            } else {
                Rgba([37, 128, 218, 0])
            }
        });
        let normal = downsample(&image, 1);
        assert!(normal.get_pixel(0, 0)[2] >= 254);
        let data = downsample(&image, 2);
        assert!((127..=128).contains(&data.get_pixel(0, 0)[0]));
        assert_eq!(data.get_pixel(0, 0)[3], 0);
    }
}
