// ---- 不透明 / 後製 pass 的 @group(0)（Renderer::shared().frame_bind_group）。----
// shadow pass 用另一個 group(0)：只有 binding 0、1、7（見 Renderer::shared().shadow_bind_group(c)）。

@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(0) @binding(1) var<uniform> shadow: ShadowUniforms;
@group(0) @binding(2) var shadow_map: texture_depth_2d_array;
@group(0) @binding(3) var shadow_sampler: sampler_comparison;
@group(0) @binding(4) var<storage, read> sky: SkyLighting;
@group(0) @binding(5) var linear_clamp: sampler;
@group(0) @binding(6) var transmittance_lut: texture_2d<f32>;
@group(0) @binding(7) var<uniform> cascade: CascadeIndex;
@group(0) @binding(8) var cloud_field: texture_2d<f32>;
@group(0) @binding(9) var linear_repeat: sampler;
@group(0) @binding(10) var trail_distance_tex: texture_2d<f32>;

fn pre_exposure() -> f32 {
    return frame.exposure.x;
}

fn sun_direction() -> vec3<f32> {
    return frame.sun_dir.xyz;
}

// 地面太陽照度（lux，rgb），已含大氣透射。
fn sun_illuminance() -> vec3<f32> {
    return sky.sun_illuminance.rgb;
}

// 天空（含地面反彈）在法線 n 方向的輻照度（lux）。
fn sky_irradiance(n: vec3<f32>) -> vec3<f32> {
    let y = sh_basis(n);
    var e = vec3<f32>(0.0);
    for (var i = 0u; i < 9u; i++) {
        e += sky.sh[i].rgb * y[i];
    }
    return max(e, vec3<f32>(0.0));
}

fn view_depth(world: vec3<f32>) -> f32 {
    return dot(world - frame.camera_pos.xyz, frame.camera_forward.xyz);
}

fn sample_cascade(c: u32, world: vec3<f32>, n: vec3<f32>) -> f32 {
    let nl = dot(n, sun_direction());
    // normal offset：越斜越多，避免 acne。
    let offset = shadow.texel_world[c] * shadow.params.z * (1.0 + 2.0 * (1.0 - clamp(nl, 0.0, 1.0)));
    let p = world + n * offset;
    let clip = shadow.view_proj[c] * vec4<f32>(p, 1.0);
    let ndc = clip.xyz / clip.w;
    let uv = ndc.xy * vec2<f32>(0.5, -0.5) + 0.5;
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || ndc.z > 1.0 {
        return 1.0;
    }
    let texel = shadow.params.y;
    let z = ndc.z;
    var sum = 0.0;
    // 3x3 個硬體雙線性比較樣本 = 平滑 4x4 PCF。
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let o = vec2<f32>(f32(x), f32(y)) * texel * 0.65;
            sum += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + o, i32(c), z);
        }
    }
    return sum / 9.0;
}

// 太陽可見度 0..1。world = 受光點，n = 幾何法線。
fn sun_shadow(world: vec3<f32>, n: vec3<f32>) -> f32 {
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
    var s = sample_cascade(c, world, n);
    // 在 cascade 末端 15% 與下一層混合，消除接縫。
    let start = select(0.0, shadow.splits[max(c, 1u) - 1u], c > 0u);
    let t = (d - start) / (shadow.splits[c] - start);
    if t > 0.85 {
        let w = (t - 0.85) / 0.15;
        let next = select(1.0, sample_cascade(c + 1u, world, n), c + 1u < count);
        s = mix(s, next, w);
    }
    return s;
}

// 除錯檢視（frame.zone.z，見 tuning.rs 的 DebugView）：0 關、1 陰影 cascade、2 等效海拔、3 濕度。
// 回傳 pre-exposed 的顯示色（直接寫進 direct，albedo 清成 0）。shade = 原本畫面的明暗 0..1。
fn debug_cascade_color(world: vec3<f32>) -> vec3<f32> {
    let d = view_depth(world);
    var c = 0u;
    loop {
        if c >= u32(shadow.params.w) || d < shadow.splits[c] {
            break;
        }
        c++;
    }
    let colors = array<vec3<f32>, 5>(
        vec3<f32>(1.0, 0.25, 0.2), vec3<f32>(0.3, 1.0, 0.3), vec3<f32>(0.25, 0.45, 1.0),
        vec3<f32>(1.0, 0.9, 0.2), vec3<f32>(0.5, 0.5, 0.5));
    return colors[min(c, 4u)];
}

// 等效海拔色階：每 500 m 一階（低海拔綠 → 霧林帶青藍 → 高山紫白），100 m 等高線。
fn debug_elevation_color(elev: f32) -> vec3<f32> {
    let t = clamp(elev / 3600.0, 0.0, 1.0);
    let band = floor(t * 7.2) / 7.2;
    let col = mix(mix(vec3<f32>(0.1, 0.7, 0.15), vec3<f32>(0.1, 0.5, 0.9), smoothstep(0.2, 0.6, band)),
        vec3<f32>(0.95, 0.8, 1.0), smoothstep(0.6, 1.0, band));
    let line = smoothstep(0.0, 6.0, abs(fract(elev / 100.0 + 0.5) - 0.5) * 100.0);
    return col * mix(0.35, 1.0, line);
}

// 世界座標 → 本幀與上一幀（皆無 jitter）的螢幕 uv 差（prev - cur）。
fn motion_vector(world_now: vec3<f32>, world_prev: vec3<f32>) -> vec2<f32> {
    let c = frame.unjittered_view_proj * vec4<f32>(world_now, 1.0);
    let p = frame.prev_view_proj * vec4<f32>(world_prev, 1.0);
    let uc = c.xy / c.w * vec2<f32>(0.5, -0.5);
    let up = p.xy / max(p.w, 1e-6) * vec2<f32>(0.5, -0.5);
    return up - uc;
}

fn debug_lod_color(lod:u32)->vec3<f32> {
    let colors=array<vec3<f32>,8>(vec3<f32>(0.1,1.0,0.15),vec3<f32>(0.35,0.9,0.1),vec3<f32>(0.9,0.9,0.1),vec3<f32>(1.0,0.45,0.05),vec3<f32>(1.0,0.1,0.05),vec3<f32>(0.85,0.05,0.4),vec3<f32>(0.5,0.1,1.0),vec3<f32>(0.15,0.7,1.0));
    return colors[min(lod,7u)];
}
