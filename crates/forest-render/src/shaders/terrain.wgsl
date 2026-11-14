// ---- 地形：CDLOD（每個節點一個 N×N 網格 instance，依距離 morph 到上一層）。----

struct TerrainNode {
    origin: vec2<f32>,
    size: f32,
    lod: u32,
};

struct TerrainParams {
    grid: vec4<f32>,                 // x N（每邊 quad 數），y 1/N，z 地形 texel 數，w m/texel
    morph: array<vec4<f32>, 16>,     // 每層 lod：x morph 起點（m），y 終點（m），z 1/(終點-起點)
};

@group(1) @binding(0) var<storage, read> nodes: array<TerrainNode>;
@group(1) @binding(1) var<uniform> tp: TerrainParams;
@group(1) @binding(2) var height_tex: texture_2d<f32>;
@group(1) @binding(3) var normal_tex: texture_2d<f32>;
@group(1) @binding(4) var mask_tex: texture_2d<f32>;
@group(1) @binding(5) var height_sampler: sampler;
@group(1) @binding(6) var material_sampler: sampler;
// (濕度, 河道, 空地, 植被坡度 / (π/2))
@group(1) @binding(7) var aux_tex: texture_2d<f32>;
@group(1) @binding(8) var character_tex: texture_2d<f32>;

struct FloorParams { factor: vec4<f32>, controls: vec4<f32>, }
@group(2) @binding(0) var<uniform> floor_params: FloorParams;
@group(2) @binding(1) var litter_color: texture_2d<f32>;
@group(2) @binding(2) var litter_normal: texture_2d<f32>;
@group(2) @binding(3) var litter_orm: texture_2d<f32>;
@group(2) @binding(4) var litter_sampler: sampler;

const CROWN_CELL: f32 = 12.0; // 遠景樹冠球的間距（m）

struct ProxyParams { grid:vec4<f32>, range:vec4<f32>, }
@group(3) @binding(0) var<uniform> proxy_params:ProxyParams;
@group(3) @binding(1) var proxy_surface:texture_2d<f32>;
fn proxy_at(xy:vec2<f32>)->vec4<f32> {
    if proxy_params.grid.w<0.5 { return vec4<f32>(0.0); }
    let period=proxy_params.range.xy;
    let mirrored=(1.0-abs(fract((xy-proxy_params.grid.xy)/period*0.5)*2.0-1.0))*period;
    let size=vec2<i32>(textureDimensions(proxy_surface));
    let p=clamp(mirrored/proxy_params.grid.z-0.5,vec2<f32>(0.0),vec2<f32>(size-1));
    let b=vec2<i32>(floor(p));let f=fract(p);
    let a=textureLoad(proxy_surface,b,0);let c=textureLoad(proxy_surface,min(b+vec2<i32>(1,0),size-1),0);
    let d=textureLoad(proxy_surface,min(b+vec2<i32>(0,1),size-1),0);let e=textureLoad(proxy_surface,min(b+vec2<i32>(1,1),size-1),0);
    return mix(mix(a,c,f.x),mix(d,e,f.x),f.y);
}

fn terrain_uv(xy: vec2<f32>) -> vec2<f32> {
    return (xy / tp.grid.w + 0.5) / tp.grid.z;
}

fn height_at(xy: vec2<f32>, lod: f32) -> f32 {
    let ground=textureSampleLevel(height_tex, height_sampler, terrain_uv(xy), lod).r;
    let proxy=proxy_at(xy);
    let range=distance(frame.camera_pos.xyz,vec3<f32>(xy,ground));
    let cover=smoothstep(0.15,0.6,proxy.w)*smoothstep(proxy_params.range.z,proxy_params.range.w,range);
    return mix(ground,max(ground,proxy.x),cover);
}

struct TerrainVertex {
    world: vec3<f32>,
    morph: f32,
};

fn terrain_vertex(vid: u32, inst: u32) -> TerrainVertex {
    let node = nodes[inst];
    let n = u32(tp.grid.x);
    let g = vec2<f32>(f32(vid % (n + 1u)), f32(vid / (n + 1u)));
    let spacing = node.size * tp.grid.y;
    let lod = f32(node.lod);
    let xy0 = node.origin + g * spacing;
    let m = tp.morph[node.lod];
    let d = distance(frame.camera_pos.xy, xy0);
    let k = clamp((d - m.x) * m.z, 0.0, 1.0);
    let frac = fract(g * 0.5) * 2.0;
    let xy = node.origin + (g - frac * k) * spacing;
    // Equal world positions must sample equal heights on both sides of a seam.
    let h = height_at(xy, 0.0);
    var o: TerrainVertex;
    o.world = vec3<f32>(xy, h);
    o.morph = k;
    return o;
}

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, @builtin(instance_index) inst: u32) -> VsOut {
    let v = terrain_vertex(vid, inst);
    var o: VsOut;
    o.pos = frame.view_proj * vec4<f32>(v.world, 1.0);
    o.world = v.world;
    return o;
}

@vertex
fn vs_shadow(@builtin(vertex_index) vid: u32, @builtin(instance_index) inst: u32) -> @builtin(position) vec4<f32> {
    let v = terrain_vertex(vid, inst);
    return shadow.view_proj[cascade.index] * vec4<f32>(v.world, 1.0);
}

// ---- 程序化材質 ----

fn pcg2d(v_in: vec2<u32>) -> vec2<u32> {
    var v = v_in * 1664525u + 1013904223u;
    v.x += v.y * 1664525u;
    v.y += v.x * 1664525u;
    v = v ^ (v >> vec2<u32>(16u));
    v.x += v.y * 1664525u;
    v.y += v.x * 1664525u;
    v = v ^ (v >> vec2<u32>(16u));
    return v;
}

fn hash2i(p: vec2<i32>) -> f32 {
    return f32(pcg2d(bitcast<vec2<u32>>(p)).x) * (1.0 / 4294967296.0);
}

// value noise 與解析導數：(值 -1..1, d/dx, d/dy)。
fn noised(x: vec2<f32>) -> vec3<f32> {
    let pf = floor(x);
    let p = vec2<i32>(pf);
    let w = x - pf;
    let u = w * w * w * (w * (w * 6.0 - 15.0) + 10.0);
    let du = 30.0 * w * w * (w * (w - 2.0) + 1.0);
    let a = hash2i(p);
    let b = hash2i(p + vec2<i32>(1, 0));
    let c = hash2i(p + vec2<i32>(0, 1));
    let d = hash2i(p + vec2<i32>(1, 1));
    let k1 = b - a;
    let k2 = c - a;
    let k4 = a - b - c + d;
    let v = a + k1 * u.x + k2 * u.y + k4 * u.x * u.y;
    return vec3<f32>(v * 2.0 - 1.0, 2.0 * du * vec2<f32>(k1 + k4 * u.y, k2 + k4 * u.x));
}

// fbm：依像素覆蓋範圍 footprint（m）淡出過細的 octave，避免閃爍。
fn fbm(p: vec2<f32>, base_freq: f32, octaves: i32, footprint: f32) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    var freq = base_freq;
    var amp = 0.5;
    let rot = mat2x2<f32>(0.8, -0.6, 0.6, 0.8);
    var q = p;
    for (var i = 0; i < octaves; i++) {
        let wavelength = 1.0 / freq;
        let fade = clamp(wavelength / footprint * 0.5 - 1.0, 0.0, 1.0);
        let n = noised(q * freq);
        sum += vec3<f32>(n.x, n.yz * freq) * amp * fade;
        q = rot * q + vec2<f32>(13.1, 7.7);
        freq *= 2.03;
        amp *= 0.5;
    }
    return sum;
}

// 遠景樹冠的「一球一球」：每個 Worley cell 當作一顆樹冠。
// 回傳 x = 球面高度（球心 1 → 邊緣 0），yz = 由該點指向球心的水平向量（cell 單位）。
fn crown_cells(p: vec2<f32>) -> vec3<f32> {
    let g = floor(p);
    var best = 9.0;
    var to_center = vec2<f32>(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let c = vec2<i32>(g) + vec2<i32>(x, y);
            let h = pcg2d(bitcast<vec2<u32>>(c));
            let pt = vec2<f32>(c) + vec2<f32>(h) * (1.0 / 4294967296.0);
            let d = pt - p;
            let dd = dot(d, d);
            if dd < best {
                best = dd;
                to_center = d;
            }
        }
    }
    return vec3<f32>(clamp(1.0 - best * 1.25, 0.0, 1.0), to_center);
}

fn ggx_spec(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, rough: f32, f0: f32) -> f32 {
    let h = normalize(v + l);
    let nh = max(dot(n, h), 0.0);
    let nv = clamp(dot(n, v), 0.05, 1.0);
    let nl = max(dot(n, l), 0.0);
    let a = rough * rough;
    let a2 = a * a;
    let dd = nh * nh * (a2 - 1.0) + 1.0;
    let dist = a2 / (PI * dd * dd);
    let k = a * 0.5;
    let vis = 0.25 / ((nl * (1.0 - k) + k) * (nv * (1.0 - k) + k));
    let f = f0 + (1.0 - f0) * pow(1.0 - max(dot(v, h), 0.0), 5.0);
    return dist * vis * f;
}

struct GOut {
    @location(0) direct: vec4<f32>,
    @location(1) albedo: vec4<f32>,
    @location(2) normal: vec4<f32>,
};

@fragment
fn fs_main(in: VsOut) -> GOut {
    let uv = terrain_uv(in.world.xy);
    let ns = textureSample(normal_tex, material_sampler, uv);
    let n_geo = normalize(ns.xyz);
    let cavity = ns.w;
    let masks = textureSample(mask_tex, material_sampler, uv);
    let aux = textureSample(aux_tex, material_sampler, uv);
    let cam = frame.camera_pos.xyz;
    let v = normalize(cam - in.world);
    let footprint = max(length(fwidth(in.world)), 1e-3);

    // 多尺度噪聲：macro（~90 m）、patches（~7 m 斑塊）、detail（~2.5 m）、fine（~0.6 m）。
    let macro_n = fbm(in.world.xy, 1.0 / 90.0, 3, footprint);
    let patches = fbm(in.world.xy + vec2<f32>(91.7, 13.3), 1.0 / 7.0, 3, footprint);
    let detail = fbm(in.world.xy, 1.0 / 2.5, 4, footprint);
    let fine = fbm(in.world.xy + vec2<f32>(5.1, 77.9), 1.0 / 0.5, 4, footprint);
    let slope = 1.0 - n_geo.z;

    // 材質權重：岩石（陡坡 / 裸地遮罩），泥土（中坡），植被地表（其餘）。
    // 河床：深色濕泥 / 礫石（河道遮罩），不再把河道的「裸地」當成岩石。
    let bed_w = smoothstep(0.2, 0.6, aux.y + detail.x * 0.08);
    let bare = masks.w * (1.0 - smoothstep(0.05, 0.3, aux.y));
    let rock_w = (1.0 - bed_w) * smoothstep(0.30, 0.45, slope + macro_n.x * 0.08 + detail.x * 0.04 + bare * 0.25);
    let dirt_w = (1.0 - rock_w) * smoothstep(0.14, 0.26, slope + macro_n.x * 0.06 + detail.x * 0.05 + patches.x * 0.04);
    let veg_w = max(1.0 - rock_w - dirt_w - bed_w, 0.0);

    // 植被地表：草（乾 / 濕）、林床落葉、苔蘚，依遮罩與斑塊噪聲混合。
    let dry = clamp(0.5 + macro_n.x * 0.9 + patches.x * 0.3, 0.0, 1.0);
    let grass = mix(vec3<f32>(0.055, 0.092, 0.028), vec3<f32>(0.125, 0.118, 0.055), dry);
    let litter = mix(vec3<f32>(0.072, 0.062, 0.036), vec3<f32>(0.105, 0.085, 0.050), clamp(0.5 + fine.x, 0.0, 1.0));
    let moss = vec3<f32>(0.045, 0.072, 0.025);
    let forest = clamp(masks.x * 1.2 - masks.z * 0.3 + patches.x * 0.5, 0.0, 1.0);
    var veg = mix(grass, litter, smoothstep(0.35, 0.65, forest));
    veg = mix(veg, moss, smoothstep(0.1, 0.5, patches.x + detail.x * 0.4) * 0.35 * forest);
    let dirt = mix(vec3<f32>(0.13, 0.098, 0.066), vec3<f32>(0.17, 0.135, 0.095), clamp(dry + fine.x * 0.4, 0.0, 1.0));
    let rock = mix(vec3<f32>(0.125, 0.098, 0.070), vec3<f32>(0.20, 0.165, 0.125), clamp(0.5 + detail.x + fine.x * 0.3, 0.0, 1.0));
    let gravel = clamp(0.5 + fine.x * 1.4 + detail.x * 0.6, 0.0, 1.0);
    let bed = mix(vec3<f32>(0.040, 0.036, 0.029), vec3<f32>(0.085, 0.080, 0.070), smoothstep(0.55, 0.75, gravel));
    var albedo = veg * veg_w + dirt * dirt_w + rock * rock_w + bed * bed_w;
    // 地形外圈（鏡像延伸、沒有樹實例）：以樹密度著上遠景樹冠色。
    // 地形外：沒有樹實例，完全以樹冠色代表；地形內遠處：填補稀疏化 LOD 之間的縫隙（地面本來就看不到）。
    let outside = in.world.x < 0.0 || in.world.y < 0.0 || in.world.x > frame.world.x || in.world.y > frame.world.x;
    // 小溪溝藏在樹冠下；只有夠寬的河道才在遠處露出來。
    let canopy_cover = max(tree_cover(masks.x), 0.0) * (1.0 - smoothstep(0.75, 0.95, aux.y));
    let stand = stand_tint(textureSample(character_tex, material_sampler, uv).r + macro_n.x * 0.25);
    let dist = distance(cam, in.world);
    let far_canopy = canopy_cover * select(0.9 * smoothstep(150.0, 600.0, dist), 1.0, outside);
    // 外圈沒有真實樹冠的自遮蔽，用較暗、變化較大的顏色接近遠處實際樹冠的平均亮度。
    let proxy = proxy_at(in.world.xy);
    let canopy_col = CANOPY_ALBEDO * stand * (0.8 + 0.3 * clamp(0.5+macro_n.x*1.5 + (proxy.z-0.5)*0.4*proxy_params.grid.w,0.0,1.0));
    albedo = mix(albedo, canopy_col * (0.82 + 0.36 * clamp(0.5 + macro_n.x + patches.x * 0.6 + detail.x * 0.3, 0.0, 1.0)), far_canopy);
    albedo *= 0.8 + 0.4 * clamp(0.5 + detail.x * 0.5 + fine.x * 0.35, 0.0, 1.0);
    // 林下：隔一段距離看，樹冠縫隙裡是林下層的暗綠，不是土色地面（近處才看得到落葉與泥土）。
    let under = canopy_cover * smoothstep(30.0, 110.0, dist) * (1.0 - far_canopy);
    albedo = mix(albedo, CANOPY_ALBEDO * stand * 0.5, under);

    // Scanned leaf litter hands over to the distant canopy material smoothly.
    // Alpha in an atlas exposes soil between leaves instead of becoming black.
    let floor_uv = in.world.xy / 0.65;
    let floor_uv2 = vec2<f32>(floor_uv.x * 0.68 - floor_uv.y * 0.51,
        floor_uv.x * 0.51 + floor_uv.y * 0.68) + vec2<f32>(7.37, 19.13);
    let litter_a = textureSample(litter_color, litter_sampler, floor_uv) * floor_params.factor;
    let litter_b = textureSample(litter_color, litter_sampler, floor_uv2) * floor_params.factor;
    let coverage = litter_a.a + litter_b.a * (1.0 - litter_a.a);
    let litter_sample = vec4<f32>((litter_a.rgb * litter_a.a + litter_b.rgb * litter_b.a * (1.0 - litter_a.a)) / max(coverage, 1e-4), coverage);
    let nm_a = textureSample(litter_normal, litter_sampler, floor_uv).rg * 2.0 - 1.0;
    let nm_b = textureSample(litter_normal, litter_sampler, floor_uv2).rg * 2.0 - 1.0;
    let litter_nm = mix(vec2<f32>(nm_b.x * 0.8 + nm_b.y * 0.6, -nm_b.x * 0.6 + nm_b.y * 0.8), nm_a, litter_a.a);
    let litter_properties = mix(textureSample(litter_orm, litter_sampler, floor_uv2).rgb,
        textureSample(litter_orm, litter_sampler, floor_uv).rgb, litter_a.a);
    let litter_cover = floor_params.controls.x * litter_sample.a * (1.0 - far_canopy) * (1.0 - under)
        * (1.0 - smoothstep(60.0, 160.0, dist)) * (1.0 - rock_w) * (1.0 - bed_w);
    let damp = 1.0 - 0.35 * aux.x;
    albedo = mix(albedo, litter_sample.rgb * damp, litter_cover);

    // 細節法線：高度場 bump（岩石最強），加上細尺度的凹凸。
    let bump = mix(0.22, 0.4, rock_w) + dirt_w * 0.08;
    let grad = detail.yz * bump + fine.yz * 0.05;
    // 樹冠球：球頂朝天、側面朝外，縫隙暗。像素涵蓋範圍接近樹冠大小時淡出成平均值。
    let crown_fade = far_canopy * clamp(CROWN_CELL / (footprint * 2.2) - 0.35, 0.0, 1.0);
    let crown = crown_cells(in.world.xy / CROWN_CELL + patches.yz * 0.02);
    let crown_grad = crown.yz * 1.7 * crown_fade;
    albedo *= mix(1.0, mix(0.52, 1.16, crown.x), crown_fade);
    let base_n = normalize(n_geo + vec3<f32>(-mix(grad,crown_grad,far_canopy),0.0));
    let tangent = normalize(vec3<f32>(1.0, 0.0, 0.0) - base_n * base_n.x);
    let bitangent = cross(base_n, tangent);
    let n = normalize(base_n + (tangent * litter_nm.x + bitangent * litter_nm.y)
        * litter_cover * floor_params.controls.y * 0.6);
    // 細節凹處的遮蔽（便宜的 micro AO）。
    let micro_ao = clamp(0.8 + detail.x * 0.35 + fine.x * 0.15, 0.45, 1.0);

    let l = sun_direction();
    let nl = max(dot(n, l), 0.0);
    let geo_nl = dot(n_geo, l);
    var vis = 0.0;
    if geo_nl > 0.0 {
        vis = sun_shadow(in.world, n_geo);
    }
    let rough = mix(mix(mix(0.9, 0.7, rock_w), 0.35, bed_w),
        clamp(litter_properties.g * floor_params.controls.w, 0.35, 1.0), litter_cover * floor_params.controls.z);
    let spec = min(ggx_spec(n, v, l, rough, 0.04), 4.0) * clamp(dot(n_geo, v) * 4.0, 0.0, 1.0);
    // 遠景樹冠：與幾何樹 / voxel 相同的 wrap 漫射 + 葉片透光，亮度才接得上。
    let nl_canopy = max(nl * 0.8 + 0.2, 0.0) + 0.12;
    let sun_e = sun_illuminance() * cloud_transmittance(in.world) * mix(nl, nl_canopy, far_canopy) * vis * smoothstep(-0.05, 0.1, geo_nl) * mix(1.0, micro_ao, 0.5);
    // 樹下：天空被樹冠遮住（直射光的遮蔽由 CSM 提供）。
    let crown_ao = mix(1.0, mix(0.35, 1.15, crown.x), crown_fade);
    let canopy_ao = crown_ao * mix(1.0, 0.6, smoothstep(0.2, 0.9, masks.x)) * (1.0 - 0.5 * far_canopy) * (1.0 - 0.75 * under);
    let ao = clamp(cavity, 0.0, 1.0) * micro_ao * canopy_ao
        * mix(1.0, litter_properties.r, litter_cover * floor_params.controls.z);
    let radiance = albedo / PI * sun_e + sun_e * spec * (mix(0.3, 1.0, rock_w) + bed_w * 1.5) * (1.0 - far_canopy) * (1.0 - smoothstep(250.0, 1200.0, dist));
    var o: GOut;
    o.direct = vec4<f32>(radiance * pre_exposure(), 1.0);
    o.albedo = vec4<f32>(albedo, ao);
    o.normal = vec4<f32>(encode_normal(n), motion_vector(in.world, in.world));
    return o;
}
