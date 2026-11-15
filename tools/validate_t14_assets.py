#!/usr/bin/env python3
"""Check the nine T14 USD packages and actual baked LODs/leaf UV density.

Run through tools/capped after baking. Reports are asset handoff data.
"""
import hashlib
import json
from pathlib import Path
import zipfile

import numpy as np
from pxr import Usd, UsdGeom

from audit_close_texels import audit
from preview_lods import AssetPreview


def main():
    source = Path('assets/attachments'); directory = Path('out/t14-a/validation')
    directory.mkdir(parents=True, exist_ok=True)
    reports = []
    for generated in json.loads((source/'generation.json').read_text()):
        name = generated['id']; package = source/(name+'.usdz')
        assert hashlib.sha256(package.read_bytes()).hexdigest() == generated['sha256']
        stage = Usd.Stage.Open(str(package))
        assert UsdGeom.GetStageUpAxis(stage) == 'Z'
        assert UsdGeom.GetStageMetersPerUnit(stage) == 1
        with zipfile.ZipFile(package) as z:
            assert z.testzip() is None
        asset = AssetPreview(Path('baked')/(name+'.fasset'), directory, 96)
        try:
            near = []; all_points = []
            for level in range(max(l[4] for l in asset.lods)+1):
                count = 0
                for i in range(len(asset.meshes)):
                    v, indices, transforms, _ = asset.legacy(i, level)
                    count += len(indices)//3*len(transforms)
                    if level == 0:
                        for m in transforms:
                            all_points.append((np.c_[v[:,:3], np.ones(len(v))] @ m.reshape(4,4))[:,:3])
                near.append(count)
            assert near[0] == generated['lod0_triangles'], (name, near)
            assert near[0] <= 20000
            points = np.concatenate(all_points)
            assert np.isfinite(points).all()
            radius = float(np.linalg.norm(points[:,:2], axis=1).max())
            height = float(np.ptp(points[:,2]))
            if name.startswith('bird_nest'):
                assert .6 <= radius*2 <= 1.2, (name,radius*2)
                assert near[0] <= 1500
            elif name.startswith('buttress'):
                assert .8 <= radius <= 2, (name,radius)
                assert near[0] <= 3000
                subset = UsdGeom.Subset.Get(stage, '/Tree/Parts/Prototypes/Geometry/ButtressRoots/Moss')
                assert len(subset.GetIndicesAttr().Get()) > 0
            else:
                assert 2 <= height <= 8, (name,height)
            whole = [len(asset.geometry(i)[1])//3 for i in range(asset.whole_count)]
            assert len(whole) == 4, (name, whole)
            if name.startswith('buttress'):
                assert whole[-1] <= 300, (name, whole)
            report = {**generated, 'near_lod_triangles':near, 'whole_lod_triangles':whole,
                      'radius_m':radius, 'height_m':height,
                      'bounds_min_m':points.min(axis=0).tolist(),
                      'bounds_max_m':points.max(axis=0).tolist()}
        finally:
            asset.close()
        if name.startswith('bird_nest'):
            density = audit(Path('baked')/(name+'.fasset'), directory)
            assert density['minimum_texels_per_m'] >= 3100, density
            report['texel_density'] = density
        reports.append(report)
        print(name, near, whole, flush=True)
    (source/'validation.json').write_text(json.dumps(reports, indent=2)+'\n')


if __name__ == '__main__':
    main()
