# T10 Taiwan vegetation belt assets and terrain data

Specification: `docs/tasks/T10-vegetation-zones.md`. The 13 generated forms cover
lowland banyan/Trema, cloud-forest red cypress/hinoki/Taiwania, hemlock/spruce and
two/five-needle pine, fir, and alpine juniper/rhododendron/arrow bamboo. The
existing evergreen broadleaf forms supply the middle-elevation broadleaf belts.
These are procedural **visual approximations**, not surveyed botanical specimens.

The local catalog was checked first: its Maridalen entries include only two
12/16-triangle distant-tree billboards and a river-bed mesh. They are unsuitable
for this engine. Baltic pine saplings are too small, and Dead Pine / Bodycam
dead-spruce exports do not supply living Taiwan conifer crowns. The actual
catalog audit is in `library-audit.json`; no distant impostors were adopted.

All USDZs are self-contained Z-up metres. Branch scaffolds and PointInstancer
foliage use `tools/gen_tree.py` geometry/material/packaging helpers. Three new
imagegen real-alpha atlases distinguish short needles, cypress scales, pine
tufts, and broad leaf shapes. Sources, prompts and SHA256s are in `textures/`;
1254² generated PNGs are explicitly resampled to 2048². Existing approved bark
textures are reused. The bamboo has actual narrow curved leaf geometry.

The first hemlock was too conical; its canopy is now flat and fork-supported.
Banyan branches were staggered and foliage lobes overlapped; aerial roots now
start at actual branch endpoints. Rhododendron uses terminal thick-leaf whorls.
Two-needle pine has a higher open crown. These revisions were inspected in the
actual baked BC/alpha previews, including the coarsest whole-plant levels.

Real-form references (photos stay in untracked `out/t10-a/references/`, not assets):

- [Forestry Agency hemlock trail / umbrella tree photo](https://recreation.forest.gov.tw/Trail/RT?tr_id=018).
- [National Parks: mature hemlock dome versus fir spire](https://www.taiwan.nps.gov.tw/home/zh-tw/quarterly/7944/7162).
- [Yushan fir photos and tree habit](https://www.ysnp.gov.tw/Child/StaticPage/PK003).
- [Zhenxibao giant cypress trail / trunk photograph](https://recreation.forest.gov.tw/Trail/RT?tr_id=038).
- [Yushan juniper photos](https://www.ysnp.gov.tw/Child/StaticPage/PK001).
- [Yushan arrow bamboo photos and wind exposure](https://www.ysnp.gov.tw/Child/StaticPage/PK005).
- [National Parks alpine rhododendron communities](https://www.taiwan.nps.gov.tw/home/zh-tw/quarterly/7920/6655.html).
- [Native tree platform: banyan](https://nativetree.forest.gov.tw/Story/Info?sid=2dd7fe03b00b4e6caa4f73f76ad1b538).
- [MOHW garden banyan photograph](https://chnh.mohw.gov.tw/tour/Details.aspx?Parser=13%2C4%2C117%2C%2C%2C%2C23).
- [Photographer's Trema canopy and branch observations](https://pkblog0438.blogspot.com/2021/03/blog-post.html).
- [Taiwan Museum two-needle pine description](https://collections.culture.tw/ntm_collectionsweb/collection.aspx?GID=MZMPM6MRMLM2).

## Terrain connection, without changing old APIs

Existing renderer code constructs `TerrainParams` with exhaustive struct
literals. Adding a required field would break that code. Consequently the
additional parameter is `zones::ZonedTerrainParams::base_elevation` (default
**1900 m**), built with `TerrainParams::with_base_elevation`. The old
`TerrainParams`, `Terrain`, `generate` and `generate_with_trail` remain compatible.

The renderer can keep its trail/camera setup and generate the added layers once:

```rust
let params = forest_terrain::TerrainParams::default();
let (terrain, trail, path_mask) = forest_terrain::generate_with_trail(&params);
let zones = forest_terrain::zones::elevation_layers(&terrain, 1900.0, params.seed);
// zones.equivalent_elevation: row-major size² f32 metres -> R32Float texture.
// zones.ridge_exposure: row-major size² f32 in [0,1], optional for scattering.
```

R32Float is linear scalar data. Use `textureLoad` in scatter compute; far shading
can manually interpolate four texels if float32-filterable sampling is not enabled.

Or use `zones::generate_with_zones(&params.with_base_elevation(1900.0))` when no
trail object is needed. **Do not move geometry or camera Z by the base altitude.**
Actual elevation is `base_elevation + terrain.heights[i]`. The equivalent field
already includes the base; do not add it a second time in the shader.

+X is east, +Y north, +Z up. Cold/wet north and NE-windward slopes add equivalent
altitude, making the same belt occur lower in actual metres. Sheltered valleys
and drainage add a wet/cool correction; exposed convex ridges subtract altitude
per the task's dry-ridge rule. Aspect is derived from 12 m filtered terrain,
ridge exposure from a ~200 m neighbourhood, and seed-stable climate noise has
~900 m scale. The total correction is bounded to ±400 m. PNG row indices
increase with world +Y, so north points downward in the exported review maps.

At default 4096² / 2 m, measured extra CPU generation is 1.08–1.13 s, once at
scene setup. Both returned arrays together use 128 MiB; uploading just elevation
uses 64 MiB. Legacy callers pay none of this cost. Timing logs and three-base
maps are in `out/t10-a/zones-full*` and `out/t10-a/zones/`.

## Manifest and palette contract

Every one of the 54 `assets/forest.toml` entries includes:

```toml
elevation = [1500, 2500]       # support interval in equivalent metres
elevation_fade_m = 125.0      # outside EACH edge; adjacent-belt mix spans 250 m
moisture_preference = [0.55, 1.0] # existing relative drainage moisture, 0..1
```

Elevation weight matches `forest_terrain::zones::elevation_weight`:
`smoothstep(min-fade,min,z) * (1-smoothstep(max,max+fade,z))`.
Moisture uses the analogous two-edge weight with a suggested 0.15 fade. Multiply
these with the existing species density and habitat mask, then normalize eligible
species weights. If every tree weight is zero, emit no tree: do not fall back to
a lowland species above the treeline. Apply the same eligibility to shadows and
voxel selection. No per-tree CPU work is needed.

Baker fields are optional for older manifests, validated when present; the
existing renderer's serde reader safely ignores the added keys. No baked ABI
was changed. **The current renderer does not apply the elevation filters yet.**

`belts.toml` supplies optional canopy/ground **linear RGB** palette inputs and
representative canopy heights for the six belts. Canopy colours are means of
the selected alpha-covered atlas pixels; ground colours/profile heights are
art-direction inputs. Voxel and far proxy shading should sample the same
equivalent-elevation map and blend these with the same fades. Alpine proxy
occupancy must fade to no tall canopy. The existing v1 proxy still describes a
generic 28 m forest envelope; it must not be claimed as a zone-aware proxy or
as a complete 40 m giant-tree envelope. Its default file was regenerated to
match the changed terrain source hash, preserving the existing format.

## Reproduce and inspect

```sh
tools/capped -- python3 tools/gen_zone_trees.py
tools/capped -- cargo run --release -p forest-terrain --example vegetation_zones -- out/t10-a/zones 1024
tools/capped -- target/release/forest-bake bake --manifest assets/forest.toml --out baked
tools/capped -- python3 tools/preview_manifest.py --manifest assets/zones/selection.toml --out out/t10-a/new --size 640
tools/capped -- python3 tools/validate_zone_trees.py
```

`vegetation_zones` also exports LE R32Float review sidecars for bases 300/1900/2900;
these are diagnostics, while the public CPU API above is the runtime contract.
`out/t10-a/new/<id>.jpg` shows each new species' LOD0/coarsest level, JSON records
coverage/edge measures, and contact sheets are navigation aids. Multi-level
side/top previews are in `out/t10-a/lods/`. Source and expanded baked LOD budgets
are recorded in `lod-budgets.json`; repeated whole levels are not distinct LODs.
The current renderer cannot demonstrate the nine base/camera acceptance images
until it reads this data. No T10 scene performance or treeline acceptance is
claimed from isolated asset pictures.

## Expanded LOD triangle counts

Near columns list all per-prototype/scaffold levels evaluated together, with transforms counted. Whole columns are the four single-draw levels. Native heights use baked bounds, not just a nominal stem parameter.

| Form | Native height m | Near LODs | Whole LODs |
|---|---:|---|---|
| hemlock | 24.17 | 224259 / 112649 / 43559 / 17432 / 15781 | 11116 / 11116 / 6000 / 1999 |
| spruce | 32.15 | 316716 / 156545 / 62357 / 26083 / 9897 | 18000 / 18000 / 6000 / 1999 |
| fir | 24.16 | 423516 / 210641 / 84665 / 35050 / 10785 | 19788 / 19788 / 5999 / 2000 |
| red_cypress | 38.10 | 310122 / 154413 / 61681 / 24804 / 12594 | 12594 / 12594 / 6000 / 1999 |
| hinoki | 42.10 | 324156 / 159802 / 64865 / 26862 / 11549 | 13500 / 13500 / 5999 / 1999 |
| taiwania | 40.17 | 463578 / 230131 / 92088 / 37085 / 12593 | 17995 / 17995 / 5999 / 2000 |
| pine_two | 23.06 | 173082 / 86387 / 34040 / 13606 / 10176 | 10176 / 10176 / 5999 / 1999 |
| pine_five | 25.13 | 309438 / 151398 / 61385 / 24551 / 22779 | 14375 / 14375 / 5999 / 2000 |
| juniper | 1.70 | 57141 | 3306 / 3306 / 3306 / 2000 |
| rhododendron | 1.60 | 47934 | 2064 / 2064 / 2064 / 2000 |
| banyan | 16.83 | 413220 / 206608 / 113784 | 19448 / 19448 / 5999 / 1999 |
| trema | 12.75 | 254214 / 127954 / 84756 | 11914 / 11914 / 6000 / 2000 |
| arrow_bamboo | 2.55 | 5580 / 3718 | 4726 / 4726 / 4224 / 2000 |

New tree source geometry is roughly 0.17–0.46M expanded triangles, comparable to the existing 0.39–0.59M mature `taiwan_*` sources; small shrubs are ~48–57k and the arrow-bamboo clump 5580. Coarsest whole draws are ~2k, with canopy shape represented by selected branchlets. Error/coverage values come from the baker; no error was reduced to force a cheaper LOD.

The hemlock/fir/giant/juniper habit checks, USD units/dependencies/alignment, expanded counts, and 13-package byte-for-byte reproduction pass. Full 54-entry `.fasset` inspection and voxel sidecar validation also pass; `out/t10-a/` keeps the logs.
