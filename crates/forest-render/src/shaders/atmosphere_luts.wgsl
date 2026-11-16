// ---- 大氣 LUT 的 compute pass。各 entry point 用 auto layout，只綁自己用到的 binding。----

@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(0) @binding(1) var transmittance_tex: texture_2d<f32>;
@group(0) @binding(2) var ms_tex: texture_2d<f32>;
@group(0) @binding(3) var lin: sampler;
@group(0) @binding(4) var skyview_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(5) var ap_out: texture_storage_3d<rgba16float, write>;
@group(0) @binding(6) var<storage, read_write> sky_out: SkyLighting;
@group(0) @binding(7) var skyview_tex: texture_2d<f32>;
@group(0) @binding(8) var transmittance_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(9) var ms_out: texture_storage_2d<rgba16float, write>;
struct AtmoParams {
    k: vec4<f32>,        // x Rayleigh 倍率，y Mie 倍率
    sun_tint: vec4<f32>, // rgb 太陽色溫染色
};
@group(0) @binding(10) var<uniform> atmo: AtmoParams;

// ---------------- Transmittance（初始化時一次）----------------
@compute @workgroup_size(8, 8)
fn transmittance(@builtin(global_invocation_id) id: vec3<u32>) {
    let dims = textureDimensions(transmittance_out);
    if id.x >= dims.x || id.y >= dims.y {
        return;
    }
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(dims);
    let rm = transmittance_params(uv);
    let pos = vec3<f32>(0.0, 0.0, rm.x);
    let dir = vec3<f32>(sqrt(max(1.0 - rm.y * rm.y, 0.0)), 0.0, rm.y);
    let t_max = max(ray_sphere(pos, dir, RT), 0.0);
    let steps = 40;
    var od = vec3<f32>(0.0);
    let dt = t_max / f32(steps);
    for (var i = 0; i < steps; i++) {
        let p = pos + dir * (f32(i) + 0.5) * dt;
        od += sample_medium(length(p) - RG, atmo.k.xy).ext * dt;
    }
    textureStore(transmittance_out, id.xy, vec4<f32>(exp(-od), 1.0));
}

// ---------------- Multi-scattering（初始化時一次）----------------
@compute @workgroup_size(8, 8)
fn multiscatter(@builtin(global_invocation_id) id: vec3<u32>) {
    let dims = textureDimensions(ms_out);
    if id.x >= dims.x || id.y >= dims.y {
        return;
    }
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(dims);
    let mu_s = uv.x * 2.0 - 1.0;
    let r = RG + uv.y * (RT - RG) + 1e-3;
    let pos = vec3<f32>(0.0, 0.0, r);
    let sun = vec3<f32>(sqrt(max(1.0 - mu_s * mu_s, 0.0)), 0.0, mu_s);
    let iso = 1.0 / (4.0 * PI);

    var l2 = vec3<f32>(0.0);
    var fms = vec3<f32>(0.0);
    let n_theta = 8;
    let n_phi = 8;
    let steps = 20;
    for (var j = 0; j < n_theta; j++) {
        for (var k = 0; k < n_phi; k++) {
            let cos_t = 1.0 - 2.0 * (f32(j) + 0.5) / f32(n_theta);
            let sin_t = sqrt(max(1.0 - cos_t * cos_t, 0.0));
            let phi = 2.0 * PI * (f32(k) + 0.5) / f32(n_phi);
            let dir = vec3<f32>(sin_t * cos(phi), sin_t * sin(phi), cos_t);
            let t_ground = ray_sphere(pos, dir, RG);
            let t_top = ray_sphere(pos, dir, RT);
            var t_max = t_top;
            if t_ground > 0.0 {
                t_max = t_ground;
            }
            t_max = max(t_max, 0.0);
            let dt = t_max / f32(steps);
            var lum = vec3<f32>(0.0);
            var as1 = vec3<f32>(0.0);
            var tr = vec3<f32>(1.0);
            for (var i = 0; i < steps; i++) {
                let p = pos + dir * (f32(i) + 0.5) * dt;
                let pr = length(p);
                let med = sample_medium(pr - RG, atmo.k.xy);
                let scat = med.scat_r + med.scat_m;
                let seg_t = exp(-med.ext * dt);
                let ext = max(med.ext, vec3<f32>(1e-7));
                let sun_t = transmittance_to_sun(transmittance_tex, lin, pr, dot(p / pr, sun));
                let s = scat * iso * sun_t;
                lum += tr * (s - s * seg_t) / ext;
                as1 += tr * (scat - scat * seg_t) / ext;
                tr *= seg_t;
            }
            if t_ground > 0.0 {
                let p = pos + dir * t_ground;
                let up = normalize(p);
                let sun_t = transmittance_to_sun(transmittance_tex, lin, RG, dot(up, sun));
                lum += tr * sun_t * max(dot(up, sun), 0.0) * GROUND_ALBEDO / PI;
            }
            l2 += lum;
            fms += as1;
        }
    }
    let n = f32(n_theta * n_phi);
    // 球面平均 × 各向同性相函數 × 4π = 平均值。
    l2 = l2 / n;
    fms = fms / n * (4.0 * PI) * iso;
    let psi = l2 / (1.0 - fms);
    textureStore(ms_out, id.xy, vec4<f32>(psi, 1.0));
}

// ---------------- 每幀：沿射線積分（含多重散射 LUT）----------------
struct Integrated {
    lum: vec3<f32>,
    tr: vec3<f32>,
};

fn ms_lookup(r: f32, mu_s: f32) -> vec3<f32> {
    return textureSampleLevel(ms_tex, lin, ms_uv(r, mu_s), 0.0).rgb;
}

fn scatter_segment(p: vec3<f32>, dir: vec3<f32>, sun: vec3<f32>, dt: f32, acc: ptr<function, Integrated>) {
    let pr = length(p);
    let up = p / pr;
    let mu_s = dot(up, sun);
    let med = sample_medium(pr - RG, atmo.k.xy);
    let c = dot(dir, sun);
    let sun_t = transmittance_to_sun(transmittance_tex, lin, pr, mu_s);
    let s = (med.scat_r * rayleigh_phase(c) + med.scat_m * cornette_shanks(c, MIE_G)) * sun_t
        + (med.scat_r + med.scat_m) * ms_lookup(pr, mu_s);
    let seg_t = exp(-med.ext * dt);
    let ext = max(med.ext, vec3<f32>(1e-7));
    (*acc).lum += (*acc).tr * (s - s * seg_t) / ext;
    (*acc).tr *= seg_t;
}

fn camera_atmo_pos() -> vec3<f32> {
    let p = world_to_atmo(frame.camera_pos.xyz, frame.world.y);
    return vec3<f32>(p.xy, max(p.z, RG + 1e-3));
}

@compute @workgroup_size(8, 8)
fn skyview(@builtin(global_invocation_id) id: vec3<u32>) {
    let dims = textureDimensions(skyview_out);
    if id.x >= dims.x || id.y >= dims.y {
        return;
    }
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(dims);
    let cam = camera_atmo_pos();
    let r = length(cam);
    let za = skyview_params(uv, r);
    // 局部座標：up = +z，太陽在 x-z 平面。
    let mu_s = dot(normalize(cam), frame.sun_dir.xyz);
    let sun = vec3<f32>(sqrt(max(1.0 - mu_s * mu_s, 0.0)), 0.0, mu_s);
    let dir = vec3<f32>(sin(za.x) * cos(za.y), sin(za.x) * sin(za.y), cos(za.x));
    let pos = vec3<f32>(0.0, 0.0, r);

    let t_ground = ray_sphere(pos, dir, RG);
    let t_top = ray_sphere(pos, dir, RT);
    var t_max = t_top;
    if t_ground > 0.0 {
        t_max = t_ground;
    }
    t_max = max(t_max, 0.0);
    var acc: Integrated;
    acc.lum = vec3<f32>(0.0);
    acc.tr = vec3<f32>(1.0);
    let steps = 32;
    for (var i = 0; i < steps; i++) {
        let a = f32(i) / f32(steps);
        let b = f32(i + 1) / f32(steps);
        let t0 = t_max * a * a;
        let t1 = t_max * b * b;
        let dt = t1 - t0;
        scatter_segment(pos + dir * (t0 + 0.3 * dt), dir, sun, dt, &acc);
    }
    if t_ground > 0.0 {
        let p = pos + dir * t_ground;
        let up = normalize(p);
        let sun_t = transmittance_to_sun(transmittance_tex, lin, RG, dot(up, sun));
        acc.lum += acc.tr * sun_t * max(dot(up, sun), 0.0) * GROUND_ALBEDO / PI;
    }
    textureStore(skyview_out, id.xy, vec4<f32>(acc.lum, 1.0));
}

// Aerial perspective：每個 (x, y) 一條射線，依序寫入 32 個深度切片。
@compute @workgroup_size(8, 8)
fn aerial(@builtin(global_invocation_id) id: vec3<u32>) {
    let dims = textureDimensions(ap_out);
    if id.x >= dims.x || id.y >= dims.y {
        return;
    }
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(dims.xy);
    let near = world_from_depth(frame.inv_view_proj, uv, 1.0);
    let dir = normalize(near - frame.camera_pos.xyz);
    let pos = camera_atmo_pos();
    let sun = frame.sun_dir.xyz;

    var acc: Integrated;
    acc.lum = vec3<f32>(0.0);
    acc.tr = vec3<f32>(1.0);
    var t_prev = 0.0;
    let slices = dims.z;
    for (var s = 0u; s < slices; s++) {
        let w = f32(s + 1u) / f32(slices);
        let t_end = AP_MAX_KM * w * w;
        let sub = 2;
        let dt = (t_end - t_prev) / f32(sub);
        for (var k = 0; k < sub; k++) {
            let t = t_prev + (f32(k) + 0.5) * dt;
            var p = pos + dir * t;
            // 不讓取樣點掉到行星內。
            let pr = length(p);
            if pr < RG + 1e-3 {
                p = p / pr * (RG + 1e-3);
            }
            scatter_segment(p, dir, sun, dt, &acc);
        }
        t_prev = t_end;
        textureStore(ap_out, vec3<u32>(id.xy, s), vec4<f32>(acc.lum, dot(acc.tr, vec3<f32>(1.0 / 3.0))));
    }
}

// 天空環境光投影到 L2 SH，並算地面太陽照度。單一 workgroup。
const SH_THREADS: u32 = 64u;
const SH_PHI: u32 = 32u;
const SH_THETA: u32 = 16u;
var<workgroup> sh_acc: array<array<vec3<f32>, 9>, 64>;

@compute @workgroup_size(64)
fn sky_sh(@builtin(local_invocation_index) tid: u32) {
    let cam = camera_atmo_pos();
    let r = length(cam);
    let up = cam / r;
    let sun = frame.sun_dir.xyz;
    let e_sun = frame.sun_dir.w;
    let mu_s = dot(up, sun);
    let sun_ground = transmittance_to_sun(transmittance_tex, lin, r, mu_s) * e_sun;
    let n_dirs = SH_PHI * SH_THETA;
    let d_omega = 4.0 * PI / f32(n_dirs);
    let per = n_dirs / SH_THREADS;

    var acc: array<vec3<f32>, 9>;
    for (var i = 0u; i < 9u; i++) {
        acc[i] = vec3<f32>(0.0);
    }
    for (var k = 0u; k < per; k++) {
        let idx = tid * per + k;
        let ip = idx % SH_PHI;
        let it = idx / SH_PHI;
        let cz = 1.0 - 2.0 * (f32(it) + 0.5) / f32(SH_THETA);
        let sz = sqrt(max(1.0 - cz * cz, 0.0));
        let phi = 2.0 * PI * (f32(ip) + 0.5) / f32(SH_PHI);
        let dir = vec3<f32>(sz * cos(phi), sz * sin(phi), cz);
        var radiance: vec3<f32>;
        if cz > -0.02 {
            let suv = skyview_lookup_uv(dir, sun, r);
            radiance = textureSampleLevel(skyview_tex, lin, suv, 0.0).rgb * e_sun;
        } else {
            // 局部地面反彈（近似：一般植被地表反照率）。
            radiance = vec3<f32>(0.10, 0.11, 0.08) / PI * sun_ground * max(mu_s, 0.0);
        }
        let y = sh_basis(dir);
        for (var i = 0u; i < 9u; i++) {
            acc[i] += radiance * y[i] * d_omega;
        }
    }
    for (var i = 0u; i < 9u; i++) {
        sh_acc[tid][i] = acc[i];
    }
    workgroupBarrier();
    if tid < 9u {
        var s = vec3<f32>(0.0);
        for (var t = 0u; t < SH_THREADS; t++) {
            s += sh_acc[t][tid];
        }
        // 餘弦卷積：A0 = π, A1 = 2π/3, A2 = π/4。
        var a = PI;
        if tid >= 4u {
            a = PI / 4.0;
        } else if tid >= 1u {
            a = 2.0 * PI / 3.0;
        }
        sky_out.sh[tid] = vec4<f32>(s * a, 0.0);
    }
    if tid == 0u {
        sky_out.sun_illuminance = vec4<f32>(sun_ground * atmo.sun_tint.rgb, 0.0);
    }
}
