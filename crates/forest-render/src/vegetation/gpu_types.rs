//! 植被 GPU 佈局，與 `shaders/veg_*.wgsl` 逐欄位對齊（`tests` 用 naga 比對）。

use bytemuck::{Pod, Zeroable};

pub const INVALID: u32 = u32::MAX;
pub const MAX_VEG_LODS: usize = 8;
pub const DRAW_KINDS: usize = 6;
pub const CLOD_CLUSTER_VERTS: u32 = 124 * 3;
pub const MAX_CLOD_WORK_CHUNKS: u32 = 65_536;
pub const MAX_VISIBLE_CLUSTERS: u32 = 262_144;

/// M4 runtime CLOD meshlet record (80 bytes), pre-resolving `meshopt` group error/sphere metrics.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ClodClusterGpu {
    pub parent_sphere: [f32; 4],
    pub refined_sphere: [f32; 4],
    pub cull_sphere: [f32; 4],
    pub normal_cone: [f32; 4],
    pub parent_error: f32,
    pub own_error: f32,
    pub first_vertex: u32,
    /// Bits 0..24: first triangle index (byte offset = first_tri * 3); bits 24..32: triangle count (1..=124).
    pub tri_offset_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ClodWorkChunkGpu {
    pub instance_id: u32,
    pub cluster_start: u32,
    pub cluster_end: u32,
    pub xfade_mode: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct VegInstanceGpu {
    pub position: [f32; 3],
    pub scale: f32,
    pub yaw: f32,
    pub asset: u32,
    /// RGB8, detail category bits 24..26, host bits 27..28, riparian stone bit 29.
    pub tint: u32,
    pub rank: f32,
    /// Octahedral snorm16x2, matching vertex normals.
    pub terrain_normal: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable, Default)]
pub struct VegAssetGpu {
    pub sphere: [f32; 4],
    pub lod_error: [f32; MAX_VEG_LODS],
    pub lod_count: u32,
    pub layer: u32,
    pub bucket_base: u32,
    pub flags: u32,
    pub height: f32,
    pub crown_radius: f32,
    pub voxel_bucket: u32,
    pub terrain_kind: f32,
    /// T47 crown centre as a fraction of `height` (leaf-mass mean from the
    /// voxel volume; 0 = default 0.55). Shared by the leaf and voxel crown
    /// lighting so both LODs place the crown ellipsoid alike.
    pub crown_center: f32,
    pub clod_first: u32,
    pub clod_count: u32,
    pub clod_bound_radius: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable, Default, PartialEq)]
pub struct BucketGpu {
    pub opaque_first: u32,
    pub opaque_count: u32,
    pub masked_first: u32,
    pub masked_count: u32,
    pub first_part: u32,
    pub part_count: u32,
    pub draw_kind: u32,
    pub _pad: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct DrawInfoGpu {
    pub visible_first: u32,
    pub inner_first: u32,
    pub inner_count: u32,
    pub bucket: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct CullViewGpu {
    pub view_proj: [[f32; 4]; 4],
    pub planes: [[f32; 4]; 6],
    pub camera: [f32; 4],
    pub lod: [f32; 4],
    pub fade: [f32; 4],
    pub pass_index: u32,
    pub mode: u32,
    pub layer_mask: u32,
    pub instance_count: u32,
    pub hiz_size: [f32; 2],
    pub hiz_mips: u32,
    pub bucket_count: u32,
    pub command_capacity: u32,
    pub voxel_origin: f32,
    pub voxel_step: f32,
    pub shadow_understory_distance: f32,
    pub work: [u32; 4],
    pub region: [u32; 4],
    pub geometry_fade: [f32; 2],
    pub relief: [f32; 2],
    pub density: [f32; 4],
    /// x: understorey volume pixel-threshold scale, y: farthest volume (m).
    pub understory_voxel: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct DrawArgsGpu {
    pub index_count: u32,
    pub instance_count: u32,
    pub first_index: u32,
    pub base_vertex: i32,
    pub first_instance: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct DrawPassGpu {
    pub fade: [f32; 4],
    pub wind: [f32; 4],
    pub command_base: [u32; 4],
    pub shadow_fade: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SpeciesGpu {
    pub asset: u32,
    pub layer: u32,
    pub weight: f32,
    pub clump_scale: f32,
    pub moist_lo: f32,
    pub moist_hi: f32,
    pub shade: f32,
    pub slope_max: f32,
    /// Equivalent-elevation range in metres (manifest `elevation`).
    pub elev_lo: f32,
    pub elev_hi: f32,
    pub scale_min: f32,
    pub scale_max: f32,
    pub height: f32,
    /// 0 vegetation, 1 fallen wood, 2 moss rock, 3 fern that also grows as a trunk epiphyte.
    pub floor_detail: u32,
    /// Fade width outside the elevation range, metres.
    pub elev_fade: f32,
    /// 1 = 1.8–8 m woody mid layer, thinned beside the trail.
    pub mid_layer: f32,
    /// Crown brightness multiplier: 1 broadleaf, `CONIFER_TINT` conifer.
    pub leaf_tint: f32,
    /// 0 forest; 1 cobble groups; 2 boulders; 3..6 bank plant roles.
    pub bank_class: u32,
    /// T47 conifer species hue around `CONIFER_RGB` (packed RGB8, 100 = 1.0; 0 none).
    pub leaf_hue: u32,
    /// T52 suitability multiplier at the centre of an open grass slope (ADR 0011).
    pub grassland: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable, Default)]
pub struct LayerInfoGpu {
    pub first_species: u32,
    pub species_count: u32,
    pub cells: u32,
    pub capacity: u32,
    pub slot_base: u32,
    pub target_density: f32,
    pub sink: f32,
    pub _pad: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ScatterParamsGpu {
    pub layers: [LayerInfoGpu; 3],
    pub tile_size: f32,
    pub extent: f32,
    pub m_per_texel: f32,
    pub texels: f32,
    pub height_min: f32,
    pub height_max: f32,
    pub seed: u32,
    pub request_count: u32,
    pub trail: [f32; 4],
    /// x = elevation above sea level of terrain z = 0 (metres).
    pub zone: [f32; 4],
    pub(crate) micro: crate::micro_relief::MicroReliefGpu,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable, PartialEq, Eq)]
pub struct TileRequestGpu {
    pub tile_x: i32,
    pub tile_y: i32,
    pub slot: u32,
    pub layer: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shaders::wgsl_struct_layout;
    use crate::vegetation::library::{VegMaterialGpu, VegVertex};

    fn check<T>(src: &str, name: &str, rust_offsets: &[usize]) {
        let (size, members) = wgsl_struct_layout(src, name);
        assert_eq!(size as usize, size_of::<T>(), "{name} 大小");
        let wgsl: Vec<u32> = members.iter().map(|m| m.1).collect();
        // WGSL 可能把 Rust 陣列拆成多個欄位：只比對 Rust 欄位起點都存在於 WGSL offset 中。
        for o in rust_offsets {
            assert!(
                wgsl.contains(&(*o as u32)),
                "{name}: Rust offset {o} 不在 WGSL {wgsl:?}"
            );
        }
    }

    #[test]
    fn layouts_match_wgsl() {
        use std::mem::offset_of;
        let common = [crate::shaders::COMMON_TYPES, crate::shaders::VEG_COMMON].concat();
        check::<VegVertex>(
            &common,
            "VegVertex",
            &[
                offset_of!(VegVertex, position),
                offset_of!(VegVertex, normal),
                offset_of!(VegVertex, tangent),
                offset_of!(VegVertex, uv),
                offset_of!(VegVertex, misc),
            ],
        );
        check::<VegInstanceGpu>(
            &common,
            "VegInstance",
            &[
                offset_of!(VegInstanceGpu, scale),
                offset_of!(VegInstanceGpu, yaw),
                offset_of!(VegInstanceGpu, asset),
                offset_of!(VegInstanceGpu, tint),
                offset_of!(VegInstanceGpu, rank),
                offset_of!(VegInstanceGpu, terrain_normal),
            ],
        );
        check::<VegMaterialGpu>(
            &common,
            "VegMaterial",
            &[
                offset_of!(VegMaterialGpu, base_tex),
                offset_of!(VegMaterialGpu, flags),
                offset_of!(VegMaterialGpu, alpha_cutoff),
                offset_of!(VegMaterialGpu, subsurface),
            ],
        );
        check::<VegAssetGpu>(
            &common,
            "VegAsset",
            &[
                offset_of!(VegAssetGpu, lod_error),
                offset_of!(VegAssetGpu, lod_count),
                offset_of!(VegAssetGpu, bucket_base),
                offset_of!(VegAssetGpu, height),
                offset_of!(VegAssetGpu, crown_radius),
                offset_of!(VegAssetGpu, terrain_kind),
                offset_of!(VegAssetGpu, crown_center),
                offset_of!(VegAssetGpu, clod_first),
                offset_of!(VegAssetGpu, clod_count),
                offset_of!(VegAssetGpu, clod_bound_radius),
            ],
        );
        check::<ClodClusterGpu>(
            &common,
            "ClodCluster",
            &[
                offset_of!(ClodClusterGpu, parent_sphere),
                offset_of!(ClodClusterGpu, refined_sphere),
                offset_of!(ClodClusterGpu, cull_sphere),
                offset_of!(ClodClusterGpu, normal_cone),
                offset_of!(ClodClusterGpu, parent_error),
                offset_of!(ClodClusterGpu, own_error),
                offset_of!(ClodClusterGpu, first_vertex),
                offset_of!(ClodClusterGpu, tri_offset_count),
            ],
        );
        check::<ClodWorkChunkGpu>(
            &common,
            "ClodWorkChunk",
            &[
                offset_of!(ClodWorkChunkGpu, instance_id),
                offset_of!(ClodWorkChunkGpu, cluster_start),
                offset_of!(ClodWorkChunkGpu, cluster_end),
                offset_of!(ClodWorkChunkGpu, xfade_mode),
            ],
        );
        check::<BucketGpu>(&common, "Bucket", &[offset_of!(BucketGpu, masked_count)]);
        check::<super::super::library::PartDraw>(
            &common,
            "PartDraw",
            &[offset_of!(super::super::library::PartDraw, inner_count)],
        );
        check::<super::super::library::InnerTransform>(
            &common,
            "InnerTransform",
            &[offset_of!(super::super::library::InnerTransform, normal)],
        );
        check::<DrawInfoGpu>(
            &common,
            "DrawInfo",
            &[
                offset_of!(DrawInfoGpu, inner_count),
                offset_of!(DrawInfoGpu, bucket),
            ],
        );
        check::<CullViewGpu>(
            &common,
            "CullView",
            &[
                offset_of!(CullViewGpu, planes),
                offset_of!(CullViewGpu, camera),
                offset_of!(CullViewGpu, lod),
                offset_of!(CullViewGpu, fade),
                offset_of!(CullViewGpu, pass_index),
                offset_of!(CullViewGpu, instance_count),
                offset_of!(CullViewGpu, hiz_size),
                offset_of!(CullViewGpu, hiz_mips),
                offset_of!(CullViewGpu, bucket_count),
                offset_of!(CullViewGpu, geometry_fade),
                offset_of!(CullViewGpu, relief),
                offset_of!(CullViewGpu, density),
                offset_of!(CullViewGpu, understory_voxel),
            ],
        );
        let cull = crate::shaders::veg_cull();
        check::<DrawArgsGpu>(
            &cull,
            "DrawArgs",
            &[offset_of!(DrawArgsGpu, first_instance)],
        );
        let scatter = crate::shaders::veg_scatter();
        check::<SpeciesGpu>(
            &scatter,
            "Species",
            &[
                offset_of!(SpeciesGpu, weight),
                offset_of!(SpeciesGpu, shade),
                offset_of!(SpeciesGpu, scale_max),
                offset_of!(SpeciesGpu, height),
                offset_of!(SpeciesGpu, floor_detail),
                offset_of!(SpeciesGpu, elev_lo),
                offset_of!(SpeciesGpu, elev_fade),
                offset_of!(SpeciesGpu, mid_layer),
                offset_of!(SpeciesGpu, leaf_tint),
                offset_of!(SpeciesGpu, bank_class),
                offset_of!(SpeciesGpu, leaf_hue),
                offset_of!(SpeciesGpu, grassland),
            ],
        );
        check::<LayerInfoGpu>(
            &scatter,
            "LayerInfo",
            &[
                offset_of!(LayerInfoGpu, slot_base),
                offset_of!(LayerInfoGpu, sink),
            ],
        );
        check::<ScatterParamsGpu>(
            &scatter,
            "ScatterParams",
            &[
                offset_of!(ScatterParamsGpu, tile_size),
                offset_of!(ScatterParamsGpu, height_max),
                offset_of!(ScatterParamsGpu, request_count),
                offset_of!(ScatterParamsGpu, trail),
                offset_of!(ScatterParamsGpu, zone),
                offset_of!(ScatterParamsGpu, micro),
            ],
        );
        check::<TileRequestGpu>(
            &scatter,
            "TileRequest",
            &[offset_of!(TileRequestGpu, layer)],
        );
        let draw = crate::shaders::veg_draw(4);
        check::<DrawPassGpu>(&draw, "DrawPass", &[offset_of!(DrawPassGpu, wind)]);
    }
}
