// ---- 共用型別與數學（無 binding）。與 src/uniforms.rs 逐欄位對齊。----

const PI: f32 = 3.14159265358979;

struct FrameUniforms {
    view: mat4x4<f32>,
    proj: mat4x4<f32>,
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,     // xyz 相機（m），w 近平面（m）
    sun_dir: vec4<f32>,        // xyz 指向太陽，w 大氣頂端照度（lux）
    resolution: vec4<f32>,     // w, h, 1/w, 1/h
    exposure: vec4<f32>,       // x pre-exposure，y EV100，z 時間，w 幀號
    fog: vec4<f32>,            // x 基準消光（1/m），y 高度衰減（1/m），z 基準高度（m），w 最大不透明度
    world: vec4<f32>,          // x 地形邊長（m），y z=0 海拔（km），z m/texel，w texel 數
    camera_forward: vec4<f32>, // xyz 相機前方，w 垂直 fov
    unjittered_view_proj: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>, // 上一幀（無 jitter）
    canopy: vec4<f32>,         // geometry fade start/end, proxy fade start/end (0 disables proxy)
    clouds: vec4<f32>,         // enabled, layer height(m), inverse field scale, reserved
    taa: vec4<f32>,            // xy UV jitter，z 上一幀時間，w TAA enabled
    trail: vec4<f32>,          // 林間小徑：xy 參考點，zw 方向
};

// ---- 林間小徑（與 src/trail.rs 相同的解析曲線）----
const TRAIL_HALF_LENGTH: f32 = 420.0;

// 世界座標 p 到小徑中心線的近似距離（公尺）。trail = (參考點 xy, 方向 xy)。
fn trail_distance(p: vec2<f32>, trail: vec4<f32>) -> f32 {
    let q = p - trail.xy;
    let s = dot(q, trail.zw);
    let f = 9.0 * sin(s * 0.021 + 0.7) + 4.0 * sin(s * 0.057 + 2.1) + 1.2 * sin(s * 0.17 + 4.0);
    let df = 0.189 * cos(s * 0.021 + 0.7) + 0.228 * cos(s * 0.057 + 2.1) + 0.204 * cos(s * 0.17 + 4.0);
    let d = abs(dot(q, vec2<f32>(-trail.w, trail.z)) - f) / sqrt(1.0 + df * df);
    return d + max(abs(s) - TRAIL_HALF_LENGTH, 0.0);
}

struct ShadowUniforms {
    view_proj: array<mat4x4<f32>, 4>,
    splits: vec4<f32>,
    texel_world: vec4<f32>,
    params: vec4<f32>,         // x 邊長，y 1/邊長，z normal offset（texel），w cascade 數
};

struct CascadeIndex {
    index: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
};

struct SkyLighting {
    sh: array<vec4<f32>, 9>,
    sun_illuminance: vec4<f32>,
};

// L2 SH 基底（實數，標準正規化）。
fn sh_basis(n: vec3<f32>) -> array<f32, 9> {
    return array<f32, 9>(
        0.282095,
        0.488603 * n.y,
        0.488603 * n.z,
        0.488603 * n.x,
        1.092548 * n.x * n.y,
        1.092548 * n.y * n.z,
        0.315392 * (3.0 * n.z * n.z - 1.0),
        1.092548 * n.x * n.z,
        0.546274 * (n.x * n.x - n.y * n.y),
    );
}

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// 依 3D 點到相機的距離把 reverse-Z 深度還原成世界座標。
fn world_from_depth(m_inv_vp: mat4x4<f32>, uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let p = m_inv_vp * ndc;
    return p.xyz / p.w;
}

// G-buffer 法線：八面體編碼到 [-1,1]²。
fn oct_wrap(v: vec2<f32>) -> vec2<f32> {
    return (1.0 - abs(v.yx)) * select(vec2<f32>(-1.0), vec2<f32>(1.0), v >= vec2<f32>(0.0));
}

fn encode_normal(n: vec3<f32>) -> vec2<f32> {
    var p = n.xy / (abs(n.x) + abs(n.y) + abs(n.z));
    if n.z < 0.0 {
        p = oct_wrap(p);
    }
    return p;
}

fn decode_normal(e: vec2<f32>) -> vec3<f32> {
    var n = vec3<f32>(e, 1.0 - abs(e.x) - abs(e.y));
    if n.z < 0.0 {
        let w = oct_wrap(n.xy);
        n = vec3<f32>(w, n.z);
    }
    return normalize(n);
}


// ---- 樹冠觀感的共用定義（散佈、幾何樹、voxel、遠景地形都用同一套，才不會在交界跳色）----

// 闊葉樹冠的基準 albedo（線性）：亮度約 0.10 的黃綠。
const CANOPY_ALBEDO: vec3<f32> = vec3<f32>(0.055, 0.130, 0.018);

// 樹遮罩 → 實際樹冠覆蓋率：只有遮罩的核心（崩塌地、河床、空地中央）才露地。
fn tree_cover(mask: f32) -> f32 {
    return smoothstep(0.03, 0.30, mask);
}

// 林相色塊 c（0..1，幾百公尺的斑塊）→ 該片林的色調乘數：深墨綠 → 翠綠 → 新葉黃綠。
fn stand_tint(c: f32) -> vec3<f32> {
    let deep = vec3<f32>(0.70, 0.80, 0.82);
    let mid = vec3<f32>(1.0, 1.0, 1.0);
    let fresh = vec3<f32>(1.30, 1.16, 0.74);
    let t = clamp(c, 0.0, 1.0);
    return mix(mix(deep, mid, smoothstep(0.0, 0.5, t)), fresh, smoothstep(0.5, 1.0, t));
}
