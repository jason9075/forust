//! M1 地形：高度 / 法線 / 遮罩貼圖（GPU）與 CDLOD 四元樹選擇（CPU，與樹木數量無關）。
//!
//! 主地形外圍以鏡像延伸 `RINGS` 圈（取樣器 MirrorRepeat），讓地平線不是懸崖。

use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3, Vec4};

use crate::camera::aabb_in_frustum;
use crate::frame::{FrameCtx, RenderFeature, Shared};
use crate::gpu::Gpu;
use crate::micro_relief::{MicroReliefGpu, REACH as MICRO_REACH};
use crate::shaders;
use crate::uniforms::SHADOW_CASCADES;

/// 每個節點每邊的 quad 數。
// Keep 2 m beds resolved around the river overview; shadow maps do not need
// this main-view tessellation budget.
pub const GRID_N: u32 = 128;
pub const SHADOW_GRID_N: u32 = 64;
/// 主地形外鏡像延伸幾圈（每圈一個地形邊長）。
pub const RINGS: i32 = 4;
const MAX_LODS: usize = 16;
/// morph 從選擇半徑的這個比例開始。搭配 lod_ratio ≥ 4 保證 L 與 L+1 的接縫上 L+1 尚未開始 morph
/// （條件：2·MORPH_START·R_L ≥ R_L + 節點 3D 對角線）。
pub const MORPH_START: f32 = 0.8;
/// T20: 3D camera distance where the far crown shell starts. Single source:
/// `shaders::terrain()` injects it into terrain.wgsl.
pub const FAR_CROWN_START: f32 = 2400.0;
const MAX_NODES_PER_VIEW: usize = 4096;
const VIEWS: usize = 1 + SHADOW_CASCADES;
const MICRO_TILE: f32 = 8.0;
const MICRO_FINE: u32 = 1 << 16;
// Split nodes use 4, 8, 16, 32 or 64 quads per edge.
const MICRO_GRIDS: usize = 5;

/// 與 `terrain.wgsl` 的 `TerrainNode` 對齊。
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable, PartialEq)]
pub struct TerrainNodeGpu {
    pub origin: [f32; 2],
    pub size: f32,
    pub lod: u32,
}

/// 與 `terrain.wgsl` 的 `TerrainParams` 對齊。
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct TerrainParamsGpu {
    pub grid: [f32; 4],
    pub morph: [[f32; 4]; MAX_LODS],
    pub(crate) micro: MicroReliefGpu,
}

// ---------------------------------------------------------------------------
// CPU 端貼圖烘焙
// ---------------------------------------------------------------------------

/// 從高度場算出的貼圖（CPU，含完整 mip chain）。
pub struct TerrainMaps {
    pub size: u32,
    /// 每層 mip 的高度（公尺）。
    pub height_mips: Vec<Vec<f32>>,
    /// 每層 mip 的 (法線 xyz, cavity AO)。
    pub normal_mips: Vec<Vec<[f32; 4]>>,
    pub mask_mips: Vec<Vec<[u8; 4]>>,
    /// 每層 mip 的輔助圖層：(濕度, 河道, 空地, 植被坡度 / (π/2))，0..255。
    pub aux_mips: Vec<Vec<[u8; 4]>>,
    /// `forest_terrain::Terrain::forest_character`（林相色塊，0..=255）。
    pub character_mips: Vec<Vec<u8>>,
}

fn mip_count(size: u32) -> u32 {
    32 - size.max(1).leading_zeros()
}

fn downsample<T: Copy>(src: &[T], n: usize, f: impl Fn([T; 4]) -> T) -> Vec<T> {
    let m = (n / 2).max(1);
    let mut out = Vec::with_capacity(m * m);
    for y in 0..m {
        for x in 0..m {
            let (x0, y0) = ((x * 2).min(n - 1), (y * 2).min(n - 1));
            let (x1, y1) = ((x * 2 + 1).min(n - 1), (y * 2 + 1).min(n - 1));
            out.push(f([
                src[y0 * n + x0],
                src[y0 * n + x1],
                src[y1 * n + x0],
                src[y1 * n + x1],
            ]));
        }
    }
    out
}

impl TerrainMaps {
    pub fn build(t: &forest_terrain::Terrain) -> Self {
        let n = t.size as usize;
        let h = &t.heights;
        let s = t.meters_per_texel;
        let at = |x: isize, y: isize| -> f32 {
            let x = x.clamp(0, n as isize - 1) as usize;
            let y = y.clamp(0, n as isize - 1) as usize;
            h[y * n + x]
        };

        // Summed-area table 做 cavity AO 的區域平均。
        let mut sat = vec![0f64; (n + 1) * (n + 1)];
        for y in 0..n {
            let mut row = 0f64;
            for x in 0..n {
                row += h[y * n + x] as f64;
                sat[(y + 1) * (n + 1) + x + 1] = sat[y * (n + 1) + x + 1] + row;
            }
        }
        let mean = |x: usize, y: usize, r: usize| -> f32 {
            let x0 = x.saturating_sub(r);
            let y0 = y.saturating_sub(r);
            let x1 = (x + r + 1).min(n);
            let y1 = (y + r + 1).min(n);
            let w = n + 1;
            let sum = sat[y1 * w + x1] - sat[y0 * w + x1] - sat[y1 * w + x0] + sat[y0 * w + x0];
            (sum / ((x1 - x0) * (y1 - y0)) as f64) as f32
        };
        let r_small = (6.0 / s).round().max(1.0) as usize;
        let r_large = (24.0 / s).round().max(2.0) as usize;

        let mut normals = Vec::with_capacity(n * n);
        for y in 0..n {
            for x in 0..n {
                let (xi, yi) = (x as isize, y as isize);
                let dx = (at(xi + 1, yi) - at(xi - 1, yi)) / (2.0 * s);
                let dy = (at(xi, yi + 1) - at(xi, yi - 1)) / (2.0 * s);
                let nrm = Vec3::new(-dx, -dy, 1.0).normalize();
                let hc = h[y * n + x];
                let occ = (mean(x, y, r_small) - hc).max(0.0) * 0.06
                    + (mean(x, y, r_large) - hc).max(0.0) * 0.015;
                // Vertical height residuals exaggerate occlusion on cliffs. Convert
                // to distance along the receiving surface normal first.
                let ao = 1.0 - (occ * nrm.z).clamp(0.0, 0.6);
                normals.push([nrm.x, nrm.y, nrm.z, ao]);
            }
        }

        let levels = mip_count(t.size) as usize;
        let mut height_mips = vec![h.clone()];
        let mut normal_mips = vec![normals];
        let mut mask_mips = vec![t.scatter_masks.clone()];
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let layer = |v: &Vec<f32>, i: usize| v.get(i).copied().unwrap_or(0.0);
        let aux0: Vec<[u8; 4]> = (0..n * n)
            .map(|i| {
                [
                    q(layer(&t.moisture, i)),
                    q(layer(&t.channels, i)),
                    q(layer(&t.clearing_openness, i)),
                    q(layer(&t.vegetation_slopes, i) / std::f32::consts::FRAC_PI_2),
                ]
            })
            .collect();
        let mut aux_mips = vec![aux0];
        let mut character_mips: Vec<Vec<u8>> = vec![
            (0..n * n)
                .map(|i| q(layer(&t.forest_character, i)))
                .collect(),
        ];
        let mut m = n;
        for _ in 1..levels {
            let hp = downsample(height_mips.last().unwrap(), m, |v| {
                (v[0] + v[1] + v[2] + v[3]) * 0.25
            });
            let np = downsample(normal_mips.last().unwrap(), m, |v| {
                let mut o = [0.0f32; 4];
                for c in v {
                    for k in 0..4 {
                        o[k] += c[k] * 0.25;
                    }
                }
                let l = Vec3::new(o[0], o[1], o[2]).normalize_or(Vec3::Z);
                [l.x, l.y, l.z, o[3]]
            });
            let avg4 = |v: [[u8; 4]; 4]| {
                let mut o = [0u8; 4];
                for (k, item) in o.iter_mut().enumerate() {
                    let sum: u32 = v.iter().map(|c| c[k] as u32).sum();
                    *item = ((sum + 2) / 4) as u8;
                }
                o
            };
            let mp = downsample(mask_mips.last().unwrap(), m, avg4);
            aux_mips.push(downsample(aux_mips.last().unwrap(), m, avg4));
            character_mips.push(downsample(character_mips.last().unwrap(), m, |v| {
                ((v.iter().map(|&c| c as u32).sum::<u32>() + 2) / 4) as u8
            }));
            height_mips.push(hp);
            normal_mips.push(np);
            mask_mips.push(mp);
            m = (m / 2).max(1);
        }
        Self {
            size: t.size,
            height_mips,
            normal_mips,
            mask_mips,
            aux_mips,
            character_mips,
        }
    }
}

/// f32 → IEEE half（截斷捨入；本用途精度足夠）。
pub fn f32_to_f16(x: f32) -> u16 {
    let b = x.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32 - 127 + 15;
    let mant = b & 0x7f_ffff;
    if exp <= 0 {
        if exp < -10 {
            return sign;
        }
        let m = (mant | 0x80_0000) >> (14 - exp) as u32;
        return sign | m as u16;
    }
    if exp >= 31 {
        return sign | 0x7c00;
    }
    sign | ((exp as u16) << 10) | ((mant >> 13) as u16)
}

// ---------------------------------------------------------------------------
// GPU 端地形資料（給其他 pass 共用，例如 GPU 散佈要讀高度與遮罩）
// ---------------------------------------------------------------------------

pub struct TerrainGpu {
    pub trail: crate::trail::Trail,
    pub trail_view: wgpu::TextureView,
    /// Rg16Float：(等效海拔修正 m, 草原場 0..1)，見 `zones.rs`。用 `height_sampler` 取樣。
    pub zone_view: wgpu::TextureView,
    /// 地形 z = 0 的海拔（公尺）。
    pub base_elevation: f32,
    pub size: u32,
    pub meters_per_texel: f32,
    pub extent: f32,
    pub min_height: f32,
    pub max_height: f32,
    /// Per-32m-tile [min_z, max_z] height bounds (with 1-texel apron) for fast 3D vegetation tile culling.
    pub tile_grid: u32,
    pub tile_z_bounds: Vec<[f32; 2]>,
    /// R32Float，完整 mip chain，公尺。uv = (world / m_per_texel + 0.5) / size。
    pub height: wgpu::Texture,
    banks: wgpu::Texture,
    pub banks_view: wgpu::TextureView,
    water_depth: wgpu::Texture,
    /// RG32Float: routed depth in metres, horizontal speed in m/s.
    pub water_depth_view: wgpu::TextureView,
    pub exposure_view: wgpu::TextureView,
    pub height_view: wgpu::TextureView,
    /// Rgba16Float：xyz 法線（世界空間），w = cavity AO。
    pub normal: wgpu::Texture,
    pub normal_view: wgpu::TextureView,
    /// Rgba8Unorm：`forest_terrain::Terrain::scatter_masks`（樹、灌木、草、裸地）。
    pub masks: wgpu::Texture,
    pub masks_view: wgpu::TextureView,
    /// Rgba8Unorm：(濕度, 河道, 空地, 植被坡度 / (π/2))，見 [`TerrainMaps::aux_mips`]。
    pub aux: wgpu::Texture,
    pub aux_view: wgpu::TextureView,
    /// R8Unorm：林相色塊（幾百公尺的斑塊，樹冠色調用）。
    pub character: wgpu::Texture,
    pub character_view: wgpu::TextureView,
    /// 線性 + MirrorRepeat（高度取樣）。
    pub height_sampler: wgpu::Sampler,
    /// 各向異性 + MirrorRepeat（材質取樣）。
    pub material_sampler: wgpu::Sampler,
}

impl TerrainGpu {
    pub fn tile_z_range(&self, tx: i32, ty: i32) -> [f32; 2] {
        if self.tile_grid == 0 || self.tile_z_bounds.is_empty() {
            return [self.min_height, self.max_height];
        }
        let x = tx.clamp(0, self.tile_grid as i32 - 1) as usize;
        let y = ty.clamp(0, self.tile_grid as i32 - 1) as usize;
        self.tile_z_bounds[y * self.tile_grid as usize + x]
    }
    /// Upload depth with zero flow for callers without routed velocity data.
    pub fn upload_water_depth(&self, gpu: &Gpu, depth: &[f32]) {
        self.upload_water_channels(gpu, depth, None);
    }
    /// Runtime RG32Float: depth (m), horizontal speed (m/s). Source data is unchanged.
    pub fn upload_water_flow(&self, gpu: &Gpu, depth: &[f32], velocity: &[[f32; 2]]) {
        assert_eq!(depth.len(), velocity.len());
        self.upload_water_channels(gpu, depth, Some(velocity));
    }
    fn upload_water_channels(&self, gpu: &Gpu, depth: &[f32], velocity: Option<&[[f32; 2]]>) {
        assert_eq!(depth.len(), (self.size * self.size) as usize);
        // A bounded row slab avoids another full-resolution CPU copy.
        let stride = self.size as usize;
        for (slab, values) in depth.chunks(stride * 32).enumerate() {
            let start = slab * stride * 32;
            let packed: Vec<[f32; 2]> = values
                .iter()
                .enumerate()
                .map(|(i, &d)| {
                    let speed = velocity.map_or(0.0, |v| v[start + i][0].hypot(v[start + i][1]));
                    [d, speed]
                })
                .collect();
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: (slab * 32) as u32,
                        z: 0,
                    },
                    ..self.water_depth.as_image_copy()
                },
                bytemuck::cast_slice(&packed),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.size * 8),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: self.size,
                    height: (values.len() / stride) as u32,
                    depth_or_array_layers: 1,
                },
            );
        }
    }
    pub fn upload_banks(&self, gpu: &Gpu, banks: &[[u8; 4]]) {
        assert_eq!(banks.len(), (self.size * self.size) as usize);
        gpu.queue.write_texture(
            self.banks.as_image_copy(),
            bytemuck::cast_slice(banks),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(self.size * 4),
                rows_per_image: Some(self.size),
            },
            self.banks.size(),
        );
    }
    pub fn new(
        gpu: &Gpu,
        t: &forest_terrain::Terrain,
        maps: &TerrainMaps,
        trail: crate::trail::Trail,
        zones: &crate::zones::ZoneMap,
    ) -> Self {
        let device = &gpu.device;
        let levels = maps.height_mips.len() as u32;
        let make = |label, format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: t.size,
                    height: t.size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: levels,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let height = make("terrain-height", wgpu::TextureFormat::R32Float);
        let normal = make("terrain-normal", wgpu::TextureFormat::Rgba16Float);
        let masks = make("terrain-masks", wgpu::TextureFormat::Rgba8Unorm);
        let aux = make("terrain-aux", wgpu::TextureFormat::Rgba8Unorm);
        let character = make("terrain-character", wgpu::TextureFormat::R8Unorm);
        let upload = |tex: &wgpu::Texture, level: u32, bytes: &[u8], bpp: u32| {
            let w = (t.size >> level).max(1);
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: tex,
                    mip_level: level,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * bpp),
                    rows_per_image: Some(w),
                },
                wgpu::Extent3d {
                    width: w,
                    height: w,
                    depth_or_array_layers: 1,
                },
            );
        };
        for l in 0..levels as usize {
            upload(
                &height,
                l as u32,
                bytemuck::cast_slice(&maps.height_mips[l]),
                4,
            );
            let half: Vec<u16> = maps.normal_mips[l]
                .iter()
                .flat_map(|v| v.map(f32_to_f16))
                .collect();
            upload(&normal, l as u32, bytemuck::cast_slice(&half), 8);
            upload(
                &masks,
                l as u32,
                bytemuck::cast_slice(&maps.mask_mips[l]),
                4,
            );
            upload(&aux, l as u32, bytemuck::cast_slice(&maps.aux_mips[l]), 4);
            upload(&character, l as u32, &maps.character_mips[l], 1);
        }
        let mirror = wgpu::AddressMode::MirrorRepeat;
        let height_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("terrain-height"),
            address_mode_u: mirror,
            address_mode_v: mirror,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let material_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("terrain-material"),
            address_mode_u: mirror,
            address_mode_v: mirror,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 16,
            ..Default::default()
        });
        let layer_texture = |label, format| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: t.size,
                    height: t.size,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let water_depth = layer_texture("water-depth-speed", wgpu::TextureFormat::Rg32Float);
        let banks = layer_texture("water-banks", wgpu::TextureFormat::Rgba8Unorm);
        let exposure = layer_texture("mountain-exposure", wgpu::TextureFormat::Rg8Unorm);
        let layers = forest_terrain::mountain::exposure_layers(t);
        gpu.queue.write_texture(
            exposure.as_image_copy(),
            bytemuck::cast_slice(&layers),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(t.size * 2),
                rows_per_image: Some(t.size),
            },
            exposure.size(),
        );
        let (min_height, max_height) = t
            .heights
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
        let extent = t.extent_m();
        let tile_m = crate::vegetation::species::TILE_SIZE;
        let tile_grid = (extent / tile_m).ceil().max(1.0) as u32;
        let n = t.size as usize;
        let inv_s = 1.0 / t.meters_per_texel.max(1e-4);
        let mut tile_z_bounds = vec![[min_height, max_height]; (tile_grid * tile_grid) as usize];
        if n > 0 {
            for ty in 0..tile_grid as usize {
                let y0 = ((ty as f32 * tile_m * inv_s).floor() as isize - 1)
                    .clamp(0, n as isize - 1) as usize;
                let y1 = ((((ty + 1) as f32) * tile_m * inv_s).ceil() as isize + 1)
                    .clamp(0, n as isize - 1) as usize;
                for tx in 0..tile_grid as usize {
                    let x0 = ((tx as f32 * tile_m * inv_s).floor() as isize - 1)
                        .clamp(0, n as isize - 1) as usize;
                    let x1 = ((((tx + 1) as f32) * tile_m * inv_s).ceil() as isize + 1)
                        .clamp(0, n as isize - 1) as usize;
                    let mut lo = f32::MAX;
                    let mut hi = f32::MIN;
                    for y in y0..=y1 {
                        let row = &t.heights[y * n + x0..=y * n + x1];
                        for &h in row {
                            lo = lo.min(h);
                            hi = hi.max(h);
                        }
                    }
                    tile_z_bounds[ty * tile_grid as usize + tx] = [lo, hi];
                }
            }
        }
        Self {
            banks_view: banks.create_view(&Default::default()),
            water_depth_view: water_depth.create_view(&Default::default()),
            water_depth,
            exposure_view: exposure.create_view(&Default::default()),
            banks,
            trail_view: trail.upload(gpu),
            trail,
            zone_view: zones.upload(gpu),
            base_elevation: zones.base_elevation,
            size: t.size,
            meters_per_texel: t.meters_per_texel,
            extent,
            min_height,
            max_height,
            tile_grid,
            tile_z_bounds,
            height_view: height.create_view(&Default::default()),
            normal_view: normal.create_view(&Default::default()),
            masks_view: masks.create_view(&Default::default()),
            aux_view: aux.create_view(&Default::default()),
            character_view: character.create_view(&Default::default()),
            character,
            aux,
            height,
            normal,
            masks,
            height_sampler,
            material_sampler,
        }
    }
}

// ---------------------------------------------------------------------------
// CDLOD 四元樹
// ---------------------------------------------------------------------------

/// 一個視角的選擇結果。`quads` 的 `origin` 是四分之一區塊的角落，`size` 是父節點大小
/// （格距 = size / GRID_N），以四分之一 index buffer 繪製。
#[derive(Default, Debug)]
pub struct Selection {
    pub full: Vec<TerrainNodeGpu>,
    pub quads: Vec<TerrainNodeGpu>,
    detail: [Vec<TerrainNodeGpu>; MICRO_GRIDS],
}

impl Selection {
    pub fn clear(&mut self) {
        self.full.clear();
        self.quads.clear();
        self.detail.iter_mut().for_each(Vec::clear);
    }

    pub fn len(&self) -> usize {
        self.full.len() + self.quads.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

pub struct TerrainLod {
    pub leaf_size: f32,
    pub top_level: u32,
    pub extent: f32,
    /// 第 L 層的選擇半徑（公尺）= lod_ratio * leaf_size * 2^L。
    pub ranges: Vec<f32>,
    minmax: Vec<Vec<[f32; 2]>>,
    cells: Vec<usize>,
    global: [f32; 2],
    /// Leaf tiles touching the water corridor, including a one-tile apron.
    water_tiles: Vec<bool>,
}

impl TerrainLod {
    pub fn new(t: &forest_terrain::Terrain, lod_ratio: f32) -> Self {
        let n = t.size as usize;
        let leaf_texels = GRID_N as usize;
        let mut top_level = 0u32;
        while leaf_texels << top_level < n {
            top_level += 1;
        }
        let leaf_size = GRID_N as f32 * t.meters_per_texel;
        let mut minmax = Vec::new();
        let mut cells = Vec::new();
        for l in 0..=top_level {
            let span = leaf_texels << l;
            let c = n.div_ceil(span);
            let mut v = vec![[f32::MAX, f32::MIN]; c * c];
            if l == 0 {
                for (cy, row) in v.chunks_mut(c).enumerate() {
                    for (cx, mm) in row.iter_mut().enumerate() {
                        for y in cy * span..=((cy + 1) * span).min(n - 1) {
                            for x in cx * span..=((cx + 1) * span).min(n - 1) {
                                let h = t.heights[y * n + x];
                                mm[0] = mm[0].min(h);
                                mm[1] = mm[1].max(h);
                            }
                        }
                    }
                }
            } else {
                let prev: &Vec<[f32; 2]> = &minmax[l as usize - 1];
                let pc = cells[l as usize - 1];
                for cy in 0..c {
                    for cx in 0..c {
                        let mm = &mut v[cy * c + cx];
                        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            let (x, y) = (cx * 2 + dx, cy * 2 + dy);
                            if x < pc && y < pc {
                                let p: [f32; 2] = prev[y * pc + x];
                                mm[0] = mm[0].min(p[0]);
                                mm[1] = mm[1].max(p[1]);
                            }
                        }
                    }
                }
            }
            minmax.push(v);
            cells.push(c);
        }
        let global = minmax[top_level as usize]
            .iter()
            .fold([f32::MAX, f32::MIN], |a, b| {
                [a[0].min(b[0]), a[1].max(b[1])]
            });
        let ranges = (0..=top_level)
            .map(|l| lod_ratio * leaf_size * (1u32 << l) as f32)
            .collect();
        let c = cells[0];
        let mut water_tiles = vec![false; c * c];
        for (i, &channel) in t.channels.iter().enumerate() {
            if channel != 1.0 || t.scatter_masks[i][3] != 255 {
                continue;
            }
            let (x, y) = ((i % n) / leaf_texels, (i / n) / leaf_texels);
            for yy in y.saturating_sub(1)..=(y + 1).min(c - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(c - 1) {
                    water_tiles[yy * c + xx] = true;
                }
            }
        }
        Self {
            water_tiles,
            leaf_size,
            top_level,
            extent: t.extent_m(),
            ranges,
            minmax,
            cells,
            global,
        }
    }

    pub fn node_size(&self, level: u32) -> f32 {
        self.leaf_size * (1u32 << level) as f32
    }

    fn node_height(&self, origin: Vec2, level: u32) -> [f32; 2] {
        let size = self.node_size(level);
        let eps = 1e-3;
        if origin.x >= -eps
            && origin.y >= -eps
            && origin.x + size <= self.extent + eps
            && origin.y + size <= self.extent + eps
        {
            let c = self.cells[level as usize];
            let cx = ((origin.x / size).round() as usize).min(c - 1);
            let cy = ((origin.y / size).round() as usize).min(c - 1);
            let mm = self.minmax[level as usize][cy * c + cx];
            [mm[0] - 1.0, mm[1] + 1.0]
        } else {
            [self.global[0] - 1.0, self.global[1] + 1.0]
        }
    }

    /// True when every vertex of `n` is closer than `reach` to `cam` in 3D,
    /// the metric `far_crown_weight` uses in terrain.wgsl. A planar test
    /// misclassifies nodes below a high camera: their vertices are already
    /// lifted into the crown shell, yet they would skip the gap-cutting
    /// depth pipeline.
    pub fn node_within(&self, n: &TerrainNodeGpu, cam: Vec3, reach: f32) -> bool {
        let o = Vec2::from(n.origin);
        // Quad entries cover only half of `size`; the full square is conservative.
        let far = (cam.truncate() - o)
            .abs()
            .max((cam.truncate() - (o + Vec2::splat(n.size))).abs());
        // Quad origins sit on the half grid: floor to the containing node.
        let cell = ((o + Vec2::splat(1e-3)) / n.size).floor() * n.size;
        let [z0, z1] = self.node_height(cell, n.lod.min(self.top_level));
        let dz = (cam.z - z0).abs().max((cam.z - z1).abs());
        far.length_squared() + dz * dz < reach * reach
    }

    pub fn morph_params(&self) -> [[f32; 4]; MAX_LODS] {
        let mut m = [[0.0; 4]; MAX_LODS];
        for (l, item) in m.iter_mut().enumerate() {
            let r = self.ranges[l.min(self.ranges.len() - 1)]
                * (1u32 << l.saturating_sub(self.ranges.len() - 1)) as f32;
            let (start, end) = (r * MORPH_START, r);
            *item = [start, end, 1.0 / (end - start), 0.0];
        }
        m
    }

    /// 選出 `cam` 視角下要畫的節點（以 `planes` 剔除）。
    pub fn select(&self, cam: Vec3, planes: &[Vec4; 6], out: &mut Selection) {
        let root = self.node_size(self.top_level);
        for iy in -RINGS..=RINGS {
            for ix in -RINGS..=RINGS {
                let o = Vec2::new(ix as f32 * root, iy as f32 * root);
                self.select_node(o, self.top_level, cam, planes, out);
            }
        }
    }

    fn refine_relief(&self, cam: Vec3, planes: &[Vec4; 6], out: &mut Selection) {
        let cell = self.leaf_size / GRID_N as f32;
        // The shared relief lattice is in world metres. Other terrain formats
        // retain their original grid until a compatible lattice is available.
        if cell != 2.0 {
            return;
        }
        let Selection { full, detail, .. } = out;
        full.retain(|node| {
            if node.lod != 0 {
                return true;
            }
            let origin = Vec2::from(node.origin);
            let parent = (origin / self.leaf_size).floor() * self.leaf_size;
            if parent.min_element() < 0.0 || (parent + self.leaf_size).max_element() > self.extent {
                return true;
            }
            let parent_spacing = node.size / GRID_N as f32;
            let [z0, z1] = self.node_height(parent, 0);
            let dz = cam.z - cam.z.clamp(z0, z1);
            let local = |o: Vec2, size: f32| {
                cam.truncate()
                    .distance_squared(cam.truncate().clamp(o, o + size))
                    + dz * dz
                    < (MICRO_REACH + 1.0).powi(2)
            };
            if !local(origin, node.size) {
                return true;
            }
            let mut pending = vec![(origin, node.size)];
            while let Some((o, size)) = pending.pop() {
                if !aabb_in_frustum(planes, o.extend(z0), (o + size).extend(z1)) {
                    continue;
                }
                let near = local(o, size);
                if near && size > MICRO_TILE {
                    let half = size * 0.5;
                    for offset in [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE] {
                        pending.push((o + offset * half, half));
                    }
                } else {
                    let n = if near {
                        64
                    } else {
                        (size / parent_spacing) as u32
                    };
                    let kind = if near { MICRO_FINE } else { 0 };
                    let water = u32::from(parent_spacing < cell) << 17;
                    let grid = (n.ilog2() - 2) as usize;
                    detail[grid].push(TerrainNodeGpu {
                        origin: o.to_array(),
                        size,
                        lod: (n << 4) | kind | water,
                    });
                }
            }
            false
        });
    }

    fn select_node(
        &self,
        origin: Vec2,
        level: u32,
        cam: Vec3,
        planes: &[Vec4; 6],
        out: &mut Selection,
    ) -> bool {
        let size = self.node_size(level);
        let [z0, z1] = self.node_height(origin, level);
        let min = Vec3::new(origin.x, origin.y, z0);
        let max = Vec3::new(origin.x + size, origin.y + size, z1);
        // A planar metric keeps the morph bands independent of steep relief:
        // height AABBs can otherwise make adjacent levels morph simultaneously.
        let dist = cam
            .truncate()
            .clamp(origin, origin + Vec2::splat(size))
            .distance(cam.truncate());
        if level < self.top_level && dist > self.ranges[level as usize] {
            return false;
        }
        if !aabb_in_frustum(planes, min, max) {
            return true;
        }
        if level == 0 || dist > self.ranges[level as usize - 1] {
            // Four-by-four children retain the same 128-quad topology and
            // vs_main in both Equal passes: 64 m / 128 = 0.5 m. Selection
            // changes only outside the shader's 140 m reconstruction band,
            // where fine edge vertices lie on the original coarse edges.
            let c = self.cells[0];
            let x = (origin.x / self.leaf_size) as usize;
            let y = (origin.y / self.leaf_size) as usize;
            if level == 0
                && origin.min_element() >= 0.0
                && x < c
                && y < c
                && self.water_tiles[y * c + x]
                && cam.clamp(min, max).distance(cam) < 220.0
            {
                for dy in 0..4 {
                    for dx in 0..4 {
                        out.full.push(TerrainNodeGpu {
                            origin: (origin + Vec2::new(dx as f32, dy as f32) * size * 0.25)
                                .to_array(),
                            size: size * 0.25,
                            lod: 0,
                        });
                    }
                }
                return true;
            }
            out.full.push(TerrainNodeGpu {
                origin: origin.to_array(),
                size,
                lod: level,
            });
            return true;
        }
        let half = size * 0.5;
        for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let co = origin + Vec2::new(dx, dy) * half;
            if !self.select_node(co, level - 1, cam, planes, out) {
                // 子節點超出下一層範圍：以本層密度畫這個四分之一（原始 CDLOD 做法，保證接縫連續）。
                out.quads.push(TerrainNodeGpu {
                    origin: co.to_array(),
                    size,
                    lod: level,
                });
            }
        }
        true
    }
}

// ---------------------------------------------------------------------------
// RenderFeature
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct TerrainSettings {
    pub lod_ratio: f32,
}

impl Default for TerrainSettings {
    fn default() -> Self {
        Self { lod_ratio: 4.0 }
    }
}

pub struct TerrainFeature {
    data: Arc<TerrainGpu>,
    lod: TerrainLod,
    index_buffer: wgpu::Buffer,
    full_indices: std::ops::Range<u32>,
    quad_indices: std::ops::Range<u32>,
    shadow_full_indices: std::ops::Range<u32>,
    shadow_quad_indices: std::ops::Range<u32>,
    node_buffer: wgpu::Buffer,
    params_buffer: wgpu::Buffer,
    relief: MicroReliefGpu,
    bind_group: wgpu::BindGroup,
    floor: crate::forest_floor::ForestFloor,
    pipeline: wgpu::RenderPipeline,
    depth_pipeline: wgpu::RenderPipeline,
    /// Shading without a depth prepass (no vegetation features): ordinary depth
    /// test and write. Far crown gaps need the prepass, so the shell stays whole.
    pipeline_no_prepass: wgpu::RenderPipeline,
    /// Set by `depth`, consumed by `opaque` to pick the Equal-test pipeline.
    prepass_done: bool,
    /// T20: depth prepass for nodes reaching the far crown band (fs_depth discards
    /// silhouette gaps); nearer nodes keep the fragment-less pipeline.
    depth_far_pipeline: wgpu::RenderPipeline,
    /// Main view: leading full / quad nodes entirely inside FAR_CROWN_START.
    near_counts: [u32; 2],
    shadow_pipeline: wgpu::RenderPipeline,
    selection: Selection,
    /// 每個 view：(full 起點, full 數量, quad 起點, quad 數量)。
    view_ranges: [[u32; 4]; VIEWS],
    detail_indices: [std::ops::Range<u32>; MICRO_GRIDS],
    detail_ranges: [[std::ops::Range<u32>; MICRO_GRIDS]; 2],
}

/// `extent` × `extent` 個 quad 的三角形，頂點編號用 (n+1) 寬的完整網格。
fn grid_indices(n: u32, extent: u32) -> Vec<u16> {
    let mut idx = Vec::with_capacity((extent * extent * 6) as usize);
    let v = |x: u32, y: u32| (y * (n + 1) + x) as u16;
    for y in 0..extent {
        for x in 0..extent {
            let (a, b, c, d) = (v(x, y), v(x + 1, y), v(x, y + 1), v(x + 1, y + 1));
            // 交替對角線，讓三角形方向對稱。
            if (x + y) % 2 == 0 {
                idx.extend_from_slice(&[a, b, d, a, d, c]);
            } else {
                idx.extend_from_slice(&[a, b, c, b, d, c]);
            }
        }
    }
    idx
}

impl TerrainFeature {
    /// Depth before vegetation, then shade only the terrain pixels still visible.
    pub fn depth(&mut self, ctx: &mut FrameCtx) {
        self.prepass_done = true;
        let ts = ctx.timer.render_writes("terrain:depth");
        let mut pass = ctx.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("terrain:depth"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &ctx.targets.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: ts,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &ctx.shared.frame_bind_group, &[]);
        pass.set_bind_group(2, &self.floor.group, &[]);
        let [fs, fc, qs, qc] = self.view_ranges[0];
        let [nf, nq] = [self.near_counts[0].min(fc), self.near_counts[1].min(qc)];
        pass.set_bind_group(1, &self.bind_group, &[]);
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint16);
        for (pipeline, f, q) in [
            (&self.depth_pipeline, fs..fs + nf, qs..qs + nq),
            (&self.depth_far_pipeline, fs + nf..fs + fc, qs + nq..qs + qc),
        ] {
            if f.is_empty() && q.is_empty() {
                continue;
            }
            pass.set_pipeline(pipeline);
            if !f.is_empty() {
                pass.draw_indexed(self.full_indices.clone(), 0, f);
            }
            if !q.is_empty() {
                pass.draw_indexed(self.quad_indices.clone(), 0, q);
            }
        }
        pass.set_pipeline(&self.depth_pipeline);
        self.draw_detail(&mut pass, 0);
    }

    pub fn set_open_site_reach(&mut self, gpu: &Gpu, metres: f32) {
        self.floor.set_open_site_reach(gpu, metres);
    }

    pub fn load_forest_floor(&mut self, gpu: &Gpu, baked: &std::path::Path) -> anyhow::Result<()> {
        self.floor.load(gpu, baked)
    }

    pub fn new(
        gpu: &Gpu,
        shared: &Shared,
        t: &forest_terrain::Terrain,
        data: Arc<TerrainGpu>,
        settings: TerrainSettings,
    ) -> Self {
        use wgpu::util::DeviceExt;
        let device = &gpu.device;
        let lod = TerrainLod::new(t, settings.lod_ratio);
        let mut indices = grid_indices(GRID_N, GRID_N);
        let full_indices = 0..indices.len() as u32;
        indices.extend(grid_indices(GRID_N, GRID_N / 2));
        let quad_indices = full_indices.end..indices.len() as u32;
        let shadow_start = indices.len() as u32;
        indices.extend(grid_indices(SHADOW_GRID_N, SHADOW_GRID_N));
        let shadow_full_indices = shadow_start..indices.len() as u32;
        let shadow_quad_start = indices.len() as u32;
        indices.extend(grid_indices(SHADOW_GRID_N, SHADOW_GRID_N / 2));
        let shadow_quad_indices = shadow_quad_start..indices.len() as u32;
        let detail_indices = std::array::from_fn(|i| {
            let n = 4 << i;
            let start = indices.len() as u32;
            indices.extend(grid_indices(n, n));
            start..indices.len() as u32
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("terrain-indices"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let node_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("terrain-nodes"),
            size: (MAX_NODES_PER_VIEW * VIEWS * size_of::<TerrainNodeGpu>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let relief = MicroReliefGpu::new(Default::default());
        let params = TerrainParamsGpu {
            grid: [
                GRID_N as f32,
                1.0 / GRID_N as f32,
                t.size as f32,
                t.meters_per_texel,
            ],
            morph: lod.morph_params(),
            micro: relief,
        };
        let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("terrain-params"),
            contents: bytemuck::bytes_of(&params),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let vf = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let tex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: vf,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let samp = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: vf,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("terrain-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: vf,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: vf,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex(2),
                tex(3),
                tex(4),
                samp(5),
                samp(6),
                tex(7),
                tex(8),
                tex(9),
                tex(10),
                tex(11),
                tex(12),
                tex(13),
            ],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("terrain-bg"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: node_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&data.height_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&data.normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&data.masks_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&data.height_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::Sampler(&data.material_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&data.aux_view),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&data.character_view),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(&data.zone_view),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(&data.banks_view),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: wgpu::BindingResource::TextureView(&data.exposure_view),
                },
                wgpu::BindGroupEntry {
                    binding: 12,
                    resource: wgpu::BindingResource::TextureView(&data.water_depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 13,
                    resource: wgpu::BindingResource::TextureView(&data.trail_view),
                },
            ],
        });

        let module = shaders::module(device, "terrain", &shaders::terrain());
        let floor = crate::forest_floor::ForestFloor::new(gpu);
        let main_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terrain"),
            bind_group_layouts: &[
                Some(&shared.frame_layout),
                Some(&layout),
                Some(&floor.layout),
            ],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain"),
            layout: Some(&main_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            // T20: the depth prepass owns far-crown silhouette discards; shading
            // tests Equal against it, so fs_main never discards and keeps early-Z.
            depth_stencil: Some(wgpu::DepthStencilState {
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Equal),
                ..shared.opaque_depth_state()
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &crate::frame::OPAQUE_TARGETS,
            }),
            multiview_mask: None,
            cache: None,
        });
        let pipeline_no_prepass = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain:no-prepass"),
            layout: Some(&main_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(shared.opaque_depth_state()),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &crate::frame::OPAQUE_TARGETS,
            }),
            multiview_mask: None,
            cache: None,
        });
        let depth_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain:depth"),
            layout: Some(&main_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(shared.opaque_depth_state()),
            multisample: Default::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        let depth_far_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain:depth-far"),
            layout: Some(&main_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(shared.opaque_depth_state()),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_depth"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            multiview_mask: None,
            cache: None,
        });
        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terrain-shadow"),
            bind_group_layouts: &[
                Some(&shared.shadow_pass_layout),
                Some(&layout),
                Some(&floor.layout),
            ],
            immediate_size: 0,
        });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain-shadow"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                unclipped_depth: shared.unclipped_depth,
                ..Default::default()
            },
            depth_stencil: Some(shared.shadow_depth_state()),
            multisample: Default::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });

        Self {
            data,
            lod,
            index_buffer,
            full_indices,
            quad_indices,
            shadow_full_indices,
            shadow_quad_indices,
            node_buffer,
            params_buffer,
            relief,
            bind_group,
            floor,
            pipeline,
            depth_pipeline,
            pipeline_no_prepass,
            prepass_done: false,
            depth_far_pipeline,
            near_counts: [0; 2],
            shadow_pipeline,
            selection: Selection::default(),
            view_ranges: [[0; 4]; VIEWS],
            detail_indices,
            detail_ranges: Default::default(),
        }
    }

    pub(crate) fn set_relief(
        &mut self,
        gpu: &Gpu,
        tuning: crate::tuning::MicroReliefTuning,
    ) -> bool {
        let relief = MicroReliefGpu::new(tuning);
        if self.relief == relief {
            return false;
        }
        self.relief = relief;
        gpu.queue.write_buffer(
            &self.params_buffer,
            std::mem::offset_of!(TerrainParamsGpu, micro) as u64,
            bytemuck::bytes_of(&relief),
        );
        true
    }

    pub fn data(&self) -> &Arc<TerrainGpu> {
        &self.data
    }

    /// 上一幀主視角畫了幾個節點。
    pub fn main_node_count(&self) -> u32 {
        self.view_ranges[0][1] + self.view_ranges[0][3]
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>, view: usize) {
        self.draw_ranges(
            pass,
            view,
            self.full_indices.clone(),
            self.quad_indices.clone(),
        );
        self.draw_detail(pass, view);
    }

    fn draw_detail(&self, pass: &mut wgpu::RenderPass<'_>, view: usize) {
        // draw_ranges may have returned before binding if every visible node
        // was refined.
        let ranges = &self.detail_ranges[view];
        if ranges.iter().all(std::ops::Range::is_empty) {
            return;
        }
        pass.set_bind_group(1, &self.bind_group, &[]);
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint16);
        for (indices, instances) in self.detail_indices.iter().zip(ranges) {
            if !instances.is_empty() {
                pass.draw_indexed(indices.clone(), 0, instances.clone());
            }
        }
    }

    fn draw_ranges(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        view: usize,
        full: std::ops::Range<u32>,
        quad: std::ops::Range<u32>,
    ) {
        let [fs, fc, qs, qc] = self.view_ranges[view];
        if fc + qc == 0 {
            return;
        }
        pass.set_bind_group(1, &self.bind_group, &[]);
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint16);
        if fc > 0 {
            pass.draw_indexed(full, 0, fs..fs + fc);
        }
        if qc > 0 {
            pass.draw_indexed(quad, 0, qs..qs + qc);
        }
    }
}

impl RenderFeature for TerrainFeature {
    fn name(&self) -> &str {
        "terrain"
    }

    fn stats(&self, out: &mut Vec<(String, f64)>) {
        let [_, fc, _, qc] = self.view_ranges[0];
        out.push(("terrain_nodes_main".into(), (fc + qc) as f64));
        let shadow: u32 = self.view_ranges[1..].iter().map(|r| r[1] + r[3]).sum();
        out.push(("terrain_nodes_shadow".into(), shadow as f64));
        let detail = |view: usize| {
            self.detail_ranges[view]
                .iter()
                .map(|r| r.len() as u32)
                .sum::<u32>()
        };
        let tris = (fc as u64 * 4 + qc as u64) * (GRID_N * GRID_N / 2) as u64
            + self.detail_ranges[0]
                .iter()
                .zip(&self.detail_indices)
                .map(|(nodes, indices)| (nodes.len() * indices.len() / 3) as u64)
                .sum::<u64>();
        out.push(("terrain_detail_nodes".into(), detail(0) as f64));
        out.push(("terrain_triangles_main".into(), tris as f64));
    }

    fn prepare(&mut self, ctx: &mut FrameCtx) {
        let cam = ctx.view.camera.position;
        let node_bytes = size_of::<TerrainNodeGpu>() as u64;
        for v in 0..VIEWS {
            let planes = if v == 0 {
                ctx.view.frustum
            } else {
                ctx.view.cascades[v - 1].planes
            };
            self.selection.clear();
            self.lod.select(cam, &planes, &mut self.selection);
            if v < self.detail_ranges.len() && self.relief.cull()[0] > 0.0 {
                self.lod.refine_relief(cam, &planes, &mut self.selection);
            }
            if v == 0 {
                // Near-first: only nodes reaching the crown band need fs_depth.
                let reach = FAR_CROWN_START;
                let lod = &self.lod;
                let near = |n: &TerrainNodeGpu| lod.node_within(n, cam, reach);
                self.selection.full.sort_by_key(|n| !near(n));
                self.selection.quads.sort_by_key(|n| !near(n));
                let nf = self.selection.full.iter().take_while(|n| near(n)).count();
                let nq = self.selection.quads.iter().take_while(|n| near(n)).count();
                self.near_counts = [nf as u32, nq as u32];
            }
            // 每個 view 放在固定 slot：[full..., quads...]。
            let base = v * MAX_NODES_PER_VIEW;
            let fc = self.selection.full.len().min(MAX_NODES_PER_VIEW);
            let qc = self.selection.quads.len().min(MAX_NODES_PER_VIEW - fc);
            let q = &ctx.gpu.queue;
            q.write_buffer(
                &self.node_buffer,
                base as u64 * node_bytes,
                bytemuck::cast_slice(&self.selection.full[..fc]),
            );
            q.write_buffer(
                &self.node_buffer,
                (base + fc) as u64 * node_bytes,
                bytemuck::cast_slice(&self.selection.quads[..qc]),
            );
            self.view_ranges[v] = [base as u32, fc as u32, (base + fc) as u32, qc as u32];
            if let Some(ranges) = self.detail_ranges.get_mut(v) {
                let mut offset = fc + qc;
                for (range, nodes) in ranges.iter_mut().zip(&self.selection.detail) {
                    let count = nodes.len().min(MAX_NODES_PER_VIEW - offset);
                    if count > 0 {
                        q.write_buffer(
                            &self.node_buffer,
                            (base + offset) as u64 * node_bytes,
                            bytemuck::cast_slice(&nodes[..count]),
                        );
                    }
                    *range = (base + offset) as u32..(base + offset + count) as u32;
                    offset += count;
                }
            }
        }
    }

    fn shadow(&mut self, ctx: &mut FrameCtx, cascade: u32) {
        let shared = ctx.shared;
        let mut pass = ctx.begin_shadow("shadow:terrain", cascade);
        pass.set_pipeline(&self.shadow_pipeline);
        pass.set_bind_group(0, shared.shadow_bind_group(cascade), &[]);
        pass.set_bind_group(2, &self.floor.group, &[]);
        // Nearby cut banks need the same surface in the receiver and caster;
        // coarser shadow triangles otherwise cast false self-shadow on them.
        if cascade == 0 {
            self.draw(&mut pass, 1);
        } else {
            self.draw_ranges(
                &mut pass,
                1 + cascade as usize,
                self.shadow_full_indices.clone(),
                self.shadow_quad_indices.clone(),
            );
        }
    }

    fn opaque(&mut self, ctx: &mut FrameCtx) {
        let shared = ctx.shared;
        let mut pass = ctx.begin_opaque("terrain");
        let pipeline = if std::mem::take(&mut self.prepass_done) {
            &self.pipeline
        } else {
            &self.pipeline_no_prepass
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &shared.frame_bind_group, &[]);
        pass.set_bind_group(2, &self.floor.group, &[]);
        self.draw(&mut pass, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, frustum_planes};

    fn small_terrain() -> forest_terrain::Terrain {
        forest_terrain::generate(&forest_terrain::TerrainParams {
            size: 256,
            meters_per_texel: 1.0,
            relief_m: 220.0,
            ..Default::default()
        })
    }

    #[test]
    fn gpu_structs_match_wgsl() {
        let src = crate::shaders::terrain();
        let (size, m) = crate::shaders::wgsl_struct_layout(&src, "TerrainNode");
        assert_eq!(size as usize, size_of::<TerrainNodeGpu>());
        assert_eq!(m[0], ("origin".into(), 0));
        assert_eq!(
            m[1],
            (
                "size".into(),
                std::mem::offset_of!(TerrainNodeGpu, size) as u32
            )
        );
        assert_eq!(
            m[2],
            (
                "lod".into(),
                std::mem::offset_of!(TerrainNodeGpu, lod) as u32
            )
        );
        let (size, m) = crate::shaders::wgsl_struct_layout(&src, "TerrainParams");
        assert_eq!(size as usize, size_of::<TerrainParamsGpu>());
        assert!(m.contains(&(
            "micro".into(),
            std::mem::offset_of!(TerrainParamsGpu, micro) as u32
        )));
        let (size, fields) = crate::shaders::wgsl_struct_layout(&src, "MicroRelief");
        assert_eq!(size as usize, size_of::<MicroReliefGpu>());
        assert_eq!(fields, [("layers".into(), 0), ("shape".into(), 16)]);
        assert_eq!(
            m[1],
            (
                "morph".into(),
                std::mem::offset_of!(TerrainParamsGpu, morph) as u32
            )
        );
    }

    #[test]
    fn f16_roundtrip() {
        assert_eq!(f32_to_f16(1.0), 0x3c00);
        assert_eq!(f32_to_f16(-2.0), 0xc000);
        assert_eq!(f32_to_f16(0.0), 0);
        assert_eq!(f32_to_f16(0.5), 0x3800);
        assert_eq!(f32_to_f16(1.0e6), 0x7c00);
    }

    #[test]
    fn steep_surface_cavity_is_measured_along_its_normal() {
        let mut t = forest_terrain::generate(&forest_terrain::TerrainParams {
            size: 64,
            meters_per_texel: 1.0,
            relief_m: 0.0,
            ..Default::default()
        });
        // A shallow groove on a steep plane, not a deep horizontal pit.
        for (i, h) in t.heights.iter_mut().enumerate() {
            *h = 4.0 * (i % 64) as f32 + 0.8 * ((i / 64) as f32 - 32.0).abs();
        }
        let m = TerrainMaps::build(&t);
        let ao = m.normal_mips[0][32 * 64 + 32][3];
        assert!(
            ao > 0.9,
            "shallow cliff groove has excessive cavity occlusion: {ao}"
        );
    }

    #[test]
    fn maps_have_full_mip_chain() {
        let t = small_terrain();
        let m = TerrainMaps::build(&t);
        assert_eq!(m.height_mips.len(), 9);
        assert_eq!(m.height_mips.last().unwrap().len(), 1);
        for n in &m.normal_mips[0] {
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            assert!((l - 1.0).abs() < 1e-3 && n[2] > 0.0);
            assert!((0.39..=1.0).contains(&n[3]));
        }
    }

    /// Nodes classified near skip the gap-cutting depth pipeline, so none of
    /// their vertices may reach the 3D distance where the crown shell starts.
    #[test]
    fn near_nodes_stay_inside_the_3d_crown_distance() {
        let t = small_terrain();
        let lod = TerrainLod::new(&t, TerrainSettings::default().lod_ratio);
        let all = [Vec4::new(0.0, 0.0, 0.0, 1.0); 6];
        let top = t.heights.iter().copied().fold(f32::MIN, f32::max);
        let reach = 560.0;
        let cam = Vec3::new(10.0, 10.0, top + 300.0);
        let mut sel = Selection::default();
        lod.select(cam, &all, &mut sel);
        let mut near = 0;
        for (n, quad) in sel
            .full
            .iter()
            .map(|n| (n, false))
            .chain(sel.quads.iter().map(|n| (n, true)))
        {
            let o = Vec2::from(n.origin);
            let side = if quad { n.size * 0.5 } else { n.size };
            if o.min_element() < 0.0 || (o + side).max_element() > t.extent_m() {
                continue;
            }
            if lod.node_within(n, cam, reach) {
                near += 1;
                for iy in 0..=8 {
                    for ix in 0..=8 {
                        let p = o + Vec2::new(ix as f32, iy as f32) * side / 8.0;
                        let d = cam.distance(p.extend(t.height_at(p.x, p.y)));
                        assert!(d < reach, "near node reaches {d} m");
                    }
                }
            }
        }
        assert!(near > 0, "test camera classifies no node as near");
        // The old planar rule: a node straight below a high camera counted as
        // near although all of its vertices are beyond the reach.
        let below = sel.full.iter().find(|n| n.origin == [0.0, 0.0]).unwrap();
        let high = Vec3::new(10.0, 10.0, top + reach + 1.0);
        let planar = (Vec2::from(below.origin) + below.size * 0.5).distance(high.truncate())
            + below.size * std::f32::consts::FRAC_1_SQRT_2;
        assert!(planar < reach && !lod.node_within(below, high, reach));
    }

    /// 選出的節點互不重疊且完整覆蓋所有鏡像圈（不做剔除時）。
    #[test]
    fn selection_covers_without_overlap() {
        let t = small_terrain();
        let lod = TerrainLod::new(&t, TerrainSettings::default().lod_ratio);
        let all = [Vec4::new(0.0, 0.0, 0.0, 1.0); 6];
        let mut sel = Selection::default();
        let cam = Vec3::new(40.0, 60.0, 120.0);
        lod.select(cam, &all, &mut sel);
        assert!(!sel.quads.is_empty());
        let area: f32 = sel.full.iter().map(|n| n.size * n.size).sum::<f32>()
            + sel
                .quads
                .iter()
                .map(|n| n.size * n.size * 0.25)
                .sum::<f32>();
        // 以實際覆蓋範圍表示每個繪製單位：(origin, 邊長, lod)。
        let nodes: Vec<_> = sel
            .full
            .iter()
            .map(|n| (Vec2::from(n.origin), n.size, n.lod))
            .chain(
                sel.quads
                    .iter()
                    .map(|n| (Vec2::from(n.origin), n.size * 0.5, n.lod)),
            )
            .collect();
        let side = lod.node_size(lod.top_level) * (2 * RINGS + 1) as f32;
        assert!(
            (area - side * side).abs() < 1.0,
            "面積 {area} vs {}",
            side * side
        );
        // 細節遞減：靠近相機的節點較小。
        let near = nodes
            .iter()
            .min_by(|a, b| {
                let da = a.0.distance(cam.truncate());
                let db = b.0.distance(cam.truncate());
                da.total_cmp(&db)
            })
            .unwrap();
        assert_eq!(near.2, 0);
        // 相鄰層級最多差 1（CDLOD 條件）：檢查共享邊的節點。
        for a in &nodes {
            for b in &nodes {
                let touch = a.0.x <= b.0.x + b.1
                    && b.0.x <= a.0.x + a.1
                    && a.0.y <= b.0.y + b.1
                    && b.0.y <= a.0.y + a.1;
                if touch {
                    assert!(a.2.abs_diff(b.2) <= 1, "{a:?} 與 {b:?} 層級差太多");
                }
            }
        }
    }

    #[test]
    fn near_water_subdivision_is_local_and_keeps_partition_coverage() {
        let mut t = forest_terrain::generate(&forest_terrain::TerrainParams {
            size: 512,
            meters_per_texel: 2.0,
            relief_m: 0.0,
            ..Default::default()
        });
        let i = 128 * 512 + 128;
        t.channels[i] = 1.0;
        t.scatter_masks[i][3] = 255;
        let lod = TerrainLod::new(&t, 4.0);
        let all = [Vec4::new(0.0, 0.0, 0.0, 1.0); 6];
        for (cam, fine) in [
            (Vec3::new(256.0, 256.0, 5.0), true),
            (Vec3::new(256.0, 256.0, 900.0), false),
        ] {
            let mut sel = Selection::default();
            lod.select(cam, &all, &mut sel);
            let children: Vec<_> = sel.full.iter().filter(|n| n.size < lod.leaf_size).collect();
            assert_eq!(!children.is_empty(), fine);
            for n in children {
                assert_eq!(n.size / GRID_N as f32, 0.5);
            }
            let area: f32 = sel
                .full
                .iter()
                .filter(|n| {
                    n.origin[0] >= 0.0
                        && n.origin[1] >= 0.0
                        && n.origin[0] + n.size <= t.extent_m()
                        && n.origin[1] + n.size <= t.extent_m()
                })
                .map(|n| n.size * n.size)
                .sum();
            // This small fixture selects full leaves throughout the domain.
            assert_eq!(area, t.extent_m().powi(2));
        }
    }

    #[test]
    fn micro_tiles_partition_the_surface_across_water_and_land() {
        let mut t = forest_terrain::generate(&forest_terrain::TerrainParams {
            size: 512,
            meters_per_texel: 2.0,
            relief_m: 0.0,
            ..Default::default()
        });
        t.channels[0] = 1.0;
        t.scatter_masks[0][3] = 255;
        let lod = TerrainLod::new(&t, 4.0);
        let all = [Vec4::W; 6];
        let mut selection = Selection::default();
        // Cross both a 0.5 m water-grid leaf and its 2 m land neighbour.
        let camera = Vec3::new(512.0, 512.0, 2.0);
        lod.select(camera, &all, &mut selection);
        let originals = selection.full.clone();
        lod.refine_relief(camera, &all, &mut selection);
        let nodes: Vec<_> = selection.detail.iter().flatten().collect();
        assert!(
            nodes
                .iter()
                .any(|n| n.lod & MICRO_FINE != 0 && n.lod & (1 << 17) != 0)
        );
        assert!(
            nodes
                .iter()
                .any(|n| n.lod & MICRO_FINE != 0 && n.lod & (1 << 17) == 0)
        );
        let area = |n: &TerrainNodeGpu| n.size * n.size;
        assert_eq!(
            originals.iter().map(area).sum::<f32>(),
            selection
                .full
                .iter()
                .chain(nodes.iter().copied())
                .map(area)
                .sum::<f32>(),
        );
        for (i, a) in nodes.iter().enumerate() {
            let a0 = Vec2::from(a.origin);
            let a1 = a0 + a.size;
            for b in &nodes[i + 1..] {
                let b0 = Vec2::from(b.origin);
                let b1 = b0 + b.size;
                assert!((a1.min(b1) - a0.max(b0)).min_element() <= 0.0);
                let (fine, coarse) = (a.lod & MICRO_FINE != 0, b.lod & MICRO_FINE == 0);
                if fine && coarse {
                    assert!(
                        camera.truncate().distance(camera.truncate().clamp(b0, b1)) >= MICRO_REACH
                    );
                }
            }
        }
        selection.clear();
        let aerial = camera.with_z(900.0);
        lod.select(aerial, &all, &mut selection);
        lod.refine_relief(aerial, &all, &mut selection);
        assert!(selection.detail.iter().all(Vec::is_empty));
    }

    #[test]
    fn frustum_culling_reduces_nodes() {
        let t = small_terrain();
        let lod = TerrainLod::new(&t, TerrainSettings::default().lod_ratio);
        let mut cam = Camera {
            position: Vec3::new(128.0, 128.0, 150.0),
            ..Default::default()
        };
        cam.look_at(Vec3::new(400.0, 128.0, 100.0));
        let planes = frustum_planes(&(cam.proj(1.6) * cam.view()));
        let all = [Vec4::new(0.0, 0.0, 0.0, 1.0); 6];
        let (mut a, mut b) = (Selection::default(), Selection::default());
        lod.select(cam.position, &planes, &mut a);
        lod.select(cam.position, &all, &mut b);
        assert!(!a.is_empty() && a.len() < b.len());
    }

    /// 無裂縫條件：差一層的相鄰單元，共用邊上的點對 L+1 而言尚未開始 morph，
    /// 對 L 而言已完全 morph（距離 ≥ R_L），兩邊頂點因此重合。
    #[test]
    fn transitions_are_crack_free() {
        let t = forest_terrain::generate(&forest_terrain::TerrainParams {
            size: 512,
            meters_per_texel: 1.0,
            relief_m: 220.0,
            ..Default::default()
        });
        let lod = TerrainLod::new(&t, TerrainSettings::default().lod_ratio);
        let all = [Vec4::new(0.0, 0.0, 0.0, 1.0); 6];
        let e = t.extent_m();
        for cam in [
            Vec3::new(200.0, 230.0, t.height_at(200.0, 230.0) + 2.0),
            Vec3::new(260.0, 140.0, t.height_at(260.0, 140.0) + 60.0),
            Vec3::new(100.0, 400.0, 500.0),
        ] {
            let mut sel = Selection::default();
            lod.select(cam, &all, &mut sel);
            let units: Vec<_> = sel
                .full
                .iter()
                .map(|n| (Vec2::from(n.origin), n.size, n.lod))
                .chain(
                    sel.quads
                        .iter()
                        .map(|n| (Vec2::from(n.origin), n.size * 0.5, n.lod)),
                )
                .filter(|u| u.0.x >= 0.0 && u.0.y >= 0.0 && u.0.x + u.1 <= e && u.0.y + u.1 <= e)
                .collect();
            let morph = lod.morph_params();
            for a in &units {
                for b in units.iter().filter(|b| b.2 == a.2 + 1) {
                    // 共用邊段（軸對齊矩形的交集退化成線段）。
                    let lo = a.0.max(b.0);
                    let hi = (a.0 + Vec2::splat(a.1)).min(b.0 + Vec2::splat(b.1));
                    if hi.x < lo.x || hi.y < lo.y || (hi.x > lo.x && hi.y > lo.y) {
                        continue;
                    }
                    for i in 0..=16 {
                        let p = lo.lerp(hi, i as f32 / 16.0);
                        let d = cam.truncate().distance(p);
                        let start_b = morph[b.2 as usize][0];
                        let end_a = morph[a.2 as usize][1];
                        assert!(
                            d < start_b,
                            "L+1 已在 morph：d={d} start={start_b} {a:?} {b:?}"
                        );
                        assert!(
                            d >= end_a * 0.999,
                            "L 尚未完全 morph：d={d} end={end_a} {a:?} {b:?}"
                        );
                    }
                }
            }
        }
    }
}
