"""Bake nested, fixed-in-space projections of the three European beech twigs."""
from copy import deepcopy

import numpy as np
from PIL import Image
from scipy.ndimage import distance_transform_edt
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components


TILE = 128
GRID = 16


def leaf_groups(vertices, triangles):
    # Weld UV/normal seams only for finding the connected source leaf blades.
    points, welded = np.unique(vertices[:, :3], axis=0, return_inverse=True)
    corners = welded[triangles]
    graph = coo_matrix((np.ones(corners.size, dtype=bool),
                        (corners.ravel(), np.roll(corners, 1, axis=1).ravel())),
                       shape=(len(points), len(points)))
    _, labels = connected_components(graph, directed=False)
    blades = labels[corners[:, 0]]
    centers = np.array([points[labels == blade].mean(axis=0) for blade in np.unique(blades)])
    groups = [np.unique(blades)]
    for depth in range(1, 6):
        children = []
        for group in groups:
            if len(group) < 2:
                children.append(group)
                continue
            coords = centers[group]
            axis = np.ptp(coords, axis=0).argmax()
            children.extend(np.array_split(group[np.argsort(coords[:, axis], kind='stable')], 2))
        groups = children
        if depth >= 2:
            yield [triangles[np.isin(blades, group)] for group in groups]


def project(vertices, indices, texture, cutoff, atlas, slot, grid=GRID):
    faces = vertices[indices]
    pos = faces[:, :, :3].astype(float)
    center = pos.reshape(-1, 3).mean(axis=0)
    # Lay the patch along its branch and face it toward the prevailing blade normal.
    normals = np.cross(pos[:, 1] - pos[:, 0], pos[:, 2] - pos[:, 0])
    unit = normals / np.maximum(np.linalg.norm(normals, axis=1, keepdims=True), 1e-20)
    normal = np.linalg.eigh(normals.T @ unit)[1][:, -1]
    flat = (pos - center).reshape(-1, 3)
    flat -= np.outer(flat @ normal, normal)
    right = np.linalg.svd(flat, full_matrices=False)[2][0]
    up = np.cross(normal, right)
    axes = np.array([right, up])
    xy = (pos - center) @ axes.T
    low, high = xy.min(axis=(0, 1)), xy.max(axis=(0, 1))
    pad = (high - low) * 2 / (TILE - 4)
    low, high = low - pad, high + pad
    pixels = (xy - low) / (high - low) * TILE
    depths = (pos - center) @ normal
    rgb = np.zeros((TILE, TILE, 4), dtype=np.uint8)
    zbuf = np.full((TILE, TILE), -np.inf)
    for tri, depth, uv in zip(pixels, depths, faces[:, :, 6:8]):
        a, b, c = tri
        basis = np.column_stack((b-a, c-a))
        if abs(np.linalg.det(basis)) < 1e-9:
            continue
        x0, y0 = np.floor(tri.min(axis=0)).astype(int)
        x1, y1 = np.ceil(tri.max(axis=0)).astype(int)
        y, x = np.mgrid[y0:y1, x0:x1].reshape(2, -1)
        u, v = np.linalg.inv(basis) @ (np.stack((x, y)) + .5 - a[:, None])
        weights = np.column_stack((1-u-v, u, v))
        s, t = (weights @ uv).T % 1
        sample = texture[np.minimum(((1-t)*texture.shape[0]).astype(int), texture.shape[0]-1),
                         (s*texture.shape[1]).astype(int)]
        row = TILE-1-y
        z = weights @ depth
        keep = (weights.min(axis=1) >= 0) & (sample[:, 3] >= cutoff) & (z > zbuf[row, x])
        zbuf[row[keep], x[keep]] = z[keep]
        rgb[row[keep], x[keep]] = sample[keep]
    # Transparent gutters inherit the nearest leaf's RGB for filtered mipmaps.
    iy, ix = distance_transform_edt(rgb[:, :, 3] == 0, return_indices=True)[1]
    rgb[:, :, :3] = rgb[iy, ix, :3]
    col, row = slot % grid, slot // grid
    atlas.paste(Image.fromarray(rgb), (col*TILE, row*TILE))
    corners = np.array([[0, 0], [1, 0], [1, 1], [0, 1]])
    return dict(points=(center + (low + corners*(high-low)) @ axes).tolist(),
                uvs=((corners + [col, grid-1-row])/grid).tolist())


def prepare(scene, directory):
    atlas = Image.new('RGBA', (GRID*TILE, GRID*TILE))
    slot = 0
    projections = {}
    for mesh in scene['meshes']:
        mat = scene['materials'][mesh['material']]
        # USD names every surface "UnrealMaterial". Voxel tint lookup needs
        # unique material names to distinguish bark from foliage.
        mat['name'] = mat['usd_material']
        if not mat['leaf']:
            continue
        path = directory/'geometry.bin'
        vertices = np.memmap(path, '<f4', 'r', offset=mesh['vertex_offset'], shape=(mesh['vertex_count'], 8))
        indices = np.memmap(path, '<u4', 'r', offset=mesh['index_offset'], shape=(mesh['triangles'], 3))
        texture = np.asarray(Image.open(directory/mat['textures']['base_color']['file']).convert('RGBA'))
        tiers = []
        for groups in leaf_groups(vertices, indices):
            tier = []
            for group in groups:
                if slot >= GRID**2:
                    raise ValueError('beech twig atlas overflow')
                tier.append(project(vertices, group, texture, 255*mat['alpha_cutoff'], atlas, slot))
                slot += 1
            tiers.append(tier)
        projections[mesh['material']] = tiers
    atlas_file = 'textures/beech-twigs.png'
    atlas.save(directory/atlas_file)
    material = deepcopy(scene['materials'][next(iter(projections))])
    material['name'] = 'Beech projected leaves'
    for role in ['base_color', 'opacity']:
        material['textures'][role]['file'] = atlas_file
    scene['beech_projections'] = projections
    scene['materials'].append(material)
