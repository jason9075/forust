# forust

![Peak view over forested ridges, rendered by forest-app](docs/images/mountain-view.jpg)

*Peak view (`forest-app --headless --travel 15`), rendered at 2560×1440 and downscaled to 1600×900.*

A Rust vegetation renderer that **only does forests**: large, dense, high-poly forests on natural terrain. The look target is the mountain forests of Taiwan: continuous canopy of subtropical broadleaf evergreen forest, steep layered ridges, and blue aerial perspective (see `docs/look-target.md`).

It is not a general-purpose game engine. Any abstraction added for generality has to prove it helps forests first.

The code is written by AI coding agents (Claude Code and Codex), with a human directing the work, setting the look and making the architecture calls. Several agents often work in the same tree at once; `AGENTS.md` holds the rules they follow.

- Graphics: `wgpu` + WGSL (Vulkan, native Linux desktop; no web)
- Asset format: OpenUSD only (Z-up, metres)
- Reference performance target: RTX 3080 at native 1440p, ~130 FPS average. Not reached yet: the latest recorded GPU frame times (RTX 3080 Ti, 1440p) are about 16.6 ms on the ground view, 15.4 ms mid and 10.2 ms aerial (`docs/tasks/STATUS.md`, T58).

## Architecture

| Pillar | What it means |
|---|---|
| GPU-driven | Scattering (by mask, slope and curvature), frustum culling and Hi-Z occlusion culling all run in compute shaders and are submitted with indirect draws. CPU work per frame does not depend on the number of trees. |
| Three-tier LOD | Geometry LODs up close (cluster LOD is the goal; the runtime currently uses discrete LODs plus whole-tree LODs), voxel canopies in the mid-to-far range (no impostors), and a terrain crown shell for the far distance (ADR 0005, no per-instance data). |
| Visibility buffer | Write triangle/cluster IDs first, then shade once, to cut the pixel cost of foliage overdraw (M7, not started). |
| Hybrid GI | No hardware ray tracing. Screen-space AO, SSIL and contact shadows near the camera; reuse the voxel data for far-field lighting (not started). |

Major decisions are recorded in `docs/adr/` (0001–0012).

## Status

| Milestone | Status |
|---|---|
| M0 Window, camera, GPU timing | Done |
| M1 Heightmap terrain (8 km, 4096² @ 2 m) | Done |
| M2 GPU scattering + culling + indirect draw | Done |
| M3 Hi-Z occlusion culling | Done |
| M4 Cluster LOD | Assets carry the cluster hierarchy; runtime currently uses discrete LODs plus whole-tree LODs (ADR 0003) |
| M5 Voxel mid-to-far range | Wired up for trees and understory plants (ADR 0004, 0012) |
| M6 Far distance | Terrain crown shell (ADR 0005) |
| M7 Visibility buffer | Not started |
| M8 Hybrid GI | Near field done; far-field voxel GI not started |

Current state and next steps are in `docs/tasks/STATUS.md`; screenshots and measurements per milestone are in `docs/milestones.md`.

## Workspace

```
crates/
  forest-terrain   CPU procedural terrain, scatter masks, forest-type patches (no GPU dependency)
  forest-asset     Binary format of baked assets (contract shared by baker and runtime)
  forest-bake      Offline baker: whole-tree LODs (.fasset), voxels (.fvox)
  forest-render    wgpu renderer (library) and WGSL shaders
  forest-app       Windowed / headless executable
tools/             Python USD extraction, asset generation and validation, benchmark, lod-viewer
assets/            Vegetation manifests (forest.toml; forest-next.toml is a candidate set)
docs/              ADRs, milestones, benchmark, asset notes, tasks
baked/  out/       Baked assets and screenshot / measurement output (not in git)
```

## Requirements

- Rust (edition 2024)
- A Vulkan device with GPU timestamp support
- For baking: Python 3 with `pxr` (OpenUSD). Some asset generators also need Blender.
- **Asset binaries are not in git.** The generated USD files and textures under `assets/` (`.usdz`, `.usda`, `.png`) are gitignored, so a fresh clone has only the manifests, metadata and generator scripts. Baking needs those files, plus the external source library (~10.5 GB, see `docs/assets.md`). Manifest `source` paths are relative to that library and expect this repo checked out as `~/projects/forust`.
- `just` (optional; common commands are in the `Justfile`)

## Memory cap

The development machine is shared by several agents and has crashed before when one program used up all the memory. Anything that loads assets or bakes, including `cargo build`, `cargo test` and `cargo run`, runs under `tools/capped`:

```sh
tools/capped 12 -- cargo run --release -p forest-app
```

If a program gets killed, it has a bug or uses too much memory. Fix the program; don't raise the cap.

## Quick start

```sh
# 1. Bake vegetation and ground textures (reads assets/, writes baked/)
tools/capped 12 -- cargo run --release -p forest-bake -- bake --manifest assets/forest.toml --out baked
tools/capped 12 -- cargo run --release -p forest-bake -- voxelize --manifest assets/forest.toml --assets baked
tools/capped 12 -- cargo run --release -p forest-bake -- ground --source assets/ground --out baked/ground.fground
tools/capped 12 -- cargo run --release -p forest-bake -- ground --source assets/far-ground --out baked/far-ground.fground

# 2. Open a window
tools/capped 12 -- cargo run --release -p forest-app

# 3. Headless screenshot with GPU timings
tools/capped 12 -- cargo run --release -p forest-app -- \
  --headless --camera ground --size 2560x1440 --frames 300 \
  --out out/ground.png --timings out/ground.json
```

Without `baked/`, only the terrain is drawn. Point to another bake directory with `--baked DIR` or the `FOREST_BAKED` environment variable. Run `forest-app --help` for all options.

### Window controls

| Input | Action |
|---|---|
| Hold right mouse button + move | Look around |
| W A S D | Move |
| E / Space, Q / Ctrl | Up, down |
| Shift | Speed boost (×6) |
| Mouse wheel | Change movement speed |
| 1–6 | Camera presets: ground, mid, aerial, closeup, river, lake |
| Arrow keys | Sun azimuth and elevation |
| `=` / `-` | Exposure |
| F1 | Tuning panel |
| F2 | Fast-travel list |

Useful options: `--weather clear|cloudy|foggy|sea-of-clouds`, `--tuning FILE.toml`, `--base-elevation M`, `--pos X,Y,Z --look X,Y,Z`, `--travel N`.

## Development

```sh
tools/capped 12 -- just check     # fmt --check + clippy -D warnings + test (the recipe itself is not memory-capped)
just bench --label before         # 1440p GPU benchmark over three views (ground / mid / aerial)
just bench --label after
just bench-compare before after   # regression if any pass is >5% slower or the frame is >3% slower
just lod-viewer --open            # browse a single asset's LODs and the species distribution map
just terrain                      # dump terrain and scatter-mask previews
```

**Performance is part of the spec**: a performance regression is a bug. When you change the render path, include GPU timestamp numbers from before and after (same resolution, same camera path). See `docs/benchmark.md`.

Work counts as done when `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` all pass, rendering changes come with screenshots or measurements, and the matching ADR or milestone record is updated. Collaboration rules are in `AGENTS.md`.

## Further reading

- `AGENTS.md`: project rules and conventions
- `docs/look-target.md`: look target and reference photos
- `docs/assets.md`, `docs/asset-audit.md`: vegetation assets
