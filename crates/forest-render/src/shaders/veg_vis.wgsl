// ---- M7 Visibility Buffer rasterization & single-pass deferred vegetation shading (ADR 0014). ----
// Appended after FRAME_PRELUDE + VEG_COMMON + veg_draw.wgsl with `enable primitive_index;`.

const VIS_VALID_BIT: u32 = 0x80000000u;
const VIS_CLOD_BIT: u32 = 0x40000000u;
const VIS_FRONT_BIT: u32 = 0x20000000u;
const VIS_MASKED_BIT: u32 = 0x10000000u;
const VIS_PAYLOAD_MASK: u32 = 0x0fffffffu;

// VS->FS temporary flag bits stored in bits 28..29 of `id0` before FS packs `VIS_FRONT_BIT`/`VIS_MASKED_BIT`.
const VIS_VS_TRUNK_BUCKET: u32 = 0x10000000u;
const VIS_VS_EXEMPT_WOOD: u32 = 0x20000000u;

@group(2) @binding(0) var vis_buffer_tex: texture_2d<u32>;
@group(2) @binding(1) var<storage, read> vis_commands: array<DrawArgs>;
@group(2) @binding(2) var<storage, read> vis_indices: array<u32>;

struct VisPos {
    world: vec3<f32>,
    temporal: u32,
    vs_flags: u32,
    uv: vec2<f32>,
    material: u32,
};

struct VisOpaqueOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) id0: u32,
    @location(1) @interpolate(flat) id1: u32,
    @location(2) @interpolate(flat) temporal: u32,
    @location(3) dist: f32,
};

struct VisMaskedOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) id0: u32,
    @location(1) @interpolate(flat) id1: u32,
    @location(2) @interpolate(flat) temporal: u32,
    @location(3) dist: f32,
    @location(4) uv: vec2<f32>,
    @location(5) @interpolate(flat) material: u32,
};

fn pose_vis_resolved(
    v: VegVertex,
    p_in: vec3<f32>,
    instance: u32,
    keep_wood: u32,
    temporal_word: u32,
) -> VisPos {
    var p = p_in;
    let inst = instances[instance];
    let temporal = instance_temporal[instance];
    let a = assets[inst.asset];
    let pos = grounded_pos(inst, temporal);
    if (inst.tint & RIPARIAN_STONE) != 0u {
        let shape = near_stone_shape(inst.rank);
        let rotation = near_stone_rotation(inst.rank);
        p = rotation * (p * shape);
    }
    let h = max(a.height, 0.05);
    let scale = inst.scale;
    let mat_id = v.misc & 0xfffu;
    let mat = materials[mat_id];
    let leaf = (mat.flags & MAT_LEAF) != 0u;
    if a.layer == LAYER_TREE && !leaf && p.z < BUTTRESS_HEIGHT && (inst.tint & (1u << 27u)) == 0u {
        p = vec3<f32>(p.xy * buttress(p, inst.rank), p.z);
    }
    var p_now = wind_pose(p, h, a.layer, inst, pos, leaf, frame.exposure.z);
    if a.terrain_kind > 1.5 { p_now = p; }
    let world = pos + terrain_orient(rotate_z(p_now, inst.yaw), inst, a) * scale;
    let wood = !leaf && (keep_wood & 1u) != 0u;
    let vs_flags = select(0u, VIS_VS_TRUNK_BUCKET, (keep_wood & 2u) != 0u)
        | select(0u, VIS_VS_EXEMPT_WOOD, wood && a.layer == LAYER_TREE);
    var o: VisPos;
    o.world = world;
    o.temporal = temporal_word;
    o.vs_flags = vs_flags;
    o.uv = vec2<f32>(v.u, v.v);
    o.material = mat_id;
    return o;
}

fn pose_vis_indexed(vid: u32, iid: u32, cmd_id: u32) -> VisPos {
    let info = draw_info[cmd_id];
    let v = vertices[vid];
    var outer = info.visible_first + iid;
    var p = vec3<f32>(v.px, v.py, v.pz);
    if info.inner_first != 0u {
        let inner = inner_transforms[info.inner_first + iid % info.inner_count];
        outer = info.visible_first + iid / info.inner_count;
        p = (inner.transform * vec4<f32>(p, 1.0)).xyz;
    }
    let instance = visible[outer];
    let inst = instances[instance];
    let temporal = instance_temporal[instance];
    let a = assets[inst.asset];
    let trunk = a.voxel_bucket != INVALID && info.bucket == a.voxel_bucket + 4u;
    let keep_wood = select(0u, 1u, decode_oct(inst.terrain_normal).z < 0.65) | select(0u, 2u, trunk);
    let temp = temporal.x | (select(0u, 1u, info.bucket - a.bucket_base != temporal.y) << 31u);
    return pose_vis_resolved(v, p, instance, keep_wood, temp);
}

@vertex
fn vs_vis_opaque(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
    @builtin(draw_index) draw: u32,
) -> VisOpaqueOut {
    let cmd_id = dp.command_base.x + draw;
    let vp = pose_vis_indexed(vid, iid, cmd_id);
    let payload = (cmd_id & 0xffffu) | ((iid & 0xfffu) << 16u);
    var o: VisOpaqueOut;
    o.pos = frame.view_proj * vec4<f32>(vp.world, 1.0);
    o.id0 = payload | vp.vs_flags;
    o.id1 = (iid >> 12u) & 0xfffu;
    o.temporal = vp.temporal;
    o.dist = distance(frame.camera_pos.xyz, vp.world);
    return o;
}

@vertex
fn vs_vis_clod(
    @builtin(vertex_index) local_v: u32,
    @builtin(instance_index) cid: u32,
) -> VisOpaqueOut {
    let clod_slot = dp.command_base.y + cid;
    let pair = visible_clusters[clod_slot];
    let cl = clod_clusters[pair.y];
    let tri_count = cl.tri_offset_count >> 24u;
    if local_v >= tri_count * 3u {
        var empty: VisOpaqueOut;
        empty.pos = vec4<f32>(2.0, 2.0, 2.0, 0.0);
        return empty;
    }
    let first_tri = cl.tri_offset_count & 0x00ffffffu;
    let byte_idx = first_tri * 3u + local_v;
    let local_vid = (clod_triangles[byte_idx >> 2u] >> ((byte_idx & 3u) * 8u)) & 0xffu;
    let vid = clod_vertices[cl.first_vertex + local_vid];
    let instance = pair.x & 0x3fffffffu;
    let xfade_mode = pair.x >> 30u;
    let v = vertices[vid];
    let p = vec3<f32>(v.px, v.py, v.pz);
    let temporal = instance_temporal[instance];
    let inst = instances[instance];
    let keep_wood = select(0u, 1u, decode_oct(inst.terrain_normal).z < 0.65);
    var temp = temporal.x;
    if xfade_mode == 2u {
        temp = temp | (1u << 31u);
    } else {
        temp = (temp & 0x403fffffu) | (255u << 22u);
    }
    let vp = pose_vis_resolved(v, p, instance, keep_wood, temp);
    var o: VisOpaqueOut;
    o.pos = frame.view_proj * vec4<f32>(vp.world, 1.0);
    o.id0 = VIS_CLOD_BIT | (clod_slot & VIS_PAYLOAD_MASK) | vp.vs_flags;
    o.id1 = local_v / 3u;
    o.temporal = vp.temporal;
    o.dist = distance(frame.camera_pos.xyz, vp.world);
    return o;
}

@vertex
fn vs_vis_masked(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
    @builtin(draw_index) draw: u32,
) -> VisMaskedOut {
    let cmd_id = dp.command_base.x + draw;
    let vp = pose_vis_indexed(vid, iid, cmd_id);
    let payload = (cmd_id & 0xffffu) | ((iid & 0xfffu) << 16u);
    var o: VisMaskedOut;
    o.pos = frame.view_proj * vec4<f32>(vp.world, 1.0);
    o.id0 = payload | vp.vs_flags;
    o.id1 = (iid >> 12u) & 0xfffu;
    o.temporal = vp.temporal;
    o.dist = distance(frame.camera_pos.xyz, vp.world);
    o.uv = vp.uv;
    o.material = vp.material;
    return o;
}

fn temporal_coverage_slim(
    pixel: vec2<f32>,
    temporal_word: u32,
    dist: f32,
    is_trunk_bucket: bool,
    exempt_wood: bool,
) {
    let visibility = f32(temporal_word & 63u) / 63.0;
    let geometry = f32((temporal_word >> 6u) & 255u) / 255.0;
    let coarse = f32((temporal_word >> 22u) & 255u) / 255.0;
    if visibility < 1.0 && representation_noise(pixel) >= visibility { discard; }
    if is_trunk_bucket {
        if representation_noise(pixel) < smoothstep(650.0, 900.0, dist) { discard; }
    } else if (temporal_word >> 31u) != 0u {
        if coarse >= 0.99999 || (coarse > 0.0 && representation_noise(pixel + vec2<f32>(313.0, 211.0)) < coarse) { discard; }
    } else if coarse < 0.99999 {
        if coarse <= 0.0 || representation_noise(pixel + vec2<f32>(313.0, 211.0)) >= coarse { discard; }
    }
    if (temporal_word & (1u << 30u)) != 0u && geometry > 0.0 && !exempt_wood {
        if geometry >= 1.0 || representation_noise(pixel) < geometry { discard; }
    }
}

@fragment
fn fs_vis_opaque(
    in: VisOpaqueOut,
    @builtin(front_facing) front: bool,
    @builtin(primitive_index) prim: u32,
) -> @location(0) vec2<u32> {
    temporal_coverage_slim(
        in.pos.xy,
        in.temporal,
        in.dist,
        (in.id0 & VIS_VS_TRUNK_BUCKET) != 0u,
        (in.id0 & VIS_VS_EXEMPT_WOOD) != 0u,
    );
    let out_x = VIS_VALID_BIT
        | (in.id0 & VIS_PAYLOAD_MASK)
        | select(0u, VIS_FRONT_BIT, front);
    let out_y = (in.id1 & 0xfffu) | (prim << 12u);
    return vec2<u32>(out_x, out_y);
}

@fragment
fn fs_vis_clod(
    in: VisOpaqueOut,
    @builtin(front_facing) front: bool,
) -> @location(0) vec2<u32> {
    temporal_coverage_slim(
        in.pos.xy,
        in.temporal,
        in.dist,
        (in.id0 & VIS_VS_TRUNK_BUCKET) != 0u,
        (in.id0 & VIS_VS_EXEMPT_WOOD) != 0u,
    );
    let out_x = VIS_VALID_BIT
        | VIS_CLOD_BIT
        | (in.id0 & VIS_PAYLOAD_MASK)
        | select(0u, VIS_FRONT_BIT, front);
    return vec2<u32>(out_x, in.id1);
}

@fragment
fn fs_vis_masked(
    in: VisMaskedOut,
    @builtin(front_facing) front: bool,
    @builtin(primitive_index) prim: u32,
) -> @location(0) vec2<u32> {
    temporal_coverage_slim(
        in.pos.xy,
        in.temporal,
        in.dist,
        (in.id0 & VIS_VS_TRUNK_BUCKET) != 0u,
        (in.id0 & VIS_VS_EXEMPT_WOOD) != 0u,
    );
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    let mat = materials[in.material];
    var alpha = mat.base_color.a;
    if mat.base_tex != INVALID {
        let size = vec2<f32>(textureDimensions(textures[mat.base_tex]));
        let footprint = max(length(dx * size), length(dy * size));
        let detail_maps = footprint < mix(4.5, 7.5, representation_noise(in.pos.xy + vec2<f32>(41.0, 17.0)));
        if detail_maps {
            alpha *= sample_tex(mat.base_tex, in.uv, dx, dy).a;
        } else {
            alpha *= textureSampleLevel(textures[mat.base_tex], tex_sampler, in.uv, log2(footprint) - 0.5).a;
        }
        if footprint < 0.75 {
            let cubic = sample_alpha_cubic(mat.base_tex, in.uv) * mat.base_color.a;
            alpha = mix(cubic, alpha, smoothstep(0.4, 0.75, footprint));
        }
    }
    let _cov = leaf_alpha_coverage(alpha, mat.alpha_cutoff, in.pos.xy, false);
    let out_x = VIS_VALID_BIT
        | VIS_MASKED_BIT
        | (in.id0 & VIS_PAYLOAD_MASK)
        | select(0u, VIS_FRONT_BIT, front);
    let out_y = (in.id1 & 0xfffu) | (prim << 12u);
    return vec2<u32>(out_x, out_y);
}

// ---- Fullscreen Deferred Vegetation Resolve Pass ----

@vertex
fn vs_vis_fullscreen(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

struct BaryDerivs {
    lam: vec3<f32>,
    lam_x: vec3<f32>,
    lam_y: vec3<f32>,
};

// Homogeneous 2D clip-space perspective-correct barycentrics and analytic screen-pixel neighbors.
// Works seamlessly even when foreground vertices straddle the near/camera plane `w <= 0`.
fn compute_barycentrics(c0: vec4<f32>, c1: vec4<f32>, c2: vec4<f32>, pixel: vec2<f32>) -> BaryDerivs {
    let v0 = vec3<f32>(c0.x, c0.y, c0.w);
    let v1 = vec3<f32>(c1.x, c1.y, c1.w);
    let v2 = vec3<f32>(c2.x, c2.y, c2.w);
    let row0 = cross(v1, v2);
    let row1 = cross(v2, v0);
    let row2 = cross(v0, v1);

    let nx = pixel.x * frame.resolution.z * 2.0 - 1.0;
    let ny = 1.0 - pixel.y * frame.resolution.w * 2.0;
    let dnx = 2.0 * frame.resolution.z;
    let dny = -2.0 * frame.resolution.w;

    let ray = vec3<f32>(nx, ny, 1.0);
    let u = vec3<f32>(dot(row0, ray), dot(row1, ray), dot(row2, ray));
    let du_dx = vec3<f32>(row0.x, row1.x, row2.x) * dnx;
    let du_dy = vec3<f32>(row0.y, row1.y, row2.y) * dny;

    var out: BaryDerivs;
    let denom = u.x + u.y + u.z;
    if abs(denom) > 1e-12 {
        let raw = clamp(u / denom, vec3<f32>(-0.25), vec3<f32>(1.25));
        out.lam = raw / max(raw.x + raw.y + raw.z, 1e-6);
    } else {
        out.lam = vec3<f32>(1.0 / 3.0);
    }

    let ux = u + du_dx;
    let denom_x = ux.x + ux.y + ux.z;
    if abs(denom_x) > 1e-12 {
        out.lam_x = ux / denom_x;
    } else {
        out.lam_x = out.lam;
    }

    let uy = u + du_dy;
    let denom_y = uy.x + uy.y + uy.z;
    if abs(denom_y) > 1e-12 {
        out.lam_y = uy / denom_y;
    } else {
        out.lam_y = out.lam;
    }
    return out;
}

@fragment
fn fs_vis_resolve(@builtin(position) frag_pos: vec4<f32>) -> GOut {
    let px = vec2<i32>(frag_pos.xy);
    let vis = textureLoad(vis_buffer_tex, px, 0).xy;
    if (vis.x & VIS_VALID_BIT) == 0u {
        discard;
    }
    let is_clod = (vis.x & VIS_CLOD_BIT) != 0u;
    let front = (vis.x & VIS_FRONT_BIT) != 0u;
    let masked = (vis.x & VIS_MASKED_BIT) != 0u;

    var p0: Posed;
    var p1: Posed;
    var p2: Posed;
    if is_clod {
        let clod_slot = vis.x & VIS_PAYLOAD_MASK;
        let tri = vis.y;
        let pair = visible_clusters[clod_slot];
        let cl = clod_clusters[pair.y];
        let first_tri = cl.tri_offset_count & 0x00ffffffu;
        let b0 = (first_tri + tri) * 3u;
        let b1 = b0 + 1u;
        let b2 = b0 + 2u;
        let lv0 = (clod_triangles[b0 >> 2u] >> ((b0 & 3u) * 8u)) & 0xffu;
        let lv1 = (clod_triangles[b1 >> 2u] >> ((b1 & 3u) * 8u)) & 0xffu;
        let lv2 = (clod_triangles[b2 >> 2u] >> ((b2 & 3u) * 8u)) & 0xffu;
        p0 = pose_clod_vert(clod_vertices[cl.first_vertex + lv0], pair);
        p1 = pose_clod_vert(clod_vertices[cl.first_vertex + lv1], pair);
        p2 = pose_clod_vert(clod_vertices[cl.first_vertex + lv2], pair);
    } else {
        let cmd_id = vis.x & 0xffffu;
        let iid = ((vis.x >> 16u) & 0xfffu) | ((vis.y & 0xfffu) << 12u);
        let prim = vis.y >> 12u;
        let first_idx = vis_commands[cmd_id].first_index + prim * 3u;
        let vid0 = vis_indices[first_idx];
        let vid1 = vis_indices[first_idx + 1u];
        let vid2 = vis_indices[first_idx + 2u];
        p0 = pose_cmd(vid0, iid, cmd_id);
        p1 = pose_cmd(vid1, iid, cmd_id);
        p2 = pose_cmd(vid2, iid, cmd_id);
    }

    let c0 = frame.view_proj * vec4<f32>(p0.world, 1.0);
    let c1 = frame.view_proj * vec4<f32>(p1.world, 1.0);
    let c2 = frame.view_proj * vec4<f32>(p2.world, 1.0);
    let b = compute_barycentrics(c0, c1, c2, frag_pos.xy);
    let lam = b.lam;

    var interp: VsOut;
    interp.pos = frag_pos;
    interp.world = p0.world * lam.x + p1.world * lam.y + p2.world * lam.z;
    interp.normal = p0.normal * lam.x + p1.normal * lam.y + p2.normal * lam.z;
    interp.tangent = p0.tangent * lam.x + p1.tangent * lam.y + p2.tangent * lam.z;
    interp.uv = p0.uv * lam.x + p1.uv * lam.y + p2.uv * lam.z;
    interp.material = p0.material;
    interp.tint = p0.tint;
    interp.crown = p0.crown * lam.x + p1.crown * lam.y + p2.crown * lam.z;
    interp.layer = p0.layer;
    interp.world_prev = p0.world_prev * lam.x + p1.world_prev * lam.y + p2.world_prev * lam.z;
    interp.sphere = p0.sphere * lam.x + p1.sphere * lam.y + p2.sphere * lam.z;
    interp.temporal = p0.temporal;
    interp.lod = p0.lod;
    interp.keep_wood = p0.keep_wood;

    let uv_x = p0.uv * b.lam_x.x + p1.uv * b.lam_x.y + p2.uv * b.lam_x.z;
    let uv_y = p0.uv * b.lam_y.x + p1.uv * b.lam_y.y + p2.uv * b.lam_y.z;
    let uv_dx = uv_x - interp.uv;
    let uv_dy = uv_y - interp.uv;

    let w_x = p0.world * b.lam_x.x + p1.world * b.lam_x.y + p2.world * b.lam_x.z;
    let w_y = p0.world * b.lam_y.x + p1.world * b.lam_y.y + p2.world * b.lam_y.z;
    let fw_world = abs(w_x - interp.world) + abs(w_y - interp.world);

    let n_c = normalize(interp.normal);
    let n_x = normalize(p0.normal * b.lam_x.x + p1.normal * b.lam_x.y + p2.normal * b.lam_x.z);
    let n_y = normalize(p0.normal * b.lam_y.x + p1.normal * b.lam_y.y + p2.normal * b.lam_y.z);
    let fw_norm = abs(n_x - n_c) + abs(n_y - n_c);

    return shade_core(interp, front, uv_dx, uv_dy, fw_world, fw_norm, masked, false, false);
}
