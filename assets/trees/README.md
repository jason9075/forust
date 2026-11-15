# Procedural subtropical canopy (T8)

`tools/gen_tree.py` authors deterministic, self-contained OpenUSD packages:
Z-up, metres, origin at the trunk base. The three mature broadleaf forms suggest
evergreen Lauraceae/Fagaceae forest; they are visual archetypes, not species.
Three purposeful variants per form span DBH 8–40 cm and lean/bend, rather than
three almost identical poles. Dominant crowns are broad overlapping umbrella
lobes, approximately 10–12 m wide and 40% of stem height deep.

Nine additional plants fill the lower forest: three suppressed thin/sparse trees,
three 3–6 m shade trees with branches starting at 1 m, and three small saplings.
Two tree ferns have 3.31 / 4.14 m brown stems and 31 curved radial fronds
(22 adult, 9 juvenile). Two rare bamboo assets each contain five local stalks.
The final manifest has 35 entries, including the 13 T7 ground/understory assets.

```sh
tools/capped 12 -- python3 tools/prepare_tree_bark.py
tools/capped 12 -- python3 tools/gen_tree.py --bamboo-groves
tools/capped 16 -- target/release/forest-bake bake --manifest assets/forest.toml --out baked
tools/capped 12 -- python3 tools/validate_trees.py
tools/capped 12 -- python3 tools/audit_tree_lods.py
tools/capped 12 -- python3 tools/preview_manifest.py --manifest out/t8/generated.toml \
  --baked baked --out out/t8/review --tree-review --size 480
```

Options: `--family competitive|dominant|subcanopy|suppressed|shade_tree|sapling|tree_fern|all`,
`--variants`, `--seed`, `--out`, `--manifest`, `--textures-config`.
`--placeholder` is for development; put temporary outputs in `out/`.
Published seeds remain 8129–8131, 8229–8231, 8329–8331, 8429–8430;
new lower forms use 8529–8531, 8629–8631, 8729–8731.

Recursive pipe-model scaffolds connect overlapping ellipsoid crown lobes.
Leaf clusters use three crossed, slightly bent 0.4–0.6 m cards, an atlas cell
per card, and PointInstancer copies of 8 prototypes. Some mature trees add a
ninth shared epiphytic fern prototype and a thin geometric winding vine.
Source cards use a 6×6 grid, removing wholly transparent triangles. Large ferns
use a 128² grid; small epiphytic fronds use 32². These grids describe curvature
and trim alpha-empty areas, not actual individual leaf geometry. Mature expanded
LOD0 remains 0.3–1.5M; smaller regeneration and ferns use fewer faces on purpose.

Bark UV repeats at 0.5 m around the circumference and 1 m vertically. Revised
imagegen bark and reproducible linear-light calibration live in `textures/revision/`;
mean linear luminance is 0.090 / 0.128 / 0.174. Original A maps are preserved.
USD st V increases upward; the CPU runtime converts it to PNG rows. `derived/`
contains the corresponding normal-Y conversion and the warm brown fern stem map.
`forest:windRadial` / `forest:windHeight` primvars document deformation; the
baker continues deriving the existing packed wind fields, with no runtime ABI change.

Detailed cards author `forest:leafCardPoints` / `forest:leafCardUVs` metadata.
The extractor keeps complete rectangles for whole-tree LOD selection, paired UVs
and coverage growth about one rectangle centre. Bark is simplified per material,
reserving most coarse faces for foliage. Nominal whole-tree budgets are
60k / 20k / 6k / 2k; actual first levels can be smaller when all authored cards
already fit. Coverage growth is included in error. Coarse compensated rectangles
can be wider than 0.6 m; one rectangle still contains a twig with many small leaves.

Each JSON records physical dimensions, seed, counts, lean, crown depth and USDZ
SHA256. Packages store images without compression, fixed timestamps, 64-byte
alignment and local asset paths; repeatability tests compare package bytes.
`--bamboo-groves` preserves the two T7-audited stalks' internal PointInstancers,
embedding maps from `bamboo-textures/`. Their `forest:wholeLodMinimumTriangles=20000`
is bounded at 60k; five stalks use approximately 20k coarsest triangles. Legacy
bamboo leaf compensation caps edges at 1 m (about 1.00022 m after quantization).

Final per-asset heights, scatter densities, grouping, six runtime LOD costs,
errors, proposed projected-height bands and performance evidence are in
`docs/tasks/STATUS.md`. The mid-view cost diagnosis distinguishes already-selected
2k trees from late near-to-whole switches; lower source counts alone do not solve
rendering tens of thousands of 2k trees at once.
