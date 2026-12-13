"""Bake complete lateral shoots and leaf whorls of alpine understory shrubs."""
from copy import deepcopy

import numpy as np
from PIL import Image
from scipy.ndimage import binary_dilation

from beech_lod import TILE, project


def shoot_groups(faces, form):
    # Both close_foliage generators start with a two-segment woody axis.
    axis = faces[:20]
    if form == 'juniper':
        # Eight alternating pairs. Keep adjacent sprays on the same side
        # together, then merge each side into a single fan.
        shoots = faces[20:].reshape(16, 40, 3)
        sides = [shoots[::2], shoots[1::2]]
        fine = [axis, *shoots]
        medium = [axis, *(pair.reshape(-1, 3) for side in sides for pair in np.split(side, 4))]
        coarse = [axis, *(side.reshape(-1, 3) for side in sides)]
        return [fine, medium, coarse, [faces]]
    if form == 'rhododendron':
        # Three whorls of five bent blades, each with its own petiole.
        whorls = faces[20:].reshape(3, 5, 16, 3)
        fine = [axis, *whorls.reshape(15, 16, 3)]
        medium = [axis, *(part.reshape(-1, 3) for ring in whorls for part in np.array_split(ring, 3))]
        return [fine, medium, [axis, *whorls.reshape(3, 80, 3)], [axis, faces[20:]]]
    raise ValueError(f'unsupported shrub form {form}')


def prepare(scene, directory, form):
    mesh, = [m for m in scene['meshes'] if m['prototype_id'] >= 0]
    path = directory/'geometry.bin'
    vertices = np.memmap(path, '<f4', 'r', offset=mesh['vertex_offset'], shape=(mesh['vertex_count'], 8))
    faces = np.memmap(path, '<u4', 'r', offset=mesh['index_offset'], shape=(mesh['triangles'], 3))
    material = deepcopy(scene['materials'][mesh['material']])
    texture = np.asarray(Image.open(directory/material['textures']['base_color']['file']).convert('RGBA'))
    grid = 8
    atlas = Image.new('RGBA', (grid*TILE, grid*TILE))
    cards = {}

    def patch(indices):
        key = indices.tobytes()
        if key not in cards:
            if len(cards) >= grid**2:
                raise ValueError('shrub atlas overflow')
            cards[key] = project(vertices, indices, texture, 255*material['alpha_cutoff'],
                                 atlas, len(cards), grid)
        return cards[key]

    mesh['projected_tiers'] = [[patch(group) for group in tier] for tier in shoot_groups(faces, form)]
    # Only the whole-shrub chain changes. Near geometry keeps its original
    # material and the full resolution of its normal and roughness maps.
    mesh['leaf_cards'] = []
    if form == 'juniper':
        # A needle often samples as a single texel. Restore its width in
        # the two-texel gutter before calibration can stretch the whole fan.
        alpha = np.asarray(atlas.getchannel('A')) >= 128
        atlas.putalpha(Image.fromarray(binary_dilation(alpha).astype(np.uint8)*255))
    atlas_file = 'textures/shrub-shoots.png'
    atlas.save(directory/atlas_file)
    material['name'] = 'Alpine shrub shoots'
    material['textures'] = {role: dict(material['textures'][role], file=atlas_file)
                            for role in ('base_color', 'opacity')}
    scene['materials'].append(material)
    scene['shrub_shoots'] = True
