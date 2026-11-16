// ---- 大氣合成：天空（depth == 0）與 aerial perspective + 高度霧（幾何）。----
// 混合：dst = src.rgb + dst.rgb * src.a。天空像素 a = 0（取代），幾何像素 a = 透射率。

@group(1) @binding(0) var depth_tex: texture_depth_2d;
@group(1) @binding(1) var skyview_tex: texture_2d<f32>;
@group(1) @binding(2) var ap_tex: texture_3d<f32>;
// 半解析度的林下霧與光束（air.wgsl）：rgb 內散射（pre-exposed），a 透射率。
@group(1) @binding(3) var air_tex: texture_2d<f32>;

// 深度感知上採樣：半解析度像素 q 對應全解析度 2q 的深度，只混合深度相近的樣本，
// 近處樹幹才不會沾到背後整段霧的亮度。depth 是 reverse-Z（0 = 天空）。
fn air_sample(pos: vec2<f32>, depth: f32) -> vec4<f32> {
    let hs = vec2<i32>(textureDimensions(air_tex));
    let full = vec2<i32>(textureDimensions(depth_tex));
    let hp = pos * 0.5 - 0.25;
    let base = vec2<i32>(floor(hp));
    let fr = hp - floor(hp);
    var sum = vec4<f32>(0.0);
    var wsum = 0.0;
    var plain = vec4<f32>(0.0);
    for (var i = 0; i < 4; i++) {
        let o = vec2<i32>(i & 1, i >> 1);
        let q = clamp(base + o, vec2<i32>(0), hs - 1);
        let bw = select(1.0 - fr.x, fr.x, o.x == 1) * select(1.0 - fr.y, fr.y, o.y == 1);
        let dq = textureLoad(depth_tex, min(q * 2, full - 1), 0);
        let w = bw * exp(-abs(dq - depth) / (0.12 * max(dq, depth) + 1e-9));
        let s = textureLoad(air_tex, q, 0);
        sum += s * w;
        wsum += w;
        plain += s * bw;
    }
    if wsum > 1e-3 {
        return sum / wsum;
    }
    return plain;
}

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

fn henyey_greenstein(c: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / (4.0 * PI * pow(max(1.0 + g2 - 2.0 * g * c, 1e-4), 1.5));
}

struct Fog {
    inscatter: vec3<f32>,
    tr: f32,
};

// 指數高度霧的解析積分。dist 以公尺計。
fn height_fog(dir: vec3<f32>, dist: f32) -> Fog {
    let cam = frame.camera_pos.xyz;
    let density = frame.fog.x;
    let falloff = frame.fog.y;
    let base = frame.fog.z;
    var f: Fog;
    f.inscatter = vec3<f32>(0.0);
    f.tr = 1.0;
    if density <= 0.0 {
        return f;
    }
    // The local 1.2 km retain leaf colour. Integrate the exponential medium
    // from that point, rather than tinting nearby crowns with a screen wash.
    let start = min(dist, 1200.0);
    let segment = dist - start;
    let start_z = cam.z + dir.z * start;
    let k = falloff * dir.z * segment;
    var integral = segment;
    if abs(k) > 1e-4 {
        integral = (1.0 - exp(-k)) / (falloff * dir.z);
    }
    let od = density * exp(-falloff * (start_z - base)) * integral;
    let opacity = min(1.0 - exp(-od), frame.fog.w);
    f.tr = 1.0 - opacity;
    // 霧色取同方位地平線的天空亮度（霧與遠方天空自然銜接），再加太陽方向的前向散射光暈。
    let hd = dir.xy / max(length(dir.xy), 1e-4);
    let horizon_dir = normalize(vec3<f32>(hd, 0.03));
    let cam_r = max(length(world_to_atmo(cam, frame.world.y)), RG + 1e-3);
    let horizon = textureSampleLevel(skyview_tex, linear_clamp, skyview_lookup_uv(horizon_dir, sun_direction(), cam_r), 0.0).rgb
        * frame.sun_dir.w;
    // 濕潤空氣的藍霾：內散射色取仰角較高處的天空藍（比地平線的白霾更藍、更暗），遠山才會一層層變藍而不是變白。
    let blue_dir = normalize(vec3<f32>(hd, 0.40));
    let blue = textureSampleLevel(skyview_tex, linear_clamp, skyview_lookup_uv(blue_dir, sun_direction(), cam_r), 0.0).rgb
        * frame.sun_dir.w;
    let c = dot(dir, sun_direction());
    let glow = sun_illuminance() * henyey_greenstein(c, 0.6) * 0.05;
    f.inscatter = (mix(blue * 1.15, horizon * 1.3, 0.08 + 0.72 * opacity * opacity) + glow) * opacity;
    return f;
}

struct FsOut {
    @location(0) color: vec4<f32>,
};

@fragment
fn fs_composite(in: VsOut) -> FsOut {
    let coord = vec2<i32>(in.pos.xy);
    let depth = textureLoad(depth_tex, coord, 0);
    let cam = frame.camera_pos.xyz;
    // At reverse-Z infinity w=0: a direction, with no camera translation.
    // Subtracting two kilometre-scale world points separated by the near
    // plane loses enough f32 precision to amplify TAA jitter into cloud motion.
    let ray = frame.inv_view_proj * vec4<f32>(in.uv * vec2<f32>(2.0,-2.0) + vec2<f32>(-1.0,1.0), 0.0, 1.0);
    let dir = normalize(ray.xyz);
    let e_sun = frame.sun_dir.w;
    let sun = sun_direction();
    let exposure = pre_exposure();
    let cam_atmo = world_to_atmo(cam, frame.world.y);
    let r = max(length(cam_atmo), RG + 1e-3);

    var o: FsOut;
    if depth <= 0.0 {
        // 天空。
        let suv = skyview_lookup_uv(dir, sun, r);
        var lum = textureSampleLevel(skyview_tex, linear_clamp, suv, 0.0).rgb * e_sun;
        // 太陽圓盤（含臨邊昏暗）。
        let c = dot(dir, sun);
        let cos_r = cos(SUN_ANGULAR_RADIUS);
        if c > cos_r {
            let t = transmittance_to_sun(transmittance_lut, linear_clamp, r, dir.z);
            let solid = 2.0 * PI * (1.0 - cos_r);
            let x = clamp((1.0 - c) / (1.0 - cos_r), 0.0, 1.0);
            let limb = 1.0 - 0.6 * (1.0 - sqrt(1.0 - x));
            lum += t * e_sun / solid * limb;
        }
        // March phase: interleaved-gradient noise that cycles over 16 frames while TAA is on,
        // so the step planes of the ray march average out into soft cloud edges (a fixed
        // phase leaves either a diagonal comb or stacked slices along every soft edge).
        // The resolve reprojects the cloud layer, so the history stays aligned.
        let cn = representation_noise(in.pos.xy);
        let cloud = cloud_march(dir, cn);
        lum=lum*cloud.a+cloud.rgb;
        let fog = height_fog(dir, 20000.0);
        let air = air_sample(in.pos.xy, depth);
        let col = (lum * fog.tr + fog.inscatter) * exposure * air.a + air.rgb;
        o.color = vec4<f32>(min(col, vec3<f32>(60000.0)), 0.0);
        if u32(frame.zone.z) == 4u {
            o.color = vec4<f32>(vec3<f32>(1.0 - cloud.a * fog.tr * air.a), 0.0);
        }
        return o;
    }
    let p = world_from_depth(frame.inv_view_proj, in.uv, depth);
    let dist = length(p - cam);
    let apc = ap_coord(dist * 1e-3);
    let ap = textureSampleLevel(ap_tex, linear_clamp, vec3<f32>(in.uv, apc.x), 0.0);
    let ap_in = ap.rgb * apc.y * e_sun;
    let ap_tr = mix(1.0, ap.a, apc.y);
    let fog = height_fog(dir, dist);
    // 先 aerial perspective 再霧（霧在近處）：L = (L0 * T_fog + in_fog) * T_ap + in_ap。
    // 林下的霧在最近處：L = ((L0 · T_fog + in_fog) · T_ap + in_ap) · T_air + in_air。
    let air = air_sample(in.pos.xy, depth);
    let col = (fog.inscatter * ap_tr + ap_in) * exposure * air.a + air.rgb;
    o.color = vec4<f32>(col, fog.tr * ap_tr * air.a);
    if u32(frame.zone.z) == 4u {
        o.color = vec4<f32>(vec3<f32>(1.0 - fog.tr * air.a), 0.0);
    }
    return o;
}
