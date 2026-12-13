// ---- 地形：CDLOD（每個節點一個 N×N 網格 instance，依距離 morph 到上一層）。----

struct TerrainNode {
    origin: vec2<f32>,
    size: f32,
    lod: u32,
};

struct TerrainParams {
    grid: vec4<f32>,                 // x N（每邊 quad 數），y 1/N，z 地形 texel 數，w m/texel
    morph: array<vec4<f32>, 16>,     // 每層 lod：x morph 起點（m），y 終點（m），z 1/(終點-起點)
    micro: MicroRelief,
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
// (等效海拔修正 m, 草原場)：見 zones.rs 與 common_types.wgsl 的 zone_*。
@group(1) @binding(9) var zone_tex: texture_2d<f32>;

struct FloorParams { tile_m: vec4<f32>, controls: vec4<f32>, }
@group(2) @binding(0) var<uniform> floor_params: FloorParams;
// 林床材質陣列（0 落葉、1 腐植土、2 苔蘚、3 小徑），與 forest_asset::ground 相同的通道：
// base = sRGB albedo；normal = 切線空間 xy；arhm = AO、粗糙度、高度、金屬。
@group(2) @binding(1) var ground_base: texture_2d_array<f32>;
@group(2) @binding(2) var ground_normal: texture_2d_array<f32>;
@group(2) @binding(3) var ground_arhm: texture_2d_array<f32>;
@group(2) @binding(4) var ground_sampler: sampler;
// 散落的完整落葉：rgb 葉色、a 覆蓋率。
@group(2) @binding(5) var leaf_overlay: texture_2d<f32>;
@group(2) @binding(6) var needle_litter: texture_2d_array<f32>;
// T44 遠景地表材質（0 草地、1 箭竹草原、2 岩壁、3 碎石坡）：base = sRGB albedo，normal = 切線 xy。
// floor_params.controls.z = 一次平鋪的公尺數；0 表示沒有烘焙，維持程序化。
@group(2) @binding(7) var far_base: texture_2d_array<f32>;
@group(2) @binding(8) var far_normal: texture_2d_array<f32>;
const FAR_MEADOW: i32 = 0;
const FAR_BAMBOO: i32 = 1;
const FAR_ROCK: i32 = 2;
const FAR_SCREE: i32 = 3;
// Physical repeat of each layer relative to the baked tile (the generated
// images show tussocks, shrubs, blocks and fragments at these scales).
const FAR_SCALE: vec4<f32> = vec4<f32>(0.75, 0.75, 1.0, 0.4);
// Mean linear albedo each layer was calibrated to (tools/prepare_far_ground.py):
// grass layers modulate the procedural sward by texture / mean, so near and far
// ground keep one tone and the procedural shrub clumps that stand in for faded
// understorey instances remain.
const FAR_MEADOW_MEAN: vec3<f32> = vec3<f32>(0.058, 0.092, 0.021);
const FAR_BAMBOO_MEAN: vec3<f32> = vec3<f32>(0.100, 0.128, 0.030);

const CROWN_CELL: f32 = 12.0;

@group(1) @binding(10) var banks_tex: texture_2d<f32>;
@group(1) @binding(11) var exposure_tex: texture_2d<f32>;
@group(1) @binding(12) var water_depth_tex: texture_2d<f32>;
@group(1) @binding(13) var relief_trail_tex: texture_2d<f32>;

fn terrain_uv(xy: vec2<f32>) -> vec2<f32> {
    return (xy / tp.grid.w + 0.5) / tp.grid.z;
}

fn height_at(xy: vec2<f32>, lod: f32) -> f32 {
    return textureSampleLevel(height_tex,height_sampler,terrain_uv(xy),lod).r;
}

struct TerrainVertex {
    world: vec3<f32>,
    morph: f32,
    normal: vec4<f32>,
};

// ADR 0006: evaluate the original water-grid vertex. Fine triangles inside
// the corridor interpolate those vertices, preserving the original bed.
fn terrain_bank_vertex(xy: vec2<f32>, h: f32, near: f32) -> vec4<f32> {
    if near <= 0.0 || any(xy<vec2<f32>(0.0)) || any(xy>=vec2<f32>(tp.grid.z*tp.grid.w)) {
        return vec4<f32>(0.0);
    }
    let bank = textureSampleLevel(banks_tex,material_sampler,terrain_uv(xy),0.0).r;
    let corridor = smoothstep(0.05,0.25,bank)*near;
    if corridor == 0.0 { return vec4<f32>(0.0); }
    let r = c1_reconstruct(height_tex,xy/tp.grid.w);
    return vec4<f32>((r.x-h)*corridor,r.yz/tp.grid.w*corridor,corridor);
}

fn bank_on_parent(xy: vec2<f32>) -> vec4<f32> {
    if textureSampleLevel(banks_tex,material_sampler,terrain_uv(xy),0.0).r<=0.05 {
        return vec4<f32>(0.0);
    }
    let h = terrain_parent_height(height_tex,xy/tp.grid.w);
    return terrain_bank_vertex(xy,h,1.0-smoothstep(80.0,140.0,distance(frame.camera_pos.xyz,vec3<f32>(xy,h))));
}

fn terrain_vertex_grid(vid: u32, inst: u32, default_n:u32) -> TerrainVertex {
    let node = nodes[inst];
    let detail_n = (node.lod >> 4u) & 255u;
    let n = select(default_n,detail_n,detail_n != 0u);
    let fine = (node.lod & 65536u) != 0u;
    let water_parent = (node.lod & 131072u) != 0u;
    let g = vec2<f32>(f32(vid % (n + 1u)), f32(vid / (n + 1u)));
    let spacing = node.size / f32(n);
    let xy0 = node.origin + g * spacing;
    let m = tp.morph[node.lod & 15u];
    let d = distance(frame.camera_pos.xy, xy0);
    let k = clamp((d - m.x) * m.z, 0.0, 1.0);
    let frac = fract(g * 0.5) * 2.0;
    let xy = node.origin + (g - frac * k) * spacing;
    // Equal world positions must sample equal heights on both sides of a seam.
    var h = height_at(xy, 0.0);
    if node.size<tp.grid.x*tp.grid.w {h=terrain_parent_height(height_tex,xy/tp.grid.w);}
    let distance_m = distance(frame.camera_pos.xyz,vec3<f32>(xy,h));
    var bank = vec4<f32>(0.0);
    var detail = 0.0;
    if fine {
        if water_parent {
            // Use the same 0.5 m triangle on both sides of a patch edge.
            // If all corners are dry, the extra reconstruction has zero weight.
            let t = micro_triangle(xy,0.5);
            bank = bank_on_parent(t.a)*t.w.x + bank_on_parent(t.b)*t.w.y + bank_on_parent(t.c)*t.w.z;
        }
        if distance_m < MICRO_REACH && bank.w == 0.0 {
            let band = micro_bands(distance_m,min(1.0,tp.micro.shape.y/3.0));
            let height = dot(micro_sample(xy,terrain_uv(xy),frame.trail,
                relief_trail_tex,aux_tex,banks_tex,water_depth_tex,height_sampler,tp.micro),band)*tp.micro.shape.x;
            h += height;
            detail = band.x * min(1.0,tp.micro.shape.x);
        }
    } else {
        bank = terrain_bank_vertex(xy,h,1.0-smoothstep(80.0,140.0,distance_m));
    }
    var o: TerrainVertex;
    o.world = vec3<f32>(xy,h+bank.x);
    o.morph = detail;
    o.normal = vec4<f32>(0.0);
    if bank.w > 0.0 {
        o.normal = vec4<f32>(normalize(vec3<f32>(-bank.yz/bank.w,1.0))*bank.w,bank.w);
    }
    return o;
}

struct VsOut {
    // The main pass tests Equal against the depth prepass. Three pipelines
    // share vs_main, but only `@invariant` obliges the driver to produce
    // bit-identical positions when their unused outputs differ.
    @invariant @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) @interpolate(flat) lod:u32,
    // T20 far crown shell lift above the mesh ground (0 outside the band).
    @location(2) lift: f32,
    @location(3) reconstructed_normal: vec4<f32>,
    @location(4) micro: f32,
};

// ---- T20 遠景樹冠殼（ADR 0005）：樹實例範圍外，地形頂點抬到冠頂，
// 片元沿視線走進 12 m 樹冠球場；越過稜線還沒碰到樹冠的視線丟棄，稜線剪影才有一顆顆樹冠。----
// FAR_CROWN_START comes from terrain.rs (shaders::terrain() injects it): the
// CPU near / far node split and this shell must use the same distance.
const FAR_CROWN_END: f32 = FAR_CROWN_START + 600.0;
fn far_crown_weight(world: vec3<f32>) -> f32 {
    return smoothstep(FAR_CROWN_START, FAR_CROWN_END, distance(frame.camera_pos.xyz, world));
}
// 該處的冠頂高度（相對地面，已乘覆蓋率與距離權重）。
fn far_crown_height(xy: vec2<f32>, ground: f32, w: f32) -> f32 {
    let uv = terrain_uv(xy);
    let mask = textureSampleLevel(mask_tex, material_sampler, uv, 3.4).x;
    let zone = textureSampleLevel(zone_tex, material_sampler, uv, 0.0).rg;
    let elev = frame.zone.x + ground + zone.x;
    let n = textureSampleLevel(normal_tex, material_sampler, uv, 3.0).xyz;
    let steep = smoothstep(0.34202015, 0.5, n.z);
    let trail_d = trail_distance(xy, frame.trail, trail_distance_tex, linear_clamp);
    return tree_cover(mask) * zone_tree_cover(elev, zone.y, zone.x, trail_d, xy) * steep * zone_height(elev) * 0.8 * w;
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, @builtin(instance_index) inst: u32) -> VsOut {
    var v = terrain_vertex_grid(vid, inst, u32(tp.grid.x));
    let fw = far_crown_weight(v.world);
    var lift = 0.0;
    if fw > 0.0 { lift = far_crown_height(v.world.xy, v.world.z, fw); }
    v.world.z += lift;
    var o: VsOut;
    o.lift = lift;
    o.reconstructed_normal = v.normal;
    o.pos = frame.view_proj * vec4<f32>(v.world, 1.0);
    o.world = v.world;
    o.lod = nodes[inst].lod & 15u;
    o.micro = v.morph;
    return o;
}

@vertex
fn vs_shadow(@builtin(vertex_index) vid: u32, @builtin(instance_index) inst: u32) -> @builtin(position) vec4<f32> {
    let n = select(SHADOW_GRID_N,u32(tp.grid.x),cascade.index==0u);
    let v = terrain_vertex_grid(vid, inst, n);
    return shadow.view_proj[cascade.index] * vec4<f32>(v.world, 1.0);
}

// ---- 程序化材質 ----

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
        // Later octaves have even smaller wavelengths: once the pixel
        // footprint filters this one out, all remaining contributions are zero.
        if fade <= 0.0 { break; }
        let n = noised(q * freq);
        sum += vec3<f32>(n.x, n.yz * freq) * amp * fade;
        q = rot * q + vec2<f32>(13.1, 7.7);
        freq *= 2.03;
        amp *= 0.5;
    }
    return sum;
}

// Blend evaluated fields, never their world-coordinate frequencies: varying
// a frequency across a kilometre-offset position creates contour-like bands.
fn rock_field(world:vec3<f32>,n:vec3<f32>,frequency:f32,footprint:f32)->vec4<f32> {
    let w0=pow(abs(n),vec3<f32>(4.0));
    let w=w0/max(dot(w0,vec3<f32>(1.0)),1e-4);
    let a=fbm(world.yz+vec2<f32>(21.3,8.2),frequency,4,footprint);
    let b=fbm(world.zx+vec2<f32>(3.4,41.1),frequency,4,footprint);
    let c=fbm(world.xy,frequency,4,footprint);
    let gradient=vec3<f32>(0.0,a.y,a.z)*w.x+vec3<f32>(b.z,0.0,b.y)*w.y
        +vec3<f32>(c.y,c.z,0.0)*w.z;
    return vec4<f32>(a.x*w.x+b.x*w.y+c.x*w.z,gradient);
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

// 溪床石塊：加權、逐顆拉長的 Voronoi 分割。rim = 到最近石縫的（加權）距離差，0 在縫上；
// id = 該顆石頭固定的亂數；to_center = 指向石心的水平向量（cell 單位）。
struct StoneCell { rim: f32, id: f32, to_center: vec2<f32>, core: f32, };
fn stone_cells(p: vec2<f32>) -> StoneCell {
    let g = vec2<i32>(floor(p));
    var f1 = 9.0;
    var f2 = 9.0;
    var o = StoneCell(0.0, 0.0, vec2<f32>(0.0), 9.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let c = g + vec2<i32>(x, y);
            let h = pcg2d(bitcast<vec2<u32>>(c));
            // Centres stay inside their cell, so the 3x3 search is complete
            // for the size and stretch ranges below.
            let d = vec2<f32>(c) + 0.15 + 0.7 * vec2<f32>(h) * (1.0 / 4294967296.0) - p;
            let axis = normalize(vec2<f32>(f32(h.x & 4095u), f32(h.y & 4095u)) / 2047.5 - 1.0 + 1e-3);
            let stretch = mix(1.0, 1.8, f32((h.y >> 12u) & 255u) / 255.0);
            let size = mix(0.74, 1.22, f32((h.x >> 12u) & 255u) / 255.0);
            let q = vec2<f32>(dot(d, axis), dot(d, vec2<f32>(-axis.y, axis.x)) * stretch);
            let dist = length(q) / size;
            if dist < f1 {
                f2 = f1;
                f1 = dist;
                o.to_center = d;
                o.id = f32(h.y >> 8u) * (1.0 / 16777216.0);
            } else if dist < f2 {
                f2 = dist;
            }
        }
    }
    o.rim = f2 - f1;
    o.core = f1;
    return o;
}
// 石塊的高度輪廓（0 = 埋在砂礫裡 … 1 = 石頂）。Voronoi cell 是直邊多邊形，直接拿來當石頭
// 就是鋪石板；與石心的圓盤取平滑交集後，輪廓是被鄰石略為擠壓的卵形，石縫寬窄不一。
// `inset` 越大石頭越小、埋得越深。
fn strata_mix(stone: f32, detail: f32, fine: f32) -> f32 {
    return (stone-0.5)*0.9 + detail*0.55 + fine*0.45;
}
fn stone_height(c: StoneCell, inset: f32) -> f32 {
    let disc = (0.78 - inset - c.core) * 2.4;
    let joint = (c.rim - inset * 0.5) * 3.2;
    let k = 0.35;
    let h = clamp(0.5 + 0.5 * (disc - joint) / k, 0.0, 1.0);
    return clamp(mix(disc, joint, h) - k * h * (1.0 - h), 0.0, 1.0);
}
// T34-C: the same two resolved stone layers drive parallax, normals and
// visibility. Heights are metres above the gravel, not displaced geometry.
fn bed_relief(p: vec2<f32>, offsets: vec4<f32>, sorting: f32, sparse: f32) -> f32 {
    let b = stone_cells(p / 2.6 + offsets.zw);
    let c = stone_cells(p / 0.8 + offsets.xy);
    let bh = stone_height(b, mix(0.04,0.34,fract(b.id*13.7)))
        * step(mix(0.82,0.48,sorting)+sparse*0.14,b.id);
    let ch = stone_height(c, mix(0.0,0.36,fract(c.id*9.1)))
        * step(mix(0.72,0.10,sorting)+sparse*0.30,c.id);
    return max(bh*0.35, ch*0.12);
}
// A dry bank's bed height is NOT a water level. Reconstruct only from wet
// routing samples; otherwise bilinear depth + bed raises caustics up the bank.
// xy is world metres; return (water elevation metres, wet interpolation mass).
fn bed_water_level(xy:vec2<f32>)->vec2<f32> {
    return wet_surface_level(height_tex,water_depth_tex,xy,tp.grid.w);
}
// 乾燥石面的反照率：板岩灰到砂岩灰褐為主，少數深色頁岩與淺色石英岩。
fn stone_tone(id: f32) -> vec3<f32> {
    let t = fract(id * 5.3);
    var tone = mix(vec3<f32>(0.048, 0.049, 0.051), vec3<f32>(0.135, 0.128, 0.117), t * (0.35 + 0.65 * t));
    tone *= mix(vec3<f32>(1.0), vec3<f32>(1.16, 1.0, 0.80), fract(id * 3.7));
    return mix(tone, vec3<f32>(0.20, 0.193, 0.178), step(0.94, fract(id * 17.1)));
}

// World-locked far crowns: jittered centres alone still share the same radius
// and peak. Vary both; radii stay below one cell so the 3x3 search is complete
// across cell boundaries (a cell two away cannot contribute positive height).
// `t` grows the variation from zero: with equal radii and peaks the highest
// dome is the nearest centre, i.e. exactly crown_cells. The pattern therefore
// changes continuously where the shell begins, not along a distance ring.
fn far_crown_cells(p: vec2<f32>, t: f32) -> vec3<f32> {
    if t <= 0.0 { return crown_cells(p); }
    // Broad overlapping cauliflower crown shoulders: keep the 3x3 search 100% branchless
    // so all 9 cells unroll into predicated FMAs without warp divergence, then apply the
    // cauliflower shoulder curve once outside the loop.
    let g = vec2<i32>(floor(p));
    var best = vec3<f32>(0.0);
    var second = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let c = g + vec2<i32>(x, y);
            let h = pcg2d(bitcast<vec2<u32>>(c));
            let center = vec2<f32>(c) + vec2<f32>(h) * (1.0 / 4294967296.0);
            let radius = mix(0.8944272, mix(0.72, 1.04, f32(h.y & 65535u) * (1.0 / 65535.0)), t);
            let peak = mix(1.0, mix(0.74, 1.03, f32(h.x & 65535u) * (1.0 / 65535.0)), t);
            let delta = center - p;
            let inv = 1.0 / (radius * radius);
            let dome = max(1.0 - dot(delta, delta) * inv, 0.0) * peak;
            if dome > best.x {
                second = best.x;
                best = vec3<f32>(dome, delta * mix(1.0, peak * inv * 0.85, t));
            } else if dome > second {
                second = dome;
            }
        }
    }
    let merged = min(max(best.x, (best.x + second) * 0.56 * t), 1.0);
    best.x = mix(merged, sqrt(merged), t * 0.65);
    return best;
}
// 0 at the start of the shell band, 1 once the shell is a quarter grown.
fn far_crown_blend(world: vec3<f32>) -> f32 {
    return clamp(smoothstep(FAR_CROWN_START, FAR_CROWN_END, distance(frame.camera_pos.xyz, world)) * 4.0, 0.0, 1.0);
}

// color = albedo；nm = 法線 xy（-1..1）；arh = AO、粗糙度、高度。
struct GroundSample { color: vec3<f32>, nm: vec2<f32>, arh: vec3<f32>, };

// Intersect the dominant floor patch once, then displace all material layers
// together. XY is the projected world offset (metres), Z direct sun visibility.
fn floor_relief(layer: i32, p: vec2<f32>, k: f32, footprint: f32,
    eye: vec3<f32>, light: vec3<f32>, strength: f32) -> vec3<f32> {
    if strength <= 0.0 { return vec3<f32>(0.0, 0.0, 1.0); }
    let inv = 1.0 / floor_params.tile_m[layer];
    let seed = floor(k + 0.5) + f32(layer) * 2.7;
    let uv = p * inv + sin(vec2<f32>(3.0, 7.0) * seed) * 3.1;
    let lod = max(log2(max(footprint * inv * f32(textureDimensions(ground_arhm).x), 1.0)), 0.0);
    let ray = eye.xy * (0.04 * strength / max(eye.z, 0.22));
    let count = 3 + i32(3.0 * strength * (1.0 - clamp(eye.z, 0.0, 1.0)));
    let step_depth = 1.0 / f32(count);
    var depth = 0.0;
    var gap = 1.0 - textureSampleLevel(ground_arhm, ground_sampler, uv, layer, lod).b;
    for (var j = 0; j < count; j++) {
        let next = depth + step_depth;
        let h = textureSampleLevel(ground_arhm, ground_sampler, uv - next * ray * inv, layer, lod).b;
        let next_gap = 1.0 - next - h;
        if next_gap <= 0.0 {
            depth += step_depth * gap / max(gap - next_gap, 0.0001);
            break;
        }
        depth = next;
        gap = next_gap;
    }
    let hit = uv - ray * inv * depth;
    let toward_sun = light.xy * (0.04 * strength * inv / max(light.z, 0.16));
    var blocker = 0.0;
    for (var j = 1; j <= 2; j++) {
        let rise = depth * f32(j) / 3.0;
        let h = textureSampleLevel(ground_arhm, ground_sampler, hit + toward_sun * rise, layer, lod).b;
        blocker = max(blocker, h - (1.0 - depth + rise));
    }
    return vec3<f32>(-ray * depth, 1.0 - strength * smoothstep(0.025, 0.22, blocker) * 0.72);
}

// 消除平鋪感的取樣（texture variation）：低頻索引 k 決定兩組隨機位移，
// 在索引交界依高度混合（高的那片葉子蓋住低的），所以看不到重複的格線也沒有疊影。
fn ground_sample(layer: i32, world: vec2<f32>, wdx: vec2<f32>, wdy: vec2<f32>, k: f32) -> GroundSample {
    let inv = 1.0 / floor_params.tile_m[layer];
    let uv = world * inv;
    let dx = wdx * inv;
    let dy = wdy * inv;
    let i = floor(k);
    let f = k - i;
    let seed = i + f32(layer) * 2.7;
    let ua = uv + sin(vec2<f32>(3.0, 7.0) * seed) * 3.1;
    let ub = uv + sin(vec2<f32>(3.0, 7.0) * (seed + 1.0)) * 3.1;
    var t = step(0.5, f);
    var arh = vec3<f32>(0.0);
    if f > 0.3 && f < 0.7 {
        let ha = textureSampleGrad(ground_arhm, ground_sampler, ua, layer, dx, dy).rgb;
        let hb = textureSampleGrad(ground_arhm, ground_sampler, ub, layer, dx, dy).rgb;
        t = smoothstep(0.0, 1.0, clamp(0.5 + ((f - 0.5) * 2.5 + (hb.z - ha.z) * 0.9) * 2.0, 0.0, 1.0));
        arh = mix(ha, hb, t);
    }
    var o: GroundSample;
    if t <= 0.0 || t >= 1.0 {
        let u = select(ua, ub, t >= 1.0);
        o.color = textureSampleGrad(ground_base, ground_sampler, u, layer, dx, dy).rgb;
        o.nm = textureSampleGrad(ground_normal, ground_sampler, u, layer, dx, dy).rg * 2.0 - 1.0;
        o.arh = textureSampleGrad(ground_arhm, ground_sampler, u, layer, dx, dy).rgb;
    } else {
        o.color = mix(textureSampleGrad(ground_base, ground_sampler, ua, layer, dx, dy).rgb,
            textureSampleGrad(ground_base, ground_sampler, ub, layer, dx, dy).rgb, t);
        o.nm = mix(textureSampleGrad(ground_normal, ground_sampler, ua, layer, dx, dy).rg,
            textureSampleGrad(ground_normal, ground_sampler, ub, layer, dx, dy).rg, t) * 2.0 - 1.0;
        o.arh = arh;
    }
    return o;
}

// One far material on a horizontal-ish plane. Two scales, the second rotated,
// blended by a low-frequency noise, so the repeat is not visible from a ridge.
fn far_plane(layer: i32, p: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec3<f32> {
    let tile = floor_params.controls.z * FAR_SCALE[layer];
    let a = textureSampleGrad(far_base, ground_sampler, p / tile, layer, dx / tile, dy / tile).rgb;
    let r = mat2x2<f32>(0.4536, 0.8912, -0.8912, 0.4536);
    let t2 = tile * 2.37;
    let b = textureSampleGrad(far_base, ground_sampler, r * p / t2 + vec2<f32>(0.37, 0.71), layer, r * dx / t2, r * dy / t2).rgb;
    return mix(a, b, smoothstep(0.3, 0.7, edge_noise(p / (tile * 3.1) + vec2<f32>(f32(layer) * 7.3, 2.9))));
}
// Grass on any slope: the photograph projected along the dominant axes, so a
// steep meadow is not smeared into downhill streaks by a vertical projection.
fn far_slope(layer: i32, world: vec3<f32>, n: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>) -> vec3<f32> {
    let w0 = pow(abs(n), vec3<f32>(4.0));
    let w = w0 / max(dot(w0, vec3<f32>(1.0)), 1e-4);
    if w.z > 0.98 { return far_plane(layer, world.xy, dx.xy, dy.xy); }
    var c = vec3<f32>(0.0);
    var total = 0.0;
    if w.x > 0.02 { c += far_plane(layer, world.yz, dx.yz, dy.yz) * w.x; total += w.x; }
    if w.y > 0.02 { c += far_plane(layer, world.zx, dx.zx, dy.zx) * w.y; total += w.y; }
    if w.z > 0.02 { c += far_plane(layer, world.xy, dx.xy, dy.xy) * w.z; total += w.z; }
    return c / max(total, 1e-4);
}
fn far_plane_normal(layer: i32, p: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec2<f32> {
    let tile = floor_params.controls.z * FAR_SCALE[layer];
    return textureSampleGrad(far_normal, ground_sampler, p / tile, layer, dx / tile, dy / tile).rg * 2.0 - 1.0;
}
// Cliff rock in the three world projections, weighted by the surface normal.
fn far_triplanar(layer: i32, world: vec3<f32>, n: vec3<f32>, dx: vec3<f32>, dy: vec3<f32>) -> vec3<f32> {
    let w0 = pow(abs(n), vec3<f32>(4.0));
    let w = w0 / max(dot(w0, vec3<f32>(1.0)), 1e-4);
    var c = vec3<f32>(0.0);
    // One scale, unrotated: cleavage keeps its direction and its sharpness.
    let tile = floor_params.controls.z * FAR_SCALE[layer];
    if w.x > 0.02 { c += textureSampleGrad(far_base, ground_sampler, world.yz / tile, layer, dx.yz / tile, dy.yz / tile).rgb * w.x; }
    if w.y > 0.02 { c += textureSampleGrad(far_base, ground_sampler, world.zx / tile, layer, dx.zx / tile, dy.zx / tile).rgb * w.y; }
    if w.z > 0.02 { c += textureSampleGrad(far_base, ground_sampler, world.xy / tile, layer, dx.xy / tile, dy.xy / tile).rgb * w.z; }
    return c / max(select(0.0, w.x, w.x > 0.02) + select(0.0, w.y, w.y > 0.02) + select(0.0, w.z, w.z > 0.02), 1e-4);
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

// ground_z = 地表高度（proxy 的 in.world.z 是樹冠頂，不能拿來算海拔）。
fn shade_terrain(in: VsOut, ground_z: f32) -> GOut {
    let uv = terrain_uv(in.world.xy);
    // 植物帶：等效海拔與喬木覆蓋倍數（與 GPU 散佈用同一張圖、同一組函式）。
    let zone = textureSampleLevel(zone_tex, height_sampler, uv, 0.0).rg;
    let elev = frame.zone.x + ground_z + zone.x;
    // One raw trail-distance lookup per pixel, shared with the trail shading below.
    let trail_raw = trail_distance(in.world.xy, frame.trail, trail_distance_tex, linear_clamp);
    let grassland = zone_grassland(elev, zone.y, zone.x, trail_raw, in.world.xy);
    let zone_trees = zone_tree_cover_with(elev, zone.y, grassland);
    let conifer = zone_conifer(elev);
    let alpine = zone_alpine(elev);
    let ns = textureSample(normal_tex, material_sampler, uv);
    var n_geo = normalize(ns.xyz);
    let reconstruction_weight=clamp(in.reconstructed_normal.w,0.0,1.0);
    if reconstruction_weight>0.0 {
        n_geo=normalize(mix(n_geo,normalize(in.reconstructed_normal.xyz),reconstruction_weight));
    }
    let cavity = ns.w;
    let masks = textureSample(mask_tex, material_sampler, uv);
    let aux = textureSample(aux_tex, material_sampler, uv);
    let banks = textureSampleLevel(banks_tex, linear_clamp, uv, 0.0);
    let water_depth = textureSampleLevel(water_depth_tex, linear_clamp, uv, 0.0).r;
    let cam = frame.camera_pos.xyz;
    let v = normalize(cam - in.world);
    let footprint = max(length(fwidth(in.world)), 1e-3);
    // Screen derivatives of the world position, taken in uniform control flow.
    let world_dx = dpdx(in.world);
    let world_dy = dpdy(in.world);
    let wdx = world_dx.xy;
    let wdy = world_dy.xy;
    // A small world-space footprint softens the exposure edge before noise
    // breaks it up; once a screen pixel already spans >= 8 m (mip 2), hardware
    // mip filtering provides the exact 8 m kernel in a single cached sample.
    var exposure_raw: vec2<f32>;
    if footprint >= 8.0 {
        exposure_raw = textureSampleLevel(exposure_tex, material_sampler, uv, 2.0).rg;
    } else {
        let ex_step = vec2<f32>(8.0 / (frame.world.z * frame.world.w), 0.0);
        exposure_raw = textureSampleLevel(exposure_tex, material_sampler, uv, 0.0).rg * 0.5
            + (textureSampleLevel(exposure_tex, material_sampler, uv+ex_step, 0.0).rg
            + textureSampleLevel(exposure_tex, material_sampler, uv-ex_step, 0.0).rg
            + textureSampleLevel(exposure_tex, material_sampler, uv+ex_step.yx, 0.0).rg
            + textureSampleLevel(exposure_tex, material_sampler, uv-ex_step.yx, 0.0).rg) * 0.125;
    }
    // A smoothed heightfield normal can average opposing sides of a narrow
    // gorge into an upward-facing receiver. Near vertical faces must receive
    // light and triplanar materials in their actual surface frame.
    let wire_p = in.world.xy / MICRO_SPACING;
    let wire_width = max(fwidth(wire_p),vec2<f32>(0.0001));
    if MICRO_RELIEF_DEBUG && in.micro > 0.0 {
        let p = wire_p;
        let f = fract(p);
        let diag = select(f.x+f.y-1.0,f.x-f.y,(i32(floor(p.x))+i32(floor(p.y)))%2==0);
        let width = wire_width;
        let line = min(min(min(f.x,1.0-f.x)/width.x,min(f.y,1.0-f.y)/width.y),
            abs(diag)/length(width));
        let col = mix(vec3<f32>(0.03,0.28,0.18),vec3<f32>(0.005),1.0-smoothstep(0.25,0.85,line));
        return GOut(vec4<f32>(col,1.0),vec4<f32>(col,1.0),vec4<f32>(normalize(cross(world_dx,world_dy)),1.0));
    }
    let actual0=normalize(cross(world_dx,world_dy));
    let actual=select(-actual0,actual0,actual0.z>=0.0);
    n_geo = normalize(mix(n_geo,actual,in.micro*0.86));
    let wall_frame=(1.0-smoothstep(0.34202015,0.57,actual.z))
        *(1.0-smoothstep(80.0,150.0,distance(cam,in.world)))*(1.0-reconstruction_weight);
    n_geo=normalize(mix(n_geo,actual,wall_frame));

    // 多尺度噪聲：macro（~90 m）、patches（~7 m 斑塊）、detail（~2.5 m）、fine（~0.6 m）。
    let macro_n = fbm(in.world.xy, 1.0 / 90.0, 3, footprint);
    var patches = vec3<f32>(0.0);
    var detail = vec3<f32>(0.0);
    var fine = vec3<f32>(0.0);
    if footprint < 3.5 {
        patches = fbm(in.world.xy + vec2<f32>(91.7, 13.3), 1.0 / 7.0, 3, footprint);
        if footprint < 1.25 {
            detail = fbm(in.world.xy, 1.0 / 2.5, 4, footprint);
            if footprint < 0.25 {
                fine = fbm(in.world.xy + vec2<f32>(5.1, 77.9), 1.0 / 0.5, 4, footprint);
            }
        }
    }
    // The material classifier must follow the same continuous surface as
    // lighting. Using a per-triangle slope here prints tessellation into
    // cobble/rock/floor weights even with perfectly smooth vertex normals.
    let face_up = mix(abs(normalize(cross(world_dx, world_dy)).z),n_geo.z,reconstruction_weight);
    let slope = 1.0 - n_geo.z;
    // A bar mask is a horizontal footprint, not permission to stretch wet
    // cobbles up a cut wall. Classify the actual visible face as well.
    // Near water, parent-triangle face normals turn the cobble / rock
    // classification into a checkerboard visible through refraction. The
    // resolved normal field stays continuous; reserve face correction for LODs.
    let face_weight = max(1.0-smoothstep(0.34202015,0.57,face_up),
        1.0-(1.0-smoothstep(80.0,180.0,distance(frame.camera_pos.xyz,in.world)))
        * clamp(banks.r+banks.b,0.0,1.0));
    let bank_cliff = smoothstep(0.5, 0.7, 1.0-min(n_geo.z,mix(n_geo.z,face_up,face_weight)));
    let exposure = smoothstep(vec2<f32>(0.12),vec2<f32>(0.78),
        exposure_raw + (patches.x*0.34+detail.x*0.15+macro_n.x*0.10) * min(exposure_raw*4.0,vec2<f32>(1.0)));

    // 材質權重：岩石（陡坡 / 裸地遮罩），泥土（中坡），植被地表（其餘）。
    // 河床：深色濕泥 / 礫石（河道遮罩），不再把河道的「裸地」當成岩石。
    // 溪溝的邊界用噪聲打碎（與散佈端的 bank 類似），兩岸植被壓到石縫。
    // Erosion channels on cliffs are exposed rock, not wet alluvial beds.
    // Only true Water bars, or gently sloping legacy channels, use cobbles.
    // Only Water identifies an alluvial bar. Legacy drainage/exposure is
    // often a dry landslide face, even on a moderate 35-degree slope.
    // A graded shore is not one material. Under water and on the flat bar it
    // is alluvium; a bank steeper than about forty degrees cannot hold loose
    // cobbles and is cut rock; in between it is earth carrying litter.
    let submerged_bank = smoothstep(0.02, 0.20, water_depth);
    // Resolved range only: beyond it a bank is a few pixels and keeps the
    // distant classification (and its cost) unchanged.
    let bank_near = 1.0-smoothstep(120.0,260.0,distance(cam,in.world));
    let bank_rock = max(bank_cliff, (1.0-submerged_bank) * bank_near
        * smoothstep(0.28,0.46,slope + patches.x*0.16 + detail.x*0.08));
    let bed_w = banks.b * (1.0-bank_rock);
    // 空地（草生地 / 高草灌叢）：0 林內 … 1 空地中央；fringe 是林緣過渡帶。
    let clearing = clearing_core(aux.z);
    let fringe = 4.0 * clearing * (1.0 - clearing);
    let bare = masks.w * (1.0 - smoothstep(0.05, 0.3, aux.y));
    // 林下的陡坡（含步道上切邊坡）是土、苔與腐植質，不是裸岩：林內要到 ~68° 以上才露岩。
    // 森林界線以上相反，緩坡也是岩屑。林帶內的非水體小集水溝同樣被闊葉冠層覆蓋，不拉出灰白岩條。
    let wooded = smoothstep(0.06, 0.3, max(masks.x, masks.y)) * (1.0 - alpine);
    let dry_channel = smoothstep(0.25,0.80,aux.y) * (1.0-banks.r) * smoothstep(0.5,0.66,slope) * (1.0 - wooded * 0.88);
    let rock_w = (1.0 - bed_w) * max(max(max(exposure.r,dry_channel),banks.b*bank_rock), smoothstep(mix(0.30, 0.62, wooded), mix(0.45, 0.80, wooded),
        slope + macro_n.x * 0.08 + detail.x * 0.04 + bare * 0.25));
    // 空地的坡面長滿高草，不露土（只留零星的裸土斑）。
    let dirt_w = (1.0 - rock_w) * smoothstep(0.14, 0.26, slope + macro_n.x * 0.06 + detail.x * 0.05 + patches.x * 0.04)
        * (1.0 - 0.88 * max(clearing, grassland));
    let veg_w = max(1.0 - rock_w - dirt_w - bed_w, 0.0);

    // 植被地表：草（乾 / 濕）、林床落葉、苔蘚，依遮罩與斑塊噪聲混合。
    let dry = clamp(0.5 + macro_n.x * 0.9 + patches.x * 0.3, 0.0, 1.0);
    // 箭竹帶（2300 m 以上）的草地是玉山箭竹：黃綠，乾處偏黃。
    let bamboo_col = mix(vec3<f32>(0.075, 0.118, 0.026), vec3<f32>(0.128, 0.150, 0.040), dry);
    let bamboo_belt = smoothstep(2300.0, 2700.0, elev);
    // 草生地不是平塗：高草（芒草 / 箭竹）的黃綠底、幾公尺一叢的深綠灌叢與蕨叢、零星的枯草與裸土，
    // 往林緣灌叢越來越密、越來越暗。
    let sward = mix(vec3<f32>(0.040, 0.082, 0.016), vec3<f32>(0.068, 0.104, 0.024), dry);
    let tuft = smoothstep(-0.05, 0.40, patches.x * 0.9 + detail.x * 0.45 + fringe * 0.30 - macro_n.x * 0.25);
    let straw = smoothstep(0.34, 0.66, -patches.x * 0.8 + macro_n.x * 0.5 + fine.x * 0.25) * (1.0 - fringe);
    var meadow = mix(sward, vec3<f32>(0.024, 0.052, 0.013), tuft * 0.7);
    meadow = mix(meadow, vec3<f32>(0.105, 0.098, 0.044), straw * 0.35);
    // 草地裡一叢叢的灌木與小樹（幾公尺寬的圓團，越靠林緣越多）：遠看是深綠的立體小球，不是色塊。
    var shrub = vec3<f32>(0.0);
    var shrub_w = 0.0;
    let open_grass_site = max(clearing, grassland);
    let grass_fringe = max(fringe, 4.0 * grassland * (1.0 - grassland));
    if open_grass_site > 0.0 {
        shrub = crown_cells(in.world.xy / 3.2 + vec2<f32>(3.7, 9.1) + patches.yz * 0.9);
        let fade = clamp(3.2 / (footprint * 2.2) - 0.35, 0.0, 1.0);
        // Clearing shrub cover is dense (~half the meadow); open Miscanthus ridges have
        // sparser dark-green shrub/fern clumps (~20%, denser near the forest fringe, 009.jpg).
        let thresh_lo = mix(0.36, 0.56, grassland * (1.0 - clearing));
        let thresh_hi = mix(0.52, 0.72, grassland * (1.0 - clearing));
        let present = smoothstep(thresh_lo, thresh_hi, edge_noise(in.world.xy / 4.5 + 31.0) * 0.5 + edge_noise(in.world.xy / 26.0 + 3.0) * 0.5 + grass_fringe * 0.16);
        let reach = floor_params.controls.w;
        let forest_clearing = reach > 0.0 && clearing > 0.3 && zone_trees > 0.5;
        let stand_in = select(1.0 - smoothstep(32.0, 84.0, 2.0 / footprint),
            smoothstep(reach * 0.65, reach * 0.95, distance(cam, in.world)), forest_clearing);
        shrub_w = present * smoothstep(0.05, 0.35, shrub.x) * fade * open_grass_site * stand_in;
        // 太遠看不出單叢時，以平均覆蓋率壓暗。
        meadow = mix(meadow, vec3<f32>(0.022, 0.046, 0.012), present * 0.65 * (1.0 - fade) * stand_in);
        meadow = mix(meadow, vec3<f32>(0.018, 0.040, 0.011) * mix(0.45, 1.15, shrub.x), shrub_w);
    }
    var grass = mix(meadow, mix(bamboo_col * mix(0.9, 0.56, tuft * 0.6), meadow, shrub_w), bamboo_belt);
    // T52 芒草坡（ADR 0011 + Taiwan 009.jpg calibration）：亞熱帶翠綠至黃綠芒草葉海為底，
    // 迎風波峰泛出淡金黃花穗光澤（維持 G >= R 的生機草坡，避免遠看退化成灰褐裸土塊）。
    let dist = distance(cam, in.world);
    var silvergrass = grass;
    if grassland > 0.001 {
        let wind_wave = noised(vec2<f32>(dot(in.world.xy, vec2<f32>(0.80, -0.60)) / 6.5, dot(in.world.xy, vec2<f32>(0.60, 0.80)) / 19.0) + patches.xy * 0.6).x;
        let plume_wave = clamp(0.48 + macro_n.x * 0.55 + patches.x * 0.32 + wind_wave * 0.28 - tuft * 0.25, 0.0, 1.0);
        var silver_far = mix(vec3<f32>(0.046, 0.094, 0.019), vec3<f32>(0.112, 0.136, 0.040), plume_wave);
        silver_far = mix(silver_far, vec3<f32>(0.150, 0.148, 0.058), smoothstep(0.68, 0.96, plume_wave) * 0.65);
        silver_far = mix(silver_far, vec3<f32>(0.020, 0.046, 0.012) * mix(0.5, 1.1, shrub.x), shrub_w * 0.85);
        let thatch = mix(vec3<f32>(0.036, 0.056, 0.019), vec3<f32>(0.068, 0.082, 0.028), clamp(0.5 + patches.x + fine.x * 0.5, 0.0, 1.0));
        silvergrass = mix(thatch, silver_far, smoothstep(25.0, 80.0, dist));
        grass = mix(grass, silvergrass, grassland);
    }
    let outside = in.world.x < 0.0 || in.world.y < 0.0 || in.world.x > frame.world.x || in.world.y > frame.world.x;
    let open_wide = textureSampleLevel(aux_tex, material_sampler, uv, 3.5).z;
    // Overhanging broadleaf crowns bridge narrow hiking trails beyond ~48 m and narrow
    // headwater creeks beyond ~200 m (leaving wide rivers, lakes, cliffs, and near banks open).
    var eff_tree_mask = masks.x;
    var trail_overhang = 0.0;
    var valley_overhang = 0.0;
    if dist > 45.0 && clearing < 0.95 {
        trail_overhang = smoothstep(45.0, 95.0, dist) * (1.0 - smoothstep(3.0, 10.5, trail_raw))
            * (1.0 - clearing) * (1.0 - smoothstep(0.0, 0.05, water_depth));
        valley_overhang = smoothstep(180.0, 420.0, dist) * (1.0 - smoothstep(0.20, 0.65, water_depth))
            * (1.0 - rock_w * 0.85) * (1.0 - clearing);
        let overhang = max(trail_overhang, valley_overhang * 0.90);
        if masks.x < 0.92 && overhang > 0.01 {
            let surround_trees = textureSampleLevel(mask_tex, material_sampler, uv, 3.2).x;
            eff_tree_mask = max(masks.x, surround_trees * overhang);
        }
    }
    let bank_open = smoothstep(0.1,0.7,banks.b + banks.r*(1.0-smoothstep(0.05,0.4,eff_tree_mask)))
        * (1.0 - valley_overhang * 0.88);
    let eff_slope_nz = mix(min(n_geo.z, face_up), max(min(n_geo.z, face_up), 0.62), trail_overhang);
    let crown_slope = smoothstep(0.34202015, 0.5, eff_slope_nz);
    let canopy_cover = forest_edge_cover(eff_tree_mask, open_wide, in.world.xy) * zone_trees * (1.0-bank_open) * crown_slope;
    let base_far_canopy = select(0.95 * smoothstep(50.0, 185.0, dist), 1.0, outside);
    let far_canopy = canopy_cover * max(base_far_canopy, trail_overhang * smoothstep(55.0, 125.0, dist) * 0.92);
    let far_w = select(0.0, smoothstep(25.0, 90.0, dist) * smoothstep(0.08, 0.2, 1.0 - far_canopy),
        floor_params.controls.z > 0.0);
    // Each far layer is sampled at most once per pixel and shared below.
    var far_bamboo = vec3<f32>(0.0);
    // T52: grass slopes (open only because of `grassland`) reuse the meadow
    // photograph below instead of sampling the bamboo grass as well.
    let bamboo_sampled = far_w > 0.0
        && (bamboo_belt > 0.0 || (tree_cover(masks.x) > 0.0 && zone_tree_cover_with(elev, zone.y, 0.0) < 1.0));
    if bamboo_sampled {
        far_bamboo = far_slope(FAR_BAMBOO, in.world, n_geo, world_dx, world_dy);
    }
    var detail_meadow = vec3<f32>(1.0);
    if far_w > 0.0 {
        if bamboo_belt < 1.0 { detail_meadow = far_slope(FAR_MEADOW, in.world, n_geo, world_dx, world_dy) / FAR_MEADOW_MEAN; }
        let grass_detail = clamp(mix(detail_meadow, far_bamboo / FAR_BAMBOO_MEAN, bamboo_belt), vec3<f32>(0.25), vec3<f32>(2.5));
        grass *= mix(vec3<f32>(1.0), grass_detail, far_w);
    }
    let litter = mix(vec3<f32>(0.072, 0.062, 0.036), vec3<f32>(0.105, 0.085, 0.050), clamp(0.5 + fine.x, 0.0, 1.0));
    let moss = vec3<f32>(0.045, 0.072, 0.025);
    let forest = clamp(masks.x * 1.2 - masks.z * 0.3 + patches.x * 0.5, 0.0, 1.0) * (1.0 - grassland);
    var veg = mix(grass, litter, smoothstep(0.35, 0.65, forest));
    veg = mix(veg, moss, smoothstep(0.1, 0.5, patches.x + detail.x * 0.4) * 0.35 * forest);
    let dirt = mix(vec3<f32>(0.13, 0.098, 0.066), vec3<f32>(0.17, 0.135, 0.095), clamp(dry + fine.x * 0.4, 0.0, 1.0));
    // Three world-space projections retain metre-sized joints on steep walls.
    // Filter octaves by the pixel footprint, so distant scree does not sparkle.
    let rock_distant = smoothstep(2.0,8.0,footprint);
    let rock_relief_scale = mix(0.35,24.0,rock_distant);
    var rock_relief = vec3<f32>(0.0);
    var stone = 0.5;
    var joints = 0.0;
    let scree_exposure = max(exposure.g,dry_channel*(1.0-smoothstep(0.25,0.45,slope)));
    let exposed = max(rock_w, scree_exposure);
    if exposed > 0.01 {
        var strata=rock_field(in.world,n_geo,select(0.14,0.00625,rock_distant>=1.0),footprint);
        if rock_distant>0.0 && rock_distant<1.0 {
            strata=mix(strata,rock_field(in.world,n_geo,0.00625,footprint),rock_distant);
        }
        stone = clamp(0.5+strata.x*2.2,0.0,1.0);
        joints = (1.0-smoothstep(0.015,0.10,abs(strata.x))) * clamp(4.0/footprint-0.3,0.0,1.0);
        rock_relief = strata.yzw;
    }
    // Water's bar mask also identifies the exposed cut-bank faces. Reuse
    // triplanar joints/relief there: a steep bed is not a flat brown beach.
    let bank_stone = smoothstep(0.08,0.65,banks.b);
    let damp_face = smoothstep(0.15,0.85,banks.r + patches.x*0.20);
    // The old 0.46 reflectance at metre-scale colour peaks made shaded
    // gorge walls look covered in luminous fog. Keep the close stone range
    // restrained; retain the accepted distant rock response beyond 300 m.
    let rock_near=1.0-smoothstep(120.0,300.0,distance(cam,in.world));
    let river_high=mix(vec3<f32>(0.32,0.33,0.30),vec3<f32>(0.20,0.21,0.19),rock_near);
    let river_rock = mix(vec3<f32>(0.075,0.083,0.078),river_high,stone)
        * (1.0-joints*0.65) * mix(1.0,mix(0.72,0.38,bank_cliff),damp_face);
    let dry_low=mix(vec3<f32>(0.16,0.15,0.13),vec3<f32>(0.10,0.095,0.085),rock_near);
    let dry_high=mix(vec3<f32>(0.46,0.44,0.40),vec3<f32>(0.22,0.21,0.19),rock_near);
    // Low bank outcrops are seen from a few metres, where the cliff strata
    // (metres per joint) leave a blank face, and they are not the soaked
    // gorge wall: mid-grey bedrock with decimetre mottling and weathering.
    let low_bank = banks.b * (1.0-bank_cliff);
    let outcrop = mix(vec3<f32>(0.105,0.101,0.091),vec3<f32>(0.210,0.200,0.178),
            clamp(0.5+strata_mix(stone,detail.x,fine.x),0.0,1.0))
        * (1.0-joints*0.5) * mix(1.0,0.82,damp_face)
        * (1.0-0.30*smoothstep(0.05,0.45,-detail.x-fine.x*0.6));
    var rock = mix(mix(dry_low,dry_high,stone)*(1.0-joints*0.5),mix(river_rock,outcrop,rock_near),bank_stone);
    // T44: the 160 m strata field read as contour bands on distant cliffs.
    if far_w > 0.0 && exposed > 0.01 {
        rock = mix(rock, far_triplanar(FAR_ROCK, in.world, n_geo, world_dx, world_dy), far_w * (1.0 - bank_stone));
    }
    // 溪床：大小、形狀、明暗都不規則的卵石緊密堆疊，石縫是砂礫。三個尺度（細礫、卵石、大石）
    // 各是一層加權、逐顆拉長的 Voronoi；幾公尺的分選斑塊決定哪裡是細礫灘、哪裡是粗石堆。
    // 不是暗底上一顆顆等大的亮圓點。
    var pebble = StoneCell(0.0, 0.0, vec2<f32>(0.0), 9.0);
    var cobble = StoneCell(0.0, 0.0, vec2<f32>(0.0), 9.0);
    var boulder = StoneCell(0.0, 0.0, vec2<f32>(0.0), 9.0);
    let pebble_fade = clamp(0.24 / (footprint * 2.5) - 0.3, 0.0, 1.0);
    let stone_instances=near_stone_coverage(distance(cam,in.world))*(1.0-smoothstep(0.5,0.6,water_depth))
        * smoothstep(0.05,0.25,banks.r)*smoothstep(0.65,0.8,n_geo.z);
    let material_stones=1.0-0.90*stone_instances;
    let cobble_fade = material_stones*clamp(0.8 / (footprint * 2.5) - 0.3, 0.0, 1.0);
    let boulder_fade = material_stones*clamp(2.6 / (footprint * 2.5) - 0.3, 0.0, 1.0);
    // Moist bank soils are not an entirely soaked gravel beach. Water depth
    // keeps submerged cobbles dark; the exposed bar dries to a grey-brown,
    // not to plaster white: Taiwan stream bars are slate and sandstone.
    let wet_core = max(banks.r*(1.0-banks.b*0.85),smoothstep(0.02,0.25,water_depth));
    // Everything below is alluvium only: outside a Water bar the terrain
    // pass must not pay for three stone layers it then multiplies by zero.
    var boulder_h = 0.0;
    var cobble_h = 0.0;
    var pebble_h = 0.0;
    var boulder_w = 0.0;
    var cobble_w = 0.0;
    var pebble_w = 0.0;
    var bank_soil = 0.0;
    var bed = vec3<f32>(0.0);
    var relief_ao = 1.0;
    var relief_shadow = 1.0;
    var relief_grad = vec2<f32>(0.0);
    var relief_blend = 0.0;
    var relief_height = 0.0;
    var relief_world = in.world.xy;
    if bed_w > 0.0 {
        // 0 = 細礫灘 … 1 = 粗石堆（world-locked，與像素無關）。
        let sorting = smoothstep(-0.30, 0.30, patches.x + macro_n.x * 0.6);
        // 乾岸：離水越遠、越陡，石塊越少，剩下礫石與土；水裡與水邊才是成堆的卵石。
        let dry_bar = 1.0 - smoothstep(0.0, 0.12, water_depth);
        let sparse = dry_bar * clamp(0.35 + (1.0 - banks.b) * 0.8 + slope * 2.0, 0.0, 1.0);
        // Beyond the range where a pixel resolves even a boulder, every
        // stone layer has faded to zero: only the gravel tone below remains.
        if boulder_fade > 0.0 {
            var stone_xy = in.world.xy;
            relief_blend = (1.0-smoothstep(12.0,22.0,distance(cam,in.world)))
                * smoothstep(0.45,0.75,n_geo.z) * bed_w * material_stones;
            if relief_blend > 0.0 {
                let offsets = vec4<f32>(detail.yz*0.10+vec2<f32>(3.1,8.7),
                    vec2<f32>(7.3,1.9)+patches.yz*0.25);
                // Trace from the top of the relief slab toward the gravel.
                // Account for the actual bed slope and bound grazing offsets.
                let bed_slope = -n_geo.xy/max(n_geo.z,0.2);
                let ray = v.xy/max(v.z-dot(bed_slope,v.xy),0.25);
                let ray_xy = ray/max(1.0,length(ray));
                var q = in.world.xy + ray_xy*0.35;
                var z = 0.35;
                var gap = z-bed_relief(q,offsets,sorting,sparse);
                for (var i=0u; i<8u; i++) {
                    let next_q = q-ray_xy*(0.35/8.0);
                    let next_z = z-0.35/8.0;
                    let next_gap = next_z-bed_relief(next_q,offsets,sorting,sparse);
                    if next_gap <= 0.0 {
                        let t = clamp(gap/max(gap-next_gap,1e-4),0.0,1.0);
                        q = mix(q,next_q,t);
                        break;
                    }
                    q=next_q; z=next_z; gap=next_gap;
                }
                stone_xy = mix(stone_xy,q,relief_blend);
                let h = bed_relief(stone_xy,offsets,sorting,sparse);
                relief_height = h;
                relief_world = stone_xy;
                let eps = 0.025;
                relief_grad = vec2<f32>(
                    bed_relief(stone_xy+vec2<f32>(eps,0.0),offsets,sorting,sparse)-h,
                    bed_relief(stone_xy+vec2<f32>(0.0,eps),offsets,sorting,sparse)-h)/eps;
                let sun = sun_direction();
                let rise = max(0.05,sun.z-dot(bed_slope,sun.xy));
                var occlusion = 0.0;
                for (var j=1u; j<=4u; j++) {
                    let step_m = f32(j)*0.12;
                    let neighbour = bed_relief(stone_xy+sun.xy*step_m,offsets,sorting,sparse);
                    occlusion=max(occlusion,smoothstep(0.015,0.07,neighbour-h-rise*step_m));
                }
                relief_shadow = 1.0-occlusion*relief_blend*0.85;
                relief_ao = mix(1.0,mix(0.50,1.0,smoothstep(0.0,0.10,h)),relief_blend);
            }
            if pebble_fade > 0.0 { pebble = stone_cells(stone_xy / 0.24 + detail.yz * 0.30 + vec2<f32>(1.7, 5.3)); }
            if cobble_fade > 0.0 { cobble = stone_cells(stone_xy / 0.8 + detail.yz * 0.10 + vec2<f32>(3.1, 8.7)); }
            if boulder_fade > 0.0 { boulder = stone_cells(stone_xy / 2.6 + vec2<f32>(7.3, 1.9) + patches.yz * 0.25); }
            // 每顆石頭埋進砂礫的深度不同：大小分布拉開，石縫寬窄不一。
            let boulder_inset = mix(0.04, 0.34, fract(boulder.id * 13.7));
            let cobble_inset = mix(0.0, 0.36, fract(cobble.id * 9.1));
            let pebble_inset = mix(0.0, 0.30, fract(pebble.id * 7.3));
            boulder_h = stone_height(boulder, boulder_inset) * step(mix(0.82, 0.48, sorting) + sparse * 0.14, boulder.id) * boulder_fade;
            cobble_h = stone_height(cobble, cobble_inset) * step(mix(0.72, 0.10, sorting) + sparse * 0.30, cobble.id) * cobble_fade;
            pebble_h = stone_height(pebble, pebble_inset) * step(0.18 + sparse * 0.10, pebble.id) * pebble_fade;
            // 石頭由砂礫裡柔和地冒出來，不是貼上去的色片。
            boulder_w = smoothstep(0.0, 0.30, boulder_h);
            cobble_w = smoothstep(0.0, 0.30, cobble_h) * (1.0 - boulder_w);
            pebble_w = smoothstep(0.0, 0.35, pebble_h) * (1.0 - boulder_w) * (1.0 - cobble_w);
        }
        let gravel = mix(vec3<f32>(0.092,0.083,0.069),vec3<f32>(0.060,0.055,0.047),wet_core)
            * (0.70+0.6*clamp(0.5+fine.x*1.2+detail.x*0.5,0.0,1.0));
        // 石面：往石縫變暗（接觸陰影與淤泥），石頂略亮；各自的色調與斑駁在次像素濾掉後仍留下。
        let mottle = 0.86 + 0.28 * clamp(0.5 + fine.x * 1.3, 0.0, 1.0);
        bed = gravel;
        // 大石腳下的砂礫照不到天空。
        bed *= 1.0 - 0.35 * smoothstep(0.30, 0.0, boulder.rim) * boulder_fade * (1.0 - boulder_w)
            * step(mix(0.82, 0.48, sorting) + sparse * 0.14, boulder.id);
        bed = mix(bed, stone_tone(pebble.id) * mix(0.62, 1.04, pebble_h), pebble_w);
        bed = mix(bed, stone_tone(cobble.id) * mottle * mix(0.55, 1.08, cobble_h), cobble_w);
        bed = mix(bed, stone_tone(boulder.id) * mottle * mix(0.50, 1.10, boulder_h), boulder_w);
        bed *= mix(1.0, 0.72, wet_core) * mix(0.8, 1.0, clamp(0.5 + macro_n.x + patches.x * 0.5, 0.0, 1.0));
        // 水邊與石面上的苔。
        bed = mix(bed, vec3<f32>(0.030, 0.052, 0.018), smoothstep(0.2, 0.7, patches.x * 0.7 + detail.x * 0.4 + (0.6 - bed_w) * 1.2) * 0.65 * (1.0 - wet_core));
        // 乾岸混入林床：土與腐植質由岸上蓋下來，越陡、離水越遠越多；下面的林床材質層接手細節。
        bank_soil = dry_bar * smoothstep(0.30, 0.85, patches.x * 0.8 + detail.x * 0.35 + fine.x * 0.15
            + (1.0 - banks.b) * 0.9 + slope * 2.6 - 0.05) * (1.0 - max(boulder_w, cobble_w) * 0.8);
        bed = mix(bed, mix(dirt * 0.62, litter, 0.45 + 0.4 * patches.x), bank_soil * 0.85);
    }
    var albedo = veg * veg_w + dirt * dirt_w + rock * rock_w + bed * bed_w;
    // 地形外圈（鏡像延伸、沒有樹實例）：以樹密度著上遠景樹冠色。
    // 地形外：沒有樹實例，完全以樹冠色代表；地形內遠處：填補稀疏化 LOD 之間的縫隙（地面本來就看不到）。
    // 針葉林沒有闊葉新葉的黃綠色塊：林相色調往冷色收。
    let stand = mix(stand_tint(textureSample(character_tex, material_sampler, uv).r + macro_n.x * 0.25),
        vec3<f32>(0.90, 0.94, 0.98), conifer * 0.75) * zone_canopy_tint(elev);
    // 外圈沒有真實樹冠的自遮蔽，用較暗、變化較大的顏色接近遠處實際樹冠的平均亮度。
    // Forest-floor pixels near the camera have no far canopy: skip its lookups.
    if far_canopy > 0.0 {
        let mood_n = normalize(textureSampleLevel(normal_tex, material_sampler, uv, 3.5).xyz);
        let hollow = clamp((height_at(in.world.xy, 6.0) - ground_z) / 25.0, 0.0, 1.0);
        let mood = canopy_mood(in.world.xy, mood_n, hollow);
        let canopy_col = canopy_reflectance(CANOPY_ALBEDO * stand * mood) * (0.8 + 0.3 * clamp(0.5+macro_n.x*1.5,0.0,1.0));
        albedo = mix(albedo, canopy_col * (0.82 + 0.36 * clamp(0.5 + macro_n.x + patches.x * 0.6 + detail.x * 0.3, 0.0, 1.0)), far_canopy);
    }
    // 沒有喬木的林地遮罩（箭竹草原、森林界線以上）：遠看是成片的箭竹與矮盤灌叢。
    let open_cover = max(tree_cover(masks.x), 0.0) * (1.0 - zone_trees)
        * select(smoothstep(30.0, 120.0, dist), 1.0, outside);
    var shrub_col = mix(bamboo_col, vec3<f32>(0.030, 0.052, 0.020), alpine * smoothstep(-0.1, 0.3, patches.x));
    if far_w > 0.0 && open_cover > 0.0 {
        let open_detail = select(clamp(detail_meadow, vec3<f32>(0.25), vec3<f32>(2.5)),
            clamp(far_bamboo / FAR_BAMBOO_MEAN, vec3<f32>(0.25), vec3<f32>(2.5)), bamboo_sampled);
        shrub_col *= mix(vec3<f32>(1.0), open_detail, far_w * (1.0 - alpine * 0.5));
    }
    shrub_col = mix(shrub_col, silvergrass, grassland);
    albedo = mix(albedo, shrub_col * (0.85 + 0.3 * clamp(0.5 + macro_n.x + detail.x * 0.4, 0.0, 1.0)), open_cover);
    // 高山植群帶：碎石坡與裸岩為主，灌叢與草本只剩零星斑塊。
    var scree_w = 0.0;
    var far_scree = vec3<f32>(0.0);
    if far_w > 0.0 && (alpine > 0.0 || scree_exposure > 0.0) {
        far_scree = far_plane(FAR_SCREE, in.world.xy, wdx, wdy);
    }
    if alpine > 0.0 {
        var scree = ZONE_GROUND_5 * (0.72 + 0.56 * clamp(0.5 + detail.x * 0.8 + fine.x * 0.5, 0.0, 1.0))
            * mix(vec3<f32>(1.0), vec3<f32>(1.10, 1.0, 0.86), clamp(0.5 + macro_n.x, 0.0, 1.0));
        if far_w > 0.0 {
            scree = mix(scree, far_scree, far_w);
        }
        scree_w = alpine * (1.0 - bed_w) * smoothstep(-0.45, 0.25, macro_n.x * 0.6 + patches.x * 0.5 + alpine - 0.75 + slope);
        albedo = mix(albedo, scree, scree_w);
    }
    albedo *= 0.8 + 0.4 * clamp(0.5 + detail.x * 0.5 + fine.x * 0.35, 0.0, 1.0);
    // 林下：隔一段距離看，樹冠縫隙裡是林下層的暗綠，不是土色地面（近處才看得到落葉與泥土）。
    // Inter-tree gaps seen from 40-180 m are deeply self-shaded subcanopy foliage crevices,
    // not bright sunlit meadow turf: keep deep canopy-crevice emerald so mid-range crowns merge.
    let trail_far = 1.0 - smoothstep(0.7, 1.4, trail_raw);
    let under = canopy_cover * (1.0 - far_canopy)
        * smoothstep(16.0, 58.0, dist + patches.x * 8.0) * (1.0 - trail_far * (1.0 - smoothstep(42.0, 88.0, dist)));
    let under_col = mix(vec3<f32>(0.026, 0.056, 0.013) * mix(vec3<f32>(1.0), stand, 0.5), bamboo_col * 0.58, bamboo_belt * 0.65);
    albedo = mix(albedo, under_col * (0.78 + 0.36 * clamp(0.5 + patches.x, 0.0, 1.0)), under);

    // ---- 林床（近處）：四層材質依遮罩決定權重，再依各層高度圖做 height blend。----
    // 步道與林床的交界不是一條線：邊界被幾公尺、幾十公分兩種尺度的噪聲推進推出，
    // 落葉與地被從兩側蓋進來（再由下面的 height blend 沿葉片輪廓收邊）。
    let trail_d = trail_raw
        + patches.x * 0.85 + detail.x * 0.45 + fine.x * 0.15;
    let trail_w = 1.0 - smoothstep(0.30, 1.20, trail_d);
    let forest_w = smoothstep(0.06, 0.3, max(masks.x, masks.y));
    // 路肩在植被遮罩被步道清掉的範圍內仍是林床，不退回草地色。
    // T52: a grass slope keeps the textured near ground (turf / soil between the
    // tussocks, an untextured sunlit sheet otherwise); beyond ~60 m it is sward colour.
    let floor_cover = max(max(mix(forest_w, 1.0 - smoothstep(25.0, 60.0, dist), grassland), banks.b * bank_soil), 1.0 - smoothstep(2.5, 4.5, trail_d)) * (1.0 - far_canopy) * (1.0 - under)
        * (1.0 - smoothstep(70.0, 150.0, dist)) * (1.0 - rock_w) * (1.0 - bed_w * (1.0 - bank_soil * 0.7)) * (1.0 - scree_w)
        * smoothstep(0.34202015,0.57,min(n_geo.z,face_up));
    var floor_shadow = 1.0;
    var floor_nm = vec2<f32>(0.0);
    var floor_rough = 0.9;
    var floor_ao = 1.0;
    if floor_cover > 0.003 {
        // 泥：陡處、小徑兩側的路肩、零星的裸露斑塊。苔：潮濕陰暗處成片。落葉：其餘（凹處堆得多）。
        let shoulder = (1.0 - smoothstep(1.0, 2.2, trail_d)) * 0.55;
        let soil_m = clamp(smoothstep(0.10, 0.30, slope + patches.x * 0.05) + shoulder
            + smoothstep(0.32, 0.6, -patches.x + macro_n.x * 0.3) * 0.8, 0.0, 1.0);
        // 霧林帶（櫟林到鐵杉雲杉）苔多；陡的切坡與土坡背光潮濕，也長苔。
        let cloud_belt = smoothstep(1400.0, 1700.0, elev) * (1.0 - smoothstep(2400.0, 2850.0, elev));
        // 林床的底是濕落葉；苔只在潮濕凹處、陡坡與霧林帶成片，不是整片草皮綠。
        let moss_m = smoothstep(0.40, 0.74, patches.x * 0.8 + (aux.x - 0.5) * 0.6 + detail.x * 0.25 - macro_n.x * 0.25
            + cloud_belt * 0.24 + smoothstep(0.25, 0.55, slope) * 0.22);
        // 草生地的近景地面是草皮（苔層貼圖偏亮綠，當草皮用），不是林下的落葉。
        let turf = max(clearing, grassland) * (1.0 - canopy_cover);
        var w = vec4<f32>(0.0);
        // 小徑上也有成堆沒被踩碎的落葉與露出的泥，不是一條均勻的色帶。
        // 越靠路緣落葉堆得越多，路心也有成片沒被踩碎的落葉。
        let trail_litter = smoothstep(-0.20, 0.30, detail.x * 0.7 - patches.x * 0.5 + fine.x * 0.3 + (trail_d - 0.45) * 0.6);
        w[3] = trail_w * (1.0 - 0.88 * trail_litter);
        w[1] = (1.0 - w[3]) * soil_m * (1.0 - 0.8 * turf);
        w[2] = (1.0 - w[3] - w[1]) * max(moss_m, turf) * smoothstep(0.9, 2.6, trail_d);
        w[0] = max(1.0 - w[1] - w[2] - w[3], 0.0);
        let k = (noised(in.world.xy / 4.3 + vec2<f32>(17.0, 3.0)).x * 0.5 + 0.5) * 8.0
            + noised(in.world.xy / 1.3).x * 0.35;
        // 陡坡：俯視投影會把貼圖沿坡面拉成條紋。依法線隨機選一個世界軸平面投影
        // （stochastic triplanar，由 TAA 混合），每像素仍只取一組樣本。
        let eye_dir = normalize(frame.camera_pos.xyz - in.world);
        let light_dir = sun_direction();
        let eye_t = eye_dir - n_geo * dot(n_geo, eye_dir);
        let light_t = light_dir - n_geo * dot(n_geo, light_dir);
        var eye_plane = eye_t.xy;
        var light_plane = light_t.xy;
        var fp = in.world.xy;
        var fdx = wdx;
        var fdy = wdy;
        if slope > 0.18 {
            let tri = pow(abs(n_geo), vec3<f32>(4.0));
            let pick = representation_noise(in.pos.xy) * (tri.x + tri.y + tri.z);
            if pick < tri.x {
                eye_plane = eye_t.yz; light_plane = light_t.yz;
                fp = in.world.yz; fdx = world_dx.yz; fdy = world_dy.yz;
            } else if pick < tri.x + tri.y {
                eye_plane = eye_t.xz; light_plane = light_t.xz;
                fp = in.world.xz; fdx = world_dx.xz; fdy = world_dy.xz;
            }
        }
        let near_floor = 1.0 - smoothstep(7.0, 15.0, dist);
        if near_floor > 0.0 {
            var dominant = select(0, 1, w.y > w.x);
            dominant = select(dominant, 2, w.z > w[dominant]);
            dominant = select(dominant, 3, w.w > w[dominant]);
            // A tied layer can weigh at most one half. Zero displacement there
            // and at UV switches keeps the intersection continuous across both.
            let strength = near_floor * smoothstep(0.0, 0.16, abs(fract(k) - 0.5))
                * smoothstep(0.50, 0.72, w[dominant]);
            let relief = floor_relief(dominant, fp, k, max(length(fdx), length(fdy)),
                vec3<f32>(eye_plane, dot(n_geo, eye_dir)), vec3<f32>(light_plane, dot(n_geo, light_dir)), strength);
            fp += relief.xy;
            floor_shadow = mix(1.0, relief.z, floor_cover);
        }
        var s: array<GroundSample, 4>;
        var score = vec4<f32>(-1.0);
        for (var i = 0; i < 4; i++) {
            if w[i] > 0.004 {
                s[i] = ground_sample(i, fp, fdx, fdy, k);
                let h = s[i].arh.z;
                let old_score = w[i] + h * 0.6 * smoothstep(0.0, 0.12, w[i]) * (1.0 - smoothstep(0.88, 1.0, w[i]));
                // High curled leaves cover moss, low leaf gaps expose the moss bed.
                let crest = (h - 0.5) * vec4<f32>(1.12, 0.74, 0.36, 0.70)[i];
                score[i] = mix(old_score, w[i] + crest * smoothstep(0.0, 0.16, w[i]), near_floor);
            }
        }
        let top = max(max(score[0], score[1]), max(score[2], score[3])) - 0.12;
        var total = 0.0;
        var col = vec3<f32>(0.0);
        var nm = vec2<f32>(0.0);
        var arh = vec3<f32>(0.0);
        for (var i = 0; i < 4; i++) {
            let b = max(score[i] - top, 0.0);
            if b > 0.0 {
                col += s[i].color * b;
                nm += s[i].nm * b;
                arh += s[i].arh * b;
                total += b;
            }
        }
        col /= total;
        nm /= total;
        arh /= total;
        // Baked T9-A leaves already carry the complete leaf silhouettes.
        // 宏觀色彩變化（幾公尺到幾十公尺的斑塊：偏紅褐 ↔ 偏暗褐）與濕度造成的深淺。
        let warm = clamp(0.5 + macro_n.x * 1.1 + patches.x * 0.5, 0.0, 1.0);
        col *= mix(vec3<f32>(0.94, 0.99, 0.80), vec3<f32>(1.08, 1.08, 0.82), warm);
        // Small ageing/desaturation variation; retain the baked brown leaf colour.
        let moss_part = clamp(max(score[2] - top, 0.0) / total, 0.0, 1.0);
        col = mix(col, vec3<f32>(luminance(col)) * vec3<f32>(1.12, 0.98, 0.86), 0.12 * (1.0 - moss_part));
        // 每片斑塊的明暗（葉堆新舊不同）。
        col *= 0.8 + 0.4 * clamp(0.5 + detail.x * 0.9 + fine.x * 0.3, 0.0, 1.0);
        // 苔：壓暗、往墨綠收（貼圖本身接近草皮的亮綠）。
        col = mix(col, col * mix(vec3<f32>(0.46, 0.52, 0.34), vec3<f32>(1.25, 1.18, 0.80), turf), moss_part);
        // 踩實的路面是濕的深褐土，不是橘色木屑。
        let trail_part = clamp(max(score[3] - top, 0.0) / total, 0.0, 1.0);
        col = mix(col, vec3<f32>(luminance(col)) * vec3<f32>(1.05, 0.70, 0.45), 0.80 * trail_part);
        // 濕度：十幾公尺的積水凹處與幾公尺的斑塊，濕處顏色深、表面亮。
        let wet = clamp(aux.x * 0.9 - 0.25 + patches.x * 0.55 - macro_n.x * 0.6 + trail_part * 0.15, 0.0, 1.0);
        col *= mix(1.08, 0.58, wet);
        // 低頻色塊：老葉堆（暗、偏灰褐）與新落葉區（亮、偏暖）幾公尺到幾十公尺交錯。
        let age = noised(in.world.xy / 11.0 + vec2<f32>(40.3, 7.9)).x * 0.6 + macro_n.x * 0.8;
        let litter_part = clamp(max(score[0] - top, 0.0) / total, 0.0, 1.0);
        col *= mix(vec3<f32>(1.0), mix(vec3<f32>(0.74, 0.72, 0.72), vec3<f32>(1.22, 1.10, 0.86), smoothstep(-0.45, 0.45, age)), litter_part);
        // 各帶的林床色：霧林偏苔綠、針葉林是暗的針葉層。
        col *= mix(vec3<f32>(1.0), zone_ground_tint(elev), 0.35 * (1.0 - trail_w));
        // 剛落下的葉：黃、橘、淡綠的完整葉片與枯枝（輪廓在貼圖裡，不是方格染色），
        // 兩層不同旋轉 / 尺度，成群出現在某些樹下。遠處由 mip 收斂成淡淡的暖色。
        let fresh_a = smoothstep(0.04, 0.34, age + noised(in.world.xy / 3.1 + vec2<f32>(9.0, 71.0)).x * 0.45);
        let fresh_b = smoothstep(0.10, 0.42, noised(in.world.xy / 5.3 + vec2<f32>(63.0, 21.0)).x * 0.7 - age * 0.4);
        let ra = mat2x2<f32>(0.5647, 0.4235, -0.4235, 0.5647);
        let rb = mat2x2<f32>(-0.2826, 0.4578, -0.4578, -0.2826);
        let la = textureSampleGrad(leaf_overlay, ground_sampler, ra * fp, ra * fdx, ra * fdy);
        let lb = textureSampleGrad(leaf_overlay, ground_sampler, rb * fp + vec2<f32>(0.37, 0.61), rb * fdx, rb * fdy);
        // 針葉林下是針葉層，沒有闊葉的新落葉。
        let fresh_cover = (1.0 - 0.6 * moss_part) * (1.0 - 0.35 * trail_part) * (1.0 - conifer);
        // Let protruding soil and moss interrupt the leaf silhouettes. Contact
        // shadows use the same cover as the visible leaves.
        let exposed = 1.0 - near_floor * smoothstep(0.49, 0.71, arh.z);
        let leaf_cover = fresh_cover * exposed;
        let ca = smoothstep(0.35, 0.6, la.a) * fresh_a * leaf_cover;
        let cb = smoothstep(0.35, 0.6, lb.a) * fresh_b * leaf_cover;
        // The separate fresh-leaf cutouts sit above the litter bed. Sample
        // their silhouettes toward the sun at a 4 mm contact distance.
        if near_floor > 0.0 && leaf_cover > 0.01 {
            let offset = light_plane * (0.004 / max(dot(n_geo, light_dir), 0.20));
            let sa = textureSampleGrad(leaf_overlay, ground_sampler, ra * (fp + offset), ra * fdx, ra * fdy).a;
            let sb = textureSampleGrad(leaf_overlay, ground_sampler, rb * (fp + offset) + vec2<f32>(0.37, 0.61), rb * fdx, rb * fdy).a;
            let contact = max(smoothstep(0.25, 0.60, sa) * fresh_a, smoothstep(0.25, 0.60, sb) * fresh_b);
            col *= 1.0 - 0.46 * near_floor * leaf_cover * contact;
        }
        let dull = mix(0.85, 0.55, wet) * mix(1.0, 0.58, near_floor);
        let leaf_a = mix(la.rgb * dull, col, near_floor * 0.36);
        let leaf_b = mix(lb.rgb * dull, col, near_floor * 0.36);
        col = mix(col, leaf_b, cb);
        col = mix(col, leaf_a, ca);
        arh.y = mix(arh.y, 0.62, max(ca, cb));
        if conifer > 0.01 {
            let uv = fp / 0.7;
            let nc = textureSampleGrad(needle_litter, ground_sampler, uv, 0, fdx / 0.7, fdy / 0.7).rgb;
            let needle_col = select(nc / 12.92, pow((nc + 0.055) / 1.055, vec3<f32>(2.4)), nc > vec3<f32>(0.04045));
            let needle_nm = textureSampleGrad(needle_litter, ground_sampler, uv, 1, fdx / 0.7, fdy / 0.7).xy * 2.0 - 1.0;
            let needle_arh = textureSampleGrad(needle_litter, ground_sampler, uv, 2, fdx / 0.7, fdy / 0.7).rgb;
            let cover = conifer * (1.0 - moss_part) * (1.0 - 0.65 * trail_part);
            col = mix(col, needle_col * mix(1.0, 0.65, wet) * (0.9 + 0.2 * age), cover);
            nm = mix(nm, needle_nm, cover);
            arh = mix(arh, needle_arh, cover);
        }
        floor_rough = arh.y * mix(1.0, 0.5, wet);
        floor_ao = arh.x * (1.0 - near_floor * (1.0 - smoothstep(0.12, 0.52, arh.z)) * 0.28);
        floor_nm = nm * floor_params.controls.x;
        albedo = mix(albedo, col, floor_cover);
    }

    // 細節法線：高度場 bump（岩石最強），加上細尺度的凹凸。
    let bump = mix(0.22, 0.4, max(rock_w, scree_w)) + dirt_w * 0.08;
    let open_meadow = open_grass_site * (1.0 - canopy_cover) * veg_w;
    var grad = (detail.yz * bump + fine.yz * 0.05) * (1.0 - 0.75 * floor_cover);
    // 草叢與芒草坡的起伏（遠看有風吹草浪與灌叢立體明暗，不是光滑色板）；溪床改用石塊本身的凹凸。
    grad += (detail.yz * 0.34 + patches.yz * 0.52) * open_meadow * (1.0 - shrub_w) * (1.0 - 0.45 * far_w) + shrub.yz * 1.5 * shrub_w * open_meadow;
    if far_w > 0.0 && open_meadow > 0.0 {
        grad -= far_plane_normal(select(FAR_MEADOW, FAR_BAMBOO, bamboo_belt > 0.5), in.world.xy, wdx, wdy) * 0.72 * open_meadow * far_w;
    }
    grad = mix(grad, (pebble.to_center * pebble_w * (1.0 - pebble_h) * 1.1 + cobble.to_center * cobble_w * (1.0 - cobble_h) * 1.6
        + boulder.to_center * boulder_w * (1.0 - boulder_h) * 2.4) * (1.0 - bank_soil * 0.6) + fine.yz * 0.06 + detail.yz * 0.05, bed_w);
    grad = mix(grad,relief_grad+fine.yz*0.06,relief_blend*bed_w);
    // Rock uses its three tangent projections, never the stretched XY floor bump.
    // A low bank outcrop is under sixty degrees: the XY bump is not stretched
    // there, and it is the only decimetre relief such a face has.
    grad = mix(grad*(1.0-exposed), (detail.yz*0.34+fine.yz*0.13)*exposed+grad*(1.0-exposed), low_bank);
    // 樹冠球：球頂朝天、側面朝外，縫隙暗。像素涵蓋範圍接近樹冠大小時淡出成平均值。
    let crown_fade = clamp(far_canopy + under * 0.55, 0.0, 1.0) * clamp(CROWN_CELL / (footprint * 2.2) - 0.35, 0.0, 1.0);
    var crown = vec3<f32>(1.0, 0.0, 0.0);
    var crown_grad = vec3<f32>(0.0);
    if crown_fade > 0.0 {
        let crown_t = far_crown_blend(in.world);
        let warp_xy = patches.yz * (0.03 + 0.16 * crown_t);
        let c = far_crown_cells(in.world.xy / CROWN_CELL + warp_xy, crown_t);
        crown = c;
        crown_grad = vec3<f32>(c.yz, 0.0);
        if n_geo.z < 0.7071068 {
            let wx = far_crown_cells(in.world.yz / CROWN_CELL + warp_xy, crown_t);
            let wy = far_crown_cells(in.world.zx / CROWN_CELL + warp_xy, crown_t);
            let w0 = pow(abs(n_geo), vec3<f32>(4.0));
            let w = w0 / dot(w0, vec3<f32>(1.0));
            crown = wx * w.x + wy * w.y + c * w.z;
            crown_grad = vec3<f32>(0.0, wx.y, wx.z) * w.x
                + vec3<f32>(wy.z, 0.0, wy.y) * w.y + vec3<f32>(c.yz, 0.0) * w.z;
        }
        let billow = clamp(0.5 + patches.x * 0.75 + macro_n.x * 0.45, 0.0, 1.0);
        crown.x = clamp(mix(crown.x, crown.x * (0.86 + 0.26 * billow), crown_t), 0.0, 1.0);
        crown_grad = vec3<f32>(crown_grad.xy, 0.0) * 1.45 * crown_fade;
    }
    // Single unified cauliflower-crown crevice modulation (no duplicate shell multiplication,
    // which previously squared the cell border into 4.4x polka-dot leopard rings).
    albedo *= mix(1.0, mix(0.64, 1.15, crown.x), crown_fade);
    // 樹冠與林下層蓋住的地面：遠看到的是樹冠頂面，不跟著底下 5 m 的步道切坡或小溝起伏。
    let canopy_like = clamp(far_canopy + under * 0.65, 0.0, 1.0);
    var n_light = n_geo;
    if canopy_like > 0.0 {
        let broad_n = normalize(textureSampleLevel(normal_tex, material_sampler, uv, 3.5).xyz);
        // A distant crown top faces the sky, even on a steep forested hill.
        // Tilting the whole crown with the bare slope falsely puts every leaf
        // in the mountain's backface and removes its sky/sun illumination.
        let crown_up = normalize(mix(broad_n,vec3<f32>(0.0,0.0,1.0),far_canopy));
        n_light = normalize(mix(n_geo,crown_up,canopy_like));
    }
    // The actual rasterized cliff plane gives stable facet lighting where the
    // fine heightfield normal is no longer the slope of the selected LOD mesh.
    let face_n0 = normalize(cross(world_dx,world_dy));
    let face_n = select(-face_n0,face_n0,dot(face_n0,n_geo)>=0.0);
    n_light = normalize(mix(n_light,face_n,rock_w*(1.0-canopy_like)*0.6*face_weight*(1.0-reconstruction_weight)));
    let rock_grad = rock_relief - n_light*dot(rock_relief,n_light);
    let base_n = normalize(n_light - mix(vec3<f32>(grad,0.0),crown_grad,clamp(far_canopy + under * 0.55, 0.0, 1.0))
        - rock_grad * exposed * (1.0-canopy_like) * rock_relief_scale);
    let tangent = normalize(vec3<f32>(1.0, 0.0, 0.0) - base_n * base_n.x);
    let bitangent = cross(base_n, tangent);
    let n = normalize(base_n + (tangent * floor_nm.x + bitangent * floor_nm.y) * floor_cover);
    // 細節凹處的遮蔽（便宜的 micro AO）。
    let micro_ao = clamp(0.8 + detail.x * 0.35 + fine.x * 0.15, 0.45, 1.0);

    let l = sun_direction();
    let nl = max(dot(n, l), 0.0);
    let geo_nl = dot(n_light, l);
    var vis = 0.0;
    if geo_nl > 0.0 {
        // Within TREE_SHADOW_DISTANCE (~140 m), real tree CSM casters shadow the subcanopy
        // crevices between trees; only lift the receiver to crown top beyond 130..215 m!
        let crown_height = zone_height(elev) * 0.6;
        let shadow_lift = crown_height * far_canopy * smoothstep(125.0, 215.0, dist);
        vis = sun_shadow(in.world + vec3<f32>(0.0, 0.0, shadow_lift), n_light)
            * mix(1.0, 0.62, under * (1.0 - far_canopy));
    }
    var talus = mix(vec3<f32>(0.095,0.10,0.096),rock*0.88,0.45+0.35*stone)
        * (0.65+0.65*stone+0.15*detail.x);
    if far_w > 0.0 && scree_exposure > 0.0 {
        talus = mix(talus, far_scree, far_w);
    }
    albedo = mix(albedo,talus,scree_exposure*(1.0-far_canopy)*0.85);
    albedo = mix(albedo, albedo * vec3<f32>(0.65,0.83,0.6), banks.g * (1.0 - bed_w) * 0.35);
    albedo *= mix(1.0, 0.62, banks.r * (1.0-banks.b*0.85) * (1.0 - far_canopy));

    // 雨後（frame.zone.y）：地表變暗、粗糙度下降，遠處樹冠不受影響。
    let wet = frame.zone.y * (1.0 - far_canopy);
    albedo *= mix(1.0, 0.68, wet);
    let dry_rough = mix(mix(mix(0.9, 0.7, rock_w), mix(0.62, 0.38, wet_core), bed_w), clamp(floor_rough, 0.3, 1.0), floor_cover) * mix(1.0, 0.45, wet);
    // Submerged stones have no air/stone interface: their sharp air Fresnel
    // highlights otherwise leak through refraction as cyan pinpoints.
    let submerged = smoothstep(0.02, 0.20, water_depth);
    // A broad wet film on newly exposed stones; weak water/stone Fresnel
    // below the surface, extinguished with depth. Never restore the former
    // sharp, unbounded air-interface highlight that caused cyan pinpoints.
    let film = relief_blend*bed_w*wet_core;
    var rough = dry_rough;
    var shallow_spec = 0.0;
    if film > 0.0 {
        rough = mix(dry_rough,max(0.30,dry_rough*0.78),film);
        shallow_spec = film*exp(-max(water_depth,0.0)*4.0)*0.12;
    }
    let fresnel_stone = mix(0.04,0.008,submerged);
    let spec = mix(1.0,shallow_spec,submerged)
        * min(ggx_spec(n,v,l,rough,fresnel_stone),mix(4.0,0.6,film))
        * clamp(dot(n_geo,v)*4.0,0.0,1.0);
    // 遠景樹冠：與幾何樹 / voxel 相同的 wrap 漫射 + 葉片透光，亮度才接得上。
    let nl_canopy = max(nl * 0.8 + 0.2, 0.0) + 0.12;
    // Project the moving light field along sunlight onto the relief, rather
    // than painting an independent animation over the screen. Noise ridges
    // focus on the lit stone slopes; depth extinguishes their contrast.
    var caustic = 1.0;
    if relief_blend > 0.0 && water_depth > 0.0 {
        let t = frame.exposure.z;
        // Routed depths are bilinearly filtered across wet/dry grid cells.
        // Test against the reconstructed surface too: a positive depth texel
        // alone must not project caustics up a dry C1 bank or an exposed stone.
        let water_level = bed_water_level(in.world.xy);
        let water_column = water_level.x-in.world.z;
        let optical_depth = max(0.0,water_column-relief_height);
        let hit = relief_world-l.xy/max(l.z,0.2)*optical_depth;
        caustic += water_caustic_wave(hit,optical_depth,dot(n,l),t)
            * relief_blend*bed_w*smoothstep(0.0,0.2,water_level.y);
        // Crevices retain a longer, greener water path than raised summits.
        albedo *= mix(vec3<f32>(1.0),vec3<f32>(0.74,0.89,0.93),
            (1.0-relief_ao)*smoothstep(0.02,0.20,water_depth));
    }
    let sun_e = sun_illuminance() * cloud_transmittance(in.world) * mix(nl, nl_canopy, max(far_canopy, 0.7 * open_meadow)) * vis * relief_shadow * floor_shadow * caustic * smoothstep(-0.05, 0.1, geo_nl) * mix(1.0, micro_ao, 0.5);
    // 樹下：天空被樹冠遮住（直射光的遮蔽由 CSM 提供）。
    let crown_ao = mix(1.0, mix(0.35, 1.15, crown.x), crown_fade);
    let canopy_ao = crown_ao * mix(1.0, 0.6, smoothstep(0.2, 0.9, masks.x) * zone_trees * crown_slope) * (1.0 - 0.5 * far_canopy) * (1.0 - 0.3 * under);
    // Material AO replaces micro AO on textured floor; avoid multiplying two
    // estimates of the same leaf crevices. SSAO remains in GI resolve.
    let surface_ao = mix(micro_ao, max(floor_ao, 0.72), floor_cover);
    let floor_ambient_ao = max(mix(clamp(cavity, 0.0, 1.0), 1.0, 0.7 * canopy_like) * surface_ao * canopy_ao, floor_cover * 0.58);
    // A heightfield/root-density estimate is not visibility of a vertical
    // exposed face. There, leave crevice occlusion to the screen-space pass
    // and retain only weak micro occlusion; CSM still shadows direct sunlight.
    let open_cliff = (1.0-crown_slope) * max(rock_w,exposure.g);
    // Crown tops use foliage visibility, not root-density and ground-cavity
    // occlusion. Those describe the forest floor several metres below them.
    let foliage_ao = max(crown_ao * 0.7, 0.45);
    let ambient_ao = mix(floor_ambient_ao,foliage_ao,far_canopy);
    let ao = mix(ambient_ao,0.9+0.1*surface_ao,open_cliff) * relief_ao;
    let filtered_sky = sky_irradiance(vec3<f32>(0.0,0.0,1.0)) * vec3<f32>(0.10,0.18,0.025) * floor_cover;
    // Canopy-filtered diffuse transmission complements the open-sky SH term
    // in GI resolve. It preserves shaded brown leaves without raising exposure.
    let radiance = albedo / PI * (sun_e + filtered_sky) + sun_e * spec * (mix(0.3, 1.0, rock_w) + bed_w * mix(0.1, 0.9, wet_core) + wet * 0.7) * (1.0 - far_canopy) * (1.0 - smoothstep(250.0, 1200.0, dist));
    var o: GOut;
    o.direct = vec4<f32>(radiance * pre_exposure(), 1.0);
    o.albedo = vec4<f32>(albedo, ao);
    o.normal = vec4<f32>(encode_normal(n), motion_vector(in.world, in.world));
    let dbg = u32(frame.zone.z);
    if dbg != 0u {
        let shade = 0.25 + 0.75 * clamp(dot(n, sun_direction()), 0.0, 1.0);
        var col = debug_cascade_color(in.world);
        if dbg == 2u {
            col = debug_elevation_color(elev);
        } else if dbg == 5u {
            col = debug_lod_color(in.lod);
        } else if dbg == 3u {
            col = mix(vec3<f32>(0.75, 0.6, 0.3), vec3<f32>(0.05, 0.3, 1.0), aux.y);
        }
        o.direct = vec4<f32>(col * shade * 2.5, 1.0);
        o.albedo = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    if floor_params.controls.y > 0.5 && dist < floor_params.controls.y && trail_d > 1.2 {
        o.direct = vec4<f32>(4.0, 0.0, 4.0, 1.0);
        o.albedo = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    return o;
}


// Coverage only: the depth prepass cuts gaps; the Equal-tested main pass
// shades the original ground anchor without repeating this ray march.
fn far_crown_grazing(in: VsOut) -> bool {
    let ray = normalize(in.world - frame.camera_pos.xyz);
    let broad_n = textureSampleLevel(normal_tex, material_sampler, terrain_uv(in.world.xy), 3.0).xyz;
    return dot(-ray, broad_n) < 0.22;
}
// 只在掠射視線（可能是稜線剪影）呼叫；俯看坡面直接取該點。
fn far_crown_trace(in: VsOut, lift: f32) -> vec4<f32> {
    let ray = normalize(in.world - frame.camera_pos.xyz);
    let step_t = 4.5 / max(length(ray.xy), 0.25);
    // Same field as the material, so the silhouette and its shading agree.
    let blend = far_crown_blend(in.world);
    var p = in.world;
    for (var i = 0; i < 5; i++) {
        let g = height_at(p.xy, 0.0);
        // Crown heights are bounded by [0.55, 1] times lift. Hash the
        // neighbourhood only when the ray lies inside that interval.
        if p.z <= g + lift * 0.55 { return vec4<f32>(p, 0.0); }
        if p.z <= g + lift {
            let c = far_crown_cells(p.xy / CROWN_CELL, blend).x;
            if p.z <= g + lift * (0.55 + 0.45 * c) { return vec4<f32>(p, c); }
        }
        p += ray * step_t;
    }
    // 仍在殼內（迎面坡）就當作命中；越過殼頂（稜線外）且終點仍是森林才是缺口。
    // 林緣（湖岸、空地）不切：同一片三角形後面沒有別的表面，切了會露出破洞。
    let g_end = height_at(p.xy, 0.0);
    if p.z > g_end + lift && far_crown_height(p.xy, g_end, 1.0) > 0.6 * lift / max(far_crown_weight(in.world), 1e-3) {
        // 缺口後面必須真的有遠處的表面：再往前 40／100 m 視線仍在地面上、且不是水域
        // （湖盆背向坡被剔除、水面只靠深度判斷，缺口會變成白洞）。
        var behind = true;
        for (var k = 1; k <= 2; k++) {
            let q = p + ray * (f32(k * k) * 25.0 + 15.0) / max(length(ray.xy), 0.25);
            let uq = terrain_uv(q.xy);
            let wet = textureSampleLevel(water_depth_tex, linear_clamp, uq, 0.0).r;
            if q.z < height_at(q.xy, 0.0) + lift || wet > 0.0 { behind = false; }
        }
        if behind { return vec4<f32>(p, -1.0); }
    }
    return vec4<f32>(p, 0.0);
}

@fragment
fn fs_depth(in: VsOut) {
    if in.lift < 0.5 || !far_crown_grazing(in) { return; }
    // A gap requires the march endpoint to be above the envelope. Reject
    // interior slopes before evaluating five nine-cell crown neighbourhoods.
    let ray = normalize(in.world - frame.camera_pos.xyz);
    let step = ray * (4.5 / max(length(ray.xy), 0.25));
    var end = in.world;
    for (var i = 0; i < 5; i++) { end += step; }
    if end.z <= height_at(end.xy, 0.0) + in.lift { return; }
    if far_crown_trace(in, in.lift).w < 0.0 { discard; }
}

// 主 pass 以 Equal 比對預先 pass 的深度，缺口像素不會進來，這裡不 discard（保留 early-Z）。
@fragment
fn fs_main(in: VsOut) -> GOut {
    // Coverage belongs to the prepass; shade its original ground anchor.
    var ground_in = in;
    ground_in.world.z -= in.lift;
    return shade_terrain(ground_in, ground_in.world.z);
}
