#!/usr/bin/env python3
"""Calibrate generated bark albedo in linear light; derive approximate PBR maps.

The original imagegen output is preserved. This reproducible material pipeline
calibrates brightness, builds periodic edges and encodes tangent-space relief;
it is not a replacement for the authored image. Run through tools/capped.
"""
import json
from pathlib import Path
import numpy as np
from PIL import Image


def linear(rgb):
    return np.where(rgb<=.04045,rgb/12.92,((rgb+.055)/1.055)**2.4)


def srgb(rgb):
    return np.where(rgb<=.0031308,rgb*12.92,1.055*np.maximum(rgb,0)**(1/2.4)-.055)


def main():
    root=Path('assets/trees/textures/revision')
    image=Image.open(root/'bark_wet_generated.png').convert('RGB').resize((2048,2048),Image.Resampling.LANCZOS)
    rgb=linear(np.asarray(image,dtype=np.float32)/255)
    # Bring opposite border strips to the same midpoint with a smooth taper.
    # Each pair converges to the same edge; no artificial mirrored tile repeat.
    band=96
    for axis in [0,1]:
        for i in range(band):
            a=[slice(None)]*3;b=a.copy();a[axis]=i;b[axis]=-1-i
            weight=(1-i/band)**2*.5
            delta=(rgb[tuple(b)]-rgb[tuple(a)])*weight
            rgb[tuple(a)]+=delta;rgb[tuple(b)]-=delta
    lum=rgb@np.array([.2126,.7152,.0722],dtype=np.float32)
    stats=[]
    for i,(target,tint) in enumerate([(.09,(1.05,.97,.92)),(.13,(1.14,.94,.85)),(.18,(.94,1.02,.94))],1):
        # Tint retains photographed moss/lichen hue, then normalize mean Y.
        colour=rgb*np.array(tint,dtype=np.float32)
        colour*=target/float((colour@np.array([.2126,.7152,.0722])).mean())
        colour=np.clip(colour,0,.65)
        encoded=np.uint8(np.rint(np.clip(srgb(colour),0,1)*255))
        Image.fromarray(encoded).save(root/f'bark_wet_{i:02}_basecolor.png')
        final=linear(encoded.astype(np.float32)/255); y=final@np.array([.2126,.7152,.0722])
        stats.append(dict(variant=i,mean_linear_rgb=final.mean(axis=(0,1)).tolist(),mean_linear_luminance=float(y.mean()),p05_p95=np.percentile(y,[5,95]).tolist()))
    h=(lum-lum.min())/max(float(np.ptp(lum)),1e-8)
    dx=(np.roll(h,-1,1)-np.roll(h,1,1))*5;dy=(np.roll(h,-1,0)-np.roll(h,1,0))*5
    normal=np.stack([-dx,-dy,np.ones_like(h)],axis=2);normal/=np.linalg.norm(normal,axis=2,keepdims=True)
    Image.fromarray(np.uint8(np.rint((normal*.5+.5)*255))).save(root/'bark_wet_normal.png')
    Image.fromarray(np.uint8(np.clip(.82-h*.22,.55,.86)*255)).save(root/'bark_wet_roughness.png')
    (root/'calibration.json').write_text(json.dumps(dict(source_resolution=[1254,1254],output_resolution=[2048,2048],variants=stats,normal='approximate luminance relief; top-left +texture-v; generator converts Y'),indent=2)+'\n')
    print(json.dumps(stats,indent=2))


if __name__=='__main__': main()
