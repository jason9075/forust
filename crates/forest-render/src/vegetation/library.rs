//! 植被資產庫（CPU 端）：讀 `assets/forest.toml` 與已烘焙的 `.fasset`，把 PointInstancer
//! 展開成每個資產一份頂點，並為每一級離散 LOD 產生 index range（不透明 / alpha-test 分開）。
//!
//! 這裡只讀取與重排已烘焙資料（解碼量化、套 instance transform），不做任何幾何簡化。
//! 下一個任務的 meshlet 叢集會以同一份合併頂點 buffer 為基礎，另外加 cluster 表。

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use bytemuck::{Pod, Zeroable};
use forest_asset::{
    MATERIAL_ALPHA_TEST, MATERIAL_BARK, MATERIAL_LEAF, MATERIAL_SUBSURFACE, MATERIAL_WIND,
    MappedAsset, NO_TEXTURE,
};
use glam::{Mat4, Vec2, Vec3};
use serde::Deserialize;

#[path = "v2.rs"]
mod v2;
use super::gpu_types::ClodClusterGpu;
pub use v2::{InnerTransform, PART_CLOD_SHADOW_ONLY, PartDraw};

// Benchmark reference: use the same v2 files, terrain and shaders while keeping
// the pre-v2 geometry decisions. Set only on the baseline subprocess.
fn v2_enabled(a: &forest_asset::AssetView<'_>) -> bool {
    a.header().version >= 2 && std::env::var_os("FOREST_VEG_V1").is_none()
}

/// 散佈分層。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer {
    Tree,
    Understory,
    Groundcover,
}

impl Layer {
    pub fn index(self) -> u32 {
        match self {
            Self::Tree => 0,
            Self::Understory => 1,
            Self::Groundcover => 2,
        }
    }
}

#[derive(Debug, Deserialize)]
struct Manifest {
    assets: Vec<ManifestAsset>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ManifestAsset {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub layer: String,
    pub density_per_m2: f32,
    /// Bank placement metadata; never grants permission to scatter across a forest.
    #[serde(default)]
    pub riparian: bool,
    /// Equivalent-elevation range in metres; absent = every elevation.
    #[serde(default)]
    pub elevation: Option<[f32; 2]>,
    /// Fade width outside each end of `elevation`, metres.
    #[serde(default)]
    pub elevation_fade_m: Option<f32>,
    /// Terrain moisture range 0..1; absent = the kind's built-in rule.
    #[serde(default)]
    pub moisture_preference: Option<[f32; 2]>,
}

/// 合併頂點（32 bytes），與 `veg_common.wgsl` 的 `VegVertex` 對齊。
/// 位置是資產座標（Z-up、公尺，原點在樹根附近）。
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable, PartialEq)]
pub struct VegVertex {
    pub position: [f32; 3],
    /// 八面體法線，snorm16x2。
    pub normal: u32,
    /// 八面體切線，snorm16x2。
    pub tangent: u32,
    pub uv: [f32; 2],
    /// bits 0..12 全域材質編號、bit 12 切線正負號（1 = -1）、16..23 徑向風權重（0..127）、24..31 高度風權重。
    pub misc: u32,
}

pub const MISC_TANGENT_NEG: u32 = 1 << 12;

/// 一級 LOD 的 index range（全域 index buffer，index 是全域頂點編號）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LodRange {
    pub opaque_first: u32,
    pub opaque_count: u32,
    pub masked_first: u32,
    pub masked_count: u32,
    /// 這一級的幾何誤差（公尺，資產座標）。
    pub error: f32,
    pub parts: Vec<PartDraw>,
}

impl LodRange {
    pub fn triangles(&self) -> u32 {
        if self.parts.is_empty() {
            (self.opaque_count + self.masked_count) / 3
        } else {
            self.parts
                .iter()
                .map(|p| p.index_count / 3 * p.inner_count)
                .sum::<u32>()
        }
    }
}

/// 材質（與 `VegMaterial` 對齊）。貼圖編號是 binding array 的全域索引，`u32::MAX` 表示沒有。
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct VegMaterialGpu {
    pub base_color: [f32; 4],
    pub base_tex: u32,
    pub normal_tex: u32,
    pub orm_tex: u32,
    /// forest_asset 的 MATERIAL_* 旗標。
    pub flags: u32,
    pub alpha_cutoff: f32,
    pub roughness: f32,
    pub subsurface: f32,
    /// Packed T13 optics from the ORM descriptor; size/layout remains 48 bytes.
    pub optics: u32,
}

/// 展開後單一資產允許的最大頂點數。PointInstancer 會把 prototype 乘上 instance 數，
/// 巨型樹展開可達數億頂點（曾因此吃光 40 GB RAM），超過就排除。
pub const MAX_FLAT_VERTICES: u64 = 1_500_000;
/// 最低一級 LOD 展開後允許的最大三角形數：再多就無法在森林中大量繪製。
pub const MAX_LOWEST_LOD_TRIANGLES: u64 = 25_000;
/// 整個植被庫在 CPU 端（頂點 + index）允許的最大位元組數；超過就在配置前報錯。
pub const MAX_LIBRARY_CPU_BYTES: u64 = 2 << 30;

/// 只讀表頭與 LOD 表算出的展開規模（不配置大陣列）。
#[derive(Clone, Debug)]
pub struct AssetPlan {
    pub id: String,
    pub path: PathBuf,
    pub flat_vertices: u64,
    /// 每級展開後的三角形數。
    pub lod_triangles: Vec<u64>,
    /// 排除原因；`None` 表示接受。
    pub rejected: Option<String>,
    pub stored_bytes: Option<u64>,
    pub clod_bytes: u64,
}

impl AssetPlan {
    /// 接受時展開後佔用的 CPU 位元組（頂點 + 各級 index）。
    /// 含稀疏化等級的上界（最多多複製 60% 頂點、最低級再多三份 index）。
    pub fn cpu_bytes(&self) -> u64 {
        if let Some(bytes) = self.stored_bytes {
            return bytes;
        }
        let lowest = *self.lod_triangles.last().unwrap_or(&0);
        self.flat_vertices * 8 / 5 * size_of::<VegVertex>() as u64
            + (self.lod_triangles.iter().sum::<u64>() + lowest * 3) * 12
            + self.clod_bytes
    }
}

/// 計算單一資產展開規模。
pub fn plan_asset(id: &str, path: &Path) -> Result<AssetPlan> {
    let map = MappedAsset::open(path).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
    let a = map
        .view()
        .map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
    if v2_enabled(&a) && (!a.whole_tree_lods()?.is_empty() || a.instances()?.is_empty()) {
        return v2::plan(id, path, &a);
    }
    let err = |e: forest_asset::AssetError| anyhow::anyhow!("{}: {e}", path.display());
    let meshes = a.meshes().map_err(err)?;
    let lods = a.lods().map_err(err)?;
    let protos = a.prototypes().map_err(err)?;
    let levels = meshes.iter().map(|m| m.lod_count.max(1)).max().unwrap_or(1) as usize;
    let mut verts = 0u64;
    let mut tris = vec![0u64; levels];
    let mut add = |mi: usize, times: u64| {
        let m = &meshes[mi];
        verts += m.vertex_count as u64 * times;
        for (l, t) in tris.iter_mut().enumerate() {
            let n = if m.lod_count == 0 {
                (m.index_count / 3) as u64
            } else {
                let k = (l as u32).min(m.lod_count - 1);
                lods[(m.first_lod + k) as usize].triangle_count as u64
            };
            *t += n * times;
        }
    };
    for (mi, m) in meshes.iter().enumerate() {
        if m.prototype_id < 0 {
            add(mi, 1);
        }
    }
    for p in protos {
        for mi in p.first_mesh..p.first_mesh + p.mesh_count {
            add(mi as usize, p.instance_count as u64);
        }
    }
    let lowest = *tris.last().unwrap_or(&0);
    let rejected = if verts > MAX_FLAT_VERTICES {
        Some(format!("展開後 {verts} 頂點 > {MAX_FLAT_VERTICES}"))
    } else if lowest > MAX_LOWEST_LOD_TRIANGLES {
        Some(format!(
            "最低 LOD 展開後 {lowest} 三角形 > {MAX_LOWEST_LOD_TRIANGLES}"
        ))
    } else {
        None
    };
    let h = a.header();
    let clod_bytes = (h.cluster_count as u64) * size_of::<ClodClusterGpu>() as u64
        + (h.cluster_vertex_count as u64) * 4
        + (h.cluster_triangle_byte_count as u64)
        + 16;
    Ok(AssetPlan {
        id: id.to_owned(),
        path: path.to_owned(),
        flat_vertices: verts,
        lod_triangles: tris,
        rejected,
        stored_bytes: None,
        clod_bytes,
    })
}

pub struct VegAsset {
    pub id: String,
    pub kind: String,
    pub layer: Layer,
    pub density_per_m2: f32,
    pub riparian: bool,
    pub elevation: Option<[f32; 2]>,
    pub elevation_fade_m: Option<f32>,
    pub moisture_preference: Option<[f32; 2]>,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    /// 資產座標的包圍球（xyz 中心、w 半徑）。
    pub sphere: [f32; 4],
    pub lods: Vec<LodRange>,
    pub first_vertex: u32,
    pub vertex_count: u32,
    /// `.fasset` 路徑（GPU 上傳時以 mmap 直接讀貼圖）。
    pub path: PathBuf,
    /// 本資產第一張貼圖的全域編號。
    pub texture_base: u32,
    pub near_lods: u32,
    pub clod_first: u32,
    pub clod_count: u32,
    pub clod_bound_radius: f32,
    pub clod_replaces_v1_opaque: bool,
}

impl VegAsset {
    pub fn height(&self) -> f32 {
        self.bounds_max.z - self.bounds_min.z.min(0.0)
    }
}

/// 全部資產合併後的 CPU 資料。
pub struct VegLibraryData {
    pub assets: Vec<VegAsset>,
    pub vertices: Vec<VegVertex>,
    pub indices: Vec<u32>,
    pub materials: Vec<VegMaterialGpu>,
    /// 全部資產的貼圖總數（貼圖本身不在 CPU 保留）。
    pub texture_count: u32,
    /// 被排除的資產與原因。
    pub rejected: Vec<(String, String)>,
    pub inner_transforms: Vec<InnerTransform>,
    pub clod_clusters: Vec<ClodClusterGpu>,
    pub clod_vertices: Vec<u32>,
    pub clod_triangles: Vec<u8>,
}

pub fn oct_encode(n: Vec3) -> u32 {
    let n = n / (n.x.abs() + n.y.abs() + n.z.abs()).max(1e-20);
    let mut p = Vec2::new(n.x, n.y);
    if n.z < 0.0 {
        p = (Vec2::ONE - Vec2::new(p.y.abs(), p.x.abs())) * Vec2::new(p.x.signum(), p.y.signum());
    }
    let q = |v: f32| ((v.clamp(-1.0, 1.0) * 32767.0).round() as i16) as u16 as u32;
    q(p.x) | (q(p.y) << 16)
}

pub fn oct_decode(e: u32) -> Vec3 {
    let x = (e & 0xffff) as u16 as i16 as f32 / 32767.0;
    let y = (e >> 16) as u16 as i16 as f32 / 32767.0;
    oct_decode_f(x, y)
}

fn oct_decode_f(x: f32, y: f32) -> Vec3 {
    let mut n = Vec3::new(x, y, 1.0 - x.abs() - y.abs());
    let t = (-n.z).max(0.0);
    n.x += if n.x >= 0.0 { -t } else { t };
    n.y += if n.y >= 0.0 { -t } else { t };
    n.normalize_or(Vec3::Z)
}

fn layer_of(s: &str) -> Result<Layer> {
    Ok(match s {
        "tree" => Layer::Tree,
        "understory" => Layer::Understory,
        "groundcover" => Layer::Groundcover,
        other => bail!("未知散佈層 {other}"),
    })
}

pub fn read_manifest(path: &Path) -> Result<Vec<ManifestAsset>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("讀取 {}", path.display()))?;
    let m: Manifest = toml::from_str(&text).with_context(|| format!("解析 {}", path.display()))?;
    Ok(m.assets)
}

/// 單一資產展開結果（各自的頂點、以本地頂點編號表示的 index）。
struct Flattened {
    vertices: Vec<VegVertex>,
    /// 每級 LOD：(不透明 indices, alpha-test indices, 誤差)。
    lods: Vec<(Vec<u32>, Vec<u32>, f32)>,
    materials: Vec<VegMaterialGpu>,
    header_bounds: (Vec3, Vec3, [f32; 4]),
    inner_transforms: Vec<InnerTransform>,
    parts: Vec<Vec<PartDraw>>,
    near_lods: u32,
    clod_clusters: Vec<ClodClusterGpu>,
    clod_vertices: Vec<u32>,
    clod_triangles: Vec<u8>,
    clod_replaces_v1_opaque: bool,
}

fn flatten(path: &Path, kind: &str, material_base: u32, texture_base: u32) -> Result<Flattened> {
    let woody = matches!(
        kind,
        "hero" | "medium_tree" | "sapling" | "seedling" | "shrub"
    );
    let map = MappedAsset::open(path).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
    let a = map
        .view()
        .map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
    let err = |e: forest_asset::AssetError| anyhow::anyhow!("{}: {e}", path.display());
    let h = a.header();
    let verts = a.vertices().map_err(err)?;
    let idx = a.indices().map_err(err)?;
    let meshes = a.meshes().map_err(err)?;
    let lods = a.lods().map_err(err)?;
    let mats = a.materials().map_err(err)?;
    let instances = a.instances().map_err(err)?;
    let prototypes = a.prototypes().map_err(err)?;

    // 每個「部件」= (mesh, 資產座標 transform)。
    let mut parts: Vec<(usize, Mat4)> = Vec::new();
    for (mi, m) in meshes.iter().enumerate() {
        if m.prototype_id < 0 {
            parts.push((mi, Mat4::IDENTITY));
        }
    }
    for inst in instances {
        let p = &prototypes[inst.prototype_id as usize];
        let t = Mat4::from_cols_array(&inst.transform);
        for mi in p.first_mesh..p.first_mesh + p.mesh_count {
            parts.push((mi as usize, t));
        }
    }

    let tex_index = |t: u32| {
        if t == NO_TEXTURE {
            u32::MAX
        } else {
            texture_base + t
        }
    };
    // 材質旗標：baker 依名稱分類，名稱是通用的「UnrealMaterial」時旗標會是空的。
    // 橋接：使用它的 mesh 若是卡片結構（每三角形 ≥ 1.6 頂點），視為葉片。
    let mut eff_flags: Vec<u32> = mats.iter().map(|m| m.flags).collect();
    let mut eff_cutoff: Vec<f32> = mats.iter().map(|m| m.alpha_cutoff).collect();
    let mut eff_ss: Vec<f32> = mats.iter().map(|m| m.subsurface_weight).collect();
    for m in meshes {
        let mat = m.material_id as usize;
        let known = MATERIAL_LEAF | MATERIAL_BARK | MATERIAL_ALPHA_TEST;
        let tris = (m.index_count / 3).max(1);
        if woody && eff_flags[mat] & known == 0 && m.vertex_count as f32 / tris as f32 >= 1.6 {
            eff_flags[mat] |=
                MATERIAL_LEAF | MATERIAL_ALPHA_TEST | MATERIAL_SUBSURFACE | MATERIAL_WIND;
            eff_cutoff[mat] = 0.5;
            eff_ss[mat] = 0.6;
        }
        // 木本資產中 alpha-test 而非樹皮的材質＝葉片（baker 名稱分類漏掉時補上旗標）。
        if woody
            && eff_flags[mat] & MATERIAL_ALPHA_TEST != 0
            && eff_flags[mat] & (MATERIAL_BARK | MATERIAL_LEAF) == 0
        {
            eff_flags[mat] |= MATERIAL_LEAF | MATERIAL_SUBSURFACE | MATERIAL_WIND;
            eff_ss[mat] = eff_ss[mat].max(0.6);
        }
        if eff_flags[mat] & MATERIAL_LEAF != 0
            && eff_flags[mat] & MATERIAL_ALPHA_TEST == 0
            && eff_cutoff[mat] <= 0.0
        {
            // 葉片材質沒有 cutoff：仍以 0.5 alpha-test，避免卡片方框。
            eff_flags[mat] |= MATERIAL_ALPHA_TEST;
            eff_cutoff[mat] = 0.5;
        }
    }
    let materials: Vec<VegMaterialGpu> = mats
        .iter()
        .enumerate()
        .map(|(i, m)| VegMaterialGpu {
            base_color: m.base_color_factor,
            base_tex: tex_index(m.base_color_texture),
            normal_tex: tex_index(m.normal_texture),
            orm_tex: tex_index(m.orm_texture),
            flags: eff_flags[i],
            alpha_cutoff: eff_cutoff[i],
            roughness: m.roughness_factor,
            subsurface: eff_ss[i],
            optics: a
                .textures()
                .ok()
                .and_then(|t| t.get(m.orm_texture as usize))
                .map_or(0, |t| t.flags),
        })
        .collect();

    if v2_enabled(&a) && !a.whole_tree_lods()?.is_empty() {
        return v2::flatten(&a, material_base, materials);
    }

    let level_count = meshes.iter().map(|m| m.lod_count.max(1)).max().unwrap_or(1) as usize;
    let mut out_vertices = Vec::new();
    let mut out_lods: Vec<(Vec<u32>, Vec<u32>, f32)> = (0..level_count)
        .map(|_| (Vec::new(), Vec::new(), 0.0))
        .collect();
    let v1_all_opaque_clod = v2::clod_enabled(&a)
        && instances.is_empty()
        && meshes.iter().any(|m| {
            let fl = eff_flags[m.material_id as usize];
            fl & MATERIAL_ALPHA_TEST == 0
        })
        && meshes.iter().all(|m| {
            let fl = eff_flags[m.material_id as usize];
            (fl & MATERIAL_ALPHA_TEST != 0) || v2::is_clod_eligible(m, fl)
        });
    let mut clod_clusters = Vec::new();
    let mut clod_vertices = Vec::new();
    let mut clod_triangles = Vec::new();
    for (mi, t) in &parts {
        let m = &meshes[*mi];
        let scale = t
            .x_axis
            .truncate()
            .length()
            .max(t.y_axis.truncate().length())
            .max(t.z_axis.truncate().length());
        let base = out_vertices.len() as u32;
        let pmin = Vec3::from(m.position_min);
        let pscale = Vec3::from(m.position_scale);
        let uvmin = Vec2::from(m.uv_min);
        let uvscale = Vec2::from(m.uv_scale);
        let mat = material_base + m.material_id;
        let normal_m = t.inverse().transpose();
        for v in &verts[m.first_vertex as usize..(m.first_vertex + m.vertex_count) as usize] {
            let p = pmin
                + Vec3::new(
                    v.position[0] as f32,
                    v.position[1] as f32,
                    v.position[2] as f32,
                ) * pscale;
            let n = oct_decode_f(
                v.normal_oct[0] as f32 / 32767.0,
                v.normal_oct[1] as f32 / 32767.0,
            );
            let tg = oct_decode_f(
                v.tangent_oct[0] as f32 / 32767.0,
                v.tangent_oct[1] as f32 / 32767.0,
            );
            let uv = uvmin + Vec2::new(v.uv[0] as f32, v.uv[1] as f32) * uvscale;
            let wp = t.transform_point3(p);
            let wn = normal_m.transform_vector3(n).normalize_or(Vec3::Z);
            let wt = t.transform_vector3(tg).normalize_or(Vec3::X);
            let neg = v.wind_radial & 0x80 != 0;
            out_vertices.push(VegVertex {
                position: wp.to_array(),
                normal: oct_encode(wn),
                tangent: oct_encode(wt),
                // USD st 原點在左下；wgpu 貼圖原點在左上。
                uv: [uv.x, 1.0 - uv.y],
                misc: (mat & 0xfff)
                    | if neg { MISC_TANGENT_NEG } else { 0 }
                    | (((v.wind_radial & 0x7f) as u32) << 16)
                    | ((v.wind_height as u32) << 24),
            });
        }
        let masked = eff_flags[m.material_id as usize] & MATERIAL_ALPHA_TEST != 0;
        if v1_all_opaque_clod && !masked {
            v2::extract_mesh_clod(
                &a,
                m,
                eff_flags[m.material_id as usize],
                |src_vid| base + (src_vid - m.first_vertex),
                &mut clod_clusters,
                &mut clod_vertices,
                &mut clod_triangles,
            )?;
        }
        let mesh_lods = &lods[m.first_lod as usize..(m.first_lod + m.lod_count) as usize];
        for (level, out) in out_lods.iter_mut().enumerate() {
            let source_id = m.first_lod + (level as u32).min(m.lod_count.saturating_sub(1));
            if let Some(corrected) = a.corrected_lod(source_id)?.filter(|_| v2_enabled(&a)) {
                v2::append_geometry(&a, corrected, material_base, &mut out_vertices, &mut out.1)?;
                out.2 = out.2.max(corrected.geometric_error);
                continue;
            }
            let (range, error) = match mesh_lods.get(level).or(mesh_lods.last()) {
                Some(l) => ((l.first_index, l.index_count), l.geometric_error),
                None => ((m.first_index, m.index_count), 0.0),
            };
            let src = &idx[range.0 as usize..(range.0 + range.1) as usize];
            let dst = if masked { &mut out.1 } else { &mut out.0 };
            dst.extend(src.iter().map(|i| base + (i - m.first_vertex)));
            out.2 = out.2.max(error * scale);
        }
    }

    if !v2_enabled(&a) {
        append_thinned_levels(&mut out_vertices, &mut out_lods);
    }
    if !clod_clusters.is_empty() {
        clod_clusters.sort_by(|a, b| b.parent_error.total_cmp(&a.parent_error));
    }
    Ok(Flattened {
        vertices: out_vertices,
        lods: out_lods,
        materials,
        header_bounds: (
            Vec3::from(h.bounds_min),
            Vec3::from(h.bounds_max),
            h.bounding_sphere,
        ),
        inner_transforms: Vec::new(),
        parts: Vec::new(),
        near_lods: 0,
        clod_clusters,
        clod_vertices,
        clod_triangles,
        clod_replaces_v1_opaque: v1_all_opaque_clod,
    })
}

/// 遠景葉片稀疏化保留的卡片比例。
pub const THIN_FRACTIONS: [f32; 3] = [0.35, 0.12, 0.04];

fn hash32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

/// 在最後一級 LOD 之後追加稀疏化等級：以 union-find 把 alpha-test 三角形分成卡片（連通元件），
/// 依雜湊排序後取前綴，留下的卡片以自身中心放大（f^-0.4）補償覆蓋。只重排既有三角形與複製頂點。
fn append_thinned_levels(vertices: &mut Vec<VegVertex>, lods: &mut Vec<(Vec<u32>, Vec<u32>, f32)>) {
    let Some(last) = lods.last() else { return };
    let (opaque, masked) = (last.0.clone(), last.1.clone());
    let base_error = last.2;
    if masked.len() < 3 * 64 {
        return;
    }
    // union-find
    let mut parent: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    fn find(p: &mut std::collections::HashMap<u32, u32>, x: u32) -> u32 {
        let mut r = x;
        while let Some(&n) = p.get(&r) {
            if n == r {
                break;
            }
            r = n;
        }
        let mut c = x;
        while c != r {
            let n = p[&c];
            p.insert(c, r);
            c = n;
        }
        r
    }
    let (tris, _) = masked.as_chunks::<3>();
    for t in tris {
        for &v in t {
            parent.entry(v).or_insert(v);
        }
        let a = find(&mut parent, t[0]);
        for &v in &t[1..] {
            let b = find(&mut parent, v);
            if a != b {
                parent.insert(b, a);
            }
        }
    }
    let mut groups: std::collections::HashMap<u32, Vec<[u32; 3]>> =
        std::collections::HashMap::new();
    for t in tris {
        let r = find(&mut parent, t[0]);
        groups.entry(r).or_default().push(*t);
    }
    let mut cards: Vec<(u32, Vec<[u32; 3]>)> = groups.into_iter().collect();
    cards.sort_by_key(|(r, _)| (hash32(*r), *r));
    if cards.len() < 32 {
        return;
    }
    let pos = |v: &VegVertex| Vec3::from(v.position);
    let mut mean_radius = 0.0f32;
    let centers: Vec<(Vec3, f32)> = cards
        .iter()
        .map(|(_, tris)| {
            let vs: Vec<u32> = tris.iter().flatten().copied().collect();
            let c = vs.iter().map(|&i| pos(&vertices[i as usize])).sum::<Vec3>() / vs.len() as f32;
            let r = vs
                .iter()
                .map(|&i| pos(&vertices[i as usize]).distance(c))
                .fold(0.0, f32::max);
            (c, r)
        })
        .collect();
    for (_, r) in &centers {
        mean_radius += r / centers.len() as f32;
    }
    for (k, f) in THIN_FRACTIONS.into_iter().enumerate() {
        let keep = ((cards.len() as f32 * f).ceil() as usize).max(1);
        // 面積補償：保留比例 f 的卡片各放大 f^-1/2 倍，總覆蓋面積不變。
        let scale = f.powf(-0.5);
        let mut out = Vec::new();
        for ((_, tris), (c, _)) in cards.iter().zip(&centers).take(keep) {
            let mut remap: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
            for t in tris {
                for &v in t {
                    let nv = *remap.entry(v).or_insert_with(|| {
                        let mut vv = vertices[v as usize];
                        let p = *c + (pos(&vv) - *c) * scale;
                        vv.position = p.to_array();
                        vertices.push(vv);
                        vertices.len() as u32 - 1
                    });
                    out.push(nv);
                }
            }
        }
        // 誤差＝卡片放大造成的邊緣位移。最粗一級不畫枝幹（遠處被樹冠完全遮住）。
        let error = base_error.max(mean_radius * (scale - 1.0) * 0.5);
        let last = k + 1 == THIN_FRACTIONS.len();
        lods.push((if last { Vec::new() } else { opaque.clone() }, out, error));
    }
}

// Exact attribute sharing across the selected stored LODs. Quantized levels
// often repeat vertices; keep the first occurrence and preserve every triangle.
fn compact_stored_vertices(f: &mut Flattened) {
    let mut lookup = std::collections::HashMap::<[u32; 8], u32>::new();
    let mut vertices = Vec::new();
    let remap: Vec<u32> = f
        .vertices
        .iter()
        .map(|v| {
            let key = bytemuck::cast::<VegVertex, [u32; 8]>(*v);
            *lookup.entry(key).or_insert_with(|| {
                let next = vertices.len() as u32;
                vertices.push(*v);
                next
            })
        })
        .collect();
    for (opaque, masked, _) in &mut f.lods {
        for index in opaque.iter_mut().chain(masked.iter_mut()) {
            *index = remap[*index as usize];
        }
    }
    for index in &mut f.clod_vertices {
        *index = remap[*index as usize];
    }
    f.vertices = vertices;
}

/// 找烘焙目錄：明確指定 > `FOREST_BAKED` > `baked/`。
pub fn default_baked_dir() -> PathBuf {
    std::env::var_os("FOREST_BAKED")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("baked"))
}

impl VegLibraryData {
    /// 讀 manifest 中找得到 `.fasset` 且規模可接受的資產。先只算規模；
    /// 總量超過 [`MAX_LIBRARY_CPU_BYTES`] 時在配置任何大陣列前就報錯。
    pub fn load(manifest: &Path, baked_dir: &Path) -> Result<Self> {
        let entries = read_manifest(manifest)?;
        let mut rejected = Vec::new();
        let mut accepted = Vec::new();
        for e in entries {
            let path = baked_dir.join(format!("{}.fasset", e.id));
            if !path.exists() {
                rejected.push((e.id.clone(), "找不到烘焙檔".to_owned()));
                continue;
            }
            let plan = plan_asset(&e.id, &path)?;
            match &plan.rejected {
                Some(why) => rejected.push((e.id.clone(), why.clone())),
                None => accepted.push((e, plan)),
            }
        }
        let total: u64 = accepted.iter().map(|(_, p)| p.cpu_bytes()).sum();
        anyhow::ensure!(
            total <= MAX_LIBRARY_CPU_BYTES,
            "植被庫展開後需 {} MB，超過上限 {} MB",
            total >> 20,
            MAX_LIBRARY_CPU_BYTES >> 20
        );

        // 依序決定材質 / 貼圖的全域編號（只讀表頭）。
        let mut mat_base = Vec::new();
        let mut tex_base = Vec::new();
        let (mut m, mut t) = (0u32, 0u32);
        for (_, plan) in &accepted {
            let map = MappedAsset::open(&plan.path)
                .map_err(|err| anyhow::anyhow!("{}: {err}", plan.id))?;
            let v = map
                .view()
                .map_err(|err| anyhow::anyhow!("{}: {err}", plan.id))?;
            mat_base.push(m);
            tex_base.push(t);
            m += v.header().material_count;
            t += v.header().texture_count;
        }
        let texture_count = t;

        let mut data = VegLibraryData {
            assets: Vec::new(),
            vertices: Vec::with_capacity(
                accepted.iter().map(|(_, p)| p.flat_vertices as usize).sum(),
            ),
            indices: Vec::new(),
            materials: Vec::new(),
            texture_count,
            rejected,
            inner_transforms: vec![InnerTransform::identity()],
            clod_clusters: Vec::new(),
            clod_vertices: Vec::new(),
            clod_triangles: Vec::new(),
        };
        // 逐一展開（不平行，峰值記憶體 = 單一資產暫存 + 累積結果）。
        for (i, (e, plan)) in accepted.iter().enumerate() {
            let mut f = flatten(&plan.path, &e.kind, mat_base[i], tex_base[i])?;
            if plan.stored_bytes.is_some() {
                compact_stored_vertices(&mut f);
            }
            // 稀疏化等級最多再複製 Σ THIN_FRACTIONS 份葉片頂點。
            debug_assert!(
                f.vertices.len() as u64 * size_of::<VegVertex>() as u64 <= plan.cpu_bytes()
            );
            let inner_base = data.inner_transforms.len() as u32;
            data.inner_transforms.extend(f.inner_transforms);
            let first_vertex = data.vertices.len() as u32;
            let vertex_count = f.vertices.len() as u32;
            data.vertices.extend(f.vertices);
            let mut lods = Vec::new();
            for (level, (op, ma, error)) in f.lods.into_iter().enumerate() {
                let opaque_first = data.indices.len() as u32;
                data.indices.extend(op.iter().map(|i| i + first_vertex));
                let masked_first = data.indices.len() as u32;
                data.indices.extend(ma.iter().map(|i| i + first_vertex));
                lods.push(LodRange {
                    opaque_first,
                    opaque_count: op.len() as u32,
                    masked_first,
                    masked_count: ma.len() as u32,
                    error,
                    parts: f
                        .parts
                        .get(level)
                        .cloned()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|mut p| {
                            p.first_index += opaque_first;
                            p.inner_first += inner_base;
                            p
                        })
                        .collect(),
                });
            }
            data.materials.extend(f.materials);
            let (bmin, bmax, sphere) = f.header_bounds;
            let clod_first = data.clod_clusters.len() as u32;
            let clod_count = f.clod_clusters.len() as u32;
            let mut clod_bound_radius = Vec3::from_slice(&sphere[..3]).length() + sphere[3];
            if clod_count > 0 {
                debug_assert_eq!(data.clod_triangles.len() % 3, 0);
                let tri_base = (data.clod_triangles.len() / 3) as u32;
                let cv_base = data.clod_vertices.len() as u32;
                data.clod_vertices
                    .extend(f.clod_vertices.into_iter().map(|v| v + first_vertex));
                data.clod_triangles.extend(f.clod_triangles);
                for mut c in f.clod_clusters {
                    let pr = Vec3::from_slice(&c.parent_sphere[..3]).length() + c.parent_sphere[3];
                    let cr = Vec3::from_slice(&c.cull_sphere[..3]).length() + c.cull_sphere[3];
                    if pr.is_finite() {
                        clod_bound_radius = clod_bound_radius.max(pr);
                    }
                    if cr.is_finite() {
                        clod_bound_radius = clod_bound_radius.max(cr);
                    }
                    c.first_vertex += cv_base;
                    let local_tri = c.tri_offset_count & 0x00ff_ffff;
                    let tri_cnt = c.tri_offset_count >> 24;
                    anyhow::ensure!(
                        tri_base + local_tri <= 0x00ff_ffff,
                        "CLOD triangle index overflow"
                    );
                    c.tri_offset_count = (tri_base + local_tri) | (tri_cnt << 24);
                    data.clod_clusters.push(c);
                }
            }
            data.assets.push(VegAsset {
                id: e.id.clone(),
                kind: e.kind.clone(),
                layer: layer_of(&e.layer)?,
                density_per_m2: e.density_per_m2,
                riparian: e.riparian,
                elevation: e.elevation,
                elevation_fade_m: e.elevation_fade_m,
                moisture_preference: e.moisture_preference,
                bounds_min: bmin,
                bounds_max: bmax,
                sphere,
                lods,
                first_vertex,
                vertex_count,
                path: plan.path.clone(),
                texture_base: tex_base[i],
                near_lods: f.near_lods,
                clod_first,
                clod_count,
                clod_bound_radius,
                clod_replaces_v1_opaque: f.clod_replaces_v1_opaque && clod_count > 0,
            });
        }
        while !data.clod_triangles.len().is_multiple_of(4) {
            data.clod_triangles.push(0);
        }
        data.vertices.shrink_to_fit();
        data.indices.shrink_to_fit();
        data.inner_transforms.shrink_to_fit();
        data.clod_clusters.shrink_to_fit();
        data.clod_vertices.shrink_to_fit();
        data.clod_triangles.shrink_to_fit();
        Ok(data)
    }

    /// CPU 端實際佔用的位元組（頂點 + index + 材質 + CLOD 叢集）。
    pub fn cpu_bytes(&self) -> u64 {
        (self.vertices.len() * size_of::<VegVertex>()
            + self.indices.len() * 4
            + self.materials.len() * size_of::<VegMaterialGpu>()
            + self.inner_transforms.len() * size_of::<InnerTransform>()
            + self.clod_clusters.len() * size_of::<ClodClusterGpu>()
            + self.clod_vertices.len() * 4
            + self.clod_triangles.len()
            + self
                .assets
                .iter()
                .flat_map(|a| &a.lods)
                .map(|l| l.parts.len() * size_of::<PartDraw>())
                .sum::<usize>()) as u64
    }

    pub fn material_is(&self, m: usize, flag: u32) -> bool {
        self.materials[m].flags & flag != 0
    }
}

pub const LEAF_FLAGS: u32 = MATERIAL_LEAF | MATERIAL_SUBSURFACE;
pub const BARK_FLAG: u32 = MATERIAL_BARK;

#[cfg(test)]
mod tests {
    use super::*;

    /// 回歸：巨型 PointInstancer 樹必須在配置前被排除，整個庫的 CPU 佔用有上限，
    /// 而且實際配置量等於事前估算（沒有複製貼圖 mip）。需要 `out/t4-baked` 或 `FOREST_BAKED`。
    #[test]
    fn library_memory_is_bounded() {
        let dir = std::env::var_os("FOREST_BAKED")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("../../out/t4-baked"));
        let manifest = std::env::var_os("FOREST_MANIFEST")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("../../assets/forest.toml"));
        if !dir.exists() || !manifest.exists() {
            eprintln!("沒有烘焙資產，略過");
            return;
        }
        let lib = VegLibraryData::load(&manifest, &dir).unwrap();
        let bytes = lib.cpu_bytes();
        eprintln!(
            "植被庫 CPU {} MB，{} 資產，排除 {:?}",
            bytes >> 20,
            lib.assets.len(),
            lib.rejected
        );
        assert!(bytes < 256 << 20, "植被庫 CPU 佔用 {} MB 過大", bytes >> 20);
        let mut planned = 0;
        for a in &lib.assets {
            let plan = plan_asset(&a.id, &a.path).unwrap();
            planned += plan.cpu_bytes();
            if plan.stored_bytes.is_none() {
                assert!(a.vertex_count as u64 >= plan.flat_vertices);
                assert!(a.vertex_count as u64 <= plan.flat_vertices * 8 / 5);
            } else {
                assert!(a.vertex_count as u64 <= plan.flat_vertices);
            }
            let tris: Vec<u64> = a.lods.iter().map(|l| l.triangles() as u64).collect();
            assert_eq!(
                plan.lod_triangles[..],
                tris[..plan.lod_triangles.len()],
                "{}",
                a.id
            );
            // Near prototype LODs and whole-tree LODs have different topology
            // and budgets. Check each family, not the documented T8 boundary
            // where a complete crown can contain more triangles than N1.
            let boundary = a.near_lods as usize;
            if boundary > 0 {
                assert!(
                    tris[..boundary].windows(2).all(|w| w[1] <= w[0]),
                    "{} near: {tris:?}",
                    a.id
                );
            }
            assert!(
                tris[boundary..].windows(2).all(|w| w[1] <= w[0]),
                "{} whole: {tris:?}",
                a.id
            );
        }
        assert!(bytes <= planned, "實際 {bytes} > 估算 {planned}");
    }

    #[test]
    fn stored_vertex_sharing_preserves_triangle_attributes() {
        let a = VegVertex::zeroed();
        let mut uv = a;
        uv.uv[0] = 0.5;
        let mut material = a;
        material.misc = 3;
        let mut f = Flattened {
            vertices: vec![a, uv, a, material, uv],
            lods: vec![(vec![0, 1, 3], vec![2, 4, 3], 0.0)],
            materials: vec![],
            header_bounds: (Vec3::ZERO, Vec3::ONE, [0.0; 4]),
            inner_transforms: vec![],
            parts: vec![vec![]],
            near_lods: 0,
            clod_clusters: vec![],
            clod_vertices: vec![],
            clod_triangles: vec![],
            clod_replaces_v1_opaque: false,
        };
        let expanded = |f: &Flattened| {
            f.lods
                .iter()
                .flat_map(|(a, b, _)| a.iter().chain(b).map(|&i| f.vertices[i as usize]))
                .collect::<Vec<_>>()
        };
        let before = expanded(&f);
        compact_stored_vertices(&mut f);
        assert_eq!(expanded(&f), before);
        assert_eq!(
            f.vertices.len(),
            3,
            "UV and material seams must stay distinct"
        );
    }

    #[test]
    fn oct_roundtrip() {
        for n in [
            Vec3::Z,
            -Vec3::Z,
            Vec3::X,
            Vec3::new(0.3, -0.5, -0.8).normalize(),
            Vec3::new(-0.7, 0.1, 0.2).normalize(),
        ] {
            let d = oct_decode(oct_encode(n));
            assert!(d.dot(n) > 0.9999, "{n} → {d}");
        }
    }
}
