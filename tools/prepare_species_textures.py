#!/usr/bin/env python3
"""T42: per-species foliage and bark textures for the montane conifers and areca.

Run from the repo root through tools/capped. Sources are built-in image_gen
outputs (prompts in assets/foliage/species-prompts.json, originals in
assets/foliage/source/). Like prepare_close_foliage.py this never upsamples.

Foliage albedo is calibrated to the mean linear luminance of the shared atlas
cell it replaces, so scene exposure and canopy tone stay where T12 put them;
only the species' own shape, hue and detail change. Bark is calibrated to a
per-species mean albedo and its borders are cross-faded so the 1 m tile wraps.
"""
import json
from pathlib import Path

import numpy as np
from PIL import Image
from scipy.ndimage import distance_transform_edt, label

from prepare_close_foliage import ROOT, pbr
from prepare_tree_bark import linear, srgb

LUMA = np.array([.2126, .7152, .0722])
# Species foliage -> the shared atlas cell it replaces (luminance reference).
FOLIAGE = {
    'red_cypress_leaf': ('scale_fern', 1), 'hinoki_leaf': ('scale_fern', 1),
    'taiwania_leaf': ('scale_fern', 0), 'pine_two_leaf': ('needles', 2),
    'pine_five_leaf': ('needles', 3), 'areca_leaf': ('understory', 3),
}
# Mean linear albedo targets: red cypress and taiwania read warmer and a
# little brighter than the grey-plated hemlock/pines; areca is pale grey-green.
BARK = {
    'hemlock_bark': .095, 'spruce_bark': .095, 'fir_bark': .11, 'red_cypress_bark': .105,
    'hinoki_bark': .10, 'taiwania_bark': .105, 'pine_two_bark': .085, 'pine_five_bark': .10,
    'areca_bark': .15,
}


def reference_luminance(atlas, cell, quality):
    pixels = np.asarray(Image.open(ROOT/(atlas+'-base.png')).convert('RGBA'), dtype=float)/255
    x0, y0, x1, y1 = next(u['bbox'] for u in quality['units'][atlas] if u['cell'] == cell)
    region = pixels[y0:y1, x0:x1]
    opaque = region[:, :, 3] > .9
    return float((linear(region[:, :, :3])[opaque]@LUMA).mean())


def cutout(image):
    """RGBA with real alpha; keys out a flat backdrop if image_gen returned none."""
    pixels = np.asarray(image.convert('RGBA')).copy()
    if (pixels[:, :, 3] < 250).mean() > .02:
        return pixels
    rgb = pixels[:, :, :3].astype(float)
    corners = np.concatenate([rgb[:8, :8].reshape(-1, 3), rgb[-8:, -8:].reshape(-1, 3),
                              rgb[:8, -8:].reshape(-1, 3), rgb[-8:, :8].reshape(-1, 3)])
    distance = np.linalg.norm(rgb-np.median(corners, axis=0), axis=-1)
    pixels[:, :, 3] = np.uint8(np.clip((distance-18)/22, 0, 1)*255)
    return pixels


def foliage(name, quality):
    image = Image.open(ROOT/'source'/(name+'.png'))
    n = image.width
    cell = cutout(image)
    a = cell[:, :, 3].copy()
    labels, _ = label(a >= 128)
    counts = np.bincount(labels.ravel())
    counts[0] = 0
    a[labels != int(counts.argmax())] = 0
    cell[:, :, 3] = a
    specimen = Image.fromarray(cell)
    specimen = specimen.crop(specimen.getbbox())
    factor = min((n-32)/specimen.width, (n-32)/specimen.height, 1.)
    specimen = specimen.resize((round(specimen.width*factor), round(specimen.height*factor)), Image.Resampling.LANCZOS)
    assert max(specimen.size) >= 256, (name, specimen.size)
    result = Image.new('RGBA', (n, n))
    px, py = (n-specimen.width)//2, n-16-specimen.height
    result.paste(specimen, (px, py))
    pixels = np.array(result)
    a = pixels[:, :, 3]
    rgb = pixels[:, :, :3].astype(float)/255
    # Same fringe repair and colour dilation as prepare_close_foliage.py.
    valid = (a > 230) & (rgb[:, :, 1] < rgb[:, :, 0]*4+.1)
    _, nearest = distance_transform_edt(~valid, return_indices=True)
    rgb[~valid] = rgb[tuple(nearest[:, ~valid])]
    dist, near = distance_transform_edt(a == 0, return_indices=True)
    pad = (a == 0) & (dist <= 12)
    rgb[pad] = rgb[tuple(near[:, pad])]
    rgb[(a == 0) & ~pad] = 0
    atlas, ref_cell = FOLIAGE[name]
    target = reference_luminance(atlas, ref_cell, quality)
    colour = linear(rgb)
    current = float((colour[a > 230]@LUMA).mean())
    colour = np.clip(colour*target/current, 0, 1)
    pbr(name, srgb(colour), a)
    quality['source_resolution'][name] = [n, n]
    quality['units'][name] = [{'cell': 0, 'native_long_edge_texels': max(specimen.size),
                               'bbox': [px, py, px+specimen.width, py+specimen.height]}]
    return {'long_edge_texels': max(specimen.size), 'mean_linear_luminance': target}


def bark(name, target, quality):
    source = linear(np.asarray(Image.open(ROOT/'source'/(name+'.png')).convert('RGB'), dtype=float)/255)
    rgb = source*target/float((source@LUMA).mean())
    rgb = np.clip(rgb, .025, .30)
    for axis in [0, 1]:
        for i in range(40):
            a = [slice(None)]*3
            b = a.copy()
            a[axis] = i
            b[axis] = -1-i
            delta = (rgb[tuple(b)]-rgb[tuple(a)])*.5*(1-i/40)**2
            rgb[tuple(a)] += delta
            rgb[tuple(b)] -= delta
    pbr(name, srgb(rgb))
    decoded = linear(np.asarray(Image.open(ROOT/(name+'-base.png')), dtype=float)/255)
    quality['bark'][name] = {'linear_channel_range': [float(decoded.min()), float(decoded.max())],
                             'mean_linear_rgb': decoded.mean(axis=(0, 1)).tolist(), 'tile_m': [1, 1]}
    return quality['bark'][name]


def main():
    quality = json.loads((ROOT/'quality.json').read_text())
    report = {name: foliage(name, quality) for name in FOLIAGE}
    report.update({name: bark(name, target, quality) for name, target in BARK.items()})
    (ROOT/'quality.json').write_text(json.dumps(quality, indent=2)+'\n')
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
