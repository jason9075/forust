"""Blender side of tools/spray_cards.py: render each leaf prototype into a card.

Run: blender -b --factory-startup -P tools/blender_spray_render.py -- JOB.json
The job lists every spray (triangles already in the card frame: x right, y up,
z toward the viewer) and the source leaf textures. Each pass renders the raw
texture value as emission, so 8-bit encodings (sRGB base, raw normal/data)
survive unchanged; the normal pass renders the shaded tangent-space normal in
card space. Output: one float32 .npy (H, W, 4) per spray and pass, straight
(unpremultiplied) RGB with antialiased coverage in A.
"""
import json
import sys

import bpy
import numpy as np

job = json.load(open(sys.argv[sys.argv.index('--') + 1]))
scene = bpy.context.scene
for o in list(bpy.data.objects):
    bpy.data.objects.remove(o)
scene.render.engine = 'CYCLES'
scene.cycles.device = 'CPU'
scene.cycles.samples = job.get('samples', 48)
scene.cycles.use_denoising = False
scene.cycles.max_bounces = 0
scene.cycles.transparent_max_bounces = 64
scene.cycles.pixel_filter_type = 'BLACKMAN_HARRIS'
scene.cycles.filter_width = 1.2
scene.render.film_transparent = True
scene.view_settings.view_transform = 'Standard'
scene.view_settings.look = 'None'
scene.render.image_settings.file_format = 'OPEN_EXR'
scene.render.image_settings.color_depth = '32'
scene.render.image_settings.color_mode = 'RGBA'
scene.world = bpy.data.worlds.new('none')

cam_data = bpy.data.cameras.new('cam')
cam_data.type = 'ORTHO'
cam = bpy.data.objects.new('cam', cam_data)
scene.collection.objects.link(cam)
scene.camera = cam

images = {}


def image(path):
    if path not in images:
        img = bpy.data.images.load(path)
        img.colorspace_settings.name = 'Non-Color'
        img.alpha_mode = 'STRAIGHT'
        images[path] = img
    return images[path]


def material(textures, pass_name):
    m = bpy.data.materials.new(pass_name)
    m.use_nodes = True
    nt = m.node_tree
    nt.nodes.clear()
    out = nt.nodes.new('ShaderNodeOutputMaterial')
    uv = nt.nodes.new('ShaderNodeUVMap')
    uv.uv_map = 'st'
    base = nt.nodes.new('ShaderNodeTexImage')
    base.image = image(textures['base'])
    base.interpolation = 'Closest' if job.get('closest') else 'Linear'
    nt.links.new(uv.outputs['UV'], base.inputs['Vector'])
    cut = nt.nodes.new('ShaderNodeMath')
    cut.operation = 'GREATER_THAN'
    cut.inputs[1].default_value = job['threshold']
    nt.links.new(base.outputs['Alpha'], cut.inputs[0])
    emit = nt.nodes.new('ShaderNodeEmission')
    if pass_name == 'normal':
        tex = nt.nodes.new('ShaderNodeTexImage')
        tex.image = image(textures['normal'])
        nt.links.new(uv.outputs['UV'], tex.inputs['Vector'])
        nm = nt.nodes.new('ShaderNodeNormalMap')
        nm.uv_map = 'st'
        nt.links.new(tex.outputs['Color'], nm.inputs['Color'])
        geo = nt.nodes.new('ShaderNodeNewGeometry')
        # Double-sided leaves: a back face shows its flipped normal.
        flip = nt.nodes.new('ShaderNodeMath')
        flip.operation = 'MULTIPLY_ADD'
        flip.inputs[1].default_value = -2.0
        flip.inputs[2].default_value = 1.0
        nt.links.new(geo.outputs['Backfacing'], flip.inputs[0])
        signed = nt.nodes.new('ShaderNodeVectorMath')
        signed.operation = 'SCALE'
        nt.links.new(nm.outputs['Normal'], signed.inputs[0])
        nt.links.new(flip.outputs[0], signed.inputs['Scale'])
        xf = nt.nodes.new('ShaderNodeVectorTransform')
        xf.vector_type = 'NORMAL'
        xf.convert_from = 'WORLD'
        xf.convert_to = 'CAMERA'
        nt.links.new(signed.outputs[0], xf.inputs[0])
        # Blender camera space looks down -Z; the card normal faces the camera.
        flipz = nt.nodes.new('ShaderNodeVectorMath')
        flipz.operation = 'MULTIPLY'
        flipz.inputs[1].default_value = (1.0, 1.0, -1.0)
        nt.links.new(xf.outputs[0], flipz.inputs[0])
        enc = nt.nodes.new('ShaderNodeVectorMath')
        enc.operation = 'MULTIPLY_ADD'
        enc.inputs[1].default_value = (.5, .5, .5)
        enc.inputs[2].default_value = (.5, .5, .5)
        nt.links.new(flipz.outputs[0], enc.inputs[0])
        nt.links.new(enc.outputs[0], emit.inputs['Color'])
    else:
        tex = base if pass_name == 'base' else nt.nodes.new('ShaderNodeTexImage')
        if pass_name != 'base':
            tex.image = image(textures[pass_name])
            nt.links.new(uv.outputs['UV'], tex.inputs['Vector'])
        nt.links.new(tex.outputs['Color'], emit.inputs['Color'])
    mix = nt.nodes.new('ShaderNodeMixShader')
    nt.links.new(cut.outputs[0], mix.inputs['Fac'])
    nt.links.new(nt.nodes.new('ShaderNodeBsdfTransparent').outputs[0], mix.inputs[1])
    nt.links.new(emit.outputs[0], mix.inputs[2])
    nt.links.new(mix.outputs[0], out.inputs['Surface'])
    return m


for spray in job['sprays']:
    tris = np.asarray(spray['positions'], np.float32).reshape(-1, 3)
    uvs = np.asarray(spray['uvs'], np.float32).reshape(-1, 2)
    mesh = bpy.data.meshes.new(spray['name'])
    n = len(tris)
    mesh.from_pydata(tris.tolist(), [], [(i, i + 1, i + 2) for i in range(0, n, 3)])
    layer = mesh.uv_layers.new(name='st')
    layer.data.foreach_set('uv', uvs.ravel())
    normals = np.asarray(spray['normals'], np.float32).reshape(-1, 3)
    if len(normals) == n:
        mesh.polygons.foreach_set('use_smooth', [True] * (n // 3))
        mesh.normals_split_custom_set(normals.tolist())
    obj = bpy.data.objects.new(spray['name'], mesh)
    scene.collection.objects.link(obj)
    w, h = spray['size_m']
    cam.location = (w * .5, h * .5, spray['depth_m'] + 10.0)
    cam.rotation_euler = (0, 0, 0)
    cam_data.ortho_scale = max(w, h)
    cam_data.clip_end = 100.0
    px_w, px_h = spray['pixels']
    scene.render.resolution_x = px_w
    scene.render.resolution_y = px_h
    scene.render.resolution_percentage = 100
    # Pixel counts match the rectangle aspect (spray_cards.py); the composer
    # resamples into the atlas cell, whose stretch the card UVs undo.
    for pass_name in [p for p in job['passes'] if p in spray['textures']]:
        obj.data.materials.clear()
        obj.data.materials.append(material(spray['textures'], pass_name))
        path = f"{job['out']}/{spray['name']}-{pass_name}.exr"
        scene.render.filepath = path
        bpy.ops.render.render(write_still=True)
        img = bpy.data.images.load(path)
        px = np.array(img.pixels[:], np.float32).reshape(px_h, px_w, 4)[::-1]
        bpy.data.images.remove(img)
        a = px[..., 3:4]
        px[..., :3] = np.where(a > 1e-4, px[..., :3] / np.maximum(a, 1e-4), 0)
        np.save(path[:-4] + '.npy', px)
    bpy.data.objects.remove(obj)
