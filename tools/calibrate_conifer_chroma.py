#!/usr/bin/env python3
"""T47: match conifer needle/scale-leaf texture chroma to the shared canopy base.

Far crowns (spray cards past closeup, voxels, terrain canopy) take their hue from
CANOPY_ALBEDO in common_types.wgsl and only their luminance detail from these
textures; near geometry uses the texture colour directly. If the textures are a
different hue the tree shifts colour across the LOD hand-off. This scales the
green (needle) texels so their mean R/G and B/G equal CANOPY_ALBEDO's, keeping
each texel's luminance; twig/bark texels are left alone. The species hue
(`conifer_hue` in species.rs) is applied on top of both at runtime.

Idempotent: the gain is computed toward the target, so a rerun is a no-op.
Run from the repo root: PYTHONPATH=tools python3 tools/calibrate_conifer_chroma.py
"""
import re
from pathlib import Path

import numpy as np
from PIL import Image

from prepare_tree_bark import linear, srgb

ROOT = Path('assets/foliage')
TEXTURES = ['fir_twig', 'hemlock_twig', 'spruce_twig', 'needles', 'pine_two_leaf',
            'pine_five_leaf', 'taiwania_leaf', 'hinoki_leaf', 'red_cypress_leaf']
LUMA = np.array([.2126, .7152, .0722])


def canopy_albedo():
    src = Path('crates/forest-render/src/shaders/common_types.wgsl').read_text()
    m = re.search(r'const CANOPY_ALBEDO: vec3<f32> = vec3<f32>\(([^)]*)\);', src)
    return np.array([float(v) for v in m[1].split(',')])


def calibrate(name, target):
    path = ROOT / f'{name}-base.png'
    im = np.asarray(Image.open(path).convert('RGBA'))
    rgb, a = linear(im[..., :3] / 255.), im[..., 3]
    needle = (a > 200) & (rgb[..., 1] > rgb[..., 0] * 1.05)
    mean = rgb[needle].mean(axis=0)
    gain = np.array([target[0] / target[1] * mean[1] / mean[0], 1., target[2] / target[1] * mean[1] / mean[2]])
    shifted = rgb * gain
    # Keep each texel's luminance.
    shifted *= ((rgb @ LUMA) / np.maximum(shifted @ LUMA, 1e-6))[..., None]
    out = np.where(needle[..., None], np.clip(shifted, 0, 1), rgb)
    Image.fromarray(np.dstack([np.uint8(np.rint(srgb(out) * 255)), a])).save(path)
    after = out[needle].mean(axis=0)
    return mean.round(4).tolist(), after.round(4).tolist(), gain.round(3).tolist()


def main():
    target = canopy_albedo()
    for name in TEXTURES:
        before, after, gain = calibrate(name, target)
        print(f'{name:18s} needle mean {before} -> {after} gain {gain}')


if __name__ == '__main__':
    main()
