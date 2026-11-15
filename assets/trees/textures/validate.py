#!/usr/bin/env python3
"""Check delivered maps and save visual alpha/material boards under out/."""
import json
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw
from scipy.ndimage import binary_erosion
from prepare import ROOT, linear

OUT=Path('out/t8-textures');OUT.mkdir(parents=True,exist_ok=True)
report={}


def foliage():
    board=Image.new('RGB',(1536,3*536),(24,28,24));d=ImageDraw.Draw(board)
    for row,name in enumerate(['leaves_mature','leaves_young','fern_frond']):
        images=[Image.open(ROOT/f'{name}_{role}.png') for role in ['basecolor','normal','transmission']]
        assert all(im.mode=='RGBA' and im.size==(2048,2048) for im in images)
        base,normal,trans=[np.asarray(im) for im in images]
        assert np.array_equal(base[:,:,3],normal[:,:,3]) and np.array_equal(base[:,:,3],trans[:,:,3])
        solid=base[:,:,3]>=128
        edge=solid & ~binary_erosion(solid,iterations=2)
        white=np.all(base[:,:,:3]>218,axis=2)
        assert (white & edge).sum()==0, f'{name}: white fringe on alpha-tested edge'
        n=normal[:,:,:3].astype(np.float32)/127.5-1
        error=float(np.abs(np.linalg.norm(n[solid],axis=1)-1).max())
        assert error<.015, f'{name}: non-unit normal'
        tiles=2 if name.startswith('leaves') else 1
        gutter_min=2048
        for y in range(tiles):
            for x in range(tiles):
                a=solid[y*2048//tiles:(y+1)*2048//tiles,x*2048//tiles:(x+1)*2048//tiles]
                ys,xs=np.where(a);side=2048//tiles
                gutter_min=min(gutter_min,int(xs.min()),int(ys.min()),side-1-int(xs.max()),side-1-int(ys.max()))
        assert gutter_min>=16, f'{name}: only {gutter_min}px gutter'
        mean=linear(base[:,:,:3][solid].astype(np.float32)/255).mean(axis=0)
        assert .03<mean[1]<.45 and mean[1]>mean[0] and mean[1]>2*mean[2],f'{name}: implausible leaf green'
        report[name]={'linear_rgb_mean':mean.tolist(),'opaque_coverage':float(solid.mean()),'gutter_min_px':gutter_min,'white_edge_pixels':0,'normal_max_length_error':error}
        for col,color in enumerate([(245,245,245),(24,30,24),(140,60,145)]):
            background=Image.new('RGBA',images[0].size,color+(255,));background.alpha_composite(images[0])
            board.paste(background.convert('RGB').resize((512,512)),(col*512,row*536+24));d.text((col*512+8,row*536+5),name+' / alpha on '+str(color),fill='white')
    board.save(OUT/'alpha-final.jpg',quality=95)


def bark():
    board=Image.new('RGB',(1600,2*424),(24,24,24));d=ImageDraw.Draw(board)
    for row,name in enumerate(['bark_smooth','bark_mossy']):
        for col,role in enumerate(['basecolor','height','normal','roughness']):
            image=Image.open(ROOT/f'{name}_{role}.png');assert image.size==(2048,2048)
            board.paste(image.convert('RGB').resize((400,400)),(col*400,row*424+24));d.text((col*400+8,row*424+5),name+' / '+role,fill='white')
    mask=np.asarray(Image.open(ROOT/'bark_moss_lichen_mask.png'))
    assert np.array_equal(mask[:,:,2],np.maximum(mask[:,:,0],mask[:,:,1]))
    report['bark_mask']={'moss_mean':float(mask[:,:,0].mean()/255),'lichen_mean':float(mask[:,:,1].mean()/255)}
    assert mask[:,:,0].max()>128 and mask[:,:,1].max()>64
    board.save(OUT/'bark-pbr.jpg',quality=94)

if __name__=='__main__':
    foliage();bark();(OUT/'validation.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
