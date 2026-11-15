#!/usr/bin/env python3
"""Read bounded LOD tables and report actual runtime prototype/whole costs.

Projected height thresholds use H * pixel_error / error, a far-field estimate;
the renderer's sphere-surface distance makes actual close switches later.
Run using tools/capped. No vertex/prototype expansion is required.
"""
import argparse
import ctypes
import json
import mmap
import math
import tomllib
from pathlib import Path
from preview_lods import Header, MESH, LOD, PROTOTYPE, INSTANCE, FOOTER, GEOMETRY_LOD, read_table


def audit(path, budget=96):
    with path.open('rb') as file, mmap.mmap(file.fileno(),0,access=mmap.ACCESS_READ) as data:
        h=Header.from_buffer_copy(data[:ctypes.sizeof(Header)])
        meshes=read_table(data,h.mesh_offset,h.mesh_count,MESH)
        lods=read_table(data,h.lod_offset,h.lod_count,LOD)
        prototypes=read_table(data,h.prototype_offset,h.prototype_count,PROTOTYPE)
        instances=read_table(data,h.instance_offset,h.instance_count,INSTANCE)
        scales={}
        for instance in instances:
            scale=max(math.sqrt(sum(x*x for x in instance[2+axis*4:5+axis*4])) for axis in range(3))
            scales[instance[0]]=max(scales.get(instance[0],1.0),scale)
        footer=FOOTER.unpack_from(data,len(data)-FOOTER.size)
        corrected=read_table(data,footer[5],footer[1],GEOMETRY_LOD)
        correction={g[0]:g for g in corrected if g[0]!=0xffffffff}
        height=h.bounds_max[2]-h.bounds_min[2]
        rows=[]
        count=max(m[9] for m in meshes)
        for level in range(count):
            triangles=0; error=0.; unique=0
            for mesh in meshes:
                index=mesh[8]+min(level,mesh[9]-1)
                lod=lods[index]; g=correction.get(index)
                faces=g[5]//3 if g else lod[3]
                copies=1 if mesh[7]==0xffffffff else prototypes[mesh[7]][5]
                triangles+=faces*copies;unique+=faces
                error=max(error,(g[6] if g else lod[5])*scales.get(mesh[7],1.0))
            rows.append(dict(name=f'prototype-{level}',triangles=triangles,unique_triangles=unique,error_m=error,
                             runtime=level>=max(0,count-2)))
        for i,g in enumerate(corrected[:footer[2]]):
            rows.append(dict(name=f'whole-{i}',triangles=g[5]//3,error_m=g[6],runtime=True))
        for row in rows:
            row['projected_height_px_farfield']=height*budget/max(row['error_m'],1e-8)
            projection=1440/(2*math.tan(math.radians(60)/2))
            center_distance=h.bounding_sphere[3]+row['error_m']*projection/budget
            row['projected_height_px_sphere_1440p']=height*projection/max(center_distance,.1)
        return dict(id=path.stem,height_m=height,width_m=max(h.bounds_max[i]-h.bounds_min[i] for i in [0,1]),
                    sphere_radius_m=h.bounding_sphere[3],effective_error_budget_px=budget,levels=rows)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--baked',type=Path,default=Path('baked'))
    p.add_argument('--manifest',type=Path,default=Path('assets/forest.toml'))
    p.add_argument('--out',type=Path,default=Path('out/t8-revision/lod-audit.json'))
    args=p.parse_args()
    layers={e['id']:e['layer'] for e in tomllib.loads(args.manifest.read_text())['assets']}
    result=[audit(path,96 if layers.get(path.stem)=='tree' else 192) for path in sorted(args.baked.glob('taiwan_*.fasset')) if path.stem in layers]
    args.out.parent.mkdir(parents=True,exist_ok=True)
    args.out.write_text(json.dumps(result,indent=2)+'\n')
    for item in result:
        print(item['id'],[(r['name'],r['triangles'],round(r['error_m'],3)) for r in item['levels'] if r['runtime']])


if __name__=='__main__': main()
