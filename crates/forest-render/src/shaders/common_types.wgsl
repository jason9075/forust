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
    clouds: vec4<f32>,         // x 開關，y 雲底 z（m），z 雲層厚度（m），w 消光（1/m）
    taa: vec4<f32>,            // xy UV jitter，z 上一幀時間，w TAA enabled
    trail: vec4<f32>,          // 小徑距離圖：xy origin，zw size (m)
    zone: vec4<f32>,           // x 地形 z=0 的海拔（m，植物帶用），y 濕度 0..1，z 除錯檢視編號
    cloud_shape: vec4<f32>,    // xy 雲場的風位移（m），z 侵蝕強度，w 雲影強度
    valley: vec4<f32>,         // 谷霧：x 消光（1/m），y 霧頂 z（m），z 過渡厚度（m），w 起伏振幅（m）
    valley2: vec4<f32>,        // xy 流動位移（m），z 1/起伏尺度（1/m），w 自陰影強度
    mist: vec4<f32>,           // 山嵐：x 消光（1/m），y 離地厚度（m），z 迎風偏好，w 破碎程度
    mist2: vec4<f32>,          // xy 風向（單位向量），z 1/霧團尺度（1/m），w 累積飄移（m）
    volume: vec4<f32>, // terrain min/max z, volume reach (m), sample count
    cloud_profile:vec4<f32>, // cloud-base relief, boundary thickness (m)
};

// Local 0.25 m distance field of the terrain's finite polyline; bounds in metres.
fn trail_distance(p: vec2<f32>, bounds: vec4<f32>, tex: texture_2d<f32>, lin: sampler) -> f32 {
    let uv = (p - bounds.xy) / bounds.zw;
    let q = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0));
    return textureSampleLevel(tex, lin, q, 0.0).r + length((uv-q)*bounds.zw);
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

// 闊葉樹冠的基準 albedo（線性）：亮度約 0.10。
// T47: halfway from the old saturated yellow-green (0.055, 0.130, 0.018;
// R/G 0.42, B/G 0.14) toward the broadleaf reference foliage chroma
// (out/t46/ref/broadleaf_trail.png, R/G 0.68, B/G 0.27) at equal luminance.
// The full reference chroma includes warm sunlight and went olive once lit.
const CANOPY_ALBEDO: vec3<f32> = vec3<f32>(0.069, 0.125, 0.0275);
// Camera-referred canopy calibration against the Taiwan reference. Apply after
// the packed per-tree tint, so its 0..2 range cannot clip this material gain.
// Geometry, voxel and the terrain surrogate use the same spectral correction.
// T23: T22's (1.95, 1.65, 0.75) stacked with the yellow ends of stand_tint and
// canopy_mood into fluorescent lime. Red is lowered and blue restored here;
// tree-to-tree contrast comes from the wider stand / shade range instead.
fn canopy_reflectance(albedo: vec3<f32>) -> vec3<f32> {
    // The overall level keeps the T22 auto-exposure (sky, cloud and water
    // brightness) unchanged while the deep-green trees lower the canopy mean.
    return albedo * vec3<f32>(2.12, 1.81, 0.86);
}


// 樹遮罩 → 實際樹冠覆蓋率：只有遮罩的核心（崩塌地、河床、空地中央）才露地。
fn tree_cover(mask: f32) -> f32 {
    return smoothstep(0.02, 0.80, mask);
}


// 林相色塊 c（0..1，幾百公尺的斑塊）→ 該片林的色調乘數：深墨綠 → 翠綠 → 新葉黃綠。
fn stand_tint(c: f32) -> vec3<f32> {
    let deep = vec3<f32>(0.52, 0.70, 0.82);
    let mid = vec3<f32>(1.0, 1.0, 1.0);
    let fresh = vec3<f32>(1.14, 1.13, 0.80);
    let t = clamp(c, 0.0, 1.0);
    return mix(mix(deep, mid, smoothstep(0.0, 0.5, t)), fresh, smoothstep(0.5, 1.0, t));
}


// ---- T20 林相坡向與成塊色（散佈逐棵 tint、地形外圈樹冠、地形殼共用同一個函式，交界不跳色）----
// 向陽方位固定為南南東（東 +X、北 +Y），等於預設晴天太陽方位 290°；
// 是植被本身的色差（向陽坡新葉黃綠、背陽坡與溝谷墨綠），不隨當下太陽移動，散佈快取才一致。
const CANOPY_SUNNY_ASPECT: vec2<f32> = vec2<f32>(0.342, -0.940);
fn canopy_hash(c: vec2<i32>) -> f32 {
    var h = bitcast<u32>(c.x) * 0x8da6b343u ^ bitcast<u32>(c.y) * 0xd8163841u;
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    return f32(h ^ (h >> 15u)) / 4294967296.0;
}
fn canopy_vnoise(p: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(canopy_hash(i), canopy_hash(i + vec2<i32>(1, 0)), u.x),
        mix(canopy_hash(i + vec2<i32>(0, 1)), canopy_hash(i + vec2<i32>(1, 1)), u.x), u.y);
}
// n：約 30 m 尺度的地形法線；hollow：溝谷程度 0..1（比周圍平滑地形低多少）。
// Leaf-only albedo multiplier; shaded hollows retain their deep green.
fn canopy_mood(xy: vec2<f32>, n: vec3<f32>, hollow: f32) -> vec3<f32> {
    // 百公尺級黃綠／嫩綠／墨綠成塊交錯（兩個尺度，不是均勻顆粒）。
    let blot = canopy_vnoise(xy / 85.0 + vec2<f32>(17.3, 5.1)) * 0.65 + canopy_vnoise(xy / 31.0 + vec2<f32>(3.7, 41.2)) * 0.35;
    let b = smoothstep(0.22, 0.78, blot) * 2.0 - 1.0;
    let slope = clamp((1.0 - n.z) * 4.0, 0.0, 1.0);
    let facing = dot(n.xy / max(length(n.xy), 1e-4), CANOPY_SUNNY_ASPECT) * slope;
    let s = clamp(facing * 0.65 + b * 0.85 - hollow * 1.2, -1.0, 1.0);
    let sunny = vec3<f32>(1.32, 1.40, 0.84);
    let shade = vec3<f32>(0.62, 0.76, 0.88);
    // Raise neutral foliage modestly and fresh, sun-facing patches more.
    // The negative-aspect endpoint is unchanged; wood never reads this tint.
    return mix(mix(vec3<f32>(1.12, 1.12, 1.0), shade, smoothstep(0.0, 1.0, -s)), sunny, smoothstep(0.0, 1.0, s));
}
// 個別樹冠亮頂暗底（t：0 冠底 → 1 冠頂）；平均約 1，幾何、voxel、地形殼一致。
fn crown_top_tint(t: f32) -> f32 {
    return mix(0.62, 1.22, smoothstep(0.05, 0.95, t));
}

// ---- T10 植物帶（等效海拔，公尺）。數值逐項對應 assets/zones/belts.toml，
// 由 zones.rs 的 palette_matches_belts_toml 測試鎖住；改一邊就改另一邊。----
// 等效海拔 = frame.zone.x + 地形高度 + zone_tex.r；zone_tex.g 是草原場（稜線曝露 + 噪聲）。
const ZONE_FADE: f32 = 125.0;
const ZONE_EDGE_0: f32 = 500.0;
const ZONE_EDGE_1: f32 = 1500.0;
const ZONE_EDGE_2: f32 = 2500.0;
const ZONE_EDGE_3: f32 = 3100.0;
const ZONE_EDGE_4: f32 = 3600.0;
const ZONE_CANOPY_0: vec3<f32> = vec3<f32>(0.083638, 0.178669, 0.015191);
const ZONE_CANOPY_1: vec3<f32> = vec3<f32>(0.08759, 0.144487, 0.019827);
const ZONE_CANOPY_2: vec3<f32> = vec3<f32>(0.085151, 0.135679, 0.022618);
const ZONE_CANOPY_3: vec3<f32> = vec3<f32>(0.063622, 0.107724, 0.023036);
const ZONE_CANOPY_4: vec3<f32> = vec3<f32>(0.046185, 0.079759, 0.010808);
const ZONE_CANOPY_5: vec3<f32> = vec3<f32>(0.077115, 0.127728, 0.065346);
const ZONE_GROUND_0: vec3<f32> = vec3<f32>(0.045, 0.032, 0.018);
const ZONE_GROUND_1: vec3<f32> = vec3<f32>(0.04, 0.033, 0.018);
const ZONE_GROUND_2: vec3<f32> = vec3<f32>(0.035, 0.043, 0.025);
const ZONE_GROUND_3: vec3<f32> = vec3<f32>(0.03, 0.035, 0.02);
const ZONE_GROUND_4: vec3<f32> = vec3<f32>(0.04, 0.042, 0.026);
const ZONE_GROUND_5: vec3<f32> = vec3<f32>(0.12, 0.115, 0.095);
const ZONE_HEIGHT_0: f32 = 20.0;
const ZONE_HEIGHT_1: f32 = 22.0;
const ZONE_HEIGHT_2: f32 = 40.0;
const ZONE_HEIGHT_3: f32 = 28.0;
const ZONE_HEIGHT_4: f32 = 24.0;
const ZONE_HEIGHT_5: f32 = 1.5;

// 相鄰兩帶在帶界兩側各 ZONE_FADE 公尺內混合（共 250 m），與物種的 elevation_fade_m 一致。
fn zone_step(e: f32, edge: f32) -> f32 {
    return smoothstep(edge - ZONE_FADE, edge + ZONE_FADE, e);
}

// 該海拔的平均樹冠 albedo（線性）。
fn zone_canopy(e: f32) -> vec3<f32> {
    var c = mix(ZONE_CANOPY_0, ZONE_CANOPY_1, zone_step(e, ZONE_EDGE_0));
    c = mix(c, ZONE_CANOPY_2, zone_step(e, ZONE_EDGE_1));
    c = mix(c, ZONE_CANOPY_3, zone_step(e, ZONE_EDGE_2));
    c = mix(c, ZONE_CANOPY_4, zone_step(e, ZONE_EDGE_3));
    return mix(c, ZONE_CANOPY_5, zone_step(e, ZONE_EDGE_4));
}

fn zone_ground(e: f32) -> vec3<f32> {
    var c = mix(ZONE_GROUND_0, ZONE_GROUND_1, zone_step(e, ZONE_EDGE_0));
    c = mix(c, ZONE_GROUND_2, zone_step(e, ZONE_EDGE_1));
    c = mix(c, ZONE_GROUND_3, zone_step(e, ZONE_EDGE_2));
    c = mix(c, ZONE_GROUND_4, zone_step(e, ZONE_EDGE_3));
    return mix(c, ZONE_GROUND_5, zone_step(e, ZONE_EDGE_4));
}

// 代表冠高（公尺）：遠景地形殼的樹冠包絡用。
fn zone_height(e: f32) -> f32 {
    var h = mix(ZONE_HEIGHT_0, ZONE_HEIGHT_1, zone_step(e, ZONE_EDGE_0));
    h = mix(h, ZONE_HEIGHT_2, zone_step(e, ZONE_EDGE_1));
    h = mix(h, ZONE_HEIGHT_3, zone_step(e, ZONE_EDGE_2));
    h = mix(h, ZONE_HEIGHT_4, zone_step(e, ZONE_EDGE_3));
    return mix(h, ZONE_HEIGHT_5, zone_step(e, ZONE_EDGE_4));
}

// 相對於楠櫧林帶（既有畫面校準的基準）的色調乘數。
// 針葉樹冠除了葉色較深，尖塔狀的冠層自遮蔽也重，整片林看起來比葉片 albedo 的比例更暗（墨綠）。
// 逐棵樹由散佈乘上物種的 leaf_tint（針葉 = ZONE_CONIFER_TINT），遠景依針葉林佔比內插，兩者平均一致。
const ZONE_CONIFER_TINT: f32 = 0.68;
// T47: conifers are blue-green, not a darker broadleaf yellow-green. Measured
// from the references (out/t46/ref): fir foliage R/G 0.75, B/G 0.44 against
// broadleaf 0.68 / 0.27, i.e. x1.10 red and x1.63 blue at equal green, and
// slightly darker. Per-species hues (`leaf_hue`) vary around this zone mean so
// the per-tree crowns (geometry, voxel) and the far terrain canopy agree.
// T47: direct sun reaching the far / under side of a crown through its gaps
// (analytic crown self-shadow, shared by geometry leaves and voxel crowns).
const CROWN_SELF_SHADOW_FLOOR: f32 = 0.2;
const CONIFER_RGB: vec3<f32> = vec3<f32>(0.79, 0.72, 1.17);
fn zone_canopy_tint(e: f32) -> vec3<f32> {
    return zone_canopy(e) / ZONE_CANOPY_1 * mix(vec3<f32>(1.0), CONIFER_RGB, zone_conifer(e));
}
// Packed RGB8 species hue around CONIFER_RGB (100 = 1.0); 0 = none.
fn unpack_leaf_hue(h: u32) -> vec3<f32> {
    if h == 0u { return vec3<f32>(1.0); }
    return vec3<f32>(f32(h & 255u), f32((h >> 8u) & 255u), f32((h >> 16u) & 255u)) / 100.0;
}

fn zone_ground_tint(e: f32) -> vec3<f32> {
    return zone_ground(e) / ZONE_GROUND_1;
}

// 針葉林佔比：2800 m 以下是闊葉林冠（針葉只成群出現，見 zone_conifer_groves），
// 2800 m 起逐漸混入，3050 m 以上是針葉純林。species.rs 保留闊葉冠層到 2950 m。
const ZONE_CONIFER_START: f32 = 2800.0;
const ZONE_CONIFER_FULL: f32 = 3050.0;
fn zone_conifer(e: f32) -> f32 {
    return smoothstep(ZONE_CONIFER_START, ZONE_CONIFER_FULL, e);
}

// ---- World-fixed value noise shared by GPU scatter and terrain shading, so the tree
// instances and the far canopy colour agree on where a forest edge or conifer grove is. ----
fn edge_hash(p: vec2<i32>) -> f32 {
    var h = (bitcast<u32>(p.x) * 0x9e3779b1u) ^ (bitcast<u32>(p.y) * 0x85ebca77u);
    h ^= h >> 15u;
    h *= 0x2c1b3c6du;
    h ^= h >> 12u;
    h *= 0x297a2d39u;
    h ^= h >> 15u;
    return f32(h >> 8u) * (1.0 / 16777216.0);
}

fn edge_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let c = vec2<i32>(i);
    return mix(mix(edge_hash(c), edge_hash(c + vec2<i32>(1, 0)), u.x),
        mix(edge_hash(c + vec2<i32>(0, 1)), edge_hash(c + vec2<i32>(1, 1)), u.x), u.y);
}

// 空地（forest_terrain 的 clearing_openness）→ 0 林內 … 1 空地中央，與地形端的 smooth(0.25, 0.72) 相同。
fn clearing_core(openness: f32) -> f32 {
    return smoothstep(0.25, 0.72, openness);
}

// 林緣的樹冠覆蓋率：空地周圍不是一刀切的邊界。`wide` 是在 ~20 m 尺度濾過的空地值（aux 的粗 mip），
// 過渡帶因此有數十公尺寬：密度由林內往空地逐漸變疏，再用多尺度噪聲打碎
// （孤立木與樹叢伸進草地、草地伸進林內）。離空地遠的地方等同 tree_cover。
fn forest_edge_cover(mask: f32, wide: f32, p: vec2<f32>) -> f32 {
    if mask <= 0.0 { return 0.0; }
    // Keep zero masks zero (water/root clearances), while thinning the
    // exposed forest edge over a broad density interval with irregular gaps.
    let edge = edge_noise(p/23.0)*0.7+edge_noise(p/83.0+19.1)*0.3-0.5;
    let base = tree_cover(clamp(mask+edge*mask*(1.0-mask)*1.2,0.0,1.0));
    let ring = smoothstep(0.06, 0.22, wide);
    if ring <= 0.0 {
        return base;
    }
    let n = edge_noise(p / 37.0) * 0.50 + edge_noise(p / 13.0 + 17.3) * 0.32 + edge_noise(p / 5.0 + 5.1) * 0.18;
    let stand = 1.0 - smoothstep(0.12, 0.78, wide);
    let graded = smoothstep(0.18, 0.72, stand + (n - 0.5) * 1.0);
    // 河床、陡坡等其他原因造成的低遮罩仍然有效。
    return mix(base, graded * smoothstep(0.0, 0.12, max(mask, wide)), ring);
}

// 針葉樹在闊葉林帶（約 2800 m 以下）的出現率：不是均勻混在林冠裡，而是成群長在
// 潮濕的溝谷（紅檜、扁柏、台灣杉、雲杉）與曝露的稜線（松），其餘地方沒有；
// 往上到 zone_conifer = 1 才處處都是。回傳值乘在物種權重上（群內加重，才看得出「一群」）。
fn zone_conifer_groves(e: f32, moisture: f32, exposure: f32, p: vec2<f32>) -> f32 {
    let grove = smoothstep(0.60, 0.72, edge_noise(p / 190.0 + 41.0) * 0.7 + edge_noise(p / 55.0 + 9.0) * 0.3);
    let habitat = max(smoothstep(0.66, 0.84, moisture), smoothstep(0.62, 0.80, exposure));
    return mix(grove * habitat * 3.0, 1.0, zone_conifer(e));
}

// 森林界線：最高的喬木（冷杉）上限 3600 m，再往上 ZONE_FADE 公尺內消失。
fn zone_treeline(e: f32) -> f32 {
    return 1.0 - smoothstep(ZONE_EDGE_4, ZONE_EDGE_4 + ZONE_FADE, e);
}

// 玉山箭竹草原：鐵杉帶以上的曝露稜線與乾燥面沒有喬木，由箭竹接手。
fn zone_meadow(e: f32, field: f32) -> f32 {
    return smoothstep(2650.0, 3000.0, e) * smoothstep(0.42, 0.62, field);
}

// T52 開闊草坡（芒草原，ADR 0011）：箭竹帶以下的曝露稜線與向陽乾燥坡，只有一部分稜線
// （~500 m 與 ~150 m 的斑塊噪聲）是草坡，林冠退讓給成片芒草、只剩零星孤立木。
// correction = zone_tex.r（等效海拔修正：向陽、背風、乾燥、稜線為負）。
// trail_d = 未加噪聲的步道距離：步道經過略曝露的地面時，有幾段兩側 ~16 m 是芒草。
const GRASSLAND_LO: f32 = 300.0;
const GRASSLAND_HI: f32 = 2500.0;
fn zone_grassland(e: f32, field: f32, correction: f32, trail_d: f32, p: vec2<f32>) -> f32 {
    let belt = smoothstep(GRASSLAND_LO - 150.0, GRASSLAND_LO + 150.0, e)
        * (1.0 - smoothstep(GRASSLAND_HI - 150.0, GRASSLAND_HI + 150.0, e));
    if belt <= 0.0 { return 0.0; }
    let f = field + clamp(-correction / 200.0, -1.0, 1.0) * 0.12;
    var trail_open = 0.0;
    if trail_d < 16.0 {
        // Only the sunny, dry side (correction below ~+45 m): shaded ravine trail stays forest.
        trail_open = (1.0 - smoothstep(5.0, 16.0, trail_d)) * smoothstep(0.38, 0.52, edge_noise(p / 240.0 + 51.3))
            * smoothstep(45.0, 0.0, correction);
    }
    // Early outs are exact: `ragged` is within ±0.08. Most of the map leaves here.
    if f <= 0.26 && (trail_open <= 0.0 || f <= -0.14) { return 0.0; }
    let patches = edge_noise(p / 520.0 + 23.7) * 0.75 + edge_noise(p / 150.0 + 7.3) * 0.25;
    if patches <= 0.39 && trail_open <= 0.0 { return 0.0; }
    // ~25 m noise breaks the edge so the forest does not end in a contour-parallel wall.
    let ragged = (edge_noise(p / 26.0 + 3.1) - 0.5) * 0.16;
    let slope_open = smoothstep(0.34, 0.62, f + ragged) * smoothstep(0.47, 0.64, patches + ragged);
    return belt * max(slope_open, trail_open * smoothstep(-0.06, 0.10, f + ragged));
}

// 喬木覆蓋倍數（0 = 沒有喬木）。散佈、地形遠景樹冠、地形殼共用，三者才一致。
fn zone_tree_cover(e: f32, field: f32, correction: f32, trail_d: f32, p: vec2<f32>) -> f32 {
    return zone_tree_cover_with(e, field, zone_grassland(e, field, correction, trail_d, p));
}
// Same, for callers that already evaluated `zone_grassland` at this point.
// The grass slope's core is treeless: ADR 0011 first kept ~8% lone trees there,
// which read as trees dotted through the silvergrass (T57). The edge still thins
// and lowers the forest gradually.
fn zone_tree_cover_with(e: f32, field: f32, grassland: f32) -> f32 {
    return zone_treeline(e) * (1.0 - 0.94 * zone_meadow(e, field)) * (1.0 - grassland);
}

// 高山植群帶：裸岩與碎石坡的比例。
fn zone_alpine(e: f32) -> f32 {
    return smoothstep(ZONE_EDGE_4 - 50.0, ZONE_EDGE_4 + 250.0, e);
}
