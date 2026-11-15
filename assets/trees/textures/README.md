# T8 generated subtropical tree textures

Created with the built-in `image_gen` tool (2026-11-15). Exact generation and
refinement prompts are in `prompts.json`. The `*-generated.png` files retain the
selected original outputs (1254²); delivered maps are explicitly resampled to
2048². They are generated appearances rather than measured scans.

## Files and material inputs

| Family | Delivered maps | Color space |
| --- | --- | --- |
| `bark_smooth` / `bark_mossy` | `_basecolor.png`, `_height.png`, `_normal.png`, `_roughness.png` | basecolor sRGB; others raw |
| `bark_moss_lichen_mask.png` | R=moss, G=lichen, B=max(R,G) | raw |
| `leaves_mature` / `leaves_young` | `_basecolor.png`, `_normal.png`, `_transmission.png` | basecolor/transmission sRGB; normal raw |
| `fern_frond` | `_basecolor.png`, `_normal.png`, `_transmission.png` | basecolor/transmission sRGB; normal raw |

Foliage maps are straight-alpha RGBA with identical alpha across all three maps.
The native imagegen alpha is preserved. Resampling uses premultiplied alpha;
transparent RGB is then dilated independently inside each atlas cell to avoid
black/white fringes in BC mip filtering. Use alpha test cutoff **0.5**. Do not
apply premultiplied blending to these delivered straight-alpha textures.

Bind basecolor RGB to `UsdPreviewSurface.diffuseColor`, and the same texture's A
to opacity. With textures bound, keep diffuseColor factors **(1,1,1)**, including
bark and fern, and use leaf/foliage material names and double-sided meshes.
Normal RGB is encoded XYZ in [0,1]; `UsdUVTexture` scale=(2,2,2,1),
bias=(-1,-1,-1,0), sourceColorSpace=raw. OpenGL tangent +Y follows increasing v.
The normal map does not replace geometric bends in crossed cluster cards.

Transmission is a non-emissive backlight **tint**, not a measured transmittance
coefficient and not emission. The present baker does not import this additional
map; retain it as a USD custom material input for future shading. Roughness of
leaf surfaces may start around 0.45–0.6. No metallic contribution.

Bark tiles span U=0.5 m circumferentially, V=1 m along the trunk. Repeat wrap;
height is white-high with a total decode range of 0.008 m. Height, roughness and
moss/lichen masks are appearance-derived approximations. Normals are central
height differences with wrapped sampling, not imagegen's guessed normals.

## Atlas layout and direction

`atlas.json` is the machine-readable contract: filenames, cell bounds, safe UV
bounds, alpha coverage, source stem attachment UV and linear foreground RGB mean.
Current engine/extractor UVs address image rows directly: **(0,0) is the PNG top
left, v increases downward**; there is no automatic V flip in the baker.

Both broadleaf atlases have a **2×2** grid, 1024² per cell. IDs are row-major:

| Cell | U | V | Location in PNG |
| --- | --- | --- | --- |
| 0 | 0–0.5 | 0–0.5 | top left |
| 1 | 0.5–1 | 0–0.5 | top right |
| 2 | 0–0.5 | 0.5–1 | bottom left |
| 3 | 0.5–1 | 0.5–1 | bottom right |

Use one cell per 0.4–0.5 m wide, 0.5–0.6 m long cluster card. Each cell contains
one twig with roughly 10–16 small broad leaves, and transparent margins. Mature
and young sets share layout, not silhouettes: keep each set's color/normal/alpha
together. Prefer mostly mature clusters with sparse young flushes.

The stem root lies at the **bottom center** of each cell and tips toward the top.
If geometry parameter t runs from stem root to tip, map V from **vmax to vmin**.
The JSON safe bounds inset each cell by 16 px = 0.0078125 atlas UV. Insets discard
only transparent pixels; do not reinterpret them as a different grid size.
Root attachment UV is supplied when an exact twig-to-branch join is needed.

Fern uses the entire atlas: **one complete bipinnate frond**, stem at bottom,
tip at top. Suggested whole-card dimensions 1.3 m wide × 2 m long, with a bent
centreline; the transparent margins reduce the visible silhouette's dimensions.
For t=0 at trunk and t=1 at frond tip, V decreases from near 1 to near 0. Use the
JSON `attachment_uv` / opaque bounds rather than attaching the pointed tip.

## Reproduce and inspect

These scripts prepare/validate authored assets; they are not runtime PNG loaders.
The generator packages the selected textures into self-contained USDZ.

```sh
tools/capped -- python3 assets/trees/textures/prepare.py all
tools/capped -- python3 assets/trees/textures/validate.py
```

Requires Pillow, NumPy and SciPy. Validation checks 2048² dimensions, matching
alpha, minimum 16 px transparent gutters, no white alpha-tested edge pixels,
quantized unit normals, reasonable linear leaf RGB and mask channel consistency.
Visual boards and numeric results go to `out/t8-textures/`. Inspect alpha on light,
dark and magenta backgrounds, bark 2×3 repeat and all PBR maps; numeric checks do
not substitute for looking at the generated tree and its baked LODs.
