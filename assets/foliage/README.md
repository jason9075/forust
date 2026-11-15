# T11 close foliage materials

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
albedo vein relief, not photometric measurements. Normals use OpenGL +Y.
RGB padding extends below transparent edges. Baker filtering uses linear
premultiplied RGB and coverage-preserving alpha on an unscaled mip chain.
The last few texels of any mip have unavoidable discrete coverage quantization.

Bark: red-brown vertical-fissured cypress, grey-brown hemlock and dark wet log
variants derive from the saved bark original. Every linear RGB channel is
bounded to 0.05–0.2; `quality.json` records actual values. Maps cover 1×1 m.
Fallen logs retain their source shape and have a separate irregular moss subset.

Reproduce through `tools/capped -- python3 tools/prepare_close_foliage.py`, then
`tools/capped -- python3 tools/gen_t11_assets.py` and
`python3 tools/tune_t11_habitats.py`. Generate before baking; do not mutate
sources while a bake is running. The generated sources live in `assets/close/`.

Botanical shape references: the project's `~/Pictures/taiwan_mountain/`, the
saved official photos under `out/t10-a/references/`, the Forestry Agency's
[Taiwan red cypress description](https://taiwanwood.forest.gov.tw/zh-tw/news/77/),
and Yushan National Park's [vegetation](https://www.ysnp.gov.tw/StaticPage/Plant)
and [arrow bamboo](https://www.ysnp.gov.tw/Child/StaticPage/PK005) pages. These
assets are representative procedural forms, not measured botanical scans.
