#!/usr/bin/env python3
"""T44: far-view terrain materials (meadow, alpine bamboo grass, cliff rock, scree).

Run from the repo root through tools/capped:

    PYTHONPATH=tools tools/capped -- python3 tools/prepare_far_ground.py

Sources are built-in image_gen outputs (prompts in assets/far-ground/prompts.json,
originals in assets/far-ground/source/). Each is flattened (large-scale lighting
removed), made to wrap with an offset cross-fade, resampled to the baker's 2048²,
and calibrated to the mean linear albedo the procedural terrain already used for
that surface, so only detail changes, not the tone of the landscape. Height is a
luminance heuristic for a gentle normal, not measured relief.
"""
import json
from pathlib import Path

import numpy as np
from PIL import Image
from pxr import Sdf, Usd, UsdGeom, UsdShade
from scipy.ndimage import gaussian_filter

from prepare_tree_bark import linear, srgb
from prepare_ground_maps import material

ROOT = Path('assets/far-ground')
TILE_M = 32.0
HEIGHT_M = 0.6
LUMA = np.array([.2126, .7152, .0722])
# name -> (mean linear albedo RGB, roughness). Meadow and bamboo match the
# shader's sward / bamboo_col means (Miscanthus a little yellower); rock and
# scree keep the alpine zone's warm ZONE_GROUND_5 tone. Per-channel, so the generated
# photographs keep their detail but not their own white balance.
LAYERS = {
    'meadow': ((.058, .092, .021), .92),
    'bamboo': ((.100, .128, .030), .90),
    'rock': ((.180, .180, .170), .80),
    'scree': ((.130, .124, .106), .85),
}


def flatten(rgb):
    """Divide out lighting gradients wider than ~1/6 of the tile."""
    lum = rgb@LUMA
    low = gaussian_filter(lum, rgb.shape[0]/6, mode='wrap')
    return rgb*(lum.mean()/np.maximum(low, 1e-4))[..., None]


def wrap(rgb, band=.18):
    """Offset cross-fade: near the borders, blend in the half-tile-rolled copy, whose
    own borders are the original's continuous interior, so both axes wrap."""
    n = rgb.shape[0]
    t = np.minimum(np.arange(n), n-1-np.arange(n))/(n*band)
    w1 = np.clip(t, 0, 1)
    w = np.minimum(w1[:, None], w1[None, :])
    w = w*w*(3-2*w)
    rolled = np.roll(rgb, (n//2, n//2), axis=(0, 1))
    return rgb*w[..., None]+rolled*(1-w[..., None])


def prepare(name, target, roughness):
    image = Image.open(ROOT/'source'/(name+'.png')).convert('RGB').resize((2048, 2048), Image.Resampling.LANCZOS)
    rgb = linear(np.asarray(image, dtype=float)/255)
    rgb = wrap(flatten(rgb))
    rgb = rgb*np.array(target)/rgb.reshape(-1, 3).mean(axis=0)
    rgb = np.clip(rgb, 0, 1)
    big = Image.fromarray(np.uint8(np.round(srgb(rgb)*255)))
    big.save(ROOT/f'{name}-base.png')
    lum = linear(np.asarray(big, dtype=float)/255)@LUMA
    lum = gaussian_filter(lum, 1.5, mode='wrap')
    lo, hi = np.percentile(lum, [2, 98])
    height = np.clip((lum-lo)/max(hi-lo, 1e-3), 0, 1)
    Image.fromarray(np.uint8(height*255)).save(ROOT/f'{name}-height.png')
    texel = TILE_M/2048
    dx = (np.roll(height, -1, 1)-np.roll(height, 1, 1))*HEIGHT_M/(2*texel)
    dy = (np.roll(height, -1, 0)-np.roll(height, 1, 0))*HEIGHT_M/(2*texel)
    normal = np.stack([-dx, -dy, np.ones_like(dx)], axis=-1)
    normal /= np.linalg.norm(normal, axis=-1, keepdims=True)
    Image.fromarray(np.uint8(np.clip(normal*.5+.5, 0, 1)*255)).save(ROOT/f'{name}-normal.png')
    rough = np.clip(roughness+(height-.5)*.1, 0, 1)
    Image.fromarray(np.uint8(rough*255)).save(ROOT/f'{name}-roughness.png')
    stage = Usd.Stage.CreateNew(str(ROOT/f'{name}.usda'))
    root = UsdGeom.Xform.Define(stage, '/Ground')
    stage.SetDefaultPrim(root.GetPrim())
    UsdGeom.SetStageUpAxis(stage, 'Z')
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    stage.GetRootLayer().customLayerData = {
        'tileWidthM': TILE_M, 'tileHeightM': TILE_M, 'heightScaleM': HEIGHT_M,
        'heightMethod': 'luminance heuristic, not measured relief',
    }
    _, surf = material(stage, '/Ground', name, f'{name}-base.png', roughness, f'{name}-normal.png', f'{name}-height.png')
    tex = UsdShade.Shader.Define(stage, '/Ground/Material/Roughness')
    tex.CreateIdAttr('UsdUVTexture')
    tex.CreateInput('file', Sdf.ValueTypeNames.Asset).Set(Sdf.AssetPath(f'{name}-roughness.png'))
    tex.CreateInput('sourceColorSpace', Sdf.ValueTypeNames.Token).Set('raw')
    for wrap_input in ['wrapS', 'wrapT']:
        tex.CreateInput(wrap_input, Sdf.ValueTypeNames.Token).Set('repeat')
    tex.CreateInput('st', Sdf.ValueTypeNames.Float2).ConnectToSource(
        UsdShade.Shader.Get(stage, '/Ground/Material/ST').ConnectableAPI(), 'result')
    surf.GetInput('roughness').ConnectToSource(tex.ConnectableAPI(), 'r')
    stage.GetRootLayer().Save()
    arr = np.asarray(big, dtype=float)
    return {'mean_linear_rgb': (linear(arr/255)).mean(axis=(0, 1)).round(4).tolist(),
            'x_seam': float(np.abs(arr[:, 0]-arr[:, -1]).mean()), 'y_seam': float(np.abs(arr[0]-arr[-1]).mean()),
            'interior': float(np.abs(np.diff(arr, axis=0)).mean())}


def main():
    (ROOT/'layers.json').write_text(json.dumps(list(LAYERS))+'\n')
    report = {name: prepare(name, *spec) for name, spec in LAYERS.items()}
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
