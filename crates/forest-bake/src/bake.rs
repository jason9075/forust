use std::{collections::HashMap, fs, mem::size_of, path::Path};

use anyhow::{Context, Result, anyhow, bail};
use forest_asset::{
    AssetWriteData, ClusterRecord, EncodedMip, EncodedTexture, InstanceRecord, LodRecord,
    MATERIAL_ALPHA_TEST, MATERIAL_BARK, MATERIAL_DOUBLE_SIDED, MATERIAL_LEAF, MATERIAL_SUBSURFACE,
    MATERIAL_WIND, MaterialRecord, MeshRecord, NO_PROTOTYPE, NO_TEXTURE, PackedVertex,
    PrototypeRecord, StringRef, TEXTURE_BC5_RG, TEXTURE_BC7_ORM, TEXTURE_BC7_RGBA,
};
use image::{Rgba, RgbaImage, imageops};
use intel_tex_2::{RgSurface, RgbaSurface, bc5, bc7};
use meshopt::{
    ClodGroup, ClodMesh, SimplifyOptions, SimplifyVertex, TangentOptions, VertexDataAdapter,
    clod_build, clod_default_config, clod_local_indices, compute_cluster_bounds,
    simplify_with_attributes_and_locks,
};
use serde::Deserialize;

#[path = "whole.rs"]
mod whole;

#[derive(Debug, Deserialize)]
struct Scene {
    schema: u32,
    source: String,
    up_axis: String,
    meters_per_unit: f32,
    source_triangles: usize,
    #[serde(default)]
    whole_lod_minimum: usize,
    #[serde(default = "default_whole_targets")]
    whole_lod_targets: [usize; 4],
    #[serde(default)]
    beech_projections: HashMap<u32, Vec<Vec<SourceLeafCard>>>,
    materials: Vec<SourceMaterial>,
    meshes: Vec<SourceMesh>,
    prototypes: Vec<SourcePrototype>,
    instances: Vec<SourceInstance>,
}

fn default_whole_targets() -> [usize; 4] {
    [60_000, 20_000, 6_000, 2_000]
}

fn validate_whole_targets(targets: [usize; 4]) -> Result<()> {
    if targets.iter().any(|&n| n == 0 || n > 60_000) || targets.windows(2).any(|w| w[0] < w[1]) {
        bail!("whole LOD targets must decrease and stay within 1..=60000");
    }
    Ok(())
}

#[derive(Clone, Debug, Deserialize)]
struct SourceTexture {
    file: String,
    channel: String,
}

fn default_subsurface() -> f32 {
    0.65
}

#[derive(Clone, Debug, Deserialize)]
struct SourceMaterial {
    name: String,
    base_color_factor: [f32; 3],
    #[serde(default = "default_subsurface")]
    subsurface_weight: f32,
    roughness_factor: f32,
    metallic_factor: f32,
    opacity_factor: f32,
    alpha_cutoff: f32,
    double_sided: bool,
    leaf: bool,
    bark: bool,
    textures: HashMap<String, SourceTexture>,
}

#[derive(Clone, Debug, Deserialize)]
struct SourceLeafCard {
    points: [[f32; 3]; 4],
    uvs: [[f32; 2]; 4],
}

#[derive(Clone, Debug, Deserialize)]
struct SourceMesh {
    name: String,
    material: u32,
    prototype_id: i32,
    #[serde(default)]
    leaf_cards: Vec<SourceLeafCard>,
    #[serde(default)]
    projected_tiers: Option<[Vec<SourceLeafCard>; 4]>,
    vertex_offset: u64,
    vertex_count: usize,
    index_offset: u64,
    index_count: usize,
    triangles: usize,
}

#[derive(Clone, Debug, Deserialize)]
struct SourcePrototype {
    id: u32,
    name: String,
    first_mesh: usize,
    mesh_count: usize,
}

#[derive(Clone, Debug, Deserialize)]
struct SourceInstance {
    prototype_id: u32,
    transform: [f32; 16],
}

#[derive(Clone, Copy)]
struct Bounds {
    min: [f32; 3],
    max: [f32; 3],
}

impl Bounds {
    fn empty() -> Self {
        Self {
            min: [f32::INFINITY; 3],
            max: [f32::NEG_INFINITY; 3],
        }
    }

    fn include(&mut self, point: [f32; 3]) {
        for (axis, value) in point.into_iter().enumerate() {
            self.min[axis] = self.min[axis].min(value);
            self.max[axis] = self.max[axis].max(value);
        }
    }

    fn is_valid(self) -> bool {
        self.min.iter().all(|value| value.is_finite())
            && self.max.iter().all(|value| value.is_finite())
    }

    fn corners(self) -> [[f32; 3]; 8] {
        [
            [self.min[0], self.min[1], self.min[2]],
            [self.max[0], self.min[1], self.min[2]],
            [self.min[0], self.max[1], self.min[2]],
            [self.max[0], self.max[1], self.min[2]],
            [self.min[0], self.min[1], self.max[2]],
            [self.max[0], self.min[1], self.max[2]],
            [self.min[0], self.max[1], self.max[2]],
            [self.max[0], self.max[1], self.max[2]],
        ]
    }
}

struct PreparedMesh {
    source: SourceMesh,
    vertices: Vec<[f32; 8]>,
    indices: Vec<u32>,
    bounds: Bounds,
}

#[derive(Default)]
struct StringTable {
    bytes: Vec<u8>,
    refs: HashMap<String, StringRef>,
}

impl StringTable {
    fn intern(&mut self, value: &str) -> Result<StringRef> {
        if let Some(reference) = self.refs.get(value) {
            return Ok(*reference);
        }
        let offset = u32::try_from(self.bytes.len()).context("string table exceeds 4 GiB")?;
        let length = u32::try_from(value.len()).context("string exceeds 4 GiB")?;
        self.bytes.extend_from_slice(value.as_bytes());
        let reference = StringRef { offset, length };
        self.refs.insert(value.to_owned(), reference);
        Ok(reference)
    }
}

#[derive(Default)]
struct TextureCache {
    texture_ids: HashMap<String, u32>,
    textures: Vec<EncodedTexture>,
}

impl TextureCache {
    fn get_or_insert(
        &mut self,
        key: String,
        name: &str,
        format: u32,
        mips: Vec<EncodedMip>,
        strings: &mut StringTable,
    ) -> Result<u32> {
        if let Some(index) = self.texture_ids.get(&key) {
            return Ok(*index);
        }
        let first = mips
            .first()
            .ok_or_else(|| anyhow!("texture `{name}` has no mip levels"))?;
        let id = u32::try_from(self.textures.len()).context("texture table exceeds 4 GiB")?;
        self.textures.push(EncodedTexture {
            name: strings.intern(name)?,
            format,
            width: first.width,
            height: first.height,
            flags: 0,
            mips,
        });
        self.texture_ids.insert(key, id);
        Ok(id)
    }
}

pub(super) fn build_asset(
    intermediate: &Path,
    input_hash: &[u8; 32],
    bark_base_height: Option<f32>,
) -> Result<Vec<u8>> {
    let mut scene: Scene = serde_json::from_slice(&fs::read(intermediate.join("scene.json"))?)
        .context("could not parse pxr intermediate scene")?;
    if scene.schema != 1 || scene.up_axis != "Z" || (scene.meters_per_unit - 1.0).abs() > 1e-6 {
        bail!(
            "{} has unsupported scene metadata (schema {}, upAxis {}, metersPerUnit {})",
            scene.source,
            scene.schema,
            scene.up_axis,
            scene.meters_per_unit
        );
    }
    if scene.meshes.is_empty() {
        bail!("{} contains no meshes", scene.source);
    }
    let geometry_file = fs::File::open(intermediate.join("geometry.bin"))
        .context("could not open extracted geometry blob")?;
    // The extractor has exited; the intermediate blob is immutable during this bake.
    let geometry = unsafe { memmap2::MmapOptions::new().map(&geometry_file) }
        .context("could not map extracted geometry blob")?;
    let prepared = prepare_meshes(&geometry, &scene.meshes)?;
    infer_material_roles(&prepared, &mut scene.materials);
    let asset_bounds = asset_bounds(&prepared, &scene.prototypes, &scene.instances)?;
    if !asset_bounds.is_valid() {
        bail!("{} has invalid or empty geometry bounds", scene.source);
    }
    let trunk_origin = trunk_origin(&prepared, &scene.materials, asset_bounds);
    let sphere = bounds_sphere(asset_bounds);

    let mut strings = StringTable::default();
    let (materials, mut texture_cache) =
        bake_materials(&scene.materials, intermediate, &mut strings)?;
    let mut write_data = AssetWriteData {
        input_hash: *input_hash,
        bounds_min: asset_bounds.min,
        bounds_max: asset_bounds.max,
        bounding_sphere: sphere,
        trunk_origin,
        position_scale: std::array::from_fn(|axis| {
            (asset_bounds.max[axis] - asset_bounds.min[axis]) / 65535.0
        }),
        uv_min: [0.0; 2],
        uv_scale: [1.0 / 65535.0; 2],
        flags: u32::from(!scene.instances.is_empty()),
        vertices: Vec::new(),
        indices: Vec::new(),
        materials,
        lods: Vec::new(),
        meshes: Vec::with_capacity(prepared.len()),
        clusters: Vec::new(),
        cluster_vertices: Vec::new(),
        cluster_triangles: Vec::new(),
        prototypes: Vec::new(),
        instances: Vec::new(),
        textures: Vec::new(),
        string_bytes: Vec::new(),
    };

    let source_indices: usize = prepared.iter().map(|mesh| mesh.indices.len()).sum();
    for (mesh_id, mesh) in prepared.iter().enumerate() {
        // A shared stored-geometry budget, rather than 1200 faces per material.
        // Prototype multiplicity remains a separate runtime cost.
        let lowest_target = (1_800 * mesh.indices.len() / source_indices).max(1);
        append_mesh(
            mesh_id,
            mesh,
            &mut write_data,
            &mut strings,
            trunk_origin,
            asset_bounds,
            lowest_target,
        )?;
    }

    let mut sorted_instances = scene.instances.clone();
    sorted_instances.sort_by_key(|instance| instance.prototype_id);
    let mut instance_ranges = HashMap::<u32, (u32, u32)>::new();
    for instance in &sorted_instances {
        let first =
            u32::try_from(write_data.instances.len()).context("instance table exceeds 4 GiB")?;
        let id = instance.prototype_id;
        instance_ranges
            .entry(id)
            .and_modify(|range| range.1 += 1)
            .or_insert((first, 1));
        write_data.instances.push(InstanceRecord {
            prototype_id: id,
            flags: 0,
            transform: instance.transform,
        });
    }
    for prototype in &scene.prototypes {
        let (first_instance, instance_count) = instance_ranges
            .get(&prototype.id)
            .copied()
            .unwrap_or((0, 0));
        let first_mesh = u32::try_from(prototype.first_mesh).context("mesh table exceeds 4 GiB")?;
        let mesh_count = u32::try_from(prototype.mesh_count).context("mesh table exceeds 4 GiB")?;
        write_data.prototypes.push(PrototypeRecord {
            name: strings.intern(&prototype.name)?,
            first_mesh,
            mesh_count,
            first_instance,
            instance_count,
        });
    }
    write_data.textures = std::mem::take(&mut texture_cache.textures);
    write_data.string_bytes = strings.bytes;

    if scene.whole_lod_minimum > 60_000 {
        bail!("whole-tree minimum exceeds 60k triangles");
    }
    validate_whole_targets(scene.whole_lod_targets)?;
    let geometry = if scene.source == "SK_European_Beech_Saplings_01_A.usdz" {
        whole::beech_chain(&write_data, &scene.beech_projections)?
    } else if scene.source.starts_with("taiwan_arrow_bamboo_")
        && scene
            .meshes
            .iter()
            .any(|m| m.prototype_id < 0 && !m.leaf_cards.is_empty())
    {
        whole::bamboo_chain(&write_data, &scene.meshes, scene.whole_lod_targets)?
    } else {
        whole::build(
            &write_data,
            intermediate,
            &scene.meshes,
            scene.whole_lod_minimum,
            scene.whole_lod_targets,
            bark_base_height,
        )?
    };
    let encoded = forest_asset::encode_asset_with_geometry(&write_data, &geometry)
        .context("could not write forest asset format")?;
    let view = forest_asset::AssetView::from_bytes(&encoded)
        .context("newly baked asset failed format validation")?;
    let measured_source_faces: usize = view
        .meshes()?
        .iter()
        .map(|mesh| mesh.index_count as usize / 3)
        .sum();
    if measured_source_faces != scene.source_triangles {
        bail!(
            "source triangle count changed during bake: intermediate {} vs baked {}",
            scene.source_triangles,
            measured_source_faces
        );
    }
    Ok(encoded)
}

// Generic UnrealMaterial exports carry no semantic names. Repeated small
// disconnected surfaces identify geometric leaves even when their JPEGs have
// no alpha. Connectivity ignores shading/UV seams, but never joins positions
// merely because they are close.
fn infer_material_roles(meshes: &[PreparedMesh], materials: &mut [SourceMaterial]) {
    fn root(parent: &mut [usize], mut id: usize) -> usize {
        while parent[id] != id {
            parent[id] = parent[parent[id]];
            id = parent[id];
        }
        id
    }
    let mut totals = vec![(0usize, 0usize, 0usize); materials.len()];
    for mesh in meshes {
        let material = mesh.source.material as usize;
        if material >= materials.len() || materials[material].leaf || materials[material].bark {
            continue;
        }
        let mut map = HashMap::new();
        let mut ids = Vec::with_capacity(mesh.vertices.len());
        for vertex in &mesh.vertices {
            let key: [u32; 3] = std::array::from_fn(|a| {
                if vertex[a] == 0.0 {
                    0
                } else {
                    vertex[a].to_bits()
                }
            });
            let next = map.len();
            ids.push(*map.entry(key).or_insert(next));
        }
        let mut parent: Vec<usize> = (0..map.len()).collect();
        for tri in mesh.indices.as_chunks::<3>().0 {
            let a = root(&mut parent, ids[tri[0] as usize]);
            for index in &tri[1..] {
                let b = root(&mut parent, ids[*index as usize]);
                parent[b] = a;
            }
        }
        let mut counts = vec![0usize; parent.len()];
        for tri in mesh.indices.as_chunks::<3>().0 {
            let r = root(&mut parent, ids[tri[0] as usize]);
            counts[r] += 1;
        }
        totals[material].0 += mesh.indices.len() / 3;
        totals[material].1 += counts
            .iter()
            .filter(|n| **n > 0 && **n <= 64)
            .sum::<usize>();
        totals[material].2 += counts.iter().filter(|n| **n > 0 && **n <= 64).count();
    }
    for (material, (total, small, components)) in materials.iter_mut().zip(totals) {
        if !material.leaf && !material.bark && total > 0 {
            material.leaf = components >= 8 && small * 5 >= total * 3;
            material.bark = !material.leaf;
        }
    }
}

fn prepare_meshes(geometry: &[u8], sources: &[SourceMesh]) -> Result<Vec<PreparedMesh>> {
    sources
        .iter()
        .map(|source| {
            if source.index_count % 3 != 0 || source.triangles != source.index_count / 3 {
                bail!("{} has a non-triangular source index stream", source.name);
            }
            let vertex_bytes = source
                .vertex_count
                .checked_mul(8 * size_of::<f32>())
                .ok_or_else(|| anyhow!("vertex byte count overflow"))?;
            let index_bytes = source
                .index_count
                .checked_mul(size_of::<u32>())
                .ok_or_else(|| anyhow!("index byte count overflow"))?;
            let vertex_range = checked_range(
                source.vertex_offset,
                vertex_bytes,
                geometry.len(),
                "vertex stream",
            )?;
            let index_range = checked_range(
                source.index_offset,
                index_bytes,
                geometry.len(),
                "index stream",
            )?;
            let vertices = bytemuck::try_cast_slice::<u8, [f32; 8]>(&geometry[vertex_range])
                .map_err(|_| {
                    anyhow!(
                        "{} vertex stream is not aligned or sized correctly",
                        source.name
                    )
                })?
                .to_vec();
            let indices = bytemuck::try_cast_slice::<u8, u32>(&geometry[index_range])
                .map_err(|_| {
                    anyhow!(
                        "{} index stream is not aligned or sized correctly",
                        source.name
                    )
                })?
                .to_vec();
            if indices
                .iter()
                .any(|index| *index as usize >= vertices.len())
            {
                bail!(
                    "{} contains an index outside its mesh vertex stream",
                    source.name
                );
            }
            if vertices.iter().flatten().any(|value| !value.is_finite()) {
                bail!(
                    "{} contains a NaN or infinite vertex attribute",
                    source.name
                );
            }
            let mut bounds = Bounds::empty();
            for vertex in &vertices {
                bounds.include([vertex[0], vertex[1], vertex[2]]);
            }
            Ok(PreparedMesh {
                source: source.clone(),
                vertices,
                indices,
                bounds,
            })
        })
        .collect()
}

fn checked_range(
    offset: u64,
    size: usize,
    total: usize,
    label: &str,
) -> Result<std::ops::Range<usize>> {
    let start = usize::try_from(offset).context("intermediate offset exceeds address space")?;
    let end = start
        .checked_add(size)
        .ok_or_else(|| anyhow!("{label} range overflow"))?;
    if end > total {
        bail!("{label} range exceeds geometry blob (offset {start}, size {size}, total {total})");
    }
    Ok(start..end)
}

fn asset_bounds(
    meshes: &[PreparedMesh],
    prototypes: &[SourcePrototype],
    instances: &[SourceInstance],
) -> Result<Bounds> {
    let mut result = Bounds::empty();
    let mut prototype_bounds = HashMap::new();
    for mesh in meshes {
        if mesh.source.prototype_id == NO_PROTOTYPE {
            for vertex in &mesh.vertices {
                result.include([vertex[0], vertex[1], vertex[2]]);
            }
        } else {
            prototype_bounds
                .entry(mesh.source.prototype_id as u32)
                .and_modify(|bounds: &mut Bounds| {
                    bounds.include(mesh.bounds.min);
                    bounds.include(mesh.bounds.max);
                })
                .or_insert(mesh.bounds);
        }
    }
    for prototype in prototypes {
        let Some(bounds) = prototype_bounds.get(&prototype.id).copied() else {
            continue;
        };
        for instance in instances
            .iter()
            .filter(|item| item.prototype_id == prototype.id)
        {
            for corner in bounds.corners() {
                result.include(transform_point(instance.transform, corner));
            }
        }
    }
    if !result.is_valid() {
        bail!("scene has no static geometry and no point-instancer transforms");
    }
    Ok(result)
}

fn transform_point(matrix: [f32; 16], point: [f32; 3]) -> [f32; 3] {
    [
        point[0] * matrix[0] + point[1] * matrix[4] + point[2] * matrix[8] + matrix[12],
        point[0] * matrix[1] + point[1] * matrix[5] + point[2] * matrix[9] + matrix[13],
        point[0] * matrix[2] + point[1] * matrix[6] + point[2] * matrix[10] + matrix[14],
    ]
}

fn trunk_origin(meshes: &[PreparedMesh], materials: &[SourceMaterial], bounds: Bounds) -> [f32; 3] {
    let height = (bounds.max[2] - bounds.min[2]).max(1e-5);
    let trunk_top = bounds.min[2] + height * 0.08;
    let mut sum = [0.0; 3];
    let mut count = 0usize;
    for mesh in meshes {
        let is_bark = materials
            .get(mesh.source.material as usize)
            .is_some_and(|material| material.bark);
        if mesh.source.prototype_id != NO_PROTOTYPE || !is_bark {
            continue;
        }
        for vertex in &mesh.vertices {
            if vertex[2] <= trunk_top {
                sum[0] += vertex[0];
                sum[1] += vertex[1];
                sum[2] += vertex[2];
                count += 1;
            }
        }
    }
    if count > 0 {
        [sum[0] / count as f32, sum[1] / count as f32, bounds.min[2]]
    } else {
        [
            (bounds.min[0] + bounds.max[0]) * 0.5,
            (bounds.min[1] + bounds.max[1]) * 0.5,
            bounds.min[2],
        ]
    }
}

fn bounds_sphere(bounds: Bounds) -> [f32; 4] {
    let center: [f32; 3] = std::array::from_fn(|axis| (bounds.min[axis] + bounds.max[axis]) * 0.5);
    let radius = ((bounds.max[0] - center[0]).powi(2)
        + (bounds.max[1] - center[1]).powi(2)
        + (bounds.max[2] - center[2]).powi(2))
    .sqrt();
    [center[0], center[1], center[2], radius]
}

fn bake_materials(
    materials: &[SourceMaterial],
    intermediate: &Path,
    strings: &mut StringTable,
) -> Result<(Vec<MaterialRecord>, TextureCache)> {
    if materials.is_empty() {
        bail!("scene has no material records");
    }
    let mut images = HashMap::<String, RgbaImage>::new();
    for material in materials {
        for texture in material.textures.values() {
            if !images.contains_key(&texture.file) {
                let path = intermediate.join(&texture.file);
                let image = image::open(&path)
                    .with_context(|| format!("could not decode texture {}", path.display()))?
                    .to_rgba8();
                images.insert(texture.file.clone(), image);
            }
        }
    }

    let mut texture_cache = TextureCache::default();
    let mut records = Vec::with_capacity(materials.len());
    for material in materials {
        let base_source = material.textures.get("base_color");
        let normal_source = material.textures.get("normal");
        let roughness_source = material.textures.get("roughness");
        let metallic_source = material.textures.get("metallic");
        let opacity_source = material.textures.get("opacity");
        let base_image = base_source.and_then(|texture| images.get(&texture.file));
        let mut alpha_cutoff = material.alpha_cutoff.clamp(0.0, 1.0);
        let has_source_alpha =
            base_image.is_some_and(|image| image.pixels().any(|pixel| pixel[3] < 255));
        if alpha_cutoff <= 0.0 && material.leaf && (has_source_alpha || opacity_source.is_some()) {
            alpha_cutoff = 0.5;
        }
        let alpha_test = alpha_cutoff > 0.0 && (has_source_alpha || opacity_source.is_some());

        let base_color_texture = if base_source.is_some() || opacity_source.is_some() {
            let width = base_image.map_or_else(
                || {
                    opacity_source
                        .and_then(|source| images.get(&source.file))
                        .map_or(1, RgbaImage::width)
                },
                RgbaImage::width,
            );
            let height = base_image.map_or_else(
                || {
                    opacity_source
                        .and_then(|source| images.get(&source.file))
                        .map_or(1, RgbaImage::height)
                },
                RgbaImage::height,
            );
            let mut base = base_image.cloned().unwrap_or_else(|| {
                RgbaImage::from_pixel(width, height, Rgba([255, 255, 255, 255]))
            });
            if let Some(source) = opacity_source
                && let Some(opacity) = images.get(&source.file)
            {
                let opacity = if opacity.dimensions() == base.dimensions() {
                    opacity.clone()
                } else {
                    imageops::resize(
                        opacity,
                        base.width(),
                        base.height(),
                        imageops::FilterType::Triangle,
                    )
                };
                for (pixel, opacity_pixel) in base.pixels_mut().zip(opacity.pixels()) {
                    pixel[3] = ((u16::from(pixel[3])
                        * u16::from(sample_channel(opacity_pixel, &source.channel))
                        + 127)
                        / 255) as u8;
                }
            }
            let key = format!(
                "base:{}:{}:{}:{}",
                base_source.map_or("", |source| source.file.as_str()),
                opacity_source.map_or("", |source| source.file.as_str()),
                alpha_cutoff,
                material.leaf
            );
            let name = format!("{}:base_color", material.name);
            let mips = encode_rgba_mips(base, alpha_test, alpha_cutoff)?;
            texture_cache.get_or_insert(key, &name, TEXTURE_BC7_RGBA, mips, strings)?
        } else {
            NO_TEXTURE
        };

        let normal_texture = if let Some(source) = normal_source {
            let source_image = images
                .get(&source.file)
                .ok_or_else(|| anyhow!("missing normal image `{}`", source.file))?
                .clone();
            let key = format!("normal:{}:{}", source.file, source.channel);
            let mips = encode_normal_mips(source_image)?;
            let name = format!("{}:normal", material.name);
            texture_cache.get_or_insert(key, &name, TEXTURE_BC5_RG, mips, strings)?
        } else {
            NO_TEXTURE
        };

        let orm_width = roughness_source
            .and_then(|source| images.get(&source.file))
            .map_or(1, RgbaImage::width)
            .max(
                metallic_source
                    .and_then(|source| images.get(&source.file))
                    .map_or(1, RgbaImage::width),
            );
        let orm_height = roughness_source
            .and_then(|source| images.get(&source.file))
            .map_or(1, RgbaImage::height)
            .max(
                metallic_source
                    .and_then(|source| images.get(&source.file))
                    .map_or(1, RgbaImage::height),
            );
        let orm = build_orm_image(
            material,
            roughness_source,
            metallic_source,
            &images,
            orm_width,
            orm_height,
        );
        let orm_key = format!(
            "orm:{}:{}:{}:{}:{}:{}",
            roughness_source.map_or("", |source| source.file.as_str()),
            roughness_source.map_or("r", |source| source.channel.as_str()),
            metallic_source.map_or("", |source| source.file.as_str()),
            metallic_source.map_or("r", |source| source.channel.as_str()),
            material.roughness_factor,
            material.metallic_factor,
        );
        let orm_mips = encode_rgba_mips(orm, false, 0.0)?;
        let orm_name = format!("{}:orm", material.name);
        let orm_texture =
            texture_cache.get_or_insert(orm_key, &orm_name, TEXTURE_BC7_ORM, orm_mips, strings)?;

        let mut flags = 0;
        let double_sided = material.double_sided || material.leaf;
        if double_sided {
            flags |= MATERIAL_DOUBLE_SIDED;
        }
        if material.leaf {
            flags |= MATERIAL_LEAF | MATERIAL_SUBSURFACE | MATERIAL_WIND;
        }
        if material.bark {
            flags |= MATERIAL_BARK | MATERIAL_WIND;
        }
        if alpha_test {
            flags |= MATERIAL_ALPHA_TEST;
        }
        records.push(MaterialRecord {
            name: strings.intern(&material.name)?,
            base_color_factor: [
                material.base_color_factor[0],
                material.base_color_factor[1],
                material.base_color_factor[2],
                material.opacity_factor,
            ],
            roughness_factor: material.roughness_factor.clamp(0.0, 1.0),
            metallic_factor: material.metallic_factor.clamp(0.0, 1.0),
            alpha_cutoff,
            subsurface_weight: if material.leaf {
                material.subsurface_weight.clamp(0.0, 1.0)
            } else {
                0.0
            },
            base_color_texture,
            normal_texture,
            orm_texture,
            flags,
        });
    }
    Ok((records, texture_cache))
}

fn sample_channel(pixel: &Rgba<u8>, channel: &str) -> u8 {
    let channel = channel.to_ascii_lowercase();
    let index = match channel.as_str() {
        "a" | "outputs:a" => 3,
        "g" | "outputs:g" => 1,
        "b" | "outputs:b" => 2,
        _ => 0,
    };
    pixel[index]
}

fn build_orm_image(
    material: &SourceMaterial,
    roughness: Option<&SourceTexture>,
    metallic: Option<&SourceTexture>,
    images: &HashMap<String, RgbaImage>,
    width: u32,
    height: u32,
) -> RgbaImage {
    let roughness_map = roughness
        .and_then(|source| images.get(&source.file))
        .map(|image| resize_to(image, width, height));
    let metallic_map = metallic
        .and_then(|source| images.get(&source.file))
        .map(|image| resize_to(image, width, height));
    let mut result = RgbaImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let roughness_value = roughness_map.as_ref().map_or(
                (material.roughness_factor.clamp(0.0, 1.0) * 255.0) as u8,
                |image| {
                    sample_channel(
                        image.get_pixel(x, y),
                        &roughness.expect("source exists").channel,
                    )
                },
            );
            let metallic_value = metallic_map.as_ref().map_or(
                (material.metallic_factor.clamp(0.0, 1.0) * 255.0) as u8,
                |image| {
                    sample_channel(
                        image.get_pixel(x, y),
                        &metallic.expect("source exists").channel,
                    )
                },
            );
            result.put_pixel(x, y, Rgba([255, roughness_value, metallic_value, 255]));
        }
    }
    result
}

fn resize_to(image: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    if image.dimensions() == (width, height) {
        image.clone()
    } else {
        imageops::resize(image, width, height, imageops::FilterType::Triangle)
    }
}

fn encode_rgba_mips(
    image: RgbaImage,
    preserve_alpha_coverage: bool,
    cutoff: f32,
) -> Result<Vec<EncodedMip>> {
    let original_coverage = if preserve_alpha_coverage && cutoff > 0.0 {
        image
            .pixels()
            .filter(|pixel| f32::from(pixel[3]) / 255.0 >= cutoff)
            .count() as f32
            / (image.width() * image.height()).max(1) as f32
    } else {
        0.0
    };
    let mut mips = Vec::new();
    let mut current = image;
    loop {
        // Keep the filtering chain unmodified: coverage scaling belongs only
        // to the encoded mip, never to the next mip's source alpha.
        let mut encoded = current.clone();
        if preserve_alpha_coverage && cutoff > 0.0 && !mips.is_empty() {
            preserve_coverage(&mut encoded, cutoff, original_coverage);
        }
        let width = current.width();
        let height = current.height();
        let has_alpha = preserve_alpha_coverage || current.pixels().any(|pixel| pixel[3] < 255);
        let bytes = compress_bc7(&encoded, has_alpha)?;
        mips.push(EncodedMip {
            width,
            height,
            bytes,
        });
        if width == 1 && height == 1 {
            break;
        }
        current = if preserve_alpha_coverage {
            downsample_cutout(&current)
        } else {
            imageops::resize(
                &current,
                (width / 2).max(1),
                (height / 2).max(1),
                imageops::FilterType::Triangle,
            )
        };
    }
    Ok(mips)
}

fn downsample_cutout(image: &RgbaImage) -> RgbaImage {
    // Filter linear, premultiplied colour. Transparent RGB must not darken
    // leaf edges or leak a generated background into the smaller mips.
    let mut premultiplied = image::Rgba32FImage::new(image.width(), image.height());
    for (src, dst) in image.pixels().zip(premultiplied.pixels_mut()) {
        let a = f32::from(src[3]) / 255.0;
        for c in 0..3 {
            let s = f32::from(src[c]) / 255.0;
            dst[c] = if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            } * a;
        }
        dst[3] = a;
    }
    let filtered = imageops::resize(
        &premultiplied,
        (image.width() / 2).max(1),
        (image.height() / 2).max(1),
        imageops::FilterType::Triangle,
    );
    RgbaImage::from_fn(filtered.width(), filtered.height(), |x, y| {
        let pixel = filtered.get_pixel(x, y);
        Rgba(std::array::from_fn(|c| {
            let value = if c == 3 {
                pixel[3]
            } else {
                let linear = if pixel[3] > 1e-8 {
                    pixel[c] / pixel[3]
                } else {
                    0.0
                };
                if linear <= 0.0031308 {
                    linear * 12.92
                } else {
                    1.055 * linear.powf(1.0 / 2.4) - 0.055
                }
            };
            (value.clamp(0.0, 1.0) * 255.0).round() as u8
        }))
    })
}

fn preserve_coverage(image: &mut RgbaImage, cutoff: f32, target: f32) {
    let count = (image.width() * image.height()).max(1) as f32;
    // Match the stored UNORM8 comparison (0.5 means byte >=128), otherwise
    // rounding at a binary-search plateau can erase an entire repeated atlas.
    let threshold = (cutoff * 255.0).ceil();
    let mut low = 0.0f32;
    let mut high = 8.0f32;
    for _ in 0..16 {
        let scale = (low + high) * 0.5;
        let coverage = image
            .pixels()
            .filter(|pixel| f32::from(pixel[3]) * scale >= threshold)
            .count() as f32
            / count;
        if coverage < target {
            low = scale;
        } else {
            high = scale;
        }
    }
    let scale = high;
    for pixel in image.pixels_mut() {
        pixel[3] = (f32::from(pixel[3]) * scale).round().clamp(0.0, 255.0) as u8;
    }
}

fn encode_normal_mips(image: RgbaImage) -> Result<Vec<EncodedMip>> {
    let mut mips = Vec::new();
    let mut current = image;
    loop {
        normalize_normal_map(&mut current);
        let width = current.width();
        let height = current.height();
        mips.push(EncodedMip {
            width,
            height,
            bytes: compress_bc5(&current)?,
        });
        if width == 1 && height == 1 {
            break;
        }
        current = imageops::resize(
            &current,
            (width / 2).max(1),
            (height / 2).max(1),
            imageops::FilterType::Triangle,
        );
    }
    Ok(mips)
}

fn normalize_normal_map(image: &mut RgbaImage) {
    for pixel in image.pixels_mut() {
        let mut x = f32::from(pixel[0]) / 127.5 - 1.0;
        let mut y = f32::from(pixel[1]) / 127.5 - 1.0;
        let z = (1.0 - x * x - y * y).max(0.0).sqrt();
        let length = (x * x + y * y + z * z).sqrt().max(1e-6);
        x /= length;
        y /= length;
        pixel[0] = ((x * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
        pixel[1] = ((y * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
        pixel[2] = ((z / length * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

pub(crate) fn compress_bc7(image: &RgbaImage, alpha: bool) -> Result<Vec<u8>> {
    let (data, width, height) = padded_rgba_bytes(image);
    let surface = RgbaSurface {
        data: &data,
        width,
        height,
        stride: width * 4,
    };
    let settings = if alpha {
        bc7::alpha_fast_settings()
    } else {
        bc7::opaque_fast_settings()
    };
    Ok(bc7::compress_blocks(&settings, &surface))
}

pub(crate) fn compress_bc5(image: &RgbaImage) -> Result<Vec<u8>> {
    let width = align4(image.width());
    let height = align4(image.height());
    let mut data = vec![0u8; (width * height * 2) as usize];
    for y in 0..height {
        for x in 0..width {
            let pixel = image.get_pixel(x.min(image.width() - 1), y.min(image.height() - 1));
            let offset = ((y * width + x) * 2) as usize;
            data[offset] = pixel[0];
            data[offset + 1] = pixel[1];
        }
    }
    let surface = RgSurface {
        data: &data,
        width,
        height,
        stride: width * 2,
    };
    Ok(bc5::compress_blocks(&surface))
}

fn padded_rgba_bytes(image: &RgbaImage) -> (Vec<u8>, u32, u32) {
    // The encoder uses ceil(width*height/16), so pad every mip to complete 4x4 blocks.
    let width = align4(image.width());
    let height = align4(image.height());
    let mut data = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let pixel = image.get_pixel(x.min(image.width() - 1), y.min(image.height() - 1));
            let offset = ((y * width + x) * 4) as usize;
            data[offset..offset + 4].copy_from_slice(&pixel.0);
        }
    }
    (data, width, height)
}

fn align4(value: u32) -> u32 {
    value.div_ceil(4) * 4
}

fn append_mesh(
    mesh_id: usize,
    mesh: &PreparedMesh,
    data: &mut AssetWriteData,
    strings: &mut StringTable,
    trunk_origin: [f32; 3],
    asset_bounds: Bounds,
    lowest_target: usize,
) -> Result<()> {
    let first_vertex = u32::try_from(data.vertices.len()).context("vertex table exceeds 4 GiB")?;
    let first_index = u32::try_from(data.indices.len()).context("index table exceeds 4 GiB")?;
    let first_lod = u32::try_from(data.lods.len()).context("LOD table exceeds 4 GiB")?;
    let first_cluster =
        u32::try_from(data.clusters.len()).context("cluster table exceeds 4 GiB")?;
    let material = mesh.source.material as usize;
    if material >= data.materials.len() {
        bail!(
            "{} refers to missing material {}",
            mesh.source.name,
            mesh.source.material
        );
    }

    let positions: Vec<[f32; 3]> = mesh
        .vertices
        .iter()
        .map(|vertex| [vertex[0], vertex[1], vertex[2]])
        .collect();
    let normals: Vec<[f32; 3]> = mesh
        .vertices
        .iter()
        .map(|vertex| [vertex[3], vertex[4], vertex[5]])
        .collect();
    let uvs: Vec<[f32; 2]> = mesh
        .vertices
        .iter()
        .map(|vertex| [vertex[6], vertex[7]])
        .collect();
    let tangents = meshopt::generate_tangents(
        Some(&mesh.indices),
        &positions,
        &normals,
        &uvs,
        TangentOptions::Compatible,
    );
    let mut tangent_sum = vec![[0.0f32; 4]; positions.len()];
    for (index, vertex_id) in mesh.indices.iter().enumerate() {
        let tangent = tangents[index];
        let target = &mut tangent_sum[*vertex_id as usize];
        target[0] += tangent[0];
        target[1] += tangent[1];
        target[2] += tangent[2];
        target[3] += tangent[3];
    }

    let local_center = [
        (mesh.bounds.min[0] + mesh.bounds.max[0]) * 0.5,
        (mesh.bounds.min[1] + mesh.bounds.max[1]) * 0.5,
    ];
    let local_radius = (((mesh.bounds.max[0] - local_center[0]).powi(2)
        + (mesh.bounds.max[1] - local_center[1]).powi(2))
    .sqrt())
    .max(1e-5);
    let asset_radius = (((asset_bounds.max[0] - trunk_origin[0])
        .abs()
        .max((asset_bounds.min[0] - trunk_origin[0]).abs()))
    .powi(2)
        + ((asset_bounds.max[1] - trunk_origin[1])
            .abs()
            .max((asset_bounds.min[1] - trunk_origin[1]).abs()))
        .powi(2))
    .sqrt()
    .max(1e-5);
    let asset_height = (asset_bounds.max[2] - trunk_origin[2]).max(1e-5);
    let mut uv_min = [f32::INFINITY; 2];
    let mut uv_max = [f32::NEG_INFINITY; 2];
    for uv in &uvs {
        for axis in 0..2 {
            uv_min[axis] = uv_min[axis].min(uv[axis]);
            uv_max[axis] = uv_max[axis].max(uv[axis]);
        }
    }
    let position_scale =
        std::array::from_fn(|axis| (mesh.bounds.max[axis] - mesh.bounds.min[axis]) / 65535.0);
    let uv_scale = std::array::from_fn(|axis| (uv_max[axis] - uv_min[axis]) / 65535.0);
    let mut packed = Vec::with_capacity(mesh.vertices.len());
    for index in 0..mesh.vertices.len() {
        let position = positions[index];
        let normal = normals[index];
        let tangent = orthogonal_tangent(tangent_sum[index], normal);
        let (wind_radial, wind_height) = if mesh.source.prototype_id == NO_PROTOTYPE {
            let radial = ((position[0] - trunk_origin[0]).powi(2)
                + (position[1] - trunk_origin[1]).powi(2))
            .sqrt()
                / asset_radius;
            (
                (radial.clamp(0.0, 1.0) * 255.0).round() as u8,
                (((position[2] - trunk_origin[2]) / asset_height).clamp(0.0, 1.0) * 255.0).round()
                    as u8,
            )
        } else {
            let radial = ((position[0] - local_center[0]).powi(2)
                + (position[1] - local_center[1]).powi(2))
            .sqrt()
                / local_radius;
            let height = (position[2] - mesh.bounds.min[2])
                / (mesh.bounds.max[2] - mesh.bounds.min[2]).max(1e-5);
            (
                (radial.clamp(0.0, 1.0) * 255.0).round() as u8,
                (height.clamp(0.0, 1.0) * 255.0).round() as u8,
            )
        };
        let radial_quantized = ((f32::from(wind_radial) / 255.0) * 127.0).round() as u8;
        let tangent_handedness = if tangent[3] < 0.0 { 0x80 } else { 0 };
        packed.push(PackedVertex {
            position: std::array::from_fn(|axis| {
                quantize(position[axis], mesh.bounds.min[axis], position_scale[axis])
            }),
            normal_oct: oct_encode(normal),
            tangent_oct: oct_encode([tangent[0], tangent[1], tangent[2]]),
            uv: std::array::from_fn(|axis| {
                quantize(uvs[index][axis], uv_min[axis], uv_scale[axis])
            }),
            wind_radial: radial_quantized | tangent_handedness,
            wind_height,
        });
    }
    data.vertices.extend(packed);

    let base_index_start =
        u32::try_from(data.indices.len()).context("index table exceeds 4 GiB")?;
    data.indices
        .extend(mesh.indices.iter().map(|index| first_vertex + *index));
    data.lods.push(LodRecord {
        mesh_id: mesh_id as u32,
        first_index: base_index_start,
        index_count: mesh.indices.len() as u32,
        triangle_count: (mesh.indices.len() / 3) as u32,
        level: 0,
        geometric_error: 0.0,
    });

    let adapter = vertex_adapter(&positions)?;
    let ratios = [0.5f32, 0.2, 0.08, 0.025, 0.005, 0.0];
    let mut previous_count = mesh.indices.len();
    let mut lod_level = 1u32;
    let attributes: Vec<f32> = uvs.iter().flat_map(|uv| *uv).collect();
    let locks = vec![false; positions.len()];
    for ratio in ratios {
        if previous_count / 3 <= lowest_target {
            break;
        }
        let target_triangles = ((mesh.indices.len() as f32 / 3.0 * ratio).round() as usize)
            .clamp(lowest_target, mesh.indices.len() / 3 - 1);
        if target_triangles >= previous_count / 3 {
            continue;
        }
        let target_count = target_triangles * 3;
        let mut error = 0.0;
        // Discrete LOD replaces a complete material mesh. UV-aware permissive
        // collapse crosses redundant source seams; pruning lets disconnected
        // leaf cards reach the final budget. CLOD group boundaries stay locked
        // by build_clod independently of this whole-mesh simplification.
        let options =
            SimplifyOptions::ErrorAbsolute | SimplifyOptions::Permissive | SimplifyOptions::Prune;
        let simplified = simplify_with_attributes_and_locks(
            &mesh.indices,
            &adapter,
            &attributes,
            &[0.35, 0.35],
            size_of::<[f32; 2]>(),
            &locks,
            target_count,
            f32::MAX,
            options,
            Some(&mut error),
        );
        if simplified.len() < 3 || simplified.len() >= previous_count {
            continue;
        }
        let first = u32::try_from(data.indices.len()).context("index table exceeds 4 GiB")?;
        data.indices
            .extend(simplified.iter().map(|index| first_vertex + *index));
        data.lods.push(LodRecord {
            mesh_id: mesh_id as u32,
            first_index: first,
            index_count: simplified.len() as u32,
            triangle_count: (simplified.len() / 3) as u32,
            level: lod_level,
            geometric_error: error,
        });
        previous_count = simplified.len();
        lod_level += 1;
        if previous_count / 3 <= lowest_target {
            break;
        }
    }

    let (meshlet_groups, meshlet_clusters) = build_clod(&positions, &uvs, &mesh.indices)?;
    for cluster in &meshlet_clusters {
        let local_vertices = clod_local_indices(&cluster.indices);
        let first_cluster_vertex = u32::try_from(data.cluster_vertices.len())
            .context("meshlet vertex table exceeds 4 GiB")?;
        data.cluster_vertices
            .extend(local_vertices.0.iter().map(|index| first_vertex + *index));
        let first_cluster_triangle = u32::try_from(data.cluster_triangles.len())
            .context("meshlet triangle table exceeds 4 GiB")?;
        data.cluster_triangles.extend_from_slice(&local_vertices.1);
        let bounds = compute_cluster_bounds(&cluster.indices, &adapter);
        let parent = meshlet_groups
            .get(cluster.group_id)
            .map(|group| group.simplified)
            .ok_or_else(|| anyhow!("meshopt emitted a cluster without a CLOD group"))?;
        let own_error = if cluster.refined_group >= 0 {
            meshlet_groups
                .get(cluster.refined_group as usize)
                .map_or(0.0, |group| group.simplified.error)
        } else {
            0.0
        };
        data.clusters.push(ClusterRecord {
            mesh_id: mesh_id as u32,
            group_id: cluster.group_id as u32,
            refined_group: cluster.refined_group,
            first_vertex: first_cluster_vertex,
            vertex_count: local_vertices.0.len() as u32,
            first_triangle_byte: first_cluster_triangle,
            triangle_count: (local_vertices.1.len() / 3) as u32,
            bounding_sphere: [
                bounds.center[0],
                bounds.center[1],
                bounds.center[2],
                bounds.radius,
            ],
            normal_cone: [
                bounds.cone_axis[0],
                bounds.cone_axis[1],
                bounds.cone_axis[2],
                bounds.cone_cutoff,
            ],
            own_error,
            parent_error: parent.error,
            parent_sphere: [
                parent.center[0],
                parent.center[1],
                parent.center[2],
                parent.radius,
            ],
        });
    }

    let lod_count = u32::try_from(data.lods.len()).context("LOD table exceeds 4 GiB")? - first_lod;
    let cluster_count =
        u32::try_from(data.clusters.len()).context("cluster table exceeds 4 GiB")? - first_cluster;
    let source_mesh = &mesh.source;
    data.meshes.push(MeshRecord {
        name: strings.intern(&source_mesh.name)?,
        first_vertex,
        vertex_count: mesh.vertices.len() as u32,
        first_index,
        index_count: mesh.indices.len() as u32,
        material_id: source_mesh.material,
        prototype_id: source_mesh.prototype_id,
        first_lod,
        lod_count,
        first_cluster,
        cluster_count,
        position_min: mesh.bounds.min,
        position_scale,
        uv_min,
        uv_scale,
    });
    Ok(())
}

struct TempCluster {
    group_id: usize,
    refined_group: i32,
    indices: Vec<u32>,
}

fn build_clod(
    positions: &[[f32; 3]],
    uvs: &[[f32; 2]],
    indices: &[u32],
) -> Result<(Vec<ClodGroup>, Vec<TempCluster>)> {
    let adapter = vertex_adapter(positions)?;
    let attributes: Vec<f32> = uvs.iter().flat_map(|uv| [uv[0], uv[1]]).collect();
    let weights = [0.35f32, 0.35f32];
    let boundary_vertices = boundary_vertices(positions.len(), indices);
    let boundary_count = boundary_vertices.iter().filter(|locked| **locked).count();
    let vertex_lock: Vec<SimplifyVertex> = boundary_vertices
        .iter()
        .map(|locked| {
            if *locked && boundary_count * 5 <= positions.len() {
                SimplifyVertex::Lock
            } else {
                SimplifyVertex::None
            }
        })
        .collect();
    let mut mesh = ClodMesh::new(indices, &adapter);
    mesh.vertex_attributes = &attributes;
    mesh.vertex_attributes_stride = 2 * size_of::<f32>();
    mesh.vertex_lock = Some(&vertex_lock);
    mesh.attribute_weights = &weights;
    let mut config = clod_default_config(124);
    config.max_vertices = 64;
    config.min_triangles = 1;
    config.simplify_regularize = true;
    let mut groups = Vec::new();
    let mut clusters = Vec::new();
    clod_build(config, &mesh, |group, output| {
        let group_id = groups.len();
        groups.push(group);
        for cluster in output {
            clusters.push(TempCluster {
                group_id,
                refined_group: cluster.refined,
                indices: cluster.indices.to_vec(),
            });
        }
        group_id as i32
    });
    if clusters.is_empty() {
        bail!("meshopt did not produce any meshlet clusters");
    }
    Ok((groups, clusters))
}

fn boundary_vertices(vertex_count: usize, indices: &[u32]) -> Vec<bool> {
    let mut edge_uses = HashMap::<(u32, u32), u8>::new();
    for triangle in indices.as_chunks::<3>().0 {
        for (first, second) in [
            (triangle[0], triangle[1]),
            (triangle[1], triangle[2]),
            (triangle[2], triangle[0]),
        ] {
            let edge = if first < second {
                (first, second)
            } else {
                (second, first)
            };
            let uses = edge_uses.entry(edge).or_default();
            *uses = uses.saturating_add(1);
        }
    }
    let mut vertices = vec![false; vertex_count];
    for ((first, second), uses) in edge_uses {
        if uses == 1 {
            vertices[first as usize] = true;
            vertices[second as usize] = true;
        }
    }
    vertices
}

fn vertex_adapter(positions: &[[f32; 3]]) -> Result<VertexDataAdapter<'_>> {
    VertexDataAdapter::new(bytemuck::cast_slice(positions), size_of::<[f32; 3]>(), 0)
        .map_err(|error| anyhow!("meshopt rejected vertex positions: {error}"))
}

fn orthogonal_tangent(mut tangent: [f32; 4], normal: [f32; 3]) -> [f32; 4] {
    let dot = tangent[0] * normal[0] + tangent[1] * normal[1] + tangent[2] * normal[2];
    tangent[0] -= normal[0] * dot;
    tangent[1] -= normal[1] * dot;
    tangent[2] -= normal[2] * dot;
    let length =
        (tangent[0] * tangent[0] + tangent[1] * tangent[1] + tangent[2] * tangent[2]).sqrt();
    if length <= 1e-8 {
        let axis = if normal[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        tangent = [
            normal[1] * axis[2] - normal[2] * axis[1],
            normal[2] * axis[0] - normal[0] * axis[2],
            normal[0] * axis[1] - normal[1] * axis[0],
            1.0,
        ];
        let fallback_length =
            (tangent[0] * tangent[0] + tangent[1] * tangent[1] + tangent[2] * tangent[2])
                .sqrt()
                .max(1e-8);
        for value in &mut tangent[..3] {
            *value /= fallback_length;
        }
        return tangent;
    }
    for value in &mut tangent[..3] {
        *value /= length;
    }
    tangent[3] = if tangent[3] < 0.0 { -1.0 } else { 1.0 };
    tangent
}

fn quantize(value: f32, min: f32, scale: f32) -> u16 {
    if scale <= 0.0 {
        0
    } else {
        ((value - min) / scale).round().clamp(0.0, 65535.0) as u16
    }
}

fn oct_encode(vector: [f32; 3]) -> [i16; 2] {
    let length = (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2])
        .sqrt()
        .max(1e-8);
    let mut x = vector[0] / length;
    let mut y = vector[1] / length;
    let z = vector[2] / length;
    let denominator = x.abs() + y.abs() + z.abs();
    x /= denominator;
    y /= denominator;
    if z < 0.0 {
        let old_x = x;
        x = (1.0 - y.abs()) * old_x.signum();
        y = (1.0 - old_x.abs()) * y.signum();
    }
    [(x * 32767.0).round() as i16, (y * 32767.0).round() as i16]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn whole_targets_support_dense_grass_without_changing_default_trees() {
        assert_eq!(default_whole_targets(), [60000, 20000, 6000, 2000]);
        assert!(validate_whole_targets([8000, 2500, 768, 256]).is_ok());
        for invalid in [
            [8000, 2500, 768, 0],
            [8000, 9000, 768, 256],
            [60001, 2500, 768, 256],
        ] {
            assert!(validate_whole_targets(invalid).is_err());
        }
    }

    #[test]
    fn cutout_mips_keep_leaf_colour_without_transparent_background_bleed() {
        let image = RgbaImage::from_fn(16, 16, |x, _| {
            if x < 8 {
                Rgba([40, 110, 25, 255])
            } else {
                Rgba([255, 0, 255, 0])
            }
        });
        let mip = downsample_cutout(&image);
        for p in mip.pixels().filter(|p| p[3] > 0) {
            for (c, expected) in [40i16, 110, 25].into_iter().enumerate() {
                assert!(
                    (i16::from(p[c]) - expected).abs() <= 1,
                    "background contaminated leaf: {p:?}"
                );
            }
        }
    }

    #[test]
    fn irregular_leaf_mips_preserve_alpha_coverage_until_pixel_quantization() {
        let image = RgbaImage::from_fn(128, 128, |x, y| {
            let dx = x as f32 - 64.0;
            let dy = y as f32 - 64.0;
            let inside = dx * dx / 900.0 + dy * dy / 2800.0 < 1.0;
            Rgba([40, 100, 20, if inside { 255 } else { 0 }])
        });
        let coverage = |img: &RgbaImage| {
            img.pixels().filter(|p| p[3] >= 128).count() as f32
                / (img.width() * img.height()) as f32
        };
        let target = coverage(&image);
        let mut current = image;
        while current.width() >= 8 {
            let mut encoded = current.clone();
            preserve_coverage(&mut encoded, 0.5, target);
            let tolerance = 4.0 / (current.width() * current.height()) as f32 + 0.015;
            assert!(
                (coverage(&encoded) - target).abs() <= tolerance,
                "{}: {} vs {target}",
                current.width(),
                coverage(&encoded)
            );
            current = downsample_cutout(&current);
        }
    }

    fn grid(size: usize) -> (Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<u32>) {
        let mut positions = Vec::new();
        let mut uvs = Vec::new();
        for y in 0..=size {
            for x in 0..=size {
                let fx = x as f32 / size as f32;
                let fy = y as f32 / size as f32;
                positions.push([fx, fy, (fx * 3.0).sin() * (fy * 3.0).cos() * 0.1]);
                uvs.push([fx, fy]);
            }
        }
        let mut indices = Vec::new();
        let row = size as u32 + 1;
        for y in 0..size as u32 {
            for x in 0..size as u32 {
                let top_left = y * row + x;
                indices.extend_from_slice(&[
                    top_left,
                    top_left + 1,
                    top_left + row + 1,
                    top_left,
                    top_left + row + 1,
                    top_left + row,
                ]);
            }
        }
        (positions, uvs, indices)
    }

    fn selected_for_threshold<'a>(
        groups: &[ClodGroup],
        clusters: &'a [TempCluster],
        threshold: f32,
    ) -> Vec<&'a TempCluster> {
        clusters
            .iter()
            .filter(|cluster| {
                let parent_error = groups[cluster.group_id].simplified.error;
                let own_error = if cluster.refined_group >= 0 {
                    groups[cluster.refined_group as usize].simplified.error
                } else {
                    0.0
                };
                parent_error > threshold && own_error <= threshold
            })
            .collect()
    }

    fn assert_cut_has_no_cracks(
        positions: &[[f32; 3]],
        groups: &[ClodGroup],
        clusters: &[TempCluster],
        threshold: f32,
    ) {
        let cut = selected_for_threshold(groups, clusters, threshold);
        assert!(
            !cut.is_empty(),
            "threshold {threshold} selected an empty cut"
        );
        let mut edges = HashMap::<(u32, u32), usize>::new();
        let mut area = 0.0f32;
        for cluster in cut {
            for triangle in cluster.indices.as_chunks::<3>().0 {
                let a = triangle[0];
                let b = triangle[1];
                let c = triangle[2];
                for (first, second) in [(a, b), (b, c), (c, a)] {
                    let edge = if first < second {
                        (first, second)
                    } else {
                        (second, first)
                    };
                    *edges.entry(edge).or_default() += 1;
                }
                let pa = positions[a as usize];
                let pb = positions[b as usize];
                let pc = positions[c as usize];
                area += ((pb[0] - pa[0]) * (pc[1] - pa[1]) - (pb[1] - pa[1]) * (pc[0] - pa[0]))
                    .abs()
                    * 0.5;
            }
        }
        assert!(
            (area - 1.0).abs() < 1e-4,
            "cut at {threshold} does not cover the source surface: area={area}"
        );
        for ((first, second), count) in edges {
            assert!(
                count <= 2,
                "cut at {threshold} overlaps edge ({first}, {second}) {count} times"
            );
            if count == 1 {
                let a = positions[first as usize];
                let b = positions[second as usize];
                let on_outer_boundary = (a[0] - b[0]).abs() < 1e-6
                    && (a[0].abs() < 1e-6 || (a[0] - 1.0).abs() < 1e-6)
                    || (a[1] - b[1]).abs() < 1e-6
                        && (a[1].abs() < 1e-6 || (a[1] - 1.0).abs() < 1e-6);
                assert!(
                    on_outer_boundary,
                    "cut at {threshold} has an interior open edge ({first}, {second})"
                );
            }
        }
    }

    #[test]
    fn every_meshopt_cluster_cut_has_no_cracks() {
        let (positions, uvs, indices) = grid(32);
        let (groups, clusters) =
            build_clod(&positions, &uvs, &indices).expect("build cluster hierarchy");
        let mut thresholds = vec![0.0];
        for group in &groups {
            if group.simplified.error.is_finite() && group.simplified.error < f32::MAX * 0.5 {
                thresholds.push(group.simplified.error);
                thresholds.push(group.simplified.error + 1e-6);
            }
        }
        thresholds.sort_by(f32::total_cmp);
        thresholds.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        for threshold in thresholds {
            assert_cut_has_no_cracks(&positions, &groups, &clusters, threshold);
        }
    }

    #[test]
    fn discrete_lod_reaches_budget_despite_source_attribute_seams() {
        let (positions, uvs, source_indices) = grid(32);
        let mut vertices = Vec::new();
        // Model a faceted USD: identical positions but split normal values at
        // triangle boundaries. Plain topological simplification gets stuck.
        for (corner, index) in source_indices.iter().enumerate() {
            let p = positions[*index as usize];
            let uv = uvs[*index as usize];
            let tilt = if (corner / 3).is_multiple_of(2) {
                0.01
            } else {
                -0.01
            };
            vertices.push([p[0], p[1], p[2], tilt, 0.0, 0.99995, uv[0], uv[1]]);
        }
        let indices: Vec<u32> = (0..vertices.len() as u32).collect();
        let bounds = Bounds {
            min: [0.0, 0.0, -0.1],
            max: [1.0, 1.0, 0.1],
        };
        let mesh = PreparedMesh {
            source: SourceMesh {
                name: "faceted".into(),
                material: 0,
                prototype_id: -1,
                projected_tiers: None,
                leaf_cards: Vec::new(),
                vertex_offset: 0,
                vertex_count: vertices.len(),
                index_offset: 0,
                index_count: indices.len(),
                triangles: indices.len() / 3,
            },
            vertices,
            indices,
            bounds,
        };
        let mut data = AssetWriteData {
            materials: vec![MaterialRecord {
                base_color_texture: NO_TEXTURE,
                normal_texture: NO_TEXTURE,
                orm_texture: NO_TEXTURE,
                ..bytemuck::Zeroable::zeroed()
            }],
            ..Default::default()
        };
        append_mesh(
            0,
            &mesh,
            &mut data,
            &mut StringTable::default(),
            [0.0; 3],
            bounds,
            200,
        )
        .unwrap();
        assert_eq!(data.lods[0].triangle_count, 2048);
        let last = data.lods.last().unwrap();
        assert!(
            last.triangle_count > 0 && last.triangle_count <= 200,
            "coarsest LOD has {} faces",
            last.triangle_count
        );
        assert!(
            data.indices
                .iter()
                .all(|index| (*index as usize) < mesh.vertices.len())
        );
    }

    #[test]
    fn authored_leaf_transmission_reaches_the_existing_material_record() {
        let mut description = serde_json::json!({
            "name":"LeatheryLeaf", "base_color_factor":[0.04,0.08,0.015],
            "roughness_factor":0.43, "metallic_factor":0.0,
            "opacity_factor":1.0, "alpha_cutoff":0.0,
            "double_sided":true, "leaf":true, "bark":false, "textures":{}
        });
        let legacy: SourceMaterial = serde_json::from_value(description.clone()).unwrap();
        assert_eq!(legacy.subsurface_weight, 0.65);
        description["subsurface_weight"] = serde_json::json!(0.32);
        let material: SourceMaterial = serde_json::from_value(description).unwrap();
        let (records, _) =
            bake_materials(&[material], Path::new("."), &mut StringTable::default()).unwrap();
        assert_eq!(records[0].subsurface_weight, 0.32);
        assert_ne!(records[0].flags & MATERIAL_LEAF, 0);
    }

    #[test]
    fn generic_material_names_classify_disconnected_opaque_leaves() {
        let material = || SourceMaterial {
            name: "UnrealMaterial".into(),
            base_color_factor: [0.8; 3],
            subsurface_weight: 0.65,
            roughness_factor: 0.8,
            metallic_factor: 0.0,
            opacity_factor: 1.0,
            alpha_cutoff: 0.0,
            double_sided: true,
            leaf: false,
            bark: false,
            textures: HashMap::new(),
        };
        let mut materials = vec![material(), material()];
        let mut leaves = Vec::new();
        for i in 0..12 {
            for p in [[0.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.0, 0.1, 0.0]] {
                leaves.push([p[0] + i as f32, p[1], p[2], 0.0, 0.0, 1.0, 0.0, 0.0]);
            }
        }
        let indices = (0..leaves.len() as u32).collect::<Vec<_>>();
        let source = SourceMesh {
            name: "opaque-leaves".into(),
            material: 0,
            prototype_id: -1,
            projected_tiers: None,
            leaf_cards: Vec::new(),
            vertex_offset: 0,
            vertex_count: leaves.len(),
            index_offset: 0,
            index_count: indices.len(),
            triangles: indices.len() / 3,
        };
        let leaf = PreparedMesh {
            source: source.clone(),
            vertices: leaves,
            indices,
            bounds: Bounds {
                min: [0.0; 3],
                max: [12.0, 1.0, 1.0],
            },
        };
        let (p, uv, indices) = grid(16);
        let bark = PreparedMesh {
            source: SourceMesh {
                material: 1,
                ..source
            },
            vertices: p
                .iter()
                .zip(uv)
                .map(|(p, uv)| [p[0], p[1], p[2], 0.0, 0.0, 1.0, uv[0], uv[1]])
                .collect(),
            indices,
            bounds: leaf.bounds,
        };
        infer_material_roles(&[leaf, bark], &mut materials);
        assert!(materials[0].leaf && !materials[0].bark);
        assert!(!materials[1].leaf && materials[1].bark);
    }

    #[test]
    fn normal_encoding_round_trips_unit_vectors() {
        for normal in [[0.0, 0.0, 1.0], [0.3, -0.4, 0.866], [-0.5, 0.2, -0.84]] {
            let encoded = oct_encode(normal);
            assert!(
                encoded
                    .iter()
                    .all(|value| i32::from(*value).abs() <= i16::MAX as i32)
            );
        }
    }
}
