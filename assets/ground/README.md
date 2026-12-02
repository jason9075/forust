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

Height is estimated from the finished quilt. Periodic filters separate edges
(1.25–4 texels) and leaf bodies (4–18 texels) from broad pigment variation.
Both bands use local contrast. The 4 cm decode range is shared, with reduced
amplitude for mud, moss and compacted path. Normals use wrapped metre-scale
central differences of the quantized height. Roughness increases slightly on
crests. These are image-derived estimates rather than measured geometry.
Preparation writes a 3×3 repeat preview and edge-difference statistics.

Within 7 m, the terrain shader traces the dominant patch's height field along
the view ray (3–6 intervals with interpolated intersection) and tests two
points toward the sun for self-shadow. Low heights reduce ambient light and
leaf crests win material transitions over the moss bed. The effect fades out
between 7 and 15 m. The fresh-leaf overlay samples its alpha silhouettes
toward the sun at a 4 mm contact distance. Soil and moss crests reduce both
leaf and contact-shadow coverage. Nearby overlay leaves pick up the bed colour. The ray also fades at stochastic UV switches and
ambiguous material boundaries. The baked file layout and GPU allocation stay
the same.

The litter and herb cutouts in `cards/` are separate geometry assets.
Regenerate the litter card from its original RGBA source with

```sh
tools/capped 12 -- python3 tools/package_ground_cards.py litter_card assets/ground/cards/litter_card-generated.png
```

The packager retains the alpha silhouettes, mixes the leaves toward muted
soil brown, and darkens their contact margins and sheltered overlaps. The 48 cm footprint and mesh keep
the same ground contact points.
