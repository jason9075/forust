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
    elev_lo: f32,       // 等效海拔範圍（公尺，manifest elevation）
    elev_hi: f32,
    scale_min: f32,
    scale_max: f32,
    height: f32,
    floor_detail: u32,
    elev_fade: f32,     // 範圍外側的漸變寬度（公尺）
    mid_layer: f32,     // 1 sparse mid-layer wood; -1 tall herb, low stature at trail edge
    leaf_tint: f32,     // 樹冠亮度倍數：闊葉 1，針葉 ZONE_CONIFER_TINT（墨綠）
    bank_class: u32,
    leaf_hue: u32,      // T47 針葉物種色相（RGB8，100 = 1，相對 CONIFER_RGB）
    grassland: f32,     // T52 開闊草坡中心的適性倍數（芒草 > 1，林床植物 < 1）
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
    zone: vec4<f32>,      // x 地形 z=0 的海拔（m）
    micro: MicroRelief,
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
@group(0) @binding(11) var zone_tex: texture_2d<f32>;
@group(0) @binding(12) var banks_tex: texture_2d<f32>;
@group(0) @binding(13) var water_depth_tex: texture_2d<f32>;

var<workgroup> tile_count: atomic<u32>;

fn tex_uv(p: vec2<f32>) -> vec2<f32> {
    return (p / params.m_per_texel + 0.5) / params.texels;
}

// Match the near terrain rasterizer's alternating diagonals. Bilinear height
// can lie metres above a steep saddle's actual triangle and float a tree root.
fn ground_height(p:vec2<f32>)->f32 {
    let corridor=smoothstep(0.05,0.25,textureSampleLevel(banks_tex,lin,tex_uv(p),0.0).r);
    let grid=p/params.m_per_texel;
    let h=terrain_parent_height(height_tex,grid);
    if corridor>0.0 {return mix(h,c1_height(height_tex,grid),corridor);}
    return h;
}

fn root_micro_sample(p: vec2<f32>) -> vec3<f32> {
    return micro_sample(p,tex_uv(p),params.trail,trail_distance_tex,aux_tex,banks_tex,water_depth_tex,lin,params.micro);
}

fn ground_bands(p: vec2<f32>) -> u32 {
    if params.m_per_texel != 2.0 || any(p<vec2<f32>(0.0)) || any(p>=vec2<f32>(params.texels*params.m_per_texel)) {
        return 0u;
    }
    let t = micro_triangle(p,MICRO_SPACING);
    let h = root_micro_sample(t.a)*t.w.x+root_micro_sample(t.b)*t.w.y+root_micro_sample(t.c)*t.w.z;
    return pack4x8snorm(vec4<f32>(h/micro_peak(params.micro),0.0));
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

// 範圍內滿權重，外側各 fade 寬度內漸變（forest_terrain::zones::elevation_weight）。
fn band(x: f32, lo: f32, hi: f32, fade: f32) -> f32 {
    return smoothstep(lo - fade, lo, x) * (1.0 - smoothstep(hi, hi + fade, x));
}

// 物種在此處的適性（不含叢聚）：濕度 × 遮蔭 × 坡度 × 等效海拔 × 步道旁的層次。
// site: x 草原場（稜線曝露），y 空地核心 0..1，zw 世界座標。grass: 開闊草坡 0..1（zone_grassland）。
fn suitability(sp: Species, layer: u32, moisture: f32, canopy: f32, slope: f32, elev: f32, trail_d: f32, site: vec4<f32>, bank_group: u32, grass: f32) -> f32 {
    let category = select(sp.bank_class, 3u, sp.bank_class >= 3u);
    if category != bank_group { return 0.0; }
    if bank_group > 0u {
        var preference = 1.0;
        if sp.bank_class == 3u { preference = 0.08 + 1.4 * (1.0-canopy); }
        if sp.bank_class == 4u { preference = 0.25 + (1.0-canopy); }
        if sp.bank_class >= 5u { preference = 0.15 + canopy; }
        return preference * band(elev,sp.elev_lo,sp.elev_hi,sp.elev_fade)
            * band(moisture,sp.moist_lo,sp.moist_hi,0.15);
    }
    var suit = band(moisture, sp.moist_lo, sp.moist_hi, 0.15);
    // T52: on an open grass slope silvergrass dominates and forest-floor plants thin out.
    if layer != LAYER_TREE { suit *= mix(1.0, sp.grassland, grass); }
    // 空地裡的高草本身就是遮蔭：耐陰的蕨與草本在草地裡仍有一半的適性，空地才不會是裸地。
    let shade = max(canopy, 0.5 * site.y);
    suit *= mix(1.0 - shade, shade, sp.shade * 0.5 + 0.5) * 0.97 + 0.03;
    if layer == LAYER_TREE && sp.leaf_tint < 0.99 {
        suit *= zone_conifer_groves(elev, moisture, site.x, site.zw);
    }
    // 林緣灌叢：空地邊緣的過渡帶是小樹與灌木（2–8 m），由林內往草地逐漸變矮。
    if sp.mid_layer > 0.5 {
        suit *= 1.0 + 6.0 * 4.0 * site.y * (1.0 - site.y);
    }
    suit *= 1.0 - smoothstep(sp.slope_max * 0.7, sp.slope_max, slope);
    suit *= band(elev, sp.elev_lo, sp.elev_hi, sp.elev_fade);
    // Retain a sparse clear trail margin, then layer small woody crowns
    // between the tall trunks. Existing species clumps break up the spacing;
    // low ferns/taro and the root exclusion on the path remain unchanged.
    if sp.mid_layer > 0.5 {
        // T47: the reference trail (out/t46/ref/broadleaf_trail.png) is lined
        // by a dense 3-10 m subcanopy; halving it inside the forest left long
        // sunlit corridors between bare trunks. Keep the clear trail margin.
        suit *= mix(0.18, 1.0, smoothstep(4.0, 14.0, trail_d));
    }
    if sp.floor_detail == 1u || sp.floor_detail == 2u {
        suit *= 1.0 + 5.0 * (1.0-smoothstep(8.0, 16.0, trail_d));
    }
    return suit;
}

// 一個 jittered-grid cell 的散佈結果（到選出物種與尺寸為止）。喬木層的結果是決定性的，
// 林下層可以用同一個函式重算某棵樹的位置，把附生植物放到樹幹上。
struct Site {
    ok: bool,
    p: vec2<f32>,
    height: f32,
    elev: f32,
    uv: vec2<f32>,
    species: u32,
    h3: u32,
    scale: f32,
    ground_normal: vec3<f32>,
    // Understorey in an open clearing (no crown overhead): drawn out to the
    // streaming edge, see vegetation_coverage.
    open: bool,
};

fn eval_site(layer: u32, tx: u32, ty: u32, origin: vec2<f32>, c: u32) -> Site {
    var site: Site;
    site.ok = false;
    let info = params.layers[layer];
    let cell = params.tile_size / f32(info.cells);
    let cell_area = cell * cell;
    let cx = c % info.cells;
    let cy = c / info.cells;
    let h = hash3(tx * 4099u + cx, ty * 7919u + cy, layer * 977u);
    let j = vec2<f32>(hash_f(h), hash_f(h ^ 0x9e3779b9u));
    let p = origin + (vec2<f32>(f32(cx), f32(cy)) + j) * cell;
    if p.x < 0.0 || p.y < 0.0 || p.x >= params.extent || p.y >= params.extent {
        return site;
    }
    let uv = tex_uv(p);
    let m = textureSampleLevel(mask_tex, lin, uv, 0.0);
    let aux = textureSampleLevel(aux_tex, lin, uv, 0.0); // moisture, channel, clearing, veg slope/(π/2)
    let height = ground_height(p);
    let banks = textureSampleLevel(banks_tex, lin, uv, 0.0);
    let water_sample = textureSampleLevel(water_depth_tex, lin, uv, 0.0).rg;
    let water_depth = water_sample.r;
    let stone_sorting = near_stone_sorting(water_sample.g,banks.a);
    let trail_raw = trail_distance(p, params.trail, trail_distance_tex, lin);
    let open_core = clearing_core(aux.z);
    // Narrow mountain trail bench: keep tree roots clear of the foreground ~2.8 m tread vista,
    // while letting trees stand on supported side-slopes from ~2.8-5.2 m so broadleaf crowns
    // arch over the trail instead of leaving a 14 m wide road-cut scar in mid/aerial views.
    var eff_tree_mask = m.x;
    if trail_raw > 2.8 && trail_raw < 9.5 && water_depth <= 0.0 && banks.b < 0.05 && open_core < 0.25 {
        let trail_surround = textureSampleLevel(mask_tex, lin, uv, 2.5).x;
        eff_tree_mask = max(eff_tree_mask, trail_surround * smoothstep(2.8, 5.2, trail_raw));
    }
    if layer == LAYER_TREE && (eff_tree_mask < 0.001 || water_depth > 0.0) { return site; }
    // 植物帶：等效海拔決定物種，森林界線以上與箭竹草原沒有喬木。
    let zone = textureSampleLevel(zone_tex, lin, uv, 0.0).rg;
    let elev = params.zone.x + height + zone.x;
    let open_wide = textureSampleLevel(aux_tex, lin, uv, 3.5).z;
    let edge_cover = forest_edge_cover(eff_tree_mask, open_wide, p);
    let trail_d = trail_raw + (value_noise(p / 1.7, 4231u) - 0.5) * 0.7;
    let grass = zone_grassland(elev, zone.y, zone.x, trail_raw, p);
    let zone_trees = zone_tree_cover_with(elev, zone.y, grass);
    var canopy = edge_cover * zone_trees;
    if layer != LAYER_TREE {
        // The tree-exclusion mask is not an overhead-light mask. Crown cover
        // spans the narrow trail even where tree roots cannot be planted.
        let surrounding = textureSampleLevel(mask_tex,lin,uv,2.0).x;
        let crown = tree_cover(surrounding)*zone_trees;
        canopy = max(canopy,crown*(1.0-smoothstep(3.0,7.0,trail_d)));
    }
    var layer_mask = canopy;
    // 林下與地被：樹冠下整片都長（林床要被蕨類 / 草本蓋滿），林外才看各自的遮罩。
    // 沒有喬木的高海拔（草原、高山）仍由原本的樹遮罩決定哪裡長灌叢與箭竹。
    if layer == LAYER_UNDERSTORY {
        layer_mask = max(max(max(m.y, tree_cover(m.x)), canopy), max(0.85 * open_core, grass));
    } else if layer == LAYER_GROUND {
        layer_mask = max(max(max(m.z, tree_cover(m.x)), canopy), max(0.85 * open_core, grass));
    }
    // 小徑：踩實的路面不長東西，路緣的邊界用噪聲打散；樹離路心至少 ~1.5 m。
    if layer == LAYER_TREE {
        layer_mask *= smoothstep(1.2, 2.2, trail_d);
    } else {
        layer_mask *= smoothstep(0.48, 0.82, trail_d);
    }
    // 河床不長，但溪溝兩岸的植被要壓到水邊（邊界用噪聲打散）：樹冠蓋住窄溪，蕨長到石縫。
    let bank = aux.y + (value_noise(p / 5.0, 977u) - 0.5) * 0.22;
    if layer != LAYER_TREE {
        layer_mask *= 1.0 - smoothstep(0.50, 0.85, bank);
    }
    // 坡度取實際高度圖（含步道切坡），不是平滑過的植被坡度：切坡上也要長蕨與草。
    let du = vec2<f32>(1.0/params.texels, 0.0);
    let dhx = textureSampleLevel(height_tex,lin,uv+du,0.0).r - textureSampleLevel(height_tex,lin,uv-du,0.0).r;
    let dhy = textureSampleLevel(height_tex,lin,uv+du.yx,0.0).r - textureSampleLevel(height_tex,lin,uv-du.yx,0.0).r;
    let ground_normal = normalize(vec3<f32>(-dhx, -dhy, 2.0*params.m_per_texel));
    // Central differences can cancel across a narrow V-shaped slot. Require
    // support on the actual triangle beneath the root as well. Retain
    // full density through 60 degrees, fade to no rooted plants at 70.
    let support_cell=clamp(vec2<i32>(floor(p/params.m_per_texel)),vec2<i32>(0),vec2<i32>(i32(params.texels)-2));
    let ha=textureLoad(height_tex,support_cell,0).r;
    let hb=textureLoad(height_tex,support_cell+vec2<i32>(1,0),0).r;
    let hc=textureLoad(height_tex,support_cell+vec2<i32>(1,1),0).r;
    let hd=textureLoad(height_tex,support_cell+vec2<i32>(0,1),0).r;
    let local=fract(p/params.m_per_texel);
    var grade=vec2<f32>(0.0);
    if (support_cell.x+support_cell.y)%2==0 {
        grade=select(vec2<f32>(hc-hd,hd-ha),vec2<f32>(hb-ha,hc-hb),local.y<=local.x);
    } else {
        grade=select(vec2<f32>(hc-hd,hc-hb),vec2<f32>(hb-ha,hd-ha),local.x+local.y<=1.0);
    }
    let grade2=dot(grade,grade)/(params.m_per_texel*params.m_per_texel);
    let support_up=min(ground_normal.z,inverseSqrt(1.0+grade2));
    // Preserve the established forest-scale eligibility away from carved
    // banks. Metre-scale mountain roughness is not a reason to clear a whole
    // ordinary hillside. Newly carved wet corridors require local support.
    if layer==LAYER_TREE {layer_mask*=smoothstep(0.18,0.48,ground_normal.z);}
    let carved_bank=smoothstep(0.05,0.25,banks.r);
    layer_mask*=mix(1.0,smoothstep(0.34202015,0.5,support_up),carved_bank);
    let slope = select(acos(clamp(ground_normal.z, 0.0, 1.0)), aux.w * 1.5707963, layer == LAYER_TREE);

    // Fixed class densities precede variant choice; adding variants never adds layers.
    var bank_group = 0u;
    let candidate = hash_f(h ^ 0x18ba9u);
    let dry = water_depth <= 0.001;
    if trail_d > 1.5 && water_depth <= 0.60 {
        if layer == LAYER_GROUND {
            let wet_bed=select(0.0,1.0,water_depth>0.001 && banks.r>0.05);
            let cobbles = min(mix(0.10*banks.b, mix(0.65,0.85,stone_sorting),wet_bed)*cell_area,0.8);
            let boulders = mix(0.008*smoothstep(0.65,0.9,banks.r),0.025*stone_sorting,wet_bed)*cell_area;
            if candidate < cobbles { bank_group = 1u; }
            else if candidate < cobbles + boulders { bank_group = 2u; }
        } else if layer == LAYER_UNDERSTORY && dry {
            let bank_patch = smoothstep(0.25,0.65,value_noise(p/6.0,1891u));
            if candidate < 0.18 * banks.g * bank_patch * cell_area { bank_group = 3u; }
        }
    }
    if bank_group == 0u && !dry { return site; }
    if bank_group == 0u && layer != LAYER_TREE { layer_mask *= 1.0-banks.b; }
    var supported_height = height;
    let site_v = vec4<f32>(zone.y, open_core, p);
    // 各物種權重：manifest 密度 × 適性 × 叢聚。
    // A grass slope is a continuous sward, not separate clumps in bare ground.
    let clump_floor = select(mix(0.06, 0.6, grass), 0.7, layer == LAYER_TREE);
    var total = 0.0;
    var max_w = 0.0;
    for (var s = 0u; s < info.species_count; s++) {
        let sp = species[info.first_species + s];
        let suit = suitability(sp, layer, aux.x, canopy, slope, elev, trail_d, site_v, bank_group, grass);
        let clump = smoothstep(0.25, 0.75, value_noise(p / sp.clump_scale, sp.asset * 131u + 17u));
        total += sp.weight * suit * (clump_floor + (1.0 - clump_floor) * clump);
        max_w = max(max_w, sp.weight);
    }
    if total <= 0.0 {
        return site;
    }
    // 喬木：只要這個帶有任何適生樹種就維持原本的林分密度（各帶的樹種數與 manifest 密度不同，
    // 不能讓樹種少的帶變稀）；總權重趨近零（所有樹種都在範圍外）時才淡出。沒有樹種就不生成，
    // 不退回低地預設樹。
    let suitability_tree = min(total / max(max_w * 0.35, 1e-6), 1.0);
    // Correlated wet/gap patches coexist with per-species clumps: not a uniform lawn.
    let community = value_noise(p / 7.0, 571u);
    var prob = info.target_density * layer_mask * suitability_tree * cell_area
        * (0.65 + 0.7 * value_noise(p / 19.0, 811u));
    // The grid is horizontal, while steep forest grows per unit hillside area.
    // Compensate on forestable mountain slopes, bounded to twice the density;
    // actual cliff root support above still rejects unsupported/vertical sites.
    if layer == LAYER_TREE {
        let hillside = mix(1.0, 1.0 / max(ground_normal.z, 0.5), smoothstep(0.5235988, 0.8726646, slope));
        prob *= hillside;
    }
    if layer != LAYER_TREE {
        // 林下 / 地被：manifest 密度就是「成片區內」的株 / m²，各物種的片區相加，層密度只是上限。
        let patch_density = 0.75 + 1.1 * community * (0.65 + 0.35 * aux.x);
        prob = min(total * patch_density, info.target_density) * layer_mask * cell_area;
    }
    if bank_group > 0u { prob = 1.0; }
    let h2 = hash_u32(h ^ 0x51ed27u);
    if hash_f(h2) >= prob {
        return site;
    }
    // 依權重抽物種。
    var pick = hash_f(h2 ^ 0xabcdefu) * total;
    var chosen = info.first_species;
    for (var s = 0u; s < info.species_count; s++) {
        let sp = species[info.first_species + s];
        let suit = suitability(sp, layer, aux.x, canopy, slope, elev, trail_d, site_v, bank_group, grass);
        let clump = smoothstep(0.25, 0.75, value_noise(p / sp.clump_scale, sp.asset * 131u + 17u));
        let w = sp.weight * suit * (clump_floor + (1.0 - clump_floor) * clump);
        chosen = info.first_species + s;
        if pick < w {
            break;
        }
        pick -= w;
    }
    let sp = species[chosen];
    let h3 = hash_u32(h2 ^ 0x1234567u);
    var scale = mix(sp.scale_min, sp.scale_max, hash_f(h3));
    var stone_normal=ground_normal;
    if bank_group==1u || bank_group==2u {
        scale=near_stone_scale(hash_f(h3),stone_sorting,bank_group==2u,sp.height);
        // Fit the scaled rigid footprint to the same C1 bed as the renderer.
        // Test residual curvature relative to its tangent plane, not raw slope.
        let delta=0.2;
        let gradient=vec2<f32>(ground_height(p+vec2<f32>(delta,0.0))-ground_height(p-vec2<f32>(delta,0.0)),
            ground_height(p+vec2<f32>(0.0,delta))-ground_height(p-vec2<f32>(0.0,delta)))/(2.0*delta);
        if length(gradient)>1.0 { return site; }
        stone_normal=normalize(vec3<f32>(-gradient,1.0));
        let radius=select(1.92,1.75,bank_group==2u)*scale;
        var lo=0.0; var hi=0.0;
        for(var k=0u;k<8u;k++) {
            let angle=f32(k)*0.785398163;
            let offset=vec2<f32>(cos(angle),sin(angle))*radius;
            let residual=ground_height(p+offset)-height-dot(gradient,offset);
            lo=min(lo,residual); hi=max(hi,residual);
        }
        if hi-lo>0.12+0.12*scale { return site; }
        supported_height=height+lo;
    }
    // A permanent low-stature trail margin, not a camera-proximity fade.
    if layer == LAYER_UNDERSTORY && sp.mid_layer < -0.5 {
        let margin_scale = min(scale, mix(1.05,1.4,hash_f(h3 ^ 0x391u))/max(sp.height,0.1));
        scale = mix(margin_scale,scale,smoothstep(3.0,8.0,trail_d));
    }
    // 林緣的樹較年輕、較矮：高度由林內往空地漸降（靜態的逐棵尺寸，不隨相機變）。
    if layer == LAYER_TREE {
        scale *= mix(0.62, 1.0, smoothstep(0.15, 0.9, edge_cover * (1.0 - grass) + (hash_f(h3 ^ 0x2222u) - 0.5) * 0.3));
    }
    site.ok = true;
    site.p = p;
    site.height = supported_height;
    site.elev = elev;
    site.uv = uv;
    site.species = chosen;
    site.h3 = h3;
    site.scale = scale;
    site.ground_normal = ground_normal;
    // Only clearings inside the forest belt: above the treeline every shrub
    // is "open" and drawing them all to the stream edge costs ~5 ms (T45).
    site.open = layer == LAYER_UNDERSTORY && canopy < 0.15 && open_core > 0.3
        && zone_trees > 0.5;
    if bank_group > 0u {
        let xy=ground_normal.xy/max(ground_normal.z,0.001);
        let limit=select(0.14,0.21256,bank_group==3u);
        site.ground_normal=normalize(vec3<f32>(xy*min(1.0,limit/max(length(xy),0.001)),1.0));
    }
    if bank_group==1u || bank_group==2u { site.ground_normal=stone_normal; }
    return site;
}

// Runtime-only attachment categories. Authored density remains zero.
const HOST_ROOT: u32 = 1u << 27u;
const HOST_LIANA: u32 = 1u << 28u;
struct Attachments { root: u32, liana: u32, fern: u32 };

fn attachment_species(kind: u32, site: Site, seed: u32) -> u32 {
    let info = params.layers[LAYER_UNDERSTORY];
    let moisture = textureSampleLevel(aux_tex, lin, site.uv, 0.0).x;
    var count = 0u;
    for (var i = 0u; i < info.species_count; i++) {
        let sp = species[info.first_species+i];
        // Without a host axis only the short climbing liana is dependable.
        if sp.floor_detail == kind && (kind != 5u || sp.height < 3.0)
            && moisture >= sp.moist_lo && moisture <= sp.moist_hi
            && hash_f(seed ^ 0x19u) < band(site.elev,sp.elev_lo,sp.elev_hi,sp.elev_fade) { count++; }
    }
    if count == 0u { return INVALID; }
    var want = min(u32(hash_f(seed)*f32(count)),count-1u);
    for (var i = 0u; i < info.species_count; i++) {
        let sp = species[info.first_species+i];
        if sp.floor_detail == kind && (kind != 5u || sp.height < 3.0)
            && moisture >= sp.moist_lo && moisture <= sp.moist_hi
            && hash_f(seed ^ 0x19u) < band(site.elev,sp.elev_lo,sp.elev_hi,sp.elev_fade) {
            if want == 0u { return info.first_species+i; }
            want--;
        }
    }
    return INVALID;
}

fn host_attachments(site: Site) -> Attachments {
    var a = Attachments(INVALID,INVALID,INVALID);
    let tree = species[site.species];
    let h = tree.height*site.scale;
    if tree.leaf_tint < 0.99 || h < 9.0 { return a; }
    let seed = hash_u32(site.h3 ^ 0xe919u);
    let belt = band(site.elev,1500.0,2400.0,300.0);
    if hash_f(seed ^ 0x77u) < mix(0.30,0.72,belt) {
        a.fern = attachment_species(4u,site,seed);
    }
    let radius = clamp(h*0.011,0.08,0.40);
    if radius >= 0.18 && radius <= 0.30 && hash_f(seed ^ 0x81u) < mix(0.30,0.14,belt) {
        a.liana = attachment_species(5u,site,hash_u32(seed ^ 0x33u));
    }
    if radius < 0.14 || site.ground_normal.z < 0.978 || hash_f(seed ^ 0x91u) > 0.55 { return a; }
    let root = attachment_species(6u,site,hash_u32(seed ^ 0x41u));
    if root == INVALID { return a; }
    let r = species[root].height*2.6; // conservative authored root radius
    if trail_distance(site.p,params.trail,trail_distance_tex,lin) < r+1.1 { return a; }
    // Reject cut banks / curved ground: the rigid plate must fit its local plane.
    let slope = -site.ground_normal.xy/site.ground_normal.z;
    for (var i=0u; i<8u; i++) {
        let angle=f32(i)*0.785398163;
        let offset=vec2<f32>(cos(angle),sin(angle))*r;
        let actual=textureSampleLevel(height_tex,lin,tex_uv(site.p+offset),0.0).r;
        if abs(actual-site.height-dot(slope,offset))>0.09 { return a; }
    }
    a.root=root;
    return a;
}

fn emit_attachment(base:u32, capacity:u32, chosen:u32, p:vec3<f32>, scale:f32, yaw:f32, n:vec3<f32>, seed:u32, bands:u32) {
    if chosen==INVALID { return; }
    let slot=atomicAdd(&tile_count,1u);
    if slot>=capacity { return; }
    var inst:VegInstance;
    inst.px=p.x; inst.py=p.y; inst.pz=p.z;
    inst.scale=scale; inst.yaw=yaw; inst.asset=species[chosen].asset;
    inst.tint=128u | (128u<<8u) | (128u<<16u);
    inst.rank=hash_f(seed ^ 0xf00du)*0.3;
    inst.terrain_normal=pack2x16snorm(encode_normal(n));
    visibility[base+slot]=bands;
    instances[base+slot]=inst;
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

    let origin = vec2<f32>(f32(req.tile_x), f32(req.tile_y)) * params.tile_size;
    let n_cells = info.cells * info.cells;
    let tx = bitcast<u32>(req.tile_x);
    let ty = bitcast<u32>(req.tile_y);
    for (var c = lid; c < n_cells; c += 256u) {
        let site = eval_site(req.layer, tx, ty, origin, c);
        if !site.ok {
            continue;
        }
        let sp = species[site.species];
        let slot = atomicAdd(&tile_count, 1u);
        if slot >= info.capacity {
            continue;
        }
        let p = site.p;
        let h3 = site.h3;
        let scale = site.scale;
        // 色調：林相色塊（成片）× 幾十公尺的小群 × 每棵樹的亮度 / 色相；少數新葉樹特別黃亮。
        var tint = vec3<f32>(1.0);
        let hue = hash_f(h3 ^ 0x77u);
        let bright = hash_f(h3 ^ 0x99u);
        if req.layer == LAYER_TREE {
            let c = textureSampleLevel(character_tex, lin, site.uv, 0.0).r;
            let grove = value_noise(p / 38.0, 7919u);
            let stand = clamp(c + (grove - 0.5) * 0.5 + (hue - 0.5) * 0.9 - 0.08, 0.0, 1.0);
            // 針葉樹沒有闊葉新葉的黃綠色塊與黃亮新葉樹，整棵偏冷、偏暗（墨綠）；
            // 再乘上該帶的樹冠葉色（低地黃綠 → 冷杉最暗），與地形 / proxy 的遠景樹冠同一張表。
            let conifer = f32(sp.leaf_tint < 0.99);
            tint = mix(stand_tint(stand), vec3<f32>(0.90, 0.94, 0.98), conifer * 0.75) * (0.70 + 0.55 * bright);
            if hash_f(h3 ^ 0x4242u) < (0.03 + 0.07 * c) * (1.0 - conifer) {
                tint = vec3<f32>(1.26, 1.24, 0.74) * (0.9 + 0.2 * bright);
            }
            tint *= zone_canopy(site.elev) / ZONE_CANOPY_1 * select(vec3<f32>(1.0), CONIFER_RGB * unpack_leaf_hue(sp.leaf_hue), conifer > 0.5);
            // T20 坡向／溝谷／成塊色：與地形外圈樹冠、proxy 同一個 canopy_mood（~22 m 法線、~128 m 溝谷）。
            let d8 = 8.0 / params.texels;
            let bx = textureSampleLevel(height_tex,lin,site.uv+vec2<f32>(d8,0.0),3.5).r - textureSampleLevel(height_tex,lin,site.uv-vec2<f32>(d8,0.0),3.5).r;
            let by = textureSampleLevel(height_tex,lin,site.uv+vec2<f32>(0.0,d8),3.5).r - textureSampleLevel(height_tex,lin,site.uv-vec2<f32>(0.0,d8),3.5).r;
            let broad_n = normalize(vec3<f32>(-bx, -by, 16.0 * params.m_per_texel));
            let hollow = clamp((textureSampleLevel(height_tex,lin,site.uv,6.0).r - textureSampleLevel(height_tex,lin,site.uv,0.0).r) / 25.0, 0.0, 1.0);
            tint *= canopy_mood(p, broad_n, hollow);
        } else {
            // 林下是深綠為主：整體壓暗、去黃，幾公尺的片區之間有深淺，少數新葉較亮。
            let patch_v = value_noise(p / 6.0, 911u);
            let b = (0.62 + 0.22 * patch_v + 0.16 * bright) * select(1.0, 1.25, hash_f(h3 ^ 0x4242u) < 0.06);
            tint = mix(vec3<f32>(1.0),vec3<f32>(1.18,1.13,0.78),1.0-smoothstep(900.0,1400.0,site.elev)) * vec3<f32>(b * (0.72 + 0.12 * (hue - 0.5)), b * 0.94, b * (0.88 - 0.12 * (hue - 0.5)));
        }
        // T52: silvergrass (grass-slope dominant) is a sun plant with tan plumes;
        // the forest-floor darkening above (red x0.72) turned them blue-grey.
        if req.layer != LAYER_TREE && sp.grassland > 1.5 {
            let g = 0.82 + 0.18 * bright;
            tint = vec3<f32>(g * (1.0 + 0.08 * (hue - 0.5)), g, g * (0.96 - 0.08 * (hue - 0.5)));
        }
        if sp.floor_detail == 1u { tint = vec3<f32>(0.94,0.90,0.83); }
        if sp.floor_detail == 2u { tint = vec3<f32>(0.9,0.9,0.86); }
        if sp.bank_class==1u || sp.bank_class==2u {
            let shade=mix(0.62,0.92,hash_f(h3 ^ 0x7251u));
            tint=shade*mix(vec3<f32>(0.92,0.95,1.0),vec3<f32>(1.0,0.93,0.82),hash_f(h3 ^ 0x4189u));
        }
        let detail = select(0u, sp.floor_detail, sp.floor_detail == 1u || sp.floor_detail == 2u);
        let t8 = vec3<u32>(clamp(tint * 128.0, vec3<f32>(0.0), vec3<f32>(255.0)));
        var inst: VegInstance;
        inst.px = p.x;
        inst.py = p.y;
        // 石頭有三成埋在土裡，不是擺在地上的球。
        inst.pz = site.height - info.sink * scale - select(0.0, 0.3 * sp.height * scale, sp.floor_detail == 2u);
        if sp.bank_class > 0u {
            inst.pz=site.height-select(0.01,mix(0.05,0.15,hash_f(h3)),sp.bank_class==2u);
            if sp.bank_class==1u || sp.bank_class==2u {inst.pz=site.height-(0.10+0.06*hash_f(h3))*scale;}
        }
        inst.scale = scale;
        inst.yaw = hash_f(h3 ^ 0x5555u) * 6.2831853;
        inst.asset = sp.asset;
        inst.tint = t8.x | (t8.y << 8u) | (t8.z << 16u) | (detail << 24u);
        if sp.bank_class==1u || sp.bank_class==2u { inst.tint |= RIPARIAN_STONE; }
        if site.open && sp.bank_class == 0u && sp.height * scale >= 1.5 { inst.tint |= OPEN_SITE; }
        inst.rank = hash_f(h3 ^ 0xf00du);
        inst.terrain_normal = pack2x16snorm(encode_normal(site.ground_normal));
        let bands = ground_bands(p);
        visibility[base+slot] = bands;
        if req.layer == LAYER_TREE {
            let attached = host_attachments(site);
            if attached.root != INVALID { inst.tint |= HOST_ROOT; }
            if attached.liana != INVALID { inst.tint |= HOST_LIANA; }
        }
        instances[base + slot] = inst;
        // A sparse second host class: mountain bird-nest fern on moist moss rocks.
        if req.layer == LAYER_GROUND && sp.floor_detail == 2u && sp.bank_class == 0u && c % 8u == 0u {
            let ep=attachment_species(4u,site,hash_u32(h3 ^ 0x331u));
            let top=vec3<f32>(p,inst.pz)+site.ground_normal*(sp.height*scale)-vec3<f32>(0.0,0.0,0.045);
            emit_attachment(base,info.capacity,ep,top,1.0,inst.yaw,vec3<f32>(0.0,0.0,1.0),h3,bands);
        }
    }

    // The same host evaluation is used by tree flags and all companion placements.
    // Capacity reserves cover every cell plus three companions per tree candidate.
    if req.layer == LAYER_UNDERSTORY {
        let tinfo=params.layers[LAYER_TREE];
        for(var c=lid;c<tinfo.cells*tinfo.cells;c+=256u){
            let site=eval_site(LAYER_TREE,tx,ty,origin,c);
            if !site.ok {continue;}
            let attached=host_attachments(site);
            if attached.root==INVALID && attached.liana==INVALID && attached.fern==INVALID {continue;}
            let bands=ground_bands(site.p);
            let seed=hash_u32(site.h3 ^ 0xe919u);
            let tree=species[site.species];
            let yaw=hash_f(site.h3 ^ 0x5555u)*6.2831853;
            emit_attachment(base,info.capacity,attached.root,vec3<f32>(site.p,site.height-0.035),1.0,yaw,site.ground_normal,seed,bands);
            if attached.liana!=INVALID {
                let d=1.5;
                let gx=trail_distance(site.p+vec2<f32>(d,0.0),params.trail,trail_distance_tex,lin)-trail_distance(site.p-vec2<f32>(d,0.0),params.trail,trail_distance_tex,lin);
                let gy=trail_distance(site.p+vec2<f32>(0.0,d),params.trail,trail_distance_tex,lin)-trail_distance(site.p-vec2<f32>(0.0,d),params.trail,trail_distance_tex,lin);
                let radius=tree.height*site.scale*0.011;
                let native_radius=0.17+0.0175*species[attached.liana].height;
                emit_attachment(base,info.capacity,attached.liana,vec3<f32>(site.p,site.height-0.03),clamp(radius/native_radius,0.85,1.1),atan2(gy,gx),vec3<f32>(0.0,0.0,1.0),seed,bands);
            }
            let angle=hash_f(seed ^ 0x55u)*6.2831853;
            let dir=vec2<f32>(cos(angle),sin(angle));
            let radius=clamp(tree.height*site.scale*0.011,0.08,0.4);
            let up=mix(0.9,2.6,hash_f(seed ^ 0x1111u));
            emit_attachment(base,info.capacity,attached.fern,vec3<f32>(site.p+dir*max(radius-0.045,0.03),site.height-tinfo.sink*site.scale+up),mix(1.0,1.05,hash_f(seed ^ 0x2222u)),angle,normalize(vec3<f32>(dir*0.2,1.0)),seed,bands);
        }
    }
}
