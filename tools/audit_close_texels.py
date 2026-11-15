#!/usr/bin/env python3
"""Measure the least resolved direction of actual quantized LOD0 leaf surfaces.

Uses baked UV Jacobians, prototype scale and conservative runtime scale 1.25.
Constant-UV twig tubes are excluded, not treated as resolved leaf surfaces.
Run through tools/capped; mmap and process one asset at a time.
"""
import argparse
import json
from pathlib import Path
import tomllib
import numpy as np
from preview_lods import AssetPreview
from prepare_tree_bark import linear


def audit(path, directory, runtime_scale=1.25):
    asset=AssetPreview(path,directory,64);densities=[];materials=[]
    try:
        for i,mesh in enumerate(asset.meshes):
            material=asset.materials[mesh[6]]
            if not material[13]&4:continue
            vertices,ids,transforms,_=asset.legacy(i,0)
            tex=asset.images[material[10]]
            triangle=vertices[ids.reshape(-1,3)]
            a=triangle[:,1,:3]-triangle[:,0,:3];b=triangle[:,2,:3]-triangle[:,0,:3]
            u=(triangle[:,1,3:]-triangle[:,0,3:])*[tex.shape[1],tex.shape[0]]
            v=(triangle[:,2,3:]-triangle[:,0,3:])*[tex.shape[1],tex.shape[0]]
            aa=np.linalg.norm(a,axis=1);bb=np.einsum('ij,ij->i',a,b)/np.maximum(aa,1e-12)
            cc=np.sqrt(np.maximum(np.einsum('ij,ij->i',b,b)-bb*bb,0))
            valid=(aa>1e-6)&(cc>1e-7)&(np.abs(u[:,0]*v[:,1]-u[:,1]*v[:,0])>1.)
            if not valid.any():continue
            first=u[valid]/aa[valid,None]
            second=(v[valid]-first*bb[valid,None])/cc[valid,None]
            jac=np.stack([first,second],axis=2)
            density=np.linalg.svd(jac,compute_uv=False)[:,-1]
            scale=max(np.linalg.svd(m.reshape(4,4)[:3,:3],compute_uv=False)[0] for m in transforms)
            densities.extend((density/(scale*runtime_scale)).tolist())
        for material in asset.materials:
            image=asset.images[material[10]]
            mask=image[:,:,3]>=128
            mean=linear(image[:,:,:3][mask]/255.).mean(axis=0)
            materials.append({'flags':material[13], 'mean_decoded_linear_rgb':mean.tolist(),
                              'roughness_factor':material[6], 'subsurface_weight':material[9]})
            if material[13]&4:
                assert abs(material[9]-.32)<1e-5,(path.stem,'stale transmission')
        return {'id':path.stem,'materials':materials,'minimum_texels_per_m':min(densities),
                'p05_texels_per_m':float(np.percentile(densities,5)),
                'runtime_scale_bound':runtime_scale,'triangles_measured':len(densities)}
    finally:asset.close()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baked',type=Path,default=Path('baked'))
    parser.add_argument('--out',type=Path,default=Path('out/t12/texels.json'))
    args=parser.parse_args();report=[]
    manifest=tomllib.loads(Path('assets/forest.toml').read_text())
    for entry in manifest['assets']:
        name=entry['id']
        if entry['kind']=='fern' or name.startswith(('taiwan_competitive','taiwan_dominant','taiwan_subcanopy','taiwan_suppressed','taiwan_shade_tree','taiwan_sapling','taiwan_tree_fern')):
            measured=audit(args.baked/(name+'.fasset'),args.out.parent/'.texels')
            print(measured,flush=True);report.append(measured)
    args.out.parent.mkdir(parents=True,exist_ok=True)
    args.out.write_text(json.dumps(report,indent=2)+'\n')
    failed=[r for r in report if r['minimum_texels_per_m']<3100]
    if failed:raise SystemExit('under 3100 texel/m: '+', '.join(r['id'] for r in failed))


if __name__=='__main__':main()
