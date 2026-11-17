//! 匯出單一資產的執行期 LOD 資料給 `tools/lod-viewer`。
//!
//! 走與渲染器相同的 `VegLibraryData::load`，所以每一級的幾何、誤差與內部實例
//! 就是執行期畫的那一份；viewer 端只重現 `veg_common.wgsl` 的 `view_lod` 選擇。
//!
//! 檔案：`LODV1\0\0\0`、u64 JSON 長度、JSON、補齊到 8 bytes、接著是 JSON 內
//! 以相對位移描述的二進位區段（頂點 32 B、u32 index、mat4 內部 transform、voxel RGBA8）。
use anyhow::{Context, Result, bail, ensure};
use forest_asset::{MATERIAL_LEAF, MappedAsset, NO_TEXTURE, representation::MappedVoxelVolume};
use forest_render::vegetation::{
    VegetationSettings,
    gpu_types::MAX_VEG_LODS,
    library::{Layer, VegLibraryData},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, io::Write, path::PathBuf};

struct Args {
    manifest: PathBuf,
    baked: PathBuf,
    id: String,
    out: PathBuf,
}

fn parse_args() -> Result<Args> {
    let (mut manifest, mut baked, mut id, mut out) = (None, None, None, None);
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let value = it.next().with_context(|| format!("{flag} 缺少值"))?;
        match flag.as_str() {
            "--manifest" => manifest = Some(PathBuf::from(value)),
            "--baked" => baked = Some(PathBuf::from(value)),
            "--id" => id = Some(value),
            "--out" => out = Some(PathBuf::from(value)),
            _ => bail!("未知參數 {flag}"),
        }
    }
    Ok(Args {
        manifest: manifest.context("需要 --manifest")?,
        baked: baked.context("需要 --baked")?,
        id: id.context("需要 --id")?,
        out: out.context("需要 --out")?,
    })
}

/// 只留下指定資產的 manifest，讓植被庫只展開這一個。
fn single_manifest(args: &Args) -> Result<PathBuf> {
    let text = std::fs::read_to_string(&args.manifest)
        .with_context(|| format!("讀取 {}", args.manifest.display()))?;
    let mut table: toml::Table = toml::from_str(&text)?;
    let assets = table
        .get_mut("assets")
        .and_then(|v| v.as_array_mut())
        .context("manifest 沒有 assets")?;
    assets.retain(|a| a.get("id").and_then(|v| v.as_str()) == Some(args.id.as_str()));
    ensure!(!assets.is_empty(), "manifest 裡沒有 {}", args.id);
    assets.truncate(1);
    let path = args.out.with_extension("toml");
    std::fs::write(&path, toml::to_string(&table)?)?;
    Ok(path)
}

#[derive(Default)]
struct Blob(Vec<u8>);
impl Blob {
    fn push(&mut self, bytes: &[u8]) -> Value {
        while !self.0.len().is_multiple_of(8) {
            self.0.push(0);
        }
        let offset = self.0.len();
        self.0.extend_from_slice(bytes);
        json!({ "offset": offset, "bytes": bytes.len() })
    }
}

fn main() -> Result<()> {
    let args = parse_args()?;
    if let Some(dir) = args.out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let manifest = single_manifest(&args)?;
    let lib = VegLibraryData::load(&manifest, &args.baked);
    std::fs::remove_file(&manifest).ok();
    let lib = lib?;
    if let Some((id, why)) = lib.rejected.first() {
        bail!("{id}: {why}");
    }
    let a = lib.assets.first().context("植被庫是空的")?;
    let first_vertex = a.first_vertex;
    let lods = &a.lods[..a.lods.len().min(MAX_VEG_LODS)];

    // 每一級拆成「單一材質 × 一段內部實例」的 draw，viewer 不必讀頂點裡的材質編號。
    let mut indices: Vec<u32> = Vec::new();
    let mut levels = Vec::new();
    let material_of = |index: u32| lib.vertices[index as usize].misc & 0xfff;
    for (level, l) in lods.iter().enumerate() {
        let mut draws = Vec::new();
        let mut triangles = 0u64;
        if l.parts.is_empty() {
            let mut by_material: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
            for (first, count) in [
                (l.opaque_first, l.opaque_count),
                (l.masked_first, l.masked_count),
            ] {
                for tri in lib.indices[first as usize..(first + count) as usize]
                    .as_chunks::<3>()
                    .0
                {
                    by_material
                        .entry(material_of(tri[0]))
                        .or_default()
                        .extend(tri.iter().map(|i| i - first_vertex));
                }
            }
            for (material, list) in by_material {
                draws.push(json!({
                    "first_index": indices.len(), "index_count": list.len(),
                    "material": material, "inner_first": 0, "inner_count": 1,
                }));
                triangles += list.len() as u64 / 3;
                indices.extend(list);
            }
        } else {
            for p in &l.parts {
                let source =
                    &lib.indices[p.first_index as usize..(p.first_index + p.index_count) as usize];
                let Some(&first) = source.first() else {
                    continue;
                };
                draws.push(json!({
                    "first_index": indices.len(), "index_count": source.len(),
                    "material": material_of(first),
                    "inner_first": p.inner_first, "inner_count": p.inner_count,
                }));
                triangles += source.len() as u64 / 3 * p.inner_count as u64;
                indices.extend(source.iter().map(|i| i - first_vertex));
            }
        }
        let near = a.near_lods as usize;
        let (kind, label) = if near == 0 {
            ("discrete", format!("離散 LOD {level}"))
        } else if level == 0 {
            ("near", "近景：葉片 LOD0 + 粗枝幹".to_owned())
        } else if level < near {
            ("near", format!("近景 prototype {level}"))
        } else {
            ("whole", format!("整株 {}", level - near))
        };
        levels.push(json!({
            "kind": kind, "label": label, "error": l.error,
            "triangles": triangles, "draws": draws,
        }));
    }

    let mut blob = Blob::default();
    let vertices = &lib.vertices[first_vertex as usize..(first_vertex + a.vertex_count) as usize];
    let vertex_range = blob.push(bytemuck::cast_slice(vertices));
    let index_range = blob.push(bytemuck::cast_slice(&indices));
    let transforms: Vec<[[f32; 4]; 4]> = lib.inner_transforms.iter().map(|t| t.transform).collect();
    let transform_range = blob.push(bytemuck::cast_slice(&transforms));

    // 貼圖留在 .fasset 裡，viewer 依位移直接抓 BCn mip。
    let map = MappedAsset::open(&a.path).map_err(|e| anyhow::anyhow!("{e}"))?;
    let view = map.view().map_err(|e| anyhow::anyhow!("{e}"))?;
    let err = |e: forest_asset::AssetError| anyhow::anyhow!("{e}");
    let mips = view.mips().map_err(err)?;
    let textures: Vec<Value> = view
        .textures()
        .map_err(err)?
        .iter()
        .map(|t| {
            let chain: Vec<Value> = mips[t.first_mip as usize..(t.first_mip + t.mip_count) as usize]
                .iter()
                .map(|m| json!({ "width": m.width, "height": m.height, "offset": m.data_offset, "bytes": m.data_bytes }))
                .collect();
            json!({
                "name": view.string(t.name).unwrap_or(""), "format": t.format,
                "width": t.width, "height": t.height, "mips": chain,
            })
        })
        .collect();
    let tex = |t: u32| {
        if t == NO_TEXTURE || t == u32::MAX {
            Value::Null
        } else {
            json!(t - a.texture_base)
        }
    };
    let names = view.materials().map_err(err)?;
    let materials: Vec<Value> = lib
        .materials
        .iter()
        .enumerate()
        .map(|(i, m)| {
            json!({
                "name": names.get(i).and_then(|r| view.string(r.name).ok()).unwrap_or(""),
                "base_color": m.base_color, "base_tex": tex(m.base_tex),
                "flags": m.flags, "leaf": m.flags & MATERIAL_LEAF != 0,
                "alpha_cutoff": m.alpha_cutoff, "subsurface": m.subsurface,
            })
        })
        .collect();

    // 與 voxels.rs 相同的可用條件：喬木層、sidecar 存在且來源雜湊相符。
    let voxel_path = a.path.with_extension("fvox");
    let mut voxel = Value::Null;
    if a.layer == Layer::Tree && voxel_path.exists() {
        let volume = MappedVoxelVolume::open(&voxel_path).map_err(err)?;
        let v = volume.view().map_err(err)?;
        if v.matches_asset(&view.header().input_hash) {
            let h = v.header();
            voxel = json!({
                "bounds_min": h.bounds_min, "bounds_max": h.bounds_max,
                "dimensions": h.dimensions, "cells": blob.push(bytemuck::cast_slice(v.cells())),
            });
        } else {
            eprintln!("{}: fvox 的來源雜湊過期，略過", a.id);
        }
    }

    // 與 feature.rs 建立 VegAssetGpu 時相同的推導。
    let crown = a
        .bounds_min
        .truncate()
        .abs()
        .max(a.bounds_max.truncate().abs())
        .max_element();
    let terrain_kind = if a.kind == "root" {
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
    };
    let s = VegetationSettings::default();
    let meta = json!({
        "id": a.id, "kind": a.kind, "layer": a.layer.index(),
        "bounds_min": a.bounds_min.to_array(), "bounds_max": a.bounds_max.to_array(),
        "sphere": a.sphere, "near_lods": a.near_lods,
        "height": a.bounds_max.z.max(0.05), "crown_radius": crown, "terrain_kind": terrain_kind,
        "levels": levels, "materials": materials, "textures": textures, "voxel": voxel,
        "vertex_count": a.vertex_count, "vertex_stride": 32,
        "vertices": vertex_range, "indices": index_range, "transforms": transform_range,
        "runtime": {
            "lod_px": s.lod_budget_px,
            "understory_pixels": [s.understory_pixels.0, s.understory_pixels.1],
            "ground_pixels": [s.ground_pixels.0, s.ground_pixels.1],
            "tree_max_distance": s.tree_max_distance,
            "geometry_fade": [
                forest_render::representations::GEOMETRY_FADE_START,
                forest_render::representations::GEOMETRY_FADE_END,
            ],
            "fov_y": forest_render::Camera::default().fov_y,
        },
    });
    let text = serde_json::to_vec(&meta)?;
    let temporary = args.out.with_extension("tmp");
    let mut file = std::io::BufWriter::new(std::fs::File::create(&temporary)?);
    file.write_all(b"LODV1\0\0\0")?;
    file.write_all(&(text.len() as u64).to_le_bytes())?;
    file.write_all(&text)?;
    file.write_all(&[0u8; 8][..(8 - text.len() % 8) % 8])?;
    file.write_all(&blob.0)?;
    file.into_inner()?.sync_all()?;
    std::fs::rename(&temporary, &args.out)?;
    eprintln!(
        "{}: {} 級、{} 頂點、{} MiB",
        a.id,
        lods.len(),
        a.vertex_count,
        (blob.0.len() + text.len()) >> 20
    );
    Ok(())
}
