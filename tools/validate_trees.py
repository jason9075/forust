#!/usr/bin/env python3
"""Validate generated USD contracts without expanding PointInstancer geometry.

Run through tools/capped after baking. Package images are hashed as streams;
geometry is examined once per prototype. Output is an acceptance evidence file.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tomllib
import zipfile

import numpy as np
from pxr import Usd, UsdGeom
from preview_lods import Header, FOOTER, GEOMETRY_LOD


def digest(file):
    return hashlib.file_digest(file, 'sha256').hexdigest()


def inspect_package(path):
    report = json.loads(path.with_suffix('.json').read_text())
    with path.open('rb') as file:
        assert digest(file) == report['sha256'], path
    with zipfile.ZipFile(path) as archive:
        for member in archive.infolist():
            assert member.compress_type == zipfile.ZIP_STORED
            assert '..' not in Path(member.filename).parts
            assert (member.header_offset+30+len(member.filename.encode())+len(member.extra))%64 == 0
            if member.filename.endswith('.png'):
                name = Path(member.filename).name
                roots = [path.parent/'derived',path.parent/'textures',path.parent/'bamboo-textures']
                expected = next((r/name for r in roots if (r/name).is_file()),None)
                assert expected, name
                with archive.open(member) as packaged, expected.open('rb') as source:
                    assert digest(packaged) == digest(source), name
    stage = Usd.Stage.Open(str(path))
    assert UsdGeom.GetStageUpAxis(stage) == 'Z'
    assert UsdGeom.GetStageMetersPerUnit(stage) == 1
    meshes = {}
    instancers = []
    for prim in stage.Traverse():
        if prim.IsA(UsdGeom.Mesh):
            mesh = UsdGeom.Mesh(prim)
            meshes[prim.GetPath()] = sum(int(n)-2 for n in mesh.GetFaceVertexCountsAttr().Get())
        if prim.IsA(UsdGeom.PointInstancer):
            instancers.append(UsdGeom.PointInstancer(prim))
    prototype_roots = [p for inst in instancers for p in inst.GetPrototypesRel().GetTargets()]
    expanded = sum(n for p,n in meshes.items() if not any(p.HasPrefix(root) for root in prototype_roots))
    count = 0
    for inst in instancers:
        ids = inst.GetProtoIndicesAttr().Get()
        assert len(ids) == len(inst.GetPositionsAttr().Get()) == len(inst.GetOrientationsAttr().Get()) == len(inst.GetScalesAttr().Get())
        assert np.isfinite(np.asarray(inst.GetPositionsAttr().Get())).all()
        targets = inst.GetPrototypesRel().GetTargets()
        faces = [sum(n for p,n in meshes.items() if p.HasPrefix(target)) for target in targets]
        expanded += sum(faces[int(i)] for i in ids)
        count += len(ids)
    if report['family'] != 'bamboo_grove':
        assert expanded == report['expanded_triangles'], (path,expanded)
        assert 300_000 <= expanded <= 1_500_000
        assert count == report['leaf_instances']
        assert not report['placeholder']
        if report['family'] != 'tree_fern':
            assert .5 <= report['clear_bole_fraction'] <= .7
            assert 12 <= report['height_m'] <= 22
            body = UsdGeom.Mesh.Get(stage,'/Tree/trunk_branch_mesh')
            chest = np.array([p for p in body.GetPointsAttr().Get() if abs(p[2]-1.3)<.001])
            measured = float(np.ptp(chest[:,:2],axis=0).max())
            assert .12 <= measured <= .35
            assert abs(measured/report['dbh_m']-1)<.05
            assert count >= 1000 and len(prototype_roots)<=12
        else:
            assert 2 <= report['height_m'] <= 5
            assert count == 31
    else:
        assert sum(1 for p in stage.GetDefaultPrim().GetChildren() if p.GetName().startswith('Bamboo')) == 5
    return {'id':path.stem,'expanded_triangles':expanded,'internal_instances':count,
            'prototype_count':len(prototype_roots),'package_bytes':path.stat().st_size}


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--manifest',type=Path,default=Path('assets/forest.toml'))
    parser.add_argument('--baked',type=Path,default=Path('baked'))
    parser.add_argument('--out',type=Path,default=Path('out/t8/validation.json'))
    args=parser.parse_args()
    entries=tomllib.loads(args.manifest.read_text())['assets']
    evidence=[]
    for entry in entries:
        subprocess.run(['target/release/forest-bake','inspect',str(args.baked/(entry['id']+'.fasset'))],check=True,stdout=subprocess.DEVNULL)
        if entry['id'].startswith('taiwan_'):
            item=inspect_package(Path('assets/trees')/(entry['id']+'.usdz'))
            with (args.baked/(entry['id']+'.fasset')).open('rb') as file:
                header=Header.from_buffer_copy(file.read(312))
                file.seek(-FOOTER.size,2); footer=FOOTER.unpack(file.read(FOOTER.size))
                assert footer[2] > 0
                file.seek(footer[5]+(footer[2]-1)*GEOMETRY_LOD.size)
                coarse=GEOMETRY_LOD.unpack(file.read(GEOMETRY_LOD.size))[5]//3
            item['native_height_m']=float(header.bounds_max[2]-header.bounds_min[2])
            item['coarse_triangles']=coarse
            if 'bamboo_grove' in entry['id']:
                assert 19000 <= coarse <= 60000
            elif 'tree_fern' in entry['id']:
                assert 0 < coarse <= 2000
            else:
                assert 1800 <= coarse <= 2200
            evidence.append(item)
    subprocess.run(['target/release/forest-bake','voxelize','--manifest',str(args.manifest),'--assets',str(args.baked)],check=True)
    args.out.parent.mkdir(parents=True,exist_ok=True)
    args.out.write_text(json.dumps({'inspected_assets':len(entries),'generated':evidence,'accepted':True},indent=2)+'\n')
    print(f'PASS: {len(entries)} baked assets; {len(evidence)} generated packages; all tree sidecars')


if __name__=='__main__':
    main()
