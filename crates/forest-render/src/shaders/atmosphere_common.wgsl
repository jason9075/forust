// ---- 物理大氣（Hillaire 2020 "A Scalable and Production Ready Sky and Atmosphere"）。----
// 單位：公里。行星中心在原點，世界 (x, y, z) 公尺 → 大氣座標 (x/1000, y/1000, RG + 海拔 + z/1000)。
// 所有 LUT 存的是「每單位大氣頂端太陽照度」的輻射亮度，使用時乘 frame.sun_dir.w。

const RG: f32 = 6360.0;
const RT: f32 = 6460.0;
const RAYLEIGH_SCAT: vec3<f32> = vec3<f32>(5.802e-3, 13.558e-3, 33.1e-3);
const RAYLEIGH_H: f32 = 8.0;
// 比 Hillaire 的「晴朗」預設濃約 10 倍：溫帶山谷常見的霾，能見度約 50 km。
const MIE_SCAT: f32 = 3.6e-2;
const MIE_EXT: f32 = 4.0e-2;
const MIE_H: f32 = 1.2;
const MIE_G: f32 = 0.8;
const OZONE_ABS: vec3<f32> = vec3<f32>(0.650e-3, 1.881e-3, 0.085e-3);
// 與地形平均反照率相近，讓鏡像地形外的「地面」與地形銜接。
const GROUND_ALBEDO: vec3<f32> = vec3<f32>(0.08, 0.10, 0.05);
// 太陽角半徑（弧度）。
const SUN_ANGULAR_RADIUS: f32 = 0.004675;

const AP_MAX_KM: f32 = 32.0;
const AP_SLICES: f32 = 32.0;

struct Medium {
    scat_r: vec3<f32>,
    scat_m: vec3<f32>,
    ext: vec3<f32>,
};

// k = (Rayleigh 倍率, Mie 倍率)，來自調參（RenderTuning::atmosphere）。
fn sample_medium(h_km: f32, k: vec2<f32>) -> Medium {
    let h = max(h_km, 0.0);
    let dr = exp(-h / RAYLEIGH_H) * k.x;
    let dm = exp(-h / MIE_H) * k.y;
    let doz = max(0.0, 1.0 - abs(h - 25.0) / 15.0);
    var m: Medium;
    m.scat_r = RAYLEIGH_SCAT * dr;
    m.scat_m = vec3<f32>(MIE_SCAT * dm);
    m.ext = m.scat_r + vec3<f32>(MIE_EXT * dm) + OZONE_ABS * doz;
    return m;
}

// 自 o 沿 d 與半徑 r 的球（中心在原點）最近的正交點；沒有則 -1。
fn ray_sphere(o: vec3<f32>, d: vec3<f32>, r: f32) -> f32 {
    let b = dot(o, d);
    let c = dot(o, o) - r * r;
    let disc = b * b - c;
    if disc < 0.0 {
        return -1.0;
    }
    let s = sqrt(disc);
    let t0 = -b - s;
    let t1 = -b + s;
    if t0 > 0.0 {
        return t0;
    }
    if t1 > 0.0 {
        return t1;
    }
    return -1.0;
}

fn rayleigh_phase(c: f32) -> f32 {
    return 3.0 / (16.0 * PI) * (1.0 + c * c);
}

fn cornette_shanks(c: f32, g: f32) -> f32 {
    let g2 = g * g;
    let k = 3.0 / (8.0 * PI) * (1.0 - g2) / (2.0 + g2);
    return k * (1.0 + c * c) / pow(max(1.0 + g2 - 2.0 * g * c, 1e-4), 1.5);
}

// Bruneton 參數化。
fn transmittance_uv(r: f32, mu: f32) -> vec2<f32> {
    let h = sqrt(RT * RT - RG * RG);
    let rho = sqrt(max(r * r - RG * RG, 0.0));
    let disc = r * r * (mu * mu - 1.0) + RT * RT;
    let d = max(0.0, -r * mu + sqrt(max(disc, 0.0)));
    let d_min = RT - r;
    let d_max = rho + h;
    return vec2<f32>((d - d_min) / (d_max - d_min), rho / h);
}

fn transmittance_params(uv: vec2<f32>) -> vec2<f32> {
    let h = sqrt(RT * RT - RG * RG);
    let rho = h * uv.y;
    let r = sqrt(rho * rho + RG * RG);
    let d_min = RT - r;
    let d_max = rho + h;
    let d = d_min + uv.x * (d_max - d_min);
    var mu = 1.0;
    if d > 0.0 {
        mu = (h * h - rho * rho - d * d) / (2.0 * r * d);
    }
    return vec2<f32>(r, clamp(mu, -1.0, 1.0));
}

// 從半徑 r、天頂餘弦 mu 往外到大氣頂的透射率；被行星擋住時為 0。
fn transmittance_to_sun(lut: texture_2d<f32>, s: sampler, r: f32, mu: f32) -> vec3<f32> {
    let horizon = -sqrt(max(1.0 - (RG * RG) / (r * r), 0.0));
    if mu < horizon {
        return vec3<f32>(0.0);
    }
    return textureSampleLevel(lut, s, transmittance_uv(r, mu), 0.0).rgb;
}

fn ms_uv(r: f32, mu_s: f32) -> vec2<f32> {
    let u = clamp(mu_s * 0.5 + 0.5, 0.0, 1.0);
    let v = clamp((r - RG) / (RT - RG), 0.0, 1.0);
    // 對齊到 32x32 texel 中心。
    return vec2<f32>(u, v) * (31.0 / 32.0) + 0.5 / 32.0;
}

fn world_to_atmo(p: vec3<f32>, ground_km: f32) -> vec3<f32> {
    return vec3<f32>(p.x * 1e-3, p.y * 1e-3, RG + ground_km + max(p.z, 0.0) * 1e-3);
}

// ---- Sky-view LUT 參數化：地平線附近較密；u 為與太陽的方位角差（0 = 太陽側）。----
fn skyview_uv(r: f32, view_zenith_cos: f32, cos_az: f32) -> vec2<f32> {
    let vhor = sqrt(max(r * r - RG * RG, 0.0));
    let beta = acos(clamp(vhor / r, -1.0, 1.0));
    let zh = PI - beta;
    let vz = acos(clamp(view_zenith_cos, -1.0, 1.0));
    var v: f32;
    if vz < zh {
        let c = vz / zh;
        v = (1.0 - sqrt(max(1.0 - c, 0.0))) * 0.5;
    } else {
        let c = (vz - zh) / max(beta, 1e-5);
        v = sqrt(clamp(c, 0.0, 1.0)) * 0.5 + 0.5;
    }
    let u = sqrt(acos(clamp(cos_az, -1.0, 1.0)) / PI);
    return vec2<f32>(u, v);
}

// 回傳 (view_zenith 角, 方位角)。
fn skyview_params(uv: vec2<f32>, r: f32) -> vec2<f32> {
    let vhor = sqrt(max(r * r - RG * RG, 0.0));
    let beta = acos(clamp(vhor / r, -1.0, 1.0));
    let zh = PI - beta;
    var vz: f32;
    if uv.y < 0.5 {
        let c = 1.0 - uv.y * 2.0;
        vz = (1.0 - c * c) * zh;
    } else {
        let c = uv.y * 2.0 - 1.0;
        vz = zh + c * c * beta;
    }
    return vec2<f32>(vz, uv.x * uv.x * PI);
}

fn skyview_lookup_uv(view_dir: vec3<f32>, sun: vec3<f32>, r: f32) -> vec2<f32> {
    let hv = view_dir.xy;
    let hs = sun.xy;
    var cos_az = 1.0;
    let lv = length(hv);
    let ls = length(hs);
    if lv > 1e-5 && ls > 1e-5 {
        cos_az = dot(hv, hs) / (lv * ls);
    }
    return skyview_uv(r, view_dir.z, cos_az);
}

// AP 3D LUT 的 w 座標（0..1，含半 texel 偏移）與近處淡入權重。
fn ap_coord(dist_km: f32) -> vec2<f32> {
    let w = sqrt(clamp(dist_km / AP_MAX_KM, 0.0, 1.0));
    let fade = clamp(w * AP_SLICES, 0.0, 1.0);
    return vec2<f32>(max(w - 0.5 / AP_SLICES, 0.5 / AP_SLICES), fade);
}
