#!/usr/bin/env python3
"""Validate the T9 floor selection and report expanded baked LOD budgets.

Run with tools/capped. Open one USD/BC asset at a time; never expand instances.
"""
import argparse
import hashlib
import json
from pathlib import Path
import tomllib
import zipfile

from pxr import Sdf, Usd, UsdGeom

from preview_lods import AssetPreview


def source_report(path, max_triangles=20000):
    stage = Usd.Stage.Open(str(path))
    assert UsdGeom.GetStageUpAxis(stage) == 'Z'
    assert UsdGeom.GetStageMetersPerUnit(stage) == 1
    meshes = {p.GetPath(): sum(max(0, n-2) for n in UsdGeom.Mesh(p).GetFaceVertexCountsAttr().Get())
              for p in stage.Traverse() if p.IsA(UsdGeom.Mesh)}
    prototype_meshes = set()
    expanded, instances = 0, 0
    for prim in stage.Traverse():
        if not prim.IsA(UsdGeom.PointInstancer):
            continue
        instancer = UsdGeom.PointInstancer(prim)
        counts = []
        for target in instancer.GetPrototypesRel().GetTargets():
            paths = {p for p in meshes if p.HasPrefix(target)}
            counts.append(sum(meshes[p] for p in paths))
            prototype_meshes.update(paths)
        for index in instancer.GetProtoIndicesAttr().Get():
            expanded += counts[index]
            instances += 1
    expanded += sum(count for path, count in meshes.items() if path not in prototype_meshes)
    assert 0 < expanded <= max_triangles, (path, expanded)
    dependencies = []
    for prim in stage.Traverse():
        for attr in prim.GetAttributes():
            value = attr.Get()
            if isinstance(value, Sdf.AssetPath) and value.path:
                assert value.resolvedPath, (path, value.path)
                dependencies.append(value.path)
    with zipfile.ZipFile(path) as package:
        for member in package.infolist():
            assert member.compress_type == zipfile.ZIP_STORED
            with path.open('rb') as file:
                file.seek(member.header_offset+26)
                name_size = int.from_bytes(file.read(2), 'little')
                extra_size = int.from_bytes(file.read(2), 'little')
            assert (member.header_offset+30+name_size+extra_size) % 64 == 0
    with path.open('rb') as file:
        digest = hashlib.file_digest(file, 'sha256').hexdigest()
    return {'expanded_triangles': expanded, 'unique_triangles': sum(meshes.values()),
            'instances': instances, 'dependencies': sorted(set(dependencies)), 'sha256': digest}


def validate(manifest, baked, out, max_triangles=20000):
    selection = tomllib.loads(manifest.read_text())
    root = Path(selection['library_root']).expanduser()
    out.parent.mkdir(parents=True, exist_ok=True)
    reports = []
    for entry in selection['assets']:
        source = source_report(root / entry['source'], max_triangles)
        assert entry['catalog_faces'] == source['unique_triangles']
        asset = AssetPreview(baked / (entry['id']+'.fasset'), out.parent, 64)
        near = []
        for level in range(max(l[4] for l in asset.lods)+1):
            count = 0
            for mesh in asset.meshes:
                lod = asset.lods[mesh[8]+min(level, mesh[9]-1)]
                transforms = 1 if mesh[7] == 0xFFFFFFFF else sum(i[0] == mesh[7] for i in asset.instances)
                count += lod[2]//3*transforms
            near.append(count)
        whole = [r[5]//3 for r in asset.geometry_lods[:asset.whole_count]]
        assert near[0] == source['expanded_triangles']
        assert max(near+whole) <= max_triangles
        item = {'id': entry['id'], 'source': source,
                'near_lod_triangles': near, 'whole_lod_triangles': whole,
                'bounds_min_m': list(asset.header.bounds_min), 'bounds_max_m': list(asset.header.bounds_max),
                'baked_bytes': asset.header.file_bytes}
        reports.append(item)
        asset.close()
        print(entry['id'], near, whole, flush=True)
    out.write_text(json.dumps(reports, indent=2)+'\n')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--manifest', type=Path, default=Path('assets/forest-floor/selection.toml'))
    parser.add_argument('--baked', type=Path, default=Path('baked'))
    parser.add_argument('--out', type=Path, default=Path('out/t9-a/validation.json'))
    parser.add_argument('--max-triangles', type=int, default=20000, help='Expanded single-plant budget; T10 trees use 700000')
    args = parser.parse_args()
    validate(args.manifest, args.baked, args.out, args.max_triangles)
