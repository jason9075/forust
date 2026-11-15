#!/usr/bin/env python3
"""Build small Z-up metre-scale understory USDZs; run through tools/capped.

Reuse gen_tree's geometry, materials and deterministic dependency packaging.
Only leaf prototypes are instanced; the expanded LOD0 budget is checked too.
No renderer contract changes. These are visual forms, not botanical species IDs.
"""
import argparse
import json
import math
import os
from pathlib import Path
import random

import numpy as np
from PIL import Image
from pxr import Gf, Sdf, Usd, UsdGeom, Vt

from gen_tree import Geometry, branch, deterministic_package, frond_rotation, leaf_geometry, material


def generate(form, out):
    out.mkdir(parents=True, exist_ok=True)
    name = 'floor_' + form
    path = out / (name + '.usda')
    stage = Usd.Stage.CreateNew(str(path))
    root = UsdGeom.Xform.Define(stage, '/Tree')
    stage.SetDefaultPrim(root.GetPrim())
    UsdGeom.SetStageUpAxis(stage, 'Z')
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    rng = random.Random(9075)
    if form == 'feather_fern':
        # Keep the continuous curved fronds; a 2k whole simplification breaks pinnae.
        root.GetPrim().CreateAttribute('forest:wholeLodMinimumTriangles', Sdf.ValueTypeNames.Int).Set(2000)
    repo = Path(__file__).resolve().parent.parent

    def relative(file):
        return Path(os.path.relpath(file, out)).as_posix()

    atlas = repo / 'assets/trees/textures'
    body = Geometry()
    stem = material(stage, 'Stem', {}, (.14, .10, .045), .90)
    prototypes, counts, positions, rotations, scales, indices = [], [], [], [], [], []
    if form == 'moss_rock':
        ground = repo / 'assets/ground'
        maps = {'base_color': relative(ground / 'moss-base.png'),
                'roughness': relative(ground / 'moss-roughness.png')}
        moss = material(stage, 'Moss', maps, (1, 1, 1), .94)
        # Closed irregular rounded rock, 0.85 m across, sitting at z=0.
        rings, sides = 18, 36
        for i in range(rings + 1):
            theta = math.pi * i / rings
            for j in range(sides + 1):
                phi = 2 * math.pi * j / sides
                noise = 1 + (.08 * math.sin(3*phi + .7) + .05 * math.cos(7*phi + theta*4)) * math.sin(theta)**2
                x = .43 * math.sin(theta) * math.cos(phi) * noise
                y = .32 * math.sin(theta) * math.sin(phi) * noise
                z = .23 * (1 + math.cos(theta)) * noise
                body.points.append((x, y, z))
                n = np.array([x/.43**2, y/.32**2, (z-.23)/.23**2])
                n /= max(np.linalg.norm(n), 1e-8)
                body.normals.append(tuple(n))
                # Arc-length UVs preserve moss scale along steep sides too.
                body.uvs.append((phi*.38/2, theta*.29/2))
        for i in range(rings):
            for j in range(sides):
                a = i*(sides+1)+j
                b = a+sides+1
                if i != 0:
                    body.indices.extend([a, b, a+1])
                if i != rings-1:
                    body.indices.extend([a+1, b, b+1])
        # Exposed dark stone below the moss cap; no projected vertical streaks.
        bare = Geometry()
        bare.points, bare.normals, bare.uvs = body.points, body.normals, body.uvs
        cap_indices, bare_indices = [], []
        for triangle in np.array(body.indices).reshape(-1, 3):
            target = cap_indices if np.mean([body.points[i][2] for i in triangle]) > .12 else bare_indices
            target.extend(int(i) for i in triangle)
        body.indices, bare.indices = cap_indices, bare_indices
        proto = UsdGeom.Xform.Define(stage, '/Tree/Rocks/Prototypes/Rock')
        body.mesh(stage, '/Tree/Rocks/Prototypes/Rock/Moss', moss)
        stone = material(stage, 'Stone', {}, (.085, .077, .062), .91)
        bare.mesh(stage, '/Tree/Rocks/Prototypes/Rock/Stone', stone)
        body.indices = cap_indices + bare_indices
        instancer = UsdGeom.PointInstancer.Define(stage, '/Tree/Rocks')
        instancer.CreatePrototypesRel().SetTargets([proto.GetPath()])
        instancer.CreateProtoIndicesAttr([0])
        instancer.CreatePositionsAttr(Vt.Vec3fArray([Gf.Vec3f(0)]))
    else:
        fern = form == 'feather_fern'
        filename = 'fern_frond' if fern else 'leaves_mature'
        leaf = material(stage, 'Leaves', {'base_color': relative(atlas / (filename+'_basecolor.png'))}, (1, 1, 1), .86, leaf=True)
        with Image.open(atlas / (filename+'_basecolor.png')) as image:
            alpha = np.array(image.getchannel('A'))
        if fern:
            g = leaf_geometry((0, 0, 1, 1), fern=True, alpha=alpha, detail=16)
            # Scale the existing 2 m frond geometry to a 0.55 m forest-floor frond.
            g.points = [tuple(np.array(p)*.275) for p in g.points]
            g.cards = []  # Curved fronds must not be flattened to broadleaf quads.
        else:
            g = leaf_geometry((0, 0, .5, .5), width=.26, alpha=alpha, detail=6)
        prototype = g.mesh(stage, '/Tree/Leaves/Prototypes/Leaf', leaf)
        prototypes.append(prototype.GetPath())
        counts.append(len(g.indices)//3)
        if fern:
            for i in range(11):
                angle = 2*math.pi*i/11 + rng.uniform(-.1, .1)
                positions.append(Gf.Vec3f(.025*math.cos(angle), .025*math.sin(angle), .20))
                rotations.append(frond_rotation(math.degrees(angle), rng.uniform(-8, 18)))
                scales.append(Gf.Vec3f(rng.uniform(.8, 1.05)))
                indices.append(0)
            branch(body, [0, 0, 0], [0, 0, .22], .016, rng, sides=8)
        else:
            # Slender juvenile with alternating leafy branch tips, 0.65–0.8 m tall.
            branch(body, [0, 0, 0], [.025, -.015, .64], .009, rng, sides=8)
            for i in range(9):
                angle = i * 2.39996
                z = .18 + i*.055
                end = [math.cos(angle)*(.19-i*.012), math.sin(angle)*(.19-i*.012), z+.035]
                branch(body, [.025*z/.64, -.015*z/.64, z], end, .0025, rng, sides=5)
                positions.append(Gf.Vec3f(*end))
                rotations.append(Gf.Quath(Gf.Rotation(Gf.Vec3d(0, 0, 1), math.degrees(angle)).GetQuat()))
                scales.append(Gf.Vec3f(rng.uniform(.8, 1.05)))
                indices.append(0)
        body.mesh(stage, '/Tree/Stems', stem)
        instancer = UsdGeom.PointInstancer.Define(stage, '/Tree/Leaves')
        instancer.CreatePrototypesRel().SetTargets(prototypes)
        instancer.CreateProtoIndicesAttr(indices)
        instancer.CreatePositionsAttr(Vt.Vec3fArray(positions))
        instancer.CreateOrientationsAttr(Vt.QuathArray(rotations))
        instancer.CreateScalesAttr(Vt.Vec3fArray(scales))
    expanded = len(body.indices)//3 + sum(counts[i] for i in indices)
    if expanded > 20000:
        raise ValueError(f'{name}: expanded LOD0 {expanded} exceeds 20k')
    root.GetPrim().SetCustomData({'expandedTriangles': expanded, 'seed': 9075,
                                  'description': 'Taiwan forest-floor visual form; native metre scale'})
    stage.GetRootLayer().Save()
    deterministic_package(path, out / (name+'.usdz'))
    report = {'id': name, 'expanded_triangles': expanded,
              'unique_triangles': len(body.indices)//3+sum(counts),
              'instances': len(indices) if form != 'moss_rock' else 1}
    path.with_suffix('.json').write_text(json.dumps(report, indent=2)+'\n')
    print(report)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, default=Path('assets/forest-floor'))
    parser.add_argument('--form', choices=['seedling', 'feather_fern', 'moss_rock', 'all'], default='all')
    args = parser.parse_args()
    for form in (['seedling', 'feather_fern', 'moss_rock'] if args.form == 'all' else [args.form]):
        generate(form, args.out)
