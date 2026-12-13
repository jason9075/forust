// ---- 植被繪製：vertex pulling、風、葉片 / 樹皮著色。前面接 FRAME_PRELUDE + veg_common。----
// TEXTURE_COUNT 在建立 module 時代換成實際貼圖數。

const MAT_ALPHA_TEST: u32 = 1u;
const MAT_LEAF: u32 = 4u;
const MAT_BARK: u32 = 8u;
const MAT_SUBSURFACE: u32 = 16u;
const MAT_WIND: u32 = 32u;

struct DrawPass {
    fade: vec4<f32>,      // x,y 林下淡出；z,w 地被淡出（公尺）
    wind: vec4<f32>,      // xy 風向，z 強度，w tree_max_distance
    command_base:vec4<u32>,
    shadow_fade:vec4<f32>,
};

@group(1) @binding(0) var<storage, read> vertices: array<VegVertex>;
@group(1) @binding(1) var<storage, read> instances: array<VegInstance>;
@group(1) @binding(2) var<storage, read> visible: array<u32>;
@group(1) @binding(3) var<storage, read> materials: array<VegMaterial>;
@group(1) @binding(4) var<storage, read> assets: array<VegAsset>;
@group(1) @binding(5) var textures: binding_array<texture_2d<f32>, TEXTURE_COUNT>;
@group(1) @binding(6) var tex_sampler: sampler;
@group(1) @binding(7) var<storage, read> dp: DrawPass;
@group(1) @binding(8) var<storage,read> draw_info:array<DrawInfo>;
@group(1) @binding(9) var<storage,read> inner_transforms:array<InnerTransform>;
@group(1) @binding(12) var<storage,read> instance_temporal:array<vec4<u32>>;

@group(1) @binding(13) var stone_bed:texture_2d<f32>;
@group(1) @binding(14) var stone_water:texture_2d<f32>;
@group(1) @binding(15) var<storage,read> clod_clusters:array<ClodCluster>;
@group(1) @binding(16) var<storage,read> clod_vertices:array<u32>;
@group(1) @binding(17) var<storage,read> clod_triangles:array<u32>;
@group(1) @binding(18) var<storage,read> visible_clusters:array<vec2<u32>>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) @interpolate(flat) material: u32,
    @location(5) @interpolate(flat) tint: u32,
    @location(6) crown: vec2<f32>,   // x 相對高度，y 相對樹冠半徑
    @location(7) @interpolate(flat) layer: u32,
    @location(8) world_prev: vec3<f32>,
    @location(9) sphere: vec3<f32>,
    @location(10) @interpolate(flat) temporal:u32,
    @location(11) @interpolate(flat) lod:u32,
    @location(12) @interpolate(flat) keep_wood:u32,
};

struct Posed {
    world: vec3<f32>,
    world_prev: vec3<f32>,
    temporal:u32,
    lod:u32,
    keep_wood:u32,
    normal: vec3<f32>,
    tangent: vec4<f32>,
    crown: vec2<f32>,
    material: u32,
    tint: u32,
    layer: u32,
    uv: vec2<f32>,
    sphere: vec3<f32>,
};

// 板根：喬木樹幹最下面一段向外張開成幾道根肋（每棵的道數與方位不同），伸進土裡。
// 只移動樹幹基部的頂點，主 pass 與陰影 pass 共用；形狀只由資產座標與逐棵隨機數決定，
// 不隨相機距離改變。回傳 xy 的放大倍數。
const BUTTRESS_HEIGHT: f32 = 1.5;
fn buttress(p: vec3<f32>, rank: f32) -> f32 {
    let k = clamp(1.0 - p.z / BUTTRESS_HEIGHT, 0.0, 1.0);
    if k <= 0.0 { return 1.0; }
    let lobes = 3.0 + floor(fract(rank * 7.31) * 3.0);
    let ridge = pow(0.5 + 0.5 * cos(atan2(p.y, p.x) * lobes + rank * 31.0), 3.0);
    let size = 0.5 + fract(rank * 13.7);
    // 根肋伸出去的長度是公尺（幾十公分），不是樹幹半徑的倍數：粗大的針葉樹幹不會長出三公尺的裙擺。
    let r = max(length(p.xy), 1e-3);
    let reach = min(k * k * k * size * (0.06 + 0.42 * ridge), r * 1.5);
    return (r + reach) / r;
}

// Wind is a rigid rotation about the asset base. The old height-dependent
// shear (and a height-dependent angle) stretches oblique branches and cards.
// Keep the former tip excursion and frequencies; one angle per plant preserves
// every section's dimensions. xy = local wind axis, z/w = sin/cos(angle).
fn wind_rotation(h: f32, layer: u32, inst: VegInstance, pos: vec3<f32>, time: f32) -> vec4<f32> {
    let ph = inst.rank * 6.2831853;
    let strength = dp.wind.z;
    let gust = 0.6 + 0.4 * sin(time * 0.37 + pos.x * 0.013 + pos.y * 0.011);
    var bend_amp = 0.010 * h;
    if layer == LAYER_GROUND { bend_amp = 0.12 * h; }
    else if layer == LAYER_UNDERSTORY { bend_amp = 0.05 * h; }
    let sway = (sin(time * 0.9 + ph) * 0.7 + sin(time * 2.3 + ph * 1.7) * 0.3) * gust * strength;
    let local_wind = rotate_z(vec3<f32>(dp.wind.xy, 0.0), -inst.yaw).xy;
    let wind_len = length(local_wind);
    let theta = wind_len * bend_amp * strength * (0.6 + sway) / max(h, 0.1);
    return vec4<f32>(local_wind / max(wind_len, 1e-5), sin(theta), cos(theta));
}
fn wind_vector(v: vec3<f32>, rotation: vec4<f32>) -> vec3<f32> {
    // Exact identity also keeps the established --no-wind temporal captures.
    if rotation.z == 0.0 && rotation.w == 1.0 { return v; }
    let along = dot(v.xy, rotation.xy);
    let side = v.xy - rotation.xy * along;
    return vec3<f32>(side + rotation.xy * (along * rotation.w + v.z * rotation.z),
                     v.z * rotation.w - along * rotation.z);
}
// No per-leaf identity/pivot exists in the accepted baked format. Use a
// coherent leaf cohort per plant, rather than inventing IDs by quantizing
// position: that splits cards and changes phase between their vertices/LODs.
fn wind_pose(p0: vec3<f32>, h: f32, layer: u32, inst: VegInstance, pos: vec3<f32>, leaf: bool, time: f32) -> vec3<f32> {
    var p = wind_vector(p0, wind_rotation(h, layer, inst, pos, time));
    if leaf {
        let ph = inst.rank * 6.2831853;
        let gust = 0.6 + 0.4 * sin(time * 0.37 + pos.x * 0.013 + pos.y * 0.011);
        let local_wind = rotate_z(vec3<f32>(dp.wind.xy, 0.0), -inst.yaw).xy;
        let direction = local_wind / max(length(local_wind), 1e-5);
        let flutter = sin(time * 7.3 + ph) * 0.025 * dp.wind.z * gust;
        p += vec3<f32>(direction * 0.8, 0.6) * flutter;
    }
    return p;
}

fn grounded_pos(inst: VegInstance, metadata: vec4<u32>) -> vec3<f32> {
    return vec3<f32>(inst.px,inst.py,inst.pz+bitcast<f32>(metadata.z));
}

fn pose_resolved(
    v: VegVertex,
    p_in: vec3<f32>,
    n_in: vec3<f32>,
    t_in: vec3<f32>,
    instance: u32,
    lod: u32,
    keep_wood: u32,
    temporal_word: u32,
) -> Posed {
    var p = p_in;
    var n = n_in;
    var t = t_in;
    let inst = instances[instance];
    let temporal = instance_temporal[instance];
    let a = assets[inst.asset];
    let pos = grounded_pos(inst,temporal);
    if (inst.tint & RIPARIAN_STONE)!=0u {
        let shape=near_stone_shape(inst.rank);
        let rotation=near_stone_rotation(inst.rank);
        p=rotation*(p*shape);
        n=normalize(rotation*(n/shape));
        t=normalize(rotation*(t*shape));
        t=normalize(t-n*dot(n,t));
    }

    let h = max(a.height, 0.05);
    let hrel = clamp(p.z / h, 0.0, 1.0);
    let rrel = clamp(length(p.xy) / max(a.crown_radius, 0.05), 0.0, 1.5);

    let scale = inst.scale;

    let mat = materials[v.misc & 0xfffu];
    // Binary leaf membership: the old radial vertex weights stretched a
    // single card even with a constant flutter phase.
    let leaf = (mat.flags & MAT_LEAF) != 0u;
    if a.layer == LAYER_TREE && !leaf && p.z < BUTTRESS_HEIGHT && (inst.tint & (1u << 27u)) == 0u {
        p = vec3<f32>(p.xy * buttress(p, inst.rank), p.z);
    }
    var p_now = wind_pose(p, h, a.layer, inst, pos, leaf, frame.exposure.z);
    var p_prev = wind_pose(p, h, a.layer, inst, pos, leaf, frame.taa.z);
    let rotation = wind_rotation(h, a.layer, inst, pos, frame.exposure.z);
    var n_now = wind_vector(n, rotation);
    var t_now = wind_vector(t, rotation);
    if a.terrain_kind > 1.5 { p_now = p; p_prev = p; n_now = n; t_now = t; }
    var o: Posed;
    o.world = pos + terrain_orient(rotate_z(p_now, inst.yaw), inst, a) * scale;
    o.world_prev = pos + terrain_orient(rotate_z(p_prev, inst.yaw), inst, a) * scale;
    o.normal = terrain_orient(rotate_z(n_now, inst.yaw), inst, a);
    let sign = select(1.0, -1.0, (v.misc & 0x1000u) != 0u);
    o.tangent = vec4<f32>(terrain_orient(rotate_z(t_now, inst.yaw), inst, a), sign);
    o.crown = vec2<f32>(hrel, rrel);
    o.material = v.misc & 0xfffu;
    o.tint = inst.tint;
    o.layer = a.layer;
    o.keep_wood = keep_wood;
    o.lod = lod;
    o.temporal = temporal_word;
    o.uv = vec2<f32>(v.u, v.v);
    // 樹冠近似成中心在 55% 高度的橢球：法線取橢球面法線（垂直方向壓扁，頂部受光面較大）。
    o.sphere = crown_ellipsoid_dir(a, rotate_z(p, inst.yaw));
    // The leaf lighting's analytic crown normal must follow the same bend too.
    if leaf && a.terrain_kind < 1.5 && dp.wind.z != 0.0 {
        let axis = dp.wind.xy / max(length(dp.wind.xy), 1e-5);
        o.sphere = terrain_orient(wind_vector(o.sphere, vec4<f32>(axis, rotation.zw)), inst, a);
    }
    // 非葉片材質用不到樹冠橢球：同一組 varying 改放（離樹基的高度 m、逐棵隨機數），
    // 不為樹幹著色多加一組插值。
    if (mat.flags & MAT_LEAF) == 0u {
        o.sphere = vec3<f32>(p.z * scale, inst.rank, 0.0);
    }
    return o;
}

fn pose_cmd(vid: u32, iid: u32, cmd_id: u32) -> Posed {
    let info=draw_info[cmd_id];
    let v = vertices[vid];
    var outer=info.visible_first+iid;
    var p=vec3<f32>(v.px,v.py,v.pz);
    var n=decode_oct(v.normal);
    var t=decode_oct(v.tangent);
    if info.inner_first!=0u {
        let inner=inner_transforms[info.inner_first+iid%info.inner_count];
        outer=info.visible_first+iid/info.inner_count;
        p=(inner.transform*vec4<f32>(p,1.0)).xyz;
        n=normalize(mat3x3<f32>(inner.normal[0].xyz,inner.normal[1].xyz,inner.normal[2].xyz)*n);
        t=normalize((inner.transform*vec4<f32>(t,0.0)).xyz);
    }
    let instance = visible[outer];
    let inst = instances[instance];
    let temporal = instance_temporal[instance];
    let a = assets[inst.asset];
    let trunk=a.voxel_bucket!=INVALID && info.bucket==a.voxel_bucket+4u;
    let keep_wood=select(0u,1u,decode_oct(inst.terrain_normal).z<0.65) | select(0u,2u,trunk);
    let lod=select(info.bucket-a.bucket_base,a.lod_count-1u,trunk);
    let temp=temporal.x | (select(0u,1u,info.bucket-a.bucket_base!=temporal.y)<<31u);
    return pose_resolved(v, p, n, t, instance, lod, keep_wood, temp);
}

fn pose(vid: u32, iid: u32, draw:u32) -> Posed {
    return pose_cmd(vid, iid, dp.command_base.x + draw);
}

fn pose_clod_vert(vid: u32, pair: vec2<u32>) -> Posed {
    let instance = pair.x & 0x3fffffffu;
    let xfade_mode = pair.x >> 30u;
    let v = vertices[vid];
    let p = vec3<f32>(v.px, v.py, v.pz);
    let n = decode_oct(v.normal);
    let t = decode_oct(v.tangent);
    let temporal = instance_temporal[instance];
    let inst = instances[instance];
    let keep_wood = select(0u, 1u, decode_oct(inst.terrain_normal).z < 0.65);
    var temp = temporal.x;
    if xfade_mode == 2u {
        temp = temp | (1u << 31u);
    } else {
        temp = (temp & 0x403fffffu) | (255u << 22u);
    }
    return pose_resolved(v, p, n, t, instance, temporal.y, keep_wood, temp);
}

fn posed_to_vs_out(p: Posed) -> VsOut {
    var o: VsOut;
    o.pos = frame.view_proj * vec4<f32>(p.world, 1.0);
    o.world = p.world;
    o.normal = p.normal;
    o.tangent = p.tangent;
    o.uv = p.uv;
    o.material = p.material;
    o.tint = p.tint;
    o.crown = p.crown;
    o.layer = p.layer;
    o.world_prev = p.world_prev;
    o.temporal = p.temporal;
    o.lod = p.lod;
    o.keep_wood = p.keep_wood;
    o.sphere = p.sphere;
    return o;
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32, @builtin(draw_index) draw:u32) -> VsOut {
    return posed_to_vs_out(pose(vid, iid, draw));
}

@vertex
fn vs_clod(@builtin(vertex_index) local_v: u32, @builtin(instance_index) cid: u32) -> VsOut {
    let pair = visible_clusters[dp.command_base.y + cid];
    let cl = clod_clusters[pair.y];
    let tri_count = cl.tri_offset_count >> 24u;
    if local_v >= tri_count * 3u {
        var empty: VsOut;
        empty.pos = vec4<f32>(2.0, 2.0, 2.0, 0.0);
        return empty;
    }
    let first_tri = cl.tri_offset_count & 0x00ffffffu;
    let byte_idx = first_tri * 3u + local_v;
    let local_vid = (clod_triangles[byte_idx >> 2u] >> ((byte_idx & 3u) * 8u)) & 0xffu;
    let vid = clod_vertices[cl.first_vertex + local_vid];
    return posed_to_vs_out(pose_clod_vert(vid, pair));
}

struct ShadowOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) material: u32,
    @location(2) world: vec3<f32>,
    @location(3) @interpolate(flat) layer: u32,
};

@vertex
fn vs_shadow(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32, @builtin(draw_index) draw:u32) -> ShadowOut {
    let p = pose(vid, iid, draw);
    var o: ShadowOut;
    o.pos = shadow.view_proj[cascade.index] * vec4<f32>(p.world, 1.0);
    o.world = p.world;
    o.layer = p.layer;
    o.uv = p.uv;
    o.material = p.material;
    return o;
}

fn sample_tex(i: u32, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    return textureSampleGrad(textures[i], tex_sampler, uv, dx, dy);
}

// Alpha under magnification: bilinear alpha turns the leaf outline into texel-sized
// stair steps once a texel covers several pixels. A cubic B-spline (four bilinear taps)
// gives a smooth iso-line for the alpha test to cut along.
fn sample_alpha_cubic(i: u32, uv: vec2<f32>) -> f32 {
    let size = vec2<f32>(textureDimensions(textures[i]));
    let st = uv * size - 0.5;
    let f = fract(st);
    let base = floor(st);
    let f2 = f * f;
    let f3 = f2 * f;
    let w0 = (1.0 - 3.0 * f + 3.0 * f2 - f3) / 6.0;
    let w1 = (4.0 - 6.0 * f2 + 3.0 * f3) / 6.0;
    let w3 = f3 / 6.0;
    let w2 = 1.0 - w0 - w1 - w3;
    let g0 = w0 + w1;
    let g1 = w2 + w3;
    let p0 = (base + w1 / g0 - 0.5) / size;
    let p1 = (base + w3 / g1 + 1.5) / size;
    let a00 = textureSampleLevel(textures[i], tex_sampler, p0, 0.0).a;
    let a10 = textureSampleLevel(textures[i], tex_sampler, vec2<f32>(p1.x, p0.y), 0.0).a;
    let a01 = textureSampleLevel(textures[i], tex_sampler, vec2<f32>(p0.x, p1.y), 0.0).a;
    let a11 = textureSampleLevel(textures[i], tex_sampler, p1, 0.0).a;
    return mix(mix(a00, a10, g1.x), mix(a01, a11, g1.x), g1.y);
}

@fragment
fn fs_shadow_masked(in: ShadowOut) {
    // Unresolved crown clumping: coherent apertures along each solar ray.
    // Apply only to canopy leaf casters; trunks/terrain and receiving ferns
    // still occlude the beam normally. Stable world coordinates avoid shimmer.
    let caster_mat = materials[in.material];
    if cascade.index == 0u && in.layer == LAYER_TREE && (caster_mat.flags & MAT_LEAF) != 0u {
        let l = sun_direction();
        let solar = (in.world.xy - in.world.z * l.xy / max(l.z, 0.15)) / 2.8;
        let cell = vec2<i32>(floor(solar));
        let key = hash_u32(bitcast<u32>(cell.x) ^ hash_u32(bitcast<u32>(cell.y)));
        let center = vec2<f32>(0.25 + 0.5*hash_f(key), 0.25 + 0.5*hash_f(key ^ 3719u));
        let radius = 0.075 + 0.055*hash_f(key ^ 739u);
        let q = (fract(solar)-center) * vec2<f32>(1.0, 1.25);
        let d0 = q-vec2<f32>(0.045,0.025);
        let d1 = q+vec2<f32>(0.045,0.0);
        let d2 = q-vec2<f32>(0.0,-0.05);
        let opening = min(dot(d0,d0), min(dot(d1,d1),dot(d2,d2)));
        if hash_f(key ^ 1151u) < 0.55 && opening < radius*radius { discard; }
    }

    if in.layer == LAYER_UNDERSTORY {
        let keep=1.0-smoothstep(dp.shadow_fade.x,dp.shadow_fade.y,distance(frame.camera_pos.xyz,in.world));
        let noise=fract(52.9829189*fract(dot(floor(in.world.xy*16.0),vec2<f32>(0.06711056,0.00583715))));
        if noise>=keep { discard; }
    }
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    let mat = materials[in.material];
    if mat.base_tex != INVALID {
        let a = sample_tex(mat.base_tex, in.uv, dx, dy).a * mat.base_color.a;
        if a < mat.alpha_cutoff {
            discard;
        }
    }
}

fn ggx(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, rough: f32) -> f32 {
    let h = normalize(v + l);
    let nh = max(dot(n, h), 0.0);
    let nv = clamp(dot(n, v), 0.05, 1.0);
    let nl = max(dot(n, l), 0.0);
    let a = max(rough * rough, 0.02);
    let a2 = a * a;
    let d = nh * nh * (a2 - 1.0) + 1.0;
    let k = a * 0.5;
    let vis = 0.25 / ((nl * (1.0 - k) + k) * (nv * (1.0 - k) + k));
    let f = 0.04 + 0.96 * pow(1.0 - max(dot(v, h), 0.0), 5.0);
    return min(a2 / (PI * d * d) * vis * f, 8.0);
}

// 植被用的便宜陰影：葉片層層重疊、每層都要著色，9-tap PCF 是 overdraw 的主要成本。
// 改成一個硬體雙線性比較樣本，位置逐像素逐幀抖動，由 TAA 收斂成柔邊。
fn veg_shadow(world: vec3<f32>, n: vec3<f32>, pixel: vec2<f32>) -> f32 {
    let d = view_depth(world);
    let count = u32(shadow.params.w);
    var c = 0u;
    loop {
        if c >= count || d < shadow.splits[c] {
            break;
        }
        c++;
    }
    if c >= count {
        return 1.0;
    }
    let nl = dot(n, sun_direction());
    let offset = shadow.texel_world[c] * shadow.params.z * (1.0 + 2.0 * (1.0 - clamp(nl, 0.0, 1.0)));
    let clip = shadow.view_proj[c] * vec4<f32>(world + n * offset, 1.0);
    let ndc = clip.xyz / clip.w;
    let uv = ndc.xy * vec2<f32>(0.5, -0.5) + 0.5;
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || ndc.z > 1.0 {
        return 1.0;
    }
    let a = fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))) + frame.exposure.w * 0.61803399) * 6.2831853;
    let o = vec2<f32>(cos(a), sin(a)) * shadow.params.y * 1.3 * select(0.0, 1.0, frame.taa.w > 0.5);
    return textureSampleCompareLevel(shadow_map, shadow_sampler, uv + o, i32(c), ndc.z);
}

fn vnoise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let b = bitcast<vec3<u32>>(vec3<i32>(i));
    var c: array<f32, 8>;
    for (var k = 0u; k < 8u; k++) {
        let o = vec3<u32>(k & 1u, (k >> 1u) & 1u, k >> 2u);
        let q = b + o;
        c[k] = hash_f(q.x ^ hash_u32(q.y ^ hash_u32(q.z)));
    }
    return mix(mix(mix(c[0], c[1], u.x), mix(c[2], c[3], u.x), u.y),
        mix(mix(c[4], c[5], u.x), mix(c[6], c[7], u.x), u.y), u.z);
}

struct GOut {
    @location(0) direct: vec4<f32>,
    @location(1) albedo: vec4<f32>,
    @location(2) normal: vec4<f32>,
};

fn temporal_coverage(in:VsOut, wood:bool) {
    let visibility=f32(in.temporal&63u)/63.0;
    let geometry=f32((in.temporal>>6u)&255u)/255.0;
    let coarse=f32((in.temporal>>22u)&255u)/255.0;
    if visibility<1.0 && representation_noise(in.pos.xy)>=visibility { discard; }
    if (in.keep_wood&2u)!=0u {
        if representation_noise(in.pos.xy)<smoothstep(650.0,900.0,distance(frame.camera_pos.xyz,in.world)) { discard; }
    } else if (in.temporal>>31u)!=0u {
        if coarse>=0.99999 || (coarse>0.0 && representation_noise(in.pos.xy+vec2<f32>(313.0,211.0))<coarse) { discard; }
    } else if coarse<0.99999 {
        if coarse<=0.0 || representation_noise(in.pos.xy+vec2<f32>(313.0,211.0))>=coarse { discard; }
    }
    // Trees keep their wood under the volume (trunk bucket); understorey
    // plants hand over whole (T53).
    if (in.temporal&(1u<<30u))!=0u && geometry>0.0 && (!wood || in.layer!=LAYER_TREE) {
        if geometry>=1.0 || representation_noise(in.pos.xy)<geometry { discard; }
    }

}
// Grey-brown weathered bark: retain the authored fissures, reduce its warm
// chroma and modulate reflectance downwards rather than lifting dark texels.
fn bark_reflectance(base:vec3<f32>, mottling:f32)->vec3<f32> {
    let mineral=luminance(base)*vec3<f32>(1.05,1.0,0.90);
    let grey_brown=mix(base,mineral,0.62);
    return grey_brown*mix(0.35,0.80,smoothstep(0.35,0.65,mottling));
}

// Returns the coverage written to the colour alpha. Single-sample: a dithered
// alpha test (coverage 1). MSAA alpha-to-coverage: the alpha edge sharpened to
// one pixel wide, so the hardware turns it into 0-4 covered samples instead of
// a hard cut that crawls as sub-pixel leaves move.
fn leaf_alpha_coverage(alpha:f32,cutoff:f32,pixel:vec2<f32>,a2c:bool)->f32 {
    let w=max(fwidth(alpha),1e-4);
    if a2c {
        let coverage=clamp((alpha-cutoff)/w+0.5,0.0,1.0);
        if coverage<=0.0 { discard; }
        return coverage;
    }
    var threshold=cutoff;
    if frame.taa.w>0.5 && abs(alpha-threshold)<0.5*w {
        threshold+=(representation_noise(pixel+vec2<f32>(97.0,53.0))-0.5)*w;
    }
    if alpha<threshold { discard; }
    return 1.0;
}
fn shade_core(
    in: VsOut,
    front: bool,
    dx: vec2<f32>,
    dy: vec2<f32>,
    fw_world: vec3<f32>,
    fw_norm: vec3<f32>,
    masked: bool,
    a2c: bool,
    check_coverage: bool,
) -> GOut {
    let mat = materials[in.material];
    if check_coverage {
        temporal_coverage(in,(mat.flags & MAT_LEAF)==0u && (in.keep_wood&1u)!=0u);
    }
    var base = mat.base_color;
    // Texels per pixel: below one the texture is magnified (close-up); far above one the
    // maps are minified to a few texels per leaf. There the normal / ORM maps are their
    // flat average and the base colour needs no anisotropic taps, which dominate the cost
    // of every overdrawn leaf layer (dithered switch, resolved by TAA).
    var footprint = 1.0;
    var detail_maps = true;
    if mat.base_tex != INVALID {
        let size = vec2<f32>(textureDimensions(textures[mat.base_tex]));
        footprint = max(length(dx * size), length(dy * size));
        detail_maps = footprint < mix(4.5, 7.5, representation_noise(in.pos.xy + vec2<f32>(41.0, 17.0)));
        if detail_maps {
            base *= sample_tex(mat.base_tex, in.uv, dx, dy);
        } else {
            // Half a mip sharper than the isotropic footprint keeps thin leaves from fading.
            base *= textureSampleLevel(textures[mat.base_tex], tex_sampler, in.uv, log2(footprint) - 0.5);
        }
    }
    var coverage = 1.0;
    if check_coverage {
        if masked && mat.base_tex != INVALID {
            if footprint < 0.75 {
                let cubic = sample_alpha_cubic(mat.base_tex, in.uv) * mat.base_color.a;
                base.a = mix(cubic, base.a, smoothstep(0.4, 0.75, footprint));
            }
        }
        if masked { coverage = leaf_alpha_coverage(base.a,mat.alpha_cutoff,in.pos.xy,a2c); }
    }
    let leaf = (mat.flags & MAT_LEAF) != 0u;
    let tint = vec3<f32>(f32(in.tint & 255u), f32((in.tint >> 8u) & 255u), f32((in.tint >> 16u) & 255u)) / 128.0;
    let crown_leaf = leaf && in.layer == LAYER_TREE;
    var albedo = base.rgb;
    // Close-up weight: within a few metres a leaf is looked at as a leaf, so its own
    // texture colour and surface normal replace the whole-crown approximations.
    let closeup = 1.0 - smoothstep(1.5, 9.0, distance(frame.camera_pos.xyz, in.world));
    if crown_leaf && mat.base_tex != INVALID {
        // 喬木葉片：保留貼圖的明暗細節（相對於整張貼圖的平均），色相收斂到共用的樹冠基準色，
        // 讓不同來源的資產、voxel 與遠景地形是同一種綠。
        let mean = textureSampleLevel(textures[mat.base_tex], tex_sampler, vec2<f32>(0.5), 16.0).rgb * mat.base_color.rgb;
        let detail = clamp(luminance(base.rgb) / max(luminance(mean), 0.01), 0.45, 1.8);
        albedo = mix(base.rgb, CANOPY_ALBEDO * detail, 0.75 * (1.0 - closeup));
    }
    albedo *= select(vec3<f32>(1.0), tint, leaf || in.layer != LAYER_TREE);
    // T20 亮頂暗底：與 voxel／proxy 共用 crown_top_tint。
    if crown_leaf {
        albedo *= crown_top_tint(in.crown.x);
        albedo = mix(albedo, canopy_reflectance(albedo), 1.0-closeup);
    }
    let trunk = !leaf && in.layer == LAYER_TREE;
    var moss = 0.0;
    let detail_kind = (in.tint >> 24u) & 7u;
    let riparian_stone=(in.tint & RIPARIAN_STONE)!=0u;
    // 樹幹半徑的估計：位置變化 / 法線變化（圓柱的曲率半徑），給貼在樹皮上的藤用。
    let trunk_r = clamp(length(fw_world) / max(length(fw_norm), 1e-4), 0.08, 1.2);
    if trunk {
        // 樹皮的苔與地衣：苔由樹基往上漸淡（基部幾乎包滿，3–4 m 以上只剩朝上面與潮濕側的斑塊），
        // 霧林帶最厚；其餘散布灰綠的地衣斑。高度用公尺，不是樹高比例。
        let ng = normalize(in.normal);
        let hm = in.sphere.x;
        let seed = in.sphere.y;
        let patchy = vnoise3(in.world * vec3<f32>(2.3, 2.3, 0.9)) * 0.65 + vnoise3(in.world * vec3<f32>(9.0, 9.0, 4.0)) * 0.35;
        let elev = frame.zone.x + in.world.z;
        let belt = smoothstep(1400.0, 1700.0, elev) * (1.0 - smoothstep(3000.0, 3300.0, elev));
        let reach = mix(1.0, 2.6, belt) * (0.6 + 0.8 * fract(seed * 5.3));
        let low = 1.0 - smoothstep(0.1, reach, hm + (patchy - 0.5) * 1.2);
        let side = dot(ng.xy, vec2<f32>(-0.6, 0.8)) * 0.5 + 0.5;
        moss = smoothstep(0.52, 0.78, patchy * 0.75 + low * mix(0.36, 0.52, belt) + side * 0.16 + max(ng.z, 0.0) * 0.45);
        let fine = vnoise3(in.world * 40.0);
        let vine_top = 2.5 + 7.0 * fract(seed * 9.1);
        // Metre-scale damp/dry patches supplement the existing bark texture.
        // World space and the per-tree seed avoid a repeating UV checkerboard.
        let broad=vnoise3(in.world*vec3<f32>(0.55,0.55,1.2)+seed*13.7);
        albedo=bark_reflectance(albedo,patchy*0.8+broad*0.2);
        albedo *= 0.96 + 0.04 * fine;
        let lichen = smoothstep(0.60, 0.70, vnoise3(in.world * vec3<f32>(7.0, 7.0, 3.5) + 31.7)) * (1.0 - moss);
        albedo = mix(albedo, vec3<f32>(0.075, 0.085, 0.055) * (0.8 + 0.4 * fine), lichen * 0.25);
        albedo = mix(albedo, vec3<f32>(0.030, 0.062, 0.012) * (0.6 + 0.8 * fine), moss * 0.9);
        // 貼著樹皮往上爬的藤（薜荔一類）：部分的樹有一到兩條，沿樹幹螺旋而上，兩側互生小葉。
        // 以樹幹法線的方位角當圓柱座標，畫在樹皮上（沒有新的幾何）。
        // 攀藤是中低海拔闊葉林的東西：往針葉林帶消失。葉與莖的尺寸用公尺（由法線的曲率估樹幹半徑）。
        let vine_zone = 1.0 - smoothstep(2300.0, 2700.0, elev);
        if (in.tint & (1u << 28u)) == 0u && fract(seed * 3.77) < mix(0.35, 0.6, belt) * vine_zone && hm > 0.0 && hm < vine_top {
            let top = vine_top;
            let theta = atan2(ng.y, ng.x);
            var vine = 0.0;
            var leafy = 0.0;
            for (var i = 0; i < 2; i++) {
                let ph = seed * 40.0 + f32(i) * 2.4;
                let path = ph + hm * (0.55 + 0.5 * fract(seed * 17.0 + f32(i) * 0.37)) + 0.5 * sin(hm * 1.9 + ph);
                let d = (fract((theta - path) / 6.2831853 + 0.5) - 0.5) * 6.2831853 * trunk_r / 0.25;
                let fade = 1.0 - smoothstep(top * 0.7, top, hm);
                vine = max(vine, (1.0 - smoothstep(0.05, 0.10, abs(d))) * fade);
                // 葉：沿藤每 ~7 cm 左右各一片，斜向外下方的尖卵形，逐片大小不同，密到連成一條葉帶。
                let cell = floor(hm / 0.07);
                let fy = fract(hm / 0.07) - 0.5;
                for (var sd = 0; sd < 2; sd++) {
                    let sidev = select(-1.0, 1.0, sd == 0);
                    let lh = hash_f((bitcast<u32>(i32(cell)) * 2u + u32(sd)) ^ bitcast<u32>(seed * 65536.0) ^ (u32(i) * 977u));
                    let u = (d * sidev - 0.05) / (0.20 + 0.16 * lh);
                    let w = (fy + (u - 0.5) * 0.35 * sidev + (lh - 0.5) * 0.3) / 0.42;
                    let blade = step(0.0, u) * step(u, 1.0) * (1.0 - smoothstep(0.7, 1.0, abs(w) / max(sqrt(u) * (1.0 - u * u), 0.02)));
                    leafy = max(leafy, blade * step(0.12, lh) * fade * (0.75 + 0.5 * lh));
                }
            }
            albedo = mix(albedo, vec3<f32>(0.035, 0.026, 0.016), vine * 0.85);
            albedo = mix(albedo, vec3<f32>(0.030, 0.085, 0.016) * (0.75 + 0.5 * fine) * (0.5 + leafy), min(leafy * 1.4, 0.95));
            moss = max(moss, leafy);
        }
        // 樹基沾土：最下面二三十公分是濺上來的泥與腐葉色，樹幹才像從土裡長出來。
        let soil = 1.0 - smoothstep(0.02, 0.30, hm + (patchy - 0.5) * 0.25);
        albedo = mix(albedo, vec3<f32>(0.030, 0.021, 0.013) * (0.7 + 0.6 * fine), soil * 0.8);
    } else if (detail_kind == 1u || detail_kind == 2u) && !riparian_stone {
        // 倒木與苔石：朝上的面積苔、背光潮濕；倒木是泡過水的深褐，石頭側面保留灰褐的石色。
        let ng = normalize(in.normal);
        let patchy = vnoise3(in.world * 3.1) * 0.6 + vnoise3(in.world * 11.0) * 0.4;
        let fine = vnoise3(in.world * 40.0);
        let top = smoothstep(select(0.45, 0.62, detail_kind == 1u), select(0.85, 1.0, detail_kind == 1u), ng.z * 0.75 + patchy * 0.55);
        let rock_moss = vec3<f32>(0.022, 0.042, 0.010);
        if detail_kind == 1u {
            albedo = mix(vec3<f32>(luminance(albedo)) * vec3<f32>(1.0, 0.74, 0.52), albedo, 0.35) * 0.55;
        } else {
            albedo = mix(albedo, vec3<f32>(luminance(albedo)) * vec3<f32>(1.25, 1.12, 0.95), 0.8 * (1.0 - top));
        }
        moss = top * select(1.0, 0.85, detail_kind == 1u);
        albedo = mix(albedo, rock_moss * (0.6 + 0.8 * fine), moss * 0.9);
    }

    var n_geo = normalize(in.normal);
    if !front {
        n_geo = -n_geo;
    }
    var n = n_geo;
    if detail_maps && mat.normal_tex != INVALID {
        let nm = sample_tex(mat.normal_tex, in.uv, dx, dy).rg * 2.0 - 1.0;
        let nz = sqrt(max(1.0 - dot(nm, nm), 0.0));
        let t = normalize(in.tangent.xyz - n_geo * dot(n_geo, in.tangent.xyz));
        let b = cross(n_geo, t) * in.tangent.w * select(-1.0, 1.0, front);
        n = normalize(t * nm.x + b * nm.y + n_geo * nz);
    }
    var ao = 1.0;
    var rough = mat.roughness;
    var transmission = mat.subsurface;
    let authored_optics = (mat.optics & 0xff000000u) == 0x81000000u;
    if detail_maps && mat.orm_tex != INVALID {
        let orm = sample_tex(mat.orm_tex, in.uv, dx, dy);
        ao = orm.r;
        rough = clamp(orm.g * mat.roughness / 0.8, 0.22, 1.0);
        if authored_optics { transmission = orm.a; }
    }
    if leaf && !front && authored_optics {
        let underside = vec3<f32>(f32(mat.optics & 255u), f32((mat.optics >> 8u) & 255u), f32((mat.optics >> 16u) & 255u)) / 100.0;
        albedo *= mix(vec3<f32>(1.0), underside, closeup);
        rough = min(1.0, rough + 0.12 * closeup);
    }
    // 樹冠體積感：葉片法線往樹冠橢球面的法線靠（整顆樹冠像一球：頂部亮、側面與底部暗）；
    // 內側、下方的葉片受天空光較少，樹冠下半還被鄰樹擋住。
    var crown_ao = 1.0;
    if crown_leaf {
        let ns = normalize(in.sphere);
        n = normalize(mix(n, ns, 0.6 * (1.0 - closeup)));
    }
    if trunk {
        // 樹幹：林下的天空光被樹冠遮住一半，但不死黑（照片裡的樹幹是亮的灰褐）。
        crown_ao = mix(0.5, 0.85, smoothstep(0.0, 0.7, in.crown.x));
        rough = mix(rough, 0.95, moss);
    } else if detail_kind == 1u || detail_kind == 2u {
        crown_ao = 0.8;
        rough = mix(rough, 0.95, moss);
    } else if in.layer == LAYER_TREE {
        // T47: sky visibility by position within the crown (crown-ellipsoid
        // direction), not by height as a fraction of the tree. The old term
        // left crown undersides at 0.5-0.7 sky (canopy seen from below 6x the
        // understorey; reference 1.3x) while crushing the lowest conifer
        // branches to ~0.1 (near-black needles). Inner leaves stay darker.
        let up = normalize(in.sphere + vec3<f32>(0.0, 0.0, 1e-5)).z;
        crown_ao = mix(0.28, 1.0, smoothstep(-0.55, 0.6, up)) * mix(0.7, 1.0, smoothstep(0.1, 0.9, in.crown.y));
    } else {
        crown_ao = mix(0.72, 1.0, in.crown.x);
    }

    // 雨後（frame.zone.y）：樹皮與枯枝吸水變暗，葉面多一層水膜的反光。
    let wet = frame.zone.y;
    albedo *= mix(1.0, select(0.7, 0.9, leaf), wet);
    rough *= mix(1.0, 0.55, wet);
    var stone_depth=0.0;
    var stone_wet=0.0;
    var caustic=1.0;
    if riparian_stone {
        let level=wet_surface_level(stone_bed,stone_water,in.world.xy,frame.world.z);
        let water_column=level.x-in.world.z;
        let mass=smoothstep(0.0,0.2,level.y);
        stone_depth=max(0.0,water_column)*mass;
        stone_wet=(1.0-smoothstep(0.0,0.12,-water_column))*mass;
        albedo*=mix(1.0,0.68,stone_wet);
        rough=mix(rough,max(0.30,rough*0.60),stone_wet);
        let hit=in.world.xy-sun_direction().xy/max(sun_direction().z,0.2)*stone_depth;
        caustic+=water_caustic_wave(hit,stone_depth,dot(n,sun_direction()),frame.exposure.z)*mass;
    }
    let v = normalize(frame.camera_pos.xyz - in.world);
    let l = sun_direction();
    var vis = veg_shadow(in.world, n_geo, in.pos.xy);
    if crown_leaf {
        // T47 crown self-shadow: leaves on the far / under side of a crown sit
        // behind the rest of it from the sun. The shadow map is too coarse to
        // resolve that inside a crown, so from below every crown read as sunlit
        // (canopy 6x the understorey brightness; reference ~1.3x). Analytic,
        // like the voxel crowns' sun march, so both LODs darken the same side.
        let toward_sun = dot(normalize(in.sphere), l);
        vis *= mix(CROWN_SELF_SHADOW_FLOOR, 1.0, smoothstep(-0.45, 0.35, toward_sun));
    }
    let sun = sun_illuminance() * cloud_transmittance(in.world);
    let nl = max(dot(n, l), 0.0);
    var radiance = albedo / PI * (sun * nl * vis * caustic);
    // Shadowed alpha layers have no direct specular term; avoid evaluating
    // GGX through every hidden leaf layer (the result would be multiplied by 0).
    if vis > 0.0 && nl > 0.0 {
        // Leaves are matte-waxy, never mirrors: without a floor a flat leaf card at the
        // mirror angle turns into a solid white shape.
        var specular=ggx(n, v, l, select(rough, max(rough, mix(0.5, 0.22, closeup) * mix(1.0, 0.6, wet)), leaf));
        if riparian_stone {
            let submerged=smoothstep(0.0,0.04,stone_depth);
            specular=min(specular,mix(1.2,0.3,submerged))*mix(1.0,0.2,submerged);
        }
        radiance += sun * nl * vis * specular * select(0.25, 0.5, leaf) * (1.0 + wet);
    }
    if leaf {
        // 次表面透光：光從葉背進入；正對太陽逆光時更亮（前向散射）。
        let ss = clamp(transmission, 0.0, 1.0);
        let back = max(dot(-n_geo, l), 0.0);
        let forward = pow(max(dot(-v, l), 0.0), 6.0);
        // 透射光：葉肉吸收藍光，偏黃綠。
        let trans_color = albedo * vec3<f32>(1.1, 1.35, 0.45);
        radiance += trans_color / PI * sun * vis * ss * (back * (0.85 + forward * 0.35));
        radiance += albedo / PI * sky_irradiance(-n) * ss * 0.50 * crown_ao * ao;
    }
    var o: GOut;
    o.direct = vec4<f32>(radiance * pre_exposure(), 1.0);
    // 環境光延後到 GI resolve：albedo + 天空可見度（材質 AO × 樹冠遮蔽）。
    o.albedo = vec4<f32>(albedo, ao * crown_ao);
    o.normal = vec4<f32>(encode_normal(n), motion_vector(in.world, in.world_prev));
    let dbg = u32(frame.zone.z);
    if dbg != 0u {
        let shade = 0.25 + 0.75 * nl * vis;
        var col = debug_cascade_color(in.world);
        if dbg == 2u {
            col = debug_elevation_color(frame.zone.x + in.world.z);
        } else if dbg == 3u {
            col = vec3<f32>(0.3);
        } else if dbg == 5u {
            col = debug_lod_color(in.lod);
        }
        o.direct = vec4<f32>(col * shade * 2.5, 1.0);
        o.albedo = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    if FLOOR_DETAIL_DEBUG && detail_kind != 0u {
        o.direct = select(vec4<f32>(0.0,4.0,4.0,1.0), vec4<f32>(4.0,0.2,0.0,1.0), ((in.tint >> 24u) & 7u) == 1u);
        o.albedo = vec4<f32>(0.0,0.0,0.0,1.0);
    }
    o.direct.a = coverage;
    return o;
}

fn shade(in: VsOut, front: bool, masked: bool, a2c: bool) -> GOut {
    return shade_core(
        in,
        front,
        dpdx(in.uv),
        dpdy(in.uv),
        fwidth(in.world),
        fwidth(normalize(in.normal)),
        masked,
        a2c,
        true,
    );
}

@fragment
fn fs_opaque(in: VsOut, @builtin(front_facing) front: bool) -> GOut {
    return shade(in, front, false, false);
}

@fragment
fn fs_masked(in: VsOut, @builtin(front_facing) front: bool) -> GOut {
    return shade(in, front, true, false);
}

// MSAA pipelines only (alpha_to_coverage_enabled).
@fragment
fn fs_masked_a2c(in: VsOut, @builtin(front_facing) front: bool) -> GOut {
    return shade(in, front, true, true);
}

// Counts submitted triangle fragments before alpha testing. No depth test in this diagnostic pass.
@fragment fn fs_overdraw(in:VsOut)->@location(0) vec4<f32> { return vec4<f32>(1.0,0.0,0.0,0.0); }
