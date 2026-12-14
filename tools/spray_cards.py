#!/usr/bin/env python3
"""Replace per-leaf authored LOD cards with one Blender-rendered spray card.

Whole-tree LODs (forest-bake whole.rs, authored-card path) keep a subset of
the authored rectangles and compensate_lods.py enlarges them to preserve
coverage. With one rectangle per *leaf* a hero tree has ~64k cards; the 2-18k
card budgets kept 1/4-1/30 of them and grew each leaf 4-17x, so distant trees
showed huge leaves while the detailed model showed real 11 cm ones.

This post-process gives every leaf prototype a single plane-fitted card whose
texture is the prototype itself rendered in Blender (tools/blender_spray_render.py).
Cards then number the branchlets, compensation stays near 1-2.5x, and the
leaves painted on them keep their real size. Each asset gets its own leaf
atlas: the original leaf atlas on the left (UVs u-scaled), sprays on the right.
Runtime ABI, baker and draw path are unchanged.

Run through tools/capped: tools/capped 8 -- python3 tools/spray_cards.py ID...
"""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess

import numpy as np
from PIL import Image
from pxr import Sdf, Usd, UsdGeom, UsdShade
from scipy import ndimage

import gen_tree as gt

ROOT = Path(__file__).resolve().parent.parent
CLOSE = ROOT / 'assets/close'
SPRAYS = CLOSE / 'sprays'
REVISION = 'T37 Blender spray cards'
ATLAS_H = 1024
GUTTER = 6
PASSES = {  # pass -> (shader prim, attribute)
    'base': ('BaseColor', 'inputs:file'),
    'normal': ('Normal', 'inputs:file'),
    'roughness': ('Roughness', 'inputs:file'),
    'transmission': ('Surface', 'inputs:forest:transmission'),
    'back': ('Surface', 'inputs:forest:backColor'),
}


def triangles(mesh):
    pts = np.array(mesh.GetPointsAttr().Get(), np.float64)
    counts = mesh.GetFaceVertexCountsAttr().Get()
    idx = mesh.GetFaceVertexIndicesAttr().Get()
    st = UsdGeom.PrimvarsAPI(mesh).GetPrimvar('st')
    uv = np.array(st.Get(), np.float64)
    if st.IsIndexed():
        uv = uv[np.array(st.GetIndices())]
    face_varying = st.GetInterpolation() == UsdGeom.Tokens.faceVarying
    normals = np.array(mesh.GetNormalsAttr().Get() or [], np.float64)
    nrm_fv = mesh.GetNormalsInterpolation() == UsdGeom.Tokens.faceVarying
    tri_p, tri_uv, tri_n, corner = [], [], [], 0
    for n in counts:
        for k in range(1, n - 1):
            for c in (0, k, k + 1):
                tri_p.append(pts[idx[corner + c]])
                tri_uv.append(uv[corner + c] if face_varying else uv[idx[corner + c]])
                if len(normals):
                    tri_n.append(normals[corner + c] if nrm_fv else normals[idx[corner + c]])
        corner += n
    return np.array(tri_p), np.array(tri_uv), np.array(tri_n)


def card_frame(points):
    c = points.mean(axis=0)
    # Face the card along the dominant leaf-surface normal (area-weighted
    # normal tensor, sign-free for double-sided leaves). Point PCA picked the
    # side plane of strongly arched fern fronds and rendered them edge-on.
    t = points.reshape(-1, 3, 3)
    cross = np.cross(t[:, 1] - t[:, 0], t[:, 2] - t[:, 0])
    area = np.linalg.norm(cross, axis=1)
    unit = cross / np.maximum(area, 1e-20)[:, None]
    tensor = np.linalg.eigh((unit * area[:, None]).T @ unit)[1][:, -1]
    pca = np.linalg.svd(points - c, full_matrices=False)[2][2]
    shown = lambda n: float(np.abs(cross @ n).sum())
    # Planar sprays: PCA has least depth at equal area. Keep it unless the
    # surface plane shows clearly more leaf (arched fronds: ~2x).
    normal = tensor if shown(tensor) > 1.1 * shown(pca) else pca
    flat = points - c - np.outer((points - c) @ normal, normal)
    _, _, vt = np.linalg.svd(flat, full_matrices=False)
    up = vt[0]
    right = np.cross(up, normal)
    # Point "up" from the twig base outward and the face toward local +Z.
    if np.dot(up, c) < 0:
        up = -up
    if np.cross(right, up)[2] < 0:
        right = -right
    return c, right, up, np.cross(right, up)


def frond_panels(p, uv, nrm):
    # A single face projection flattens the arch into a straight spoke.
    # Both panels meet at the highest point of the rachis. Assign whole
    # triangles to one side so the bend doesn't double the leaf density.
    from close_foliage import tree_fern_rachis
    path = tree_fern_rachis()
    hinge = path[path[:, 2].argmax()]
    distal = np.repeat(p[:, 1].reshape(-1, 3).mean(axis=1) >= hinge[1], 3)
    right = np.array([1., 0., 0.])
    for mask, axis, suffix in [(~distal, hinge-path[0], ''), (distal, path[-1]-hinge, '_tip')]:
        up = gt.unit([0., axis[1], axis[2]])
        yield (p[mask], uv[mask], nrm[mask] if len(nrm) else nrm,
               hinge, right, up, np.cross(right, up), suffix)


def layout(count):
    cols = count if count <= 2 else math.ceil(math.sqrt(count))
    rows = math.ceil(count / cols)
    return cols, rows


def dilate(rgb, alpha):
    empty = alpha < 8
    if empty.all():
        return rgb
    _, (iy, ix) = ndimage.distance_transform_edt(empty, return_indices=True)
    return rgb[iy, ix]


def pad_needles(rgba, *, spruce):
    """Keep subpixel needles visible when filtering the shared spray atlas."""
    alpha = rgba[..., 3]
    rgba[..., :3] = dilate(rgba[..., :3], alpha)
    # Spruce has wider gaps between needles than fir in its 1024px tile.
    # Stay below the 128 cutoff to preserve the original close silhouette.
    radius, opacity = (52, 124) if spruce else (8, 96)
    fringe = ndimage.maximum_filter(alpha, size=2*radius+1)
    np.maximum(alpha, np.minimum(fringe, opacity), out=alpha)


def process(asset, blender, work, samples, crossed=False):
    usda = CLOSE / f'{asset}.usda'
    stage = Usd.Stage.Open(str(usda))
    root = stage.GetDefaultPrim()
    if root.GetAttribute('forest:sprayCards').Get():
        raise SystemExit(f'{asset}: spray cards already applied; regenerate the source first')
    arch = asset.startswith('taiwan_tree_fern_')
    spruce = asset.startswith('taiwan_spruce_')
    needle_fans = spruce or asset.startswith(('taiwan_fir_', 'taiwan_hemlock_'))
    if asset.startswith('taiwan_bamboo_grove_'):
        crossed = True
    if needle_fans:
        # Keep both projections in the USD. Extraction uses only the broad
        # face for spruce, whose pendant sprays already rotate around the limb.
        crossed = True
    if asset.startswith('taiwan_sapling_'):
        # The low crown is seen at eye level. Keep both the face and the
        # profile of the same shoot on its original twig transform.
        crossed = True
        targets = root.GetAttribute('forest:wholeLodTriangleTargets')
        budgets = list(targets.Get())
        budgets[-1] = 1500  # allow for both projections at the final handoff
        targets.Set(budgets)
    groups = {}
    for prim in stage.Traverse():
        if not prim.IsA(UsdGeom.PointInstancer):
            continue
        for target in UsdGeom.PointInstancer(prim).GetPrototypesRel().GetTargets():
            for q in Usd.PrimRange(stage.GetPrimAtPath(target)):
                if q.IsA(UsdGeom.Xformable) and UsdGeom.Xformable(q).GetOrderedXformOps():
                    raise SystemExit(f'{asset}: transformed prototype prim {q.GetPath()} unsupported')
                if not q.IsA(UsdGeom.Mesh) or not q.GetAttribute('forest:leafCardPoints').Get():
                    continue
                mat = UsdShade.MaterialBindingAPI(q).ComputeBoundMaterial()[0]
                groups.setdefault(mat.GetPath(), []).append(q)
    if not groups:
        raise SystemExit(f'{asset}: no authored leaf-card prototypes')
    SPRAYS.mkdir(parents=True, exist_ok=True)
    job_dir = work / asset
    job_dir.mkdir(parents=True, exist_ok=True)
    plans, sprays = [], []
    for mat_path, meshes in groups.items():
        mat = stage.GetPrimAtPath(mat_path)
        files = {}
        for name, (shader, attr) in PASSES.items():
            a = mat.GetChild(shader).GetAttribute(attr)
            if a and a.Get():
                files[name] = str((usda.parent / a.Get().path).resolve())
        with Image.open(files['base']) as im:
            w0, h0 = im.size
        left = round(ATLAS_H * w0 / h0)
        views = 2 if crossed or arch else 1
        cols, rows = layout(len(meshes) * views)
        right = ATLAS_H * cols // 2 if len(meshes) * views <= 2 else ATLAS_H
        width = left + right
        cell_w, cell_h = right // cols, ATLAS_H // rows
        cells = []
        jobs = []
        for mesh in meshes:
            p, uv, nrm = triangles(UsdGeom.Mesh(mesh))
            if arch:
                jobs.extend((mesh, *panel) for panel in frond_panels(p, uv, nrm))
                continue
            c, r, u, n = card_frame(p)
            jobs.append((mesh, p, uv, nrm, c, r, u, n, ''))
            if crossed:
                # Second card rotated 90 degrees about the twig axis: flat
                # horizontal sprays (spruce, pine) keep side-view coverage.
                jobs.append((mesh, p, uv, nrm, c, n, u, -r, '_x'))
        for i, (mesh, p, uv, nrm, c, r, u, n, suffix) in enumerate(jobs):
            a, b, d = (p - c) @ r, (p - c) @ u, (p - c) @ n
            a0, a1 = a.min(), a.max()
            b0, b1 = b.min(), b.max()
            pad_a, pad_b = .015 * (a1 - a0), .015 * (b1 - b0)
            a0, a1, b0, b1 = a0 - pad_a, a1 + pad_a, b0 - pad_b, b1 + pad_b
            x0 = left + (i % cols) * cell_w
            y0 = (i // cols) * cell_h
            inner = (cell_w - 2 * GUTTER, cell_h - 2 * GUTTER)
            aspect = (a1 - a0) / (b1 - b0)
            px_h = 2 * inner[1]
            name = f'{mesh.GetParent().GetName()}_{mesh.GetName()}{suffix}'
            sprays.append({
                'name': name,
                'positions': np.stack([a - a0, b - b0, d], 1).astype(np.float32).ravel().tolist(),
                'uvs': uv.astype(np.float32).ravel().tolist(),
                'normals': (np.stack([nrm @ r, nrm @ u, nrm @ n], 1) if len(nrm) else np.zeros((0, 3)))
                .astype(np.float32).ravel().tolist(),
                'size_m': [float(a1 - a0), float(b1 - b0)],
                'depth_m': float(np.abs(d).max()),
                'pixels': [max(8, round(px_h * aspect)), px_h],
                'textures': files,
            })
            corners = [c + a0 * r + b0 * u, c + a1 * r + b0 * u, c + a1 * r + b1 * u, c + a0 * r + b1 * u]
            u0, u1 = (x0 + GUTTER) / width, (x0 + cell_w - GUTTER) / width
            v0, v1 = 1 - (y0 + cell_h - GUTTER) / ATLAS_H, 1 - (y0 + GUTTER) / ATLAS_H
            cells.append({'mesh': mesh, 'name': name, 'corners': corners,
                          'uvs': [(u0, v0), (u1, v0), (u1, v1), (u0, v1)],
                          'box': (x0 + GUTTER, y0 + GUTTER, *inner),
                          'flatness_m': float(np.abs(d).max()), 'size_m': [float(a1 - a0), float(b1 - b0)]})
        plans.append({'material': mat, 'files': files, 'left': left, 'width': width, 'cells': cells})
    job = {'out': str(job_dir), 'threshold': .5, 'samples': samples,
           'passes': sorted({p for plan in plans for p in plan['files']}), 'sprays': sprays}
    (job_dir / 'job.json').write_text(json.dumps(job))
    subprocess.run([blender, '-b', '--factory-startup', '-noaudio', '--python-exit-code', '1', '-P',
                    str(ROOT / 'tools/blender_spray_render.py'), '--', str(job_dir / 'job.json')],
                   check=True, stdout=subprocess.DEVNULL)
    report = {'id': asset, 'revision': REVISION, 'materials': []}
    for plan in plans:
        mat = plan['material']
        written = {}
        for pass_name, file in plan['files'].items():
            with Image.open(file) as im:
                mode = im.mode
                src = np.array(im.convert('RGBA').resize((plan['left'], ATLAS_H), Image.LANCZOS))
            atlas = np.zeros((ATLAS_H, plan['width'], 4), np.uint8)
            atlas[:, :plan['left']] = src
            if pass_name == 'base' and needle_fans:
                pad_needles(atlas[:, :plan['left']], spruce=spruce)
            for cell in plan['cells']:
                px = np.load(job_dir / f"{cell['name']}-{pass_name}.npy")
                x, y, w, h = cell['box']
                rgba = np.clip(px * 255 + .5, 0, 255).astype(np.uint8)
                atlas[y:y + h, x:x + w] = np.array(Image.fromarray(rgba, 'RGBA').resize((w, h), Image.LANCZOS))
            right = atlas[:, plan['left']:]
            right[..., :3] = dilate(right[..., :3], right[..., 3])
            if pass_name != 'base':
                right[..., 3] = 255
            out = SPRAYS / f"{asset}-{mat.GetName()}-{pass_name}.png"
            Image.fromarray(atlas, 'RGBA').convert(mode).save(out, optimize=True)
            written[pass_name] = out
        for pass_name, (shader, attr) in PASSES.items():
            if pass_name in written:
                rel = Path(os.path.relpath(written[pass_name], usda.parent)).as_posix()
                mat.GetChild(shader).GetAttribute(attr).Set(Sdf.AssetPath(rel))
        scale = plan['left'] / plan['width']
        for prim in stage.Traverse():
            if not prim.IsA(UsdGeom.Mesh):
                continue
            if UsdShade.MaterialBindingAPI(prim).ComputeBoundMaterial()[0].GetPath() != mat.GetPath():
                continue
            st = UsdGeom.PrimvarsAPI(prim).GetPrimvar('st')
            uv = np.array(st.Get(), np.float64)
            if uv.size and (uv[:, 0].min() < -1e-6 or uv[:, 0].max() > 1 + 1e-6):
                raise SystemExit(f'{asset}: {prim.GetPath()} leaf UVs leave the atlas')
            uv[:, 0] *= scale
            st.Set([tuple(v) for v in uv])
        for prim in {c['mesh'] for c in plan['cells']}:
            own = [c for c in plan['cells'] if c['mesh'] == prim]
            prim.GetAttribute('forest:leafCardPoints').Set(
                [tuple(map(float, p)) for c in own for p in c['corners']])
            prim.GetAttribute('forest:leafCardUVs').Set([uv for c in own for uv in c['uvs']])
        report['materials'].append({
            'material': str(mat.GetPath()), 'atlas_px': [plan['width'], ATLAS_H],
            'sprays': [{'prototype': c['name'], 'size_m': c['size_m'], 'flatness_m': c['flatness_m']}
                       for c in plan['cells']]})
    root.CreateAttribute('forest:sprayCards', Sdf.ValueTypeNames.String).Set(REVISION)
    stage.GetRootLayer().Export(str(usda))
    gt.deterministic_package(usda, usda.with_suffix('.usdz'))
    with usda.with_suffix('.usdz').open('rb') as f:
        digest = hashlib.file_digest(f, 'sha256').hexdigest()
    meta = usda.with_suffix('.json')
    if meta.exists():
        data = json.loads(meta.read_text())
        data['sha256'] = digest
        data['spray_cards'] = REVISION
        meta.write_text(json.dumps(data, indent=2) + '\n')
    report['sha256'] = digest
    (SPRAYS / f'{asset}.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({'id': asset, 'sprays': sum(len(p['cells']) for p in plans), 'sha256': digest}), flush=True)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('assets', nargs='+')
    p.add_argument('--blender', default='blender')
    p.add_argument('--work', type=Path, default=ROOT / 'out/spray-cards')
    p.add_argument('--samples', type=int, default=48)
    p.add_argument('--crossed', action='store_true',
                   help='two perpendicular cards per prototype (flat horizontal sprays)')
    args = p.parse_args()
    for asset in args.assets:
        process(asset, args.blender, args.work, args.samples, args.crossed)


if __name__ == '__main__':
    main()
