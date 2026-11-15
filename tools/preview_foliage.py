#!/usr/bin/env python3
"""Baked LOD0 leaf/attachment crop at a fixed physical scale, plus before/after.

Run through tools/capped. Orthographic 0.462 m crop equals the central field of
a 60 degree camera at 0.4 m. This is BC7 albedo/alpha inspection, not PBR lighting.
"""
import argparse
import json
import math
from pathlib import Path
import numpy as np
from PIL import Image,ImageDraw
from preview_lods import AssetPreview


def detail(asset):
    candidates=[]
    for i,mesh in enumerate(asset.meshes):
        if asset.materials[mesh[6]][13]&4:
            vertices,_,transforms,_=asset.legacy(i,0)
            center=np.mean(vertices[:,:3],axis=0)
            for matrix in transforms:
                m=matrix.reshape(4,4)
                point=np.r_[center,1.]@m
                candidates.append((np.linalg.norm(point[:2]),point[:3],m))
    if not candidates:
        center=(np.array(asset.header.bounds_min)+np.array(asset.header.bounds_max))/2
        direction=np.array([.7,-.7,.15])
    else:
        _,center,m=max(candidates,key=lambda c:c[0])
        direction=m[2,:3]+m[1,:3]*.35
    direction=direction/np.linalg.norm(direction)
    right=np.cross(direction,[0,0,1.])
    if np.linalg.norm(right)<.001:right=np.cross(direction,[0,1.,0])
    right/=np.linalg.norm(right);up=np.cross(right,direction)
    field=2*.4*math.tan(math.radians(30))
    camera=np.array([*center,*right,*up,*direction,asset.size/2,asset.size/2+12,0,(asset.size-32)/field],dtype=np.float32)
    pixels,mask,faces=asset.draw(camera=camera)
    draw=ImageDraw.Draw(pixels);bar=round(.1*camera[15]);y=asset.size-20
    draw.line([(18,y),(18+bar,y)],fill='white',width=3);draw.text((18,y-14),'10 cm',fill='white')
    return pixels,{'field_m':field,'equivalent_distance_m':.4,'horizontal_fov_degrees':60,'center_m':center.tolist(),'direction':direction.tolist(),'triangles':faces,'coverage':float(mask.mean())}


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('asset',type=Path);p.add_argument('--before',type=Path);p.add_argument('--out',type=Path,required=True);p.add_argument('--size',type=int,default=640);a=p.parse_args()
    a.out.parent.mkdir(parents=True,exist_ok=True)
    paths=([a.before] if a.before and a.before.exists() else [])+[a.asset]
    leaf_board=Image.new('RGB',(a.size*len(paths),a.size+32),(20,31,27))
    tree_board=leaf_board.copy();reports=[]
    for i,path in enumerate(paths):
        asset=AssetPreview(path,a.out.parent/'.raster',a.size)
        pixels,report=detail(asset);reports.append(report)
        tree,_,_=asset.draw(direction=(.7,-.7,.12))
        leaf_board.paste(pixels,(i*a.size,32));tree_board.paste(tree,(i*a.size,32))
        label=('BEFORE' if i==0 and len(paths)==2 else 'AFTER')+' '+a.asset.stem
        for board in [leaf_board,tree_board]:ImageDraw.Draw(board).text((i*a.size+12,10),label,fill='white')
        asset.close()
    leaf_board.save(a.out.with_name(a.out.stem+'-leaf.jpg'),quality=94)
    tree_board.save(a.out.with_name(a.out.stem+'-tree.jpg'),quality=94)
    a.out.with_suffix('.json').write_text(json.dumps(reports,indent=2)+'\n')


if __name__=='__main__':main()
