"""Pack a narrow five-blade bamboo tip into an unused quadrant for whole LODs."""

import numpy as np
from PIL import Image

import close_foliage as cf


def material_maps(out):
    maps = cf.maps('broad', out)
    bounds, _ = cf.unit_bounds('broad', 3)
    base = Image.open(out / maps['base_color']).convert('RGBA')
    tile = base.width // 2
    mask = base.crop(bounds).getchannel('A')
    # Blade base and tip in the tight cluster rectangle (image space).
    blades = [(.42,.94,.03,.43), (.45,.95,.24,.18), (.48,.92,.52,.02),
              (.50,.92,.80,.15), (.53,.94,.97,.40)]
    directory = out / 'textures'
    directory.mkdir(exist_ok=True)
    for role, source in maps.items():
        atlas = Image.open(out / source).convert('RGBA')
        blade = atlas.crop(bounds)
        blade.putalpha(mask)
        cluster = Image.new('RGBA', (tile, tile))
        for x, y, tx, ty in blades:
            axis = np.array([tx-x, ty-y])
            # Card width is 40% of its length. Form the transverse axis in metres.
            across = np.array([-axis[1]/.4, axis[0]*.4]) * .09
            inverse = np.linalg.inv(np.column_stack([across, -axis])) / tile
            offset = -inverse @ ((np.array([tx, ty]) - across/2) * tile)
            transform = np.column_stack([inverse, offset]) * [[blade.width], [blade.height]]
            layer = blade.transform(cluster.size, Image.Transform.AFFINE, transform.ravel(),
                                    Image.Resampling.BICUBIC)
            cluster.alpha_composite(layer)
        atlas.paste(cluster, (0, 0))
        path = directory / f'arrow-bamboo-{role}.png'
        atlas.save(path)
        maps[role] = path.relative_to(out).as_posix()
    return maps


def author_clusters(mesh):
    points = np.array(mesh.GetPrim().GetAttribute('forest:leafCardPoints').Get()).reshape(-1,4,3)
    # Widen each original 1:10 blade chord to a 4:10 group of narrow blades.
    across = (points[:,1] - points[:,0]) * 1.5
    points[:,[0,3]] -= across[:,None]
    points[:,[1,2]] += across[:,None]
    mesh.GetPrim().GetAttribute('forest:leafCardPoints').Set(points.reshape(-1,3).tolist())
    uvs = [(0,.5),(.5,.5),(.5,1),(0,1)] * len(points)
    mesh.GetPrim().GetAttribute('forest:leafCardUVs').Set(uvs)
