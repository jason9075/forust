// ---- 植被共用型別（與 src/vegetation/gpu_types.rs 逐欄位對齊）。----

const INVALID: u32 = 0xffffffffu;
// Persistent per-slot state: a visibility flag and three snorm8 ground bands.
const INSTANCE_VISIBLE: u32 = 1u << 31u;
const GROUND_BAND_MASK: u32 = 0x00ffffffu;
const MAX_VEG_LODS: u32 = 8u;
const DRAW_KINDS: u32 = 6u;
const LAYER_TREE: u32 = 0u;
const LAYER_UNDERSTORY: u32 = 1u;
const LAYER_GROUND: u32 = 2u;

struct DrawArgs {
    index_count: u32,
    instance_count: u32,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
};

// 合併頂點：資產座標（Z-up、公尺）。
struct VegVertex {
    px: f32,
    py: f32,
    pz: f32,
    normal: u32,
    tangent: u32,
    u: f32,
    v: f32,
    misc: u32,    // 0..12 材質、12 切線負號、16..23 徑向風權重、24..31 高度風權重
};

struct VegInstance {
    px: f32,
    py: f32,
    pz: f32,
    scale: f32,
    yaw: f32,
    asset: u32,   // INVALID = 空 slot
    tint: u32,    // rgb8 色調（128 = 1.0）；高8位：地被category；喬木bit27/28為根盤／藤宿主
    rank: f32,    // 0..1 隨機，距離淡出稀疏化用
    terrain_normal: u32, // octahedral snorm16x2
};

struct VegMaterial {
    base_color: vec4<f32>,
    base_tex: u32,
    normal_tex: u32,
    orm_tex: u32,
    flags: u32,
    alpha_cutoff: f32,
    roughness: f32,
    subsurface: f32,
    optics: u32,
};

struct VegAsset {
    sphere: vec4<f32>,         // 資產座標包圍球
    lod_error_a: vec4<f32>,    // LOD 0..3 誤差（公尺）
    lod_error_b: vec4<f32>,    // LOD 4..7
    lod_count: u32,
    layer: u32,
    bucket_base: u32,
    flags: u32,
    height: f32,
    crown_radius: f32,
    voxel_bucket: u32,
    terrain_kind: f32, // 0 upright, 1 terrain-aligned plant, 2 rigid detail, 3 wide root plate
    crown_center: f32, // T47 crown centre / height (0 = default 0.55)
    clod_first: u32,
    clod_count: u32,
    clod_bound_radius: f32,
};

struct ClodCluster {
    parent_sphere: vec4<f32>,
    refined_sphere: vec4<f32>,
    cull_sphere: vec4<f32>,
    normal_cone: vec4<f32>,
    parent_error: f32,
    own_error: f32,
    first_vertex: u32,
    tri_offset_count: u32,
};

struct ClodWorkChunk {
    instance_id: u32,
    cluster_start: u32,
    cluster_end: u32,
    xfade_mode: u32,
};
// T47: crown ellipsoid direction shared by leaf and voxel crown lighting.
// Centre at the leaf-mass height, vertical semi-axis the crown half-depth.
fn crown_ellipsoid_dir(a: VegAsset, local: vec3<f32>) -> vec3<f32> {
    let c = select(a.crown_center, 0.55, a.crown_center <= 0.0);
    let h = max(a.height, 0.05);
    let half_depth = max((1.0 - c) * h, 0.1 * h);
    let rad = max(a.crown_radius, 0.05);
    let rel = local - vec3<f32>(0.0, 0.0, c * h);
    return vec3<f32>(rel.xy / (rad * rad), rel.z / (half_depth * half_depth));
}

struct Bucket {
    opaque_first: u32,
    opaque_count: u32,
    masked_first: u32,
    masked_count: u32,
    first_part:u32,
    part_count:u32,
    draw_kind:u32,
    _pad:u32,
};

struct PartDraw {
    first_index:u32,
    index_count:u32,
    inner_first:u32,
    inner_count:u32,
    masked:u32,
};
struct DrawInfo { visible_first:u32, inner_first:u32, inner_count:u32, bucket:u32 };
struct InnerTransform { transform:mat4x4<f32>, normal:array<vec4<f32>,3> };

// 每個剔除 pass 的參數。
struct CullView {
    view_proj: mat4x4<f32>,
    planes: array<vec4<f32>, 6>,
    camera: vec4<f32>,         // xyz 主相機位置（LOD / 淡出一律以主相機計），w = proj 係數 H/(2tan(fov/2))
    lod: vec4<f32>,            // x 誤差預算（px），y 最低 LOD 偏移，z 林下淡出起點，w 林下淡出終點
    fade: vec4<f32>,           // x 地被淡出起點，y 終點，z 樹最遠距離，w 未用
    pass_index: u32,           // 0 主 phase1、1 主 phase2、2..5 cascade
    mode: u32,                 // 0 shadow、1 phase1、2 phase2、3 phase2 但不做 Hi-Z
    layer_mask: u32,           // bit = 該層參與
    instance_count: u32,       // slot 總數
    hiz_size: vec2<f32>,       // Hi-Z mip0 尺寸
    hiz_mips: u32,
    bucket_count: u32,
    command_capacity:u32,
    voxel_origin:f32,
    voxel_step:f32,
    shadow_understory_distance:f32,
    work:vec4<u32>, // count, regional tree slots, global understory base, tree slots/tile (0=identity)
    region:vec4<u32>, // min tile x/y, width, full terrain tile width
    geometry_fade:vec2<f32>, // geometry/voxel transition start/end; density aligned to 16 bytes
    relief:vec2<f32>, // packed height scale in metres and bandwidth limit
    density:vec4<f32>, // retained fractions: tree, understory, groundcover; w = open-site understorey reach (m)
    understory_voxel:vec4<f32>, // T53: x pixel-threshold scale for plants with a volume, y farthest volume (m)
};

fn decode_oct(e: u32) -> vec3<f32> {
    let x = f32(bitcast<i32>(e << 16u) >> 16u) / 32767.0;
    let y = f32(bitcast<i32>(e) >> 16u) / 32767.0;
    var n = vec3<f32>(x, y, 1.0 - abs(x) - abs(y));
    let t = max(-n.z, 0.0);
    n.x += select(t, -t, n.x >= 0.0);
    n.y += select(t, -t, n.y >= 0.0);
    return normalize(n);
}

fn lod_error(a: VegAsset, l: u32) -> f32 {
    if l < 4u {
        return a.lod_error_a[l];
    }
    return a.lod_error_b[l - 4u];
}

fn rotate_z(p: vec3<f32>, yaw: f32) -> vec3<f32> {
    let c = cos(yaw);
    let s = sin(yaw);
    return vec3<f32>(c * p.x - s * p.y, s * p.x + c * p.y, p.z);
}

fn instance_pos(i: VegInstance) -> vec3<f32> {
    return vec3<f32>(i.px, i.py, i.pz);
}

fn hash_u32(x_in: u32) -> u32 {
    var x = x_in;
    x ^= x >> 16u;
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}

fn hash_f(x: u32) -> f32 {
    return f32(hash_u32(x) >> 8u) * (1.0 / 16777216.0);
}

// Shortest rotation from Z-up to the sampled terrain normal (Rodrigues).
// Shared by geometry, previous pose, shadows and culling bounds.
fn terrain_orient(p: vec3<f32>, inst: VegInstance, a: VegAsset) -> vec3<f32> {
    if a.terrain_kind < 0.5 { return p; }
    let n = decode_oct(inst.terrain_normal);
    let v = vec3<f32>(-n.y, n.x, 0.0);
    return p + cross(v,p) + cross(v,cross(v,p)) / max(1.0+n.z, 0.01);
}

// Visibility changes coverage, never the plant's world-space dimensions.
// Understorey rooted in an open clearing (veg_scatter): few, fully exposed.
const OPEN_SITE: u32 = 1u << 30u;
// `open_reach` = metres to which the understorey stream is always resident.
// T53: understorey plants with a volume (`voxel_bucket`) keep their instance
// down to `voxel.x` times the mesh thresholds and to `voxel.y` metres; the mesh
// share (`understory_mesh_share`) hands over to the volume where the mesh alone
// used to fade out.
fn vegetation_coverage(a:VegAsset,inst:VegInstance,camera:vec3<f32>,projection:f32,fade:vec4<f32>,open_reach:f32,voxel:vec2<f32>)->f32 {
    if a.layer==LAYER_TREE { return 1.0; }
    if a.voxel_bucket==INVALID { return mesh_coverage(a,inst,camera,projection,fade,open_reach,1.0); }
    let start=voxel.y*(0.8+0.15*inst.rank);
    let reach=1.0-smoothstep(start,start+voxel.y*0.05,distance(camera,instance_pos(inst)));
    return min(mesh_coverage(a,inst,camera,projection,fade,open_reach,voxel.x),reach);
}
fn understory_mesh_share(a:VegAsset,inst:VegInstance,camera:vec3<f32>,projection:f32,fade:vec4<f32>,open_reach:f32)->f32 {
    return mesh_coverage(a,inst,camera,projection,fade,open_reach,1.0);
}
fn mesh_coverage(a:VegAsset,inst:VegInstance,camera:vec3<f32>,projection:f32,fade:vec4<f32>,open_reach:f32,scale:f32)->f32 {
    let p=instance_pos(inst);
    if (inst.tint & RIPARIAN_STONE)!=0u {
        // Stagger the coverage ramps over the population, just like the
        // ordinary ground layer. A whole corridor of half-covered opaque
        // depths makes refracted water stipple even after TAA.
        let population=near_stone_coverage(distance(camera,p));
        return smoothstep(inst.rank*0.84,inst.rank*0.84+0.16,population);
    }
    // T47: visible size of a low plant is its silhouette, not just its height.
    // Geometric mean of height and width (width capped at twice the height
    // so sprawling mats do not count as tall). min(height, width) measured a
    // frond-spreading fern by its height alone, so removing a fake 14 cm stub
    // made ferns fade in 14% closer although they looked no smaller.
    // Mirrored by `visibility_extent` in vegetation/feature.rs (stream radius).
    let low=sqrt(max(a.height,0.05)*max(min(a.crown_radius*2.0,a.height*2.0),0.05));
    let extent=max(select(low,max(a.height,a.crown_radius*2.0),a.terrain_kind>2.5),0.05)*inst.scale;
    let pixels=extent*projection/max(distance(camera,p),0.1);
    let limits=mix(fade.zw,fade.xy,smoothstep(1.0,3.0,a.height))*scale;
    let population=smoothstep(limits.x,limits.y,pixels);
    // Narrow per-instance ramp centred where the old 0.35-wide one was: the mean
    // coverage at a given distance is unchanged, but far fewer instances are
    // submitted mostly-discarded (each still costs its full triangle count).
    var far=smoothstep(inst.rank*0.65+0.125,inst.rank*0.65+0.225,population);
    // T45: a clearing's shrubs are its only texture from a distance. Fading
    // them by projected size at 30-80 m made them pop in while the terrain's
    // painted stand-ins (at other positions) faded out. Keep them to the
    // stream edge instead, staggered per plant; the terrain takes over beyond
    // (terrain.wgsl, same band).
    if (inst.tint & OPEN_SITE)!=0u && open_reach>0.0 {
        let start=open_reach*(0.65+0.25*inst.rank);
        far=max(far,1.0-smoothstep(start,start+open_reach*0.05,distance(camera,p)));
    }
    // No camera-proximity fade: a plant the camera stands inside or hovers over
    // must still be drawn (close-up viewing).
    return far;
}

// Within 1.5 m every understorey / ground plant uses its finest geometry; the budget
// opens up to its nominal value by 4 m, so the LOD cross-fade below still hides the
// switch. Trees are exempt: `dist` is measured to their bounding sphere, which the
// camera is already inside (dist = 0.1, finest LOD) long before a leaf is 2 m away.
fn near_lod_budget(a:VegAsset,budget:f32,dist:f32)->f32 {
    if a.layer==LAYER_TREE { return budget; }
    // Root plates (terrain_kind 3) are opaque bark at a trunk's foot: their
    // simplification shows in the silhouette, unlike a foliage clump. The
    // foliage budget took them to the coarsest level 4-8 m away and held it
    // for the remaining 40-100 m. 1/12 of it (8 px in the main view) spreads
    // the levels over the distance the plate is actually drawn.
    let rigid=select(1.0,ROOT_PLATE_BUDGET_SCALE,a.terrain_kind>2.5);
    return budget*rigid*smoothstep(1.5,4.0,dist);
}
const ROOT_PLATE_BUDGET_SCALE: f32 = 1.0/12.0;

// Projected-error budget of an asset's layer. The understorey and ground
// layers once had twice the trees' budget, to trade triangles for density.
// Their whole-plant levels all arrived within 2-12 m of the plant and the
// coarsest level was then held to its fade 10-130 m away, so they now share
// the trees' budget. Mirrored in tools/lod-viewer/lod.js.
const UNDERSTORY_LOD_BUDGET_SCALE: f32 = 1.0;
// Minimum distance ratio between the starts of consecutive whole-plant levels.
const LOD_HOLD_RATIO: f32 = 2.0;
fn layer_lod_budget(a:VegAsset,budget:f32)->f32 {
    return budget*select(UNDERSTORY_LOD_BUDGET_SCALE,1.0,a.layer==LAYER_TREE);
}
fn selected_geometry_lod(a:VegAsset,scale:f32,projection:f32,dist:f32,budget_far:f32)->u32 {
    let budget=near_lod_budget(a,budget_far,dist);
    var selected=0u;
    for(var l=1u;l<a.lod_count;l++) {if lod_error(a,l)*scale*projection/dist<=budget {selected=l;}}
    return selected;
}
fn coarse_lod_coverage(a:VegAsset,lod:u32,scale:f32,projection:f32,dist:f32,budget_far:f32)->f32 {
    if lod==0u {return 1.0;}
    let budget=near_lod_budget(a,budget_far,dist);
    return 1.0-smoothstep(budget*0.90,max(budget,1e-6),lod_error(a,lod)*scale*projection/dist);
}

// The additional leaf-only fine level is confined to the actual crown, not
// its large ground-touching bounding sphere. This preserves ground performance.
// Returns (level, coverage of that level, level it cross-fades from).
fn view_lod(a:VegAsset,inst:VegInstance,camera:vec3<f32>,projection:f32,dist:f32,budget:f32)->vec3<f32>{
    // Whole-plant (v2) assets: canopy trees, and the understorey's saplings,
    // shade trees and bamboo, which carry the same three near levels.
    let tree=a.layer==LAYER_TREE && a.flags>0u;
    if tree || a.flags>=3u {
        // Adjacent copies only: finish each fade before starting the next.
        // A 10% projected-error interval can be centimetres wide near a large
        // tree's bounding sphere. Reserve at least six world metres instead
        // (one and a half for the understorey, whose levels all change within a few
        // metres of the plant).
        var state=vec3<f32>(1.0,smoothstep(1.5,2.5,dist),0.0);
        var end=2.5;
        var width=1.5;
        if tree {
            let local=(camera-instance_pos(inst))/max(inst.scale,0.01);
            let shell=max(distance(local,vec3<f32>(0.0,0.0,a.height*0.65))-max(a.crown_radius,a.height*0.25),0.0);
            let fine=(1.0-smoothstep(6.0,10.0,shell))*smoothstep(a.height*0.25,a.height*0.5,local.z)*(1.0-smoothstep(a.height+4.0,a.height+8.0,local.z));
            state.y=1.0-fine*(1.0-smoothstep(0.1,6.0,dist));
            end=6.0;
            width=6.0;
        }
        // Levels 2..=flags are not drawn by the camera: each would only ever
        // appear inside a fade (two copies of the plant), level 2 has level
        // 1's error, and the first whole-plant level -- the shadow silhouette
        // -- has more triangles than either neighbour. Level 1, the finer of
        // them all, stays until the next whole-plant level fades in. Canopy
        // trees keep the skipped levels' place in the sequence, so their
        // remaining levels arrive at unchanged distances; understorey plants
        // go straight on, or level 1 would be held for twice as long.
        // Opaque stream stones expose their silhouette and waterline, unlike
        // foliage clumps. Keep their projected simplification error within
        // four pixels; the broad forest budget remains unchanged.
        let stone_budget=select(budget,min(budget,4.0),(inst.tint & RIPARIAN_STONE)!=0u);
        let metres=inst.scale*projection/max(stone_budget,1e-6);
        var previous=1.0;
        var last_start=0.0;
        for(var level=2u;level<a.lod_count;level++) {
            if level<=a.flags && !tree { continue; }
            var due=max(end,lod_error(a,level)*metres);
            // Whole-plant errors grow little between levels (coverage is
            // compensated), so every level used to be due within one fade of
            // the last: three fades in a few metres, then the coarsest level
            // held for the rest of the range. Hold each drawn level until the
            // distance has grown by LOD_HOLD_RATIO.
            if level>a.flags+1u { due=max(due,last_start*LOD_HOLD_RATIO); }
            var start=due;
            // The understorey's one direct fade begins where the skipped
            // silhouette level was due and completes no earlier than the
            // incoming level is itself within budget.
            if !tree && level==a.flags+1u { start=max(end,lod_error(a,a.flags)*metres); }
            end=start+max(max(width,start/9.0),due-start);
            if level<=a.flags { continue; }
            if dist>=start { state=vec3<f32>(f32(level),smoothstep(start,end,dist),previous); }
            previous=f32(level);
            last_start=start;
        }
        return state;
    }
    let l=selected_geometry_lod(a,inst.scale,projection,dist,budget);
    if a.flags==0u || l>1u {return vec3<f32>(f32(l),coarse_lod_coverage(a,l,inst.scale,projection,dist,budget),f32(max(l,1u)-1u));}
    return vec3<f32>(1.0,smoothstep(1.5,4.0,dist),0.0);
}

// A canopy tree has one second bucket. Once its volume is fading in (root
// beyond geometry_fade.x) the volume takes it, so a whole-level cross-fade
// still in progress cannot keep its outgoing level: settle the fade at its
// midpoint instead of drawing only the dithered-in level (T60: tall conifers
// vanished between their last whole-level switch and the volume hand-off).
// Main-view cull classify and compact must apply this identically.
fn tree_volume_fading(a:VegAsset,root_distance:f32,geometry_fade_start:f32,relief_free:bool)->bool{
    return a.layer==LAYER_TREE && a.voxel_bucket!=INVALID && relief_free && root_distance>geometry_fade_start;
}
fn settle_lod_fade(state:vec3<f32>)->vec3<f32>{
    if state.y>=1.0 { return state; }
    return select(vec3<f32>(state.z,1.0,state.z),vec3<f32>(state.x,1.0,state.z),state.y>=0.5);
}
