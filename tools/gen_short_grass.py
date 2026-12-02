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
            # The scan is backlit. Keep veins and tips lighter than the shaded sheath.
            illumination = 0.62 + 0.18 * (1 - y / 511)
            blade = (colors[np.clip(sample.round().astype(int), 0, len(xs) - 1)]
                     * illumination * [0.77, 0.92, 0.91])
            # Pull the backlit yellows toward a cooler forest-floor green while
            # retaining the scan's local vein contrast and a narrow dry tip.
            gray = blade @ [0.2126, 0.7152, 0.0722]
            body = (0.65 * blade + 0.35 * gray[:, None]) * [0.58, 0.76, 1.05]
            dry_tip = max(0.0, 1.0 - y / 32)
            strip[:, :3] = body * (1 - dry_tip) + 0.82 * blade * dry_tip
            strip[:, 3] = np.clip(np.minimum(np.arange(64)-3, 60-np.arange(64)), 0, 1)*255
    Image.fromarray(atlas).save(ATLAS)


def build(name, seed, shoots, height, spread, width):
    rng = random.Random(seed)
    points, uvs, indices = [], [], []
    # A short, irregular runner carries several crowns per scattered instance.
    # Offshoots leave bare pockets of litter between the taller central tufts.
    for shoot in range(shoots):
        along = 2 * shoot / (shoots - 1) - 1
        root_x = spread * (along * 1.12 + rng.uniform(-0.12, 0.12))
        root_y = spread * (0.60 * math.sin(4.5 * along) + rng.uniform(-0.58, 0.58))
        crown = 1.0 - 0.30 * abs(along) + rng.uniform(-0.08, 0.03)
        bearing = rng.random() * math.tau
        for leaf in range(7):
            angle = bearing + leaf * 2.4 + rng.uniform(-0.27, 0.27)
            dx, dy = math.cos(angle), math.sin(angle)
            length = height * crown * rng.uniform(0.56, 1.0)
            reach = spread * crown * rng.uniform(0.46, 1.03)
            twist = rng.uniform(-0.25, 0.25) * reach
            blade_width = width * rng.uniform(0.65, 1.15)
            tile = rng.randrange(4)
            base = len(points)
            # Four pairs along the basal sheath and arch, with a single pointed tip.
            droop = rng.uniform(0.42, 0.91)
            for t, radius, rise, breadth in ((0, 0, 0, 0.19), (0.29, 0.13, 0.62, 0.85),
                                             (0.58, 0.40, 0.97, 1), (0.80, 0.70, 1, 0.63),
                                             (1, 1, droop, 0)):
                center_x = root_x + dx * radius * reach - dy * twist * t*t
                center_y = root_y + dy * radius * reach + dx * twist * t*t
                for side in ((-1, 1) if breadth else (0,)):
                    offset = side * breadth * blade_width / 2
                    points.append((center_x - dy * offset, center_y + dx * offset,
                                   rise * length + offset * (t - 0.35)))
                    uvs.append(((tile + 0.5 + side * 0.41) / 4, 0.001 + 0.998*t))
            indices.extend(base + index for index in (0, 2, 1, 1, 2, 3, 2, 4, 3,
                                                      3, 4, 5, 4, 6, 5, 5, 6, 7, 6, 8, 7))

    with tempfile.TemporaryDirectory(dir=DEST) as tmp:
        folder = Path(tmp)
        # The master keeps the cutout for reuse. These tapered meshes only sample
        # blade interiors, so their packaged diffuse map has no transparent pixels.
        with Image.open(ATLAS) as atlas:
            atlas.convert('RGB').save(folder / ATLAS.name)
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
        # Tapered triangles describe the full silhouette. Sample inside each blade
        # to allow the opaque vegetation and shadow passes to skip alpha testing.
        mat, surface = material(stage, '/Grass', name, ATLAS.name, 0.84)
        surface.CreateInput('opacityThreshold', Sdf.ValueTypeNames.Float).Set(0.5)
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
    build('short_grass_carpet', 31, 7, 0.202, 0.245, 0.018)
    build('short_grass_shade', 74, 6, 0.249, 0.205, 0.024)
