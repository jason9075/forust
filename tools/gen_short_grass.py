#!/usr/bin/env python3
"""Build two Z-up metre-scale Taiwan trail grasses from a shared blade atlas."""
import argparse
import math
import random
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image
from pxr import Sdf, Usd, UsdGeom, UsdShade, UsdUtils

from prepare_ground_maps import material

DEST = Path(__file__).resolve().parents[1] / 'assets/close'
ATLAS = DEST / 'short_grass_atlas.png'


def prepare_atlas(scan):
    """Straighten each isolated leaf onto its UV strip; the mesh supplies curvature."""
    rgb = np.asarray(Image.open(scan).convert('RGB'), dtype=np.int16)
    mask = rgb[:, :, 1] > rgb[:, :, 2] + 15
    atlas = np.empty((512, 256, 4), dtype=np.uint8)
    for i, section in enumerate(np.array_split(mask, 4, axis=1)):
        rows = np.flatnonzero(section.any(axis=1))
        for y, row in enumerate(np.linspace(rows[0], rows[-1], 512).astype(int)):
            xs = np.flatnonzero(section[row])
            colors = rgb[row, xs + i * section.shape[1]]
            # Extend edge RGB under transparent pixels for filtered distant mips.
            sample = np.linspace(-0.08, 1.08, 64) * (len(xs) - 1)
            strip = atlas[y, i * 64:(i + 1) * 64]
            strip[:, :3] = colors[np.clip(sample.round().astype(int), 0, len(xs) - 1)]
            strip[:, 3] = np.clip(np.minimum(np.arange(64)-3, 60-np.arange(64)), 0, 1)*255
    Image.fromarray(atlas).save(ATLAS)


def build(name, seed, shoots, height, spread, width):
    rng = random.Random(seed)
    points, uvs, indices = [], [], []
    for shoot in range(shoots):
        bearing = shoot * 2.4
        offset = spread * 0.28 * math.sqrt(shoot / shoots)
        root_x, root_y = offset * math.cos(bearing), offset * math.sin(bearing)
        for leaf in range(6):
            angle = bearing + leaf * 2.4 + rng.uniform(-0.35, 0.35)
            dx, dy = math.cos(angle), math.sin(angle)
            length = height * rng.uniform(0.74, 1.0)
            reach = spread * rng.uniform(0.55, 1.2)
            droop = rng.uniform(0.12, 0.55)
            blade_width = width * rng.uniform(0.7, 1.2)
            tile = rng.randrange(4)
            base = len(points)
            for j in range(6):
                t = j / 5
                # Curved basal sheath opens into a folded blade, tapering at its tip.
                radius = reach * t ** 1.65
                z = length * (1.85*t - (0.85+droop)*t*t)
                half = blade_width * (0.24 + math.sin(math.pi*t)**0.8 * 0.76) / 2
                if j == 5:
                    half *= 0.07
                for k in (-1, 0, 1):
                    points.append((root_x + dx*radius - dy*k*half,
                                   root_y + dy*radius + dx*k*half,
                                   z + (1-abs(k))*half*0.38))
                    uvs.append(((tile + (k+1)*0.48 + 0.02)/4, 0.001 + 0.998*t))
                if j:
                    for k in (0, 1):
                        a = base + (j-1)*3 + k
                        indices.extend((a, a+3, a+1, a+1, a+3, a+4))

    with tempfile.TemporaryDirectory(dir=DEST) as tmp:
        folder = Path(tmp)
        (folder / ATLAS.name).write_bytes(ATLAS.read_bytes())
        path = folder / (name + '.usda')
        stage = Usd.Stage.CreateNew(str(path))
        root = UsdGeom.Xform.Define(stage, '/Grass')
        stage.SetDefaultPrim(root.GetPrim())
        UsdGeom.SetStageUpAxis(stage, 'Z')
        UsdGeom.SetStageMetersPerUnit(stage, 1)
        mesh = UsdGeom.Mesh.Define(stage, '/Grass/leaf_mesh')
        mesh.CreatePointsAttr(points)
        mesh.CreateFaceVertexCountsAttr([3] * (len(indices)//3))
        mesh.CreateFaceVertexIndicesAttr(indices)
        mesh.CreateDoubleSidedAttr(True)
        mesh.CreateSubdivisionSchemeAttr('none')
        UsdGeom.PrimvarsAPI(mesh).CreatePrimvar(
            'st', Sdf.ValueTypeNames.TexCoord2fArray, 'vertex').Set(uvs)
        mat, _ = material(stage, '/Grass', name, ATLAS.name, 0.84, cutout=True)
        UsdShade.MaterialBindingAPI.Apply(mesh.GetPrim()).Bind(mat)
        stage.GetRootLayer().Save()
        packed = folder / (name + '.usdz')
        if not UsdUtils.CreateNewUsdzPackage(Sdf.AssetPath(str(path)), str(packed)):
            raise RuntimeError(f'Could not package {name}')
        packed.replace(DEST / packed.name)
    print(name, len(indices)//3, 'triangles, height', max(p[2] for p in points))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--scan', type=Path, help='optional original four-blade magenta scan')
    args = parser.parse_args()
    if args.scan:
        prepare_atlas(args.scan)
    build('short_grass_carpet', 31, 4, 0.145, 0.15, 0.013)
    build('short_grass_shade', 74, 3, 0.225, 0.125, 0.020)
