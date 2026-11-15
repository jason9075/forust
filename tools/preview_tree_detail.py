#!/usr/bin/env python3
"""Show native lower trunks and epiphytes in a shared metre-scale camera crop."""
import argparse
from pathlib import Path
from PIL import Image,ImageDraw
from preview_lods import AssetPreview


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('assets',nargs='+',type=Path)
    parser.add_argument('--out',type=Path,required=True)
    args=parser.parse_args()
    result=Image.new('RGB',(480*len(args.assets),500),(20,31,27))
    for i,path in enumerate(args.assets):
        asset=AssetPreview(path,args.out.parent/'.detail-build',480)
        for axis in [0,1]:
            asset.header.bounds_min[axis]=-2.0;asset.header.bounds_max[axis]=2.0
        asset.header.bounds_min[2]=0;asset.header.bounds_max[2]=7
        pixels,_,_=asset.draw(0,direction=(.7,-.7,.05))
        result.paste(pixels,(i*480,20))
        ImageDraw.Draw(result).text((i*480+8,5),path.stem,fill='white')
        asset.close()
    args.out.parent.mkdir(parents=True,exist_ok=True)
    result.save(args.out)


if __name__=='__main__':main()
