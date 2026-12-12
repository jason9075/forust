// ---- 近場 screen-space GI：visibility bitmask AO + 一次間接光（SSIL）+ contact shadow。----
// 前面接 FRAME_PRELUDE。半解析度：prep → trace → temporal；全解析度：resolve（混合到 HDR）。
// 參考：Therrien et al. 2023「Screen Space Indirect Lighting with Visibility Bitmask」；
//       Jimenez et al. 2016「Practical Realtime Strategies for Accurate Indirect Occlusion」（多重彈跳）。

struct GiParams {
    half_size: vec4<f32>,   // xy 半解析度大小，zw 1/大小
    trace: vec4<f32>,       // x 半徑（m），y 厚度（m），z 強度（SSIL），w 啟用 AO
    contact: vec4<f32>,     // x 長度（m），y 厚度（m），z 啟用，w 步數
    misc: vec4<f32>,        // x 歷史重置，y 時間混合，z 天空可見度下限，w 未用
    jitter: vec4<f32>,      // xy current UV jitter, zw previous UV jitter
    canopy_origin: vec4<f32>, // xy world min corner (m), z 1/extent_xy, w enabled (0 or 1)
    canopy_z: vec4<f32>,      // x z_rel_min (m), y 1/extent_z, z fade_start_m, w fade_end_m
};

@group(1) @binding(0) var<uniform> gp: GiParams;
@group(1) @binding(1) var depth_full: texture_depth_2d;
@group(1) @binding(2) var normal_full: texture_2d<f32>;
@group(1) @binding(3) var albedo_full: texture_2d<f32>;
@group(1) @binding(4) var hdr_full: texture_2d<f32>;
@group(1) @binding(5) var geo_tex: texture_2d<f32>;      // 半解析度：x 視深（m，0=天空），yz 八面體法線
@group(1) @binding(6) var rad_tex: texture_2d<f32>;      // 半解析度：輻射亮度（pre-exposed）
@group(1) @binding(7) var trace_tex: texture_2d<f32>;    // 半解析度：rgb SSIL 輻照度（未曝光），a 可見度
@group(1) @binding(8) var hist_tex: texture_2d<f32>;     // 上一幀 accum
@group(1) @binding(9) var geo_prev_tex: texture_2d<f32>; // 上一幀 geo
@group(1) @binding(10) var accum_tex: texture_2d<f32>;   // 本幀 accum（resolve 讀）
@group(1) @binding(11) var out_geo: texture_storage_2d<rgba16float, write>;
@group(1) @binding(12) var out_rad: texture_storage_2d<rgba16float, write>;
@group(1) @binding(13) var out_trace: texture_storage_2d<rgba16float, write>;
@group(1) @binding(14) var out_accum: texture_storage_2d<rgba16float, write>;
@group(1) @binding(15) var canopy_gi_vol: texture_3d<f32>;
@group(1) @binding(16) var terrain_height_tex: texture_2d<f32>;

fn view_z_from_depth(d: f32) -> f32 {
    return frame.camera_pos.w / max(d, 1e-9);
}

// World offset from the camera per metre of view depth for a (jittered) screen uv.
// Built from the camera basis and projection scale, never from world-space
// unprojection: terrain coordinates are kilometres from the origin, and the
// difference of two unprojected f32 points is wrong by centimetres. On a steep
// surface seen at a grazing angle that error put the reconstructed point inside
// the surface on some camera positions, so contact shadows blacked it out.
fn view_ray(uv: vec2<f32>) -> vec3<f32> {
    let right = vec3<f32>(frame.view[0].x, frame.view[1].x, frame.view[2].x);
    let up = vec3<f32>(frame.view[0].y, frame.view[1].y, frame.view[2].y);
    let x = (uv.x * 2.0 - 1.0 + frame.proj[2].x) / frame.proj[0].x;
    let y = (1.0 - uv.y * 2.0 + frame.proj[2].y) / frame.proj[1].y;
    return right * x + up * y + frame.camera_forward.xyz;
}

// 螢幕 uv（jittered 本幀）+ 視深 → 世界座標。
fn pos_from(uv: vec2<f32>, vz: f32) -> vec3<f32> {
    return frame.camera_pos.xyz + view_ray(uv) * vz;
}

fn ign(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

fn frame_noise(p: vec2<f32>, k: f32) -> f32 {
    let f = frame.exposure.w;
    return ign(p + vec2<f32>(5.588238, 3.137) * (f % 64.0) + vec2<f32>(k * 17.0, k * 31.0));
}

// ---- prep：全解析度 → 半解析度（取 2×2 中最近者）----
var<workgroup> wg_sky_sh: array<vec3<f32>, 9>;

fn sky_irradiance_wg(n: vec3<f32>) -> vec3<f32> {
    let y = sh_basis(n);
    var e = vec3<f32>(0.0);
    for (var i = 0u; i < 9u; i++) {
        e += wg_sky_sh[i] * y[i];
    }
    return max(e, vec3<f32>(0.0));
}

@compute @workgroup_size(16, 16)
fn prep(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_index) lid: u32,
) {
    if lid < 9u {
        wg_sky_sh[lid] = sky.sh[lid].rgb;
    }
    workgroupBarrier();
    let hs = vec2<u32>(gp.half_size.xy);
    if any(gid.xy >= hs) {
        return;
    }
    let full = vec2<i32>(textureDimensions(depth_full));
    var best = vec2<i32>(gid.xy) * 2;
    var bd = -1.0;
    for (var i = 0; i < 4; i++) {
        let q = min(vec2<i32>(gid.xy) * 2 + vec2<i32>(i & 1, i >> 1), full - 1);
        let d = textureLoad(depth_full, q, 0);
        if d > bd {
            bd = d;
            best = q;
        }
    }
    var geo = vec4<f32>(0.0);
    var rad = vec4<f32>(0.0);
    if bd > 0.0 {
        let nm = textureLoad(normal_full, best, 0);
        geo = vec4<f32>(view_z_from_depth(bd), nm.xy, f32((best.x & 1) + 2 * (best.y & 1)));
        // 光源輻射：直接光 + 約略的天空漫射（給多次彈跳一點能量）。
        let alb = textureLoad(albedo_full, best, 0);
        let n = decode_normal(nm.xy);
        rad = vec4<f32>(textureLoad(hdr_full, best, 0).rgb + alb.rgb / PI * sky_irradiance_wg(n) * alb.a * 0.6 * pre_exposure(), 1.0);
    }
    textureStore(out_geo, vec2<i32>(gid.xy), geo);
    textureStore(out_rad, vec2<i32>(gid.xy), rad);
}

const SLICES: u32 = 2u;
const STEPS: u32 = 6u;
const HALF_PI: f32 = 1.5707963;

// The half-resolution geometry stores which of its 2x2 pixels was selected.
fn half_uv(px: vec2<i32>, geo: vec4<f32>) -> vec2<f32> {
    let offset = vec2<i32>(i32(geo.w) & 1, i32(geo.w) >> 1);
    return (vec2<f32>(px * 2 + offset) + 0.5) * frame.resolution.zw;
}
fn sector_bits(lo: f32, hi: f32) -> u32 {
    let start = u32(floor(clamp(lo, 0.0, 1.0) * 32.0));
    let end = u32(ceil(clamp(hi, 0.0, 1.0) * 32.0));
    if end <= start { return 0u; }
    let count = end - start;
    return (0xffffffffu >> (32u - count)) << start;
}

fn fast_acos(x_in: f32) -> f32 {
    let x = abs(clamp(x_in, -1.0, 1.0));
    let res = (-0.156583 * x + HALF_PI) * sqrt(1.0 - x);
    return select(PI - res, res, x_in >= 0.0);
}

// ---- trace：每像素 2 個 slice × 2 側 × 6 步 ----
@compute @workgroup_size(8, 8)
fn trace(@builtin(global_invocation_id) gid: vec3<u32>) {
    let hs = vec2<i32>(gp.half_size.xy);
    let px = vec2<i32>(gid.xy);
    if any(px >= hs) {
        return;
    }
    let geo = textureLoad(geo_tex, px, 0);
    if geo.x <= 0.0 {
        textureStore(out_trace, px, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }
    let vz = geo.x;
    let n = decode_normal(geo.yz);
    let uv = half_uv(px, geo);
    let p_rel = view_ray(uv) * vz;
    let v = normalize(-p_rel);
    let right = vec3<f32>(frame.view[0].x, frame.view[1].x, frame.view[2].x);
    let up = vec3<f32>(frame.view[0].y, frame.view[1].y, frame.view[2].y);
    let f = 1.0 / tan(0.5 * frame.camera_forward.w);
    let radius_m = gp.trace.x;
    let max_dist_sq = (radius_m * 2.0) * (radius_m * 2.0);
    let thickness = gp.trace.y + vz * 0.004;
    let radius_px = min(radius_m * gp.half_size.y * 0.5 * f / vz, gp.half_size.y * 0.15);
    if radius_px < 1.5 {
        textureStore(out_trace, px, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }
    let ns = frame_noise(vec2<f32>(px), 0.0);
    let nj = frame_noise(vec2<f32>(px), 1.0);
    var vis = 0.0;
    var light = vec3<f32>(0.0);
    for (var sl = 0u; sl < SLICES; sl++) {
        let phi = (f32(sl) + ns) / f32(SLICES) * PI;
        let omega = vec2<f32>(cos(phi), sin(phi));
        let dir3 = right * omega.x + up * omega.y;
        let ortho = dir3 - dot(dir3, v) * v;
        let axis = normalize(cross(dir3, v));
        let pn = n - axis * dot(n, axis);
        let plen = max(length(pn), 1e-4);
        let sign_n = select(-1.0, 1.0, dot(ortho, pn) >= 0.0);
        let cos_n = clamp(dot(pn, v) / plen, -1.0, 1.0);
        let n_ang = sign_n * fast_acos(cos_n);
        var bits = 0u;
        for (var side = 0u; side < 2u; side++) {
            let s = select(-1.0, 1.0, side == 1u);
            for (var k = 0u; k < STEPS; k++) {
                var t = (f32(k) + fract(nj + f32(side) * 0.5)) / f32(STEPS);
                t = t * t;
                let off = omega * vec2<f32>(1.0, -1.0) * s * max(t * radius_px, 1.0 + f32(k));
                let sp = vec2<i32>(vec2<f32>(px) + 0.5 + off);
                if any(sp < vec2<i32>(0)) || any(sp >= hs) {
                    break;
                }
                let sg = textureLoad(geo_tex, sp, 0);
                if sg.x <= 0.0 {
                    continue;
                }
                let suv = half_uv(sp, sg);
                let d = view_ray(suv) * sg.x - p_rel;
                let dist_sq = dot(d, d);
                if dist_sq < 1e-6 || dist_sq > max_dist_sq {
                    continue;
                }
                let inv_dist = inverseSqrt(dist_sq);
                let l = d * inv_dist;
                let hf = fast_acos(dot(l, v));
                let db = d - v * thickness;
                let hb = fast_acos(dot(db, v) * inverseSqrt(max(dot(db, db), 1e-12)));
                let tf = (s * hf - n_ang + HALF_PI) * (1.0 / PI);
                let tb = (s * hb - n_ang + HALF_PI) * (1.0 / PI);
                let m = sector_bits(min(tf, tb), max(tf, tb));
                let fresh = m & ~bits;
                bits |= m;
                if fresh != 0u {
                    let sn = decode_normal(sg.yz);
                    let emit = clamp(dot(sn, -l) * 0.75 + 0.25, 0.0, 1.0);
                    let rad = textureLoad(rad_tex, sp, 0).rgb;
                    light += rad * (f32(countOneBits(fresh)) * (1.0 / 32.0)) * max(dot(n, l), 0.0) * emit;
                }
            }
        }
        vis += 1.0 - f32(countOneBits(bits)) * (1.0 / 32.0);
    }
    vis /= f32(SLICES);
    // 均勻輻射半球的估計值 Σ frac·cos = 2/π，換成輻照度乘 π²/2；存成未曝光的單位。
    let e = light / f32(SLICES) * (PI * PI * 0.5) / pre_exposure();
    textureStore(out_trace, px, vec4<f32>(clamp(e, vec3<f32>(0.0), vec3<f32>(60000.0)), vis));
}

// ---- temporal：3×3 深度感知空間濾波 + 重投影歷史混合 ----
@compute @workgroup_size(8, 8)
fn temporal(@builtin(global_invocation_id) gid: vec3<u32>) {
    let hs = vec2<i32>(gp.half_size.xy);
    let px = vec2<i32>(gid.xy);
    if any(px >= hs) {
        return;
    }
    let geo = textureLoad(geo_tex, px, 0);
    if geo.x <= 0.0 {
        textureStore(out_accum, px, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }
    let vz = geo.x;
    var sum = vec4<f32>(0.0);
    var low = vec4<f32>(1e20);
    var high = vec4<f32>(-1e20);
    var wsum = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let q = clamp(px + vec2<i32>(x, y), vec2<i32>(0), hs - 1);
            let g = textureLoad(geo_tex, q, 0).x;
            let w = select(0.0, exp(-abs(g - vz) / (0.03 * vz)), g > 0.0) * select(0.6, 1.0, x == 0 && y == 0);
            let sample = textureLoad(trace_tex, q, 0);
            sum += sample * w;
            if w > 0.01 { low = min(low, sample); high = max(high, sample); }
            wsum += w;
        }
    }
    let cur = sum / max(wsum, 1e-4);
    let full = vec2<i32>(textureDimensions(normal_full));
    let selected = px * 2 + vec2<i32>(i32(geo.w) & 1, i32(geo.w) >> 1);
    let mv = textureLoad(normal_full, min(selected, full - 1), 0).zw;
    let uv = half_uv(px, geo);
    let puv = uv + mv + gp.jitter.zw - gp.jitter.xy;
    let previous_clip = frame.prev_view_proj * vec4<f32>(pos_from(uv, vz), 1.0);
    var alpha = 1.0;
    var hist = cur;
    if gp.misc.x < 0.5 && all(puv > vec2<f32>(0.0)) && all(puv < vec2<f32>(1.0)) {
        let pp = vec2<i32>(puv * gp.half_size.xy);
        let pz = textureLoad(geo_prev_tex, pp, 0).x;
        if pz > 0.0 && previous_clip.w > 0.0 && abs(pz - previous_clip.w) < max(0.1, 0.02 * previous_clip.w) {
            hist = clamp(textureSampleLevel(hist_tex, linear_clamp, puv, 0.0), low, high);
            alpha = gp.misc.y;
        }
    }
    textureStore(out_accum, px, mix(hist, cur, alpha));
}

// ---- resolve：全解析度，深度感知上採樣 + contact shadow；輸出 rgb = 環境光，a = 直接光倍數 ----
struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vi: u32) -> VsOut {
    let uv = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    var o: VsOut;
    o.pos = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    o.uv = uv;
    return o;
}

// Near contact detail grows into 5-15 m inter-crown visibility. Keep the
// receiver bias / camera-relative reconstruction unchanged. The far thickness
// must exceed the existing 0.002 * view-depth rejection threshold; the old
// 0.08 * (1 + 0.01 * depth) window was empty beyond about 67 metres.
// xy = ray length / layer thickness (metres), z = minimum visibility on a hit.
const CONTACT_DEPTH_BIAS: f32 = 0.002;
fn contact_span(vz: f32) -> vec3<f32> {
    let canopy = smoothstep(40.0, 120.0, vz);
    let near_len = clamp(gp.contact.x * (1.0 + vz * 0.02), gp.contact.x, 3.0);
    let len = mix(near_len, min(gp.contact.x * 25.0, 20.0), canopy);
    let thick = mix(gp.contact.y * (1.0 + vz * 0.01), max(4.0, vz * 0.003), canopy);
    // A single visible depth layer cannot certify full crown coverage. Limit
    // supplementary far shadow confidence; the existing CSM remains authoritative.
    return vec3<f32>(len, thick, 0.3 * canopy);
}

// `p` is relative to the camera (see view_ray).
fn contact_shadow(p: vec3<f32>, n: vec3<f32>, vz: f32, px: vec2<f32>) -> f32 {
    let l = sun_direction();
    if gp.contact.z < 0.5 || gp.contact.x <= 0.0 || dot(n, l) <= 0.0 {
        return 1.0;
    }
    let span = contact_span(vz);
    let len = span.x;
    let steps = u32(gp.contact.w);
    let j = frame_noise(px, 2.0);
    let start = p + n * (0.01 + vz * 0.0015);
    let full = vec2<f32>(textureDimensions(depth_full));
    let fwd = frame.camera_forward.xyz;
    let right = vec3<f32>(frame.view[0].x, frame.view[1].x, frame.view[2].x);
    let up = vec3<f32>(frame.view[0].y, frame.view[1].y, frame.view[2].y);
    let thick = span.y;
    let start_cam = vec3<f32>(dot(start, right) * frame.proj[0].x, dot(start, up) * frame.proj[1].y, dot(start, fwd));
    let dir_cam = vec3<f32>(dot(l, right) * frame.proj[0].x, dot(l, up) * frame.proj[1].y, dot(l, fwd));
    let uv_scale = vec2<f32>(0.5, -0.5) * full;
    let uv_bias = (vec2<f32>(0.5) - frame.proj[2].xy * vec2<f32>(0.5, -0.5)) * full;
    let inv_steps = 1.0 / f32(steps);
    for (var i = 0u; i < steps; i++) {
        let t = (f32(i) + j) * inv_steps;
        let q_cam = start_cam + dir_cam * (t * t * len + 0.02);
        if q_cam.z <= 0.0 {
            break;
        }
        let pix = (q_cam.xy / q_cam.z) * uv_scale + uv_bias;
        if any(pix <= vec2<f32>(0.0)) || any(pix >= full) {
            break;
        }
        let sd = textureLoad(depth_full, vec2<i32>(pix), 0);
        if sd <= 0.0 {
            continue;
        }
        let scene_z = view_z_from_depth(sd);
        let diff = q_cam.z - scene_z;
        if diff > CONTACT_DEPTH_BIAS * q_cam.z && diff < thick {
            return span.z;
        }
    }
    return 1.0;
}

fn near_ambient_visibility(ao: f32, vz: f32) -> f32 {
    // A single depth layer treats stacked thin leaves as closed opaque walls.
    // Ease that near-field visibility loss before multi-bounce, retaining exact
    // zero/open visibility and the original far canopy/CSM/contact response.
    let near = 1.0 - smoothstep(8.0, 30.0, vz);
    return mix(ao, sqrt(clamp(ao, 0.0, 1.0)), near);
}

fn multi_bounce(ao: f32, albedo: vec3<f32>) -> vec3<f32> {
    let a = 2.0404 * albedo - 0.3324;
    let b = -4.7951 * albedo + 0.6417;
    let c = 2.7552 * albedo + 0.6903;
    return max(vec3<f32>(ao), ((ao * a + b) * ao + c) * ao);
}

@fragment
fn fs_resolve(in: VsOut) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.pos.xy);
    let d = textureLoad(depth_full, px, 0);
    if d <= 0.0 {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let vz = view_z_from_depth(d);
    let alb = textureLoad(albedo_full, px, 0);
    let nm = textureLoad(normal_full, px, 0);
    let n = decode_normal(nm.xy);
    if gp.trace.w < 0.5 {
        return vec4<f32>(alb.rgb / PI * sky_irradiance(n) * max(alb.a, gp.misc.z) * pre_exposure(), 1.0);
    }
    // 深度感知雙線性上採樣。
    let hp = in.pos.xy * 0.5 - 0.5;
    let base = vec2<i32>(floor(hp));
    let fr = hp - floor(hp);
    let hs = vec2<i32>(gp.half_size.xy);
    let inv_dz = 50.0 / vz;
    var gi = vec4<f32>(0.0);
    var wsum = 0.0;
    for (var i = 0; i < 4; i++) {
        let o = vec2<i32>(i & 1, i >> 1);
        let q = clamp(base + o, vec2<i32>(0), hs - 1);
        let g = textureLoad(geo_tex, q, 0);
        if g.x > 0.0 {
            let bw = select(1.0 - fr.x, fr.x, o.x == 1) * select(1.0 - fr.y, fr.y, o.y == 1);
            let nq = decode_normal(g.yz);
            let w = (bw + 1e-3) * exp(-abs(g.x - vz) * inv_dz) * (0.2 + 0.8 * max(dot(nq, n), 0.0));
            gi += textureLoad(accum_tex, q, 0) * w;
            wsum += w;
        }
    }
    if wsum > 1e-5 {
        gi /= wsum;
    } else {
        gi = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    var ao = gi.a;
    if gp.trace.w < 0.5 {
        ao = 1.0;
        gi = vec4<f32>(0.0);
    }
    let albedo = alb.rgb;
    let sky_vis = max(alb.a, gp.misc.z);
    let p_rel = view_ray(in.uv) * vz;
    let cs = contact_shadow(p_rel, n, vz, in.pos.xy);
    let near_vis = near_ambient_visibility(ao, vz);
    let mb = multi_bounce(near_vis, albedo);

    var eff_sky_vis = sky_vis;
    var canopy_bounce = vec3<f32>(0.0);
    if gp.canopy_origin.w > 0.5 && vz < gp.canopy_z.w {
        let p_world = frame.camera_pos.xyz + p_rel + n * 0.6;
        let uv_xy = (p_world.xy - gp.canopy_origin.xy) * gp.canopy_origin.z;
        let edge_xy = min(min(uv_xy.x, 1.0 - uv_xy.x), min(uv_xy.y, 1.0 - uv_xy.y));
        let w_dist = 1.0 - smoothstep(gp.canopy_z.z, gp.canopy_z.w, vz);
        let w_edge = smoothstep(0.02, 0.12, edge_xy);
        let w_vol = w_dist * w_edge;
        if w_vol > 0.001 {
            let tuv = clamp((p_world.xy / frame.world.z + 0.5) / frame.world.w, vec2<f32>(0.0), vec2<f32>(1.0));
            let ground_z = textureSampleLevel(terrain_height_tex, linear_clamp, tuv, 2.0).r;
            let uz = clamp((p_world.z - ground_z - gp.canopy_z.x) * gp.canopy_z.y, 0.0, 1.0);
            let cgi = textureSampleLevel(canopy_gi_vol, linear_clamp, vec3<f32>(uv_xy, uz), 0.0);
            let t_sky = cgi.a;
            eff_sky_vis = mix(sky_vis, sky_vis * (0.36 + 0.64 * t_sky), w_vol);
            let dir_w = 0.45 + 0.55 * clamp(0.65 - 0.35 * n.z, 0.0, 1.0);
            canopy_bounce = cgi.rgb * (w_vol * dir_w);
        }
    }

    let e_sky = sky_irradiance(n) * eff_sky_vis * mb;
    let e_ind = gi.rgb * gp.trace.z + canopy_bounce * mb;
    let ambient = albedo / PI * (e_sky + e_ind) * pre_exposure();
    return vec4<f32>(ambient, cs);
}
