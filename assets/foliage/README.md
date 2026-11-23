# Close foliage materials (T12 repair)

Sources are twelve **built-in image_gen** outputs; exact prompts and unmodified
originals are in `prompts.json`, `needle-prompts.json`, `large-leaf-prompts.json`
and `source/`. All originals are 1254×1254.
`tools/prepare_close_foliage.py` keeps native resolution; it never upsamples.
Each 2×2 atlas unit has a 595-texel long edge after its safe gutter. The four
macro needle twigs retain 1222 texels, and their **eight individual needles**
measure 414–536 texels even after removing the central woody strip. Exact
measurements, bounding boxes and linear bark statistics are in `quality.json`.

| Atlas | Cells, reading left to right / top to bottom | Native unit |
|---|---|---|
| broad | entire laurel, serrated trema, rhododendron, bamboo | single leaf |
| understory | sagittate Alocasia, parallel-veined shell ginger, heart-shaped vine, palm | single blade / leaflet |
| micro | serrated fern pinnule, fir needle, cypress scale, hemlock needle | single leaf / pinnule |
| needles | hemlock twig, fir twig, two-needle fascicle, five-needle fascicle | twig / fascicle |
| scale_fern | drooping red cypress, flattened hinoki fan, fern pinna, hemlock needle | spray / pinna / needle |
| hemlock_twig / fir_twig / spruce_twig / juniper_twig | one tiny eight-needle twig per image | all eight individual needles measured |
| taro_leaf / ginger_leaf | one 58 cm / 38 cm leaf per image | 1222 native texels per blade |

Hemlock, spruce, fir and juniper near geometry uses the four native macro twig
textures. Each tiny twig contains eight independently measured high-resolution
needles. Two attached twig planes per site form a spatial branchlet, rooted to
actual tubular secondary twigs. This restores mature crown mass within the
existing source triangle order, rather than sparsely modelling a whole crown
with a few hundred thousand individual needle quads.
Pine uses its correct two-/five-needle fascicle. Cypress/taiwania use
scale-leaf **spray units**, per the user's explicit T11 clarification;
the 595-texel measurement is for each spray, **not for every microscopic scale
inside that spray**. Individual cypress scales also exist in `micro`, but are
not substituted for the spray's albedo at runtime. Do not report microscopic
scales as meeting a per-individual-scale 256-texel contract.

Broadleaf petioles are geometric tubes connected to branchlets. Source spray
orientation is accounted for in UV authoring, including the red cypress scan
whose woody root is at its top. Twig materials select a verified opaque pixel,
so alpha testing cannot erase the supporting wood. Ferns have a curved rachis,
side rachillae and separately mapped pinnules rather than a full-frond cutout.

Normal and roughness maps are reproducible **approximations** derived from
albedo vein relief, not photometric measurements. Normals use OpenGL +Y. T12 derives multiscale vein relief before taking its gradient; the old 8-bit luminance derivative was almost flat. Waxy roughness is 0.30–0.62; the connected USD input uses the existing runtime neutral factor 0.8, avoiding a second roughness multiplier. Unmodified albedo originals are retained, with no enlargement. The processed broadleaf atlas is calibrated darker in linear light and preserves local vein contrast. `broad-back.png` is a lighter underside, packaged as `forest:backColor`; it awaits renderer sampling. All leaf atlases now also carry a vein-dependent transmission image and authored `forest:subsurfaceWeight = 0.32`. The baker carries that scalar through the existing material record; spatial transmission and a separate pale underside still need renderer support (see STATUS T12).
RGB padding extends below transparent edges. Baker filtering uses linear
premultiplied RGB and coverage-preserving alpha on an unscaled mip chain.
The last few texels of any mip have unavoidable discrete coverage quantization.

T12 broadleaf bark restores the saved T8 wet, moss-bearing source, with three brown colour variants and mean linear luminance 0.085. Dark cracks and low blue reflectance retain their natural variation; the 0.08–0.2 target is a mean albedo range, not a lower bound on every dark texel/channel. Actual decoded statistics are in `quality.json`.

Conifer bark: red-brown vertical-fissured cypress, grey-brown hemlock and dark wet log
variants derive from the saved bark original. Every linear RGB channel is
bounded to 0.05–0.2; `quality.json` records actual values. Maps cover 1×1 m.
Fallen logs retain their source shape and have a separate irregular moss subset.

Ferns have six forms with three independently seeded whole-plant variants each; total manifest weights are divided by three. The rachis rises before drooping, with alternating pinna torsion. Money plants are low creeping herbs with small pitched blades, not horizontal compound branchlets on tall stalks. The grass/herb slot contains low feather ferns. Broadleaf blades retain four bent patches in authored whole LOD metadata instead of flattening the entire leaf to one rectangle.

`tools/audit_close_texels.py` measures the smallest singular value of actual baked UV Jacobians, includes prototype transforms and a conservative 1.25 runtime scale, and asserts at least 3100 texel/m for ferns and close broadleaf trees. This is a surface metric, not atlas dimensions divided by an assumed card size.

Reproduce through `tools/capped -- python3 tools/prepare_close_foliage.py`, then
`tools/capped -- python3 tools/gen_t11_assets.py` and
the current committed manifest (its T12 fern weights are already split between variants). Generate before baking; do not mutate
sources while a bake is running. The generated sources live in `assets/close/`.

Botanical shape references: the project's `~/Pictures/taiwan_mountain/`, the
saved official photos under `out/t10-a/references/`, the Forestry Agency's
[Taiwan red cypress description](https://taiwanwood.forest.gov.tw/zh-tw/news/77/),
and Yushan National Park's [vegetation](https://www.ysnp.gov.tw/StaticPage/Plant)
and [arrow bamboo](https://www.ysnp.gov.tw/Child/StaticPage/PK005) pages. These
assets are representative procedural forms, not measured botanical scans.

## T13 baked leaf optics

Run `tools/capped -- python3 assets/foliage/pack_optics.py` after a regular bake.
This offline pass uses the existing USD/BC7 baker to place the native transmission
image in ORM alpha. The ORM texture descriptor flags have high byte `0x81`; the
three low bytes store linear underside RGB multipliers divided by 100. T12's
underside image is a proportional colour transform, so this preserves its
independent colour without a second runtime texture sample. Other maps use
neutral underside multipliers. The original source hash, geometry, LODs and
voxel sidecars stay valid; format v2 and the 48-byte runtime material layout are
unchanged. The renderer copies those flags into its previously unused material
word. Rerun this pass when a normal bake replaces the files; legacy files without
the marker retain scalar transmission. Encoder intermediates and packing reports
are under `out/t13/optics/`, not runtime source images.

T42 species textures: `hemlock/spruce/fir/red_cypress/hinoki/taiwania/pine_two/pine_five/areca` each have their own `<species>_bark`, and `red_cypress/hinoki/taiwania/pine_two/pine_five/areca` their own single-specimen `<species>_leaf` (hemlock/spruce/fir keep their `_twig`). Codex built-in image_gen originals and prompts: `source/`, `species-prompts.json`; processed by `tools/prepare_species_textures.py` (leaf luminance calibrated to the shared cell it replaces; no upsampling).
