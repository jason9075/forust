//! Memory-mappable, little-endian contract shared by `forest-bake` and the renderer.
//!
//! Every top-level section starts at a 16-byte boundary. The runtime can map the file
//! read-only and use the packed vertex, material, LOD, cluster, instance, and texture
//! records without deserializing them. Texture mip bytes are stored as GPU-ready BCn.

use std::{error::Error, fmt, fs::File, mem::size_of, path::Path};

use bytemuck::{Pod, Zeroable};
use memmap2::{Mmap, MmapOptions};

pub mod ground;
pub mod proxy_recipe;
pub mod representation;

pub const MAGIC: [u8; 8] = *b"FOREST\0\0";
pub const FORMAT_VERSION: u32 = 2;
pub const NO_SOURCE_LOD: u32 = u32::MAX;
pub const GEOMETRY_MAGIC: [u8; 8] = *b"FLOD2\0\0\0";
pub const NO_TEXTURE: u32 = u32::MAX;
pub const NO_PROTOTYPE: i32 = -1;

pub const MATERIAL_ALPHA_TEST: u32 = 1 << 0;
pub const MATERIAL_DOUBLE_SIDED: u32 = 1 << 1;
pub const MATERIAL_LEAF: u32 = 1 << 2;
pub const MATERIAL_BARK: u32 = 1 << 3;
pub const MATERIAL_SUBSURFACE: u32 = 1 << 4;
pub const MATERIAL_WIND: u32 = 1 << 5;

pub const TEXTURE_BC7_RGBA: u32 = 1;
pub const TEXTURE_BC5_RG: u32 = 2;
pub const TEXTURE_BC4_R: u32 = 3;
pub const TEXTURE_BC7_ORM: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct AssetHeader {
    pub magic: [u8; 8],
    pub version: u32,
    pub header_bytes: u32,
    pub file_bytes: u64,
    pub input_hash: [u8; 32],
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub bounding_sphere: [f32; 4],
    pub trunk_origin: [f32; 3],
    pub position_scale: [f32; 3],
    pub uv_min: [f32; 2],
    pub uv_scale: [f32; 2],
    pub flags: u32,
    pub reserved0: u32,
    pub vertex_count: u32,
    pub index_count: u32,
    pub material_count: u32,
    pub lod_count: u32,
    pub mesh_count: u32,
    pub cluster_count: u32,
    pub cluster_vertex_count: u32,
    pub cluster_triangle_byte_count: u32,
    pub prototype_count: u32,
    pub instance_count: u32,
    pub texture_count: u32,
    pub mip_count: u32,
    pub string_byte_count: u32,
    pub reserved1: u32,
    pub vertex_offset: u64,
    pub index_offset: u64,
    pub material_offset: u64,
    pub lod_offset: u64,
    pub mesh_offset: u64,
    pub cluster_offset: u64,
    pub cluster_vertex_offset: u64,
    pub cluster_triangle_offset: u64,
    pub prototype_offset: u64,
    pub instance_offset: u64,
    pub texture_offset: u64,
    pub mip_offset: u64,
    pub string_offset: u64,
    pub texture_data_offset: u64,
}

/// 20-byte GPU vertex: u16 position/UV, octahedral i16 normal/tangent, and two u8 wind weights.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PackedVertex {
    pub position: [u16; 3],
    pub normal_oct: [i16; 2],
    pub tangent_oct: [i16; 2],
    pub uv: [u16; 2],
    /// Seven-bit distance from the trunk axis; bit 7 stores tangent handedness.
    pub wind_radial: u8,
    /// Height above the trunk base (0 at the base, 255 at the asset top).
    pub wind_height: u8,
}

/// Additive v2 geometry; material is constant over every triangle.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct GeometryVertex {
    pub packed: PackedVertex,
    pub material_id: u32,
}

/// Independently decoded asset-local geometry. Indices address the v2 vertex table.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct GeometryLod {
    /// NO_SOURCE_LOD for whole-tree LODs; otherwise an index into the v1 LOD table.
    pub source_lod: u32,
    pub level: u32,
    pub first_vertex: u32,
    pub vertex_count: u32,
    pub first_index: u32,
    pub index_count: u32,
    pub geometric_error: f32,
    pub coverage_scale: f32,
    pub position_min: [f32; 3],
    pub position_scale: [f32; 3],
    pub uv_min: [f32; 2],
    pub uv_scale: [f32; 2],
    pub bounding_sphere: [f32; 4],
}

/// Fixed 64-byte trailer; the legacy header and tables are unchanged.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct GeometryFooter {
    pub magic: [u8; 8],
    pub lod_count: u32,
    pub whole_lod_count: u32,
    pub vertex_count: u32,
    pub index_count: u32,
    pub lod_offset: u64,
    pub vertex_offset: u64,
    pub index_offset: u64,
    pub switch_error: f32,
    pub reserved0: u32,
    pub reserved1: u64,
}

#[derive(Clone, Debug, Default)]
pub struct GeometryWriteData {
    pub lods: Vec<GeometryLod>,
    pub vertices: Vec<GeometryVertex>,
    pub indices: Vec<u32>,
    pub whole_lod_count: u32,
    pub switch_error: f32,
}

#[derive(Clone, Copy, Debug)]
pub enum TreeGeometry<'a> {
    PrototypeHierarchy,
    WholeTree(&'a GeometryLod),
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct StringRef {
    pub offset: u32,
    pub length: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct MaterialRecord {
    pub name: StringRef,
    pub base_color_factor: [f32; 4],
    pub roughness_factor: f32,
    pub metallic_factor: f32,
    pub alpha_cutoff: f32,
    pub subsurface_weight: f32,
    pub base_color_texture: u32,
    pub normal_texture: u32,
    pub orm_texture: u32,
    pub flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct LodRecord {
    pub mesh_id: u32,
    pub first_index: u32,
    pub index_count: u32,
    pub triangle_count: u32,
    pub level: u32,
    pub geometric_error: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct MeshRecord {
    pub name: StringRef,
    pub first_vertex: u32,
    pub vertex_count: u32,
    pub first_index: u32,
    pub index_count: u32,
    pub material_id: u32,
    /// `NO_PROTOTYPE` means the mesh is part of the static asset body.
    pub prototype_id: i32,
    pub first_lod: u32,
    pub lod_count: u32,
    pub first_cluster: u32,
    pub cluster_count: u32,
    /// Quantized positions and UVs decode per mesh/prototype to retain local precision.
    pub position_min: [f32; 3],
    pub position_scale: [f32; 3],
    pub uv_min: [f32; 2],
    pub uv_scale: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ClusterRecord {
    pub mesh_id: u32,
    pub group_id: u32,
    /// More detailed CLOD group; -1 marks a terminal/original cluster.
    pub refined_group: i32,
    pub first_vertex: u32,
    pub vertex_count: u32,
    pub first_triangle_byte: u32,
    pub triangle_count: u32,
    pub bounding_sphere: [f32; 4],
    /// Normal cone axis.xyz and cutoff cosine.
    pub normal_cone: [f32; 4],
    /// Error of the cluster geometry and of the parent/coarser group.
    pub own_error: f32,
    pub parent_error: f32,
    pub parent_sphere: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PrototypeRecord {
    pub name: StringRef,
    pub first_mesh: u32,
    pub mesh_count: u32,
    pub first_instance: u32,
    pub instance_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct InstanceRecord {
    pub prototype_id: u32,
    pub flags: u32,
    /// Row-major, row-vector transform from prototype-local to asset-local space.
    pub transform: [f32; 16],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct TextureRecord {
    pub name: StringRef,
    pub format: u32,
    pub flags: u32,
    pub width: u32,
    pub height: u32,
    pub first_mip: u32,
    pub mip_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct TextureMipRecord {
    pub width: u32,
    pub height: u32,
    pub data_offset: u64,
    pub data_bytes: u32,
    pub reserved: u32,
}

/// High-level texture input to the file encoder; mip data is already GPU-compressed.
#[derive(Clone, Debug)]
pub struct EncodedTexture {
    pub name: StringRef,
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub flags: u32,
    pub mips: Vec<EncodedMip>,
}

#[derive(Clone, Debug)]
pub struct EncodedMip {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

/// Complete set of arrays to serialize. Offsets are assigned by [`encode_asset`].
#[derive(Clone, Debug, Default)]
pub struct AssetWriteData {
    pub input_hash: [u8; 32],
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub bounding_sphere: [f32; 4],
    pub trunk_origin: [f32; 3],
    pub position_scale: [f32; 3],
    pub uv_min: [f32; 2],
    pub uv_scale: [f32; 2],
    pub flags: u32,
    pub vertices: Vec<PackedVertex>,
    pub indices: Vec<u32>,
    pub materials: Vec<MaterialRecord>,
    pub lods: Vec<LodRecord>,
    pub meshes: Vec<MeshRecord>,
    pub clusters: Vec<ClusterRecord>,
    pub cluster_vertices: Vec<u32>,
    pub cluster_triangles: Vec<u8>,
    pub prototypes: Vec<PrototypeRecord>,
    pub instances: Vec<InstanceRecord>,
    pub textures: Vec<EncodedTexture>,
    pub string_bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetError(pub String);

impl fmt::Display for AssetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for AssetError {}

/// Serialize all tables and payloads with 16-byte section alignment.
pub fn encode_asset(data: &AssetWriteData) -> Result<Vec<u8>, AssetError> {
    encode_asset_with_geometry(data, &GeometryWriteData::default())
}

pub fn encode_asset_with_geometry(
    data: &AssetWriteData,
    geometry: &GeometryWriteData,
) -> Result<Vec<u8>, AssetError> {
    if !cfg!(target_endian = "little") {
        return Err(AssetError(
            "asset writer requires a little-endian host".into(),
        ));
    }
    let sizes = [
        data.vertices.len(),
        data.indices.len(),
        data.materials.len(),
        data.lods.len(),
        data.meshes.len(),
        data.clusters.len(),
        data.cluster_vertices.len(),
        data.cluster_triangles.len(),
        data.prototypes.len(),
        data.instances.len(),
        data.textures.len(),
        data.string_bytes.len(),
    ];
    if sizes.iter().any(|count| *count > u32::MAX as usize) {
        return Err(AssetError(
            "asset table exceeds the 32-bit element count limit".into(),
        ));
    }
    if data.textures.iter().any(|texture| texture.mips.is_empty()) {
        return Err(AssetError(
            "each texture must contain at least one mip level".into(),
        ));
    }
    let mip_count: usize = data.textures.iter().map(|texture| texture.mips.len()).sum();
    if mip_count > u32::MAX as usize {
        return Err(AssetError(
            "texture mip table exceeds the 32-bit element count limit".into(),
        ));
    }

    let mut bytes = vec![0; size_of::<AssetHeader>()];
    let mut header = AssetHeader::zeroed();
    header.magic = MAGIC;
    header.version = FORMAT_VERSION;
    header.header_bytes = size_of::<AssetHeader>() as u32;
    header.input_hash = data.input_hash;
    header.bounds_min = data.bounds_min;
    header.bounds_max = data.bounds_max;
    header.bounding_sphere = data.bounding_sphere;
    header.trunk_origin = data.trunk_origin;
    header.position_scale = data.position_scale;
    header.uv_min = data.uv_min;
    header.uv_scale = data.uv_scale;
    header.flags = data.flags;

    header.vertex_offset = append_pod_section(&mut bytes, &data.vertices);
    header.index_offset = append_pod_section(&mut bytes, &data.indices);
    header.material_offset = append_pod_section(&mut bytes, &data.materials);
    header.lod_offset = append_pod_section(&mut bytes, &data.lods);
    header.mesh_offset = append_pod_section(&mut bytes, &data.meshes);
    header.cluster_offset = append_pod_section(&mut bytes, &data.clusters);
    header.cluster_vertex_offset = append_pod_section(&mut bytes, &data.cluster_vertices);
    header.cluster_triangle_offset = append_bytes_section(&mut bytes, &data.cluster_triangles);
    header.prototype_offset = append_pod_section(&mut bytes, &data.prototypes);
    header.instance_offset = append_pod_section(&mut bytes, &data.instances);
    header.string_offset = append_bytes_section(&mut bytes, &data.string_bytes);

    align_to(&mut bytes, 16);
    let texture_record_offset = bytes.len();
    bytes.resize(
        bytes.len() + data.textures.len() * size_of::<TextureRecord>(),
        0,
    );
    header.texture_offset = texture_record_offset as u64;

    align_to(&mut bytes, 16);
    header.mip_offset = bytes.len() as u64;
    let mip_section_start = bytes.len();
    bytes.resize(bytes.len() + mip_count * size_of::<TextureMipRecord>(), 0);
    align_to(&mut bytes, 16);
    header.texture_data_offset = bytes.len() as u64;

    let mut texture_records = Vec::with_capacity(data.textures.len());
    let mut mip_records = Vec::with_capacity(mip_count);
    for texture in &data.textures {
        let first_mip = mip_records.len() as u32;
        texture_records.push(TextureRecord {
            name: texture.name,
            format: texture.format,
            flags: texture.flags,
            width: texture.width,
            height: texture.height,
            first_mip,
            mip_count: texture.mips.len() as u32,
        });
        for mip in &texture.mips {
            align_to(&mut bytes, 16);
            let data_offset = bytes.len() as u64;
            if mip.bytes.len() > u32::MAX as usize {
                return Err(AssetError(
                    "a texture mip exceeds the 32-bit byte count limit".into(),
                ));
            }
            mip_records.push(TextureMipRecord {
                width: mip.width,
                height: mip.height,
                data_offset,
                data_bytes: mip.bytes.len() as u32,
                reserved: 0,
            });
            bytes.extend_from_slice(&mip.bytes);
        }
    }
    let mip_bytes = bytemuck::cast_slice(&mip_records);
    bytes[mip_section_start..mip_section_start + mip_bytes.len()].copy_from_slice(mip_bytes);
    let texture_bytes = bytemuck::cast_slice(&texture_records);
    bytes[texture_record_offset..texture_record_offset + texture_bytes.len()]
        .copy_from_slice(texture_bytes);

    header.vertex_count = data.vertices.len() as u32;
    header.index_count = data.indices.len() as u32;
    header.material_count = data.materials.len() as u32;
    header.lod_count = data.lods.len() as u32;
    header.mesh_count = data.meshes.len() as u32;
    header.cluster_count = data.clusters.len() as u32;
    header.cluster_vertex_count = data.cluster_vertices.len() as u32;
    header.cluster_triangle_byte_count = data.cluster_triangles.len() as u32;
    header.prototype_count = data.prototypes.len() as u32;
    header.instance_count = data.instances.len() as u32;
    header.texture_count = data.textures.len() as u32;
    header.mip_count = mip_count as u32;
    header.string_byte_count = data.string_bytes.len() as u32;
    let mut footer = GeometryFooter {
        magic: GEOMETRY_MAGIC,
        whole_lod_count: geometry.whole_lod_count,
        switch_error: geometry.switch_error,
        ..GeometryFooter::zeroed()
    };
    footer.vertex_count = u32::try_from(geometry.vertices.len())
        .map_err(|_| AssetError("v2 vertex table too large".into()))?;
    footer.index_count = u32::try_from(geometry.indices.len())
        .map_err(|_| AssetError("v2 index table too large".into()))?;
    footer.lod_count = u32::try_from(geometry.lods.len())
        .map_err(|_| AssetError("v2 LOD table too large".into()))?;
    footer.vertex_offset = append_pod_section(&mut bytes, &geometry.vertices);
    footer.index_offset = append_pod_section(&mut bytes, &geometry.indices);
    footer.lod_offset = append_pod_section(&mut bytes, &geometry.lods);
    append_pod_section(&mut bytes, &[footer]);
    header.file_bytes = bytes.len() as u64;
    bytes[..size_of::<AssetHeader>()].copy_from_slice(bytemuck::bytes_of(&header));
    Ok(bytes)
}

fn append_pod_section<T: Pod>(bytes: &mut Vec<u8>, values: &[T]) -> u64 {
    align_to(bytes, 16);
    let offset = bytes.len() as u64;
    bytes.extend_from_slice(bytemuck::cast_slice(values));
    offset
}

fn append_bytes_section(bytes: &mut Vec<u8>, values: &[u8]) -> u64 {
    align_to(bytes, 16);
    let offset = bytes.len() as u64;
    bytes.extend_from_slice(values);
    offset
}

fn align_to(bytes: &mut Vec<u8>, alignment: usize) {
    let padding = (alignment - bytes.len() % alignment) % alignment;
    bytes.resize(bytes.len() + padding, 0);
}

/// Read-only views over a validated memory-mapped or in-memory asset.
#[derive(Clone, Copy)]
pub struct AssetView<'a> {
    bytes: &'a [u8],
    header: &'a AssetHeader,
    geometry: Option<&'a GeometryFooter>,
}

impl<'a> AssetView<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Result<Self, AssetError> {
        if bytes.len() < size_of::<AssetHeader>() {
            return Err(AssetError("file is shorter than the asset header".into()));
        }
        if !(bytes.as_ptr() as usize).is_multiple_of(std::mem::align_of::<AssetHeader>()) {
            return Err(AssetError(
                "asset bytes are not aligned for the header".into(),
            ));
        }
        let header: &AssetHeader = bytemuck::try_from_bytes(&bytes[..size_of::<AssetHeader>()])
            .map_err(|_| AssetError("asset header could not be read".into()))?;
        if header.magic != MAGIC {
            return Err(AssetError("invalid forest asset magic".into()));
        }
        if header.version != 1 && header.version != FORMAT_VERSION {
            return Err(AssetError(format!(
                "unsupported asset version {}",
                header.version
            )));
        }
        if header.header_bytes as usize != size_of::<AssetHeader>()
            || header.file_bytes != bytes.len() as u64
        {
            return Err(AssetError(
                "asset header size does not match the file".into(),
            ));
        }
        if !cfg!(target_endian = "little") {
            return Err(AssetError(
                "zero-copy views require a little-endian host".into(),
            ));
        }
        let geometry = if header.version == 2 {
            let tail = bytes
                .len()
                .checked_sub(size_of::<GeometryFooter>())
                .ok_or_else(|| AssetError("missing v2 geometry footer".into()))?;
            let footer: &GeometryFooter = bytemuck::try_from_bytes(&bytes[tail..])
                .map_err(|_| AssetError("unaligned v2 footer".into()))?;
            if footer.magic != GEOMETRY_MAGIC || footer.whole_lod_count > footer.lod_count {
                return Err(AssetError("invalid v2 geometry footer".into()));
            }
            Some(footer)
        } else {
            None
        };
        let view = Self {
            bytes,
            header,
            geometry,
        };
        // Check ordered, disjoint table extents before reading any records.
        // Counts come from disk and must never drive an allocation.
        let sections = [
            (
                header.vertex_offset,
                header.vertex_count,
                size_of::<PackedVertex>(),
            ),
            (header.index_offset, header.index_count, size_of::<u32>()),
            (
                header.material_offset,
                header.material_count,
                size_of::<MaterialRecord>(),
            ),
            (header.lod_offset, header.lod_count, size_of::<LodRecord>()),
            (
                header.mesh_offset,
                header.mesh_count,
                size_of::<MeshRecord>(),
            ),
            (
                header.cluster_offset,
                header.cluster_count,
                size_of::<ClusterRecord>(),
            ),
            (
                header.cluster_vertex_offset,
                header.cluster_vertex_count,
                size_of::<u32>(),
            ),
            (
                header.cluster_triangle_offset,
                header.cluster_triangle_byte_count,
                1,
            ),
            (
                header.prototype_offset,
                header.prototype_count,
                size_of::<PrototypeRecord>(),
            ),
            (
                header.instance_offset,
                header.instance_count,
                size_of::<InstanceRecord>(),
            ),
            (header.string_offset, header.string_byte_count, 1),
            (
                header.texture_offset,
                header.texture_count,
                size_of::<TextureRecord>(),
            ),
            (
                header.mip_offset,
                header.mip_count,
                size_of::<TextureMipRecord>(),
            ),
        ];
        let mut previous_end = size_of::<AssetHeader>() as u64;
        for (offset, count, stride) in sections {
            let end = offset
                .checked_add(u64::from(count) * stride as u64)
                .ok_or_else(|| AssetError("section range overflow".into()))?;
            if offset % 16 != 0 || offset < previous_end || end > header.file_bytes {
                return Err(AssetError("invalid or overlapping asset section".into()));
            }
            previous_end = end;
        }
        if !header.texture_data_offset.is_multiple_of(16)
            || header.texture_data_offset < previous_end
            || header.texture_data_offset > header.file_bytes
        {
            return Err(AssetError("texture payload offset is out of bounds".into()));
        }
        view.vertices()?;
        view.indices()?;
        view.materials()?;
        view.lods()?;
        view.meshes()?;
        view.clusters()?;
        view.cluster_vertices()?;
        view.cluster_triangles()?;
        view.prototypes()?;
        view.instances()?;
        view.textures()?;
        view.mips()?;
        view.strings()?;
        view.validate_references()?;
        view.validate_geometry()?;
        Ok(view)
    }

    pub fn geometry_footer(&self) -> Option<&'a GeometryFooter> {
        self.geometry
    }
    pub fn geometry_lods(&self) -> Result<&'a [GeometryLod], AssetError> {
        self.geometry
            .map_or(Ok(&[]), |f| self.pod_slice(f.lod_offset, f.lod_count))
    }
    pub fn geometry_vertices(&self) -> Result<&'a [GeometryVertex], AssetError> {
        self.geometry
            .map_or(Ok(&[]), |f| self.pod_slice(f.vertex_offset, f.vertex_count))
    }
    pub fn geometry_indices(&self) -> Result<&'a [u32], AssetError> {
        self.geometry
            .map_or(Ok(&[]), |f| self.pod_slice(f.index_offset, f.index_count))
    }
    pub fn whole_tree_lods(&self) -> Result<&'a [GeometryLod], AssetError> {
        let count = self.geometry.map_or(0, |f| f.whole_lod_count as usize);
        self.geometry_lods()?
            .get(..count)
            .ok_or_else(|| AssetError("whole-tree LOD count out of bounds".into()))
    }
    pub fn corrected_lod(&self, source_lod: u32) -> Result<Option<&'a GeometryLod>, AssetError> {
        if source_lod == NO_SOURCE_LOD {
            return Ok(None);
        }
        Ok(self
            .geometry_lods()?
            .iter()
            .find(|lod| lod.source_lod == source_lod))
    }
    /// World-space error budget, after accounting for tree instance scale.
    pub fn select_tree_geometry(&self, allowed_error: f32) -> Result<TreeGeometry<'a>, AssetError> {
        if !allowed_error.is_finite() || allowed_error < 0.0 {
            return Err(AssetError(
                "error budget must be finite and nonnegative".into(),
            ));
        }
        if let Some(f) = self.geometry
            && allowed_error >= f.switch_error
            && let Some(lod) = self
                .whole_tree_lods()?
                .iter()
                .rev()
                .find(|lod| lod.geometric_error <= allowed_error)
        {
            return Ok(TreeGeometry::WholeTree(lod));
        }
        Ok(TreeGeometry::PrototypeHierarchy)
    }

    fn validate_geometry(&self) -> Result<(), AssetError> {
        let Some(f) = self.geometry else {
            return Ok(());
        };
        let mut end = self.header.texture_data_offset;
        for mip in self.mips()? {
            end = end.max(
                mip.data_offset
                    .checked_add(u64::from(mip.data_bytes))
                    .ok_or_else(|| AssetError("mip range overflow".into()))?,
            );
        }
        let footer_start = self.bytes.len() as u64 - size_of::<GeometryFooter>() as u64;
        for (offset, count, size) in [
            (f.vertex_offset, f.vertex_count, size_of::<GeometryVertex>()),
            (f.index_offset, f.index_count, 4),
            (f.lod_offset, f.lod_count, size_of::<GeometryLod>()),
        ] {
            let next = offset
                .checked_add(u64::from(count) * size as u64)
                .ok_or_else(|| AssetError("v2 table range overflow".into()))?;
            if !offset.is_multiple_of(16) || offset < end || next > footer_start {
                return Err(AssetError(
                    "v2 table overlaps payload or exceeds file".into(),
                ));
            }
            end = next;
        }
        if !f.switch_error.is_finite() || f.switch_error < 0.0 {
            return Err(AssetError("invalid whole-tree switch error".into()));
        }
        let vertices = self.geometry_vertices()?;
        let indices = self.geometry_indices()?;
        let mut previous_error = 0.0;
        for (id, lod) in self.geometry_lods()?.iter().enumerate() {
            check_range(
                lod.first_vertex,
                lod.vertex_count,
                vertices.len(),
                "v2 LOD vertices",
            )?;
            check_range(
                lod.first_index,
                lod.index_count,
                indices.len(),
                "v2 LOD indices",
            )?;
            if lod.index_count == 0
                || !lod.index_count.is_multiple_of(3)
                || !lod.geometric_error.is_finite()
                || lod.geometric_error < 0.0
                || !lod.coverage_scale.is_finite()
                || lod.coverage_scale <= 0.0
                || lod
                    .position_min
                    .iter()
                    .chain(lod.position_scale.iter())
                    .chain(lod.uv_min.iter())
                    .chain(lod.uv_scale.iter())
                    .chain(lod.bounding_sphere.iter())
                    .any(|v| !v.is_finite())
            {
                return Err(AssetError("invalid v2 geometry LOD".into()));
            }
            if id < f.whole_lod_count as usize {
                if lod.source_lod != NO_SOURCE_LOD
                    || lod.level != id as u32
                    || lod.geometric_error < previous_error
                {
                    return Err(AssetError("invalid whole-tree LOD chain".into()));
                }
                previous_error = lod.geometric_error;
            } else if lod.source_lod as usize >= self.header.lod_count as usize {
                return Err(AssetError("corrected source LOD out of bounds".into()));
            }
            let selected = &indices
                [lod.first_index as usize..lod.first_index as usize + lod.index_count as usize];
            if selected.iter().any(|i| {
                *i < lod.first_vertex
                    || u64::from(*i) >= u64::from(lod.first_vertex) + u64::from(lod.vertex_count)
            }) {
                return Err(AssetError("v2 LOD index out of bounds".into()));
            }
        }
        if vertices
            .iter()
            .any(|v| v.material_id >= self.header.material_count)
        {
            return Err(AssetError("v2 vertex material out of bounds".into()));
        }
        for tri in indices.as_chunks::<3>().0 {
            if tri.iter().any(|i| *i as usize >= vertices.len()) {
                return Err(AssetError("v2 triangle out of bounds".into()));
            }
            if vertices[tri[0] as usize].material_id != vertices[tri[1] as usize].material_id
                || vertices[tri[0] as usize].material_id != vertices[tri[2] as usize].material_id
            {
                return Err(AssetError("v2 triangle crosses materials".into()));
            }
        }
        if f.whole_lod_count > 0 && f.switch_error < self.whole_tree_lods()?[0].geometric_error {
            return Err(AssetError("switch error precedes whole-tree LOD".into()));
        }
        Ok(())
    }

    pub fn header(&self) -> &'a AssetHeader {
        self.header
    }
    pub fn vertices(&self) -> Result<&'a [PackedVertex], AssetError> {
        self.pod_slice(self.header.vertex_offset, self.header.vertex_count)
    }
    pub fn indices(&self) -> Result<&'a [u32], AssetError> {
        self.pod_slice(self.header.index_offset, self.header.index_count)
    }
    pub fn materials(&self) -> Result<&'a [MaterialRecord], AssetError> {
        self.pod_slice(self.header.material_offset, self.header.material_count)
    }
    pub fn lods(&self) -> Result<&'a [LodRecord], AssetError> {
        self.pod_slice(self.header.lod_offset, self.header.lod_count)
    }
    pub fn meshes(&self) -> Result<&'a [MeshRecord], AssetError> {
        self.pod_slice(self.header.mesh_offset, self.header.mesh_count)
    }
    pub fn clusters(&self) -> Result<&'a [ClusterRecord], AssetError> {
        self.pod_slice(self.header.cluster_offset, self.header.cluster_count)
    }
    pub fn cluster_vertices(&self) -> Result<&'a [u32], AssetError> {
        self.pod_slice(
            self.header.cluster_vertex_offset,
            self.header.cluster_vertex_count,
        )
    }
    pub fn cluster_triangles(&self) -> Result<&'a [u8], AssetError> {
        self.byte_slice(
            self.header.cluster_triangle_offset,
            self.header.cluster_triangle_byte_count,
        )
    }
    pub fn prototypes(&self) -> Result<&'a [PrototypeRecord], AssetError> {
        self.pod_slice(self.header.prototype_offset, self.header.prototype_count)
    }
    pub fn instances(&self) -> Result<&'a [InstanceRecord], AssetError> {
        self.pod_slice(self.header.instance_offset, self.header.instance_count)
    }
    pub fn textures(&self) -> Result<&'a [TextureRecord], AssetError> {
        self.pod_slice(self.header.texture_offset, self.header.texture_count)
    }
    pub fn mips(&self) -> Result<&'a [TextureMipRecord], AssetError> {
        self.pod_slice(self.header.mip_offset, self.header.mip_count)
    }
    pub fn strings(&self) -> Result<&'a [u8], AssetError> {
        self.byte_slice(self.header.string_offset, self.header.string_byte_count)
    }

    pub fn string(&self, reference: StringRef) -> Result<&'a str, AssetError> {
        let bytes = self.strings()?;
        let start = reference.offset as usize;
        let end = start
            .checked_add(reference.length as usize)
            .ok_or_else(|| AssetError("string range overflow".into()))?;
        let value = bytes
            .get(start..end)
            .ok_or_else(|| AssetError("string reference is out of bounds".into()))?;
        std::str::from_utf8(value).map_err(|_| AssetError("asset string is not UTF-8".into()))
    }

    pub fn mip_bytes(&self, mip: &TextureMipRecord) -> Result<&'a [u8], AssetError> {
        if mip.data_offset < self.header.texture_data_offset {
            return Err(AssetError(
                "mip references data outside the texture payload".into(),
            ));
        }
        let start = usize::try_from(mip.data_offset)
            .map_err(|_| AssetError("mip offset exceeds address space".into()))?;
        let end = start
            .checked_add(mip.data_bytes as usize)
            .ok_or_else(|| AssetError("mip range overflow".into()))?;
        self.bytes
            .get(start..end)
            .ok_or_else(|| AssetError("mip data is out of bounds".into()))
    }

    fn pod_slice<T: Pod>(&self, offset: u64, count: u32) -> Result<&'a [T], AssetError> {
        let bytes = self.byte_slice(
            offset,
            count
                .checked_mul(size_of::<T>() as u32)
                .ok_or_else(|| AssetError("section size overflow".into()))?,
        )?;
        bytemuck::try_cast_slice(bytes)
            .map_err(|_| AssetError("asset section alignment or size is invalid".into()))
    }

    fn byte_slice(&self, offset: u64, size: u32) -> Result<&'a [u8], AssetError> {
        let start = usize::try_from(offset)
            .map_err(|_| AssetError("section offset exceeds address space".into()))?;
        let end = start
            .checked_add(size as usize)
            .ok_or_else(|| AssetError("section range overflow".into()))?;
        self.bytes
            .get(start..end)
            .ok_or_else(|| AssetError("asset section is out of bounds".into()))
    }

    fn validate_references(&self) -> Result<(), AssetError> {
        let vertices = self.vertices()?;
        let indices = self.indices()?;
        let materials = self.materials()?;
        let lods = self.lods()?;
        let meshes = self.meshes()?;
        let cluster_vertices = self.cluster_vertices()?;
        let cluster_triangles = self.cluster_triangles()?;
        let prototypes = self.prototypes()?;
        let instances = self.instances()?;
        let textures = self.textures()?;
        let mips = self.mips()?;
        for material in materials {
            self.string(material.name)?;
            for texture in [
                material.base_color_texture,
                material.normal_texture,
                material.orm_texture,
            ] {
                if texture != NO_TEXTURE && texture as usize >= textures.len() {
                    return Err(AssetError("material texture index is out of bounds".into()));
                }
            }
        }
        for mesh in meshes {
            self.string(mesh.name)?;
            check_range(
                mesh.first_vertex,
                mesh.vertex_count,
                vertices.len(),
                "mesh vertices",
            )?;
            check_range(
                mesh.first_index,
                mesh.index_count,
                indices.len(),
                "mesh indices",
            )?;
            check_range(mesh.first_lod, mesh.lod_count, lods.len(), "mesh LODs")?;
            check_range(
                mesh.first_cluster,
                mesh.cluster_count,
                self.header.cluster_count as usize,
                "mesh clusters",
            )?;
            if mesh.material_id as usize >= materials.len() {
                return Err(AssetError("mesh material index is out of bounds".into()));
            }
            if mesh.prototype_id < NO_PROTOTYPE
                || (mesh.prototype_id >= 0 && mesh.prototype_id as usize >= prototypes.len())
            {
                return Err(AssetError("mesh prototype index is out of bounds".into()));
            }
            if indices[mesh.first_index as usize..(mesh.first_index + mesh.index_count) as usize]
                .iter()
                .any(|index| *index as usize >= vertices.len())
            {
                return Err(AssetError("mesh index references a missing vertex".into()));
            }
        }
        for lod in lods {
            check_range(
                lod.first_index,
                lod.index_count,
                indices.len(),
                "LOD indices",
            )?;
            if lod.mesh_id as usize >= meshes.len()
                || lod.index_count % 3 != 0
                || lod.triangle_count != lod.index_count / 3
            {
                return Err(AssetError("invalid LOD record".into()));
            }
            if indices
                [lod.first_index as usize..lod.first_index as usize + lod.index_count as usize]
                .iter()
                .any(|index| *index as usize >= vertices.len())
            {
                return Err(AssetError("LOD index references a missing vertex".into()));
            }
        }
        for cluster in self.clusters()? {
            check_range(
                cluster.first_vertex,
                cluster.vertex_count,
                cluster_vertices.len(),
                "cluster vertices",
            )?;
            check_range(
                cluster.first_triangle_byte,
                cluster
                    .triangle_count
                    .checked_mul(3)
                    .ok_or_else(|| AssetError("cluster triangle byte count overflow".into()))?,
                cluster_triangles.len(),
                "cluster triangles",
            )?;
            if cluster.mesh_id as usize >= meshes.len() || cluster.refined_group < -1 {
                return Err(AssetError("invalid cluster record".into()));
            }
            if cluster_vertices[cluster.first_vertex as usize
                ..(cluster.first_vertex + cluster.vertex_count) as usize]
                .iter()
                .any(|index| *index as usize >= vertices.len())
            {
                return Err(AssetError("cluster references a missing vertex".into()));
            }
            if cluster_triangles[cluster.first_triangle_byte as usize
                ..(cluster.first_triangle_byte + cluster.triangle_count * 3) as usize]
                .iter()
                .any(|index| *index as u32 >= cluster.vertex_count)
            {
                return Err(AssetError(
                    "cluster local triangle index is out of bounds".into(),
                ));
            }
        }
        for prototype in prototypes {
            self.string(prototype.name)?;
            check_range(
                prototype.first_mesh,
                prototype.mesh_count,
                meshes.len(),
                "prototype meshes",
            )?;
            check_range(
                prototype.first_instance,
                prototype.instance_count,
                instances.len(),
                "prototype instances",
            )?;
        }
        if instances
            .iter()
            .any(|instance| instance.prototype_id as usize >= prototypes.len())
        {
            return Err(AssetError(
                "instance prototype index is out of bounds".into(),
            ));
        }
        for texture in textures {
            self.string(texture.name)?;
            check_range(
                texture.first_mip,
                texture.mip_count,
                mips.len(),
                "texture mips",
            )?;
            let block_bytes = match texture.format {
                TEXTURE_BC4_R => 8u64,
                TEXTURE_BC7_RGBA | TEXTURE_BC5_RG | TEXTURE_BC7_ORM => 16u64,
                _ => return Err(AssetError("unknown texture format".into())),
            };
            if texture.width == 0
                || texture.height == 0
                || texture.mip_count
                    != u32::BITS - texture.width.max(texture.height).leading_zeros()
            {
                return Err(AssetError(
                    "invalid texture dimensions or incomplete mip chain".into(),
                ));
            }
            let (mut width, mut height) = (texture.width, texture.height);
            for mip in
                &mips[texture.first_mip as usize..(texture.first_mip + texture.mip_count) as usize]
            {
                let expected = u64::from(width)
                    .div_ceil(4)
                    .checked_mul(u64::from(height).div_ceil(4))
                    .and_then(|blocks| blocks.checked_mul(block_bytes));
                if mip.width != width
                    || mip.height != height
                    || expected != Some(u64::from(mip.data_bytes))
                {
                    return Err(AssetError(
                        "invalid compressed mip size or dimensions".into(),
                    ));
                }
                self.mip_bytes(mip)?;
                width = (width / 2).max(1);
                height = (height / 2).max(1);
            }
        }
        Ok(())
    }
}

fn check_range(start: u32, count: u32, length: usize, label: &str) -> Result<(), AssetError> {
    let end = (start as usize)
        .checked_add(count as usize)
        .ok_or_else(|| AssetError(format!("{label} range overflow")))?;
    if end > length {
        return Err(AssetError(format!("{label} range is out of bounds")));
    }
    Ok(())
}

/// Read-only mapping kept alive for the lifetime of its views.
pub struct MappedAsset {
    mapping: Mmap,
}

impl MappedAsset {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, AssetError> {
        let file = File::open(path.as_ref())
            .map_err(|error| AssetError(format!("could not open asset: {error}")))?;
        // The mapping is read-only; callers must not mutate or truncate a baked asset while mapped.
        let mapping = unsafe { MmapOptions::new().map(&file) }
            .map_err(|error| AssetError(format!("could not mmap asset: {error}")))?;
        Ok(Self { mapping })
    }

    pub fn view(&self) -> Result<AssetView<'_>, AssetError> {
        AssetView::from_bytes(&self.mapping)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_asset() -> AssetWriteData {
        AssetWriteData {
            input_hash: [7; 32],
            bounds_min: [0.0; 3],
            bounds_max: [1.0; 3],
            bounding_sphere: [0.5, 0.5, 0.5, 0.866],
            trunk_origin: [0.5, 0.5, 0.0],
            position_scale: [1.0 / 65535.0; 3],
            uv_min: [0.0; 2],
            uv_scale: [1.0 / 65535.0; 2],
            flags: 0,
            vertices: vec![PackedVertex::zeroed()],
            indices: vec![0, 0, 0],
            materials: vec![MaterialRecord {
                name: StringRef {
                    offset: 0,
                    length: 7,
                },
                base_color_factor: [1.0; 4],
                roughness_factor: 0.8,
                metallic_factor: 0.0,
                alpha_cutoff: 0.0,
                subsurface_weight: 0.0,
                base_color_texture: NO_TEXTURE,
                normal_texture: NO_TEXTURE,
                orm_texture: NO_TEXTURE,
                flags: 0,
            }],
            lods: vec![LodRecord {
                mesh_id: 0,
                first_index: 0,
                index_count: 3,
                triangle_count: 1,
                level: 0,
                geometric_error: 0.0,
            }],
            meshes: vec![MeshRecord {
                name: StringRef {
                    offset: 7,
                    length: 4,
                },
                first_vertex: 0,
                vertex_count: 1,
                first_index: 0,
                index_count: 3,
                material_id: 0,
                prototype_id: NO_PROTOTYPE,
                first_lod: 0,
                lod_count: 1,
                first_cluster: 0,
                cluster_count: 0,
                position_min: [0.0; 3],
                position_scale: [1.0; 3],
                uv_min: [0.0; 2],
                uv_scale: [1.0; 2],
            }],
            clusters: vec![],
            cluster_vertices: vec![],
            cluster_triangles: vec![],
            prototypes: vec![],
            instances: vec![],
            textures: vec![],
            string_bytes: b"defaultmesh".to_vec(),
        }
    }

    #[test]
    fn file_round_trip_is_aligned_and_mappable() {
        let bytes = encode_asset(&empty_asset()).expect("encode");
        let view = AssetView::from_bytes(&bytes).expect("view");
        assert_eq!(view.header().input_hash, [7; 32]);
        assert_eq!(view.vertices().expect("vertices").len(), 1);
        assert_eq!(
            view.string(view.materials().expect("materials")[0].name)
                .expect("name"),
            "default"
        );
        assert_eq!(size_of::<PackedVertex>(), 20);
        assert_eq!(view.header().vertex_offset % 16, 0);
        assert_eq!(view.header().index_offset % 16, 0);
    }

    #[test]
    fn rejects_bad_magic_and_out_of_bounds_sections() {
        let mut bytes = encode_asset(&empty_asset()).expect("encode");
        bytes[0] = 0;
        assert!(AssetView::from_bytes(&bytes).is_err());
        let mut bytes = encode_asset(&empty_asset()).expect("encode");
        let mut header =
            bytemuck::pod_read_unaligned::<AssetHeader>(&bytes[..size_of::<AssetHeader>()]);
        header.vertex_offset = u64::MAX;
        bytes[..size_of::<AssetHeader>()].copy_from_slice(bytemuck::bytes_of(&header));
        assert!(AssetView::from_bytes(&bytes).is_err());
    }

    #[test]
    fn rejects_hostile_counts_offsets_and_truncated_files() {
        let original = encode_asset(&empty_asset()).expect("encode");
        let base =
            bytemuck::pod_read_unaligned::<AssetHeader>(&original[..size_of::<AssetHeader>()]);
        // Every count/offset pair, including empty tables, is checked before
        // exposing a view. No vector is allocated from these untrusted counts.
        let fields = [
            (
                std::mem::offset_of!(AssetHeader, vertex_count),
                std::mem::offset_of!(AssetHeader, vertex_offset),
            ),
            (
                std::mem::offset_of!(AssetHeader, index_count),
                std::mem::offset_of!(AssetHeader, index_offset),
            ),
            (
                std::mem::offset_of!(AssetHeader, material_count),
                std::mem::offset_of!(AssetHeader, material_offset),
            ),
            (
                std::mem::offset_of!(AssetHeader, lod_count),
                std::mem::offset_of!(AssetHeader, lod_offset),
            ),
            (
                std::mem::offset_of!(AssetHeader, mesh_count),
                std::mem::offset_of!(AssetHeader, mesh_offset),
            ),
            (
                std::mem::offset_of!(AssetHeader, cluster_count),
                std::mem::offset_of!(AssetHeader, cluster_offset),
            ),
            (
                std::mem::offset_of!(AssetHeader, cluster_vertex_count),
                std::mem::offset_of!(AssetHeader, cluster_vertex_offset),
            ),
            (
                std::mem::offset_of!(AssetHeader, cluster_triangle_byte_count),
                std::mem::offset_of!(AssetHeader, cluster_triangle_offset),
            ),
            (
                std::mem::offset_of!(AssetHeader, prototype_count),
                std::mem::offset_of!(AssetHeader, prototype_offset),
            ),
            (
                std::mem::offset_of!(AssetHeader, instance_count),
                std::mem::offset_of!(AssetHeader, instance_offset),
            ),
            (
                std::mem::offset_of!(AssetHeader, texture_count),
                std::mem::offset_of!(AssetHeader, texture_offset),
            ),
            (
                std::mem::offset_of!(AssetHeader, mip_count),
                std::mem::offset_of!(AssetHeader, mip_offset),
            ),
            (
                std::mem::offset_of!(AssetHeader, string_byte_count),
                std::mem::offset_of!(AssetHeader, string_offset),
            ),
        ];
        for (count, offset) in fields {
            for bad_offset in [0, base.file_bytes + 16, u64::MAX] {
                let mut bytes = original.clone();
                bytes[offset..offset + 8].copy_from_slice(&bad_offset.to_le_bytes());
                assert!(
                    AssetView::from_bytes(&bytes).is_err(),
                    "offset field {offset}"
                );
            }
            let mut bytes = original.clone();
            bytes[count..count + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            assert!(
                AssetView::from_bytes(&bytes).is_err(),
                "count field {count}"
            );
        }
        for length in 0..original.len() {
            assert!(AssetView::from_bytes(&original[..length]).is_err());
        }
    }

    #[test]
    fn v2_geometry_round_trip_selection_and_v1_compatibility() {
        let data = empty_asset();
        let lod = GeometryLod {
            source_lod: NO_SOURCE_LOD,
            vertex_count: 3,
            index_count: 3,
            geometric_error: 0.5,
            coverage_scale: 1.0,
            ..GeometryLod::zeroed()
        };
        let geometry = GeometryWriteData {
            vertices: vec![
                GeometryVertex {
                    packed: PackedVertex::zeroed(),
                    material_id: 0
                };
                3
            ],
            indices: vec![0, 1, 2],
            lods: vec![
                lod,
                GeometryLod {
                    source_lod: 0,
                    ..lod
                },
            ],
            whole_lod_count: 1,
            switch_error: 0.5,
        };
        let bytes = encode_asset_with_geometry(&data, &geometry).unwrap();
        let view = AssetView::from_bytes(&bytes).unwrap();
        assert_eq!(size_of::<AssetHeader>(), 312);
        assert_eq!(size_of::<GeometryFooter>(), 64);
        assert_eq!(size_of::<GeometryLod>(), 88);
        assert_eq!(size_of::<GeometryVertex>(), 24);
        assert_eq!(view.whole_tree_lods().unwrap().len(), 1);
        assert!(view.corrected_lod(0).unwrap().is_some());
        assert!(matches!(
            view.select_tree_geometry(0.49).unwrap(),
            TreeGeometry::PrototypeHierarchy
        ));
        assert!(matches!(
            view.select_tree_geometry(0.5).unwrap(),
            TreeGeometry::WholeTree(_)
        ));
        assert!(view.select_tree_geometry(f32::NAN).is_err());
        let mut legacy = encode_asset(&data).unwrap();
        legacy.truncate(legacy.len() - 64);
        let mut header = bytemuck::pod_read_unaligned::<AssetHeader>(&legacy[..312]);
        header.version = 1;
        header.file_bytes = legacy.len() as u64;
        legacy[..312].copy_from_slice(bytemuck::bytes_of(&header));
        let view = AssetView::from_bytes(&legacy).unwrap();
        assert!(view.whole_tree_lods().unwrap().is_empty());
        assert_eq!(view.vertices().unwrap().len(), 1);
    }

    #[test]
    fn v2_rejects_hostile_footer_tables() {
        let bytes = encode_asset(&empty_asset()).unwrap();
        let tail = bytes.len() - 64;
        for field in [
            std::mem::offset_of!(GeometryFooter, lod_count),
            std::mem::offset_of!(GeometryFooter, vertex_count),
            std::mem::offset_of!(GeometryFooter, index_count),
            std::mem::offset_of!(GeometryFooter, whole_lod_count),
        ] {
            let mut bad = bytes.clone();
            bad[tail + field..tail + field + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            assert!(AssetView::from_bytes(&bad).is_err());
        }
        for field in [
            std::mem::offset_of!(GeometryFooter, lod_offset),
            std::mem::offset_of!(GeometryFooter, vertex_offset),
            std::mem::offset_of!(GeometryFooter, index_offset),
        ] {
            for value in [0, u64::MAX] {
                let mut bad = bytes.clone();
                bad[tail + field..tail + field + 8].copy_from_slice(&value.to_le_bytes());
                assert!(AssetView::from_bytes(&bad).is_err());
            }
        }
    }

    #[test]
    fn mapped_texture_round_trip_rejects_bad_mip_ranges() {
        let mut asset = empty_asset();
        asset.textures.push(EncodedTexture {
            name: StringRef {
                offset: 0,
                length: 7,
            },
            format: TEXTURE_BC7_RGBA,
            width: 1,
            height: 1,
            flags: 0,
            mips: vec![EncodedMip {
                width: 1,
                height: 1,
                bytes: vec![0; 16],
            }],
        });
        let original = encode_asset(&asset).expect("encode");
        let path =
            std::env::temp_dir().join(format!("forest-asset-test-{}.fasset", std::process::id()));
        std::fs::write(&path, &original).expect("write fixture");
        {
            let mapping = MappedAsset::open(&path).expect("mmap");
            let view = mapping.view().expect("validate");
            assert_eq!(view.mip_bytes(&view.mips().unwrap()[0]).unwrap(), &[0; 16]);
        }
        std::fs::remove_file(path).expect("remove fixture");
        let view = AssetView::from_bytes(&original).unwrap();
        let offset = view.header().mip_offset as usize;
        for (data_offset, data_bytes) in [
            (0, 16),
            (u64::MAX, 16),
            (view.header().texture_data_offset, u32::MAX),
        ] {
            let mut bytes = original.clone();
            let mip = TextureMipRecord {
                width: 1,
                height: 1,
                data_offset,
                data_bytes,
                reserved: 0,
            };
            bytes[offset..offset + size_of::<TextureMipRecord>()]
                .copy_from_slice(bytemuck::bytes_of(&mip));
            assert!(AssetView::from_bytes(&bytes).is_err());
        }
    }
}
