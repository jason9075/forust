//! M5 per-asset voxelization from bounded whole-tree geometry.

use anyhow::{Context, Result, bail};
use forest_asset::{
    AssetView, MATERIAL_ALPHA_TEST, MATERIAL_LEAF, NO_PROTOTYPE, PackedVertex,
    representation::{VoxelWriteData, encode_voxel_volume},
};

const TARGET_AXIS: u32 = 64;
const MAX_SOURCE_TRIANGLES: usize = 4_000_000;
const MAX_TRIANGLE_SUBDIVISIONS: u32 = 12;

#[derive(Clone, Copy, Default)]
struct AccumulatedCell {
    color_weight: [f32; 3],
    total_weight: f32,
    density: f32,
}

/// `tints[material]` multiplies the base-color factor (T53: mean texture
/// colour for understorey plants; empty keeps factors only, as for trees).
pub(super) fn build(
    view: &AssetView<'_>,
    tints: &[[f32; 3]],
    from_leaves: bool,
) -> Result<Vec<u8>> {
    let header = view.header();
    let bounds_min = header.bounds_min;
    let bounds_max = header.bounds_max;
    let extents = std::array::from_fn::<_, 3, _>(|axis| bounds_max[axis] - bounds_min[axis]);
    let longest = extents.into_iter().fold(0.0f32, f32::max);
    if !longest.is_finite() || longest <= 1.0e-5 {
        bail!("asset has degenerate bounds; cannot build a voxel volume");
    }
    let voxel_size = longest / TARGET_AXIS as f32;
    let dimensions = std::array::from_fn(|axis| {
        ((extents[axis] / voxel_size).ceil() as u32).clamp(1, TARGET_AXIS)
    });
    let cell_count = dimensions
        .iter()
        .try_fold(1usize, |count, axis| count.checked_mul(*axis as usize))
        .context("voxel cell count overflow")?;
    let mut cells = vec![AccumulatedCell::default(); cell_count];
    let materials = view.materials()?;
    let mut source_triangles = 0usize;

    let whole_lods = view.whole_tree_lods()?;
    if let Some(lod) = whole_lods.first().filter(|_| !from_leaves) {
        let vertices = view.geometry_vertices()?;
        let indices = view.geometry_indices()?;
        let start = lod.first_index as usize;
        let end = start + lod.index_count as usize;
        for tri in indices[start..end].as_chunks::<3>().0 {
            source_triangles += 1;
            if source_triangles > MAX_SOURCE_TRIANGLES {
                bail!("voxel source exceeds four million triangles");
            }
            let triangle = [
                vertices[tri[0] as usize],
                vertices[tri[1] as usize],
                vertices[tri[2] as usize],
            ];
            let material_id = triangle[0].material_id;
            let material = materials.get(material_id as usize).with_context(|| {
                format!("voxel geometry references missing material {material_id}")
            })?;
            let positions = triangle.map(|vertex| {
                std::array::from_fn(|axis| {
                    lod.position_min[axis]
                        + f32::from(vertex.packed.position[axis]) * lod.position_scale[axis]
                })
            });
            voxelize_triangle(
                &mut cells,
                dimensions,
                bounds_min,
                voxel_size,
                positions,
                tinted(material.base_color_factor, tints.get(material_id as usize)),
                material.flags,
            );
        }
    } else {
        voxelize_authored_meshes(
            view,
            &mut cells,
            dimensions,
            bounds_min,
            voxel_size,
            materials,
            tints,
            &mut source_triangles,
            from_leaves,
        )?;
    }
    if source_triangles == 0 {
        bail!("asset has no triangles for a voxel volume");
    }

    let output_cells = cells
        .into_iter()
        .map(|cell| {
            if cell.total_weight <= 1.0e-6 {
                return [0; 4];
            }
            [
                (cell.color_weight[0] / cell.total_weight * 255.0).round() as u8,
                (cell.color_weight[1] / cell.total_weight * 255.0).round() as u8,
                (cell.color_weight[2] / cell.total_weight * 255.0).round() as u8,
                (cell.density.clamp(0.0, 1.0) * 255.0).round() as u8,
            ]
        })
        .collect();
    encode_voxel_volume(&VoxelWriteData {
        asset_hash: header.input_hash,
        bounds_min,
        bounds_max,
        dimensions,
        cell_size: [voxel_size; 3],
        cells: output_cells,
    })
    .map_err(Into::into)
}

#[allow(clippy::too_many_arguments)]
fn voxelize_authored_meshes(
    view: &AssetView<'_>,
    cells: &mut [AccumulatedCell],
    dimensions: [u32; 3],
    bounds_min: [f32; 3],
    voxel_size: f32,
    materials: &[forest_asset::MaterialRecord],
    tints: &[[f32; 3]],
    source_triangles: &mut usize,
    from_leaves: bool,
) -> Result<()> {
    let vertices = view.vertices()?;
    let indices = view.indices()?;
    let lods = view.lods()?;
    let instances = view.instances()?;
    for mesh in view.meshes()? {
        if mesh.lod_count == 0 {
            continue;
        }
        // Crossed spray cards project a shoot twice. Its original leaves
        // contribute once each and preserve the holes between shoots.
        let level = if from_leaves { 0 } else { mesh.lod_count - 1 };
        let lod_id = (mesh.first_lod + level) as usize;
        let lod = &lods[lod_id];
        let material = materials
            .get(mesh.material_id as usize)
            .with_context(|| format!("mesh references missing material {}", mesh.material_id))?;
        let copies = if mesh.prototype_id == NO_PROTOTYPE {
            1
        } else {
            instances
                .iter()
                .filter(|instance| instance.prototype_id == mesh.prototype_id as u32)
                .count()
        };
        let triangle_count = lod.index_count as usize / 3;
        let expanded = triangle_count
            .checked_mul(copies)
            .context("expanded voxel triangle count overflow")?;
        *source_triangles = source_triangles
            .checked_add(expanded)
            .context("voxel source triangle count overflow")?;
        if *source_triangles > MAX_SOURCE_TRIANGLES {
            bail!("expanded voxel source exceeds four million triangles");
        }
        let start = lod.first_index as usize;
        let end = start + lod.index_count as usize;
        let matrix_iter: Box<dyn Iterator<Item = Option<[f32; 16]>> + '_> =
            if mesh.prototype_id == NO_PROTOTYPE {
                Box::new(std::iter::once(None))
            } else {
                Box::new(
                    instances
                        .iter()
                        .filter(move |instance| instance.prototype_id == mesh.prototype_id as u32)
                        .map(|instance| Some(instance.transform)),
                )
            };
        for matrix in matrix_iter {
            for tri in indices[start..end].as_chunks::<3>().0 {
                let mut positions = [
                    decode_position(&vertices[tri[0] as usize], mesh),
                    decode_position(&vertices[tri[1] as usize], mesh),
                    decode_position(&vertices[tri[2] as usize], mesh),
                ];
                if let Some(matrix) = matrix {
                    positions = positions.map(|point| transform_point(matrix, point));
                }
                voxelize_triangle(
                    cells,
                    dimensions,
                    bounds_min,
                    voxel_size,
                    positions,
                    tinted(
                        material.base_color_factor,
                        tints.get(mesh.material_id as usize),
                    ),
                    material.flags,
                );
            }
        }
    }
    Ok(())
}

fn tinted(factor: [f32; 4], tint: Option<&[f32; 3]>) -> [f32; 4] {
    let t = tint.copied().unwrap_or([1.0; 3]);
    [
        factor[0] * t[0],
        factor[1] * t[1],
        factor[2] * t[2],
        factor[3],
    ]
}

fn decode_position(vertex: &PackedVertex, mesh: &forest_asset::MeshRecord) -> [f32; 3] {
    std::array::from_fn(|axis| {
        mesh.position_min[axis] + f32::from(vertex.position[axis]) * mesh.position_scale[axis]
    })
}

fn transform_point(matrix: [f32; 16], point: [f32; 3]) -> [f32; 3] {
    [
        point[0] * matrix[0] + point[1] * matrix[4] + point[2] * matrix[8] + matrix[12],
        point[0] * matrix[1] + point[1] * matrix[5] + point[2] * matrix[9] + matrix[13],
        point[0] * matrix[2] + point[1] * matrix[6] + point[2] * matrix[10] + matrix[14],
    ]
}

fn voxelize_triangle(
    cells: &mut [AccumulatedCell],
    dimensions: [u32; 3],
    bounds_min: [f32; 3],
    voxel_size: f32,
    positions: [[f32; 3]; 3],
    base_color: [f32; 4],
    material_flags: u32,
) {
    if positions.iter().flatten().any(|value| !value.is_finite()) {
        return;
    }
    let edge = |a: usize, b: usize| {
        (0..3)
            .map(|axis| (positions[a][axis] - positions[b][axis]).powi(2))
            .sum::<f32>()
            .sqrt()
    };
    let max_edge = edge(0, 1).max(edge(1, 2)).max(edge(2, 0));
    if max_edge <= 1.0e-7 {
        return;
    }
    let n = ((max_edge / voxel_size).ceil() as u32).clamp(1, MAX_TRIANGLE_SUBDIVISIONS);
    let cross = [
        (positions[1][1] - positions[0][1]) * (positions[2][2] - positions[0][2])
            - (positions[1][2] - positions[0][2]) * (positions[2][1] - positions[0][1]),
        (positions[1][2] - positions[0][2]) * (positions[2][0] - positions[0][0])
            - (positions[1][0] - positions[0][0]) * (positions[2][2] - positions[0][2]),
        (positions[1][0] - positions[0][0]) * (positions[2][1] - positions[0][1])
            - (positions[1][1] - positions[0][1]) * (positions[2][0] - positions[0][0]),
    ];
    let area = cross.iter().map(|value| value * value).sum::<f32>().sqrt() * 0.5;
    if !area.is_finite() || area <= 1.0e-9 {
        return;
    }
    let sample_count = ((n + 1) * (n + 2)) as f32 * 0.5;
    let leaf = material_flags & (MATERIAL_LEAF | MATERIAL_ALPHA_TEST) != 0;
    // Base color alpha cannot reproduce a BC7 cutout, so leaves use a conservative
    // average-coverage approximation until the runtime consumes the source texture.
    let leaf_coverage = if leaf { 0.42 } else { 0.72 };
    let footprint = (area / sample_count / voxel_size.powi(2)).clamp(0.012, 0.34);
    let opacity = base_color[3].clamp(0.0, 1.0) * leaf_coverage * footprint;
    if opacity <= 1.0e-6 {
        return;
    }
    let color = [base_color[0], base_color[1], base_color[2]].map(|value| value.clamp(0.0, 1.0));
    for i in 0..=n {
        for j in 0..=n - i {
            let u = i as f32 / n as f32;
            let v = j as f32 / n as f32;
            let w = 1.0 - u - v;
            let point: [f32; 3] = std::array::from_fn(|axis| {
                positions[0][axis] * w + positions[1][axis] * u + positions[2][axis] * v
            });
            let coord: [usize; 3] = std::array::from_fn(|axis| {
                (((point[axis] - bounds_min[axis]) / voxel_size).floor() as i64)
                    .clamp(0, i64::from(dimensions[axis] - 1)) as usize
            });
            let index =
                (coord[2] * dimensions[1] as usize + coord[1]) * dimensions[0] as usize + coord[0];
            let cell = &mut cells[index];
            let added = (1.0 - cell.density) * opacity;
            cell.density += added;
            for (axis, value) in color.into_iter().enumerate() {
                cell.color_weight[axis] += value * added;
            }
            cell.total_weight += added;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaf_triangles_accumulate_colored_optical_density() {
        let dimensions = [4; 3];
        let mut cells = vec![AccumulatedCell::default(); 4 * 4 * 4];
        voxelize_triangle(
            &mut cells,
            dimensions,
            [0.0; 3],
            0.25,
            [[0.1, 0.1, 0.3], [0.9, 0.1, 0.3], [0.1, 0.9, 0.3]],
            [0.2, 0.7, 0.3, 1.0],
            MATERIAL_LEAF | MATERIAL_ALPHA_TEST,
        );
        let occupied: Vec<_> = cells.iter().filter(|cell| cell.density > 0.0).collect();
        assert!(occupied.len() > 1);
        assert!(occupied.iter().all(|cell| cell.density <= 1.0));
        assert!(occupied.iter().all(|cell| cell.color_weight[1] > 0.0));
    }
}
