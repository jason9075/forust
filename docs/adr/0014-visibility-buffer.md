# ADR 0014: M7 Visibility Buffer and Deferred Vegetation Shading

- **Status**: Accepted
- **Date**: 2026-12-11
- **Pillar**: Pillar 3 — Visibility buffer / deferred texturing

## Context

Even after 3D tile-block culling (Step 2) and M4 runtime cluster LOD (ADR 0013), `veg:phase1` remained the single largest GPU pass in dense forest views (`8.24 ms` out of `16.24 ms` at 2560×1440 in `ground`, rasterizing ~6.5M triangles across 3,800+ visible plants).

Because alpha-tested broadleaf sprays, bamboo culms, ferns, and tree crowns overlap heavily in depth (5–10× overdraw before depth visibility settles), traditional forward G-buffer shading executes the entire `veg_draw.wgsl::shade` pipeline on every overdrawn fragment:
- 30 scalar vertex-to-fragment interpolants (`world`, `world_prev`, `normal`, `tangent`, `uv`, `crown`, `sphere`, and flat metadata),
- Dual `wind_pose` evaluations (`frame.exposure.z` and `frame.taa.z`) plus normal/tangent/ellipsoid transforms on every vertex,
- Anisotropic BC7 base color, BC5 normal map, and ORM map `textureSampleGrad` fetches,
- Multi-octave 3D `vnoise3` procedural bark moss, lichen, damp mottling, and spiral climbing vine synthesis,
- Cascaded shadow map comparison, cloud transmittance, L2 spherical harmonics sky subsurface scattering, and GGX specular,
- 3-MRT color writes (`hdr` `Rgba16Float` + `albedo` `Rgba8UnormSrgb` + `normal` `Rgba16Float` = 28 bytes/pixel) on every surviving depth-tested layer.

## Decision

Implement **M7 Visibility Buffer & Deferred Vegetation Shading** for single-sample `veg:phase1`:

1. **64-bit Visibility Buffer (`Rg32Uint`, 8 bytes/pixel)**:
   - Cleared to `(0, 0)` at the start of `veg:phase1` (bypassed entirely when 3D tile culling proves zero tiles lie within maximum geometry reach, preserving the `2.2 µs` fast path in high-altitude `aerial` views).
   - Bit layout of `vis: vec2<u32>`:
     - `vis.x[31]`: `VIS_VALID_BIT` (`1` = vegetation pixel, `0` = background terrain/sky).
     - `vis.x[30]`: `VIS_CLOD_BIT` (`1` = M4 CLOD cluster triangle, `0` = indexed part / whole-tree draw).
     - `vis.x[29]`: `VIS_FRONT_BIT` (hardware `@builtin(front_facing)` captured at rasterization time).
     - `vis.x[28]`: `VIS_MASKED_BIT` (`1` = alpha-tested draw, `0` = opaque draw).
     - When `VIS_CLOD_BIT == 1`: `vis.x[0..28]` stores the global `visible_clusters` slot (`0..524,288`); `vis.y` stores the cluster-local triangle index (`0..124`, passed flat from `vs_vis_clod`).
     - When `VIS_CLOD_BIT == 0`: `vis.x[0..16]` stores `cmd_id = command_base.x + draw` (16 bits, up to 65,535 commands); `vis.x[16..28]` + `vis.y[0..12]` store `iid` (24 bits, up to 16.7M instances); `vis.y[12..32]` stores `@builtin(primitive_index)` (`enable primitive_index;` / `wgpu::Features::PRIMITIVE_INDEX`, 20 bits, up to 1.04M triangles per mesh).

2. **Slim Visibility Rasterization Pass (`vs_vis_*` -> `fs_vis_*`)**:
   - Evaluates only current-frame vertex `world` position (cutting `wind_pose` and normal/tangent/ellipsoid vertex work in half and shrinking interpolants from 30 scalars to 4 scalars for opaque/CLOD and 7 scalars for masked).
   - `fs_vis_opaque` and `fs_vis_clod` evaluate only `temporal_coverage_slim` (zero texture fetches) and output `vec2<u32>`.
   - `fs_vis_masked` evaluates `temporal_coverage_slim` and `base_tex` alpha cutoff (`sample_alpha_cubic` under magnification + TAA edge dither) and outputs `vec2<u32>`.

3. **Single-Pass Deferred Vegetation Shading (`veg_vis_resolve.wgsl`)**:
   - Fullscreen pass writing `OPAQUE_TARGETS` (`LoadOp::Load`), immediately discarding non-vegetation pixels (`(vis.x & VIS_VALID_BIT) == 0`).
   - Fetches the 3 vertex indices of the winning triangle (`vis_commands[cmd_id].first_index + prim * 3` or `clod_triangles`), loads per-instance/inner-transform state once, and poses the 3 vertices.
   - Computes **homogeneous 2D clip-space perspective-correct barycentrics** via the 3×3 adjugate of `[(x0, y0, w0), (x1, y1, w1), (x2, y2, w2)]` — exact even when foreground trunk/log triangles straddle `w <= 0` behind the camera — together with analytic screen-pixel neighbor barycentrics `(λ_x, λ_y)` for `textureSampleGrad` UV derivatives and trunk curvature radius (`fw_world / fw_norm`), eliminating 2×2 quad silhouette derivative artifacts.
   - Calls the unified `shade_core()` function **once per visible vegetation pixel**.

## Alternatives Considered

- **Full G-buffer deferral of all material parameters**: Packing bark procedural vine inputs, subsurface transmission, leaf underside optics, crown ellipsoid vectors, and wet riparian stone inputs into a fat G-buffer would require >=48 bytes/pixel written on every overdrawn layer and still force texture fetches + procedural bark evaluation during overdraw.
- **Compute-shader resolve writing storage textures**: `GBUF_ALBEDO_FORMAT` is `Rgba8UnormSrgb`, which WebGPU/Vulkan does not support as a `STORAGE_BINDING` write format without view-format reinterpretation and linear-to-sRGB manual conversion. A fullscreen render pass writes `OPAQUE_TARGETS` natively with hardware sRGB encoding and color compression.
- **Applying VisBuffer to `veg:phase2` and MSAA**: `veg:phase2` renders only newly disoccluded instances (`0.009 ms` in `ground`), where an extra resolve pass would cost more than direct drawing; `settings.msaa` uses hardware 4× alpha-to-coverage and retains the direct MSAA pipeline.

## Consequences

- Heavy material sampling, procedural bark/moss/vine synthesis, shadow filtering, and 3-MRT writes run at most once per screen pixel in `veg:phase1`, drastically reducing dense-forest pixel shader cost.
- Both Visibility Buffer and direct forward shading share `shade_core()`, verifiable via an automated A/B GPU integration test (`VegetationSettings::vis_buffer`).
