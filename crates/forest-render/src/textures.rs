//! Stream compressed mips from a validated mmap, without keeping CPU copies.
use crate::gpu::Gpu;
use anyhow::Result;
use forest_asset::MappedAsset;
use std::{borrow::Cow, path::Path};
pub(crate) fn upload(gpu: &Gpu, path: &Path) -> Result<Vec<wgpu::Texture>> {
    let mut out = Vec::new();
    let map = MappedAsset::open(path).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
    let view = map
        .view()
        .map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
    let err = |e: forest_asset::AssetError| anyhow::anyhow!("{}: {e}", path.display());
    let mats = view.materials().map_err(err)?;
    let mips = view.mips().map_err(err)?;
    for (ti, t) in view.textures().map_err(err)?.iter().enumerate() {
        let ti = ti as u32;
        let srgb = mats.iter().any(|m| m.base_color_texture == ti);
        let format = match t.format {
            forest_asset::TEXTURE_BC5_RG => wgpu::TextureFormat::Bc5RgUnorm,
            forest_asset::TEXTURE_BC7_ORM => wgpu::TextureFormat::Bc7RgbaUnorm,
            forest_asset::TEXTURE_BC7_RGBA if srgb => wgpu::TextureFormat::Bc7RgbaUnormSrgb,
            forest_asset::TEXTURE_BC7_RGBA => wgpu::TextureFormat::Bc7RgbaUnorm,
            forest_asset::TEXTURE_BC4_R => wgpu::TextureFormat::Bc4RUnorm,
            f => anyhow::bail!("{}: 不支援的貼圖格式 {f}", path.display()),
        };
        // Native atlases can be 1254². Keep their entire baked mip chain;
        // block padding below handles rounding differences at odd-sized mips.
        let mip_count = t.mip_count;
        let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("baked-texture"),
            size: wgpu::Extent3d {
                width: t.width.next_multiple_of(4),
                height: t.height.next_multiple_of(4),
                depth_or_array_layers: 1,
            },
            mip_level_count: mip_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let block_bytes = format.block_copy_size(None).unwrap_or(16);
        for (level, mip) in mips[t.first_mip as usize..(t.first_mip + mip_count) as usize]
            .iter()
            .enumerate()
        {
            let bytes = view.mip_bytes(mip).map_err(err)?;
            let source_blocks = [mip.width.div_ceil(4), mip.height.div_ceil(4)];
            let bw = (t.width.next_multiple_of(4) >> level).max(1).div_ceil(4);
            let bh = (t.height.next_multiple_of(4) >> level).max(1).div_ceil(4);
            let bytes = padded_blocks(bytes, source_blocks, [bw, bh], block_bytes);
            anyhow::ensure!(
                bytes.len() as u64 >= (bw * bh * block_bytes) as u64,
                "{}: mip {level} 資料不足",
                path.display()
            );
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &bytes[..(bw * bh * block_bytes) as usize],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bw * block_bytes),
                    rows_per_image: Some(bh),
                },
                wgpu::Extent3d {
                    width: bw * 4,
                    height: bh * 4,
                    depth_or_array_layers: 1,
                },
            );
        }
        out.push(tex);
    }
    gpu.queue.submit([]);
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    Ok(out)
}

// Repeat edge blocks only when native mip rounding differs from the padded
// GPU texture. Most mips borrow directly from mmap, with no CPU copy.
fn padded_blocks(bytes: &[u8], source: [u32; 2], target: [u32; 2], block: u32) -> Cow<'_, [u8]> {
    if source == target {
        return Cow::Borrowed(bytes);
    }
    let mut out = vec![0; (target[0] * target[1] * block) as usize];
    for y in 0..target[1] {
        for x in 0..target[0] {
            let from = ((y.min(source[1] - 1) * source[0] + x.min(source[0] - 1)) * block) as usize;
            let to = ((y * target[0] + x) * block) as usize;
            out[to..to + block as usize].copy_from_slice(&bytes[from..from + block as usize]);
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn odd_native_mips_repeat_only_the_missing_edge_blocks() {
        // 1254 -> native mip 156, padded-GPU mip 157: 39 vs 40 blocks.
        let data: Vec<u8> = (0..39 * 39).map(|i| (i % 251) as u8).collect();
        let padded = padded_blocks(&data, [39, 39], [40, 40], 1);
        for y in 0..40 {
            for x in 0..40 {
                assert_eq!(padded[y * 40 + x], data[y.min(38) * 39 + x.min(38)]);
            }
        }
        assert!(matches!(
            padded_blocks(&data, [39, 39], [39, 39], 1),
            Cow::Borrowed(_)
        ));
    }
}
