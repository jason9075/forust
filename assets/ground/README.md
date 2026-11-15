# Generated Taiwan forest floor

Created with the built-in `image_gen` tool, 2026-11-15. Prompts are recorded in
`prompts.json`. Four independently generated materials were refined once after
3×3 inspection to reduce large recognizable features and improve edge continuity.
`*-generated.png` are the selected tool outputs (1254²); `*-base.png` are explicit
2048² resamples. This is generated appearance, not captured scan data. No external
asset-library image was used to make these textures.

Each `.usda` is Z-up metres and exposes a `UsdPreviewSurface` with base color,
height via displacement, OpenGL normal and roughness image connections. The
baker resolves those USD connections; PNGs alone are not engine input.
Each tile spans 2×2 m. Derive the approximate height, wrapped normal, roughness
and USDA reproducibly with:

```sh
for kind in leaves mud moss path; do
  tools/capped -- python3 tools/prepare_ground_maps.py "$kind" "assets/ground/$kind-generated.png"
done
tools/capped -- target/release/forest-bake ground --source assets/ground --out baked/ground.fground
tools/capped -- python3 tools/preview_ground.py baked/ground.fground --out out/t7-ground/baked-pbr.jpg
```

Height is luminance-based with a 4 cm decode range; it may mistake pigment for
relief. Roughness is high and material-dependent, with a small relief variation;
it is not an independently measured microfacet surface. AO is deliberately neutral.
Three-by-three visual checks are recorded in `out/t7-ground/*-3x3.jpg`. They show
no obvious straight tile border; repeat recognition across large areas still
requires the renderer's stochastic/multiscale material sampling. Quantitative
boundary statistics are saved alongside previews; they are not an exact proof
of continuity. Finest edge pixels are not an exact periodic capture.

`cards/` contains generated real-alpha litter and herb PNGs, their 32-triangle
USD ground meshes, and self-contained USDZ packages. Repackage with
`tools/package_ground_cards.py`. Use `assets/ground-cards.toml` for a separate
bake; after the other A-track audit, merge approved entries with adjusted source
paths into the main selection. Cards are 0.48 / 0.40 m wide, not large billboards.
Keep the litter above terrain: a 2 cm generic plant sink would bury it.
