# Far-view terrain materials (T44)

Four tileable materials for terrain seen from tens of metres to kilometres:
`meadow` (mid-elevation Miscanthus grassland), `bamboo` (Yushania dwarf bamboo
grassland above ~2300 m), `rock` (slate/schist cliff face) and `scree` (slate
talus). Before T44 these surfaces were procedural noise only, which read as
smooth colour blobs and contour-like bands on cliffs.

- `source/*.png`: built-in `image_gen` outputs (codex-alice, gpt-6.1-sol),
  1254², 2026-11-23. Prompts in `prompts.json`. Generated appearance, not scans.
- `tools/prepare_far_ground.py` flattens large-scale lighting, wraps the tile
  with an offset cross-fade, resamples to the baker's 2048², calibrates each
  channel to the mean albedo the procedural terrain already used (so only the
  detail changes, not the landscape tone), and derives a gentle luminance
  height / normal and roughness. It writes the four `.usda` materials and
  `layers.json` (the layer order for `tools/extract_ground.py`).
- One repeat is 32 m (USD `tileWidthM`); the terrain shader scales layers by
  `FAR_SCALE` (meadow / bamboo 24 m, rock 32 m, scree 12.8 m).

Rebuild:

```sh
PYTHONPATH=tools tools/capped -- python3 tools/prepare_far_ground.py
tools/capped -- target/release/forest-bake ground --source assets/far-ground --out baked/far-ground.fground
```

Without `baked/far-ground.fground` the renderer keeps the procedural surfaces.
