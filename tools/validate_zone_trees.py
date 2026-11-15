#!/usr/bin/env python3
"""Validate budget, packaging and actual generated plant habit, without expansion.

Run capped after baking. Complements (never replaces) per-species visual review.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys

import numpy as np
from pxr import Usd, UsdGeom


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--source', type=Path, default=Path('assets/zones'))
    p.add_argument('--out', type=Path, default=Path('out/t10-a/validation.json'))
    a = p.parse_args()
    subprocess.run([sys.executable,str(Path(__file__).with_name('validate_forest_floor.py')),
                    '--manifest',str(a.source/'selection.toml'),'--max-triangles','700000',
                    '--out',str(a.out)],check=True)
    reports = json.loads(a.out.read_text())
    for item in reports:
        name = item['id']; path = a.source/(name+'.usdz')
        meta = json.loads(path.with_suffix('.json').read_text())
        with path.open('rb') as file:
            assert hashlib.file_digest(file,'sha256').hexdigest() == meta['sha256']
        assert item['source']['expanded_triangles'] == meta['expanded_triangles']
        stage = Usd.Stage.Open(str(path))
        assert stage.GetDefaultPrim().GetCustomData()['seed'] == meta['seed']
        instancer = UsdGeom.PointInstancer.Get(stage,'/Tree/Leaves')
        points = np.array(instancer.GetPositionsAttr().Get())
        assert len(points) == meta['instances'] and np.isfinite(points).all()
        span = np.ptp(points,axis=0)
        family = meta['family']
        if family == 'hemlock':
            assert max(span[:2]) > span[2]*2.5, 'mature hemlock must have a flat umbrella canopy'
        if family in ['fir','spruce','taiwania']:
            z = (points[:,2]-points[:,2].min())/max(span[2],.01)
            radial = np.linalg.norm(points[:,:2],axis=1)
            assert radial[z<.3].max() > radial[z>.85].max()*2, 'tower must taper to the top'
        if family in ['red_cypress','hinoki']:
            height = item['bounds_max_m'][2]-item['bounds_min_m'][2]
            assert 30<=height<=45 and meta['dbh_m']>=3
            mesh = UsdGeom.Mesh.Get(stage,'/Tree/Scaffold')
            vertices = np.array(mesh.GetPointsAttr().Get())
            chest = vertices[np.abs(vertices[:,2]-1.3)<.001]
            assert len(chest)>=20
            diameter = max(np.ptp(chest[:,:2],axis=0))
            assert abs(diameter/meta['dbh_m']-1)<.05
            item['measured_dbh_m'] = float(diameter)
        if family == 'juniper':
            assert max(span[:2]) > span[2]*2.5 and item['bounds_max_m'][2]<2.2
        if family == 'arrow_bamboo':
            assert item['bounds_max_m'][2]<4 and item['near_lod_triangles'][0]<10000
        item['family'] = family
        item['seed'] = meta['seed']
        item['foliage_span_m'] = span.tolist()
    a.out.write_text(json.dumps(reports,indent=2)+'\n')
    print('All generated habit / budget / package checks passed')


if __name__=='__main__': main()
