# ADR 0015: M8 Far-Field Canopy Voxel Global Illumination

- **Status**: Accepted
- **Date**: 2026-12-11
- **Pillar**: Pillar 4 — Hybrid GI without hardware ray tracing (reusing Pillar 2 voxel data)

## Context

`forust`'s Pillar 4 specifies a two-tier hybrid global illumination architecture without hardware ray tracing:
- **Near-field**: half-resolution screen-space visibility-bitmask ambient occlusion, single-bounce SSIL, and screen-space contact shadows (`gi.rs` / `gi.wgsl`).
- **Far-field**: world-space light propagation reusing Pillar 2's `.fvox` tree-crown voxel representations so geometry and lighting share the same underlying data structures.

Prior to M8, only the near-field screen-space tier existed. `gi.wgsl::fs_resolve` illuminated every pixel using open-meadow spherical-harmonics `sky_irradiance(n)` scaled only by per-asset local `crown_ao`. As a consequence:
1. Understory ferns, bamboo, tree trunks, and forest-floor litter had no knowledge of whether a closed 25 m multi-tree broadleaf canopy or an open ridge clearing stood above them.
2. Crown undersides at 10–16 m received excessive raw open-sky SH irradiance from neighboring gaps, leaving canopy undersides ~2.1× brighter than the understory (versus ~1.3× in Taiwan broadleaf trail reference photography) while shaded lower conifer/broadleaf interiors lacked warm green transmitted foliage bounce.

## Decision

Implement **M8 Far-Field Canopy Voxel GI** inside `Gi` (`crates/forest-render/src/gi.rs`, `crates/forest-render/src/shaders/gi_canopy.wgsl`, and `crates/forest-render/src/shaders/gi.wgsl`):

1. **Shared Pillar-2 Data Structures (`CanopyGiSources`)**:
   - `Gi` directly binds `VegetationFeature`'s persistent GPU `instances` buffer (`Layer::Tree` slots covering the entire terrain), `assets` buffer, `voxel_info` buffer (`VoxelInfo`), the `.fvox` 3D texture array (`Rgba8Unorm`: linear leaf albedo + single-cell optical blocking fraction), and `terrain.height_view`. No duplicate tree or crown geometry is allocated.

2. **Terrain-Relative World-Space 3D Canopy Volume (`128 × 128 × 32` `Rgba16Float`, 4 MiB)**:
   - Covers `512 m × 512 m` horizontally (`4.0 m` cells) snapped to a world-locked `16.0 m` grid around the camera to prevent temporal swimming.
   - Anchored vertically to mip-filtered terrain height at each `(ix, iy)` column (`z_rel = world.z - ground_z ∈ [-3.0 m, +45.0 m]`, `1.5 m` vertical slices) so the 48 m vertical window follows steep Taiwan mountain relief (`900 m` vertical drop) without clipping into hillsides.
   - Stores `(E_canopy.rgb, T_sky)`:
     - `E_canopy.rgb`: propagated diffuse multi-bounce foliage irradiance (unexposed lux), combining yellow-green solar leaf transmission (`albedo * vec3(1.15, 1.38, 0.45)`) and isotropic inter-crown scattered sky/sun light.
     - `T_sky`: multi-cone upper-hemisphere sky transmittance (`0..1`) integrated top-down through the 3D canopy density field.

3. **Two-Stage Compute Update (`canopy_inject` + `canopy_propagate`)**:
   - Each `8 × 8` workgroup spans an exact `32 m × 32 m` tile footprint. The 64 threads cooperatively filter the `3 × 3` surrounding terrain tiles' tree slots into workgroup shared memory, then sample overlapping `.fvox` 3D volumes into `canopy_density_vol`.
   - `canopy_propagate` marches each `(ix, iy)` column top-down (`iz = 31 -> 0`), integrating 5-tap conical sky transmittance, 4-step sunward optical depth through `canopy_density_vol`, downward foliage transmission/scattering, and forest-floor upward bounce into `canopy_gi_vol`.
   - Because scattered trees are world-stationary and the volume is snapped to `16 m`, the volume is rebuilt only when the snapped grid origin, sun direction, or vegetation density changes (zero per-frame dispatch cost under stationary or rotating cameras).

4. **Screen-Space + Far-Field Voxel GI Composition (`gi.wgsl::fs_resolve`)**:
   - Within the volume radius (smoothly fading to neutral `(0, 1)` at `190..245 m`), `fs_resolve` trilinearly samples `canopy_gi_vol` at `(world.xy, world.z - ground_z)` biased slightly along surface normal `n`.
   - Modulates open-sky SH irradiance by `T_sky` (with stronger sky-dome coupling on upward/interior surfaces so exposed upper crown tops remain bright while deep crown undersides and forest floor are shaded by surrounding crowns) and adds `E_canopy` to the screen-space SSIL term `e_ind`.
   - Simultaneously optimizes `gi:prep` (`16×16` workgroups) and `gi:trace` (camera-relative `view_ray` + polynomial `fast_acos`), reducing total `gi:*` GPU time below baseline.

## Alternatives Considered

- **Cartesian (non-terrain-relative) 3D clipmap**: Requires either >=256 Z slices or multiple nested 3D cascades to avoid clipping on 45°–60° mountain slopes, multiplying VRAM and propagation cost 4–8×.
- ** Analytical 2D canopy density map**: Cannot distinguish crown tops (`z_rel = 22 m`, `T_sky ≈ 1.0`), mid-crown undersides (`z_rel = 11 m`, `T_sky ≈ 0.45`), and understory ferns (`z_rel = 1 m`, `T_sky ≈ 0.30` + peak downward transmitted green bounce), nor capture tilted low-sun light shafts entering forest edges.

## Consequences

- Closes Architectural Pillar 4 (M8): near-field screen-space GI and far-field Pillar-2 `.fvox` light propagation work together without hardware ray tracing.
- Open ridges, Miscanthus grasslands, alpine scree, and rivers automatically see `T_sky = 1.0, E_canopy = 0`, while closed forest interiors gain physically propagated canopy sky occlusion and green multi-bounce foliage ambient.
