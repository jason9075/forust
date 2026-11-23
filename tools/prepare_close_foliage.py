#!/usr/bin/env python3
"""Prepare native-resolution imagegen foliage, edge padding and derived PBR.

Run through tools/capped. No upsampling: texel measurements refer to originals.
Normals are approximate vein relief, not measured photogrammetry.
"""
import json
from pathlib import Path
import numpy as np
from PIL import Image
from scipy.ndimage import distance_transform_edt, label, find_objects
from prepare_tree_bark import linear, srgb
from scipy.ndimage import gaussian_filter

ROOT = Path('assets/foliage')


def pbr(name, rgb, alpha=None):
    lum = linear(rgb) @ np.array([.2126,.7152,.0722])
    if alpha is not None:
        # Native vein contrast becomes physical relief. The old derivative of
        # 8-bit luminance produced almost exactly (128,128,255) everywhere.
        fine=gaussian_filter(lum, .8)-gaussian_filter(lum, 5.)
        valid=alpha>230
        scale=max(float(np.percentile(np.abs(fine[valid]),95)),1e-5)
        height=gaussian_filter(np.clip(fine/scale,-2,2),.65)
        dy,dx=np.gradient(height)
        # ~0.1 mm vein relief on a 0.12 m / 595 texel leaf.
        nx=np.clip(-dx*.65,-.8,.8);ny=np.clip(dy*.65,-.8,.8)
        normal=np.stack([nx,ny,np.ones_like(dx)],axis=-1)
        rough=np.clip(.43-.06*height+.045*np.sin(lum*170),.30,.62)
        # Thicker central/secondary veins transmit less; save the original map
        # in USD. Current runtime contract can only carry its scalar average.
        transmission=np.clip(.36-.12*np.maximum(height,0),.12,.43)
        Image.fromarray(np.uint8(transmission*255)).save(ROOT/(name+'-transmission.png'))
    else:
        height=gaussian_filter(lum,.7)
        dy,dx=np.gradient(height)
        normal=np.stack([-dx*55,dy*55,np.ones_like(dx)],axis=-1)
        rough=np.clip(.94-height*.3,.78,.96)
    normal /= np.linalg.norm(normal,axis=-1,keepdims=True)
    Image.fromarray(np.uint8(np.rint((normal*.5+.5)*255))).save(ROOT/(name+'-normal.png'))
    Image.fromarray(np.uint8(rough*255)).save(ROOT/(name+'-roughness.png'))
    pixels = np.uint8(np.rint(np.clip(rgb,0,1)*255))
    if alpha is not None: pixels = np.dstack([pixels,alpha])
    Image.fromarray(pixels).save(ROOT/(name+'-base.png'))


JUNIPER_TARGET=np.array([.050,.078,.060])


def spruce_twig_gain(rgb):
    return np.where(rgb[...,1]>rgb[...,0]*1.05,1.,.45)


def juniper_gain(colour,alpha):
    return JUNIPER_TARGET/colour[alpha>230].mean(axis=0)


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
        if name=='spruce_twig':
            # T46: the bright orange twig is a quarter of the opaque texels and
            # made spruce crowns read yellow-speckled; shade it like a twig
            # mostly hidden under the needles.
            rgb=srgb(linear(rgb)*spruce_twig_gain(rgb)[...,None])
        if name=='juniper_twig':
            # T46: Yushan juniper is glaucous blue-green but still dark foliage;
            # the uncalibrated source (linear mean ~0.2/0.25/0.19) glowed white.
            rgb=srgb(np.clip(linear(rgb)*juniper_gain(linear(rgb),a),0,1))
        if name=='broad':
            # Evergreen laurel/oak blades are dark and leathery. Calibrate in
            # linear light; retain native vein contrast rather than painting
            # over it or changing runtime exposure to hide pale foliage.
            colour=linear(rgb)*np.array([.55,.62,.65])
            lum=colour@np.array([.2126,.7152,.0722])
            contrast=np.clip(1+.7*(lum/np.maximum(gaussian_filter(lum,8),1e-5)-1),.6,1.4)
            colour*=contrast[:,:,None]
            rgb=srgb(np.clip(colour,0,1))
            back=colour*np.array([1.25,1.38,1.6])
            back=np.uint8(np.rint(np.clip(srgb(back),0,1)*255))
            Image.fromarray(np.dstack([back,a])).save(ROOT/'broad-back.png')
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
    # Restore the wet, moss-bearing T8 broadleaf source rather than reusing
    # grey hemlock bark for every laurel and oak. No enlargement of the source.
    wet=Image.open('assets/trees/textures/revision/bark_wet_generated.png').convert('RGB')
    wet=linear(np.asarray(wet,dtype=float)/255)
    for i,tint in enumerate([(1.30,.91,.62),(1.14,.98,.68),(1.20,.94,.73)],1):
        colour=wet*np.array(tint)
        colour*=.085/float((colour@np.array([.2126,.7152,.0722])).mean())
        # The 0.08–0.2 target is the average albedo range; dark fissures and moss
        # retain their measured variation instead of lifting all channels to grey.
        colour=np.clip(colour,.018,.20)
        for _ in range(6):
            colour=np.clip(colour*(.085/float((colour@np.array([.2126,.7152,.0722])).mean())),.018,.20)
        for axis in [0,1]:
            for k in range(32):
                a=[slice(None)]*3;b=a.copy();a[axis]=k;b[axis]=-k-1
                delta=(colour[tuple(b)]-colour[tuple(a)])*.5*(1-k/32)**2
                colour[tuple(a)]+=delta;colour[tuple(b)]-=delta
        name='broad_bark_'+str(i)
        pbr(name,srgb(colour))
        decoded=linear(np.asarray(Image.open(ROOT/(name+'-base.png')),dtype=float)/255)
        report['bark'][name]={'linear_channel_range':[float(decoded.min()),float(decoded.max())], 'mean_linear_rgb':decoded.mean(axis=(0,1)).tolist(),'tile_m':[1,1]}
    (ROOT/'quality.json').write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps(report,indent=2))


if __name__=='__main__':main()
