# T9-A Taiwan forest-floor selection

Six additions to `assets/forest.toml`, inspected against
`~/Pictures/taiwan_mountain/in_forest.JPG`. Existing ferns, taro, low herbs,
litter cards and old branches remain. `selection.toml` is the six-entry subset
for separate baking/preview. Sources are Z-up metres, at native scale.

| ID | Source / visual role | Size X×Y×Z m | Expanded near LOD triangles | Whole LOD triangles |
|---|---|---|---|---|
| fallen_log_01 | Library `vegetation/dead_wood/SM_Log_S_01.usdz`; fallen stem | 1.327×5.520×0.913 | 6002 / 3000 / 1798 | — |
| taro_02 | Library `vegetation/flowers_groundcover/SM_Taro_02.usdz`; large heart-shaped leaves | 1.238×1.119×1.058 | 1128 | — |
| elderberry_03 | Library `vegetation/shrubs/SM_Elderberry_03.usdz`; low leafy shrub | 0.632×0.616×0.517 | 19617 / 9802 / 3909 / 1775 | — |
| floor_seedling | Procedural slender evergreen regeneration form | 0.562×0.534×0.750 | 1597 | 544 / 544 / 544 / 450 |
| floor_feather_fern | Procedural low arching feather-frond form | 1.082×1.025×0.518 | 1671 | 1671 / 1671 / 1671 / 1671 |
| floor_moss_rock | Procedural irregular stone with moss cap | 0.904×0.676×0.460 | 1224 | 1224 / 1224 / 1224 / 1224 |

Counts include every PointInstancer transform, not just unique prototypes.
All six LOD0 plants/objects are below 20k. Repeated whole levels are identical
budget levels, not additional effective simplification. The fern retains its
curved fronds with a 2k whole minimum; aggressive whole simplification damaged
the pinnae. Its original 3431-triangle source was reduced to 1671 by lowering
prototype subdivision, then inspected again. `lod-budgets.json` records exact
counts, source SHA256s, bounds and texture dependencies.

These are visual forms rather than a claim of species-accurate Taiwan ecology:
the library Elderberry is a temperate shrub stand-in, and Taro is an elephant-ear
shape rather than a botanical Alocasia identification. The generated seedling
and fern reuse the approved `assets/trees/textures` atlases. The rock uses the
new imagegen moss albedo/roughness with arc-length UVs on the cap and exposed
rough dark stone underneath. Its USDA references repo maps; its USDZ packages
exact dependencies, fixed ZIP metadata and 64-byte alignment. Generated plant
leaves and the stone prototype use PointInstancer; no CPU instance expansion.

Patch-local density/grouping recommendations:

| ID | Plants or objects / m² | Grouping / placement |
|---|---:|---|
| taro_02 | 0.10 | Strong; 3–8 plants, radius 2–4 m, wet hollows |
| elderberry_03 | 0.12 | Medium; 2–5 shrubs, radius 1–3 m |
| floor_seedling | 0.25 | Loose; 3–7 seedlings, radius 1–2 m, canopy gaps |
| floor_feather_fern | 0.18 | Strong; radius 2–5 m, mixed with existing ferns |
| fallen_log_01 | 0.003 | Rare singles; avoid the path |
| floor_moss_rock | 0.015 | Sparse singles or pairs in moist shade |

The runtime currently treats density as a relative weight, with kind-dependent
multipliers. Grouping above is asset guidance; it is not a new scatter ABI.
`kind=rock` uses the runtime default rule until a rock rule is authored.
The fixed ground camera did not submit a log or rock instance; the isolated
previews validate those assets, not their placement in that scene.

Rejected candidates (not added to the manifest):

- `SM_SilverLadyFern_01`: yellow-brown fronds and dead curls, not the reference's
  dominant green understory. Replaced by the procedural fern.
- `SM_EuropeanHornbeam_Seedling_03`: opaque brown polygon leaves, confirmed in
  the actual BC preview. Replaced by the generated green seedling.
- `SM_MossyForestBoulder_06`: brown/grey speckled surface with no visible green
  moss. Replaced by the generated moss-capped rock.

Reproduce (all asset processes must stay capped):

```sh
tools/capped -- python3 tools/gen_forest_floor.py
tools/capped -- target/release/forest-bake bake --manifest assets/forest.toml --out baked
tools/capped -- python3 tools/preview_manifest.py --manifest assets/forest-floor/selection.toml --out out/t9-a/additions --size 800
tools/capped -- python3 tools/validate_forest_floor.py
```

Detailed previews: `out/t9-a/additions/<id>.jpg`; full 41-entry previews:
`out/t9-a/manifest/`. Each shows actual baked BC7 color/alpha and LOD endpoints.
