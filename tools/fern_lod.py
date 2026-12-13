"""Keep the arch and every pinna of close_foliage.frond in whole-plant LODs."""
from copy import deepcopy

import numpy as np
from PIL import Image

from beech_lod import TILE, project


def split_frond(vertices, triangles):
    # close_foliage.frond starts with an 18-ring triangular tube (two caps).
    # Each lateral is a capped three-ring tube + 16 quads.
    width = 14 + 16 * 2
    count, extra = divmod(len(triangles) - 104, width)
    if extra or not 0 < count < 64 or count % 2:
        raise ValueError('unexpected fern pinna topology')
    sides = triangles[:102].reshape(17, 6, 3)
    rings = np.vstack((sides[:, ::2, 0], sides[-1, ::2, 2]))
    points = vertices[rings, :3]
    centers = points.mean(axis=1)
    if not np.all(np.diff(centers[:, 1]) > 0):
        raise ValueError('expected ordered rachis rings')
    return centers, np.linalg.norm(points[0, 0]-centers[0]), triangles[104:].reshape(count, width, 3)


def rachis(centers, radius, segments, crossed):
    # Shared edges across adjacent strips. A second ribbon keeps the axis
    # visible edge-on where the triangle budget allows it.
    path = centers[np.rint(np.linspace(0, len(centers)-1, segments+1)).astype(int)]
    lateral = np.tile([1., 0., 0.], (len(path), 1))
    axes = [lateral]
    if crossed:
        axes.append(np.cross(lateral, np.gradient(path, axis=0)))
    for axis in axes:
        offset = axis * (radius / np.linalg.norm(axis, axis=1, keepdims=True))
        left, right = path-offset, path+offset
        for i in range(segments):
            yield dict(points=[left[i].tolist(), right[i].tolist(), right[i+1].tolist(), left[i+1].tolist()],
                       uvs=[[.94,.01],[.99,.01],[.99,.06],[.94,.06]])


def prepare(scene, directory, form):
    mesh, = [m for m in scene['meshes'] if m['prototype_id'] >= 0]
    path = directory/'geometry.bin'
    vertices = np.memmap(path, '<f4', 'r', offset=mesh['vertex_offset'], shape=(mesh['vertex_count'], 8))
    faces = np.memmap(path, '<u4', 'r', offset=mesh['index_offset'], shape=(mesh['triangles'], 3))
    centers, radius, pinnae = split_frond(vertices, faces)
    material = deepcopy(scene['materials'][mesh['material']])
    texture = np.asarray(Image.open(directory/material['textures']['base_color']['file']).convert('RGBA'))
    # Use a compact atlas. The last cell is the stem's opaque source texel.
    grid = 8
    atlas = Image.new('RGBA', (grid*TILE, grid*TILE))
    u, v = vertices[faces[0, 0], 6:8] % 1
    color = texture[int((1-v)*len(texture)) % len(texture), int(u*texture.shape[1]) % texture.shape[1]]
    atlas.paste(tuple(color), ((grid-1)*TILE, (grid-1)*TILE, grid*TILE, grid*TILE))
    cards = [project(vertices, group, texture, 255*material['alpha_cutoff'], atlas, slot, grid)
             for slot, group in enumerate(pinnae)]
    coarse = cards
    if form == 'feather':
        # Fit 11 long fronds into 700 faces. Merge neighbouring pinnae
        # at each end on the same side, keeping all their leaf silhouettes.
        if len(cards) != 28:
            raise ValueError('expected 14 pairs on a feather fern')
        coarse = cards[4:-4]
        for i in (0, 1, 24, 25):
            group = np.vstack((pinnae[i], pinnae[i+2]))
            coarse.append(project(vertices, group, texture, 255*material['alpha_cutoff'],
                                  atlas, len(cards) + i, grid))
    tiers = [cards + list(rachis(centers, radius, 17, True)),
             cards + list(rachis(centers, radius, 10, True)),
             coarse + list(rachis(centers, radius, 6, False))]
    atlas_file = 'textures/fern-pinnae.png'
    atlas.save(directory/atlas_file)
    material['name'] = 'Fern pinnae'
    material['textures'] = {role: dict(material['textures'][role], file=atlas_file)
                            for role in ('base_color', 'opacity')}
    scene['materials'].append(material)
    mesh['projected_tiers'] = [[], *tiers]
    scene['fern_ribbons'] = True
