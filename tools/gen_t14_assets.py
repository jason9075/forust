#!/usr/bin/env python3
"""Nine T14 attachment assets only. Run through tools/capped from repo root.

Native procedural vein maps, no enlargement; existing wet bark/moss are reused.
Sources stay Z-up metres and self-contained. No runtime contract additions.
"""
import hashlib
import json
import math
import os
from pathlib import Path
import random
import tomllib

import numpy as np
from PIL import Image
from pxr import Gf, Sdf, Usd, UsdGeom, UsdShade, Vt

import gen_tree as gt

OUT = Path('assets/attachments')


def textures():
    """Analytic Asplenium vein field at native 1024 x 4096, not an upsample."""
    x = np.linspace(-1, 1, 1024, dtype=np.float32)[None, :]
    t = np.linspace(1, 0, 4096, dtype=np.float32)[:, None]
    vein = np.exp(-((np.mod(t * 105 + np.abs(x) * 1.7, 1) - .5) / .07) ** 2)
    mid = np.exp(-(x / .045) ** 2)
    fine = np.sin(x * 400 + t * 710) * np.sin(t * 1700) * .012
    shade = 1 + .09 * np.cos(t * 18) - .13 * np.abs(x) + fine
    rgb = np.stack([43 * shade + 16 * mid - 5 * vein,
                    83 * shade + 20 * mid - 8 * vein,
                    20 * shade + 6 * mid - 3 * vein], axis=2)
    base = np.concatenate([np.uint8(np.clip(rgb, 0, 255)),
                           np.full((4096, 1024, 1), 255, np.uint8)], axis=2)
    Image.fromarray(base).save(OUT / 'nest-base.png')
    relief = .7 * mid + .09 * vein + fine
    dy, dx = np.gradient(relief)
    normal = np.stack([-dx * 8, dy * 8, np.ones_like(dx)], axis=2)
    normal /= np.linalg.norm(normal, axis=2, keepdims=True)
    Image.fromarray(np.uint8(np.clip(normal * 127.5 + 127.5, 0, 255))).save(OUT / 'nest-normal.png')
    Image.fromarray(np.uint8(np.clip(120 + 32 * vein - 20 * mid + fine * 200, 0, 255))).save(OUT / 'nest-roughness.png')
    Image.fromarray(np.uint8(np.clip(145 - 60 * mid - 25 * vein + fine * 100, 0, 255))).save(OUT / 'nest-transmission.png')


def maps(name):
    if name == 'nest':
        return {key: 'nest-' + suffix + '.png' for key, suffix in
                [('base_color', 'base'), ('normal', 'normal'),
                 ('roughness', 'roughness'), ('transmission', 'transmission')]}
    directory, stem = ('../foliage', 'broad_bark_1') if name == 'bark' else ('../ground', 'moss')
    if name == 'bark':
        # Same T12 tree bark, not an independent differently coloured source.
        stem = 'broad_bark_1'
    return {key: f'{directory}/{stem}-{suffix}.png' for key, suffix in
            [('base_color', 'base'), ('normal', 'normal'), ('roughness', 'roughness')]}


def recalculate(g):
    p = np.array(g.points); tri = np.array(g.indices).reshape(-1, 3)
    n = np.cross(p[tri[:, 1]] - p[tri[:, 0]], p[tri[:, 2]] - p[tri[:, 0]])
    sums = np.zeros_like(p)
    for corner in range(3):
        np.add.at(sums, tri[:, corner], n)
    sums /= np.maximum(np.linalg.norm(sums, axis=1, keepdims=True), 1e-12)
    g.normals = [tuple(v) for v in sums]


def blade(length, width, rise, phase=0):
    g = gt.Geometry()
    t_grid = np.linspace(0, 1, 11)
    center = np.c_[length*t_grid, rise*np.sin(t_grid*math.pi*.78)-.06*t_grid*t_grid]
    arc = np.r_[0, np.cumsum(np.linalg.norm(np.diff(center, axis=0), axis=1))]
    arc /= arc[-1]
    for j in range(11):
        t = j / 10
        profile = max(.022, math.sin(math.pi * t) ** .58)
        for i in range(3):
            s = i - 1
            x = s * width * .5 * profile * (1 + .055 * math.sin(t * 26 + phase))
            y = .025 + length * t
            z = rise * math.sin(t * math.pi * .78) - .06 * t * t
            z += abs(s) * .012 * math.sin(t * math.pi) * math.sin(t * 23 + phase)
            g.points.append((x, y, z))
            # Uniform arc-length texel spacing also resolves the steep inner blade.
            g.uvs.append((i / 2, float(arc[j])))
    for j in range(10):
        for i in range(2):
            a = j * 3 + i
            g.indices.extend([a, a + 1, a + 4, a, a + 4, a + 3])
    recalculate(g)
    return g


def instancer(stage, geometries, material, placements):
    paths = []
    for i, g in enumerate(geometries):
        path = f'/Tree/Leaves/Prototypes/Blade{i}'
        g.mesh(stage, path, material); paths.append(path)
    inst = UsdGeom.PointInstancer.Define(stage, '/Tree/Leaves')
    inst.CreatePrototypesRel().SetTargets(paths)
    inst.CreateProtoIndicesAttr([v[0] for v in placements])
    inst.CreatePositionsAttr(Vt.Vec3fArray([Gf.Vec3f(*v[1]) for v in placements]))
    inst.CreateOrientationsAttr(Vt.QuathArray([gt.frond_rotation(v[2], 0) for v in placements]))
    inst.CreateScalesAttr(Vt.Vec3fArray([Gf.Vec3f(1) for _ in placements]))


def single_part(stage, geometry, material, name):
    """One prototype preserves the existing baker's four whole-asset LOD path."""
    target = '/Tree/Parts/Prototypes/Geometry'
    UsdGeom.Xform.Define(stage, target)
    mesh = geometry.mesh(stage, target + '/' + name, material)
    inst = UsdGeom.PointInstancer.Define(stage, '/Tree/Parts')
    inst.CreatePrototypesRel().SetTargets([target])
    inst.CreateProtoIndicesAttr([0])
    inst.CreatePositionsAttr(Vt.Vec3fArray([Gf.Vec3f(0)]))
    return mesh


def nest(stage, variant, rng):
    length = [.29, .41, .54][variant - 1]
    live = [14, 18, 22][variant - 1]
    mat = gt.material(stage, 'NestFoliage', maps('nest'), (1, 1, 1), .8, leaf=True)
    geometries = [blade(length * f, length * .22, length * r, i)
                  for i, (f, r) in enumerate([(1, .68), (.84, .80), (.95, .76)])]
    placements = [(i % 3, (0, 0, .025 + (i % 3) * .008),
                   i * 137.50776 + rng.uniform(-9, 9)) for i in range(live)]
    instancer(stage, geometries, mat, placements)
    bark = gt.material(stage, 'NestDeadWood', maps('bark'), (1, 1, 1), .9)
    dead = gt.Geometry()
    for i in range(5):
        g = blade(length * .44, length * .09, -.07, i)
        # Circular brown old fronds sheath the origin below the live rosette.
        angle = i * math.tau / 5
        c, s = math.cos(angle), math.sin(angle)
        g.points = [(c*x-s*y, s*x+c*y, z-.025) for x, y, z in g.points]
        recalculate(g)
        offset = len(dead.points)
        dead.points.extend(g.points); dead.normals.extend(g.normals); dead.uvs.extend(g.uvs)
        dead.indices.extend(index + offset for index in g.indices)
    dead.tube([(0, 0, -.045), (0, 0, .07)], [.055, .035], 8)
    dead.mesh(stage, '/Tree/OldFronds', bark)
    return live * 40 + len(dead.indices) // 3, [1200, 1200, 1200, 1200]  # T46: any reduction notches the strap fronds; keep LOD0 (≤1.1k tris)


def vine(stage, variant, rng):
    height = [2.7, 5.1, 7.7][variant - 1]
    g = gt.Geometry(); path = []
    for t in np.linspace(0, 1, 90):
        a = t * [7, 11, 15][variant - 1]
        r = .26 + .045 * math.sin(t * 18)
        path.append((r * math.cos(a), r * math.sin(a), height * t))
    g.tube(path, np.linspace(.032, .012, len(path)), 7, repeat_m=.6)
    # A hanging bight joins two real points on the climber; never a floating line.
    for k in range(2):
        start, end = np.array(path[52 + k * 9]), np.array(path[80 + k * 4])
        loop = []
        for t in np.linspace(0, 1, 58):
            p = start * (1-t) + end * t
            p += [(.6 + .2 * k) * math.sin(math.pi*t),
                  (-.3 + .4*k) * math.sin(math.pi*t),
                  -height * (.45 + .08*k) * math.sin(math.pi*t)]
            loop.append(p)
        g.tube(loop, np.linspace(.016, .009, len(loop)), 6, repeat_m=.6)
    bark = gt.material(stage, 'LianaWoodBark', maps('bark'), (1, 1, 1), .9)
    single_part(stage, g, bark, 'WoodyLiana')
    # Thin opaque tubes need more retained faces than a solid root plate:
    # preserve the existing baker's 10% multi-view silhouette threshold.
    return len(g.indices) // 3, [2400, 2000, 1600, 1400]


def roots(stage, variant, rng):
    radius = [.85, 1.35, 1.95][variant - 1]
    g = gt.Geometry()
    for k in range(variant + 3):
        angle = k * math.tau / (variant + 3) + rng.uniform(-.18, .18)
        reach = radius * (1 if k == 0 else rng.uniform(.75, .98))
        offset = len(g.points)
        for j in range(8):
            t = j / 7; r = .12 + (reach-.12) * t
            width = .14 * (1-t) + .025
            z = [.38, .55, .73][variant-1] * (1-t) ** 1.8 + .015
            bend = .1 * math.sin(t * math.pi) * math.sin(k*2)
            for side, top in [(-1, False), (1, False), (0, True)]:
                x, y = r, bend + side * width
                g.points.append((x*math.cos(angle)-y*math.sin(angle), x*math.sin(angle)+y*math.cos(angle), z if top else -.025))
                g.uvs.append((r / .6, (z if top else side*width) / .6))
        for j in range(7):
            for a, b in [(0, 1), (1, 2), (2, 0)]:
                x, y = offset+j*3+a, offset+j*3+b
                g.indices.extend([x, y, y+3, x, y+3, x+3])
    for k in range(variant + 1):
        a = k*2.39996 + .7
        path = [(radius*t*math.cos(a)+.09*math.sin(t*9), radius*t*math.sin(a),
                 .035+.06*math.sin(t*math.pi)) for t in np.linspace(.08, 1, 12)]
        g.tube(path, np.linspace(.075, .012, len(path)), 7, repeat_m=.6)
    recalculate(g)
    bark = gt.material(stage, 'RootWoodBark', maps('bark'), (1, 1, 1), .9)
    mesh = single_part(stage, g, bark, 'ButtressRoots')
    p = np.array(g.points); tri = np.array(g.indices).reshape(-1, 3)
    n = np.cross(p[tri[:,1]]-p[tri[:,0]], p[tri[:,2]]-p[tri[:,0]])
    n /= np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-12)
    center = p[tri].mean(axis=1)
    patch = np.sin(center[:,0]*11+center[:,1]*7)+np.cos(center[:,1]*13)
    moss = gt.material(stage, 'RootMoss', maps('moss'), (1, 1, 1), .95)
    subset = UsdGeom.Subset.Define(stage, str(mesh.GetPath())+'/Moss')
    subset.CreateElementTypeAttr('face'); subset.CreateFamilyNameAttr('materialBind')
    subset.CreateIndicesAttr(np.flatnonzero((n[:,2]>.35)&(patch>-.3)).tolist())
    UsdShade.MaterialBindingAPI.Apply(subset.GetPrim()).Bind(moss)
    return len(g.indices)//3, [1200, 800, 500, 300]


def main():
    OUT.mkdir(parents=True, exist_ok=True); textures()
    manifest = Path('assets/forest.toml'); text = manifest.read_text()
    library = Path(tomllib.loads(text)['library_root']).expanduser().resolve()
    reports = []
    for family, generate, kind, elevation in [
            ('bird_nest_fern', nest, 'epiphyte', [300, 2400]),
            ('woody_liana', vine, 'liana', [0, 2300]),
            ('buttress_root', roots, 'root', [0, 2700])]:
        for variant in range(1, 4):
            name = f'{family}_{variant:02}'
            stage = Usd.Stage.CreateInMemory(); root = UsdGeom.Xform.Define(stage, '/Tree')
            stage.SetDefaultPrim(root.GetPrim()); UsdGeom.SetStageUpAxis(stage, 'Z'); UsdGeom.SetStageMetersPerUnit(stage, 1)
            count, budgets = generate(stage, variant, random.Random(1400+variant))
            assert count <= {'epiphyte':1500, 'root':3000, 'liana':20000}[kind], (name,count)
            root.GetPrim().CreateAttribute('forest:wholeLodTriangleTargets', Sdf.ValueTypeNames.IntArray).Set(budgets)
            source = OUT/(name+'.usda'); stage.GetRootLayer().Export(str(source))
            gt.deterministic_package(source, source.with_suffix('.usdz'))
            report = {'id':name, 'lod0_triangles':count, 'whole_targets':budgets,
                      'sha256':hashlib.sha256(source.with_suffix('.usdz').read_bytes()).hexdigest()}
            reports.append(report)
            if f'id = "{name}"' not in text:
                relative = Path(os.path.relpath(source.with_suffix('.usdz').resolve(), library)).as_posix()
                text += f'\n[[assets]]\nid = "{name}"\nname = "{name}"\nsource = "{relative}"\nkind = "{kind}"\nlayer = "understory"\ndensity_per_m2 = 0.0\ncatalog_faces = {count}\nelevation = {elevation}\nelevation_fade_m = 180.0\nmoisture_preference = [0.55, 1.0]\n'
    manifest.write_text(text)
    (OUT/'generation.json').write_text(json.dumps(reports, indent=2)+'\n')
    print(json.dumps(reports, indent=2))


if __name__ == '__main__':
    main()
