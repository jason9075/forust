#!/usr/bin/env python3
"""Preview the two runtime prototype levels and all whole-tree levels."""
import argparse
from pathlib import Path
from PIL import Image,ImageDraw
from preview_lods import AssetPreview


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('asset',type=Path);p.add_argument('--out',type=Path,required=True)
    p.add_argument('--size',type=int,default=400)
    args=p.parse_args();args.out.parent.mkdir(parents=True,exist_ok=True)
    asset=AssetPreview(args.asset,args.out.parent/'.runtime-build',args.size)
    count=max(mesh[9] for mesh in asset.meshes)
    modes=[(f'prototype {i}',i,None) for i in range(max(0,count-2),count)]
    modes += [(f'whole {i}',0,i) for i in range(asset.whole_count)]
    page=Image.new('RGB',(args.size*len(modes),args.size*2),(20,31,27))
    for row,direction in enumerate([(.7,-.7,.025),(.00001,-.00001,1)]):
        for col,(label,level,whole) in enumerate(modes):
            pixels,_,triangles=asset.draw(level,whole,direction)
            page.paste(pixels,(col*args.size,row*args.size))
            ImageDraw.Draw(page).text((col*args.size+6,row*args.size+6),f'{label}: {triangles:,} tris',fill='white')
    asset.close();page.save(args.out)


if __name__=='__main__':main()
