// ---- GPU 散佈：每個 workgroup 處理一個 tile 請求，jittered grid + 遮罩 + 物種適性。----

struct Species {
    asset: u32,
    layer: u32,
    weight: f32,        // 相對密度（manifest density_per_m2）
    clump_scale: f32,   // 叢聚噪聲尺度（公尺）
    moist_lo: f32,
    moist_hi: f32,
    shade: f32,         // -1 偏好空地 … +1 偏好林下
    slope_max: f32,     // 弧度
    alt_lo: f32,        // 相對海拔（0..1）
    alt_hi: f32,
    scale_min: f32,
    scale_max: f32,
    height: f32,
    floor_detail: u32,
};

struct LayerInfo {
    first_species: u32,
    species_count: u32,
    cells: u32,          // 每邊 cell 數
    capacity: u32,       // 每 tile slot 數
    slot_base: u32,      // 該層第一個 slot 的實例編號
    target_density: f32, // 遮罩 = 1 時的每平方公尺密度
    sink: f32,           // 沉入地面（公尺，乘 scale）
    _pad: f32,
};

struct ScatterParams {
    layers: array<LayerInfo, 3>,
    tile_size: f32,
    extent: f32,          // 地形邊長
    m_per_texel: f32,
    texels: f32,
    height_min: f32,
    height_max: f32,
    seed: u32,
    request_count: u32,
    trail: vec4<f32>,
};

struct TileRequest {
    tile_x: i32,
    tile_y: i32,
    slot: u32,
    layer: u32,
};

@group(0) @binding(0) var<uniform> params: ScatterParams;
@group(0) @binding(1) var<storage, read> requests: array<TileRequest>;
@group(0) @binding(2) var<storage, read> species: array<Species>;
@group(0) @binding(3) var<storage, read_write> instances: array<VegInstance>;
@group(0) @binding(4) var height_tex: texture_2d<f32>;
@group(0) @binding(5) var mask_tex: texture_2d<f32>;
@group(0) @binding(6) var aux_tex: texture_2d<f32>;
@group(0) @binding(7) var lin: sampler;
@group(0) @binding(8) var character_tex: texture_2d<f32>;
@group(0) @binding(9) var trail_distance_tex: texture_2d<f32>;
@group(0) @binding(10) var<storage,read_write> visibility:array<u32>;

var<workgroup> tile_count: atomic<u32>;

fn tex_uv(p: vec2<f32>) -> vec2<f32> {
    return (p / params.m_per_texel + 0.5) / params.texels;
}

fn hash3(a: u32, b: u32, c: u32) -> u32 {
    return hash_u32(a ^ hash_u32(b ^ hash_u32(c + params.seed)));
}

fn value_noise(p: vec2<f32>, seed: u32) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    let ix = bitcast<u32>(i32(i.x));
    let iy = bitcast<u32>(i32(i.y));
    let a = hash_f(hash3(ix, iy, seed));
    let b = hash_f(hash3(ix + 1u, iy, seed));
    let c = hash_f(hash3(ix, iy + 1u, seed));
    let d = hash_f(hash3(ix + 1u, iy + 1u, seed));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn band(x: f32, lo: f32, hi: f32) -> f32 {
    return smoothstep(lo - 0.12, lo + 0.12, x) * (1.0 - smoothstep(hi - 0.12, hi + 0.12, x));
}

@compute @workgroup_size(256)
fn scatter(@builtin(workgroup_id) wg: vec3<u32>, @builtin(num_workgroups) groups:vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    let request=wg.x+wg.y*groups.x;
    if request>=params.request_count { return; }
    let req = requests[request];
    let info = params.layers[req.layer];
    let base = info.slot_base + req.slot * info.capacity;
    // 清空 tile 的所有 slot。
    for (var k = lid; k < info.capacity; k += 256u) {
        var e: VegInstance;
        e.asset = INVALID;
        instances[base + k] = e;
        visibility[base + k] = 0u;
    }
    if lid == 0u {
        atomicStore(&tile_count, 0u);
    }
    workgroupBarrier();
    storageBarrier();

    let cell = params.tile_size / f32(info.cells);
    let cell_area = cell * cell;
    let origin = vec2<f32>(f32(req.tile_x), f32(req.tile_y)) * params.tile_size;
    let n_cells = info.cells * info.cells;
    let tx = bitcast<u32>(req.tile_x);
    let ty = bitcast<u32>(req.tile_y);
    for (var c = lid; c < n_cells; c += 256u) {
        let cx = c % info.cells;
        let cy = c / info.cells;
        let h = hash3(tx * 4099u + cx, ty * 7919u + cy, req.layer * 977u);
        let j = vec2<f32>(hash_f(h), hash_f(h ^ 0x9e3779b9u));
        let p = origin + (vec2<f32>(f32(cx), f32(cy)) + j) * cell;
        if p.x < 0.0 || p.y < 0.0 || p.x >= params.extent || p.y >= params.extent {
            continue;
        }
        let uv = tex_uv(p);
        let m = textureSampleLevel(mask_tex, lin, uv, 0.0);
        let aux = textureSampleLevel(aux_tex, lin, uv, 0.0); // moisture, channel, clearing, veg slope/(π/2)
        let height = textureSampleLevel(height_tex, lin, uv, 0.0).r;
        var layer_mask = tree_cover(m.x);
        // 林下與地被：樹冠下整片都長（林床要被蕨類 / 草本蓋滿），林外才看各自的遮罩。
        if req.layer == LAYER_UNDERSTORY {
            layer_mask = max(m.y, layer_mask);
        } else if req.layer == LAYER_GROUND {
            layer_mask = max(m.z, layer_mask);
        }
        // 小徑：踩實的路面不長東西，路緣的邊界用噪聲打散；樹離路心至少 ~1.5 m。
        let trail_d = trail_distance(p, params.trail, trail_distance_tex, lin) + (value_noise(p / 1.7, 4231u) - 0.5) * 0.7;
        if req.layer == LAYER_TREE {
            layer_mask *= smoothstep(1.2, 2.2, trail_d);
        } else {
            layer_mask *= smoothstep(0.6, 1.05, trail_d);
        }
        layer_mask *= 1.0 - smoothstep(0.2, 0.6, aux.y);   // 河床不長
        let canopy = tree_cover(m.x);
        let slope = aux.w * 1.5707963;
        let alt = (height - params.height_min) / max(params.height_max - params.height_min, 1.0);

        // 各物種權重：manifest 密度 × 適性 × 叢聚。
        let clump_floor = select(0.06, 0.7, req.layer == LAYER_TREE);
        var total = 0.0;
        var max_w = 0.0;
        for (var s = 0u; s < info.species_count; s++) {
            let sp = species[info.first_species + s];
            var suit = band(aux.x, sp.moist_lo, sp.moist_hi);
            suit *= mix(1.0 - canopy, canopy, sp.shade * 0.5 + 0.5) * 0.97 + 0.03;
            suit *= 1.0 - smoothstep(sp.slope_max * 0.7, sp.slope_max, slope);
            suit *= band(alt, sp.alt_lo, sp.alt_hi);
            // Keep low ferns/taro, open the 2–8 m shrub layer for trunk depth.
            if req.layer == LAYER_UNDERSTORY && sp.height > 1.8 && sp.height < 8.0 {
                suit *= mix(0.035, 0.30, smoothstep(4.0, 14.0, trail_d));
            }
            if sp.floor_detail != 0u {
                suit *= 1.0 + 5.0 * (1.0-smoothstep(8.0, 16.0, trail_d));
            }
            let clump = smoothstep(0.25, 0.75, value_noise(p / sp.clump_scale, sp.asset * 131u + 17u));
            total += sp.weight * suit * (clump_floor + (1.0 - clump_floor) * clump);
            max_w = max(max_w, sp.weight);
        }
        if total <= 0.0 {
            continue;
        }
        // 適性：總權重相對於最大物種權重；林下層與地被的物種多半只在部分條件適合，放大 2 倍。
        let boost = select(1.0, 2.0, req.layer != LAYER_TREE);
        let suitability = min(total / max(max_w, 1e-6) * boost, 1.0);
        var prob = info.target_density * layer_mask * suitability * cell_area;
        if req.layer != LAYER_TREE {
            // 林下 / 地被：manifest 密度就是「成片區內」的株 / m²，各物種的片區相加，層密度只是上限。
            prob = min(total, info.target_density) * layer_mask * cell_area;
        }
        let h2 = hash_u32(h ^ 0x51ed27u);
        if hash_f(h2) >= prob {
            continue;
        }
        // 依權重抽物種。
        var pick = hash_f(h2 ^ 0xabcdefu) * total;
        var chosen = info.first_species;
        for (var s = 0u; s < info.species_count; s++) {
            let sp = species[info.first_species + s];
            var suit = band(aux.x, sp.moist_lo, sp.moist_hi);
            suit *= mix(1.0 - canopy, canopy, sp.shade * 0.5 + 0.5) * 0.97 + 0.03;
            suit *= 1.0 - smoothstep(sp.slope_max * 0.7, sp.slope_max, slope);
            suit *= band(alt, sp.alt_lo, sp.alt_hi);
            // Keep low ferns/taro, open the 2–8 m shrub layer for trunk depth.
            if req.layer == LAYER_UNDERSTORY && sp.height > 1.8 && sp.height < 8.0 {
                suit *= mix(0.035, 0.30, smoothstep(4.0, 14.0, trail_d));
            }
            if sp.floor_detail != 0u {
                suit *= 1.0 + 5.0 * (1.0-smoothstep(8.0, 16.0, trail_d));
            }
            let clump = smoothstep(0.25, 0.75, value_noise(p / sp.clump_scale, sp.asset * 131u + 17u));
            let w = sp.weight * suit * (clump_floor + (1.0 - clump_floor) * clump);
            chosen = info.first_species + s;
            if pick < w {
                break;
            }
            pick -= w;
        }
        let sp = species[chosen];
        let slot = atomicAdd(&tile_count, 1u);
        if slot >= info.capacity {
            continue;
        }
        let h3 = hash_u32(h2 ^ 0x1234567u);
        let scale = mix(sp.scale_min, sp.scale_max, hash_f(h3));
        // 色調：林相色塊（成片）× 幾十公尺的小群 × 每棵樹的亮度 / 色相；少數新葉樹特別黃亮。
        var tint = vec3<f32>(1.0);
        let hue = hash_f(h3 ^ 0x77u);
        let bright = hash_f(h3 ^ 0x99u);
        if req.layer == LAYER_TREE {
            let c = textureSampleLevel(character_tex, lin, uv, 0.0).r;
            let grove = value_noise(p / 38.0, 7919u);
            let stand = clamp(c + (grove - 0.5) * 0.5 + (hue - 0.5) * 0.3, 0.0, 1.0);
            tint = stand_tint(stand) * (0.80 + 0.40 * bright);
            if hash_f(h3 ^ 0x4242u) < 0.03 + 0.07 * c {
                tint = vec3<f32>(1.45, 1.28, 0.70) * (0.9 + 0.2 * bright);
            }
        } else {
            // 林下是深綠為主：整體壓暗、去黃，幾公尺的片區之間有深淺，少數新葉較亮。
            let patch_v = value_noise(p / 6.0, 911u);
            let b = (0.62 + 0.22 * patch_v + 0.16 * bright) * select(1.0, 1.25, hash_f(h3 ^ 0x4242u) < 0.06);
            tint = vec3<f32>(b * (0.72 + 0.12 * (hue - 0.5)), b * 0.94, b * (0.88 - 0.12 * (hue - 0.5)));
        }
        if sp.floor_detail == 1u { tint = vec3<f32>(0.94,0.90,0.83); }
        if sp.floor_detail == 2u { tint *= vec3<f32>(0.65,1.0,0.60); }
        let t8 = vec3<u32>(clamp(tint * 128.0, vec3<f32>(0.0), vec3<f32>(255.0)));
        var inst: VegInstance;
        inst.px = p.x;
        inst.py = p.y;
        inst.pz = height - info.sink * scale;
        inst.scale = scale;
        inst.yaw = hash_f(h3 ^ 0x5555u) * 6.2831853;
        inst.asset = sp.asset;
        inst.tint = t8.x | (t8.y << 8u) | (t8.z << 16u) | (sp.floor_detail << 24u);
        inst.rank = hash_f(h3 ^ 0xf00du);
        let du = vec2<f32>(1.0/params.texels, 0.0);
        let dhx = textureSampleLevel(height_tex,lin,uv+du,0.0).r - textureSampleLevel(height_tex,lin,uv-du,0.0).r;
        let dhy = textureSampleLevel(height_tex,lin,uv+du.yx,0.0).r - textureSampleLevel(height_tex,lin,uv-du.yx,0.0).r;
        inst.terrain_normal = pack2x16snorm(encode_normal(normalize(vec3<f32>(-dhx, -dhy, 2.0*params.m_per_texel))));
        instances[base + slot] = inst;
    }
}
