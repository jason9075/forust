#!/usr/bin/env python3
"""Prepare imagegen forest-tree PBR maps and machine-readable atlas metadata.

Deterministic import only: resampling, transparent-RGB dilation, approximate
height-derived normals and transmission tint. Artistic changes use imagegen.
"""
from pathlib import Path
import argparse
import json
import numpy as np
from PIL import Image, ImageDraw
from scipy.ndimage import distance_transform_edt, gaussian_filter

ROOT=Path(__file__).resolve().parent
SIZE=2048


def load(name):
    return Image.open(ROOT/f'{name}-generated.png')


def write(name, array, mode=None):
    image=Image.fromarray(np.uint8(np.clip(array,0,1)*255+0.5),mode=mode)
    image.save(ROOT/f'{name}.png',optimize=True)


def linear(rgb):
    return np.where(rgb<=0.04045,rgb/12.92,((rgb+0.055)/1.055)**2.4)


def srgb(rgb):
    return np.where(rgb<=0.0031308,rgb*12.92,1.055*np.maximum(rgb,0)**(1/2.4)-0.055)


def normal_from_height(height, width_m, length_m, scale_m, wrap=False, max_slope=None):
    if wrap:
        dx=(np.roll(height,-1,axis=1)-np.roll(height,1,axis=1))*scale_m/(2*width_m/height.shape[1])
        dy=(np.roll(height,-1,axis=0)-np.roll(height,1,axis=0))*scale_m/(2*length_m/height.shape[0])
    else:
        dy,dx=np.gradient(height)
        dx*=scale_m/(width_m/height.shape[1]);dy*=scale_m/(length_m/height.shape[0])
    if max_slope:
        slope=np.hypot(dx,dy);factor=np.minimum(1,max_slope/np.maximum(slope,1e-6));dx*=factor;dy*=factor
    n=np.stack([-dx,-dy,np.ones_like(height)],axis=-1)
    n/=np.linalg.norm(n,axis=-1,keepdims=True)
    return n*.5+.5


def bark(name):
    image=load(name).convert('RGB').resize((SIZE,SIZE),Image.Resampling.LANCZOS)
    rgb=np.asarray(image,dtype=np.float32)/255
    image.save(ROOT/f'{name}_basecolor.png',optimize=True)
    lum=linear(rgb)@np.array([.2126,.7152,.0722],dtype=np.float32)
    lo,hi=np.percentile(lum,[2,98])
    h=gaussian_filter(np.clip((lum-lo)/max(hi-lo,.01),0,1),2,mode='wrap')*.48+.22
    moss=np.zeros_like(h);lichen=np.zeros_like(h)
    if name=='bark_mossy':
        # Appearance masks are heuristics from the selected albedo, not semantic scans.
        r,g,b=rgb.transpose(2,0,1)
        moss=np.clip((g-r+.025)/.035,0,1)*np.clip((g-b-.11)/.08,0,1)
        pale=np.clip((np.minimum(np.minimum(r,g),b)-.25)/.22,0,1)
        lichen=pale*(1-np.clip((rgb.max(axis=2)-rgb.min(axis=2))/.23,0,1))
        moss=gaussian_filter(moss,.7);lichen=gaussian_filter(lichen,.7)*(1-moss)
        write('bark_moss_lichen_mask',np.stack([moss,lichen,np.maximum(moss,lichen)],axis=-1))
        h=np.clip(h+moss*.12,0,1)
    write(name+'_height',h)
    write(name+'_normal',normal_from_height(h,.5,1,.008,wrap=True))
    write(name+'_roughness',np.clip(.78+(h-.5)*.1+moss*.11+lichen*.07,.6,.98))
    out=Path('out/t8-textures');out.mkdir(parents=True,exist_ok=True)
    preview=Image.new('RGB',(1024,1536));tile=image.resize((512,512))
    for y in range(3):
        for x in range(2):preview.paste(tile,(x*512,y*512))
    preview.save(out/f'{name}-tiling.jpg',quality=94)


def foliage(name):
    original=load(name)
    if original.mode!='RGBA':raise ValueError(f'{name}: generator did not return RGBA')
    rgba=np.asarray(original,dtype=np.float32)/255
    if (rgba[:,:,3]<.1).mean()<.2:raise ValueError(f'{name}: missing clean transparency')
    # Resize in premultiplied space, then recover straight alpha for runtime BC7.
    image=original.convert('RGBa').resize((SIZE,SIZE),Image.Resampling.LANCZOS).convert('RGBA')
    rgba=np.asarray(image,dtype=np.float32)/255;alpha=rgba[:,:,3].copy()
    if max(alpha[0].max(),alpha[-1].max(),alpha[:,0].max(),alpha[:,-1].max())>=.5:
        raise ValueError(f'{name}: leaf cut at outer image border')
    tiles=2 if name.startswith('leaves') else 1
    bounds=[]
    for row in range(tiles):
        for col in range(tiles):
            side=SIZE//tiles;x0=col*side;y0=row*side
            region=rgba[y0:y0+side,x0:x0+side];a=alpha[y0:y0+side,x0:x0+side]
            if max(a[0].max(),a[-1].max(),a[:,0].max(),a[:,-1].max())>=.5:
                raise ValueError(f'{name} tile {row*tiles+col}: silhouette crosses atlas cell')
            solid=a>=.5
            ys,xs=np.where(solid)
            if len(xs)==0:raise ValueError('empty atlas cell')
            bbox=[int(xs.min()),int(ys.min()),int(xs.max()+1),int(ys.max()+1)]
            # Pad transparent RGB with nearby foreground color per cell. Preserve alpha exactly.
            _,indices=distance_transform_edt(~(a>.9),return_indices=True)
            nearest=region[indices[0],indices[1],:3]
            region[:,:,:3]=np.where((a<.1)[:,:,None],nearest,region[:,:,:3])
            rgba[y0:y0+side,x0:x0+side]=region
            colors=linear(region[:,:,:3][solid])
            root_x=float(np.median(np.where(solid[ys.max()])[0]))
            bounds.append({'cell':row*tiles+col,
                           'safe_uv_min':[(x0+16)/SIZE,(y0+16)/SIZE],
                           'safe_uv_max':[(x0+side-16)/SIZE,(y0+side-16)/SIZE],
                           'attachment_uv':[(x0+root_x+.5)/SIZE,(y0+ys.max()+.5)/SIZE],
                           'uv_min':[col/tiles,row/tiles],
                           'uv_max':[(col+1)/tiles,(row+1)/tiles],
                           'opaque_bbox_px_local':bbox,'coverage':float(solid.mean()),
                           'linear_rgb_mean':colors.mean(axis=0).tolist()})
    rgb=rgba[:,:,:3]
    lum=linear(rgb)@np.array([.2126,.7152,.0722],dtype=np.float32)
    # Subtle vein detail; do not interpret flat-photo contrast as centimetres of relief.
    height=gaussian_filter(lum,2,mode='nearest')
    normal=normal_from_height(height,1,1,.002,wrap=False,max_slope=.35)
    normal[alpha<.1]=[.5,.5,1]
    write(name+'_basecolor',rgba)
    write(name+'_normal',np.dstack([normal,alpha]))
    # Non-emissive transmission tint, with modest increased green/yellow in linear light.
    trans=np.clip(linear(rgb)*[1.35,1.6,.9]+[.012,.023,.004],0,.65)
    write(name+'_transmission',np.dstack([srgb(trans),alpha]))
    return {'files':{role:f'{name}_{role}.png' for role in ['basecolor','normal','transmission']},
            'grid':[tiles,tiles],'cells':bounds,'resolution':[SIZE,SIZE],
            'uv_origin':'top-left; v increases down PNG rows; no baker flip',
            'attachment':'stem at bottom center of each cell, tip toward top',
            'normal':'OpenGL +Y toward increasing texture v; XYZ encoded [0,1]',
            'suggested_card_m':[.5,.6] if tiles==2 else [1.3,2.0]}


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('kind',choices=['bark','foliage','all']);a=p.parse_args()
    if a.kind in ('bark','all'):
        for name in ['bark_smooth','bark_mossy']:bark(name)
    if a.kind in ('foliage','all'):
        data={'schema':1,'maps':{},'alpha_cutoff':.5,'mip_padding_px':16,
              'color_space':{'basecolor':'sRGB','normal':'raw','transmission':'sRGB (not emission)'},
              'notes':'Generated albedo. Approximate derived normals/transmission, not measured optical data.'}
        for name in ['leaves_mature','leaves_young','fern_frond']:data['maps'][name]=foliage(name)
        (ROOT/'atlas.json').write_text(json.dumps(data,indent=2)+'\n')

if __name__=='__main__':main()
