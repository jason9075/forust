"""Generate three Z-up, metre-scale Taiwan silvergrass USDZs.

Each tussock has 14 shoots of five folded leaves, with 12, five or zero
flowering culms. The rachis carries separately curved, alpha-masked racemes.
Keep the UVs continuous along each ribbon so the baker can simplify its
curvature at distance while retaining the tapered tip. Both foliage materials
carry a tangent-space relief map and the engine's subsurface weight.

From the repository root, run:
    flock /tmp/rust-forest-build.lock tools/capped 12 -- ~/.local/bin/blender -b \
        --factory-startup --python-exit-code 1 -P tools/gen_miscanthus_blender.py
"""

import math
from pathlib import Path
import random
import tempfile

import bpy
from mathutils import Vector
import numpy as np
import OpenImageIO as oiio
from pxr import Sdf, Usd, UsdGeom, UsdShade, UsdUtils

DEST = Path(__file__).resolve().parents[1] / "assets/close"
UP = Vector((0, 0, 1))


def write_image(path, pixels):
    h, w, channels = pixels.shape
    spec = oiio.ImageSpec(w, h, channels, oiio.UINT8)
    output = oiio.ImageOutput.create(str(path))
    output.open(str(path), spec)
    output.write_image(np.clip(pixels, 0, 255).astype(np.uint8))
    output.close()


def normal_from_height(path, height):
    dy, dx = np.gradient(height)
    # Image rows run opposite texture V.
    normals = np.stack((-dx, dy, np.ones_like(dx)), axis=-1)
    normals /= np.linalg.norm(normals, axis=-1, keepdims=True)
    write_image(path, (normals*.5 + .5)*255)


def make_textures(folder):
    # Four lengthwise leaf lanes, including one with an older bronze tip.
    y, x = np.mgrid[:512, :256]
    t = 1 - y / 511
    lane = x // 64
    u = ((x % 64) - 31.5) / 31.5
    rib = np.exp(-(u / .085)**2)
    veins = .055 * np.cos(u * 45 + .75 * np.sin(t * 8))
    light = (.61 + .39 * t + .11 * lane + .27 * rib + veins)
    leaf = np.empty((512, 256, 4))
    for i, base in enumerate((77, 111, 46)):
        leaf[:, :, i] = base * light + (lane == 3) * t**5 * (58, 26, 8)[i]
    leaf[:, :, 3] = np.clip((1 - .76*t**8 - abs(u)) * 4000, 0, 255)
    write_image(folder / "leaf.png", leaf)
    normal_from_height(folder / "leaf_normal.png", rib*1.6 + veins*2)

    # A single slender raceme with bilateral spikelets and several diverging
    # hairs per spikelet. The mesh bends and orients each raceme independently.
    h, w = 512, 128
    plume = np.empty((h, w, 4))
    plume[:, :, :3] = (184, 160, 116)
    plume[:, :, 3] = 0

    def stroke(x0, y0, x1, y1, radius, color):
        left, right = max(0, int(min(x0, x1)-radius-1)), min(w, math.ceil(max(x0, x1)+radius+2))
        top, bottom = max(0, int(min(y0, y1)-radius-1)), min(h, math.ceil(max(y0, y1)+radius+2))
        yy, xx = np.mgrid[top:bottom, left:right]
        dx, dy = x1-x0, y1-y0
        f = np.clip(((xx-x0)*dx + (yy-y0)*dy) / max(.001, dx*dx + dy*dy), 0, 1)
        alpha = np.clip(radius + .55 - np.hypot(xx-x0-f*dx, yy-y0-f*dy), 0, 1)
        patch = plume[top:bottom, left:right]
        patch[:, :, :3] += (color - patch[:, :, :3]) * alpha[:, :, None]
        np.maximum(patch[:, :, 3], alpha*255, out=patch[:, :, 3])

    rng = random.Random(51)
    stroke(64, 511, 64, 9, 2, np.array((186, 158, 102)))
    for y in range(36, 495, 5):
        for side in (-1, 1):
            reach = side * (10 + 35 * math.sin(math.pi*y/h)**.7) * rng.uniform(.48, 1)
            tip_y = y - rng.uniform(14, 33)
            # T52: tan, not cream. Backlit silver comes from the engine's
            # transmission; cream albedo rendered blue-white and overexposed.
            color = np.array((206, 182, 138)) * rng.uniform(.83, 1.03)
            stroke(64, y, 64+reach*.63, tip_y, 3.0, color)
            for _ in range(4):
                stroke(64+reach*.37, (y+tip_y)/2, 64+reach*rng.uniform(.75, 1.22),
                       tip_y-rng.uniform(9, 32), rng.uniform(1.1, 2.1), color+10)
    # A solid ochre swatch for culms stays opaque through the filtered mips.
    plume[-16:, :, :] = (167, 150, 91, 255)
    write_image(folder / "raceme.png", plume)
    normal_from_height(folder / "raceme_normal.png", plume[:, :, 3]/255*.74)


class Ribbons:
    def __init__(self):
        self.vertices = []
        self.faces = []
        self.uv = []

    def add(self, sections):
        previous = None
        for section in sections:
            row = []
            for point, uv in section:
                row.append(len(self.vertices))
                self.vertices.append(tuple(point))
                self.uv.append(uv)
            if previous:
                for a, b, c, d in zip(previous, previous[1:], row, row[1:]):
                    self.faces.extend(((a, b, d), (a, d, c)))
            previous = row

    def link(self, name):
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata(self.vertices, [], self.faces)
        uv = mesh.uv_layers.new(name="st")
        for loop in mesh.loops:
            uv.data[loop.index].uv = self.uv[loop.vertex_index]
        for poly in mesh.polygons:
            poly.use_smooth = True
        obj = bpy.data.objects.new(name, mesh)
        bpy.context.scene.collection.objects.link(obj)


def bearing(angle):
    return Vector((math.cos(angle), math.sin(angle), 0))


def grow(seed, flower_count):
    rng = random.Random(seed)
    leaves, sprays, stems = Ribbons(), Ribbons(), Ribbons()
    for shoot in range(14):
        phi = shoot*2.4 + rng.uniform(-.3, .3)
        root = bearing(phi) * rng.uniform(.05, .36)
        for j in range(5):
            direction = bearing(phi + (j-2)*.87 + rng.uniform(-.45, .45))
            side = UP.cross(direction)
            reach = rng.uniform(.33, .94)
            rise = rng.uniform(.75, 1.28)
            drop = rng.uniform(.24, .88)
            breadth = rng.uniform(.009, .018)
            twist = rng.uniform(-.7, .7)
            lane = rng.randrange(4)
            sections = []
            for k in range(37):
                t = k/36
                center = (root + direction*reach*t**1.55 + side*(twist*.12*t*t)
                          + UP*rise*(math.sin(t*math.pi*.66) - drop*t**3*.6))
                half = breadth*(.54+.64*math.sin(t*math.pi))*(1-.86*t**2)
                width = side + UP*(twist*t)
                sections.append([(center + width*(s*half) + direction*((1-abs(s))*.28*half),
                                  ((lane+.5+s*.49)/4, .002+.996*t)) for s in (-1, 0, 1)])
            leaves.add(sections)

        if shoot >= flower_count:
            continue
        direction = bearing(phi + rng.uniform(-.6, .6))
        wind = Vector((.7, .2, 0)) + direction*.36
        side = UP.cross(direction)
        height = rng.uniform(1.36, 1.68)
        def culm(t):
            return root + direction*(.24*t*t) + wind*(.18*t**3) + UP*(height*t)
        # Two intersecting narrow ribbons keep the thin culm visible end-on.
        for axis in (direction, side):
            stems.add([[(culm(k/12) + axis*(s*.003*(1-.45*k/12)), (.5+s*.025, .016))
                        for s in (-1, 1)] for k in range(13)])
        def rachis(t):
            return culm(1) + wind*(.30*t) + UP*(.48*t - .15*t*t)
        stems.add([[(rachis(k/10) + side*(s*.002), (.5+s*.025, .016))
                    for s in (-1, 1)] for k in range(11)])
        for j in range(20):
            t = j/20
            origin = rachis(t)
            outward = bearing(j*2.4 + phi)
            length = (.12 + .16*(1-t)) * rng.uniform(.8, 1.12)
            front = (wind*.93 + outward*.70).normalized()
            horizontal = UP.cross(front)
            sections = []
            for k in range(9):
                f = k/8
                center = origin + front*(length*f) + UP*(length*(1.32*f - .88*f*f))
                half = .030*(.54+.52*math.sin(math.pi*f))*(1-.58*f)
                sections.append([(center + (horizontal+UP*.32)*(s*half), (.5+s*.495, .035+.962*f))
                                 for s in (-1, 1)])
            sprays.add(sections)
    leaves.link("GrassLeaves")
    if flower_count:
        stems.link("GrassCulms")
        sprays.link("GrassSilk")


def material(stage, name, texture, transmission):
    path = "/Grass/Looks/" + name
    mat = UsdShade.Material.Define(stage, path)
    surface = UsdShade.Shader.Define(stage, path+"/Surface")
    surface.CreateIdAttr("UsdPreviewSurface")
    mat.CreateSurfaceOutput().ConnectToSource(surface.ConnectableAPI(), "surface")
    st = UsdShade.Shader.Define(stage, path+"/ST")
    st.CreateIdAttr("UsdPrimvarReader_float2")
    st.CreateInput("varname", Sdf.ValueTypeNames.Token).Set("st")
    tex = UsdShade.Shader.Define(stage, path+"/Color")
    tex.CreateIdAttr("UsdUVTexture")
    tex.CreateInput("file", Sdf.ValueTypeNames.Asset).Set(Sdf.AssetPath(texture))
    tex.CreateInput("sourceColorSpace", Sdf.ValueTypeNames.Token).Set("sRGB")
    tex.CreateInput("st", Sdf.ValueTypeNames.Float2).ConnectToSource(st.ConnectableAPI(), "result")
    for key, kind, output in (("diffuseColor", Sdf.ValueTypeNames.Color3f, "rgb"),
                              ("opacity", Sdf.ValueTypeNames.Float, "a")):
        surface.CreateInput(key, kind).ConnectToSource(tex.ConnectableAPI(), output)
    normal = UsdShade.Shader.Define(stage, path+"/Normal")
    normal.CreateIdAttr("UsdUVTexture")
    normal.CreateInput("file", Sdf.ValueTypeNames.Asset).Set(
        Sdf.AssetPath(texture.replace(".png", "_normal.png")))
    normal.CreateInput("sourceColorSpace", Sdf.ValueTypeNames.Token).Set("raw")
    normal.CreateInput("scale", Sdf.ValueTypeNames.Float4).Set((2, 2, 2, 1))
    normal.CreateInput("bias", Sdf.ValueTypeNames.Float4).Set((-1, -1, -1, 0))
    normal.CreateInput("st", Sdf.ValueTypeNames.Float2).ConnectToSource(st.ConnectableAPI(), "result")
    surface.CreateInput("normal", Sdf.ValueTypeNames.Normal3f).ConnectToSource(normal.ConnectableAPI(), "rgb")
    for key, val in (("opacityThreshold", .5), ("roughness", .83),
                     ("forest:subsurfaceWeight", transmission)):
        surface.CreateInput(key, Sdf.ValueTypeNames.Float).Set(val)
    return mat


def build(name, seed, heads, folder):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    grow(seed, heads)
    source = folder / (name+".usdc")
    bpy.ops.wm.usd_export(filepath=str(source), root_prim_path="/Grass", export_materials=False,
                          rename_uvmaps=False, export_animation=False)
    stage = Usd.Stage.Open(str(source))
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    for prim in list(stage.Traverse()):
        if not prim.IsA(UsdGeom.Mesh):
            continue
        leaves = "GrassLeaves" in str(prim.GetPath())
        mat = material(stage, prim.GetName(), "leaf.png" if leaves else "raceme.png",
                       .55 if leaves else .88)
        UsdShade.MaterialBindingAPI.Apply(prim).Bind(mat)
        UsdGeom.Mesh(prim).CreateDoubleSidedAttr(True)
    stage.GetRootLayer().Save()
    packed = folder / (name+".usdz")
    if not UsdUtils.CreateNewUsdzPackage(str(source), str(packed)):
        raise RuntimeError(f"Cannot package {name}")
    packed.replace(DEST / packed.name)


with tempfile.TemporaryDirectory(dir=DEST) as temp:
    folder = Path(temp)
    make_textures(folder)
    for variant, seed, heads in (("bloom", 5101, 12), ("half", 5102, 5), ("leaf", 5103, 0)):
        build("miscanthus_"+variant, seed, heads, folder)
