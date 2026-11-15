#!/usr/bin/env python3
"""Prepare native-resolution imagegen foliage, edge padding and derived PBR.

Run through tools/capped. No upsampling: texel measurements refer to originals.
Normals are approximate vein relief, not measured photogrammetry.
"""
import json
from pathlib import Path
import numpy as np
from PIL import Image, ImageFilter
from scipy.ndimage import distance_transform_edt, label, find_objects
from prepare_tree_bark import linear, srgb

ROOT = Path('assets/foliage')


def pbr(name, rgb, alpha=None):
    lum = linear(rgb) @ np.array([.2126,.7152,.0722])
    height = np.asarray(Image.fromarray(np.uint8(np.clip(lum*600,0,255))).filter(ImageFilter.GaussianBlur(.7)),dtype=float)/255
    dy,dx = np.gradient(height)
    normal = np.stack([-dx*1.8,dy*1.8,np.ones_like(dx)],axis=-1)
    normal /= np.linalg.norm(normal,axis=-1,keepdims=True)
    # USD OpenGL +Y. Source image rows run down, tangent UV runs up.
    Image.fromarray(np.uint8(np.rint((normal*.5+.5)*255))).save(ROOT/(name+'-normal.png'))
    rough = np.clip(.68-lum*.5,.48,.75) if alpha is not None else np.clip(.91-height*.12,.73,.94)
    Image.fromarray(np.uint8(rough*255)).save(ROOT/(name+'-roughness.png'))
    pixels = np.uint8(np.rint(np.clip(rgb,0,1)*255))
    if alpha is not None: pixels = np.dstack([pixels,alpha])
    Image.fromarray(pixels).save(ROOT/(name+'-base.png'))


def main():
    report = {'source_resolution':{},'units':{},'bark':{},'normal':'derived vein relief; not measured'}
    for name in ['broad','needles','scale_fern','understory','micro','hemlock_twig','fir_twig','spruce_twig','juniper_twig','taro_leaf','ginger_leaf']:
        image = Image.open(ROOT/'source'/(name+'.png')).convert('RGBA')
        report['source_resolution'][name] = list(image.size)
        # Each cell remains at source resolution, with a little extra safe gutter.
        grid=1 if name.endswith(('_twig','_leaf')) else 2
        n = image.width//grid
        result = Image.new('RGBA',(n*grid,n*grid))
        boxes=[]
        for i in range(grid*grid):
            x,y = (i%grid)*n,(i//grid)*n
            cell = image.crop((x,y,x+n,y+n))
            a = np.array(cell.getchannel('A'))
            # Keep the main connected specimen; reject isolated generated speckles.
            mask = a>=128
            labels,count=label(mask)
            counts=np.bincount(labels.ravel());counts[0]=0
            mask=labels==int(counts.argmax())
            a[~mask]=0
            # Alpha stays antialiased at the boundary, hard-zero detached pixels.
            cell.putalpha(Image.fromarray(a))
            bbox=cell.getbbox()
            specimen=cell.crop(bbox)
            factor=min((n-32)/specimen.width,(n-32)/specimen.height,1.)
            specimen=specimen.resize((round(specimen.width*factor),round(specimen.height*factor)),Image.Resampling.LANCZOS)
            assert max(specimen.size)>=256, (name,i,specimen.size)
            px=(n-specimen.width)//2;py=n-16-specimen.height
            result.paste(specimen,(x+px,y+py))
            boxes.append({'cell':i,'native_long_edge_texels':max(specimen.size),'bbox':[x+px,y+py,x+px+specimen.width,y+py+specimen.height]})
        pixels=np.array(result);a=pixels[:,:,3];rgb=pixels[:,:,:3].astype(float)/255
        if name.endswith('_twig'):
            # Remove the central woody stem to measure all eight individual
            # needles independently. Remaining spans are conservative: the
            # part hidden by the removed strip is excluded from the count.
            needles=a>=128;needles[:,int(n*.44):int(n*.56)]=False
            components,count=label(needles);sizes=np.bincount(components.ravel())
            lengths=[max(box[0].stop-box[0].start,box[1].stop-box[1].start)
                     for i,box in enumerate(find_objects(components),1) if box and sizes[i]>256]
            assert len(lengths)==8 and min(lengths)>=256,(name,lengths)
            report['individual_needles']=report.get('individual_needles',{})
            report['individual_needles'][name]={'conservative_long_edges_texels':lengths,'count':len(lengths),'twig_length_m':.028 if name=='juniper_twig' else .04,'twig_width_m':.0468}
        # Remove bright green generated fringes using neighbouring opaque colour.
        valid=(a>230)&(rgb[:,:,1]<rgb[:,:,0]*4+.1)
        _,nearest=distance_transform_edt(~valid,return_indices=True)
        rgb[~valid]=rgb[tuple(nearest[:,~valid])]
        # Eight pixel colour dilation under zero alpha prevents black mip fringes.
        dist,near=distance_transform_edt(a==0,return_indices=True)
        pad=(a==0)&(dist<=12)
        rgb[pad]=rgb[tuple(near[:,pad])]
        rgb[a==0]=np.where(pad[a==0,None],rgb[a==0],0)
        if name in ['scale_fern','micro']: rgb*=np.array([.78,.76,.83])
        pbr(name,rgb,a)
        report['units'][name]=boxes
    image=Image.open(ROOT/'source/bark.png').convert('RGB')
    source=linear(np.asarray(image,dtype=float)/255)
    for name,target,tint in [('cypress',.105,(1.3,.85,.65)),('hemlock',.095,(.94,1.,1.04)),('wet_log',.065,(.85,.99,.83))]:
        rgb=source*np.array(tint)
        if name=='hemlock':
            luminance=source@np.array([.2126,.7152,.0722])
            # Neutralize the red cypress source before making grey-brown
            # hemlock bark. A small multiplier alone retains its red cast.
            rgb=.8*luminance[:,:,None]*np.array([1.08,1.,.90])+.2*source
        elif name=='wet_log':
            # Wet deadwood is chocolate brown; preserve the fissures without
            # carrying the red cypress source's pink/red cast into fallen logs.
            luminance=source@np.array([.2126,.7152,.0722])
            rgb=.85*luminance[:,:,None]*np.array([1.20,.95,.72])+.15*source
        rgb*=target/float((rgb@np.array([.2126,.7152,.0722])).mean())
        # Bound every linear channel, rather than treating an sRGB number as linear.
        rgb=np.clip(rgb,.05,.2)
        for axis in [0,1]:
            for i in range(40):
                a=[slice(None)]*3;b=a.copy();a[axis]=i;b[axis]=-1-i
                delta=(rgb[tuple(b)]-rgb[tuple(a)])*.5*(1-i/40)**2
                rgb[tuple(a)]+=delta;rgb[tuple(b)]-=delta
        pbr(name,srgb(rgb))
        # Keep the decoded UNORM8 values inside the requested interval too.
        # Rounding the floating bounds otherwise produces .0497 / .2016.
        base=ROOT/(name+'-base.png')
        encoded=np.clip(np.asarray(Image.open(base)),64,123).astype(np.uint8)
        Image.fromarray(encoded).save(base)
        decoded=linear(encoded.astype(float)/255)
        report['bark'][name]={'linear_channel_range':[float(decoded.min()),float(decoded.max())],'mean_linear_rgb':decoded.mean(axis=(0,1)).tolist(),'tile_m':[1,1]}
    (ROOT/'quality.json').write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps(report,indent=2))


if __name__=='__main__':main()
