# T17-A riparian assets

Native Z-up metres, OpenUSD + UsdPreviewSurface; deterministic procedural visual
forms authored by `tools/gen_riparian.py`. No scanned-species identity is implied.
USDZ packages contain every texture dependency; USDA remains editable source.

- `riparian_cobbles_01..03`: nine rounded stones per group; individual longest
  dimensions 0.10–1.50 m. Each group mixes whole WetStone (dark, roughness ~0.32)
  and DryStone (light, ~0.86). The largest stone is wet in variant 03. Each stone
  extends below the nominal z=0 ground plane for burial.
- `riparian_moss_boulder_01..02`: 2.0 / 2.8 m longest dimension. Wet lower stone,
  dry upper stone, irregular upper/side moss region. The root plane partly buries
  the lower stone; no separate moss shell can float above it.
- `riparian_miscanthus`: arching narrow basal blades and loose tan panicles.
- `riparian_reed`: eight jointed culms, alternate blades, terminal panicles;
  a visual 開卡蘆 / reed bank form.
- `riparian_sword_fern`: thirteen arching rachises with paired tapered pinnae;
  a visual 腎蕨 form. Whole LOD targets retain these small leaflets.

`assets/forest.toml` is authoritative. It adds these eight entries and marks the
existing `taro_02` as riparian-eligible (no duplicate taro source). `riparian=true`
is placement metadata, read from the manifest; it does not add a bit to `.fasset`.
The unmodified baker tolerates this field. New `riparian_*` IDs require exclusive
bank placement; taro retains its existing forest role and is also bank-eligible.
Do not add the new entries to the generic forest species pool.

Regenerate via `tools/capped -- python3 tools/gen_riparian.py`. Bake with the
existing `forest-bake bake --manifest ... --out baked` under `tools/capped`,
checking `pgrep -a rustc` before baking/compiling. The current nine-entry literal
subset of the main manifest is `out/t17a/bake.toml`. For a clean checkout, use the
main manifest (unmodified assets can use the existing cache), or select its
`riparian=true` entries into a temporary manifest while retaining schema/root.

Validate using `tools/validate_forest_floor.py`; preview actual quantized/baked
LOD0 and coarsest geometry using `tools/preview_manifest.py`. Both need
`tools/capped`. Placement rules and final validation are in STATUS T17-A.
