# Procedural subtropical canopy (T8)

`tools/gen_tree.py` authors self-contained OpenUSD packages, Z-up, metres,
origin at the trunk base. The three broadleaf forms suggest evergreen
Lauraceae/Fagaceae forest; they are visual archetypes, not botanical species.
The nine trees have 12–21 m stems, 15–33 cm DBH, and 55–66% clear bole.
Two tree ferns have 3.31 / 4.14 m brown stems and 31 curved radial fronds (22 adult, 9 juvenile).

```sh
tools/capped 12 -- python3 tools/gen_tree.py --bamboo-groves
tools/capped 16 -- target/release/forest-bake bake --manifest assets/forest.toml --out baked
tools/capped 12 -- python3 tools/preview_manifest.py --manifest out/t8/generated.toml \
  --baked baked --out out/t8/review --tree-review --size 480
```

Options: `--family competitive|dominant|subcanopy|tree_fern|all`, `--variants`,
`--seed`, `--out`, `--manifest`, `--textures-config` (the A-track `atlas.json`).
`--placeholder` is for geometry development only; place it in `out/`, never in
an accepted manifest. The default seeds are 8129–8131, 8229–8231, 8329–8331,
and 8429–8430. Form dimensions and recursive branch parameters live in `Form`
and `FORMS`; every random draw uses a local seeded generator.

The generator keeps prototype geometry and PointInstancer transforms separate.
Broadleaf clusters have three crossed, slightly bent 0.5 m cards (one atlas
cell per card); fully transparent source triangles are removed. Expanded LOD0
is bounded below 1.5M triangles independently of atlas occupancy. Each JSON
records the seed, physical dimensions, counts and USDZ SHA256. Package paths,
ZIP timestamps, storage method and 64-byte member alignment are deterministic;
the tests compare bytes from two runs, including PNG dependencies.

Bark UV repeats at 0.5 m around the circumference and 1 m vertically. USD st V increases upward; the CPU runtime loader converts it to PNG rows.
The delivered top-left atlas is converted to this convention, and normal Y is
flipped into `derived/` without modifying the A-track source maps. Frond attachment is
the bottom of the atlas, tip toward the top. Broadleaf bark uses the delivered
albedo unchanged; tree-fern stems use a warm-brown derivation of the smooth bark albedo with its
normal and roughness. Their scars and emerging crown are explicit geometry.
`forest:windRadial` / `forest:windHeight` primvars document local deformation;
the current baker derives its existing packed wind fields from positions,
height and radius (it does not consume new wind fields or change the ABI).

Detailed source cards also author `forest:leafCardPoints` and
`forest:leafCardUVs` (groups of four vertices). The extractor preserves these
in prototype space. Whole-tree LODs select intact rectangles, retaining the
full twig texture and paired UVs; coverage calibration grows a pair about one
rectangle centre. Bark is simplified separately per material, and reserves
at most about 20% of a coarse tree's face budget. The ordinary runtime format
and indexed draw path are unchanged. Unannotated library USDs remain valid.
The coarsest broadleaf LOD is about 2k triangles; tree ferns need fewer faces
because intact fronds are retained. Coverage growth is included in geometric
error. Native source card width is 0.5 m; coarse compensated rectangle spans
can be larger, while the texture retains small individual leaves.

`--bamboo-groves` additionally composes the two T7-audited library bamboo stalks
into rare five-stalk local groves. These retain internal PointInstancers;
textures are copied from the catalog-selected USDs into `bamboo-textures/`
and embedded in each package. These are companions, not canopy replacements.
A-track generated maps and their provenance remain in `textures/README.md`.

Compound bamboo groves explicitly author `forest:wholeLodMinimumTriangles=20000`.
Five stalks do not share a single stalk's 2k budget; their coarse output stays
around 20k after simplification. This optional authoring value is bounded at 60k by the baker.
It does not affect the nine new broadleaf trees' approximately 2k coarse LOD.

Validate all package/format/sidecar contracts after baking:

```sh
tools/capped 12 -- python3 tools/validate_trees.py
tools/capped 12 -- python3 -m unittest discover -s tools
```

Legacy bamboo coverage growth caps leaf triangle edges at 1 m (about 1.00022 m
after quantization), avoiding enlarged disconnected fragments. This limit does
not flatten authored paired twig cards. Final evidence and per-asset scatter
recommendations are in `docs/tasks/STATUS.md`.
