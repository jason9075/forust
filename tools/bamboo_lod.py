"""Project an authored bamboo branchlet into its own material atlas quadrant."""
import numpy as np
from PIL import Image

import close_foliage as cf


def author_branchlet(proto, out):
    # Rasterize the actual triangles and source UVs into the shoot's local XY
    # plane. Store a source-texel lookup once, shared by every material map.
    maps = cf.maps('broad', out)
    base = np.asarray(Image.open(out / maps['base_color']).convert('RGBA'))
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
    for role, source in maps.items():
        atlas = Image.open(out/source).convert('RGBA')
        patch = np.zeros((tile,tile,4), dtype=np.uint8)
        patch[visible] = np.asarray(atlas)[sy,sx]
        patch[:,:,3] = visible.astype(np.uint8)*255
        atlas.paste(Image.fromarray(patch),(0,0))
        path = out/'textures'/f'arrow-bamboo-{role}.png'
        path.parent.mkdir(exist_ok=True)
        atlas.save(path)
        maps[role] = path.relative_to(out).as_posix()
    # Positions corresponding to the padded quadrant's four corners.
    margin = (hi-lo)[:2]*2/(tile-4)
    lo[:2] -= margin
    hi[:2] += margin
    z = (lo[2]+hi[2])/2
    return maps, [(lo[0],lo[1],z),(hi[0],lo[1],z),(hi[0],hi[1],z),(lo[0],hi[1],z)]
