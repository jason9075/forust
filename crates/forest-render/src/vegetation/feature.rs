//! `VegetationFeature`：把植被接進 Renderer 的幀流程。
//!
//! ```text
//! prepare: tile 散佈（只在相機跨 tile 時）→ 剔除 pass 2..5（陰影 cascade）→ pass 0（phase 1：上一幀可見者）
//! shadow(c): 畫 pass 2+c 的 indirect 命令
//! opaque: 畫 pass 0 → 建 Hi-Z → 剔除 pass 1（phase 2：其餘實例對 Hi-Z 測試、更新可見位元）→ 畫 pass 1
//! ```

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use anyhow::{Context, Result};
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

use super::gpu_types::*;
use super::library::{Layer, VegLibraryData, VegVertex};
use super::species::{TILE_SIZE, build_species};
use super::tiles::TileWindow;
use crate::frame::{FrameCtx, RenderFeature, Shared, Targets};
use crate::gpu::{Gpu, VEGETATION_FEATURES};
use crate::shaders;
use crate::terrain::TerrainGpu;
use crate::uniforms::SHADOW_CASCADES;

/// 剔除 pass：0 主 phase1、1 主 phase2、2..5 cascade。
pub const PASSES: usize = 2 + SHADOW_CASCADES;
/// 植被只投影到前兩層 cascade（到 ~240 m），更遠的樹不必進 shadow pass。
const TREE_SHADOW_DISTANCE: f32 = 140.0;

#[derive(Clone, Debug)]
pub struct VegetationSettings {
    pub manifest: PathBuf,
    pub baked_dir: PathBuf,
    /// 兩階段 Hi-Z 遮擋剔除。關掉時所有視錐內實例一次畫完。
    pub hiz: bool,
    pub voxels: bool,
    /// M7 visibility buffer + single-pass deferred vegetation shading (ADR 0014).
    pub vis_buffer: bool,
    /// 4× MSAA + alpha-to-coverage for the vegetation opaque passes.
    pub msaa: bool,
    pub shadow_tile_culling: bool,
    pub main_tile_culling: bool,
    /// LOD 選擇的螢幕誤差預算（像素）。
    pub lod_budget_px: f32,
    /// 陰影 pass 的誤差預算倍數（較粗的 LOD）。
    pub shadow_lod_scale: f32,
    pub understory_pixels: (f32, f32),
    pub understory_shadow_distance: f32,
    pub ground_pixels: (f32, f32),
    /// 樹最遠繪製距離（公尺）。
    pub tree_max_distance: f32,
    /// 植被投影到前幾層 cascade（其餘 cascade 只有地形）。
    pub shadow_cascades: u32,
    /// (風向 x, 風向 y, 強度)。
    pub wind: [f32; 3],
    pub seed: u32,
}

impl VegetationSettings {
    /// 套用調參面板的值。回傳是否有改變。
    pub fn apply_tuning(&mut self, t: &crate::tuning::VegetationTuning) -> bool {
        let before = (
            self.lod_budget_px,
            self.shadow_lod_scale,
            self.understory_pixels,
            self.ground_pixels,
            self.understory_shadow_distance,
            self.tree_max_distance,
            self.wind,
            self.msaa,
        );
        self.msaa = t.msaa;
        self.lod_budget_px = t.lod_px.max(1.0);
        self.shadow_lod_scale = t.shadow_lod_scale.max(1.0);
        self.understory_pixels = (
            t.understory_px[0],
            t.understory_px[1].max(t.understory_px[0] + 1.0),
        );
        self.ground_pixels = (t.ground_px[0], t.ground_px[1].max(t.ground_px[0] + 1.0));
        self.understory_shadow_distance = t.understory_shadow_m.max(1.0);
        self.tree_max_distance = t.tree_max_m.max(200.0);
        self.wind = t.wind();
        before
            != (
                self.lod_budget_px,
                self.shadow_lod_scale,
                self.understory_pixels,
                self.ground_pixels,
                self.understory_shadow_distance,
                self.tree_max_distance,
                self.wind,
                self.msaa,
            )
    }
}

impl Default for VegetationSettings {
    fn default() -> Self {
        Self {
            manifest: PathBuf::from("assets/forest.toml"),
            baked_dir: super::library::default_baked_dir(),
            hiz: true,
            voxels: false,
            vis_buffer: true,
            msaa: false,
            shadow_tile_culling: true,
            main_tile_culling: true,
            lod_budget_px: 96.0,
            shadow_lod_scale: 8.0,
            understory_pixels: (32.0, 84.0),
            understory_shadow_distance: 13.0,
            ground_pixels: (34.0, 92.0),
            tree_max_distance: 2600.0,
            shadow_cascades: 2,
            wind: [0.8, 0.6, 1.0],
            seed: 1,
        }
    }
}

/// 上一次讀回的統計。
#[derive(Clone, Debug, Default)]
pub struct VegStats {
    /// 每個 pass 的可見實例數。
    pub instances: [u64; PASSES],
    /// 每個 pass 的三角形數。
    pub triangles: [u64; PASSES],
    pub instance_slots: u32,
    pub trees_generated: u64,
    pub asset_triangles_main: Vec<u64>,
    /// Indirect instance submissions; adjacent LOD copies count separately.
    pub asset_instances_main: Vec<u64>,
    pub wood_triangles_main: u64,
    pub clod_clusters_main: u64,
    pub clod_triangles_main: u64,
}

const STAGE_IDLE: u8 = 0;
const STAGE_COPIED: u8 = 1;
const STAGE_MAPPING: u8 = 2;
const STAGE_MAPPED: u8 = 3;

struct HiZ {
    texture: wgpu::Texture,
    size: (u32, u32),
    mips: u32,
    full_view: wgpu::TextureView,
    bind_groups: Vec<wgpu::BindGroup>,
}

pub struct VegetationFeature {
    settings: VegetationSettings,
    bucket_count: u32,
    command_capacity: u32,
    bucket_tris: Vec<u64>,
    wood_buckets: Vec<usize>,
    bucket_assets: Vec<usize>,
    instance_count: u32,
    density: [f32; 3],
    layer_slot_base: [u32; 3],
    layer_capacity: [u32; 3],
    tiles_per_side: i32,
    understory: TileWindow,
    ground: TileWindow,
    trees_pending: bool,

    _vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    _clod_vertices: wgpu::Buffer,
    _clod_triangles: wgpu::Buffer,
    has_clod: bool,
    voxel_info: wgpu::Buffer,
    voxel_views: Vec<wgpu::TextureView>,
    has_voxels: bool,
    _textures: Vec<wgpu::Texture>,
    scatter_params: ScatterParamsGpu,
    relief_refreshed: Option<HashSet<(i32, i32)>>,
    scatter_params_buffer: wgpu::Buffer,
    request_buffer: wgpu::Buffer,
    request_capacity: u32,
    scatter_pipeline: wgpu::ComputePipeline,
    scatter_bg: wgpu::BindGroup,
    census: super::census::CensusSources,

    cull_views: Vec<wgpu::Buffer>,
    cull_work_counts: [u32; PASSES],
    max_workgroups_per_dim: u32,
    terrain: Arc<TerrainGpu>,
    max_sphere_pad: f32,
    max_understory_extent: f32,
    max_ground_extent: f32,
    active_blocks_cpu: Vec<u32>,
    cull_layout: wgpu::BindGroupLayout,
    cull_bgs: Vec<wgpu::BindGroup>,
    cull_clear: wgpu::ComputePipeline,
    cull_classify: wgpu::ComputePipeline,
    cull_build: wgpu::ComputePipeline,
    cull_compact: wgpu::ComputePipeline,
    cull_clod_prepare: wgpu::ComputePipeline,
    cull_clod_cull: wgpu::ComputePipeline,
    clod_dispatch_buf: wgpu::Buffer,
    clod_dispatch_bg: wgpu::BindGroup,
    counts: wgpu::Buffer,
    commands: wgpu::Buffer,
    command_counts: wgpu::Buffer,
    cull_buffers: CullBuffers,

    hiz_from_depth: wgpu::ComputePipeline,
    hiz_down: wgpu::ComputePipeline,
    hiz: HiZ,

    draw_bgs: Vec<wgpu::BindGroup>,
    draw_pass_buffers: Vec<wgpu::Buffer>,
    overdraw: wgpu::RenderPipeline,
    overdraw_clod: wgpu::RenderPipeline,
    main_opaque: wgpu::RenderPipeline,
    main_clod: wgpu::RenderPipeline,
    main_masked: wgpu::RenderPipeline,
    msaa_opaque: wgpu::RenderPipeline,
    msaa_clod: wgpu::RenderPipeline,
    msaa_masked: wgpu::RenderPipeline,
    msaa: super::msaa::VegMsaa,
    vis_pipelines: Option<VisPipelines>,
    all_trees_voxelized: bool,
    main_vis_active: bool,
    main_voxel: wgpu::RenderPipeline,
    voxel_pass: super::voxel_pass::VoxelPass,
    shadow_opaque: wgpu::RenderPipeline,
    shadow_masked: wgpu::RenderPipeline,

    stats_staging: wgpu::Buffer,
    stats_state: Arc<AtomicU8>,
    stats: VegStats,
    pub asset_ids: Vec<String>,
    pub rejected: Vec<(String, String)>,
    /// Per asset: asset-space leaf positions on the outer crown (close-up preset).
    closeup_anchors: Vec<Vec<LeafAnchor>>,
}

/// Outer-crown leaf vertices of every broadleaf tree's finest LOD, one per azimuth
/// sector, so the close-up preset can stand 0.4 m from real leaf geometry.
#[derive(Clone, Copy, Default)]
struct LeafAnchor {
    position: Vec3,
    normal: Vec3,
}

struct VisPipelines {
    opaque: wgpu::RenderPipeline,
    clod: wgpu::RenderPipeline,
    masked: wgpu::RenderPipeline,
    resolve: wgpu::RenderPipeline,
    resolve_layout: wgpu::BindGroupLayout,
    vis_view: wgpu::TextureView,
    resolve_bg: wgpu::BindGroup,
}

impl VisPipelines {
    fn make_targets(
        device: &wgpu::Device,
        size: (u32, u32),
        layout: &wgpu::BindGroupLayout,
        commands: &wgpu::Buffer,
        indices: &wgpu::Buffer,
    ) -> (wgpu::TextureView, wgpu::BindGroup) {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("veg-vis-buffer"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg32Uint,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("veg-vis-resolve"),
            layout,
            entries: &[
                bge(0, wgpu::BindingResource::TextureView(&view)),
                bge(1, commands.as_entire_binding()),
                bge(2, indices.as_entire_binding()),
            ],
        });
        (view, bg)
    }
}

// A leaf normal alone can point back through the crown. Approach an outer
// blade from outside the crown, favouring blades facing that radial sightline.
// This only selects deterministic diagnostic cameras; it never moves geometry.
fn exterior_leaf(anchors: &[LeafAnchor]) -> Option<(LeafAnchor, Vec3)> {
    anchors
        .iter()
        .copied()
        .map(|a| {
            let radial = a.position.truncate().normalize_or(glam::Vec2::X);
            let direction = (radial * 0.9).extend(0.3).normalize();
            let facing = a.normal.dot(direction).abs();
            let score = a.position.truncate().length() * facing;
            (a, direction, score)
        })
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(a, d, _)| (a, d))
}

fn closeup_anchors(lib: &VegLibraryData) -> Vec<Vec<LeafAnchor>> {
    const SECTORS: usize = 16;
    const LEAF: u32 = 4;
    lib.assets
        .iter()
        .map(|a| {
            if (a.layer != Layer::Tree && a.kind != "fern")
                || super::species::is_conifer(&a.id)
                || a.lods.is_empty()
            {
                return Vec::new();
            }
            let lod = &a.lods[0];
            let mut ranges = vec![(lod.masked_first, lod.masked_count, 0u32, 1u32)];
            if !lod.parts.is_empty() {
                ranges = lod
                    .parts
                    .iter()
                    .filter(|p| p.masked == 1)
                    .map(|p| (p.first_index, p.index_count, p.inner_first, p.inner_count))
                    .collect();
            }
            let total: u64 = ranges.iter().map(|r| r.1 as u64 * r.3 as u64).sum();
            let stride = (total / 200_000).max(1) as usize;
            let height = a.height().max(0.1);
            let mut best = [(0.0f32, LeafAnchor::default()); SECTORS];
            for (first, count, inner_first, inner_count) in ranges {
                for inner in 0..inner_count {
                    let m = Mat4::from_cols_array_2d(
                        &lib.inner_transforms[(inner_first + inner) as usize].transform,
                    );
                    for i in (first..first + count.saturating_sub(2)).step_by(stride * 3) {
                        let v = &lib.vertices[lib.indices[i as usize] as usize];
                        if !lib.material_is((v.misc & 0xfff) as usize, LEAF) {
                            continue;
                        }
                        let b = &lib.vertices[lib.indices[(i + 1) as usize] as usize];
                        let c = &lib.vertices[lib.indices[(i + 2) as usize] as usize];
                        let pa = m.transform_point3(Vec3::from(v.position));
                        let pb = m.transform_point3(Vec3::from(b.position));
                        let pc = m.transform_point3(Vec3::from(c.position));
                        let uv = [
                            glam::Vec2::from(v.uv),
                            glam::Vec2::from(b.uv),
                            glam::Vec2::from(c.uv),
                        ];
                        if (uv[1] - uv[0]).perp_dot(uv[2] - uv[0]).abs() < 1e-8 {
                            continue;
                        } // opaque twig tubes are not blades
                        let mut p = (pa + pb + pc) / 3.0;
                        if a.layer == Layer::Tree {
                            let cost = |u: glam::Vec2| {
                                ((u * 2.0).fract() - glam::Vec2::splat(0.5)).length_squared()
                            };
                            let k = (0..3)
                                .min_by(|&i, &j| cost(uv[i]).total_cmp(&cost(uv[j])))
                                .unwrap();
                            if cost(uv[k]) > 0.08 {
                                continue;
                            }
                            p = p * 0.25 + [pa, pb, pc][k] * 0.75;
                        } else {
                            // A pinnule quad's longest UV edge is its diagonal:
                            // its midpoint lies inside the blade, unlike a triangle centroid.
                            let (i, j) = [(0, 1), (1, 2), (2, 0)]
                                .into_iter()
                                .max_by(|&(i, j), &(k, l)| {
                                    uv[i]
                                        .distance_squared(uv[j])
                                        .total_cmp(&uv[k].distance_squared(uv[l]))
                                })
                                .unwrap();
                            p = ([pa, pb, pc][i] + [pa, pb, pc][j]) * 0.5;
                        }
                        let normal = (pb - pa).cross(pc - pa).normalize_or_zero();
                        if p.z < 0.3 * height || p.z > 0.8 * height {
                            continue;
                        }
                        let r = p.truncate().length();
                        let sector = ((p.y.atan2(p.x) / std::f32::consts::TAU + 0.5)
                            * SECTORS as f32) as usize
                            % SECTORS;
                        if r > best[sector].0 {
                            best[sector] = (
                                r,
                                LeafAnchor {
                                    position: p,
                                    normal,
                                },
                            );
                        }
                    }
                }
            }
            best.iter().filter(|b| b.0 > 0.0).map(|b| b.1).collect()
        })
        .collect()
}

/// 與 Hi-Z 無關、建立 cull bind group 需要的 buffer。
struct CullBuffers {
    instances: wgpu::Buffer,
    assets: wgpu::Buffer,
    buckets: wgpu::Buffer,
    offsets: wgpu::Buffer,
    picks: wgpu::Buffer,
    visible: wgpu::Buffer,
    vis_bits: wgpu::Buffer,
    parts: wgpu::Buffer,
    draw_info: wgpu::Buffer,
    active_blocks: wgpu::Buffer,
    clod_clusters: wgpu::Buffer,
    clod_state: wgpu::Buffer,
    clod_work: wgpu::Buffer,
    visible_clusters: wgpu::Buffer,
}

fn storage(
    device: &wgpu::Device,
    label: &str,
    size: u64,
    extra: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size.max(16),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | extra,
        mapped_at_creation: false,
    })
}

/// 每個 draw pass 共用的淡出 / 風參數（`command_base` 由呼叫端填）。
fn draw_pass_params(settings: &VegetationSettings) -> DrawPassGpu {
    DrawPassGpu {
        fade: [
            settings.understory_pixels.0,
            settings.understory_pixels.1,
            settings.ground_pixels.0,
            settings.ground_pixels.1,
        ],
        wind: [
            settings.wind[0],
            settings.wind[1],
            settings.wind[2],
            settings.tree_max_distance,
        ],
        command_base: [0; 4],
        shadow_fade: [
            settings.understory_shadow_distance * 0.8,
            settings.understory_shadow_distance,
            0.0,
            0.0,
        ],
    }
}

fn init(
    device: &wgpu::Device,
    label: &str,
    bytes: &[u8],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytes,
        usage,
    })
}

fn upload_textures(gpu: &Gpu, lib: &VegLibraryData) -> Result<Vec<wgpu::Texture>> {
    let mut out = Vec::with_capacity(lib.texture_count as usize);
    for a in &lib.assets {
        out.extend(crate::textures::upload(gpu, &a.path)?);
    }
    Ok(out)
}

impl VegetationFeature {
    pub fn new(
        gpu: &Gpu,
        shared: &Shared,
        targets: &Targets,
        terrain: &Arc<TerrainGpu>,
        settings: VegetationSettings,
    ) -> Result<Self> {
        anyhow::ensure!(
            gpu.features.contains(VEGETATION_FEATURES),
            "adapter 缺少植被需要的 feature: {:?}",
            VEGETATION_FEATURES - gpu.features
        );
        let device = &gpu.device;
        let mut lib = VegLibraryData::load(&settings.manifest, &settings.baked_dir)
            .with_context(|| format!("載入植被庫 {}", settings.baked_dir.display()))?;
        anyhow::ensure!(
            !lib.assets.is_empty(),
            "植被庫沒有可用資產（{}）",
            settings.baked_dir.display()
        );

        let voxels = super::voxels::Voxels::load(gpu, &lib, settings.voxels)?;
        let cube_first = lib.indices.len() as u32;
        // 3-ring (12-vertex, 20-triangle) outward-CCW convex hull for voxel volumes:
        // ring 0 = 0..4 (z_lo), ring 1 = 4..8 (z_mid), ring 2 = 8..12 (z_hi).
        lib.indices.extend([
            // Bottom cap (-Z)
            0, 2, 1, 1, 2, 3, // Lower frustum (ring 0 -> ring 1)
            0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5, 3, 7, 5,
            // Upper frustum (ring 1 -> ring 2)
            4, 5, 8, 5, 9, 8, 6, 10, 7, 7, 10, 11, 4, 8, 6, 6, 8, 10, 5, 7, 9, 7, 11, 9,
            // Top cap (+Z)
            8, 9, 10, 9, 11, 10,
        ]);
        // ---- 資產 / bucket 表 ----
        let mut assets_gpu = Vec::new();
        let mut buckets = Vec::new();
        let mut bucket_tris = Vec::new();
        let mut wood_buckets = Vec::new();
        let mut bucket_assets = Vec::new();
        let mut parts = Vec::new();
        for (asset_index, a) in lib.assets.iter().enumerate() {
            let lods = &a.lods[..a.lods.len().min(MAX_VEG_LODS)];
            let mut err = [0.0f32; MAX_VEG_LODS];
            for (i, l) in lods.iter().enumerate() {
                err[i] = l.error;
            }
            let crown = a
                .bounds_min
                .truncate()
                .abs()
                .max(a.bounds_max.truncate().abs())
                .max_element();
            assets_gpu.push(VegAssetGpu {
                sphere: a.sphere,
                lod_error: err,
                lod_count: lods.len() as u32,
                layer: a.layer.index(),
                bucket_base: buckets.len() as u32,
                flags: a.near_lods,
                height: a.bounds_max.z.max(0.05),
                crown_radius: crown,
                voxel_bucket: if voxels.available[asset_index] {
                    (buckets.len() + lods.len()) as u32
                } else {
                    INVALID
                },
                terrain_kind: if a.kind == "root" {
                    3.0
                } else if matches!(
                    a.kind.as_str(),
                    "rock" | "dead_wood" | "stump" | "root" | "liana"
                ) {
                    2.0
                } else if a.layer != Layer::Tree && a.height() < 1.8 {
                    1.0
                } else {
                    0.0
                },
                crown_center: voxels.crown_center[asset_index],
                clod_first: a.clod_first,
                clod_count: a.clod_count,
                clod_bound_radius: a.clod_bound_radius,
            });
            for l in lods {
                let first_part = parts.len() as u32;
                parts.extend_from_slice(&l.parts);
                buckets.push(BucketGpu {
                    opaque_first: l.opaque_first,
                    opaque_count: l.opaque_count,
                    masked_first: l.masked_first,
                    masked_count: l.masked_count,
                    first_part,
                    part_count: l.parts.len() as u32,
                    draw_kind: 0,
                    _pad: u32::from(a.clod_replaces_v1_opaque),
                });
                bucket_tris.push(l.triangles() as u64);
                bucket_assets.push(asset_index);
            }
            if voxels.available[asset_index] {
                for band in 0..4 {
                    buckets.push(BucketGpu {
                        opaque_first: cube_first,
                        opaque_count: 60,
                        draw_kind: 2 + band,
                        ..Default::default()
                    });
                    bucket_tris.push(20);
                    bucket_assets.push(asset_index);
                }
                // Reuse the coarsest authored woody geometry below a voxel
                // crown. Thin stems otherwise vanish at the volume cutoff.
                // This bucket follows the four volume distance bands.
                let l = lods.last().expect("voxel asset has geometry");
                // Whole-tree LOD indices share the masked range, including
                // bark. Extract by the actual material flags, not draw class.
                let mut wood = Vec::new();
                for (first, count) in [
                    (l.opaque_first, l.opaque_count),
                    (l.masked_first, l.masked_count),
                ] {
                    for tri in lib.indices[first as usize..(first + count) as usize]
                        .as_chunks::<3>()
                        .0
                    {
                        let material = (lib.vertices[tri[0] as usize].misc & 0xfff) as usize;
                        if lib.materials[material].flags & forest_asset::MATERIAL_LEAF == 0 {
                            wood.extend_from_slice(tri);
                        }
                    }
                }
                let wood_first = lib.indices.len() as u32;
                let wood_count = wood.len() as u32;
                lib.indices.extend(wood);
                let first_part = parts.len() as u32;
                parts.extend(
                    l.parts
                        .iter()
                        .copied()
                        .filter(|p| p.masked != 1)
                        .map(|mut p| {
                            p.masked = 0;
                            p
                        }),
                );
                let part_count = parts.len() as u32 - first_part;
                wood_buckets.push(buckets.len());
                buckets.push(BucketGpu {
                    opaque_first: wood_first,
                    opaque_count: wood_count,
                    first_part,
                    part_count,
                    ..Default::default()
                });
                bucket_tris.push(
                    (wood_count as u64
                        + parts[first_part as usize..]
                            .iter()
                            .map(|p| p.index_count as u64 * p.inner_count as u64)
                            .sum::<u64>())
                        / 3,
                );
                bucket_assets.push(asset_index);
            }
        }
        let bucket_count = buckets.len() as u32;
        eprintln!("vegetation buckets: {bucket_count}/1024");
        let command_capacity = bucket_count + parts.len() as u32;
        anyhow::ensure!(
            bucket_count <= 1024,
            "bucket 數 {bucket_count} 超過 build shader 的 1024"
        );

        // ---- 實例 slot 配置 ----
        let tiles_per_side = (terrain.extent / TILE_SIZE).ceil() as i32;
        let (species, mut layers) = build_species(&lib.assets);
        let all_trees_voxelized = species
            .iter()
            .filter(|s| s.layer == Layer::Tree.index())
            .all(|s| voxels.available[s.asset as usize]);
        let shadow_tile_pad = species
            .iter()
            .filter(|s| s.layer == Layer::Tree.index())
            .map(|s| {
                let a = &lib.assets[s.asset as usize];
                let root_to_sphere = Vec3::from_slice(&a.sphere[..3]).length() + a.sphere[3];
                (root_to_sphere
                    + a.height() * 0.01 * (0.6 + settings.wind[2].abs())
                    + 0.025 * settings.wind[2].abs()
                    + 0.1)
                    * s.scale_max
            })
            .fold(0.0, f32::max);
        let max_sphere_pad = species
            .iter()
            .map(|s| {
                let a = &lib.assets[s.asset as usize];
                let root_to_sphere = Vec3::from_slice(&a.sphere[..3]).length() + a.sphere[3];
                (root_to_sphere + a.height() * 0.15 + 0.5) * s.scale_max
            })
            .fold(shadow_tile_pad, f32::max);
        let max_extent_for = |layer: Layer| {
            species
                .iter()
                .filter(|s| s.layer == layer.index())
                .map(|s| {
                    let a = &lib.assets[s.asset as usize];
                    let width = 2.0
                        * a.bounds_min
                            .truncate()
                            .abs()
                            .max(a.bounds_max.truncate().abs())
                            .max_element();
                    visibility_extent(a.bounds_max.z, width).max(a.bounds_max.z.max(width))
                        * s.scale_max
                })
                .fold(0.5_f32, f32::max)
        };
        let max_understory_extent = max_extent_for(Layer::Understory);
        let max_ground_extent = max_extent_for(Layer::Groundcover);
        // Stream before any asset reaches its projected-pixel fade band.
        // One extra tile keeps tile recycling outside visible coverage.
        let projection = targets.size.1.max(1440) as f32 * 0.8660254;
        let radius_for = |layer: Layer| {
            let distance = species
                .iter()
                .filter(|s| s.layer == layer.index())
                .map(|s| {
                    let a = &lib.assets[s.asset as usize];
                    let width = 2.0
                        * a.bounds_min
                            .truncate()
                            .abs()
                            .max(a.bounds_max.truncate().abs())
                            .max_element();
                    let extent = visibility_extent(a.bounds_max.z, width) * s.scale_max;
                    let blend = ((a.height() - 1.0) / 2.0).clamp(0.0, 1.0);
                    let blend = blend * blend * (3.0 - 2.0 * blend);
                    let cutoff = settings.ground_pixels.0
                        + (settings.understory_pixels.0 - settings.ground_pixels.0) * blend;
                    let mesh = extent * projection / cutoff;
                    // T53: a plant with a volume stays to a smaller size, capped.
                    if voxels.available[s.asset as usize] {
                        use crate::representations::{
                            UNDERSTORY_VOXEL_MAX, UNDERSTORY_VOXEL_PX_SCALE,
                        };
                        (mesh / UNDERSTORY_VOXEL_PX_SCALE).min(UNDERSTORY_VOXEL_MAX.max(mesh))
                    } else {
                        mesh
                    }
                })
                .fold(0.0_f32, f32::max);
            ((distance / TILE_SIZE).ceil() as i32 + 1).min(tiles_per_side.max(1))
        };
        let understory = TileWindow::new(radius_for(Layer::Understory), tiles_per_side);
        let ground = TileWindow::new(radius_for(Layer::Groundcover), tiles_per_side);
        let slot_counts = [
            (tiles_per_side * tiles_per_side) as u32,
            understory.slot_count(),
            ground.slot_count(),
        ];
        let mut base = 0u32;
        let mut layer_slot_base = [0u32; 3];
        let mut layer_capacity = [0u32; 3];
        for l in 0..3 {
            debug_assert_eq!(
                layers[l].capacity % 64,
                0,
                "layer capacity must align to 64"
            );
            layers[l].slot_base = base;
            layer_slot_base[l] = base;
            layer_capacity[l] = layers[l].capacity;
            base += slot_counts[l] * layers[l].capacity;
        }
        let instance_count = base;
        let max_blocks_per_view = instance_count.div_ceil(64) as u64;
        let active_blocks = storage(
            device,
            "veg-active-blocks",
            max_blocks_per_view * (1 + SHADOW_CASCADES as u64) * 4,
            wgpu::BufferUsages::empty(),
        );

        // ---- 幾何 / 材質 / 貼圖 ----
        let vertex_buffer = init(
            device,
            "veg-vertices",
            bytemuck::cast_slice(&lib.vertices),
            wgpu::BufferUsages::STORAGE,
        );
        let index_buffer = init(
            device,
            "veg-indices",
            bytemuck::cast_slice(&lib.indices),
            wgpu::BufferUsages::INDEX | wgpu::BufferUsages::STORAGE,
        );
        let material_buffer = init(
            device,
            "veg-materials",
            bytemuck::cast_slice(&lib.materials),
            wgpu::BufferUsages::STORAGE,
        );
        let asset_buffer = init(
            device,
            "veg-assets",
            bytemuck::cast_slice(&assets_gpu),
            wgpu::BufferUsages::STORAGE,
        );
        let bucket_buffer = init(
            device,
            "veg-buckets",
            bytemuck::cast_slice(&buckets),
            wgpu::BufferUsages::STORAGE,
        );
        let part_buffer = storage(
            device,
            "veg-parts",
            (parts.len().max(1) * size_of::<super::library::PartDraw>()) as u64,
            wgpu::BufferUsages::empty(),
        );
        if !parts.is_empty() {
            gpu.queue
                .write_buffer(&part_buffer, 0, bytemuck::cast_slice(&parts));
        }
        let has_clod = !lib.clod_clusters.is_empty();
        eprintln!(
            "vegetation CLOD clusters: {} ({} KiB)",
            lib.clod_clusters.len(),
            (lib.clod_clusters.len() * size_of::<ClodClusterGpu>()
                + lib.clod_vertices.len() * 4
                + lib.clod_triangles.len())
                >> 10
        );
        let dummy_cluster = [bytemuck::Zeroable::zeroed(); 1];
        let dummy_cluster: &[ClodClusterGpu] = &dummy_cluster;
        let clod_clusters_buf = init(
            device,
            "veg-clod-clusters",
            if has_clod {
                bytemuck::cast_slice(&lib.clod_clusters)
            } else {
                bytemuck::cast_slice(&dummy_cluster)
            },
            wgpu::BufferUsages::STORAGE,
        );
        let clod_vertices_buf = init(
            device,
            "veg-clod-vertices",
            if lib.clod_vertices.is_empty() {
                bytemuck::bytes_of(&[0u32; 4])
            } else {
                bytemuck::cast_slice(&lib.clod_vertices)
            },
            wgpu::BufferUsages::STORAGE,
        );
        let clod_triangles_buf = init(
            device,
            "veg-clod-triangles",
            if lib.clod_triangles.is_empty() {
                bytemuck::bytes_of(&[0u32; 4])
            } else {
                &lib.clod_triangles
            },
            wgpu::BufferUsages::STORAGE,
        );
        let clod_state_buf = storage(
            device,
            "veg-clod-state",
            128,
            wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_SRC,
        );
        let clod_dispatch_buf = storage(
            device,
            "veg-clod-dispatch",
            32,
            wgpu::BufferUsages::INDIRECT,
        );
        let clod_work_buf = storage(
            device,
            "veg-clod-work",
            2 * MAX_CLOD_WORK_CHUNKS as u64 * size_of::<ClodWorkChunkGpu>() as u64,
            wgpu::BufferUsages::empty(),
        );
        let visible_clusters_buf = storage(
            device,
            "veg-visible-clusters",
            2 * MAX_VISIBLE_CLUSTERS as u64 * 8,
            wgpu::BufferUsages::empty(),
        );
        let inner_buffer = init(
            device,
            "veg-inner-transforms",
            bytemuck::cast_slice(&lib.inner_transforms),
            wgpu::BufferUsages::STORAGE,
        );
        let textures = upload_textures(gpu, &lib)?;
        let texture_views: Vec<wgpu::TextureView> = textures
            .iter()
            .map(|t| t.create_view(&Default::default()))
            .collect();
        let tex_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("veg-material"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });

        // ---- 實例與剔除 buffer ----
        let n = instance_count as u64;
        let instances = storage(
            device,
            "veg-instances",
            n * size_of::<VegInstanceGpu>() as u64,
            // Read back a few tree tiles for the close-up camera preset.
            wgpu::BufferUsages::COPY_SRC,
        );
        let picks = storage(device, "veg-picks", n * 16, wgpu::BufferUsages::empty());
        let visible = storage(
            device,
            "veg-visible",
            n * 8 * PASSES as u64,
            wgpu::BufferUsages::empty(),
        );
        let vis_bits = storage(
            device,
            "veg-slot-state",
            n * 4,
            wgpu::BufferUsages::COPY_SRC,
        );
        let nb = bucket_count as u64;
        let counts = storage(
            device,
            "veg-counts",
            nb * 4 * PASSES as u64,
            wgpu::BufferUsages::COPY_SRC,
        );
        let offsets = storage(
            device,
            "veg-offsets",
            nb * 4 * PASSES as u64,
            wgpu::BufferUsages::empty(),
        );
        let commands = storage(
            device,
            "veg-commands",
            command_capacity as u64
                * DRAW_KINDS as u64
                * PASSES as u64
                * size_of::<DrawArgsGpu>() as u64,
            wgpu::BufferUsages::INDIRECT,
        );
        let draw_info = storage(
            device,
            "veg-draw-info",
            command_capacity as u64
                * DRAW_KINDS as u64
                * PASSES as u64
                * size_of::<DrawInfoGpu>() as u64,
            wgpu::BufferUsages::empty(),
        );
        let command_counts = storage(
            device,
            "veg-command-counts",
            DRAW_KINDS as u64 * PASSES as u64 * 4,
            wgpu::BufferUsages::INDIRECT,
        );
        // 全部 slot 先標成空。
        {
            let empty = VegInstanceGpu {
                position: [0.0; 3],
                scale: 0.0,
                yaw: 0.0,
                asset: INVALID,
                tint: 0,
                rank: 0.0,
                terrain_normal: 0,
            };
            let chunk = vec![empty; 65536];
            let mut off = 0u64;
            while off < n {
                let k = (n - off).min(chunk.len() as u64) as usize;
                gpu.queue.write_buffer(
                    &instances,
                    off * size_of::<VegInstanceGpu>() as u64,
                    bytemuck::cast_slice(&chunk[..k]),
                );
                off += k as u64;
            }
        }

        // ---- 散佈 ----
        let scatter_params = ScatterParamsGpu {
            layers,
            tile_size: TILE_SIZE,
            extent: terrain.extent,
            m_per_texel: terrain.meters_per_texel,
            texels: terrain.size as f32,
            height_min: terrain.min_height,
            height_max: terrain.max_height,
            seed: settings.seed,
            request_count: 0,
            trail: terrain.trail.gpu(),
            zone: [terrain.base_elevation, 0.0, 0.0, 0.0],
            micro: crate::micro_relief::MicroReliefGpu::new(Default::default()),
        };
        let scatter_params_buffer = init(
            device,
            "veg-scatter-params",
            bytemuck::bytes_of(&scatter_params),
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let request_capacity = slot_counts[0] + slot_counts[1] + slot_counts[2];
        let request_buffer = storage(
            device,
            "veg-tile-requests",
            request_capacity as u64 * size_of::<TileRequestGpu>() as u64,
            wgpu::BufferUsages::empty(),
        );
        let species_buffer = init(
            device,
            "veg-species",
            bytemuck::cast_slice(&species),
            wgpu::BufferUsages::STORAGE,
        );
        let scatter_module = shaders::module(device, "veg-scatter", &shaders::veg_scatter());
        let scatter_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("veg-scatter"),
            layout: None,
            module: &scatter_module,
            entry_point: Some("scatter"),
            compilation_options: Default::default(),
            cache: None,
        });
        let lin = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let scatter_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("veg-scatter"),
            layout: &scatter_pipeline.get_bind_group_layout(0),
            entries: &[
                bge(12, wgpu::BindingResource::TextureView(&terrain.banks_view)),
                bge(
                    13,
                    wgpu::BindingResource::TextureView(&terrain.water_depth_view),
                ),
                bge(10, vis_bits.as_entire_binding()),
                bge(11, wgpu::BindingResource::TextureView(&terrain.zone_view)),
                bge(9, wgpu::BindingResource::TextureView(&terrain.trail_view)),
                bge(0, scatter_params_buffer.as_entire_binding()),
                bge(1, request_buffer.as_entire_binding()),
                bge(2, species_buffer.as_entire_binding()),
                bge(3, instances.as_entire_binding()),
                bge(4, wgpu::BindingResource::TextureView(&terrain.height_view)),
                bge(5, wgpu::BindingResource::TextureView(&terrain.masks_view)),
                bge(6, wgpu::BindingResource::TextureView(&terrain.aux_view)),
                bge(7, wgpu::BindingResource::Sampler(&lin)),
                bge(
                    8,
                    wgpu::BindingResource::TextureView(&terrain.character_view),
                ),
            ],
        });

        let census = super::census::CensusSources {
            params: scatter_params_buffer.clone(),
            species: species_buffer.clone(),
            height: terrain.height_view.clone(),
            masks: terrain.masks_view.clone(),
            aux: terrain.aux_view.clone(),
            trail: terrain.trail_view.clone(),
            zone: terrain.zone_view.clone(),
            banks: terrain.banks_view.clone(),
            water_depth: terrain.water_depth_view.clone(),
            sampler: lin.clone(),
            tiles_per_side: tiles_per_side.max(1) as u32,
            species_meta: species
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let a = &lib.assets[s.asset as usize];
                    super::census::CensusSpecies {
                        id: a.id.clone(),
                        kind: a.kind.clone(),
                        layer: ["tree", "understory", "groundcover"][s.layer as usize],
                        bank_variant: i > 0 && species[i - 1].asset == s.asset,
                    }
                })
                .collect(),
        };

        // ---- 剔除 ----
        let cull_module = shaders::module(device, "veg-cull", &shaders::veg_cull());
        let cs = wgpu::ShaderStages::COMPUTE;
        let buf = |binding, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: cs,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let cull_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("veg-cull"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: cs,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                buf(1, true),
                buf(2, true),
                buf(3, true),
                buf(4, false),
                buf(5, false),
                buf(6, false),
                buf(7, false),
                buf(8, false),
                buf(9, false),
                buf(10, false),
                buf(12, true),
                buf(13, false),
                buf(14, true),
                buf(15, true),
                buf(16, false),
                buf(17, false),
                buf(18, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 11,
                    visibility: cs,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let cull_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("veg-cull"),
            bind_group_layouts: &[Some(&cull_layout)],
            immediate_size: 0,
        });
        let clod_dispatch_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("veg-clod-dispatch"),
                entries: &[buf(0, false)],
            });
        let clod_dispatch_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("veg-clod-dispatch"),
            layout: &clod_dispatch_layout,
            entries: &[bge(0, clod_dispatch_buf.as_entire_binding())],
        });
        let clod_prepare_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("veg-clod-prepare"),
            bind_group_layouts: &[Some(&cull_layout), Some(&clod_dispatch_layout)],
            immediate_size: 0,
        });
        let cull_pipe = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&cull_pl),
                module: &cull_module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let cull_clod_prepare = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("clod_prepare"),
            layout: Some(&clod_prepare_pl),
            module: &cull_module,
            entry_point: Some("clod_prepare"),
            compilation_options: Default::default(),
            cache: None,
        });
        let cull_views: Vec<wgpu::Buffer> = (0..PASSES)
            .map(|_| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("veg-cull-view"),
                    size: size_of::<CullViewGpu>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })
            .collect();

        let hiz_module = shaders::module(device, "veg-hiz", &shaders::veg_hiz());
        let hiz_pipe = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: None,
                module: &hiz_module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let hiz_from_depth = hiz_pipe("hiz_from_depth");
        let hiz_down = hiz_pipe("hiz_downsample");

        // ---- 繪製 ----
        let draw_pass = draw_pass_params(&settings);
        let vf = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let ro = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: vf,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let tex_count = texture_views.len().max(1) as u32;
        let draw_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("veg-draw"),
            entries: &[
                ro(0),
                ro(1),
                ro(2),
                ro(3),
                ro(4),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: std::num::NonZeroU32::new(tex_count),
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                ro(7),
                ro(8),
                ro(9),
                ro(10),
                ro(12),
                ro(15),
                ro(16),
                ro(17),
                ro(18),
                wgpu::BindGroupLayoutEntry {
                    binding: 13,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 14,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 11,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: std::num::NonZeroU32::new(voxels.views.len() as u32),
                },
            ],
        });
        let has_voxels = settings.voxels && voxels.available.iter().any(|&v| v);
        let voxel_info = init(
            device,
            "voxel-info",
            bytemuck::cast_slice(&voxels.infos),
            wgpu::BufferUsages::STORAGE,
        );
        let voxel_views = voxels.views;
        let voxel_refs: Vec<_> = voxel_views.iter().collect();
        let hiz = Self::make_hiz(device, targets, &hiz_from_depth, &hiz_down);
        let view_refs: Vec<&wgpu::TextureView> = texture_views.iter().collect();
        let draw_pass_buffers: Vec<wgpu::Buffer> = (0..PASSES * DRAW_KINDS)
            .map(|i| {
                let mut params = draw_pass;
                params.command_base[0] = i as u32 * command_capacity;
                params.command_base[1] = (i / DRAW_KINDS) as u32 * MAX_VISIBLE_CLUSTERS;
                init(
                    device,
                    "veg-draw-pass",
                    bytemuck::bytes_of(&params),
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                )
            })
            .collect();
        let draw_bgs = (0..PASSES * DRAW_KINDS)
            .map(|i| {
                let draw_pass_buffer = &draw_pass_buffers[i];

                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("veg-draw"),
                    layout: &draw_layout,
                    entries: &[
                        bge(0, vertex_buffer.as_entire_binding()),
                        bge(1, instances.as_entire_binding()),
                        bge(2, visible.as_entire_binding()),
                        bge(3, material_buffer.as_entire_binding()),
                        bge(4, asset_buffer.as_entire_binding()),
                        bge(5, wgpu::BindingResource::TextureViewArray(&view_refs)),
                        bge(6, wgpu::BindingResource::Sampler(&tex_sampler)),
                        bge(7, draw_pass_buffer.as_entire_binding()),
                        bge(8, draw_info.as_entire_binding()),
                        bge(9, inner_buffer.as_entire_binding()),
                        bge(10, voxel_info.as_entire_binding()),
                        bge(12, picks.as_entire_binding()),
                        bge(15, clod_clusters_buf.as_entire_binding()),
                        bge(16, clod_vertices_buf.as_entire_binding()),
                        bge(17, clod_triangles_buf.as_entire_binding()),
                        bge(18, visible_clusters_buf.as_entire_binding()),
                        bge(13, wgpu::BindingResource::TextureView(&terrain.height_view)),
                        bge(
                            14,
                            wgpu::BindingResource::TextureView(&terrain.water_depth_view),
                        ),
                        bge(11, wgpu::BindingResource::TextureViewArray(&voxel_refs)),
                    ],
                })
            })
            .collect();
        let draw_module = shaders::module(
            device,
            "veg-draw",
            &shaders::veg_draw_with_voxels(tex_count, voxel_views.len() as u32),
        );
        let voxel_pass = super::voxel_pass::VoxelPass::new(gpu, shared, targets, &hiz.full_view);
        let main_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("veg-main"),
            bind_group_layouts: &[Some(&shared.frame_layout), Some(&draw_layout)],
            immediate_size: 0,
        });
        let voxel_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("veg-voxel"),
            bind_group_layouts: &[
                Some(&shared.frame_layout),
                Some(&draw_layout),
                Some(&voxel_pass.hiz_layout),
            ],
            immediate_size: 0,
        });
        let shadow_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("veg-shadow"),
            bind_group_layouts: &[Some(&shared.shadow_pass_layout), Some(&draw_layout)],
            immediate_size: 0,
        });
        let main_pipe_ms = |vs: &str, fs: &str, multisample: wgpu::MultisampleState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&main_pl),
                vertex: wgpu::VertexState {
                    module: &draw_module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(shared.opaque_depth_state()),
                multisample,
                fragment: Some(wgpu::FragmentState {
                    module: &draw_module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &crate::frame::OPAQUE_TARGETS,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let main_pipe = |vs: &str, fs: &str| main_pipe_ms(vs, fs, Default::default());
        let shadow_pipe = |fs: Option<&str>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("veg-shadow"),
                layout: Some(&shadow_pl),
                vertex: wgpu::VertexState {
                    module: &draw_module,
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
                fragment: fs.map(|fs| wgpu::FragmentState {
                    module: &draw_module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let make_overdraw = |vs: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("veg-overdraw"),
                layout: Some(&main_pl),
                vertex: wgpu::VertexState {
                    module: &draw_module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &draw_module,
                    entry_point: Some("fs_overdraw"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: crate::frame::HDR_FORMAT,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent::REPLACE,
                        }),
                        write_mask: wgpu::ColorWrites::RED,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let overdraw = make_overdraw("vs_main");
        let overdraw_clod = make_overdraw("vs_clod");
        let main_opaque = main_pipe("vs_main", "fs_opaque");
        let main_clod = main_pipe("vs_clod", "fs_opaque");
        let main_masked = main_pipe("vs_main", "fs_masked");
        let msaa_opaque = main_pipe_ms("vs_main", "fs_opaque", super::msaa::multisample(false));
        let msaa_clod = main_pipe_ms("vs_clod", "fs_opaque", super::msaa::multisample(false));
        let msaa_masked = main_pipe_ms("vs_main", "fs_masked_a2c", super::msaa::multisample(true));
        let msaa = super::msaa::VegMsaa::new(gpu, shared);
        let vis_pipelines = if gpu.features.contains(wgpu::Features::PRIMITIVE_INDEX) {
            let vis_module = shaders::module(device, "veg-vis", &shaders::veg_vis(tex_count));
            let vis_target = [Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rg32Uint,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })];
            let vis_raster_pipe = |vs: &str, fs: &str| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(fs),
                    layout: Some(&main_pl),
                    vertex: wgpu::VertexState {
                        module: &vis_module,
                        entry_point: Some(vs),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: wgpu::PrimitiveState {
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(shared.opaque_depth_state()),
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &vis_module,
                        entry_point: Some(fs),
                        compilation_options: Default::default(),
                        targets: &vis_target,
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            };
            let resolve_layout =
                device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("veg-vis-resolve"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Uint,
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        ro(1),
                        ro(2),
                    ],
                });
            let resolve_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("veg-vis-resolve"),
                bind_group_layouts: &[
                    Some(&shared.frame_layout),
                    Some(&draw_layout),
                    Some(&resolve_layout),
                ],
                immediate_size: 0,
            });
            let resolve = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("fs_vis_resolve"),
                layout: Some(&resolve_pl),
                vertex: wgpu::VertexState {
                    module: &vis_module,
                    entry_point: Some("vs_vis_fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &vis_module,
                    entry_point: Some("fs_vis_resolve"),
                    compilation_options: Default::default(),
                    targets: &crate::frame::OPAQUE_TARGETS,
                }),
                multiview_mask: None,
                cache: None,
            });
            let (vis_view, resolve_bg) = VisPipelines::make_targets(
                device,
                targets.size,
                &resolve_layout,
                &commands,
                &index_buffer,
            );
            Some(VisPipelines {
                opaque: vis_raster_pipe("vs_vis_opaque", "fs_vis_opaque"),
                clod: vis_raster_pipe("vs_vis_clod", "fs_vis_clod"),
                masked: vis_raster_pipe("vs_vis_masked", "fs_vis_masked"),
                resolve,
                resolve_layout,
                vis_view,
                resolve_bg,
            })
        } else {
            None
        };
        let main_voxel = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fs_voxel"),
            layout: Some(&voxel_pl),
            vertex: wgpu::VertexState {
                module: &draw_module,
                entry_point: Some("vs_voxel"),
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
                module: &draw_module,
                entry_point: Some("fs_voxel"),
                compilation_options: Default::default(),
                targets: &crate::frame::OPAQUE_TARGETS,
            }),
            multiview_mask: None,
            cache: None,
        });
        let shadow_opaque = shadow_pipe(None);
        let shadow_masked = shadow_pipe(Some("fs_shadow_masked"));

        let stats_staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("veg-stats"),
            size: nb * 4 * PASSES as u64 + 128,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let cull_buffers = CullBuffers {
            instances,
            assets: asset_buffer,
            buckets: bucket_buffer,
            offsets,
            picks,
            visible,
            vis_bits,
            parts: part_buffer,
            draw_info,
            active_blocks,
            clod_clusters: clod_clusters_buf,
            clod_state: clod_state_buf,
            clod_work: clod_work_buf,
            visible_clusters: visible_clusters_buf,
        };
        let max_workgroups_per_dim = device.limits().max_compute_workgroups_per_dimension.max(1);
        let mut me = Self {
            settings,
            bucket_count,
            command_capacity,
            bucket_tris,
            wood_buckets,
            bucket_assets,
            instance_count,
            density: [1.0; 3],
            layer_slot_base,
            layer_capacity,
            tiles_per_side,
            understory,
            ground,
            trees_pending: true,
            _vertex_buffer: vertex_buffer,
            index_buffer,
            _clod_vertices: clod_vertices_buf,
            _clod_triangles: clod_triangles_buf,
            has_clod,
            voxel_info,
            voxel_views,
            has_voxels,
            _textures: textures,
            scatter_params,
            relief_refreshed: None,
            scatter_params_buffer,
            request_buffer,
            request_capacity,
            scatter_pipeline,
            scatter_bg,
            census,
            cull_views,
            cull_work_counts: [instance_count; PASSES],
            max_workgroups_per_dim,
            terrain: terrain.clone(),
            max_sphere_pad,
            max_understory_extent,
            max_ground_extent,
            active_blocks_cpu: Vec::new(),
            cull_layout,
            cull_bgs: Vec::new(),
            cull_clear: cull_pipe("clear"),
            cull_classify: cull_pipe("classify"),
            cull_build: cull_pipe("build"),
            cull_compact: cull_pipe("compact"),
            cull_clod_prepare,
            cull_clod_cull: cull_pipe("clod_cull"),
            clod_dispatch_buf,
            clod_dispatch_bg,
            counts,
            commands,
            command_counts,
            cull_buffers,
            hiz_from_depth,
            hiz_down,
            hiz,
            draw_bgs,
            draw_pass_buffers,
            main_opaque,
            main_clod,
            overdraw,
            overdraw_clod,
            main_masked,
            msaa_opaque,
            msaa_clod,
            msaa_masked,
            msaa,
            vis_pipelines,
            all_trees_voxelized,
            main_vis_active: true,
            main_voxel,
            voxel_pass,
            shadow_opaque,
            shadow_masked,
            stats_staging,
            stats_state: Arc::new(AtomicU8::new(STAGE_IDLE)),
            stats: VegStats::default(),
            asset_ids: lib.assets.iter().map(|a| a.id.clone()).collect(),
            rejected: lib.rejected.clone(),
            closeup_anchors: closeup_anchors(&lib),
        };
        me.stats.instance_slots = instance_count;
        me.stats.asset_triangles_main = vec![0; lib.assets.len()];
        me.stats.asset_instances_main = vec![0; lib.assets.len()];
        me.cull_bgs = me.make_cull_bgs(device);
        Ok(me)
    }

    pub(crate) fn canopy_gi_sources(&self) -> Option<crate::gi::CanopyGiSources> {
        if !self.has_voxels {
            return None;
        }
        Some(crate::gi::CanopyGiSources {
            instances: self.cull_buffers.instances.clone(),
            assets: self.cull_buffers.assets.clone(),
            voxel_info: self.voxel_info.clone(),
            voxel_views: self.voxel_views.clone(),
            tiles_per_side: self.tiles_per_side.max(1) as u32,
            tree_slot_base: self.layer_slot_base[0],
            tree_capacity: self.layer_capacity[0],
            tile_size_m: TILE_SIZE as u32,
        })
    }

    fn make_hiz(
        device: &wgpu::Device,
        targets: &Targets,
        from_depth: &wgpu::ComputePipeline,
        down: &wgpu::ComputePipeline,
    ) -> HiZ {
        let size = (
            targets.size.0.div_ceil(2).max(1),
            targets.size.1.div_ceil(2).max(1),
        );
        let mips = 32 - size.0.max(size.1).leading_zeros();
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("veg-hiz"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let mip_view = |m: u32| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: m,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let mut bind_groups = Vec::new();
        bind_groups.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hiz-0"),
            layout: &from_depth.get_bind_group_layout(0),
            entries: &[
                bge(0, wgpu::BindingResource::TextureView(&targets.depth_view)),
                bge(2, wgpu::BindingResource::TextureView(&mip_view(0))),
            ],
        }));
        for m in 1..mips {
            bind_groups.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("hiz-n"),
                layout: &down.get_bind_group_layout(0),
                entries: &[
                    bge(1, wgpu::BindingResource::TextureView(&mip_view(m - 1))),
                    bge(2, wgpu::BindingResource::TextureView(&mip_view(m))),
                ],
            }));
        }
        HiZ {
            full_view: texture.create_view(&Default::default()),
            texture,
            size,
            mips,
            bind_groups,
        }
    }

    fn make_cull_bgs(&self, device: &wgpu::Device) -> Vec<wgpu::BindGroup> {
        let b = &self.cull_buffers;
        self.cull_views
            .iter()
            .map(|view| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("veg-cull"),
                    layout: &self.cull_layout,
                    entries: &[
                        bge(0, view.as_entire_binding()),
                        bge(1, b.instances.as_entire_binding()),
                        bge(2, b.assets.as_entire_binding()),
                        bge(3, b.buckets.as_entire_binding()),
                        bge(4, self.counts.as_entire_binding()),
                        bge(5, b.offsets.as_entire_binding()),
                        bge(6, b.picks.as_entire_binding()),
                        bge(7, b.visible.as_entire_binding()),
                        bge(8, self.commands.as_entire_binding()),
                        bge(9, self.command_counts.as_entire_binding()),
                        bge(10, b.vis_bits.as_entire_binding()),
                        bge(12, self.cull_buffers.parts.as_entire_binding()),
                        bge(13, self.cull_buffers.draw_info.as_entire_binding()),
                        bge(14, self.cull_buffers.active_blocks.as_entire_binding()),
                        bge(15, self.cull_buffers.clod_clusters.as_entire_binding()),
                        bge(16, self.cull_buffers.clod_state.as_entire_binding()),
                        bge(17, self.cull_buffers.clod_work.as_entire_binding()),
                        bge(18, self.cull_buffers.visible_clusters.as_entire_binding()),
                        bge(11, wgpu::BindingResource::TextureView(&self.hiz.full_view)),
                    ],
                })
            })
            .collect()
    }

    /// Metres around the camera inside which the understorey stream is always
    /// resident: the camera may sit anywhere in its own tile, so one tile of
    /// the window radius is margin. Open-clearing shrubs stay drawn to here.
    pub fn open_site_reach(&self) -> f32 {
        (self.understory.radius - 1).max(0) as f32 * TILE_SIZE
    }

    pub fn stats(&self) -> &VegStats {
        &self.stats
    }

    /// Eye and target 0.4 m from a sunlit outer-crown leaf of the broadleaf tree
    /// nearest to `around`. Blocking readback of a few tree tiles; the trees must
    /// already be scattered (render one frame first).
    pub fn closeup_camera(&self, gpu: &Gpu, around: Vec3, sun: Vec3) -> Option<(Vec3, Vec3)> {
        let n = self.tiles_per_side;
        let tile = |v: f32| ((v / TILE_SIZE).floor() as i32).clamp(0, n - 1);
        let (x0, x1) = ((tile(around.x) - 2).max(0), (tile(around.x) + 2).min(n - 1));
        let (y0, y1) = ((tile(around.y) - 2).max(0), (tile(around.y) + 2).min(n - 1));
        let stride = size_of::<VegInstanceGpu>() as u64;
        let row_slots = (x1 - x0 + 1) as u64 * self.layer_capacity[0] as u64;
        let row = row_slots * stride;
        let slots = row_slots * (y1 - y0 + 1) as u64;
        let instance_bytes = slots * stride;
        let staging = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("veg-closeup-readback"),
            size: instance_bytes + slots * 4,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        for y in y0..=y1 {
            let src = (y * n + x0) as u64 * self.layer_capacity[0] as u64;
            let dst_row = (y - y0) as u64;
            enc.copy_buffer_to_buffer(
                &self.cull_buffers.instances,
                src * stride,
                &staging,
                dst_row * row,
                row,
            );
            enc.copy_buffer_to_buffer(
                &self.cull_buffers.vis_bits,
                src * 4,
                &staging,
                instance_bytes + dst_row * row_slots * 4,
                row_slots * 4,
            );
        }
        gpu.queue.submit([enc.finish()]);
        staging.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let view = staging.slice(..).get_mapped_range().ok()?;
        let (data, state) = view.split_at(instance_bytes as usize);
        let instances: &[VegInstanceGpu] = bytemuck::cast_slice(data);
        let state: &[u32] = bytemuck::cast_slice(state);
        let sun_h = sun.truncate().normalize_or(glam::Vec2::X);
        let mut best: Option<(f32, Vec3, Vec3)> = None;
        for (inst, &slot) in instances.iter().zip(state) {
            let Some(anchors) = self.closeup_anchors.get(inst.asset as usize) else {
                continue;
            };
            let base = Vec3::from(inst.position);
            let root = base
                + Vec3::Z
                    * crate::micro_relief::root_offset(
                        base,
                        slot,
                        around,
                        self.scatter_params.micro,
                    );
            for a in anchors {
                let leaf = root
                    + Mat4::from_rotation_z(inst.yaw).transform_point3(a.position) * inst.scale;
                let out = (leaf - root).truncate().normalize_or(glam::Vec2::X);
                // Nearest tree first, then the leaf facing the sun.
                let score = root.truncate().distance(around.truncate()) - 6.0 * out.dot(sun_h);
                if best.is_none_or(|b| score < b.0) {
                    let dir = (out * 0.9).extend(0.3).normalize();
                    best = Some((score, leaf + dir * 0.4, leaf));
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }

    fn probe_target(
        &self,
        gpu: &Gpu,
        around: Vec3,
        layer: u32,
        species: &str,
    ) -> Option<crate::frame::VegetationTarget> {
        let layer = layer as usize;
        let (first, count) = if layer == 0 {
            (0, self.layer_slot_base[1])
        } else {
            (
                self.layer_slot_base[1],
                self.layer_slot_base[2] - self.layer_slot_base[1],
            )
        };
        let stride = size_of::<VegInstanceGpu>() as u64;
        let instance_bytes = count as u64 * stride;
        // Explicit diagnostics only: one bounded startup readback, not CPU
        // instances or per-frame work in interactive rendering.
        let staging = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("capture-target"),
            size: instance_bytes + count as u64 * 4,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(
            &self.cull_buffers.instances,
            first as u64 * stride,
            &staging,
            0,
            instance_bytes,
        );
        encoder.copy_buffer_to_buffer(
            &self.cull_buffers.vis_bits,
            first as u64 * 4,
            &staging,
            instance_bytes,
            count as u64 * 4,
        );
        gpu.queue.submit([encoder.finish()]);
        staging.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let data = staging.slice(..).get_mapped_range().ok()?;
        let (data, state) = data.split_at(instance_bytes as usize);
        let instances: &[VegInstanceGpu] = bytemuck::cast_slice(data);
        let state: &[u32] = bytemuck::cast_slice(state);
        let mut best: Option<(f32, crate::frame::VegetationTarget)> = None;
        for (inst, &slot) in instances.iter().zip(state) {
            if inst.scale <= 0.0 || inst.rank > 0.6 {
                continue;
            }
            let Some(anchors) = self.closeup_anchors.get(inst.asset as usize) else {
                continue;
            };
            if !self.asset_ids[inst.asset as usize].starts_with(species) {
                continue;
            }
            let base = Vec3::from(inst.position);
            let root = base
                + Vec3::Z
                    * crate::micro_relief::root_offset(
                        base,
                        slot,
                        around,
                        self.scatter_params.micro,
                    );
            let score = root.distance_squared(around);
            if best.as_ref().is_some_and(|b| score >= b.0) {
                continue;
            }
            if anchors.is_empty() {
                // Assets without leaf anchors can only be requested by name:
                // aim at the plant itself, a little above its root.
                if !species.is_empty() {
                    best = Some((
                        score,
                        crate::frame::VegetationTarget {
                            point: root + Vec3::Z * 1.2,
                            normal: Vec3::Z,
                            species: self.asset_ids[inst.asset as usize].clone(),
                        },
                    ));
                }
                continue;
            }
            let rotation = glam::Quat::from_rotation_z(inst.yaw);
            let slope = if layer == 0 {
                glam::Quat::IDENTITY
            } else {
                glam::Quat::from_rotation_arc(
                    Vec3::Z,
                    super::library::oct_decode(inst.terrain_normal),
                )
            };
            let (a, direction) = if layer == 0 {
                exterior_leaf(anchors)?
            } else {
                let a = *anchors
                    .iter()
                    .max_by(|a, b| a.normal.z.total_cmp(&b.normal.z))?;
                (a, a.normal)
            };
            let point = root + slope * (rotation * a.position) * inst.scale;
            let mut normal = (slope * (rotation * direction)).normalize_or(Vec3::Z);
            if layer != 0 {
                if normal.z < 0.0 {
                    normal = -normal;
                }
                normal = (normal + Vec3::Z * 0.35).normalize();
            }
            best = Some((
                score,
                crate::frame::VegetationTarget {
                    point,
                    normal,
                    species: self.asset_ids[inst.asset as usize].clone(),
                },
            ));
        }
        best.map(|b| b.1)
    }

    pub fn settings(&self) -> &VegetationSettings {
        &self.settings
    }

    /// 相機所在 tile 變了就產生散佈請求。
    fn tile_requests(&mut self, cam: Vec3) -> Vec<TileRequestGpu> {
        let mut req = Vec::new();
        if self.trees_pending {
            self.trees_pending = false;
            let n = self.tiles_per_side;
            for y in 0..n {
                for x in 0..n {
                    req.push(TileRequestGpu {
                        tile_x: x,
                        tile_y: y,
                        slot: (y * n + x) as u32,
                        layer: Layer::Tree.index(),
                    });
                }
            }
        }
        let tile = (
            (cam.x / TILE_SIZE).floor() as i32,
            (cam.y / TILE_SIZE).floor() as i32,
        );
        let free_before_u: Vec<u32> = self.understory.free_slots().to_vec();
        let free_before_g: Vec<u32> = self.ground.free_slots().to_vec();
        for ((x, y), slot) in self.understory.update(tile) {
            req.push(TileRequestGpu {
                tile_x: x,
                tile_y: y,
                slot,
                layer: Layer::Understory.index(),
            });
        }
        for ((x, y), slot) in self.ground.update(tile) {
            req.push(TileRequestGpu {
                tile_x: x,
                tile_y: y,
                slot,
                layer: Layer::Groundcover.index(),
            });
        }
        // 剛釋放（tile 移出視窗、沒有新 tile 接手）的 slot 要清空：用地形外的 tile 生成＝只清空。
        for (window, before, layer) in [
            (&self.understory, free_before_u, Layer::Understory),
            (&self.ground, free_before_g, Layer::Groundcover),
        ] {
            for &s in window.free_slots() {
                if !before.contains(&s) {
                    req.push(TileRequestGpu {
                        tile_x: -1000,
                        tile_y: -1000,
                        slot: s,
                        layer: layer.index(),
                    });
                }
            }
        }
        if let Some(refreshed) = &mut self.relief_refreshed {
            // A stale tile beyond the relief footprint can keep its old
            // coefficients until it can affect a visible root.
            let reach = glam::Vec2::splat(crate::micro_relief::REACH + 1.0);
            let lo = ((cam.truncate() - reach) / TILE_SIZE)
                .floor()
                .as_ivec2()
                .max(glam::IVec2::ZERO);
            let hi = ((cam.truncate() + reach) / TILE_SIZE)
                .floor()
                .as_ivec2()
                .min(glam::IVec2::splat(self.tiles_per_side - 1));
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    if !refreshed.insert((x, y)) {
                        continue;
                    }
                    for (layer, slot) in [
                        (Layer::Tree, Some((y * self.tiles_per_side + x) as u32)),
                        (Layer::Understory, self.understory.slot_at((x, y))),
                        (Layer::Groundcover, self.ground.slot_at((x, y))),
                    ] {
                        if let Some(slot) = slot {
                            let request = TileRequestGpu {
                                tile_x: x,
                                tile_y: y,
                                slot,
                                layer: layer.index(),
                            };
                            if !req.contains(&request) {
                                req.push(request);
                            }
                        }
                    }
                }
            }
        }
        req
    }

    /// Append active 64-slot blocks for a view (main or shadow cascade) using 3D tile AABB
    /// frustum + distance culling across all active layers. Returns `((block_offset, block_count), min_dist)`.
    fn collect_view_blocks(
        &self,
        ctx: &FrameCtx,
        shadow_cascade: Option<usize>,
        layer_mask: u32,
        out: &mut Vec<u32>,
    ) -> ((u32, u32), f32) {
        let block_offset = out.len() as u32;
        if layer_mask == 0 {
            return ((block_offset, 0), f32::INFINITY);
        }
        let v = ctx.view;
        let (w, h) = v.size;
        let proj_factor = h as f32 / (2.0 * (v.camera.fov_y * 0.5).tan());
        let s = &self.settings;
        let cam = v.camera.position;
        let planes = if let Some(c) = shadow_cascade {
            v.cascades[c].planes
        } else {
            v.frustum
        };
        let pad_xy = self.max_sphere_pad + 1.0;
        let pad_z_hi = self.max_sphere_pad + 2.0;
        let pad_z_lo = 3.0;
        let mut min_dist_sq = f32::INFINITY;

        let mut tile_visible = |tx: i32, ty: i32, reach: f32| -> bool {
            let z = self.terrain.tile_z_range(tx, ty);
            let lo = Vec3::new(
                tx as f32 * TILE_SIZE - pad_xy,
                ty as f32 * TILE_SIZE - pad_xy,
                z[0] - pad_z_lo,
            );
            let hi = Vec3::new(
                (tx + 1) as f32 * TILE_SIZE + pad_xy,
                (ty + 1) as f32 * TILE_SIZE + pad_xy,
                z[1] + pad_z_hi,
            );
            let clamped = cam.clamp(lo, hi);
            let d2 = cam.distance_squared(clamped);
            if d2 > reach * reach {
                return false;
            }
            if !crate::camera::aabb_in_frustum(&planes, lo, hi) {
                return false;
            }
            min_dist_sq = min_dist_sq.min(d2);
            true
        };

        // Layer 0: Trees
        if layer_mask & 1 != 0 && self.density[0] > 0.0 {
            let tree_reach = if shadow_cascade.is_some() {
                TREE_SHADOW_DISTANCE + self.max_sphere_pad
            } else {
                s.tree_max_distance + self.max_sphere_pad
            };
            let (low, high) = if shadow_cascade.is_some() {
                (
                    cam.truncate() - glam::Vec2::splat(tree_reach),
                    cam.truncate() + glam::Vec2::splat(tree_reach),
                )
            } else {
                let padding = self.max_sphere_pad + s.tree_max_distance / proj_factor * 1.5 + 0.5;
                let ty = (v.camera.fov_y * 0.5).tan();
                let tx = ty * w as f32 / h as f32;
                let forward = v.camera.forward();
                let right = v.camera.right();
                let up = right.cross(forward);
                let mut low = glam::Vec2::splat(f32::INFINITY);
                let mut high = glam::Vec2::splat(f32::NEG_INFINITY);
                for z in [v.camera.near - padding, s.tree_max_distance + padding] {
                    let x = z * tx + padding * (1.0 + tx * tx).sqrt();
                    let y = z * ty + padding * (1.0 + ty * ty).sqrt();
                    for sx in [-1.0, 1.0] {
                        for sy in [-1.0, 1.0] {
                            let p = (cam + forward * z + right * x * sx + up * y * sy).truncate();
                            low = low.min(p);
                            high = high.max(p);
                        }
                    }
                }
                (low, high)
            };
            let limit = self.tiles_per_side;
            let min_x = (low.x / TILE_SIZE).floor().clamp(0.0, limit as f32) as i32;
            let min_y = (low.y / TILE_SIZE).floor().clamp(0.0, limit as f32) as i32;
            let max_x = ((high.x / TILE_SIZE).floor() + 1.0).clamp(0.0, limit as f32) as i32;
            let max_y = ((high.y / TILE_SIZE).floor() + 1.0).clamp(0.0, limit as f32) as i32;
            let blocks_per_tile = self.layer_capacity[0] / 64;
            for ty in min_y..max_y {
                for tx in min_x..max_x {
                    if tile_visible(tx, ty, tree_reach) {
                        let base = self.layer_slot_base[0]
                            + (ty * limit + tx) as u32 * self.layer_capacity[0];
                        for b in 0..blocks_per_tile {
                            out.push(base + b * 64);
                        }
                    }
                }
            }
        }

        // Layer 1: Understory
        if layer_mask & 2 != 0 && self.density[1] > 0.0 {
            let u_reach = if shadow_cascade.is_some() {
                s.understory_shadow_distance + self.max_sphere_pad
            } else {
                let min_px = s.understory_pixels.0.min(s.ground_pixels.0).max(1.0)
                    * crate::representations::UNDERSTORY_VOXEL_PX_SCALE;
                let window_cap = (self.understory.radius + 1) as f32 * TILE_SIZE;
                (self.max_understory_extent * proj_factor / min_px)
                    .min(window_cap)
                    .max(self.open_site_reach())
                    + self.max_sphere_pad
            };
            let blocks_per_tile = self.layer_capacity[1] / 64;
            for ((tx, ty), slot) in self.understory.active_tiles() {
                if tile_visible(tx, ty, u_reach) {
                    let base = self.layer_slot_base[1] + slot * self.layer_capacity[1];
                    for b in 0..blocks_per_tile {
                        out.push(base + b * 64);
                    }
                }
            }
        }

        // Layer 2: Groundcover (main view only)
        if shadow_cascade.is_none() && (layer_mask & 4 != 0) && self.density[2] > 0.0 {
            let min_px = s.ground_pixels.0.min(s.understory_pixels.0).max(1.0);
            let window_cap = (self.ground.radius + 1) as f32 * TILE_SIZE;
            let g_reach = (self.max_ground_extent * proj_factor / min_px)
                .min(window_cap)
                .max(32.0)
                + self.max_sphere_pad;
            let blocks_per_tile = self.layer_capacity[2] / 64;
            for ((tx, ty), slot) in self.ground.active_tiles() {
                if tile_visible(tx, ty, g_reach) {
                    let base = self.layer_slot_base[2] + slot * self.layer_capacity[2];
                    for b in 0..blocks_per_tile {
                        out.push(base + b * 64);
                    }
                }
            }
        }

        (
            (block_offset, out.len() as u32 - block_offset),
            min_dist_sq.sqrt(),
        )
    }

    fn cull_view(
        &self,
        ctx: &FrameCtx,
        pass: usize,
        active_slice: Option<(u32, u32)>,
    ) -> CullViewGpu {
        let v = ctx.view;
        let (_w, h) = v.size;
        let proj_factor = h as f32 / (2.0 * (v.camera.fov_y * 0.5).tan());
        let shadow = pass >= 2;
        let (view_proj, planes) = if shadow {
            let c = &v.cascades[pass - 2];
            (c.view_proj, c.planes)
        } else {
            (v.view_proj, v.frustum)
        };
        let s = &self.settings;
        let mode = match pass {
            0 => 1,
            1 if s.hiz => 2,
            1 => 3,
            _ => 0,
        };
        let mut layer_mask = 0b111u32;
        if shadow {
            let c = (pass - 2) as u32;
            layer_mask = if c >= s.shadow_cascades {
                0
            } else if c == 0 {
                0b011 // 地被不投影
            } else {
                0b001
            };
        }
        if pass == 0 && !s.hiz {
            layer_mask = 0;
        }
        let mut work = [self.instance_count, 0, 0, 0];
        let region = [0; 4];
        if let Some((block_offset, block_count)) = active_slice {
            work = [block_count * 64, block_count, block_offset, 1];
        }
        let voxel_origin = (v.camera.position.z - self.scatter_params.height_max - 32.0).max(0.0);
        CullViewGpu {
            view_proj: view_proj.to_cols_array_2d(),
            planes: planes.map(|p| p.to_array()),
            camera: v.camera.position.extend(proj_factor).to_array(),
            lod: [
                s.lod_budget_px * if shadow { s.shadow_lod_scale } else { 1.0 },
                // cascade ≥ 1 一律用最粗的 LOD。
                if pass >= 3 { 99.0 } else { 0.0 },
                s.understory_pixels.0,
                s.understory_pixels.1,
            ],
            fade: [
                s.ground_pixels.0,
                s.ground_pixels.1,
                s.tree_max_distance,
                TREE_SHADOW_DISTANCE,
            ],
            pass_index: pass as u32,
            mode,
            layer_mask,
            instance_count: self.instance_count,
            hiz_size: [self.hiz.size.0 as f32, self.hiz.size.1 as f32],
            hiz_mips: self.hiz.mips,
            bucket_count: self.bucket_count,
            command_capacity: self.command_capacity,
            voxel_origin,
            voxel_step: ((s.tree_max_distance - voxel_origin) / 4.0).max(50.0),
            shadow_understory_distance: s.understory_shadow_distance,
            work,
            region,
            density: [
                self.density[0],
                self.density[1],
                self.density[2],
                self.open_site_reach(),
            ],
            geometry_fade: [
                crate::representations::GEOMETRY_FADE_START,
                crate::representations::GEOMETRY_FADE_END,
            ],
            relief: self.scatter_params.micro.cull(),
            understory_voxel: [
                crate::representations::UNDERSTORY_VOXEL_PX_SCALE,
                crate::representations::UNDERSTORY_VOXEL_MAX,
                0.0,
                0.0,
            ],
        }
    }

    fn run_cull(&self, pass: &mut wgpu::ComputePass<'_>, p: usize) {
        let groups = self.cull_work_counts[p].div_ceil(256);
        pass.set_bind_group(0, &self.cull_bgs[p], &[]);
        pass.set_pipeline(&self.cull_clear);
        pass.dispatch_workgroups(self.bucket_count.div_ceil(64).max(1), 1, 1);
        if self.cull_work_counts[p] == 0
            || (p >= 2 && (p - 2) as u32 >= self.settings.shadow_cascades)
            || (p == 0 && !self.settings.hiz)
        {
            // Clear stale indirect counts/statistics, but do not scan millions
            // of slots for a view whose layer mask is identically zero.
            return;
        }
        let max_wg = self.max_workgroups_per_dim;
        let gx = groups.min(max_wg);
        let gy = groups.div_ceil(max_wg).max(1);
        pass.set_pipeline(&self.cull_classify);
        pass.dispatch_workgroups(gx, gy, 1);
        pass.set_pipeline(&self.cull_build);
        pass.dispatch_workgroups(1, 1, 1);
        pass.set_pipeline(&self.cull_compact);
        pass.dispatch_workgroups(gx, gy, 1);
        if self.has_clod && p < 2 && self.main_vis_active {
            pass.set_pipeline(&self.cull_clod_prepare);
            pass.set_bind_group(1, &self.clod_dispatch_bg, &[]);
            pass.dispatch_workgroups(1, 1, 1);
            pass.set_pipeline(&self.cull_clod_cull);
            pass.dispatch_workgroups_indirect(&self.clod_dispatch_buf, (p as u64) * 16);
        }
    }

    fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        p: usize,
        opaque: &wgpu::RenderPipeline,
        clod: Option<&wgpu::RenderPipeline>,
        masked: &wgpu::RenderPipeline,
    ) {
        let nb = self.command_capacity as u64;
        let stride = size_of::<DrawArgsGpu>() as u64;
        pass.set_bind_group(1, &self.draw_bgs[p * DRAW_KINDS], &[]);
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_pipeline(opaque);
        pass.multi_draw_indexed_indirect_count(
            &self.commands,
            (p as u64 * DRAW_KINDS as u64 * nb) * stride,
            &self.command_counts,
            (p as u64 * DRAW_KINDS as u64) * 4,
            self.command_capacity,
        );
        if p < 2
            && self.has_clod
            && self.main_vis_active
            && let Some(clod_pipe) = clod
        {
            pass.set_pipeline(clod_pipe);
            pass.draw_indirect(&self.cull_buffers.clod_state, (p as u64) * 64);
        }
        pass.set_bind_group(1, &self.draw_bgs[p * DRAW_KINDS + 1], &[]);
        pass.set_pipeline(masked);
        pass.multi_draw_indexed_indirect_count(
            &self.commands,
            (p as u64 * DRAW_KINDS as u64 * nb + nb) * stride,
            &self.command_counts,
            (p as u64 * DRAW_KINDS as u64 + 1) * 4,
            self.command_capacity,
        );
    }

    fn build_hiz(&self, ctx: &mut FrameCtx, mip0_only: bool) {
        let mut pass = ctx.begin_compute("veg:hiz");
        let count = if mip0_only {
            1
        } else {
            self.hiz.bind_groups.len()
        };
        for (m, bg) in self.hiz.bind_groups.iter().take(count).enumerate() {
            let w = (self.hiz.size.0 >> m).max(1);
            let h = (self.hiz.size.1 >> m).max(1);
            pass.set_pipeline(if m == 0 {
                &self.hiz_from_depth
            } else {
                &self.hiz_down
            });
            pass.set_bind_group(0, bg, &[]);
            pass.dispatch_workgroups(w.div_ceil(16), h.div_ceil(16), 1);
        }
    }

    fn voxel_bands(&self, ctx: &mut FrameCtx, p: usize) {
        let label = format!("veg:voxel{}", p + 1);
        if p == 0 {
            self.voxel_pass.clear_occ_depth(ctx.encoder);
            for band in 0..4 {
                if band > 0 {
                    self.voxel_pass.snapshot_occ_depth(ctx.encoder);
                }
                let shared = &ctx.shared.frame_bind_group;
                let mut pass = self.voxel_pass.begin_band(ctx, &label, band == 0);
                pass.set_bind_group(0, shared, &[]);
                pass.set_bind_group(2, &self.voxel_pass.hiz_group, &[]);
                self.draw_voxels(&mut pass, p, band);
            }
        } else {
            let shared = &ctx.shared.frame_bind_group;
            let mut pass = self.voxel_pass.begin_band(ctx, &label, true);
            pass.set_bind_group(0, shared, &[]);
            pass.set_bind_group(2, &self.voxel_pass.hiz_group, &[]);
            for band in 0..4 {
                self.draw_voxels(&mut pass, p, band);
            }
        }
        self.voxel_pass
            .resolve(ctx, &format!("veg:voxel-resolve{}", p + 1));
        if p == 0 {
            self.build_hiz(ctx, false);
        }
    }

    /// One main vegetation phase, via M7 Visibility Buffer, MSAA, or direct single-sample G-buffer.
    fn phase(&mut self, ctx: &mut FrameCtx, p: usize, label: &str) {
        let shared = ctx.shared;
        let is_primary = if self.settings.hiz { p == 0 } else { p == 1 };
        if self.settings.msaa {
            self.msaa.load(ctx, &format!("{label}:msaa-load"));
            let mut pass = self.msaa.pass(ctx, label);
            pass.set_bind_group(0, &shared.frame_bind_group, &[]);
            self.draw(
                &mut pass,
                p,
                &self.msaa_opaque,
                Some(&self.msaa_clod),
                &self.msaa_masked,
            );
            drop(pass);
            self.msaa.resolve(ctx, &format!("{label}:msaa-resolve"));
        } else if is_primary
            && self.settings.vis_buffer
            && self.main_vis_active
            && let Some(vis) = &self.vis_pipelines
        {
            if !ctx.opaque_cleared {
                drop(ctx.begin_opaque(label));
            }
            {
                let ts = ctx.timer.render_writes(label);
                let mut pass = ctx.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(label),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &vis.vis_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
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
                pass.set_bind_group(0, &shared.frame_bind_group, &[]);
                self.draw(&mut pass, p, &vis.opaque, Some(&vis.clod), &vis.masked);
            }
            {
                let ts = ctx.timer.render_writes(label);
                let att = |view| {
                    Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })
                };
                let mut pass = ctx.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(label),
                    color_attachments: &[
                        att(&ctx.targets.hdr_view),
                        att(&ctx.targets.albedo_view),
                        att(&ctx.targets.normal_view),
                    ],
                    depth_stencil_attachment: None,
                    timestamp_writes: ts,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&vis.resolve);
                pass.set_bind_group(0, &shared.frame_bind_group, &[]);
                pass.set_bind_group(1, &self.draw_bgs[p * DRAW_KINDS], &[]);
                pass.set_bind_group(2, &vis.resolve_bg, &[]);
                pass.draw(0..3, 0..1);
            }
        } else if !self.main_vis_active {
            if !ctx.opaque_cleared {
                drop(ctx.begin_opaque(label));
            } else {
                drop(ctx.begin_compute(label));
            }
        } else {
            let mut pass = ctx.begin_opaque(label);
            pass.set_bind_group(0, &shared.frame_bind_group, &[]);
            self.draw(
                &mut pass,
                p,
                &self.main_opaque,
                Some(&self.main_clod),
                &self.main_masked,
            );
        }
    }

    fn draw_voxels(&self, pass: &mut wgpu::RenderPass<'_>, p: usize, band: usize) {
        let nb = self.command_capacity as u64;
        let stride = size_of::<DrawArgsGpu>() as u64;
        pass.set_bind_group(1, &self.draw_bgs[p * DRAW_KINDS + 2 + band], &[]);
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_pipeline(&self.main_voxel);
        pass.multi_draw_indexed_indirect_count(
            &self.commands,
            (p as u64 * DRAW_KINDS as u64 * nb + (2 + band as u64) * nb) * stride,
            &self.command_counts,
            (p as u64 * DRAW_KINDS as u64 + 2 + band as u64) * 4,
            self.command_capacity,
        );
    }

    fn poll_stats(&mut self) {
        match self.stats_state.load(Ordering::Acquire) {
            STAGE_COPIED => {
                self.stats_state.store(STAGE_MAPPING, Ordering::Release);
                let st = self.stats_state.clone();
                self.stats_staging
                    .slice(..)
                    .map_async(wgpu::MapMode::Read, move |r| {
                        st.store(
                            if r.is_ok() { STAGE_MAPPED } else { STAGE_IDLE },
                            Ordering::Release,
                        );
                    });
            }
            STAGE_MAPPED => {
                if let Ok(view) = self.stats_staging.slice(..).get_mapped_range() {
                    let all_words: &[u32] = bytemuck::cast_slice(&view);
                    let nb = self.bucket_count as usize;
                    let counts = &all_words[..nb * PASSES];
                    let clod_words = &all_words[nb * PASSES..];
                    self.stats.asset_triangles_main.fill(0);
                    self.stats.asset_instances_main.fill(0);
                    self.stats.wood_triangles_main = 0;
                    for p in 0..PASSES {
                        let c = &counts[p * nb..(p + 1) * nb];
                        self.stats.instances[p] = c.iter().map(|&x| x as u64).sum();
                        if p < 2 {
                            self.stats.wood_triangles_main += self
                                .wood_buckets
                                .iter()
                                .map(|&b| c[b] as u64 * self.bucket_tris[b])
                                .sum::<u64>();
                            for ((&n, &tris), &asset) in
                                c.iter().zip(&self.bucket_tris).zip(&self.bucket_assets)
                            {
                                self.stats.asset_triangles_main[asset] += n as u64 * tris;
                                self.stats.asset_instances_main[asset] += n as u64;
                            }
                        }
                        self.stats.triangles[p] = c
                            .iter()
                            .zip(&self.bucket_tris)
                            .map(|(&x, &t)| x as u64 * t)
                            .sum();
                    }
                    let c0_clusters = clod_words.get(1).copied().unwrap_or(0) as u64;
                    let c1_clusters = clod_words.get(16 + 1).copied().unwrap_or(0) as u64;
                    let c0_tris = clod_words.get(8).copied().unwrap_or(0) as u64;
                    let c1_tris = clod_words.get(16 + 8).copied().unwrap_or(0) as u64;
                    self.stats.clod_clusters_main = c0_clusters + c1_clusters;
                    self.stats.clod_triangles_main = c0_tris + c1_tris;
                    self.stats.triangles[0] += c0_tris;
                    self.stats.triangles[1] += c1_tris;
                    self.stats.wood_triangles_main += c0_tris + c1_tris;
                }
                self.stats_staging.unmap();
                self.stats_state.store(STAGE_IDLE, Ordering::Release);
            }
            _ => {}
        }
    }
}

fn bge(binding: u32, resource: wgpu::BindingResource<'_>) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource }
}

impl RenderFeature for VegetationFeature {
    fn name(&self) -> &str {
        "vegetation"
    }

    fn tune(&mut self, gpu: &Gpu, tuning: &crate::tuning::RenderTuning) {
        let relief = crate::micro_relief::MicroReliefGpu::new(tuning.micro_relief);
        if !self.trees_pending && !relief.cache_matches(self.scatter_params.micro) {
            self.relief_refreshed = Some(HashSet::new());
        }
        self.scatter_params.micro = relief;
        self.density = tuning.vegetation.density.map(|v| v.clamp(0.0, 1.0));
        if !self.settings.apply_tuning(&tuning.vegetation) {
            return;
        }
        let base = draw_pass_params(&self.settings);
        for (i, buffer) in self.draw_pass_buffers.iter().enumerate() {
            let mut params = base;
            params.command_base[0] = i as u32 * self.command_capacity;
            params.command_base[1] = (i / DRAW_KINDS) as u32 * MAX_VISIBLE_CLUSTERS;
            gpu.queue
                .write_buffer(buffer, 0, bytemuck::bytes_of(&params));
        }
    }

    fn closeup(&self, gpu: &Gpu, around: Vec3, sun: Vec3) -> Option<(Vec3, Vec3)> {
        self.closeup_camera(gpu, around, sun)
    }

    fn capture_target(
        &self,
        gpu: &Gpu,
        around: Vec3,
        layer: u32,
        species: &str,
    ) -> Option<crate::frame::VegetationTarget> {
        self.probe_target(gpu, around, layer, species)
    }
    fn species_census(&self, gpu: &Gpu) -> Option<super::census::SpeciesCensus> {
        Some(self.census.run(gpu))
    }
    fn sync_stats(&mut self, gpu: &Gpu) {
        self.poll_stats();
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        self.poll_stats();
    }
    fn resize(&mut self, gpu: &Gpu, targets: &Targets) {
        self.hiz = Self::make_hiz(&gpu.device, targets, &self.hiz_from_depth, &self.hiz_down);
        self.cull_bgs = self.make_cull_bgs(&gpu.device);
        self.voxel_pass.resize(gpu, targets, &self.hiz.full_view);
        if let Some(vis) = &mut self.vis_pipelines {
            let (vis_view, resolve_bg) = VisPipelines::make_targets(
                &gpu.device,
                targets.size,
                &vis.resolve_layout,
                &self.commands,
                &self.index_buffer,
            );
            vis.vis_view = vis_view;
            vis.resolve_bg = resolve_bg;
        }
    }

    fn prepare(&mut self, ctx: &mut FrameCtx) {
        self.poll_stats();
        let req = self.tile_requests(ctx.view.camera.position);
        let q = &ctx.gpu.queue;
        self.active_blocks_cpu.clear();
        let max_crown_dist = if self.settings.voxels && self.all_trees_voxelized {
            crate::representations::GEOMETRY_FADE_END + self.max_sphere_pad
        } else {
            self.settings.tree_max_distance + self.max_sphere_pad
        };
        let max_geom_dist = max_crown_dist.max(self.open_site_reach() + self.max_sphere_pad);
        let main_slice = if self.settings.main_tile_culling {
            let mut blocks = std::mem::take(&mut self.active_blocks_cpu);
            let (slice, min_dist) = self.collect_view_blocks(ctx, None, 0b111, &mut blocks);
            self.active_blocks_cpu = blocks;
            self.main_vis_active = slice.1 > 0 && min_dist <= max_geom_dist;
            Some(slice)
        } else {
            self.main_vis_active = true;
            None
        };
        for p in 0..PASSES {
            let slice = if p < 2 {
                if p == 0 && !self.settings.hiz {
                    Some((0, 0))
                } else {
                    main_slice
                }
            } else if self.settings.shadow_tile_culling {
                let c = p - 2;
                let mask = if (c as u32) >= self.settings.shadow_cascades {
                    0
                } else if c == 0 {
                    0b011
                } else {
                    0b001
                };
                let mut blocks = std::mem::take(&mut self.active_blocks_cpu);
                let (s, _) = self.collect_view_blocks(ctx, Some(c), mask, &mut blocks);
                self.active_blocks_cpu = blocks;
                Some(s)
            } else {
                None
            };
            let view = self.cull_view(ctx, p, slice);
            self.cull_work_counts[p] = view.work[0];
            q.write_buffer(&self.cull_views[p], 0, bytemuck::bytes_of(&view));
        }
        if !self.active_blocks_cpu.is_empty() {
            q.write_buffer(
                &self.cull_buffers.active_blocks,
                0,
                bytemuck::cast_slice(&self.active_blocks_cpu),
            );
        }
        if !req.is_empty() {
            assert!(req.len() as u32 <= self.request_capacity);
            self.scatter_params.request_count = req.len() as u32;
            q.write_buffer(
                &self.scatter_params_buffer,
                0,
                bytemuck::bytes_of(&self.scatter_params),
            );
            q.write_buffer(&self.request_buffer, 0, bytemuck::cast_slice(&req));
            let requests = req.len() as u32;
            let x = requests.min(ctx.gpu.device.limits().max_compute_workgroups_per_dimension);
            let mut pass = ctx.begin_compute("veg:scatter");
            pass.set_pipeline(&self.scatter_pipeline);
            pass.set_bind_group(0, &self.scatter_bg, &[]);
            pass.dispatch_workgroups(x, requests.div_ceil(x), 1);
        }
        let mut pass = ctx.begin_compute("veg:cull");
        for p in [2, 3, 4, 5, 0] {
            self.run_cull(&mut pass, p);
        }
    }

    fn shadow(&mut self, ctx: &mut FrameCtx, cascade: u32) {
        if cascade >= self.settings.shadow_cascades {
            return;
        }
        let shared = ctx.shared;
        let mut pass = ctx.begin_shadow("shadow:veg", cascade);
        pass.set_bind_group(0, shared.shadow_bind_group(cascade), &[]);
        self.draw(
            &mut pass,
            2 + cascade as usize,
            &self.shadow_opaque,
            None,
            &self.shadow_masked,
        );
    }

    fn debug_overdraw(&self, ctx: &mut FrameCtx) {
        let ts = ctx.timer.render_writes("debug:overdraw");
        let mut pass = ctx.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("debug:overdraw"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &ctx.targets.hdr_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: ts,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &ctx.shared.frame_bind_group, &[]);
        if self.settings.hiz {
            self.draw(
                &mut pass,
                0,
                &self.overdraw,
                Some(&self.overdraw_clod),
                &self.overdraw,
            );
        }
        self.draw(
            &mut pass,
            1,
            &self.overdraw,
            Some(&self.overdraw_clod),
            &self.overdraw,
        );
    }

    fn opaque(&mut self, ctx: &mut FrameCtx) {
        if self.settings.hiz {
            self.phase(ctx, 0, "veg:phase1");
            self.build_hiz(ctx, self.settings.voxels);
            if self.settings.voxels {
                self.voxel_bands(ctx, 0);
            }
        }
        {
            let mut pass = ctx.begin_compute("veg:cull2");
            self.run_cull(&mut pass, 1);
        }
        self.phase(ctx, 1, "veg:phase2");
        if self.settings.voxels {
            if !self.settings.hiz {
                self.build_hiz(ctx, false);
            }
            self.voxel_bands(ctx, 1);
        }
        if self.stats_state.load(Ordering::Acquire) == STAGE_IDLE {
            let counts_bytes = self.counts.size();
            ctx.encoder.copy_buffer_to_buffer(
                &self.counts,
                0,
                &self.stats_staging,
                0,
                counts_bytes,
            );
            ctx.encoder.copy_buffer_to_buffer(
                &self.cull_buffers.clod_state,
                0,
                &self.stats_staging,
                counts_bytes,
                128,
            );
            self.stats_state.store(STAGE_COPIED, Ordering::Release);
        }
    }

    fn stats(&self, out: &mut Vec<(String, f64)>) {
        let s = &self.stats;
        let main_inst = s.instances[0] + s.instances[1];
        let main_tris = s.triangles[0] + s.triangles[1];
        out.push((
            "veg_wood_triangles_main".into(),
            s.wood_triangles_main as f64,
        ));
        out.push(("veg_clod_clusters_main".into(), s.clod_clusters_main as f64));
        out.push((
            "veg_clod_triangles_main".into(),
            s.clod_triangles_main as f64,
        ));
        out.push((
            "veg_stream_understory_radius".into(),
            self.understory.radius as f64,
        ));
        out.push(("veg_stream_ground_radius".into(), self.ground.radius as f64));
        out.push(("veg_instances_main".into(), main_inst as f64));
        out.push(("veg_triangles_main".into(), main_tris as f64));
        out.push(("veg_instances_phase1".into(), s.instances[0] as f64));
        out.push(("veg_instances_phase2".into(), s.instances[1] as f64));
        out.push((
            "veg_instances_shadow".into(),
            s.instances[2..].iter().sum::<u64>() as f64,
        ));
        out.push((
            "veg_triangles_shadow".into(),
            s.triangles[2..].iter().sum::<u64>() as f64,
        ));
        out.push(("veg_instance_slots".into(), s.instance_slots as f64));
        out.push((
            "veg_cull_slots_main".into(),
            (self.cull_work_counts[0] + self.cull_work_counts[1]) as f64,
        ));
        out.push((
            "veg_cull_slots_shadow".into(),
            self.cull_work_counts
                [2..2 + self.settings.shadow_cascades.min(SHADOW_CASCADES as u32) as usize]
                .iter()
                .map(|&v| v as f64)
                .sum(),
        ));
        for (id, &triangles) in self.asset_ids.iter().zip(&s.asset_triangles_main) {
            out.push((format!("veg_triangles:{id}"), triangles as f64));
        }
        for (id, &instances) in self.asset_ids.iter().zip(&s.asset_instances_main) {
            out.push((format!("veg_instances:{id}"), instances as f64));
        }
        let _ = (
            &self.layer_slot_base,
            &self.layer_capacity,
            &self.hiz.texture,
        );
    }
}

#[allow(dead_code)]
fn _assert_vertex_size() {
    const { assert!(size_of::<VegVertex>() == 32) };
}

#[cfg(test)]
mod capture_target_tests {
    use super::*;

    #[test]
    fn tree_approach_faces_outside_crown_independently_of_leaf_winding() {
        let mut anchors = [
            LeafAnchor {
                position: Vec3::new(3.0, 0.0, 8.0),
                normal: Vec3::Z,
            },
            LeafAnchor {
                position: Vec3::new(5.0, 0.0, 7.0),
                normal: -Vec3::X,
            },
        ];
        let (leaf, direction) = exterior_leaf(&anchors).unwrap();
        assert_eq!(leaf.position, anchors[1].position);
        assert!(direction.x > 0.9 && direction.z > 0.0);
        // Alpha-tested blades are double-sided: winding is not an approach side.
        anchors[1].normal = -anchors[1].normal;
        let (flipped, flipped_direction) = exterior_leaf(&anchors).unwrap();
        assert_eq!(flipped.position, leaf.position);
        assert_eq!(flipped_direction, direction);
    }
}

/// Projected-size extent of a ground/understorey plant (veg_common.wgsl
/// `vegetation_coverage`): geometric mean of height and width, width capped at
/// twice the height. Keep both in step: the stream window must reach every
/// plant before its coverage ramp starts.
pub(crate) fn visibility_extent(height: f32, width: f32) -> f32 {
    let height = height.max(0.05);
    (height * width.min(2.0 * height).max(0.05))
        .sqrt()
        .max(0.05)
}

#[cfg(test)]
mod visibility_extent_tests {
    use super::visibility_extent;
    #[test]
    fn spreading_plants_count_their_width_and_mats_are_capped() {
        // A 0.68 m fern with 1.07 m fronds reads larger than its height.
        assert!((visibility_extent(0.68, 1.07) - (0.68f32 * 1.07).sqrt()).abs() < 1e-5);
        // Tall narrow stems count their width too (was min(h, w)).
        assert!(visibility_extent(1.86, 1.02) > 1.02);
        // A 4.7 m-wide, 1.15 m-tall mat is capped at 2x height.
        assert!((visibility_extent(1.15, 4.67) - (1.15f32 * 2.3).sqrt()).abs() < 1e-5);
    }
}
