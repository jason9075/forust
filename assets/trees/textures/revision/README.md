# T8 review: dark damp bark

Original `bark_wet_generated.png` was produced with the built-in image_gen tool;
exact prompt and provenance are in `prompts.json`. Original size is 1254²,
explicitly resampled to 2048² by `tools/prepare_tree_bark.py`.

The three albedo variants are calibrated in **linear light**, mean luminance
0.090 / 0.128 / 0.174 (see `calibration.json`), encoded sRGB in PNG. These are
means, not per-pixel clamps: deep fissures stay darker and lichen can be lighter.
They give warm grey-brown / red-brown / mossy grey-green variation, with dark
vertical fissures, larger moss patches and irregular pale lichen. Shared normal
and roughness are approximate luminance derivatives, not scans. Normal source
uses top-left +texture-v; `gen_tree.py` flips Y for USD st in `derived/`.

The script blends opposing border strips into matching periodic edges. Final
2×3 repeated tiles are inspected in `out/t8-revision/bark-tiles.jpg`; both the
original generative image and the deterministic calibration remain reproducible.
A-track original texture files are preserved.

```sh
tools/capped 12 -- python3 tools/prepare_tree_bark.py
tools/capped 12 -- python3 tools/gen_tree.py --bamboo-groves
```
