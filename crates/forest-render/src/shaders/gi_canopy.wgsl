// ---- M8 Far-Field Canopy Voxel GI (ADR 0015): Pillar-2 `.fvox` injection & 3D light propagation. ----
// Prepended with `enable wgpu_binding_array;` + FRAME_PRELUDE + VEG_COMMON.

const CANOPY_GI_XY: u32 = 128u;
const CANOPY_GI_Z: u32 = 32u;

struct VoxelInfo {
    minimum: vec4<f32>,
    maximum: vec4<f32>,
};

struct CanopyGiParams {
    origin: vec4<f32>,     // xy world min corner (m), z cell_xy (4.0 m), w cell_z (1.5 m)
    grid_info: vec4<u32>,  // x tiles_per_side, y tree_slot_base, z tree_capacity, w tile_size_m_u32
    world_info: vec4<f32>, // x z_rel_min (-3.0 m), y tree_density (0..1), z inv_extent_xy (1/512), w inv_extent_z (1/48)
};

@group(1) @binding(0) var<storage, read> cgp: CanopyGiParams;
@group(1) @binding(1) var<storage, read> instances: array<VegInstance>;
@group(1) @binding(2) var<storage, read> assets: array<VegAsset>;
@group(1) @binding(3) var<storage, read> voxel_info: array<VoxelInfo>;
@group(1) @binding(4) var volumes: binding_array<texture_3d<f32>, VOXEL_COUNT>;
@group(1) @binding(5) var terrain_height: texture_2d<f32>;
@group(1) @binding(6) var out_density: texture_storage_3d<rgba16float, write>;
@group(1) @binding(7) var density_vol: texture_3d<f32>;
@group(1) @binding(8) var out_gi: texture_storage_3d<rgba16float, write>;

fn canopy_terrain_uv(xy: vec2<f32>) -> vec2<f32> {
    return clamp((xy / frame.world.z + 0.5) / frame.world.w, vec2<f32>(0.0), vec2<f32>(1.0));
}

fn canopy_ground_z(xy: vec2<f32>) -> f32 {
    return textureSampleLevel(terrain_height, linear_clamp, canopy_terrain_uv(xy), 2.0).r;
}

struct WgTree {
    pos_inv_scale: vec4<f32>, // xyz root pos, w 1.0 / scale
    rot_tint_cell: vec4<f32>, // x cos(-yaw), y sin(-yaw), z bitcast<f32>(tint), w world_cell_m
    bmin_vol: vec4<f32>,      // xyz info.minimum.xyz, w f32(vol_idx)
    inv_ext_rmax: vec4<f32>,  // xyz 1.0 / extent, w world_xy_radius
    z_bounds: vec2<f32>,      // x world_z_min, y world_z_max
};

var<workgroup> wg_tree_count: atomic<u32>;
var<workgroup> wg_trees: array<WgTree, 96>;

@compute @workgroup_size(8, 8, 1)
fn canopy_inject(
    @builtin(workgroup_id) wg: vec3<u32>,
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_index) lid: u32,
) {
    if lid == 0u {
        atomicStore(&wg_tree_count, 0u);
    }
    workgroupBarrier();

    let cell_xy = cgp.origin.z;
    let cell_z = cgp.origin.w;
    let tile_size = f32(max(cgp.grid_info.w, 1u));
    let wg_min = cgp.origin.xy + vec2<f32>(wg.xy) * (8.0 * cell_xy);
    let wg_max = wg_min + vec2<f32>(8.0 * cell_xy);
    let tx0 = i32(floor((wg_min.x + 0.5 * cell_xy) / tile_size));
    let ty0 = i32(floor((wg_min.y + 0.5 * cell_xy) / tile_size));
    let tiles_n = i32(cgp.grid_info.x);
    let slot_base = cgp.grid_info.y;
    let tree_cap = cgp.grid_info.z;
    let density = cgp.world_info.y;

    // 64 threads cooperatively filter all trees in the 3x3 surrounding 32 m terrain tiles.
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let tx = tx0 + dx;
            let ty = ty0 + dy;
            if tx < 0 || ty < 0 || tx >= tiles_n || ty >= tiles_n {
                continue;
            }
            let tile_base = slot_base + u32(ty * tiles_n + tx) * tree_cap;
            for (var s = lid; s < tree_cap; s += 64u) {
                let inst = instances[tile_base + s];
                if inst.asset == INVALID || inst.rank >= density || inst.scale <= 0.01 {
                    continue;
                }
                let info = voxel_info[inst.asset];
                if info.minimum.w < 0.0 {
                    continue;
                }
                let max_xy = max(abs(info.minimum.xy), abs(info.maximum.xy));
                let r_xy = length(max_xy) * inst.scale;
                if inst.px + r_xy < wg_min.x || inst.px - r_xy > wg_max.x
                    || inst.py + r_xy < wg_min.y || inst.py - r_xy > wg_max.y
                {
                    continue;
                }
                let dst = atomicAdd(&wg_tree_count, 1u);
                if dst < 96u {
                    let vol_idx = u32(info.minimum.w);
                    let dims = vec3<f32>(textureDimensions(volumes[vol_idx]));
                    let extent = max(info.maximum.xyz - info.minimum.xyz, vec3<f32>(0.05));
                    let cell_vec = (extent / max(dims, vec3<f32>(1.0))) * inst.scale;
                    let cell_m = max(min(min(cell_vec.x, cell_vec.y), cell_vec.z), 0.18);
                    var z_lo_local = info.minimum.z;
                    var z_hi_local = info.maximum.z;
                    let hull_bits = bitcast<u32>(info.maximum.w);
                    if hull_bits != 0u {
                        z_lo_local = mix(info.minimum.z, info.maximum.z, f32(hull_bits & 63u) / 63.0);
                        z_hi_local = mix(info.minimum.z, info.maximum.z, f32((hull_bits >> 12u) & 63u) / 63.0);
                    }
                    var tr: WgTree;
                    tr.pos_inv_scale = vec4<f32>(inst.px, inst.py, inst.pz, 1.0 / inst.scale);
                    tr.rot_tint_cell = vec4<f32>(cos(-inst.yaw), sin(-inst.yaw), bitcast<f32>(inst.tint), cell_m);
                    tr.bmin_vol = vec4<f32>(info.minimum.xyz, info.minimum.w);
                    tr.inv_ext_rmax = vec4<f32>(1.0 / extent, r_xy);
                    tr.z_bounds = vec2<f32>(
                        inst.pz + z_lo_local * inst.scale,
                        inst.pz + z_hi_local * inst.scale,
                    );
                    wg_trees[dst] = tr;
                }
            }
        }
    }
    workgroupBarrier();

    if any(gid.xy >= vec2<u32>(CANOPY_GI_XY)) {
        return;
    }
    let count = min(atomicLoad(&wg_tree_count), 96u);
    if count == 0u {
        for (var iz = 0u; iz < CANOPY_GI_Z; iz++) {
            textureStore(out_density, vec3<i32>(i32(gid.x), i32(gid.y), i32(iz)), vec4<f32>(0.0));
        }
        return;
    }

    let xy = cgp.origin.xy + (vec2<f32>(gid.xy) + 0.5) * cell_xy;
    let ground_z = canopy_ground_z(xy);
    let z_rel_min = cgp.world_info.x;
    let half_diag = cell_xy * 0.72;
    let offsets = array<vec2<f32>, 4>(
        vec2<f32>(-0.95, -0.95),
        vec2<f32>(0.95, -0.95),
        vec2<f32>(-0.95, 0.95),
        vec2<f32>(0.95, 0.95),
    );

    for (var iz = 0u; iz < CANOPY_GI_Z; iz++) {
        let wz = ground_z + z_rel_min + (f32(iz) + 0.5) * cell_z;
        var sigma_sum = 0.0;
        var alb_sigma_sum = vec3<f32>(0.0);

        for (var k = 0u; k < count; k++) {
            let tr = wg_trees[k];
            if wz + 0.5 * cell_z < tr.z_bounds.x || wz - 0.5 * cell_z > tr.z_bounds.y {
                continue;
            }
            let dxy = xy - tr.pos_inv_scale.xy;
            let r_lim = tr.inv_ext_rmax.w + half_diag;
            if dot(dxy, dxy) > r_lim * r_lim {
                continue;
            }
            let vol_idx = u32(tr.bmin_vol.w);
            let c_yaw = tr.rot_tint_cell.x;
            let s_yaw = tr.rot_tint_cell.y;
            let inv_s = tr.pos_inv_scale.w;
            let local_z = (wz - tr.pos_inv_scale.z) * inv_s;
            let uz = (local_z - tr.bmin_vol.z) * tr.inv_ext_rmax.z;
            if uz < 0.0 || uz > 1.0 {
                continue;
            }

            var tap_a = 0.0;
            var tap_col = vec3<f32>(0.0);
            for (var s = 0u; s < 4u; s++) {
                let d = dxy + offsets[s];
                let lx = (d.x * c_yaw - d.y * s_yaw) * inv_s;
                let ly = (d.x * s_yaw + d.y * c_yaw) * inv_s;
                let uvw = vec3<f32>(
                    (lx - tr.bmin_vol.x) * tr.inv_ext_rmax.x,
                    (ly - tr.bmin_vol.y) * tr.inv_ext_rmax.y,
                    uz,
                );
                if all(uvw >= vec3<f32>(0.0)) && all(uvw <= vec3<f32>(1.0)) {
                    let smp = textureSampleLevel(volumes[vol_idx], linear_clamp, uvw, 0.0);
                    tap_a += smp.a;
                    tap_col += smp.rgb * smp.a;
                }
            }
            let mean_a = tap_a * 0.25;
            if mean_a > 0.002 {
                var alb = tap_col / max(tap_a, 1e-4);
                if min(min(alb.r, alb.g), alb.b) > 0.35
                    && max(max(alb.r, alb.g), alb.b) - min(min(alb.r, alb.g), alb.b) < 0.15
                {
                    alb = CANOPY_ALBEDO;
                }
                let tint_bits = bitcast<u32>(tr.rot_tint_cell.z);
                let tint = vec3<f32>(
                    f32(tint_bits & 255u),
                    f32((tint_bits >> 8u) & 255u),
                    f32((tint_bits >> 16u) & 255u),
                ) / 128.0;
                alb *= tint;
                let sigma = -log(1.0 - min(mean_a, 0.85)) / tr.rot_tint_cell.w;
                sigma_sum += sigma;
                alb_sigma_sum += alb * sigma;
            }
        }
        let clamped_sigma = min(sigma_sum, 0.32);
        var out_cell = vec4<f32>(0.0);
        if sigma_sum > 1e-5 {
            let mean_alb = alb_sigma_sum / sigma_sum;
            out_cell = vec4<f32>(mean_alb * clamped_sigma, clamped_sigma);
        }
        textureStore(out_density, vec3<i32>(i32(gid.x), i32(gid.y), i32(iz)), out_cell);
    }
}

@compute @workgroup_size(8, 8, 1)
fn canopy_propagate(@builtin(global_invocation_id) gid: vec3<u32>) {
    if any(gid.xy >= vec2<u32>(CANOPY_GI_XY)) {
        return;
    }
    let ix = i32(gid.x);
    let iy = i32(gid.y);
    let max_xy = i32(CANOPY_GI_XY) - 1;
    let cell_xy = cgp.origin.z;
    let dz = cgp.origin.w;
    let z_rel_min = cgp.world_info.x;
    let inv_ext_xy = cgp.world_info.z;
    let inv_ext_z = cgp.world_info.w;

    let xy = cgp.origin.xy + (vec2<f32>(gid.xy) + 0.5) * cell_xy;
    let ground_z = canopy_ground_z(xy);
    let gx = (canopy_ground_z(xy + vec2<f32>(cell_xy, 0.0)) - canopy_ground_z(xy - vec2<f32>(cell_xy, 0.0))) / (2.0 * cell_xy);
    let gy = (canopy_ground_z(xy + vec2<f32>(0.0, cell_xy)) - canopy_ground_z(xy - vec2<f32>(0.0, cell_xy))) / (2.0 * cell_xy);
    let ground_grad = vec2<f32>(gx, gy);

    let l = sun_direction();
    let sun_dz_rel = l.z - dot(ground_grad, l.xy);
    let e_sun = sun_illuminance() * cloud_transmittance(vec3<f32>(xy, ground_z + 18.0));
    let e_sky_up = sky_irradiance(vec3<f32>(0.0, 0.0, 1.0));
    let base_uv = (vec2<f32>(gid.xy) + 0.5) / f32(CANOPY_GI_XY);

    var t_sky = 1.0;
    var flux_down = vec3<f32>(0.0);

    for (var iz: i32 = i32(CANOPY_GI_Z) - 1; iz >= 0; iz--) {
        let c = textureLoad(density_vol, vec3<i32>(ix, iy, iz), 0);
        let iz_up = min(iz + 1, i32(CANOPY_GI_Z) - 1);
        let up_px = textureLoad(density_vol, vec3<i32>(min(ix + 1, max_xy), iy, iz_up), 0).w;
        let up_nx = textureLoad(density_vol, vec3<i32>(max(ix - 1, 0), iy, iz_up), 0).w;
        let up_py = textureLoad(density_vol, vec3<i32>(ix, min(iy + 1, max_xy), iz_up), 0).w;
        let up_ny = textureLoad(density_vol, vec3<i32>(ix, max(iy - 1, 0), iz_up), 0).w;
        let sigma_cone = c.w * 0.44 + (up_px + up_nx + up_py + up_ny) * 0.14;

        let lat_px = textureLoad(density_vol, vec3<i32>(min(ix + 1, max_xy), iy, iz), 0);
        let lat_nx = textureLoad(density_vol, vec3<i32>(max(ix - 1, 0), iy, iz), 0);
        let lat_py = textureLoad(density_vol, vec3<i32>(ix, min(iy + 1, max_xy), iz), 0);
        let lat_ny = textureLoad(density_vol, vec3<i32>(ix, max(iy - 1, 0), iz), 0);
        let lat_sum = (lat_px + lat_nx + lat_py + lat_ny) * 0.25;

        let eff_sigma = c.w * 0.65 + lat_sum.w * 0.35;
        let eff_rgb = c.rgb * 0.65 + lat_sum.rgb * 0.35;

        if eff_sigma > 0.001 {
            let z_rel = z_rel_min + (f32(iz) + 0.5) * dz;
            var tau_sun = eff_sigma * 1.2;
            let sun_steps = array<f32, 4>(3.5, 8.0, 14.0, 22.0);
            let sun_weights = array<f32, 4>(4.0, 5.0, 6.5, 8.0);
            for (var s = 0u; s < 4u; s++) {
                let d_s = sun_steps[s];
                let suvw = vec3<f32>(
                    base_uv + l.xy * (d_s * inv_ext_xy),
                    (z_rel + sun_dz_rel * d_s - z_rel_min) * inv_ext_z,
                );
                if all(suvw >= vec3<f32>(0.0)) && all(suvw <= vec3<f32>(1.0)) {
                    tau_sun += textureSampleLevel(density_vol, linear_clamp, suvw, 0.0).w * sun_weights[s];
                }
            }
            let t_sun = exp(-tau_sun * 0.85);
            let hit = 1.0 - exp(-eff_sigma * dz);
            let mean_alb = eff_rgb / max(eff_sigma, 1e-4);
            // Subtropical leaf transmission & diffuse bounce spectrum (yellow-green enriched).
            let omega = clamp(mean_alb * 2.15, vec3<f32>(0.035), vec3<f32>(0.32)) * vec3<f32>(1.12, 1.35, 0.46);
            let direct_src = e_sun * max(l.z, 0.14) * t_sun * hit * omega * 0.52;
            let sky_src = e_sky_up * t_sky * hit * omega * 0.45;
            let multi_src = flux_down * hit * omega * 0.65;
            flux_down = flux_down * exp(-eff_sigma * dz * 0.55) + direct_src + sky_src + multi_src;
        } else {
            flux_down *= 0.965;
        }

        let canopy_cover_est = clamp(1.0 - t_sky, 0.0, 1.0);
        let floor_bounce = (e_sun * max(l.z, 0.0) * exp(-2.0 * canopy_cover_est) * 0.10
            + e_sky_up * t_sky * 0.22
            + flux_down * 0.35)
            * vec3<f32>(0.065, 0.082, 0.030)
            * exp(-f32(iz) * 0.45)
            * canopy_cover_est;

        let e_canopy = min(flux_down + floor_bounce, vec3<f32>(40000.0));
        textureStore(
            out_gi,
            vec3<i32>(ix, iy, iz),
            vec4<f32>(e_canopy, clamp(t_sky, 0.14, 1.0)),
        );
        t_sky *= exp(-sigma_cone * dz * 0.76);
    }
}
