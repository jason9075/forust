//! Stream compressed mips from a validated mmap, without keeping CPU copies.
use crate::gpu::Gpu;
use anyhow::Result;
use forest_asset::MappedAsset;
use std::path::Path;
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
        // BC 需要 4 的倍數：不是的（例如 1×1 的預設貼圖）補成 4 的倍數、只用第 0 級。
        let aligned = t.width % 4 == 0 && t.height % 4 == 0;
        let mip_count = if aligned { t.mip_count } else { 1 };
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
            let bw = mip.width.div_ceil(4);
            let bh = mip.height.div_ceil(4);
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
