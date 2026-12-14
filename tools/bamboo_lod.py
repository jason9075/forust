"""Project an authored bamboo branchlet into its own material atlas quadrant."""
import numpy as np
from PIL import Image

import close_foliage as cf


def leaf_atlas(path, role):
    # Keep the native blade at lower right. The two age classes share
    # veins, alpha and normals. Project both from the same UVs as L0.
    pixels = np.array(Image.open(path).convert('RGBA'))
    half = pixels.shape[0]//2
    blade = pixels[half:, half:].copy()
    pixels[:, :half] = 0
    for row, tint in enumerate(((2.35, 1.99, 1.85), (1.49, 1.55, 1.49))):
        patch = pixels[row*half:(row+1)*half, half:]
        patch[:] = blade
        if role == 'base_color':
            patch[:, :, :3] = np.minimum(255, blade[:, :, :3]*tint)
    return pixels


def grove_maps(out, name):
    """Use the same fresh and mature blades as the smaller arrow bamboo."""
    maps = cf.maps('broad', out)
    for role, source in maps.items():
        path = out/'textures'/f'{name}-{role}.png'
        path.parent.mkdir(exist_ok=True)
        Image.fromarray(leaf_atlas(out/source, role)).save(path)
        maps[role] = path.relative_to(out).as_posix()
    return maps


def author_branchlet(proto, out, name):
    # Rasterize the actual triangles and source UVs into the shoot's local XY
    # plane. Store a source-texel lookup once, shared by every material map.
    maps = cf.maps('broad', out)
    base = leaf_atlas(out/maps['base_color'], 'base_color')
    tile = base.shape[0] // 2
    p = np.asarray(proto.points)
    uv = np.asarray(proto.uvs)
    lo, hi = p.min(axis=0), p.max(axis=0)
    xy = (p[:, :2]-lo[:2])/(hi-lo)[:2]*(tile-4)+2
    lookup = np.full((tile, tile, 2), -1, dtype=int)
    depth = np.full((tile, tile), -np.inf)
    for tri in np.asarray(proto.indices).reshape(-1, 3):
        a, b, c = xy[tri]
        matrix = np.column_stack((b-a, c-a))
        if abs(np.linalg.det(matrix)) < 1e-6:
            continue
        x0, y0 = np.floor(xy[tri].min(axis=0)).astype(int)
        x1, y1 = np.ceil(xy[tri].max(axis=0)).astype(int)
        y, x = np.mgrid[y0:y1, x0:x1]
        u, v = np.linalg.inv(matrix) @ (np.array([x.ravel(), y.ravel()]).T+.5-a).T
        weights = np.column_stack((1-u-v, u, v))
        tu, tv = (weights @ uv[tri]).T
        tx = (tu*base.shape[1]).astype(int) % base.shape[1]
        ty = ((1-tv)*base.shape[0]).astype(int) % base.shape[0]
        row, col = tile-1-y.ravel(), x.ravel()
        z = weights @ p[tri, 2]
        keep = (weights.min(axis=1)>=0) & (base[ty,tx,3]>=128) & (z>depth[row,col])
        depth[row[keep],col[keep]] = z[keep]
        lookup[row[keep],col[keep]] = np.column_stack((ty[keep], tx[keep]))
    visible = np.isfinite(depth)
    sy, sx = lookup[visible].T
    for role in maps:
        atlas = base if role == 'base_color' else leaf_atlas(out/maps[role], role)
        patch = np.zeros((tile,tile,4), dtype=np.uint8)
        patch[visible] = atlas[sy,sx]
        patch[:,:,3] = visible.astype(np.uint8)*255
        atlas[:tile, :tile] = patch
        path = out/'textures'/f'{name}-{role}.png'
        path.parent.mkdir(exist_ok=True)
        Image.fromarray(atlas).save(path)
        maps[role] = path.relative_to(out).as_posix()
    # Positions corresponding to the padded quadrant's four corners.
    margin = (hi-lo)[:2]*2/(tile-4)
    lo[:2] -= margin
    hi[:2] += margin
    z = (lo[2]+hi[2])/2
    return maps, [(lo[0],lo[1],z),(hi[0],lo[1],z),(hi[0],hi[1],z),(lo[0],hi[1],z)]
