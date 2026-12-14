//! Bounded whole-tree merging and spatial leaf-cluster representatives.
use super::*;
use forest_asset::{GeometryLod, GeometryVertex, GeometryWriteData, NO_SOURCE_LOD};
use std::io::{BufWriter, Write};

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    material: u32,
    // Zero means "no authored UV frame"; append() then uses its fixed default.
    tangent: [f32; 3],
    tangent_sign: f32,
}
type Triangle = [Vertex; 3];

fn decode_oct(oct: [i16; 2]) -> [f32; 3] {
    let mut n = [oct[0] as f32 / 32767.0, oct[1] as f32 / 32767.0, 0.0];
    n[2] = 1.0 - n[0].abs() - n[1].abs();
    if n[2] < 0.0 {
        let x = n[0];
        n[0] = (1.0 - n[1].abs()) * x.signum();
        n[1] = (1.0 - x.abs()) * n[1].signum();
    }
    let len = n.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-10);
    n.map(|x| x / len)
}

fn decode(v: PackedVertex, mesh: &MeshRecord) -> Vertex {
    Vertex {
        position: std::array::from_fn(|a| {
            mesh.position_min[a] + f32::from(v.position[a]) * mesh.position_scale[a]
        }),
        normal: decode_oct(v.normal_oct),
        uv: std::array::from_fn(|a| mesh.uv_min[a] + f32::from(v.uv[a]) * mesh.uv_scale[a]),
        material: mesh.material_id,
        tangent: decode_oct(v.tangent_oct),
        tangent_sign: if v.wind_radial & 128 == 0 { 1.0 } else { -1.0 },
    }
}

fn transformed(mut v: Vertex, m: [f32; 16]) -> Vertex {
    v.position = transform_point(m, v.position);
    // Cofactor matrix implements inverse transpose up to determinant; normalize.
    let a = [m[0], m[1], m[2]];
    let b = [m[4], m[5], m[6]];
    let c = [m[8], m[9], m[10]];
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let (x, y, z) = (cross(b, c), cross(c, a), cross(a, b));
    let sign = if a.iter().zip(x).map(|(a, b)| a * b).sum::<f32>() < 0.0 {
        -1.0
    } else {
        1.0
    };
    let n: [f32; 3] = std::array::from_fn(|i| {
        sign * (x[i] * v.normal[0] + y[i] * v.normal[1] + z[i] * v.normal[2])
    });
    let len = n.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-10);
    v.normal = n.map(|x| x / len);
    if v.tangent != [0.0; 3] {
        let t: [f32; 3] = std::array::from_fn(|i| {
            a[i] * v.tangent[0] + b[i] * v.tangent[1] + c[i] * v.tangent[2]
        });
        let len = t.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-10);
        v.tangent = t.map(|x| x / len);
        v.tangent_sign *= sign;
    }
    v
}

fn triangles(data: &AssetWriteData, mesh: &MeshRecord, lod: &LodRecord) -> Vec<Triangle> {
    data.indices[lod.first_index as usize..(lod.first_index + lod.index_count) as usize]
        .as_chunks::<3>()
        .0
        .iter()
        .map(|ids| std::array::from_fn(|i| decode(data.vertices[ids[i] as usize], mesh)))
        .collect()
}

pub(super) fn build(
    data: &AssetWriteData,
    intermediate: &Path,
    sources: &[SourceMesh],
    minimum: usize,
    targets: [usize; 4],
    bark_base_height: Option<f32>,
) -> Result<GeometryWriteData> {
    if sources.iter().any(|s| !s.leaf_cards.is_empty()) {
        return build_authored_cards(data, sources, minimum, targets, bark_base_height);
    }
    let mut output = GeometryWriteData::default();
    if !data.instances.is_empty() {
        let mut spool = Vec::new();
        for material in 0..data.materials.len() {
            spool.push(BufWriter::new(
                fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create(true)
                    .truncate(true)
                    .open(intermediate.join(format!("whole-seed-{material}.bin")))?,
            ));
        }
        let mut source_error = 0.0f32;
        let mut merged_count = 0usize;
        let mut static_body = Vec::new();
        let mut leaf_seed_faces = 0usize;
        for mesh in &data.meshes {
            let copies = if mesh.prototype_id == NO_PROTOTYPE {
                1
            } else {
                data.instances
                    .iter()
                    .filter(|i| i.prototype_id == mesh.prototype_id as u32)
                    .count()
            };
            // Small procedural foliage can afford its detailed prototype seed.
            // Always seeding from the coarsest prototype turns bent cards into
            // long slivers before whole-tree coverage compensation even starts.
            // Keep the total detailed leaf seed bounded; legacy megaplants fall
            // back to a coarser prototype without ever expanding LOD0 in RAM.
            let levels =
                &data.lods[mesh.first_lod as usize..(mesh.first_lod + mesh.lod_count) as usize];
            let leaf = data.materials[mesh.material_id as usize].flags
                & (MATERIAL_ALPHA_TEST | MATERIAL_LEAF)
                != 0;
            let lod = if leaf && mesh.prototype_id != NO_PROTOTYPE {
                levels
                    .iter()
                    .find(|lod| {
                        (lod.triangle_count as usize).saturating_mul(copies)
                            <= 2_000_000usize.saturating_sub(leaf_seed_faces)
                    })
                    .unwrap_or_else(|| levels.last().unwrap())
            } else {
                levels.last().unwrap()
            };
            let local = triangles(data, mesh, lod);
            if leaf && mesh.prototype_id != NO_PROTOTYPE {
                leaf_seed_faces =
                    leaf_seed_faces.saturating_add(local.len().saturating_mul(copies));
            }
            merged_count = merged_count
                .checked_add(
                    local
                        .len()
                        .checked_mul(copies)
                        .context("whole-tree seed count overflow")?,
                )
                .context("whole-tree seed count overflow")?;
            if merged_count > 4_000_000 {
                bail!("whole-tree seed exceeds four million faces; choose a coarser prototype LOD");
            }
            if mesh.prototype_id == NO_PROTOTYPE {
                source_error = source_error.max(lod.geometric_error);
                // Keep the already-small static trunk in every whole LOD.
                // Total projected foliage area cannot detect a missing trunk.
                static_body.extend(local);
            } else {
                for instance in data
                    .instances
                    .iter()
                    .filter(|i| i.prototype_id == mesh.prototype_id as u32)
                {
                    let m = instance.transform;
                    let scale = (0..3)
                        .map(|a| {
                            (m[a * 4].powi(2) + m[a * 4 + 1].powi(2) + m[a * 4 + 2].powi(2)).sqrt()
                        })
                        .fold(0.0, f32::max);
                    source_error = source_error.max(lod.geometric_error * scale);
                    for tri in &local {
                        let tri = tri.map(|v| transformed(v, m));
                        spool[mesh.material_id as usize].write_all(bytemuck::bytes_of(&tri))?;
                    }
                }
            }
        }
        let mut groups = Vec::new();
        for mut writer in spool {
            writer.flush()?;
            let file = writer.into_inner().map_err(|e| e.into_error())?;
            if file.metadata()?.len() == 0 {
                groups.push(None);
                continue;
            }
            // Scratch files are owned by this asset job; sorting touches mmap
            // pages instead of allocating a second expanded geometry array.
            let mut mapping = unsafe { memmap2::MmapOptions::new().map_mut(&file) }?;
            let triangles = bytemuck::try_cast_slice_mut::<u8, Triangle>(&mut mapping)
                .map_err(|_| anyhow!("invalid whole-tree spool"))?;
            sort_spatial(triangles, data.bounds_min, data.bounds_max);
            groups.push(Some(mapping));
        }
        let total = merged_count - static_body.len();
        // Never materialize LOD0 copies. The merge seed is bounded even for a
        // corrupt/unreasonable scene; the normal hero seed is ~230k faces.
        if total > 4_000_000 {
            bail!("whole-tree seed exceeds four million faces; choose a coarser prototype LOD");
        }
        // Empty tiers (fern W0) keep the detailed seed. The extractor appends
        // one atlas for the single instanced foliage prototype.
        let projected = sources
            .iter()
            .find_map(|s| s.projected_tiers.as_ref().map(|tiers| (s, tiers)));
        let mut previous_error = 0.0f32;
        for (level, target) in targets
            .into_iter()
            .map(|target| target.max(minimum))
            .enumerate()
        {
            // Reserve foliage area even when a detailed branched trunk's last
            // discrete LOD is already ~1800 faces (the entire 2k tree budget).
            let (mut selected, bark_error, reserved) =
                simplify_scaffold(&static_body, (target / 5).max(1), bark_base_height)?;
            let mut error = source_error + bark_error;
            let remaining = target.saturating_sub(reserved);
            for (material, group) in groups.iter().enumerate() {
                let Some(mapping) = group else {
                    continue;
                };
                let group = bytemuck::cast_slice::<u8, Triangle>(mapping);
                if let Some((source, tiers)) = projected
                    && !tiers[level].is_empty()
                    && material == source.material as usize
                {
                    let cards = &tiers[level];
                    let copies = data
                        .instances
                        .iter()
                        .filter(|i| i.prototype_id == source.prototype_id as u32);
                    let count = copies.clone().count() * cards.len() * 2;
                    if count == 0 || count > remaining {
                        bail!("invalid projected tier {level}: {count} faces, budget {remaining}");
                    }
                    let start = selected.len();
                    for instance in copies {
                        for card in cards {
                            for tri in card_triangles(card, (data.materials.len() - 1) as u32) {
                                selected.push(tri.map(|v| transformed(v, instance.transform)));
                            }
                        }
                    }
                    error = error.max(source_error + nearest_error(group, &selected[start..]));
                    continue;
                }
                let budget = (remaining * group.len() / total).max(1).min(group.len());
                let (reduced, e) = if data.materials[material].flags
                    & (MATERIAL_ALPHA_TEST | MATERIAL_LEAF)
                    != 0
                {
                    representatives(group, budget)
                } else {
                    simplify_bark(group, budget, None)?
                };
                error = error.max(source_error + e);
                selected.extend(reduced);
            }
            previous_error = previous_error.max(error);
            append(
                &mut output,
                &selected,
                NO_SOURCE_LOD,
                level as u32,
                previous_error,
            )?;
        }
        output.whole_lod_count = output.lods.len() as u32;
        output.switch_error = output.lods[0].geometric_error;
    } else {
        // The legacy mesh/LOD tables remain untouched. Overrides contain the
        // extra vertices needed to expand surviving foliage triangles safely.
        for (id, lod) in data.lods.iter().enumerate().filter(|(_, l)| l.level > 0) {
            let mesh = &data.meshes[lod.mesh_id as usize];
            let material = &data.materials[mesh.material_id as usize];
            if material.flags & (MATERIAL_ALPHA_TEST | MATERIAL_LEAF) == 0 {
                continue;
            }
            append(
                &mut output,
                &triangles(data, mesh, lod),
                id as u32,
                lod.level,
                lod.geometric_error,
            )?;
        }
    }
    Ok(output)
}

// Procedural trees author the original bent-card rectangles alongside their
// detailed visible triangles. Select complete textured rectangles, not a random
// subdivided UV fragment enlarged into a triangle-shaped leaf. This is opt-in
// USD authoring metadata; the runtime file layout and draw path stay unchanged.
fn build_authored_cards(
    data: &AssetWriteData,
    sources: &[SourceMesh],
    minimum: usize,
    targets: [usize; 4],
    bark_base_height: Option<f32>,
) -> Result<GeometryWriteData> {
    let mut cards: Vec<[Vertex; 4]> = Vec::new();
    let mut body = Vec::new();
    let mut source_error = 0.0f32;
    for (mesh, source) in data.meshes.iter().zip(sources) {
        if mesh.prototype_id == NO_PROTOTYPE {
            let lod = &data.lods[(mesh.first_lod + mesh.lod_count - 1) as usize];
            body.extend(triangles(data, mesh, lod));
            source_error = source_error.max(lod.geometric_error);
            continue;
        }
        if source.leaf_cards.is_empty()
            || data.materials[mesh.material_id as usize].flags & MATERIAL_LEAF == 0
        {
            bail!("authored leaf-card LOD requires metadata for every instanced leaf mesh");
        }
        for instance in data
            .instances
            .iter()
            .filter(|i| i.prototype_id == mesh.prototype_id as u32)
        {
            for card in &source.leaf_cards {
                let a: [f32; 3] = std::array::from_fn(|i| card.points[1][i] - card.points[0][i]);
                let b: [f32; 3] = std::array::from_fn(|i| card.points[3][i] - card.points[0][i]);
                let n = [
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ];
                let length = n.iter().map(|v| v * v).sum::<f32>().sqrt();
                if length < 1e-8 || !length.is_finite() {
                    bail!("degenerate authored leaf card");
                }
                let tangent = card_tangent(card);
                cards.push(std::array::from_fn(|i| {
                    transformed(
                        Vertex {
                            position: card.points[i],
                            normal: n.map(|v| v / length),
                            uv: card.uvs[i],
                            material: mesh.material_id,
                            tangent,
                            tangent_sign: 1.0,
                        },
                        instance.transform,
                    )
                }));
                if cards.len() > 500_000 {
                    bail!("authored leaf-card seed exceeds 500k rectangles");
                }
            }
        }
    }
    // Morton-sort complete rectangles. Their two triangles and UV rectangle
    // remain paired through selection, unlike the legacy triangle reservoir.
    cards.sort_by_cached_key(|card| {
        let p: [f32; 3] =
            std::array::from_fn(|a| card.iter().map(|v| v.position[a]).sum::<f32>() * 0.25);
        let mut key = 0u32;
        for bit in 0..10 {
            for (a, value) in p.iter().enumerate() {
                let q = (((value - data.bounds_min[a])
                    / (data.bounds_max[a] - data.bounds_min[a]).max(1e-6))
                .clamp(0.0, 1.0)
                    * 1023.0) as u32;
                key |= ((q >> bit) & 1) << (bit * 3 + a);
            }
        }
        key
    });
    if cards.is_empty() {
        bail!("empty authored leaf-card seed");
    }
    let source_triangles: Vec<Triangle> = cards
        .iter()
        .flat_map(|card| [[card[0], card[1], card[2]], [card[0], card[2], card[3]]])
        .collect();
    let mut output = GeometryWriteData::default();
    let mut previous_error = 0.0f32;
    for (level, target) in targets
        .into_iter()
        .map(|target| target.max(minimum))
        .enumerate()
    {
        let (mut selected, error, reserved) =
            simplify_scaffold(&body, target / 5, bark_base_height)?;
        let count = ((target - reserved) / 2).min(cards.len());
        for i in 0..count {
            let card = cards[(2 * i + 1) * cards.len() / (2 * count)];
            selected.push([card[0], card[1], card[2]]);
            selected.push([card[0], card[2], card[3]]);
        }
        // Nearest retained surface bound, plus the authored card's small
        // bend approximation (<= 0.15m including instance scaling).
        previous_error = previous_error
            .max(source_error + error + 0.15 + nearest_error(&source_triangles, &selected));
        append(
            &mut output,
            &selected,
            NO_SOURCE_LOD,
            level as u32,
            previous_error,
        )?;
    }
    output.whole_lod_count = output.lods.len() as u32;
    output.switch_error = output.lods[0].geometric_error;
    spray_card_overrides(&mut output, data, sources)?;
    Ok(output)
}

fn card_triangles(card: &SourceLeafCard, material: u32) -> [Triangle; 2] {
    let u: [f32; 3] = std::array::from_fn(|i| card.points[1][i] - card.points[0][i]);
    let v: [f32; 3] = std::array::from_fn(|i| card.points[3][i] - card.points[0][i]);
    let normal = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let length = normal.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
    let n = normal.map(|c| c / length);
    let v: [Vertex; 4] = std::array::from_fn(|i| Vertex {
        position: card.points[i],
        uv: card.uvs[i],
        normal: n,
        tangent: card_tangent(card),
        tangent_sign: 1.0,
        material,
    });
    [[v[0], v[1], v[2]], [v[0], v[2], v[3]]]
}

/// W0 shares the last near-tier twig patches. Subsequent tiers combine only
/// leaves on the same twig, with all 160 source transforms retained.
pub(super) fn beech_chain(
    data: &AssetWriteData,
    projections: &HashMap<u32, Vec<Vec<SourceLeafCard>>>,
) -> Result<GeometryWriteData> {
    let mut trunk = Vec::new();
    let mut twigs = Vec::new();
    let mut crowns: [Vec<Triangle>; 4] = Default::default();
    let mut output = GeometryWriteData::default();
    let mut overrides = Vec::new();
    // The extractor appends one atlas material after the untouched source materials.
    let spray_material = u32::try_from(data.materials.len() - 1)?;
    let mut source_error = 0.0f32;
    for mesh in &data.meshes {
        let levels =
            &data.lods[mesh.first_lod as usize..(mesh.first_lod + mesh.lod_count) as usize];
        let last = levels.last().context("empty beech mesh")?;
        let local = triangles(data, mesh, last);
        if mesh.prototype_id == NO_PROTOTYPE {
            trunk.extend(local);
            source_error = source_error.max(last.geometric_error);
            continue;
        }
        let copies = data
            .instances
            .iter()
            .filter(|i| i.prototype_id == mesh.prototype_id as u32);
        if data.materials[mesh.material_id as usize].flags & MATERIAL_LEAF == 0 {
            for i in copies {
                twigs.extend(
                    local
                        .iter()
                        .map(|tri| tri.map(|v| transformed(v, i.transform))),
                );
            }
            continue;
        }
        let tiers = projections
            .get(&mesh.material_id)
            .context("missing beech twig projections")?;
        if tiers.len() != 4 || tiers.iter().any(Vec::is_empty) {
            bail!("expected four nonempty beech twig projection tiers");
        }
        let patches: Vec<Vec<_>> = tiers
            .iter()
            .map(|tier| {
                tier.iter()
                    .flat_map(|card| card_triangles(card, spray_material))
                    .collect()
            })
            .collect();
        let detail = triangles(data, mesh, &levels[0]);
        let errors: Vec<_> = patches.iter().map(|p| nearest_error(&detail, p)).collect();
        // N0..N3 preserve blade curvature. N4 and N5 otherwise prune entire
        // blades, so substitute fine twig patches before that happens.
        for lod in levels.iter().filter(|l| l.level >= 4) {
            let tier = if lod.level == 4 { 3 } else { 2 };
            overrides.push((
                patches[tier].clone(),
                mesh.first_lod + lod.level,
                lod.level,
                errors[tier],
            ));
        }
        for i in copies {
            let scale = (0..3)
                .map(|j| {
                    let v = &i.transform[4 * j..4 * j + 3];
                    v.iter().map(|c| c * c).sum::<f32>().sqrt()
                })
                .fold(0.0, f32::max);
            source_error = source_error.max(errors[2] * scale);
            for (level, tier) in [2, 2, 1, 0].into_iter().enumerate() {
                crowns[level].extend(
                    patches[tier]
                        .iter()
                        .map(|tri| tri.map(|v| transformed(v, i.transform))),
                );
            }
        }
    }
    let mut reference = twigs.clone();
    reference.extend_from_slice(&crowns[0]);
    let mut error = source_error;
    for (level, (mut crown, wood_budget)) in crowns
        .into_iter()
        .zip([usize::MAX, 2000, 1000, 160])
        .enumerate()
    {
        let (branches, displacement) = simplify_bark(&twigs, wood_budget.min(twigs.len()), None)?;
        crown.extend(branches);
        error = error.max(source_error + displacement + nearest_error(&reference, &crown));
        // The 1,466-face connected stem still reads at eye height in W3.
        // Reservoir sampling its bark opens gaps even when total area matches.
        crown.extend_from_slice(&trunk);
        append(&mut output, &crown, NO_SOURCE_LOD, level as u32, error)?;
    }
    output.whole_lod_count = 4;
    output.switch_error = output.lods[0].geometric_error;
    for (patches, id, level, error) in overrides {
        append(&mut output, &patches, id, level, error)?;
    }
    Ok(output)
}

/// Keep every L2 shoot at its authored transform. A nested, distributed subset
/// retains its L2 triangles while the others use a projection of that shoot.
pub(super) fn bamboo_chain(
    data: &AssetWriteData,
    sources: &[SourceMesh],
    targets: [usize; 4],
) -> Result<GeometryWriteData> {
    let mut levels: [Vec<Triangle>; 4] = Default::default();
    let mut reference = Vec::new();
    let mut source_error = 0.0f32;
    let mut shoot = None;
    for (mesh, source) in data.meshes.iter().zip(sources) {
        let lod = &data.lods[(mesh.first_lod + mesh.lod_count - 1) as usize];
        source_error = source_error.max(lod.geometric_error);
        let local = triangles(data, mesh, lod);
        if mesh.prototype_id == NO_PROTOTYPE {
            reference.extend_from_slice(&local);
            levels[0].extend_from_slice(&local);
            levels[1].extend_from_slice(&local);
            for card in &source.leaf_cards {
                let faces = card_triangles(card, mesh.material_id);
                levels[2].extend(faces);
                levels[3].extend(faces);
            }
        } else {
            let [card] = source.leaf_cards.as_slice() else {
                bail!("expected one bamboo shoot projection");
            };
            if shoot.is_some() {
                bail!("expected one bamboo shoot prototype");
            }
            shoot = Some((local, card_triangles(card, mesh.material_id)));
        }
    }
    let (twig, faces) = shoot.context("missing bamboo shoot")?;
    // Reserve the culms and one projection per shoot first. Spend the
    // remaining budget on complete L2 shoots regardless of clump size.
    let count = data.instances.len();
    let mut limits = [0; 4];
    for i in 0..3 {
        let base = levels[i].len() + faces.len() * count;
        limits[i] = targets[i].saturating_sub(base) / twig.len().saturating_sub(faces.len()).max(1);
        if i > 0 {
            limits[i] = limits[i].min(limits[i - 1]);
        }
    }
    for (i, instance) in data.instances.iter().enumerate() {
        let place = |tri: Triangle| tri.map(|v| transformed(v, instance.transform));
        let detailed: Vec<_> = twig.iter().copied().map(place).collect();
        reference.extend_from_slice(&detailed);
        // Coprime to each clump's shoot count, distributing the retained
        // prefix across culms and heights.
        let rank = (i * 73) % count;
        for (level, limit) in levels.iter_mut().zip(limits) {
            if rank < limit {
                level.extend_from_slice(&detailed);
            } else {
                level.extend(faces.map(place));
            }
        }
    }
    let mut out = GeometryWriteData::default();
    let mut error = source_error;
    for (level, tris) in levels.iter().enumerate() {
        error = error.max(source_error + nearest_error(&reference, tris));
        append(&mut out, tris, NO_SOURCE_LOD, level as u32, error)?;
    }
    out.whole_lod_count = 4;
    out.switch_error = out.lods[0].geometric_error;
    Ok(out)
}

// +U direction of an authored card (p0 -> p1 spans u0 -> u1); its normal-map
// tangent frame. The fixed world-X fallback misreads card-space normal maps.
fn card_tangent(card: &SourceLeafCard) -> [f32; 3] {
    let sign = if card.uvs[1][0] >= card.uvs[0][0] {
        1.0
    } else {
        -1.0
    };
    let t: [f32; 3] = std::array::from_fn(|i| sign * (card.points[1][i] - card.points[0][i]));
    let len = t.iter().map(|x| x * x).sum::<f32>().sqrt();
    if len < 1e-8 {
        [0.0; 3]
    } else {
        t.map(|x| x / len)
    }
}

// A prototype authored with one card (or two crossed ones) is a spray card:
// the card texture is the whole prototype rendered offline (tools/spray_cards.py).
// Per-leaf authored prototypes always carry many cards.
// Simplifying a ~240-face leaf spray to 3-20 faces deletes most leaves, so
// mid-range prototype levels thinned the crown to 30-75% coverage before the
// whole-tree switch restored it. Replace such levels with the 2-triangle card:
// exact coverage, fewer faces. Error = max(original, card flatness) stays
// monotonic per mesh, so selection only moves these levels farther out.
const SPRAY_OVERRIDE_MAX_TRIANGLES: u32 = 24;
const SPRAY_OVERRIDE_FRACTION: u32 = 4;

fn spray_card_overrides(
    output: &mut GeometryWriteData,
    data: &AssetWriteData,
    sources: &[SourceMesh],
) -> Result<()> {
    for (mesh, source) in data.meshes.iter().zip(sources) {
        if mesh.prototype_id == NO_PROTOTYPE || !(1..=2).contains(&source.leaf_cards.len()) {
            continue;
        }
        let mut planes = Vec::new();
        let mut quads = Vec::new();
        for card in &source.leaf_cards {
            let a: [f32; 3] = std::array::from_fn(|i| card.points[1][i] - card.points[0][i]);
            let b: [f32; 3] = std::array::from_fn(|i| card.points[3][i] - card.points[0][i]);
            let n = [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ];
            let length = n.iter().map(|v| v * v).sum::<f32>().sqrt();
            if length < 1e-8 || !length.is_finite() {
                bail!("degenerate spray card");
            }
            let normal = n.map(|v| v / length);
            planes.push((card.points[0], normal));
            let tangent = card_tangent(card);
            let corner = |i: usize| Vertex {
                position: card.points[i],
                normal,
                uv: card.uvs[i],
                material: mesh.material_id,
                tangent,
                tangent_sign: 1.0,
            };
            quads.push([corner(0), corner(1), corner(2)]);
            quads.push([corner(0), corner(2), corner(3)]);
        }
        // Distance of the detailed prototype to its nearest card plane.
        let first = &data.lods[mesh.first_lod as usize];
        let flatness = triangles(data, mesh, first)
            .iter()
            .flatten()
            .map(|v| {
                planes
                    .iter()
                    .map(|(origin, normal)| {
                        (0..3)
                            .map(|i| (v.position[i] - origin[i]) * normal[i])
                            .sum::<f32>()
                            .abs()
                    })
                    .fold(f32::MAX, f32::min)
            })
            .fold(0.0f32, f32::max);
        // A strongly arched frond flattened to one card is worse than the
        // whole-tree chain itself; keep near levels below the switch error.
        if flatness >= output.switch_error {
            continue;
        }
        // A 660-face needle twig simplified to ~140 faces has lost most of its
        // needles without ever reaching 24 faces (T42: spruce mid range at
        // -47% coverage). Any level at or below a quarter of the detailed
        // prototype is treated as gutted.
        let limit =
            SPRAY_OVERRIDE_MAX_TRIANGLES.max(first.triangle_count / SPRAY_OVERRIDE_FRACTION);
        for id in mesh.first_lod..mesh.first_lod + mesh.lod_count {
            let lod = &data.lods[id as usize];
            if lod.level == 0 || lod.triangle_count > limit {
                continue;
            }
            append(
                output,
                &quads,
                id,
                lod.level,
                lod.geometric_error.max(flatness),
            )?;
        }
    }
    Ok(())
}

// The remaining face count determines *which* leaf cards survive. Preserve
// that allocation when protecting the trunk, even if an edge collapse removes
// two triangles and slightly undershoots the wood budget.
fn simplify_scaffold(
    group: &[Triangle],
    target: usize,
    base_height: Option<f32>,
) -> Result<(Vec<Triangle>, f32, usize)> {
    let (reduced, error) = simplify_bark(group, target, None)?;
    let reserved = reduced.len();
    if base_height.is_some() && reserved < group.len() {
        let (rooted, error) = simplify_bark(group, reserved, base_height)?;
        return Ok((rooted, error, reserved));
    }
    Ok((reduced, error, reserved))
}

fn simplify_bark(
    group: &[Triangle],
    target: usize,
    base_height: Option<f32>,
) -> Result<(Vec<Triangle>, f32)> {
    let mut materials = std::collections::BTreeMap::<u32, Vec<Triangle>>::new();
    for triangle in group {
        let material = triangle[0].material;
        if triangle.iter().any(|v| v.material != material) {
            bail!("source bark triangle crosses materials");
        }
        materials.entry(material).or_default().push(*triangle);
    }
    if materials.len() <= 1 {
        return simplify_bark_material(group, target, base_height);
    }
    if target < materials.len() {
        if base_height.is_some() {
            bail!("rooted scaffold budget is smaller than its material count");
        }
        return Ok(representatives(group, target));
    }
    let mut result = Vec::new();
    let mut error = 0.0f32;
    let mut remaining = target;
    let mut groups_left = materials.len();
    for material in materials.values() {
        groups_left -= 1;
        let budget = (target * material.len() / group.len())
            .max(1)
            .min(remaining.saturating_sub(groups_left));
        let (triangles, e) = simplify_bark_material(material, budget, base_height)?;
        remaining -= triangles.len();
        result.extend(triangles);
        error = error.max(e);
    }
    Ok((result, error))
}

fn simplify_bark_material(
    group: &[Triangle],
    target: usize,
    base_height: Option<f32>,
) -> Result<(Vec<Triangle>, f32)> {
    if target >= group.len() {
        return Ok((group.to_vec(), 0.0));
    }
    let vertices: Vec<Vertex> = group.iter().flatten().copied().collect();
    // Restore shared edges for collapse while preserving authored UV/normal seams.
    let (vertices, indices) = if base_height.is_some() {
        let (count, remap) = meshopt::generate_vertex_remap(&vertices, None);
        (
            meshopt::remap_vertex_buffer(&vertices, count, &remap),
            remap,
        )
    } else {
        let indices = (0..vertices.len() as u32).collect();
        (vertices, indices)
    };
    let positions: Vec<_> = vertices.iter().map(|v| v.position).collect();
    let adapter = vertex_adapter(&positions)?;
    let mut error = 0.0;
    let simplified = if let Some(z) = base_height {
        // Keep the entire face crossing the upper edge of the protected band.
        // Moving its upper corner changes the slope and UVs of the root flare.
        let mut locks = vec![false; vertices.len()];
        for face in indices.as_chunks::<3>().0 {
            if face.iter().any(|&i| positions[i as usize][2] <= z) {
                for &i in face {
                    locks[i as usize] = true;
                }
            }
        }
        let uvs: Vec<_> = vertices.iter().flat_map(|v| v.uv).collect();
        simplify_with_attributes_and_locks(
            &indices,
            &adapter,
            &uvs,
            &[0.35, 0.35],
            size_of::<[f32; 2]>(),
            &locks,
            target * 3,
            f32::MAX,
            SimplifyOptions::Permissive,
            Some(&mut error),
        )
    } else {
        meshopt::simplify_sloppy(&indices, &adapter, target * 3, 1.0, Some(&mut error))
    };
    let result: Vec<Triangle> = simplified
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| std::array::from_fn(|i| vertices[t[i] as usize]))
        .collect();
    if base_height.is_some() && (result.is_empty() || result.len() > target) {
        bail!("locked bark base cannot fit its {target}-triangle budget");
    }
    if base_height.is_none() && result.len() < target.div_ceil(2) {
        // Sloppy grids can erase thin twig surfaces; keep distributed facets.
        return Ok(representatives(group, target));
    }
    Ok((result, error * meshopt::simplify_scale(&adapter)))
}

fn center(t: &Triangle) -> [f32; 3] {
    std::array::from_fn(|a| (t[0].position[a] + t[1].position[a] + t[2].position[a]) / 3.0)
}
fn sort_spatial(tris: &mut [Triangle], min: [f32; 3], max: [f32; 3]) {
    tris.sort_by_cached_key(|tri| {
        let p = center(tri);
        let q: [u32; 3] = std::array::from_fn(|a| {
            (((p[a] - min[a]) / (max[a] - min[a]).max(1e-6)).clamp(0.0, 1.0) * 1023.0) as u32
        });
        let mut code = 0u32;
        for bit in 0..10 {
            for (axis, v) in q.iter().enumerate() {
                code |= ((v >> bit) & 1) << (bit * 3 + axis);
            }
        }
        code
    });
}

// Each spatial leaf cluster retains an intact textured representative card.
// The coverage pass expands its area, rather than remapping/deforming its UVs.
fn representatives(group: &[Triangle], target: usize) -> (Vec<Triangle>, f32) {
    let mut result = Vec::with_capacity(target);
    for i in 0..target {
        let chunk = &group[i * group.len() / target..(i + 1) * group.len() / target];
        let representative = chunk[chunk.len() / 2];
        result.push(representative);
    }
    let error = nearest_error(group, &result);
    (result, error)
}

// Morton order has spatial discontinuities. Error must use the nearest retained
// surface, not the representative of an arbitrary contiguous sort partition.
// Distance to a retained triangle centroid conservatively bounds distance to
// that surface; a small median-split kd-tree makes the all-vertex query bounded.
fn nearest_error(source: &[Triangle], selected: &[Triangle]) -> f32 {
    struct Node {
        point: [f32; 3],
        axis: usize,
        left: Option<usize>,
        right: Option<usize>,
    }
    fn build(points: &mut [[f32; 3]], depth: usize, nodes: &mut Vec<Node>) -> Option<usize> {
        if points.is_empty() {
            return None;
        }
        let axis = depth % 3;
        let mid = points.len() / 2;
        points.select_nth_unstable_by(mid, |a, b| a[axis].total_cmp(&b[axis]));
        let point = points[mid];
        let id = nodes.len();
        nodes.push(Node {
            point,
            axis,
            left: None,
            right: None,
        });
        let (left, right) = points.split_at_mut(mid);
        let l = build(left, depth + 1, nodes);
        let r = build(&mut right[1..], depth + 1, nodes);
        nodes[id].left = l;
        nodes[id].right = r;
        Some(id)
    }
    fn query(nodes: &[Node], id: Option<usize>, p: [f32; 3], best: &mut f32) {
        let Some(id) = id else {
            return;
        };
        let n = &nodes[id];
        *best = best.min(p.iter().zip(n.point).map(|(a, b)| (a - b).powi(2)).sum());
        let delta = p[n.axis] - n.point[n.axis];
        let (first, second) = if delta < 0.0 {
            (n.left, n.right)
        } else {
            (n.right, n.left)
        };
        query(nodes, first, p, best);
        if delta * delta < *best {
            query(nodes, second, p, best);
        }
    }
    let mut points: Vec<_> = selected.iter().map(center).collect();
    let mut nodes = Vec::with_capacity(points.len());
    let root = build(&mut points, 0, &mut nodes);
    let mut error = 0.0f32;
    for v in source.iter().flatten() {
        let mut distance = f32::MAX;
        query(&nodes, root, v.position, &mut distance);
        error = error.max(distance);
    }
    error.sqrt()
}

fn append(
    out: &mut GeometryWriteData,
    triangles: &[Triangle],
    source_lod: u32,
    level: u32,
    error: f32,
) -> Result<()> {
    if triangles.is_empty() {
        bail!("empty merged LOD");
    }
    let mut bounds = Bounds::empty();
    let mut uv_min = [f32::INFINITY; 2];
    let mut uv_max = [f32::NEG_INFINITY; 2];
    for tri in triangles {
        for v in tri {
            bounds.include(v.position);
            for a in 0..2 {
                uv_min[a] = uv_min[a].min(v.uv[a]);
                uv_max[a] = uv_max[a].max(v.uv[a]);
            }
        }
    }
    let ps = std::array::from_fn(|a| (bounds.max[a] - bounds.min[a]) / 65535.0);
    let us = std::array::from_fn(|a| (uv_max[a] - uv_min[a]) / 65535.0);
    let fv = u32::try_from(out.vertices.len())?;
    let fi = u32::try_from(out.indices.len())?;
    for tri in triangles {
        for v in tri {
            out.indices.push(out.vertices.len() as u32);
            let authored = if v.tangent == [0.0; 3] {
                [1.0, 0.0, 0.0]
            } else {
                v.tangent
            };
            let tangent =
                orthogonal_tangent([authored[0], authored[1], authored[2], 1.0], v.normal);
            out.vertices.push(GeometryVertex {
                packed: PackedVertex {
                    position: std::array::from_fn(|a| {
                        quantize(v.position[a], bounds.min[a], ps[a])
                    }),
                    normal_oct: oct_encode(v.normal),
                    tangent_oct: oct_encode([tangent[0], tangent[1], tangent[2]]),
                    uv: std::array::from_fn(|a| quantize(v.uv[a], uv_min[a], us[a])),
                    wind_radial: if v.tangent_sign < 0.0 { 128 } else { 0 },
                    wind_height: 0,
                },
                material_id: v.material,
            });
        }
    }
    out.lods.push(GeometryLod {
        source_lod,
        level,
        first_vertex: fv,
        vertex_count: out.vertices.len() as u32 - fv,
        first_index: fi,
        index_count: out.indices.len() as u32 - fi,
        geometric_error: error,
        coverage_scale: 1.0,
        position_min: bounds.min,
        position_scale: ps,
        uv_min,
        uv_scale: us,
        bounding_sphere: bounds_sphere(bounds),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytemuck::Zeroable;

    #[test]
    fn overlapping_bark_materials_keep_triangle_boundaries() {
        let vertex = |position, material| Vertex {
            position,
            material,
            normal: [0.0, 0.0, 1.0],
            uv: [0.0; 2],
            tangent: [0.0; 3],
            tangent_sign: 1.0,
        };
        let mut group = Vec::new();
        for material in [0, 1] {
            for i in 0..100 {
                let x = (i % 10) as f32;
                let y = (i / 10) as f32;
                group.push([
                    vertex([x, y, 0.0], material),
                    vertex([x + 1.0, y, 0.0], material),
                    vertex([x, y + 1.0, 0.0], material),
                ]);
            }
        }
        let (reduced, _) = simplify_bark(&group, 40, None).unwrap();
        assert!(!reduced.is_empty() && reduced.len() <= 40);
        assert!(
            reduced
                .iter()
                .all(|tri| tri.iter().all(|v| v.material == tri[0].material))
        );
        assert!(reduced.iter().any(|tri| tri[0].material == 0));
        assert!(reduced.iter().any(|tri| tri[0].material == 1));
    }

    #[test]
    fn geometric_error_uses_nearest_retained_surface_across_sort_partitions() {
        let vertex = |p| Vertex {
            position: p,
            normal: [0.0, 0.0, 1.0],
            uv: [0.0; 2],
            material: 0,
            tangent: [0.0; 3],
            tangent_sign: 1.0,
        };
        let a = [
            vertex([0.0, 0.0, 0.0]),
            vertex([0.1, 0.0, 0.0]),
            vertex([0.0, 0.1, 0.0]),
        ];
        let b = a.map(|mut v| {
            v.position[0] += 100.0;
            v
        });
        assert!(nearest_error(&[a, b], &[b, a]) < 0.1);
    }

    #[test]
    fn streamed_instances_produce_bounded_single_mesh_lods() {
        let mut data = AssetWriteData {
            bounds_min: [0.0; 3],
            bounds_max: [65.0, 65.0, 1.0],
            ..Default::default()
        };
        data.vertices = vec![PackedVertex::zeroed(); 3];
        data.vertices[1].position = [u16::MAX, 0, 0];
        data.vertices[2].position = [0, u16::MAX, 0];
        data.indices = vec![0, 1, 2];
        data.materials = vec![MaterialRecord {
            flags: MATERIAL_LEAF,
            ..MaterialRecord::zeroed()
        }];
        data.meshes = vec![MeshRecord {
            vertex_count: 3,
            index_count: 3,
            lod_count: 1,
            prototype_id: 0,
            position_scale: [1.0 / 65535.0; 3],
            ..MeshRecord::zeroed()
        }];
        data.lods = vec![LodRecord {
            index_count: 3,
            triangle_count: 1,
            ..LodRecord::zeroed()
        }];
        data.meshes.push(MeshRecord {
            first_lod: 1,
            prototype_id: NO_PROTOTYPE,
            ..data.meshes[0]
        });
        data.lods.push(data.lods[0]);
        for i in 0..4096 {
            let mut transform = [0.0; 16];
            for a in 0..4 {
                transform[a * 5] = 1.0;
            }
            transform[12] = (i % 64) as f32;
            transform[13] = (i / 64) as f32;
            data.instances.push(InstanceRecord {
                prototype_id: 0,
                flags: 0,
                transform,
            });
        }
        let directory =
            std::env::temp_dir().join(format!("forest-whole-test-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let geometry = build(&data, &directory, &[], 0, default_whole_targets(), None).unwrap();
        assert_eq!(geometry.whole_lod_count, 4);
        for (lod, target) in geometry.lods.iter().zip([60000, 20000, 6000, 2000]) {
            assert_eq!(lod.source_lod, NO_SOURCE_LOD);
            assert!(lod.index_count / 3 <= target);
            assert!(lod.geometric_error.is_finite());
            let ids = &geometry.indices
                [lod.first_index as usize..(lod.first_index + lod.index_count) as usize];
            assert!(
                ids.iter()
                    .all(|i| *i >= lod.first_vertex && *i < lod.first_vertex + lod.vertex_count)
            );
            let root = &geometry.vertices[lod.first_vertex as usize..lod.first_vertex as usize + 3];
            for (vertex, expected) in
                root.iter()
                    .zip([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
            {
                for (axis, value) in expected.iter().enumerate() {
                    let actual = lod.position_min[axis]
                        + f32::from(vertex.packed.position[axis]) * lod.position_scale[axis];
                    assert!((actual - value).abs() < 0.002);
                }
            }
        }
        assert!(
            geometry
                .lods
                .windows(2)
                .all(|p| p[0].geometric_error <= p[1].geometric_error)
        );

        // A realistic coarsest trunk must not consume 1800/2000 faces and
        // starve the crown. Keep the static geometry but reduce its budget.
        data.materials.push(MaterialRecord::zeroed());
        data.meshes[1].material_id = 1;
        data.lods[1].first_index = data.indices.len() as u32;
        for _ in 0..1800 {
            data.indices.extend([0, 1, 2]);
        }
        data.lods[1].index_count = 1800 * 3;
        data.lods[1].triangle_count = 1800;
        let branched = build(&data, &directory, &[], 0, default_whole_targets(), None).unwrap();
        let last = branched.lods.last().unwrap();
        let vertices = &branched.vertices
            [last.first_vertex as usize..(last.first_vertex + last.vertex_count) as usize];
        let bark_faces = vertices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|tri| tri[0].material_id == 1)
            .count();
        assert!(bark_faces > 0 && bark_faces <= 400);
        assert!(last.index_count / 3 > 1500);

        let mut sources: Vec<SourceMesh> = data
            .meshes
            .iter()
            .map(|mesh| SourceMesh {
                name: "authored-card-test".into(),
                material: mesh.material_id,
                prototype_id: mesh.prototype_id,
                projected_tiers: None,
                leaf_cards: Vec::new(),
                vertex_offset: 0,
                vertex_count: 0,
                index_offset: 0,
                index_count: 0,
                triangles: 0,
            })
            .collect();
        sources[0].leaf_cards.push(SourceLeafCard {
            points: [
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
            ],
            uvs: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        });
        let grouped = build(
            &data,
            &directory,
            &sources,
            4000,
            default_whole_targets(),
            None,
        )
        .unwrap();
        assert_eq!(grouped.lods.last().unwrap().index_count / 3, 4000);
        let authored = build(
            &data,
            &directory,
            &sources,
            0,
            default_whole_targets(),
            None,
        )
        .unwrap();
        let last = authored.lods.last().unwrap();
        assert!(last.index_count / 3 <= 2000);
        let vertices = &authored.vertices
            [last.first_vertex as usize..(last.first_vertex + last.vertex_count) as usize];
        let leaf: Vec<_> = vertices.iter().filter(|v| v.material_id == 0).collect();
        assert!(!leaf.is_empty() && leaf.len() % 6 == 0);
        for pair in leaf.as_chunks::<6>().0 {
            assert_eq!(pair[0].packed.uv, pair[3].packed.uv);
            assert_eq!(pair[2].packed.uv, pair[4].packed.uv);
            assert_ne!(pair[0].packed.uv, pair[2].packed.uv);
        }
        assert_eq!(data.instances.len(), 4096); // near geometry stays instanced
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn single_spray_card_replaces_coarse_prototype_levels_only() {
        let mut data = AssetWriteData {
            bounds_max: [1.0; 3],
            ..Default::default()
        };
        data.vertices = vec![PackedVertex::zeroed(); 3];
        data.vertices[1].position = [u16::MAX, 0, 0];
        // 0.1 m off the card plane: the override error must cover it.
        data.vertices[2].position = [0, u16::MAX, 6554];
        data.indices = vec![0, 1, 2, 0, 1, 2];
        data.materials = vec![MaterialRecord {
            flags: MATERIAL_LEAF,
            ..MaterialRecord::zeroed()
        }];
        data.meshes = vec![MeshRecord {
            vertex_count: 3,
            index_count: 3,
            lod_count: 3,
            prototype_id: 0,
            position_scale: [1.0 / 65535.0; 3],
            ..MeshRecord::zeroed()
        }];
        let level = |level, triangles, error| LodRecord {
            first_index: 0,
            index_count: 3,
            triangle_count: triangles,
            level,
            geometric_error: error,
            ..LodRecord::zeroed()
        };
        // Level 1 is still detailed (> 24 faces); level 2 is a gutted spray.
        data.lods = vec![level(0, 240, 0.0), level(1, 120, 0.002), level(2, 6, 0.04)];
        let mut transform = [0.0; 16];
        for a in 0..4 {
            transform[a * 5] = 1.0;
        }
        data.instances.push(InstanceRecord {
            prototype_id: 0,
            flags: 0,
            transform,
        });
        let card = SourceLeafCard {
            points: [
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
            ],
            uvs: [[0.5, 0.0], [1.0, 0.0], [1.0, 1.0], [0.5, 1.0]],
        };
        let source = |cards: Vec<SourceLeafCard>| SourceMesh {
            name: "spray".into(),
            material: 0,
            prototype_id: 0,
            projected_tiers: None,
            leaf_cards: cards,
            vertex_offset: 0,
            vertex_count: 0,
            index_offset: 0,
            index_count: 0,
            triangles: 0,
        };
        let directory =
            std::env::temp_dir().join(format!("forest-spray-test-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let spray = build(
            &data,
            &directory,
            &[source(vec![card.clone()])],
            0,
            default_whole_targets(),
            None,
        )
        .unwrap();
        let overrides: Vec<_> = spray
            .lods
            .iter()
            .filter(|l| l.source_lod != NO_SOURCE_LOD)
            .collect();
        assert_eq!(overrides.len(), 1);
        let o = overrides[0];
        assert_eq!((o.source_lod, o.level, o.index_count), (2, 2, 6));
        assert!(o.geometric_error >= 0.099); // flatness 0.1 m > original 0.04
        // Card-space normal maps need the +U tangent, not the world-X default.
        let v = &spray.vertices[o.first_vertex as usize];
        let t = v.packed.tangent_oct;
        assert!(t[0] > 32000 && t[1].abs() < 100, "tangent {t:?}");

        // Per-leaf authored cards are not spray cards: no overrides.
        let leaves = build(
            &data,
            &directory,
            &[source(vec![card.clone(), card.clone(), card])],
            0,
            default_whole_targets(),
            None,
        )
        .unwrap();
        assert!(leaves.lods.iter().all(|l| l.source_lod == NO_SOURCE_LOD));
        fs::remove_dir_all(directory).unwrap();
    }
}
