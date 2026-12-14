# T17-A riparian assets

Native Z-up metres, OpenUSD + UsdPreviewSurface; deterministic procedural visual
forms authored by `tools/gen_riparian.py` and `tools/riparian_plants.py`. No scanned-species identity is implied.
USDZ packages contain every texture dependency; USDA remains editable source.

- `riparian_cobbles_01..03`: nine rounded stones per group; individual longest
  dimensions 0.10–1.50 m. Each group mixes whole WetStone (dark, roughness ~0.32)
  and DryStone (light, ~0.86). The largest stone is wet in variant 03. Each stone
  extends below the nominal z=0 ground plane for burial.
- `riparian_moss_boulder_01..02`: 2.0 / 2.8 m longest dimension. Wet lower stone,
  dry upper stone, irregular upper/side moss region. The root plane partly buries
  the lower stone; no separate moss shell can float above it.
- `riparian_miscanthus`: arching narrow basal blades and loose tan panicles.
- `riparian_reed`, `_02`, `_03` represent flowering, juvenile and leaning
  mature 開卡蘆 / reed stands. The 14, 16 and 12 jointed culms bear alternate
  folded blades and respectively 7, 0 and 5 branched panicles.
- `riparian_sword_fern`, `_02`, `_03` represent arching, upright and spreading
  腎蕨 rosettes with 18, 14 and 20 fronds. Each carries alternating asymmetric
  pinnae on a twisting rachis. Two curled fronds emerge from the crown.

The first form of each family keeps its original unsuffixed ID. Each new herb
is one clump of USD meshes. Direct mesh LOD preserves the shape of long
blades better than selecting individual triangles from a single instance.
Each family splits its original 0.18/m² selection weight equally among the
three forms. The bank mask still controls the combined candidate density.

`assets/forest.toml` is authoritative. It marks these twelve entries and the
existing `taro_02` as riparian-eligible (no duplicate taro source). `riparian=true`
is placement metadata, read from the manifest; it does not add a bit to `.fasset`.
The unmodified baker tolerates this field. New `riparian_*` IDs require exclusive
bank placement; taro retains its existing forest role and is also bank-eligible.
Do not add the new entries to the generic forest species pool.

Regenerate via `tools/capped -- python3 tools/gen_riparian.py`. Bake with the
existing `forest-bake bake --manifest ... --out baked` under `tools/capped`,
checking `pgrep -a rustc` before baking/compiling. Use the main manifest or select the
`riparian_*` IDs into a temporary manifest while retaining schema/root.

Validate using `tools/validate_forest_floor.py`; preview actual quantized/baked
LOD0 and coarsest geometry using `tools/preview_manifest.py`. Both need
`tools/capped`. Placement rules and final validation are in STATUS T17-A.
