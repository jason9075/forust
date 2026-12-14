#!/usr/bin/env python3
"""Deterministic Z-up metre-scale subtropical broadleaf trees and tree ferns.

Run through tools/capped. Leaf sprays grow from the branching scaffold and
stay instanced through export.
Textures are configured by the separately authored textures/atlas.json. Until
that file exists --placeholder builds an explicitly temporary flat-colour atlas.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass
import hashlib
import json
import math
import os
from pathlib import Path
import random
import shutil
import tempfile
import zipfile

import numpy as np
from PIL import Image, ImageDraw
from pxr import Gf, Sdf, Usd, UsdGeom, UsdShade, Vt


@dataclass(frozen=True)
class Form:
    height: float
    clear: float
    radius: float
    card_width: float
    tip_length: float  # metres of terminal growth above the woody leader


FORMS = {
    'competitive': Form(19.5, .42, 3.6, .58, 1.31),
    'dominant': Form(19.5, .38, 5.0, .6, 1.58),
    'subcanopy': Form(13.0, .38, 3.8, .55, 1.30),
    'suppressed': Form(10.5, .50, 1.8, .5, .68),
    'shade_tree': Form(4.7, .21, 2.0, .5, .54),
    'sapling': Form(2.2, .16, .85, .4, .31),
}

# Diameter at breast height in metres for the three ages of each broadleaf.
DBH = {'competitive': (.16,.24,.37), 'dominant': (.30,.42,.52),
       'subcanopy': (.15,.21,.33), 'suppressed': (.10,.13,.16),
       'shade_tree': (.04,.065,.095), 'sapling': (.014,.023,.035)}
MATURE = {'competitive', 'dominant', 'subcanopy'}
UNDERSTORY = {'tree_fern', 'suppressed', 'shade_tree', 'sapling'}
DENSITY = {'competitive': .004, 'dominant': .007, 'subcanopy': .003,
           'tree_fern': .006, 'suppressed': .008, 'shade_tree': .05, 'sapling': .035}



def unit(v):
    v = np.asarray(v, dtype=float)
    return v / max(float(np.linalg.norm(v)), 1e-12)


class Geometry:
    def __init__(self):
        self.points = []
        self.normals = []
        self.uvs = []
        self.indices = []
        self.cards = []

    def tube(self, path, radii, sides=10, repeat_m=1.0, buttress=False):
        path = np.asarray(path)
        distance = 0.0
        start = len(self.points)
        previous_right = None
        for i, (p, radius) in enumerate(zip(path, radii)):
            tangent = unit(path[min(i + 1, len(path) - 1)] - path[max(0, i - 1)])
            if previous_right is None:
                candidate = np.cross(tangent, [0, 1, 0])
            else:
                candidate = previous_right - tangent * np.dot(previous_right, tangent)
            if np.linalg.norm(candidate) < 1e-8:
                # A Y-aligned twig must not collapse onto its centreline.
                # Also recover the frame after a sharp transport turn.
                axis = [1,0,0] if abs(tangent[0]) < .9 else [0,0,1]
                candidate = np.cross(tangent, axis)
            right = unit(candidate)
            up = unit(np.cross(tangent, right))
            previous_right = right
            if i:
                distance += np.linalg.norm(p - path[i - 1])
            for j in range(sides + 1):
                theta = 2 * math.pi * j / sides
                radial = math.cos(theta) * right + math.sin(theta) * up
                flare = 1.0
                if buttress:
                    flare += .65 * math.exp(-p[2] / .32) * (0.5 + 0.5 * math.cos(theta * 5))
                point = p + radius * flare * radial
                if buttress and i == 0:
                    point[2] = 0
                self.points.append(tuple(point))
                self.normals.append(tuple(radial))
                self.uvs.append((j / sides * (2*math.pi*radius)/.5, float(distance) / repeat_m))
        for i in range(len(path) - 1):
            for j in range(sides):
                a = start + i * (sides + 1) + j
                b = a + sides + 1
                self.indices.extend([a, a + 1, b + 1, a, b + 1, b])
        # Close both ends; overlapping branch collars bury their base caps.
        for row, reverse in [(0, True), (len(path) - 1, False)]:
            base = start + row * (sides + 1)
            for j in range(1, sides - 1):
                self.indices.extend([base, base + j + int(not reverse), base + j + int(reverse)])

    def mesh(self, stage, path, material):
        mesh = UsdGeom.Mesh.Define(stage, path)
        mesh.CreatePointsAttr(Vt.Vec3fArray(self.points))
        mesh.CreateFaceVertexCountsAttr([3] * (len(self.indices) // 3))
        mesh.CreateFaceVertexIndicesAttr(self.indices)
        mesh.CreateNormalsAttr(Vt.Vec3fArray(self.normals))
        mesh.SetNormalsInterpolation('vertex')
        mesh.CreateSubdivisionSchemeAttr('none')
        mesh.CreateDoubleSidedAttr(True)
        if self.cards:
            mesh.GetPrim().CreateAttribute('forest:leafCardPoints', Sdf.ValueTypeNames.Point3fArray).Set([self.points[i] for card in self.cards for i in card])
            mesh.GetPrim().CreateAttribute('forest:leafCardUVs', Sdf.ValueTypeNames.TexCoord2fArray).Set([self.uvs[i] for card in self.cards for i in card])
        UsdGeom.PrimvarsAPI(mesh).CreatePrimvar('st', Sdf.ValueTypeNames.TexCoord2fArray, 'vertex').Set(self.uvs)
        extent = np.ptp(np.asarray(self.points), axis=0)
        p = np.asarray(self.points)
        radial = np.linalg.norm(p[:, :2], axis=1) / max(float(np.linalg.norm(extent[:2]))*.5, 1e-5)
        height = (p[:, 2]-p[:, 2].min()) / max(float(extent[2]), 1e-5)
        api = UsdGeom.PrimvarsAPI(mesh)
        api.CreatePrimvar('forest:windRadial', Sdf.ValueTypeNames.FloatArray, 'vertex').Set(np.clip(radial, 0, 1).tolist())
        api.CreatePrimvar('forest:windHeight', Sdf.ValueTypeNames.FloatArray, 'vertex').Set(height.tolist())
        UsdShade.MaterialBindingAPI.Apply(mesh.GetPrim()).Bind(material)
        return mesh


def branch(geometry, start, end, radius, rng, sides=7, jitter=None, end_radius=None):
    """Cubic sweep with tangent collars and smooth, tapered pipe radii."""
    start, end = np.array(start), np.array(end)
    delta = end - start
    control1 = start + delta * .27 + [0, 0, min(.7, np.linalg.norm(delta) * .12)]
    control2 = start + delta * .72 + [0, 0, .12]
    control2[:2] += np.array(jitter if jitter is not None else [rng.uniform(-.1, .1), rng.uniform(-.1, .1)])
    ts = np.linspace(0, 1, 8 if radius > .025 else 5)
    points = [(1-t)**3 * start + 3*(1-t)**2*t*control1 + 3*(1-t)*t*t*control2 + t**3*end for t in ts]
    tip = radius*.14 if end_radius is None else end_radius
    radii = [tip+(radius-tip)*(1-t)**.8 for t in ts]
    geometry.tube(points, radii, sides=sides)
    return np.asarray(points)


def texture(stage, base, name, file, space='sRGB'):
    tex = UsdShade.Shader.Define(stage, base + '/' + name)
    tex.CreateIdAttr('UsdUVTexture')
    tex.CreateInput('file', Sdf.ValueTypeNames.Asset).Set(Sdf.AssetPath(file))
    tex.CreateInput('sourceColorSpace', Sdf.ValueTypeNames.Token).Set(space)
    reader = UsdShade.Shader.Get(stage, base + '/ST')
    tex.CreateInput('st', Sdf.ValueTypeNames.Float2).ConnectToSource(reader.ConnectableAPI(), 'result')
    tex.CreateInput('wrapS', Sdf.ValueTypeNames.Token).Set('repeat')
    tex.CreateInput('wrapT', Sdf.ValueTypeNames.Token).Set('repeat')
    return tex


def material(stage, name, maps, colour, roughness, leaf=False):
    base = '/Tree/Materials/' + name
    mat = UsdShade.Material.Define(stage, base)
    surface = UsdShade.Shader.Define(stage, base + '/Surface')
    surface.CreateIdAttr('UsdPreviewSurface')
    surface.CreateInput('diffuseColor', Sdf.ValueTypeNames.Color3f).Set(Gf.Vec3f(*colour))
    surface.CreateInput('roughness', Sdf.ValueTypeNames.Float).Set(roughness)
    surface.CreateInput('metallic', Sdf.ValueTypeNames.Float).Set(0)
    reader = UsdShade.Shader.Define(stage, base + '/ST')
    reader.CreateIdAttr('UsdPrimvarReader_float2')
    reader.CreateInput('varname', Sdf.ValueTypeNames.Token).Set('st')
    if maps.get('base_color'):
        surface.GetInput('diffuseColor').Set(Gf.Vec3f(1, 1, 1))
        tex = texture(stage, base, 'BaseColor', maps['base_color'])
        surface.GetInput('diffuseColor').ConnectToSource(tex.ConnectableAPI(), 'rgb')
        if leaf:
            surface.CreateInput('opacity', Sdf.ValueTypeNames.Float).ConnectToSource(tex.ConnectableAPI(), 'a')
    if maps.get('normal'):
        tex = texture(stage, base, 'Normal', maps['normal'], 'raw')
        tex.CreateInput('scale', Sdf.ValueTypeNames.Float4).Set(Gf.Vec4f(2, 2, 2, 1))
        tex.CreateInput('bias', Sdf.ValueTypeNames.Float4).Set(Gf.Vec4f(-1, -1, -1, 0))
        surface.CreateInput('normal', Sdf.ValueTypeNames.Normal3f).ConnectToSource(tex.ConnectableAPI(), 'rgb')
    if maps.get('roughness'):
        # Runtime's established ORM convention uses 0.8 as neutral multiplier.
        # USD's connected map replaces the authored scalar; it is not .43*.43.
        surface.GetInput('roughness').Set(.8)
        tex = texture(stage, base, 'Roughness', maps['roughness'], 'raw')
        surface.GetInput('roughness').ConnectToSource(tex.ConnectableAPI(), 'r')
    if leaf:
        surface.CreateInput('opacityThreshold', Sdf.ValueTypeNames.Float).Set(.5)
        surface.CreateInput('forest:subsurfaceWeight', Sdf.ValueTypeNames.Float).Set(.32 if maps.get('transmission') else .65)
        # Standard USD retains these maps; current baker's leaf flag supplies
        # its existing subsurface factor, rather than claiming to read a new ABI.
        if maps.get('back_color'):
            surface.CreateInput('forest:backColor', Sdf.ValueTypeNames.Asset).Set(Sdf.AssetPath(maps['back_color']))
        if maps.get('transmission'):
            surface.CreateInput('forest:transmission', Sdf.ValueTypeNames.Asset).Set(Sdf.AssetPath(maps['transmission']))
    mat.CreateSurfaceOutput().ConnectToSource(surface.ConnectableAPI(), 'surface')
    return mat


def leaf_geometry(tile, width=.5, fern=False, alpha=None, detail=None):
    g = Geometry()
    u0, v0, u1, v1 = tile
    panels = 1 if fern else 3
    n = detail or (128 if fern else 6)
    for panel in range(panels):
        angle = panel * math.pi / 3
        start = len(g.points)
        for y in range(n + 1):
            for x in range(n + 1):
                u, v = x/n, y/n
                if fern:
                    # A frond originates at the trunk and arches outward.
                    p = [(u-.5)*1.3, v*2.0, 1.15*math.sin(math.pi*v*.9)-1.05*v]
                else:
                    bend = .035*math.sin(math.pi*u)*math.sin(math.pi*v)
                    p = [(u-.5)*width, (v-.5)*width*math.cos(angle)-bend*math.sin(angle),
                         (v-.5)*width*math.sin(angle)+bend*math.cos(angle)]
                g.points.append(tuple(p))
                normal = unit([0, -(1.15*math.pi*.9*math.cos(math.pi*v*.9)-1.05)/2, 1]) if fern else [0,-math.sin(angle),math.cos(angle)]
                g.normals.append(tuple(normal))
                g.uvs.append((u0+u*(u1-u0), 1-(v1-v*(v1-v0))))
        if fern:
            for segment in range(4):
                a = start+(segment*n//4)*(n+1)
                b = start+((segment+1)*n//4)*(n+1)
                g.cards.append([a, a+n, b+n, b])
        else:
            g.cards.append([start, start+n, start+(n+1)**2-1, start+n*(n+1)])
        for y in range(n):
            for x in range(n):
                a = start+y*(n+1)+x
                b = a+n+1
                for triangle in [(a, a+1, b+1), (a, b+1, b)]:
                    if alpha is not None:
                        uv = np.array([g.uvs[i] for i in triangle])
                        probes = np.concatenate([uv, uv.mean(axis=0, keepdims=True), (uv+np.roll(uv, 1, axis=0))*.5])
                        px = np.clip((probes[:, 0]*alpha.shape[1]).astype(int), 0, alpha.shape[1]-1)
                        py = np.clip(((1-probes[:, 1])*alpha.shape[0]).astype(int), 0, alpha.shape[0]-1)
                        # Remove wholly empty atlas cells before simplification;
                        # retain edge crossings so the real texture still owns
                        # the silhouette, not a crude mesh approximation.
                        if np.max(alpha[py, px]) < 90:
                            continue
                    g.indices.extend(triangle)
    return g


def frond_rotation(azimuth, pitch):
    # Gf composes row-vector rotations left-to-right: local pitch first, then
    # azimuth. Reversing these makes half the juvenile fronds point downward.
    return Gf.Quath((Gf.Rotation(Gf.Vec3d(1,0,0),pitch)*Gf.Rotation(Gf.Vec3d(0,0,1),azimuth)).GetQuat())


def orientation(rng):
    # Uniform yaw and variable pitch for the ellipsoid crowns.
    yaw,pitch = rng.uniform(0,360),rng.uniform(-60,60)
    q = Gf.Rotation(Gf.Vec3d(1,0,0),pitch)*Gf.Rotation(Gf.Vec3d(0,0,1),yaw)
    return Gf.Quath(q.GetQuat())


def placeholder(out):
    path = out / '_placeholder-leaf.png'
    image = Image.new('RGBA', (512, 512))
    d = ImageDraw.Draw(image)
    for row in range(2):
        for col in range(2):
            x, y = col*256, row*256
            for i in range(5):
                cy = y+42+i*37
                d.ellipse((x+20, cy-12, x+123, cy+12), fill=(47, 85, 34, 255))
                d.ellipse((x+130, cy-12, x+233, cy+12), fill=(57, 98, 38, 255))
            d.line((x+128, y+15, x+128, y+240), fill=(65, 74, 33, 255), width=4)
    image.save(path)
    return {'bark': [{}, {}], 'leaves': [{'base_color': path.name}, {'base_color': path.name}],
            'tiles': [[0, 0, .5, .5], [.5, 0, 1, .5], [0, .5, .5, 1], [.5, .5, 1, 1]],
            'fern': {'base_color': path.name}, 'placeholder': True}


def deterministic_package(source, destination):
    """Package exact texture dependencies with fixed ZIP metadata and alignment."""
    # Paths in the authored USDA already point at self-contained leaf/bark maps.
    # Package those exact bytes without mutating USD's cached Sdf.Layer objects.
    authored = source.read_text().rstrip() + '\n'
    source.write_text(authored)
    layer = Sdf.Layer.CreateAnonymous('.usda')
    layer.ImportFromString(authored)
    stage = Usd.Stage.Open(layer)
    dependencies = {}
    for prim in stage.Traverse():
        for attr in prim.GetAttributes():
            value = attr.Get()
            if isinstance(value, Sdf.AssetPath) and value.path:
                file = (source.parent / value.path).resolve()
                member = 'textures/' + file.name
                if member in dependencies and dependencies[member] != file:
                    raise ValueError('duplicate texture basename: '+member)
                dependencies[member] = file
                attr.Set(Sdf.AssetPath(member))
    root_bytes = layer.ExportToString().encode('utf-8')
    with zipfile.ZipFile(destination, 'w') as result:
        for name, file in [(source.name, None), *sorted(dependencies.items())]:
            if file is not None and not file.is_file():
                raise FileNotFoundError(file)
            info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_STORED
            info.external_attr = 0o644 << 16
            offset = result.fp.tell() + 30 + len(info.filename.encode('utf-8'))
            padding = (-(offset+4)) % 64
            info.extra = b'\xfe\xca' + padding.to_bytes(2, 'little') + bytes(padding)
            # Stream images into the package rather than duplicating all maps.
            with result.open(info, 'w') as dst:
                if file is None:
                    dst.write(root_bytes)
                else:
                    with file.open('rb') as src:
                        shutil.copyfileobj(src, dst)
    if not Usd.Stage.Open(str(destination)):
        raise RuntimeError('packaged USD cannot reopen')


def generate(family, variant, seed, out, config):
    rng = random.Random(seed)
    name = f'taiwan_{family}_{variant:02}'
    path = out / (name + '.usda')
    if path.exists():
        path.unlink()
    stage = Usd.Stage.CreateInMemory()
    root = UsdGeom.Xform.Define(stage, '/Tree')
    stage.SetDefaultPrim(root.GetPrim())
    UsdGeom.SetStageUpAxis(stage, 'Z')
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    if config.get('whole_targets'):
        root.GetPrim().CreateAttribute('forest:wholeLodTriangleTargets',Sdf.ValueTypeNames.IntArray).Set(config['whole_targets'])
    bark_maps = config['bark'][(variant-1) % len(config['bark'])]
    if family == 'tree_fern':
        bark_maps = config.get('fern_bark', bark_maps)
    bark = material(stage, 'Bark', bark_maps, (.19,.105,.045) if family == 'tree_fern' else (.25,.23,.19), .85)
    geometry = Geometry()
    growth = Geometry()
    positions, rotations, scales, proto_ids = [], [], [], []
    fern = family == 'tree_fern'
    understory_tree = family in {'shade_tree', 'suppressed', 'sapling'}
    prototypes = []
    prototype_faces = []
    if fern:
        height = 2.7 + variant * .75 + rng.uniform(-.15, .15)
        clear = height
        dbh = .20 + variant*.025
        tiles = [[0, 0, 1, 1]]
        leaf_mats = [material(stage, 'FernFoliage', config['fern'], (.08, .22, .045), .62, leaf=True)]
    else:
        form = FORMS[family]
        age = (variant-1)%3
        height = form.height * (.91,1.0,1.07)[age] * rng.uniform(.99,1.01)
        dbh = DBH[family][age]
        clear = (1.0 if family=='shade_tree' else height * form.clear)
        leaf_mats = [material(stage, 'Foliage'+str(i), m, (1, 1, 1), .43, leaf=True) for i, m in enumerate(config['leaves'])]
        tiles = config['tiles']
    builder = config.get('geometry_builder', leaf_geometry)
    if not fern:
        builder = config.get('forked_builder', builder)
    for index, tile in enumerate(tiles):
        for colour, mat in enumerate(leaf_mats):
            proto = f'/Tree/Leaves/Prototypes/Cluster_{index}_{colour}'
            UsdGeom.Xform.Define(stage, proto)
            maps = config['fern'] if fern else config['leaves'][colour]
            with Image.open(out / maps['base_color']) as image:
                alpha = np.array(image.getchannel('A'))
            if fern and config.get('tree_fern_builder'):
                leaf = config['tree_fern_builder']()
            else:
                leaf = builder(tile, width=.5 if fern else form.card_width, fern=fern, alpha=alpha)
            leaf.mesh(stage, proto + '/leaf_mesh', mat)
            prototype_faces.append(len(leaf.indices)//3)
            prototypes.append(Sdf.Path(proto))
    theta = rng.uniform(0, 2*math.pi)
    curl = np.array([-math.sin(theta),math.cos(theta)]) * (height*.018)
    if understory_tree:
        # A displaced crown grows back upright after leaning into a gap.
        bend = height * np.array([(-.036, .03), (.129, .054), (-.066, .065)][age])
        curl *= 1.7
    elif fern:
        bend = height*np.array([(.045, -.028), (-.105, -.042)][(variant-1)%2])
        curl = height*np.array([.034, -.012])
    else:
        lean = {
            'competitive': ((.025, .021), (.075, -.044), (-.057, .066)),
            'dominant': ((.014, -.009), (.084, .032), (-.086, .059)),
            'subcanopy': ((.032, .016), (.118, .056), (-.075, .086)),
        }
        bend = height*np.array(lean[family][age])
        curl *= 1.7
        curl *= .91 if family=='competitive' else 1.08

    def trunk(z):
        t = z/height
        lean = bend*t*t*(3-2*t) + curl*math.sin(2.4*math.pi*t)*t
        lean += curl*.23*math.sin(5.5*math.pi*t)*math.sin(t*math.pi)
        if family in MATURE:
            lean += bend*.29*math.sin(2*math.pi*t)*math.sin(math.pi*t)
        return np.array([*lean, z])

    def trunk_radius_at(z):
        if family == 'sapling':
            return dbh*.5*(1+.35*math.exp(-z/.13))*((height-z)/(height-1.3))**.65
        return dbh/2 * (1.8 if z < .05 else max(.12, ((height-z)/(height-1.3))**.82))
    # Leave the last part of the crown to the leader's terminal shoots.
    top = height if fern else height-form.tip_length
    if family == 'sapling':
        zs = [0., .12, .35, .7, 1.3, *np.linspace(1.34, top, 12)]
    else:
        zs = [0., .12, .35, .7, 1.3, *np.linspace(1.8, top, 30)]
    stem = np.array([trunk(z) for z in zs])
    if fern:
        radii = [dbh*.5*(1.04-.15*z/height+.55*math.exp(-z/.29)+.22*(z/height)**12) for z in zs]
    else:
        radii = [trunk_radius_at(z) for z in zs]
    geometry.tube(stem, radii, 18 if not fern else 14, buttress=not fern)
    if fern:
        from tree_forms import tree_fern
        for point, rotation, scale in tree_fern(variant, rng, geometry, growth, stem, dbh):
            positions.append(tuple(point))
            rotations.append(rotation)
            scales.append(scale)
            proto_ids.append(0)
        crown_radius = 2.7
    else:
        from tree_forms import competitive_crown, sapling_crown, spreading_crown, understory_crown
        crown_radius = form.radius * (.89, 1., 1.10)[age]
        depth = height-clear
        args = age, rng, geometry, stem, clear, height, crown_radius, dbh
        if family == 'competitive':
            sprays = competitive_crown(*args)
        elif family in ('dominant', 'subcanopy'):
            sprays = spreading_crown(family, *args)
        elif family == 'sapling':
            sprays = sapling_crown(*args)
        else:
            sprays = understory_crown(family, *args)
        for point, rotation, scale in sprays:
            positions.append(tuple(point))
            rotations.append(rotation)
            scales.append((scale, scale, scale))
            proto_ids.append(rng.randrange(len(prototypes)))
    # Occasional attached ferns and a thin winding climber, using one shared
    # frond prototype rather than adding a copy of detailed frond geometry.
    epiphyte_count = 0
    if family in MATURE and variant != 1:
        with Image.open(out / config['fern']['base_color']) as image:
            alpha = np.array(image.getchannel('A'))
        mat = material(stage,'EpiphyticFernFoliage',config['fern'],(1,1,1),.62,leaf=True)
        proto = '/Tree/Leaves/Prototypes/EpiphyticFern'
        UsdGeom.Xform.Define(stage,proto)
        leaf = config.get('geometry_builder', leaf_geometry)([0,0,1,1],fern=True,alpha=alpha,detail=32)
        leaf.mesh(stage,proto+'/leaf_mesh',mat)
        fern_id = len(prototypes)
        prototypes.append(Sdf.Path(proto));prototype_faces.append(len(leaf.indices)//3)
        for whorl in range(2):
            z = min(clear*.68,2.8+whorl*2.0)
            z += rng.uniform(-.65, .65)
            for i in range(4):
                # A single clump on one side of the host at each height.
                azimuth = theta*180/math.pi+whorl*137+i*32+rng.uniform(-9, 9)
                radial = np.array([-math.sin(math.radians(azimuth)),math.cos(math.radians(azimuth)),0])
                z += rng.uniform(-.042, .042)
                reach = trunk_radius_at(z)*1.05
                pitch = rng.uniform(-17., 29.)
                size = rng.uniform(.32, .52)
                positions.append(tuple(trunk(z)+radial*reach))
                rotations.append(frond_rotation(azimuth, pitch))
                scales.append((size, 1.3*size, 1.125*size))
                proto_ids.append(fern_id)
                epiphyte_count += 1
                if config.get('geometry_builder'):
                    geometry.tube([trunk(z),positions[-1]],[.009,.005],5)
        vine_z = np.linspace(.2,clear*.8,80)
        vine_path = []
        for z in vine_z:
            reach = trunk_radius_at(z)
            vine_path.append(trunk(z)+[reach*math.cos(z*3.2), reach*math.sin(z*3.2), 0])
        growth.tube(vine_path,np.full(len(vine_z),.006),sides=5)
    geometry.mesh(stage, '/Tree/trunk_branch_mesh', bark)
    if growth.indices:
        mat = material(stage,'NewGrowthBark',{},(.055,.17,.025),.75)
        growth.mesh(stage,'/Tree/crown_growth',mat)
    body_faces = (len(geometry.indices)+len(growth.indices))//3
    # A texture's occupancy changes the number of nonempty source faces. Bound
    # the expanded budget independently of atlas choice, preserving all lobes.
    expanded = sum(prototype_faces[i] for i in proto_ids)
    allowance = 1_440_000-body_faces
    while expanded > allowance:
        count = max(1, int(len(proto_ids)*allowance/expanded*.99))
        keep = np.linspace(0, len(proto_ids)-1, count, dtype=int)
        positions = [positions[i] for i in keep]
        rotations = [rotations[i] for i in keep]
        scales = [scales[i] for i in keep]
        proto_ids = [proto_ids[i] for i in keep]
        expanded = sum(prototype_faces[i] for i in proto_ids)
    instancer = UsdGeom.PointInstancer.Define(stage, '/Tree/Leaves')
    instancer.CreatePrototypesRel().SetTargets(prototypes)
    instancer.CreateProtoIndicesAttr(proto_ids)
    instancer.CreatePositionsAttr(Vt.Vec3fArray(positions))
    instancer.CreateOrientationsAttr(Vt.QuathArray(rotations))
    instancer.CreateScalesAttr(Vt.Vec3fArray(scales))
    stage.GetRootLayer().Export(str(path))
    destination = out / (name + '.usdz')
    deterministic_package(path, destination)
    with destination.open('rb') as file:
        digest = hashlib.file_digest(file, 'sha256').hexdigest()
    report = {'id': name, 'family': family, 'variant': variant, 'seed': seed,
              'height_m': height, 'dbh_m': dbh, 'clear_bole_m': clear, 'clear_bole_fraction': clear/height,
              'crown_radius_m': crown_radius, 'leaf_instances': len(positions),
              'prototypes': len(prototypes), 'unique_triangles': body_faces+sum(prototype_faces),
              'expanded_triangles': body_faces+sum(prototype_faces[i] for i in proto_ids),
              'epiphytic_fronds': epiphyte_count, 'lean_m': float(np.linalg.norm(bend)),
              'crown_depth_m': None if fern else depth, 'card_width_m': None if fern else form.card_width,
              'placeholder': bool(config.get('placeholder')), 'sha256': digest}
    destination.with_suffix('.json').write_text(json.dumps(report, indent=2)+'\n')
    print(json.dumps(report), flush=True)
    return report


def bamboo_grove(variant, out):
    """Compose five audited bamboo stalks as one local USD grove, not a world
    scatter rule. This keeps the renderer unchanged and prevents rare bamboo
    weights from becoming five unrelated single-stalk species selections.
    """
    library = Path.home() / 'projects/game_assets/unreal-usd'
    catalog = json.loads((library / 'catalog.json').read_text())['assets']
    asset = next(a for a in catalog if a['name'] == f'Tree_Giant_Bamboo_01_{variant.upper()}')
    name = 'taiwan_bamboo_grove_' + variant
    stage = Usd.Stage.CreateInMemory()
    root = UsdGeom.Xform.Define(stage, '/Grove')
    root.GetPrim().CreateAttribute('forest:wholeLodMinimumTriangles',Sdf.ValueTypeNames.Int).Set(20000)
    stage.SetDefaultPrim(root.GetPrim())
    UsdGeom.SetStageUpAxis(stage, 'Z')
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    with tempfile.TemporaryDirectory() as directory:
        directory = Path(directory)
        with zipfile.ZipFile(library / asset['file']) as archive:
            for member in archive.infolist():
                target = (directory / member.filename).resolve()
                if not target.is_relative_to(directory.resolve()):
                    raise ValueError('unsafe source package path')
                target.parent.mkdir(parents=True, exist_ok=True)
                if member.is_dir():
                    target.mkdir(exist_ok=True)
                    continue
                with archive.open(member) as src, target.open('wb') as dst:
                    shutil.copyfileobj(src, dst)
            usd = directory / archive.namelist()[0]
        source = Usd.Stage.Open(str(usd))
        source_root = source.GetDefaultPrim().GetPath()
        placements = [(0,0), (.75,.25), (-.6,.55), (.25,-.8), (-.75,-.4)]
        for i, (x, y) in enumerate(placements):
            destination = Sdf.Path('/Grove/Bamboo'+str(i))
            Sdf.CopySpec(source.GetRootLayer(), source_root, stage.GetRootLayer(), destination)
            prim = stage.GetPrimAtPath(destination)
            op = UsdGeom.Xformable(prim).AddTransformOp(opSuffix='grovePlacement')
            matrix = Gf.Matrix4d().SetRotate(Gf.Rotation(Gf.Vec3d(0,0,1), i*137.507764))
            matrix.SetTranslateOnly(Gf.Vec3d(x,y,0))
            op.Set(matrix)
            for child in Usd.PrimRange(prim):
                for relation in child.GetRelationships():
                    relation.SetTargets([p.ReplacePrefix(source_root,destination) for p in relation.GetTargets()])
                for attr in child.GetAttributes():
                    if attr.GetConnections():
                        attr.SetConnections([p.ReplacePrefix(source_root,destination) for p in attr.GetConnections()])
                    value = attr.Get()
                    if isinstance(value,Sdf.AssetPath) and value.path:
                        file = usd.parent / value.path
                        if not file.is_file():
                            candidates = [p for p in directory.rglob(Path(value.path).name) if p.is_file()]
                            if len(candidates) != 1:
                                raise ValueError('cannot resolve bamboo map '+value.path)
                            file = candidates[0]
                        folder = out / 'bamboo-textures'
                        folder.mkdir(exist_ok=True)
                        target = folder / file.name
                        if not target.exists():
                            shutil.copyfile(file,target)
                        attr.Set(Sdf.AssetPath('bamboo-textures/'+file.name))
    path = out / (name+'.usda')
    stage.GetRootLayer().Export(str(path))
    deterministic_package(path,path.with_suffix('.usdz'))
    report = {'id':name,'family':'bamboo_grove','height_m':asset['size_m'][2],
              'unique_triangles':asset['faces']*len(placements),'stalks':len(placements),
              'density_per_m2':.0001 if variant=='a' else .00008}
    with path.with_suffix('.usdz').open('rb') as file:
        report['sha256'] = hashlib.file_digest(file,'sha256').hexdigest()
    path.with_suffix('.json').write_text(json.dumps(report,indent=2)+'\n')
    return report


def load_textures(metadata, out):
    atlas = json.loads(metadata.read_text())
    root = metadata.parent
    def maps(name, roles):
        return {role: Path(os.path.relpath(root / f'{name}_{suffix}.png', out)).as_posix()
                for role, suffix in roles.items()}
    normal_folder = out / 'derived'
    normal_folder.mkdir(exist_ok=True)
    def usd_normals(mapping):
        if 'normal' in mapping:
            source = (out / mapping['normal']).resolve()
            target = normal_folder / source.name
            with Image.open(source) as image:
                pixels = np.array(image)
            pixels[:,:,1] = 255-pixels[:,:,1]
            Image.fromarray(pixels).save(target)
            mapping['normal'] = Path(os.path.relpath(target,out)).as_posix()
        return mapping
    colours = [usd_normals(maps('leaves_'+name, {'base_color': 'basecolor', 'normal': 'normal', 'transmission': 'transmission'}))
               for name in ['mature', 'young']]
    tiles = [[*cell['uv_min'], *cell['uv_max']] for cell in atlas['maps']['leaves_mature']['cells']]
    fern_bark = usd_normals(maps('bark_smooth', {'base_color': 'basecolor', 'normal': 'normal', 'roughness': 'roughness'}))
    with Image.open(root / 'bark_smooth_basecolor.png') as image:
        pixels = np.array(image.convert('RGB'),dtype=float)
    pixels *= np.array([.85,.63,.39])
    Image.fromarray(np.uint8(np.clip(pixels,0,255))).save(normal_folder / 'fern_stem_basecolor.png')
    fern_bark['base_color'] = (normal_folder / 'fern_stem_basecolor.png').relative_to(out).as_posix()
    bark = [usd_normals(maps('bark_'+name, {'base_color': 'basecolor', 'normal': 'normal', 'roughness': 'roughness'}))
            for name in ['smooth', 'mossy']]
    revised = root / 'revision'
    if (revised / 'bark_wet_01_basecolor.png').exists():
        bark = [usd_normals({role: Path(os.path.relpath(revised/name,out)).as_posix()
                            for role,name in {'base_color':f'bark_wet_{i:02}_basecolor.png',
                                              'normal':'bark_wet_normal.png','roughness':'bark_wet_roughness.png'}.items()})
                for i in range(1,4)]
    return {'fern_bark': fern_bark, 'bark': bark, 'leaves': colours, 'tiles': tiles,
            'fern': usd_normals(maps('fern_frond', {'base_color': 'basecolor', 'normal': 'normal', 'transmission': 'transmission'}))}



def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--family', choices=['all', *FORMS, 'tree_fern'], default='all')
    p.add_argument('--variants', type=int, default=3)
    p.add_argument('--seed', type=int, default=8128)
    p.add_argument('--out', type=Path, default=Path('assets/trees'))
    p.add_argument('--textures-config', type=Path, default=Path('assets/trees/textures/atlas.json'))
    p.add_argument('--placeholder', action='store_true')
    p.add_argument('--bamboo-groves', action='store_true', help='Also compose two local five-stalk bamboo groves')
    p.add_argument('--manifest', type=Path, default=Path('out/t8/generated.toml'))
    args = p.parse_args()
    if not 1 <= args.variants <= 12:
        p.error('--variants must be 1..12')
    args.out.mkdir(parents=True, exist_ok=True)
    config = placeholder(args.out) if args.placeholder else load_textures(args.textures_config, args.out)
    reports = []
    for family in ([*FORMS, 'tree_fern'] if args.family == 'all' else [args.family]):
        for variant in range(1, min(args.variants, 2 if family == 'tree_fern' else args.variants)+1):
            reports.append(generate(family, variant, args.seed+['competitive','dominant','subcanopy','tree_fern','suppressed','shade_tree','sapling'].index(family)*100+variant, args.out, config))
    if args.bamboo_groves:
        reports.extend(bamboo_grove(variant, args.out) for variant in ['a','c'])
    manifest = 'schema = 1\nlibrary_root = '+json.dumps(str(args.out.resolve()))+'\n'
    for report in reports:
        name = report['id']
        density = report.get('density_per_m2', DENSITY.get(report['family'], .0001))
        manifest += f'\n[[assets]]\nid = "{name}"\nname = "{name}"\nsource = "{name}.usdz"\nkind = "'+('medium_tree' if report['family'] in UNDERSTORY else 'hero')+'"\nlayer = "'+('understory' if report['family'] in UNDERSTORY else 'tree')+f'"\ndensity_per_m2 = {density}\ncatalog_faces = {report["unique_triangles"]}\n'
    args.manifest.parent.mkdir(parents=True, exist_ok=True)
    args.manifest.write_text(manifest)


if __name__ == '__main__':
    main()
