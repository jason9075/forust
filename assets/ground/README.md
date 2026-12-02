# Generated Taiwan forest floor

The lowland forest floor uses four 2048² materials. Each has two 2×2 m
generated albedo sources. The original November sources are named
`*-generated.png`. The December variants are named `*-variant.png`.
`prompts.json` records the built-in imagegen prompts and variant checksums.

| Layer | December variant |
| --- | --- |
| Leaves | Brown fern pinnae and narrow bamboo litter among decaying evergreen leaves |
| Mud | Dark humus, fine feeder roots and partly buried twigs |
| Moss | Irregular moss mats on embedded shale and humus |
| Path | Compacted earth with angular shale grit and crushed leaf veins |

The preparation tool places rotated source patches at their physical scale,
choosing low-colour-error cuts through 40 cm overlaps, including across the
repeat edges. It brings the two sources to similar exposure and mixes them
in irregular, periodic pockets before deriving the height, normal and roughness
maps. A **3.2×3.2 m** repeat covers 2.56 times the previous area. Sampling
density is 640 texels/m (previously 1024 texels/m). Whole leaves target
8–15 cm. The existing terrain shader offsets samples at low frequency and
selects layers using slope, moisture, forest cover and distance to the trail.

Each Z-up metre USDA connects its four maps to a `UsdPreviewSurface` and
records the repeat dimensions and 4 cm height scale in `customLayerData`.
The v1 fground header carries the shared repeat size. The renderer uploads
the memory-mapped file to the existing three four-layer BC arrays with 12
mips; the new sources add zero bytes to the GPU texture allocation.

```sh
for kind in leaves mud moss path; do
  tools/capped 12 -- python3 tools/prepare_ground_maps.py "$kind" \
    "assets/ground/$kind-generated.png" --variant "assets/ground/$kind-variant.png"
done
flock /tmp/rust-forest-build.lock tools/capped 12 -- target/release/forest-bake ground \
  --source assets/ground --out baked/ground.fground
tools/capped 12 -- python3 tools/preview_ground.py baked/ground.fground --out out/ground-preview.jpg
```

Height is luminance-based with a 4 cm decode range; it may mistake pigment for
relief. Roughness is high and material-dependent, with a small relief variation;
it is not an independently measured microfacet surface. AO is deliberately neutral.
Preparation also writes a 3×3 repeat preview and horizontal/vertical edge
difference statistics alongside it. Compare the edge differences with the
mean adjacent-pixel difference inside each tile.

The litter and herb cutouts in `cards/` are separate geometry assets. Their
USDZs and alpha textures are packaged by `tools/package_ground_cards.py`.
