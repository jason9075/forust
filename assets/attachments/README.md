# T14 attachment assets

Nine self-contained OpenUSD packages, Z-up metres. Only three functional forms,
three variants each. All use PointInstancer; no fasset/runtime contract changes.
Origin: fern attachment point; liana host axis at ground; root host centre at ground.
Native-source bounds, SHA256 and actual quantized baked measurements are in
`generation.json` and `validation.json`. Repeated LOD counts mean repeated detail.

| Asset | LOD0 expanded | Near LODs | Whole LODs | Radius / height m | Min texel/m |
|---|---:|---|---|---|---:|
| bird_nest_fern_01 | 788 | 788 | 788 / 718 / 450 / 250 | 0.315 / 0.385 | 5162 |
| bird_nest_fern_02 | 948 | 948 | 948 / 800 / 450 / 250 | 0.435 / 0.480 | 4102 |
| bird_nest_fern_03 | 1108 | 1108 | 1108 / 800 / 450 / 250 | 0.565 / 0.584 | 3334 |
| woody_liana_01 | 2640 | 2640 / 1800 | 1800 / 1800 / 1600 / 1392 | 0.928 / 2.724 | — |
| woody_liana_02 | 2640 | 2640 / 1800 | 1800 / 1800 / 1596 / 1383 | 0.803 / 5.122 | — |
| woody_liana_03 | 2640 | 2640 / 1800 | 1800 / 1800 / 1594 / 1396 | 0.739 / 7.719 | — |
| buttress_root_01 | 496 | 496 | 496 / 496 / 496 / 297 | 0.887 / 0.420 | — |
| buttress_root_02 | 702 | 702 | 702 / 702 / 497 / 289 | 1.383 / 0.590 | — |
| buttress_root_03 | 908 | 908 | 908 / 796 / 490 / 261 | 1.982 / 0.770 | — |

Bird-nest fern diameters are 0.630 / 0.870 / 1.130 m; living entire blades rise
from a rosette with brown old basal fronds. The native 1024×4096 procedural maps
contain midrib, oblique fine veins, normal relief, variable roughness and
vein-dependent transmission. Blade margins and curling are geometry; alpha is
opaque. UVs follow arc length. Actual baked UV-Jacobian minimum singular values,
including prototype transforms and a conservative 1.25 runtime scale, exceed
3100 texel/m. No source enlargement. These are procedural approximations.

Woody lianas have a ground-rooted winding stem and two hanging bights, joined
at actual stem samples. They contain no support-tree geometry. The 1.4k far
budget retains thin tubes within the existing three-view 10% coverage limit.

Root plates have 4 / 5 / 6 tapering buttresses and 2 / 3 / 4 exposed lateral
roots. Their inner collar starts at radius 0.12 m; heights are 0.42–0.77 m.
Bark uses exactly the same T12 `broad_bark_1` source as trees; upward geometric
faces have patchy moss from the existing ground material. The far LOD is ≤300
triangles. No additional plant species or existing source geometry was changed.

## Renderer placement handoff

All nine manifest entries use **density_per_m2 = 0** until attachment scattering
is implemented. Elevation / fade / moisture are active selection data; the
current generic scatter cannot place these assets correctly. Select one variant
per accepted host, rather than adding three independent population weights.

- `kind = "epiphyte"`, `bird_nest_fern_*`: attach origin to a moist broadleaf trunk
  surface or mossy rock top. Keep local +Z approximately gravity-up (tilt ≤25°),
  rotate about +Z per host, and bury the brown basal sheath 3–6 cm into support.
  Use native scale or ≤1.05 enlargement to retain the requested diameter range.
  A tree-side origin lies on the bark, not at the trunk centre. Current T13-C
  host evaluation can support low attachments (0.9–2.6 m); higher placement on
  leaning trunks requires separate host-axis data, outside this task. Prefer
  sheltered moist aspects. Native elevations 300–2400 m; fade 180 m.
- `kind = "liana"`, `woody_liana_*`: origin equals host ground centre, local +Z
  follows its approximately vertical axis. Authored climbing radius is 0.215–
  0.305 m; choose stems near this radius, or adjust horizontal scale to match
  bark clearance. Hanging loops extend toward local +X; rotate away from paths
  and nearby obstructions. Preserve ground contact when changing height; do not
  place hanging pieces separately. Nominal lengths 2.7 / 5.1 / 7.7 m. Disable
  painted trunk vines on hosts using geometric lianas. Elevations 0–2300 m.
- `kind = "root"`, `buttress_root_*`: reuse the tree's eval_site origin and yaw;
  put the 0.12 m inner collar inside its trunk. Choose a variant matching host
  size; bury 2–5 cm, reject steep sites unless lateral roots can follow terrain,
  and keep a root's full radius clear of trail/cut-bank surfaces. Disable the
  existing shader buttress expansion for these hosts. Moss is a separate subset;
  do not tint every root face green. Elevations 0–2700 m.

All use moisture_preference [0.55, 1.0], fade 180 m. Do not classify root/liana
as canopy trees or epiphytic ferns as ordinary ground ferns. This delivery
contains asset previews; attached in-scene appearance needs renderer work.

## Reproduce

From the repository root, run each command through the 12 GB cap:

```sh
tools/capped -- python3 tools/gen_t14_assets.py
tools/capped -- cargo run --release -p forest-bake -- bake --manifest assets/forest.toml --out baked/
tools/capped -- python3 assets/foliage/pack_optics.py
tools/capped -- python3 tools/validate_t14_assets.py
```

For just the new assets, filter the nine IDs into a manifest (the delivered
preview manifest is `out/t14-a/new-assets.toml`). `pack_optics.py --manifest`
can restrict optical packing without replacing other assets' baked optics.
Preview with capped `tools/preview_manifest.py --manifest <nine.toml> --out
out/t14-a/previews --tree-review`, and `tools/preview_foliage.py` for fern crops.
The previews decode actual BC7 and quantized geometry; they inspect structure
and albedo/alpha rather than reproducing renderer PBR illumination. Own visual
review includes all nine side/top/coarse views and three physical-scale fern
crops against `in_forest.JPG` and `out/t13c/ground-vs-photo.jpg`.
