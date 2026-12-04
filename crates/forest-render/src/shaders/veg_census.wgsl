// ---- 物種普查（離線除錯，lod-viewer 分佈地圖）----
// Runs the scatter's own `eval_site` / attachment rules over whole tiles and
// counts plants per species in square bins, so the map shows exactly what the
// streamed scatter places. One workgroup per tile; never part of a frame.
// Not counted: the per-tile slot capacity cut and the runtime density tuning.

struct CensusParams {
    row_offset: u32,
    bins_per_side: u32,
    bin_size: f32,
    bins_per_tile: u32,
};

@group(1) @binding(0) var<storage, read_write> census: array<atomic<u32>>;
@group(1) @binding(1) var<storage, read_write> census_env: array<f32>;
@group(1) @binding(2) var<uniform> census_params: CensusParams;

const CENSUS_ENV: u32 = 6u;

fn census_add(species_index: u32, p: vec2<f32>) {
    if species_index == INVALID { return; }
    let n = census_params.bins_per_side;
    let b = clamp(vec2<u32>(max(p / census_params.bin_size, vec2<f32>(0.0))), vec2<u32>(0u), vec2<u32>(n - 1u));
    atomicAdd(&census[species_index * n * n + b.y * n + b.x], 1u);
}

// Site inputs at a bin centre: ground height (m above the terrain's z = 0),
// equivalent elevation, moisture, grass slope, tree-zone cover, trail distance.
fn census_environment(p: vec2<f32>, index: u32) {
    let n = census_params.bins_per_side;
    let uv = tex_uv(p);
    let aux = textureSampleLevel(aux_tex, lin, uv, 0.0);
    let height = ground_height(p);
    let zone = textureSampleLevel(zone_tex, lin, uv, 0.0).rg;
    let elev = params.zone.x + height + zone.x;
    let trail_d = trail_distance(p, params.trail, trail_distance_tex, lin);
    let grass = zone_grassland(elev, zone.y, zone.x, trail_d, p);
    let water = textureSampleLevel(water_depth_tex, lin, uv, 0.0).r;
    let values = array<f32, 6>(height, elev, aux.x, grass, zone_tree_cover_with(elev, zone.y, grass), select(trail_d, -water, water > 0.0));
    for (var k = 0u; k < CENSUS_ENV; k++) {
        census_env[k * n * n + index] = values[k];
    }
}

@compute @workgroup_size(256)
fn census_tiles(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) lid: u32) {
    let tx = wg.x;
    let ty = wg.y + census_params.row_offset;
    let origin = vec2<f32>(f32(tx), f32(ty)) * params.tile_size;
    let per = census_params.bins_per_tile;
    if lid < per * per {
        let local = vec2<u32>(lid % per, lid / per);
        let bin = vec2<u32>(tx, ty) * per + local;
        let n = census_params.bins_per_side;
        if bin.x < n && bin.y < n {
            census_environment((vec2<f32>(bin) + 0.5) * census_params.bin_size, bin.y * n + bin.x);
        }
    }
    for (var layer = 0u; layer < 3u; layer++) {
        let info = params.layers[layer];
        for (var c = lid; c < info.cells * info.cells; c += 256u) {
            let site = eval_site(layer, tx, ty, origin, c);
            if !site.ok { continue; }
            census_add(site.species, site.p);
            let sp = species[site.species];
            if layer == LAYER_TREE {
                // Root plates, lianas and trunk epiphytes (scatter emits them with the understorey tile).
                let attached = host_attachments(site);
                census_add(attached.root, site.p);
                census_add(attached.liana, site.p);
                census_add(attached.fern, site.p);
            } else if layer == LAYER_GROUND && sp.floor_detail == 2u && sp.bank_class == 0u && c % 8u == 0u {
                census_add(attachment_species(4u, site, hash_u32(site.h3 ^ 0x331u)), site.p);
            }
        }
    }
}
