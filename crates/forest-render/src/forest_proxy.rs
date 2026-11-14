//! M6 column envelope sampled from the baked macro volume; no tree transforms.
use crate::gpu::Gpu;
use anyhow::Result;
use bytemuck::{Pod, Zeroable};
use forest_asset::representation::MappedForestProxy;
use forest_terrain::TerrainParams;
use sha2::{Digest, Sha256};
use std::path::Path;
use wgpu::util::DeviceExt;
pub(crate) const GEOMETRY_FADE_START: f32 = 240.0;
pub(crate) const GEOMETRY_FADE_END: f32 = 360.0;
pub(crate) const PROXY_FADE_START: f32 = 1800.0;
pub(crate) const PROXY_FADE_END: f32 = 2600.0;
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    grid: [f32; 4],
    range: [f32; 4],
}
pub(crate) struct ForestProxy {
    pub layout: wgpu::BindGroupLayout,
    pub group: wgpu::BindGroup,
    pub enabled: bool,
}
impl ForestProxy {
    pub fn new(gpu: &Gpu) -> Self {
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("forest-proxy"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });
        let group = Self::bind(
            gpu,
            &layout,
            [1, 1],
            &[[0.0; 4]],
            Params {
                grid: [0.0, 0.0, 1.0, 0.0],
                range: [1.0, 1.0, 1800.0, 2600.0],
            },
        );
        Self {
            layout,
            group,
            enabled: false,
        }
    }
    fn bind(
        gpu: &Gpu,
        layout: &wgpu::BindGroupLayout,
        size: [u32; 2],
        pixels: &[[f32; 4]],
        p: Params,
    ) -> wgpu::BindGroup {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("forest-proxy-envelope"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            texture.as_image_copy(),
            bytemuck::cast_slice(pixels),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size[0] * 16),
                rows_per_image: Some(size[1]),
            },
            texture.size(),
        );
        let view = texture.create_view(&Default::default());
        let params = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("forest-proxy-params"),
                contents: bytemuck::bytes_of(&p),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("forest-proxy"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
            ],
        })
    }
    pub fn load(&mut self, gpu: &Gpu, path: &Path, params: &TerrainParams) -> Result<()> {
        self.enabled = false;
        // A failed reload must never retain a proxy for another recipe.
        self.group = Self::bind(
            gpu,
            &self.layout,
            [1, 1],
            &[[0.0; 4]],
            Params {
                grid: [0.0, 0.0, 1.0, 0.0],
                range: [1.0, 1.0, 1800.0, 2600.0],
            },
        );
        let map = MappedForestProxy::open(path).map_err(|e| anyhow::anyhow!("{e}"))?;
        let view = map.view().map_err(|e| anyhow::anyhow!("{e}"))?;
        anyhow::ensure!(
            view.matches_input(&source_hash(params)),
            "stale terrain recipe/source hash"
        );
        let h = view.header();
        let n = h.grid_cells;
        let count = (n[0] as usize)
            .checked_mul(n[1] as usize)
            .ok_or_else(|| anyhow::anyhow!("proxy plane overflow"))?;
        anyhow::ensure!(
            count <= 4 * 1024 * 1024
                && n[0] <= gpu.device.limits().max_texture_dimension_2d
                && n[1] <= gpu.device.limits().max_texture_dimension_2d,
            "proxy surface exceeds memory/device limit"
        );
        let mut pixels = vec![[0.0f32; 4]; count];
        let c = h.chunk_cells;
        for chunk in view.chunks() {
            let cells = view
                .chunk_cells(chunk)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            for z in 0..c[2] {
                for y in 0..c[1] {
                    for x in 0..c[0] {
                        let global = [
                            chunk.coord[0] * c[0] + x,
                            chunk.coord[1] * c[1] + y,
                            chunk.coord[2] * c[2] + z,
                        ];
                        if global.iter().zip(n).any(|(&a, b)| a >= b) {
                            continue;
                        }
                        let cell = cells[((z * c[1] + y) * c[0] + x) as usize];
                        if cell[3] < 32 {
                            continue;
                        }
                        let height = h.origin[2] + (global[2] as f32 + 0.5) * h.cell_size[2];
                        let p = &mut pixels[(global[1] * n[0] + global[0]) as usize];
                        if height > p[0] {
                            *p = [
                                height,
                                cell[1] as f32 / 255.0,
                                cell[0] as f32 / 255.0,
                                cell[2] as f32 / 255.0,
                            ];
                        }
                    }
                }
            }
        }
        self.group = Self::bind(
            gpu,
            &self.layout,
            [n[0], n[1]],
            &pixels,
            Params {
                grid: [h.origin[0], h.origin[1], h.cell_size[0], 1.0],
                range: [
                    params.size as f32 * params.meters_per_texel,
                    params.size as f32 * params.meters_per_texel,
                    h.origin[2] - 24.0,
                    h.origin[2] + n[2] as f32 * h.cell_size[2] + 24.0,
                ],
            },
        );
        self.enabled = true;
        eprintln!("forest proxy: {} ({} columns)", path.display(), count);
        Ok(())
    }
}
// The v1 producer hashes its own sources as part of the recipe. Mirror that
// exact documented producer recipe until it exposes a shared public helper.
fn source_hash(params: &TerrainParams) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"forest-bake-landscape-proxy-2026-11-14-v1");
    hash.update(include_bytes!("../../forest-terrain/src/lib.rs"));
    hash.update(include_bytes!("../../forest-asset/src/representation.rs"));
    hash.update(include_bytes!("../../forest-bake/src/proxy.rs"));
    hash.update(params.seed.to_le_bytes());
    hash.update(params.size.to_le_bytes());
    hash.update(params.meters_per_texel.to_le_bytes());
    hash.update(params.relief_m.to_le_bytes());
    hash.finalize().into()
}
#[cfg(test)]
mod tests {
    #[test]
    fn params_match_wgsl() {
        let (size, fields) =
            crate::shaders::wgsl_struct_layout(&crate::shaders::terrain(), "ProxyParams");
        assert_eq!(size as usize, size_of::<super::Params>());
        assert_eq!(fields.iter().map(|(_, o)| *o).collect::<Vec<_>>(), [0, 16]);
    }
    #[test]
    fn recipe_hash_rejects_other_seeds() {
        let mut p = forest_terrain::TerrainParams::default();
        let a = super::source_hash(&p);
        p.seed += 1;
        assert_ne!(a, super::source_hash(&p));
    }
}
