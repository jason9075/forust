//! V2 keeps internal instances on GPU and uses independent coverage geometry.
use super::super::gpu_types::ClodClusterGpu;
use super::*;
use forest_asset::{AssetView, GeometryLod, MATERIAL_DOUBLE_SIDED, PackedVertex};
use std::collections::HashMap;

pub const PART_CLOD_SHADOW_ONLY: u32 = 2;

pub(super) fn clod_enabled(a: &AssetView<'_>) -> bool {
    a.header().cluster_count > 0 && std::env::var_os("FOREST_NO_CLOD").is_none()
}

pub(super) fn is_clod_eligible(mesh: &forest_asset::MeshRecord, mat_flags: u32) -> bool {
    mesh.prototype_id < 0
        && mesh.cluster_count > 0
        && (mat_flags & (MATERIAL_LEAF | MATERIAL_ALPHA_TEST)) == 0
}

pub(super) fn extract_mesh_clod(
    a: &AssetView<'_>,
    mesh: &forest_asset::MeshRecord,
    mat_flags: u32,
    mut map_vertex: impl FnMut(u32) -> u32,
    out_clusters: &mut Vec<ClodClusterGpu>,
    out_clod_verts: &mut Vec<u32>,
    out_clod_tris: &mut Vec<u8>,
) -> Result<()> {
    let clusters = &a.clusters()?
        [mesh.first_cluster as usize..(mesh.first_cluster + mesh.cluster_count) as usize];
    let cverts = a.cluster_vertices()?;
    let ctris = a.cluster_triangles()?;
    let mut group_metrics: HashMap<u32, ([f32; 4], f32)> = HashMap::new();
    for c in clusters {
        group_metrics
            .entry(c.group_id)
            .or_insert((c.parent_sphere, c.parent_error));
    }
    let double_sided = (mat_flags & MATERIAL_DOUBLE_SIDED) != 0;
    for c in clusters {
        if c.triangle_count == 0 {
            continue;
        }
        debug_assert_eq!(out_clod_tris.len() % 3, 0);
        let first_tri = (out_clod_tris.len() / 3) as u32;
        let tri_bytes = (c.triangle_count * 3) as usize;
        out_clod_tris.extend_from_slice(
            &ctris[c.first_triangle_byte as usize..c.first_triangle_byte as usize + tri_bytes],
        );
        let first_cv = out_clod_verts.len() as u32;
        for &src_vid in &cverts[c.first_vertex as usize..(c.first_vertex + c.vertex_count) as usize]
        {
            out_clod_verts.push(map_vertex(src_vid));
        }
        let (refined_sphere, own_error) = if c.refined_group < 0 {
            ([0.0; 4], -1.0)
        } else {
            group_metrics
                .get(&(c.refined_group as u32))
                .copied()
                .unwrap_or((c.bounding_sphere, c.own_error))
        };
        let in_buttress = c.bounding_sphere[2] - c.bounding_sphere[3] < 1.6;
        let mut cone = c.normal_cone;
        if double_sided || in_buttress {
            cone[3] = 2.0;
        }
        out_clusters.push(ClodClusterGpu {
            parent_sphere: c.parent_sphere,
            refined_sphere,
            cull_sphere: c.bounding_sphere,
            normal_cone: cone,
            parent_error: c.parent_error,
            own_error,
            first_vertex: first_cv,
            tri_offset_count: (first_tri & 0x00ff_ffff) | (c.triangle_count.min(255) << 24),
        });
    }
    Ok(())
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct InnerTransform {
    pub transform: [[f32; 4]; 4],
    pub normal: [[f32; 4]; 3],
}
impl InnerTransform {
    pub fn identity() -> Self {
        Self::new(Mat4::IDENTITY)
    }
    fn new(t: Mat4) -> Self {
        let n = t.inverse().transpose();
        Self {
            transform: t.to_cols_array_2d(),
            normal: [
                n.x_axis.to_array(),
                n.y_axis.to_array(),
                n.z_axis.to_array(),
            ],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct PartDraw {
    pub first_index: u32,
    pub index_count: u32,
    pub inner_first: u32,
    pub inner_count: u32,
    pub masked: u32,
}

fn near_levels(a: &AssetView<'_>) -> Result<Vec<usize>> {
    let levels = a.meshes()?.iter().map(|m| m.lod_count).max().unwrap_or(1) as usize;
    // Retain two coarse prototype levels plus a leaf-only fine level. Bark
    // keeps its coarse geometry; fine foliage is selected only inside the crown.
    Ok(std::iter::once(usize::MAX)
        .chain(levels.saturating_sub(2)..levels)
        .collect())
}

pub(super) fn plan(id: &str, path: &Path, a: &AssetView<'_>) -> Result<AssetPlan> {
    let whole = a.whole_tree_lods()?;
    let h = a.header();
    let geometry_vertices = a.geometry_footer().map_or(0, |f| f.vertex_count as u64);
    let stored_vertices = h.vertex_count as u64 + geometry_vertices;
    let stored_indices =
        h.index_count as u64 + a.geometry_footer().map_or(0, |f| f.index_count as u64);
    // Conservative: clamped short chains may repeat an index range per level.
    let clod_bytes = (h.cluster_count as u64) * size_of::<ClodClusterGpu>() as u64
        + (h.cluster_vertex_count as u64) * 4
        + (h.cluster_triangle_byte_count as u64);
    let bytes = stored_vertices * size_of::<VegVertex>() as u64
        + stored_indices * 4 * 8
        + (h.instance_count as u64 + 1) * size_of::<InnerTransform>() as u64
        + clod_bytes
        + 65536;
    let meshes = a.meshes()?;
    let lods = a.lods()?;
    let selected = if whole.is_empty() {
        (0..meshes.iter().map(|m| m.lod_count).max().unwrap_or(1) as usize).collect()
    } else {
        near_levels(a)?
    };
    let mut tris = Vec::new();
    for level in selected {
        let mut total = 0u64;
        for mesh in meshes {
            let chosen = if level == usize::MAX {
                if a.materials()?[mesh.material_id as usize].flags & MATERIAL_LEAF != 0 {
                    0
                } else {
                    near_levels(a)?[1].min(mesh.lod_count as usize - 1)
                }
            } else {
                level.min(mesh.lod_count as usize - 1)
            };
            let l = &lods[mesh.first_lod as usize + chosen];
            let n = if let Some(g) = a.corrected_lod(mesh.first_lod + chosen as u32)? {
                g.index_count / 3
            } else {
                l.triangle_count
            };
            let copies = if mesh.prototype_id < 0 {
                1
            } else {
                a.prototypes()?[mesh.prototype_id as usize].instance_count
            };
            total += n as u64 * copies as u64;
        }
        tris.push(total);
    }
    tris.extend(whole.iter().map(|l| l.index_count as u64 / 3));
    let rejected = if bytes > MAX_LIBRARY_CPU_BYTES {
        Some(format!("v2 stored geometry needs {} MiB", bytes >> 20))
    } else {
        None
    };
    Ok(AssetPlan {
        id: id.into(),
        path: path.into(),
        flat_vertices: stored_vertices,
        lod_triangles: tris,
        rejected,
        stored_bytes: Some(bytes),
        clod_bytes,
    })
}

fn unpack(
    v: PackedVertex,
    pmin: [f32; 3],
    ps: [f32; 3],
    uvmin: [f32; 2],
    uvs: [f32; 2],
    material: u32,
) -> VegVertex {
    VegVertex {
        position: std::array::from_fn(|a| pmin[a] + f32::from(v.position[a]) * ps[a]),
        normal: (v.normal_oct[0] as u16 as u32) | ((v.normal_oct[1] as u16 as u32) << 16),
        tangent: (v.tangent_oct[0] as u16 as u32) | ((v.tangent_oct[1] as u16 as u32) << 16),
        uv: [
            uvmin[0] + f32::from(v.uv[0]) * uvs[0],
            1.0 - (uvmin[1] + f32::from(v.uv[1]) * uvs[1]),
        ],
        misc: material
            | if v.wind_radial & 128 != 0 {
                MISC_TANGENT_NEG
            } else {
                0
            }
            | (u32::from(v.wind_radial & 127) << 16)
            | (u32::from(v.wind_height) << 24),
    }
}

pub(super) fn append_geometry(
    a: &AssetView<'_>,
    g: &GeometryLod,
    material_base: u32,
    vertices: &mut Vec<VegVertex>,
    indices: &mut Vec<u32>,
) -> Result<()> {
    let first = vertices.len() as u32;
    for v in
        &a.geometry_vertices()?[g.first_vertex as usize..(g.first_vertex + g.vertex_count) as usize]
    {
        vertices.push(unpack(
            v.packed,
            g.position_min,
            g.position_scale,
            g.uv_min,
            g.uv_scale,
            material_base + v.material_id,
        ));
    }
    indices.extend(
        a.geometry_indices()?[g.first_index as usize..(g.first_index + g.index_count) as usize]
            .iter()
            .map(|i| first + *i - g.first_vertex),
    );
    Ok(())
}

pub(super) fn flatten(
    a: &AssetView<'_>,
    material_base: u32,
    materials: Vec<VegMaterialGpu>,
) -> Result<Flattened> {
    let mut vertices = Vec::new();
    let mut lods = Vec::new();
    let mut parts = Vec::new();
    let mut transforms = vec![InnerTransform::identity()];
    transforms.extend(
        a.instances()?
            .iter()
            .map(|i| InnerTransform::new(Mat4::from_cols_array(&i.transform))),
    );
    let meshes = a.meshes()?;
    let source_lods = a.lods()?;
    let source_indices = a.indices()?;
    let source_vertices = a.vertices()?;
    let levels = near_levels(a)?;
    // Remap only vertices referenced by these prototype LODs, once per mesh.
    let mut remaps: Vec<HashMap<u32, u32>> = (0..meshes.len()).map(|_| HashMap::new()).collect();
    let use_clod = clod_enabled(a);
    let mut clod_clusters = Vec::new();
    let mut clod_vertices = Vec::new();
    let mut clod_triangles = Vec::new();
    if use_clod {
        for (mi, mesh) in meshes.iter().enumerate() {
            let mat_flags = materials[mesh.material_id as usize].flags;
            if is_clod_eligible(mesh, mat_flags) {
                extract_mesh_clod(
                    a,
                    mesh,
                    mat_flags,
                    |id| {
                        *remaps[mi].entry(id).or_insert_with(|| {
                            let next = vertices.len() as u32;
                            vertices.push(unpack(
                                source_vertices[id as usize],
                                mesh.position_min,
                                mesh.position_scale,
                                mesh.uv_min,
                                mesh.uv_scale,
                                material_base + mesh.material_id,
                            ));
                            next
                        })
                    },
                    &mut clod_clusters,
                    &mut clod_vertices,
                    &mut clod_triangles,
                )?;
            }
        }
        clod_clusters.sort_by(|a, b| b.parent_error.total_cmp(&a.parent_error));
    }
    for level in &levels {
        let mut indices = Vec::new();
        let mut draws = Vec::new();
        let mut error = 0.0f32;
        for (mi, mesh) in meshes.iter().enumerate() {
            let chosen = if *level == usize::MAX {
                if materials[mesh.material_id as usize].flags & MATERIAL_LEAF != 0 {
                    0
                } else {
                    levels[1].min(mesh.lod_count as usize - 1)
                }
            } else {
                (*level).min(mesh.lod_count as usize - 1)
            };
            let source = &source_lods[mesh.first_lod as usize + chosen];
            let (inner_first, inner_count) = if mesh.prototype_id < 0 {
                (0, 1)
            } else {
                let p = &a.prototypes()?[mesh.prototype_id as usize];
                (p.first_instance + 1, p.instance_count)
            };
            if inner_count == 0 {
                continue;
            }
            let first_index = indices.len() as u32;
            // Coverage-corrected / spray-card overrides replace this prototype
            // level (asset contract: select with the effective record).
            let corrected = a.corrected_lod(mesh.first_lod + chosen as u32)?;
            if let Some(g) = corrected {
                append_geometry(a, g, material_base, &mut vertices, &mut indices)?;
            }
            let range = if corrected.is_some() {
                0..0
            } else {
                source.first_index as usize..(source.first_index + source.index_count) as usize
            };
            for id in &source_indices[range] {
                let next = *remaps[mi].entry(*id).or_insert_with(|| {
                    let next = vertices.len() as u32;
                    vertices.push(unpack(
                        source_vertices[*id as usize],
                        mesh.position_min,
                        mesh.position_scale,
                        mesh.uv_min,
                        mesh.uv_scale,
                        material_base + mesh.material_id,
                    ));
                    next
                });
                indices.push(next);
            }
            let mat_flags = materials[mesh.material_id as usize].flags;
            let masked_kind = if use_clod && is_clod_eligible(mesh, mat_flags) {
                PART_CLOD_SHADOW_ONLY
            } else {
                u32::from(mat_flags & MATERIAL_ALPHA_TEST != 0)
            };
            draws.push(PartDraw {
                first_index,
                index_count: indices.len() as u32 - first_index,
                inner_first,
                inner_count,
                masked: masked_kind,
            });
            let scale = a.instances()?[inner_first.saturating_sub(1) as usize
                ..if mesh.prototype_id < 0 {
                    0
                } else {
                    (inner_first + inner_count - 1) as usize
                }]
                .iter()
                .map(|i| {
                    Mat4::from_cols_array(&i.transform)
                        .x_axis
                        .truncate()
                        .length()
                        .max(
                            Mat4::from_cols_array(&i.transform)
                                .y_axis
                                .truncate()
                                .length(),
                        )
                        .max(
                            Mat4::from_cols_array(&i.transform)
                                .z_axis
                                .truncate()
                                .length(),
                        )
                })
                .fold(1.0, f32::max);
            let effective = corrected.map_or(source.geometric_error, |g| g.geometric_error);
            error = error.max(effective * scale);
        }
        lods.push((indices, Vec::new(), error));
        parts.push(draws);
    }
    for g in a.whole_tree_lods()? {
        let mut indices = Vec::new();
        append_geometry(a, g, material_base, &mut vertices, &mut indices)?;
        lods.push((Vec::new(), indices, g.geometric_error));
        parts.push(Vec::new());
    }
    let h = a.header();
    Ok(Flattened {
        vertices,
        lods,
        materials,
        header_bounds: (
            Vec3::from(h.bounds_min),
            Vec3::from(h.bounds_max),
            h.bounding_sphere,
        ),
        inner_transforms: transforms,
        parts,
        near_lods: levels.len() as u32,
        clod_clusters,
        clod_vertices,
        clod_triangles,
        clod_replaces_v1_opaque: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use forest_asset::*;

    #[test]
    fn prototypes_are_stored_once_and_whole_tree_draws_read_no_internal_instances() {
        let material = MaterialRecord {
            base_color_factor: [0.2, 0.4, 0.1, 1.0],
            base_color_texture: NO_TEXTURE,
            normal_texture: NO_TEXTURE,
            orm_texture: NO_TEXTURE,
            ..MaterialRecord::zeroed()
        };
        let mut data = AssetWriteData {
            vertices: vec![PackedVertex::zeroed(); 3],
            indices: vec![0, 1, 2],
            materials: vec![material],
            meshes: vec![MeshRecord {
                vertex_count: 3,
                index_count: 3,
                lod_count: 1,
                prototype_id: 0,
                position_scale: [1.0 / 65535.0; 3],
                ..MeshRecord::zeroed()
            }],
            lods: vec![LodRecord {
                index_count: 3,
                triangle_count: 1,
                geometric_error: 0.01,
                ..LodRecord::zeroed()
            }],
            prototypes: vec![PrototypeRecord {
                mesh_count: 1,
                instance_count: 1000,
                ..PrototypeRecord::zeroed()
            }],
            ..Default::default()
        };
        data.vertices[1].position[0] = u16::MAX;
        data.vertices[2].position[1] = u16::MAX;
        for i in 0..1000 {
            data.instances.push(InstanceRecord {
                prototype_id: 0,
                flags: 0,
                transform: Mat4::from_translation(Vec3::new(i as f32, 0.0, 0.0)).to_cols_array(),
            });
        }
        let mut geometry = GeometryWriteData {
            vertices: data
                .vertices
                .iter()
                .map(|v| GeometryVertex {
                    packed: *v,
                    material_id: 0,
                })
                .collect(),
            indices: vec![0, 1, 2],
            lods: vec![GeometryLod {
                source_lod: NO_SOURCE_LOD,
                vertex_count: 3,
                index_count: 3,
                geometric_error: 0.5,
                coverage_scale: 1.0,
                position_scale: [1.0 / 65535.0; 3],
                ..GeometryLod::zeroed()
            }],
            whole_lod_count: 1,
            switch_error: 0.5,
        };
        let bytes = encode_asset_with_geometry(&data, &geometry).unwrap();
        let asset = AssetView::from_bytes(&bytes).unwrap();
        let gpu_material = VegMaterialGpu::zeroed();
        let flattened = flatten(&asset, 0, vec![gpu_material]).unwrap();
        assert_eq!(flattened.vertices.len(), 6);
        assert_eq!(flattened.inner_transforms.len(), 1001);
        assert_eq!(flattened.parts[0][0].inner_count, 1000);
        assert_eq!(flattened.parts[0][0].inner_first, 1);
        assert_eq!(flattened.parts[0][0].index_count, 3);
        assert!(flattened.parts[flattened.near_lods as usize].is_empty());
        assert_eq!(flattened.lods[flattened.near_lods as usize].1.len(), 3);
        assert_eq!(flattened.lods[flattened.near_lods as usize].2, 0.5);
        assert_eq!(flattened.inner_transforms[501].transform[3][0], 500.0);

        // A prototype-level override (spray card) replaces that level's
        // instanced draw and its error; other levels keep the source mesh.
        data.meshes[0].lod_count = 2;
        data.lods.push(LodRecord {
            level: 1,
            geometric_error: 0.02,
            ..data.lods[0]
        });
        geometry.vertices.push(geometry.vertices[1]);
        geometry.indices.extend([0, 1, 2, 0, 2, 3]);
        geometry.lods.push(GeometryLod {
            source_lod: 1,
            level: 1,
            vertex_count: 4,
            first_index: 3,
            index_count: 6,
            geometric_error: 0.08,
            ..geometry.lods[0]
        });
        let bytes = encode_asset_with_geometry(&data, &geometry).unwrap();
        let asset = AssetView::from_bytes(&bytes).unwrap();
        let flattened = flatten(&asset, 0, vec![gpu_material]).unwrap();
        // near_levels = [fine, level 0, level 1]
        assert_eq!(flattened.near_lods, 3);
        assert_eq!(flattened.parts[1][0].index_count, 3);
        assert_eq!(flattened.parts[2][0].index_count, 6);
        assert_eq!(flattened.parts[2][0].inner_count, 1000);
        assert!((flattened.lods[2].2 - 0.08).abs() < 1e-6);
    }

    #[test]
    fn clod_extracts_continuous_opaque_trunk_and_resolves_group_cut() {
        let bark_mat = MaterialRecord {
            base_color_factor: [0.3, 0.25, 0.2, 1.0],
            flags: MATERIAL_BARK,
            base_color_texture: NO_TEXTURE,
            normal_texture: NO_TEXTURE,
            orm_texture: NO_TEXTURE,
            ..MaterialRecord::zeroed()
        };
        let mut data = AssetWriteData {
            vertices: vec![PackedVertex::zeroed(); 4],
            indices: vec![0, 1, 2, 0, 2, 3],
            materials: vec![bark_mat],
            meshes: vec![MeshRecord {
                vertex_count: 4,
                index_count: 6,
                lod_count: 1,
                prototype_id: NO_PROTOTYPE,
                cluster_count: 2,
                position_scale: [1.0 / 65535.0; 3],
                ..MeshRecord::zeroed()
            }],
            lods: vec![LodRecord {
                index_count: 6,
                triangle_count: 2,
                geometric_error: 0.01,
                ..LodRecord::zeroed()
            }],
            clusters: vec![
                // Fine cluster in group 10, parent error = 0.25
                ClusterRecord {
                    mesh_id: 0,
                    group_id: 10,
                    refined_group: -1,
                    first_vertex: 0,
                    vertex_count: 3,
                    first_triangle_byte: 0,
                    triangle_count: 1,
                    bounding_sphere: [0.0, 0.0, 0.5, 1.0],
                    normal_cone: [0.0, 0.0, 1.0, 0.5],
                    own_error: 0.0,
                    parent_error: 0.25,
                    parent_sphere: [0.0, 0.0, 1.0, 2.0],
                },
                // Coarse root cluster in group 20 refining group 10, parent error = f32::MAX
                ClusterRecord {
                    mesh_id: 0,
                    group_id: 20,
                    refined_group: 10,
                    first_vertex: 3,
                    vertex_count: 3,
                    first_triangle_byte: 3,
                    triangle_count: 1,
                    bounding_sphere: [0.0, 0.0, 1.0, 2.0],
                    normal_cone: [0.0, 0.0, 1.0, 0.2],
                    own_error: 0.25,
                    parent_error: f32::MAX,
                    parent_sphere: [0.0, 0.0, 1.0, 2.0],
                },
            ],
            cluster_vertices: vec![0, 1, 2, 0, 2, 3],
            cluster_triangles: vec![0, 1, 2, 0, 1, 2],
            ..Default::default()
        };
        data.vertices[1].position[0] = u16::MAX;
        data.vertices[2].position[1] = u16::MAX;
        data.vertices[3].position[2] = u16::MAX;

        let geometry = GeometryWriteData {
            vertices: data
                .vertices
                .iter()
                .map(|v| GeometryVertex {
                    packed: *v,
                    material_id: 0,
                })
                .collect(),
            indices: vec![0, 1, 2],
            lods: vec![GeometryLod {
                source_lod: NO_SOURCE_LOD,
                vertex_count: 3,
                index_count: 3,
                geometric_error: 0.5,
                coverage_scale: 1.0,
                position_scale: [1.0 / 65535.0; 3],
                ..GeometryLod::zeroed()
            }],
            whole_lod_count: 1,
            switch_error: 0.5,
        };
        let bytes = encode_asset_with_geometry(&data, &geometry).unwrap();
        let asset = AssetView::from_bytes(&bytes).unwrap();
        let flattened = flatten(&asset, 0, vec![VegMaterialGpu::zeroed()]).unwrap();

        assert_eq!(flattened.clod_clusters.len(), 2);
        // Sorted descending by parent_error: root cluster (f32::MAX) first, fine leaf (0.25) second.
        assert!(flattened.clod_clusters[0].parent_error > 1e30);
        // Root cluster's own_error resolved from group 10's parent_sphere & parent_error (0.25).
        assert!((flattened.clod_clusters[0].own_error - 0.25).abs() < 1e-6);
        assert_eq!(flattened.clod_clusters[1].own_error, -1.0);
        // Discrete trunk part is marked shadow-only so main view draws CLOD without double-drawing.
        assert_eq!(flattened.parts[0][0].masked, PART_CLOD_SHADOW_ONLY);
    }
}
