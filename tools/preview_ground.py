#!/usr/bin/env python3
"""Decode the baked ground BC payload (not source PNG) into an inspection board."""
import argparse
import json
import mmap
from pathlib import Path
import struct
from PIL import Image, ImageDraw
import numpy as np


def preview(path, output):
    output.parent.mkdir(parents=True, exist_ok=True)
    board=Image.new('RGB',(1536,4*408),(24,24,24));draw=ImageDraw.Draw(board)
    report=[]
    with path.open('rb') as file, mmap.mmap(file.fileno(),0,access=mmap.ACCESS_READ) as data:
        magic,version,res,mips,layers,tile,height,size,digest,_,_=struct.unpack_from('<8sIIIIffQ32sII',data)
        if magic!=b'FGROUND1' or version!=1 or layers!=4 or len(data)!=size: raise ValueError('invalid ground header')
        offset=80
        for layer,name in enumerate(['leaves','mud','moss','path']):
            for channel,role in enumerate(['base','normal','ARHM']):
                for level in range(mips):
                    side=max(1,res>>level);length=((side+3)//4)**2*16
                    bc=5 if channel==1 else 7
                    mode='RGB' if bc==5 else 'RGBA'
                    # Pillow BCn decoder works at block extents even for terminal mips.
                    extent=max(4,side)
                    image=Image.frombytes(mode,(extent,extent),data[offset:offset+length],'bcn',(bc,'BC5' if bc==5 else 'BC7')).crop((0,0,side,side))
                    if level==0:
                        src=np.asarray(image,dtype=np.float32)
                        if channel==2:
                            assert src[:,:,0].min()>=245, 'AO channel corrupted'
                            assert src[:,:,3].max()<=10, 'metallic channel corrupted'
                        report.append({'layer':name,'channel':role,'mip0_mean':src.mean(axis=(0,1)).tolist()})
                        board.paste(image.convert('RGB').resize((512,384)),(channel*512,layer*408+24))
                        draw.text((channel*512+8,layer*408+6),name+' / BC '+role,fill='white')
                    offset+=length
        assert offset==len(data)
    board.save(output,quality=94)
    output.with_suffix('.json').write_text(json.dumps({'bytes':size,'resolution':res,'subresources':layers*3*mips,'channels':report},indent=2)+'\n')
    print(f'decoded {layers*3*mips} BC subresources, {size} bytes -> {output}')

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('file',type=Path);p.add_argument('--out',type=Path,required=True);a=p.parse_args();preview(a.file,a.out)
