#!/usr/bin/env python3
"""Derive approximate height/normal/roughness from generated albedo and author USD.

Run only on selected imagegen output. Height is a luminance heuristic, not a scan.
The user explicitly permits derived height and requires height-derived normals.
"""
import argparse
from pathlib import Path
import numpy as np
from PIL import Image, ImageFilter
from pxr import Gf, Sdf, Usd, UsdGeom, UsdShade


def material(stage, root, name, base, roughness, normal=None, height=None, cutout=False):
    mat = UsdShade.Material.Define(stage, root + '/Material')
    surf = UsdShade.Shader.Define(stage, root + '/Material/Surface')
    surf.CreateIdAttr('UsdPreviewSurface')
    mat.CreateSurfaceOutput().ConnectToSource(surf.ConnectableAPI(), 'surface')
    surf.CreateInput('roughness', Sdf.ValueTypeNames.Float).Set(roughness)
    surf.CreateInput('metallic', Sdf.ValueTypeNames.Float).Set(0)
    st = UsdShade.Shader.Define(stage, root + '/Material/ST')
    st.CreateIdAttr('UsdPrimvarReader_float2')
    st.CreateInput('varname', Sdf.ValueTypeNames.Token).Set('st')
    for role, file, target, scalar in [('Color', base, 'diffuseColor', False), ('Normal', normal, 'normal', False), ('Height', height, 'displacement', True)]:
        if file is None:
            continue
        tex = UsdShade.Shader.Define(stage, root + '/Material/' + role)
        tex.CreateIdAttr('UsdUVTexture')
        tex.CreateInput('file', Sdf.ValueTypeNames.Asset).Set(Sdf.AssetPath(file))
        tex.CreateInput('sourceColorSpace', Sdf.ValueTypeNames.Token).Set('sRGB' if role == 'Color' else 'raw')
        tex.CreateInput('wrapS', Sdf.ValueTypeNames.Token).Set('repeat')
        tex.CreateInput('wrapT', Sdf.ValueTypeNames.Token).Set('repeat')
        tex.CreateInput('st', Sdf.ValueTypeNames.Float2).ConnectToSource(st.ConnectableAPI(), 'result')
        if role == 'Normal':
            tex.CreateInput('scale', Sdf.ValueTypeNames.Float4).Set(Gf.Vec4f(2,2,2,1))
            tex.CreateInput('bias', Sdf.ValueTypeNames.Float4).Set(Gf.Vec4f(-1,-1,-1,0))
        surf.CreateInput(target, Sdf.ValueTypeNames.Float if scalar else (Sdf.ValueTypeNames.Normal3f if role=='Normal' else Sdf.ValueTypeNames.Color3f)).ConnectToSource(tex.ConnectableAPI(), 'r' if scalar else 'rgb')
        if role == 'Color' and cutout:
            surf.CreateInput('opacity', Sdf.ValueTypeNames.Float).ConnectToSource(tex.ConnectableAPI(), 'a')
            surf.CreateInput('opacityThreshold', Sdf.ValueTypeNames.Float).Set(0.5)
    return mat, surf


def prepare(source, name, tile_m=2.0, preview_dir=Path('out/t7-ground')):
    if tile_m <= 0:
        raise ValueError('tile size must be positive metres')
    dest = Path('assets/ground'); dest.mkdir(parents=True, exist_ok=True)
    img = Image.open(source).convert('RGB').resize((2048,2048), Image.Resampling.LANCZOS)
    img.save(dest / f'{name}-base.png')
    rgb = np.asarray(img, dtype=np.float32)/255
    lum = rgb @ np.array([0.2126,0.7152,0.0722], np.float32)
    # Gentle relief only: bright litter/moss above dark humus; no baked specular assumption.
    low, high = np.percentile(lum, [2,98])
    height = np.clip((lum-low)/max(high-low, 0.01),0,1)*0.65+0.15
    height = np.asarray(Image.fromarray(np.uint8(height*255)).filter(ImageFilter.GaussianBlur(1)),dtype=np.float32)/255
    Image.fromarray(np.uint8(height*255)).save(dest / f'{name}-height.png')
    dx=(np.roll(height,-1,1)-np.roll(height,1,1))*0.04/(2*tile_m/2048)
    dy=(np.roll(height,-1,0)-np.roll(height,1,0))*0.04/(2*tile_m/2048)
    normal=np.stack([-dx,-dy,np.ones_like(dx)],axis=-1)
    normal/=np.linalg.norm(normal,axis=-1,keepdims=True)
    Image.fromarray(np.uint8(np.clip(normal*0.5+0.5,0,1)*255)).save(dest/f'{name}-normal.png')
    rough=np.clip({'leaves':0.77,'mud':0.87,'moss':0.94,'path':0.83}[name]+(height-0.5)*0.12,0,1)
    Image.fromarray(np.uint8(rough*255)).save(dest/f'{name}-roughness.png')
    stage=Usd.Stage.CreateNew(str(dest/f'{name}.usda'))
    root=UsdGeom.Xform.Define(stage,'/Ground'); stage.SetDefaultPrim(root.GetPrim())
    UsdGeom.SetStageUpAxis(stage,'Z'); UsdGeom.SetStageMetersPerUnit(stage,1)
    stage.GetRootLayer().customLayerData = {
        'tileWidthM': tile_m, 'tileHeightM': tile_m,
        'heightScaleM': 0.04,
        'heightMethod': 'luminance heuristic, not measured relief',
        'leafLengthMinM': 0.08, 'leafLengthMaxM': 0.15,
    }
    mat,surf=material(stage,'/Ground',name,f'{name}-base.png',0.8,f'{name}-normal.png',f'{name}-height.png')
    tex=UsdShade.Shader.Define(stage,'/Ground/Material/Roughness'); tex.CreateIdAttr('UsdUVTexture')
    tex.CreateInput('file',Sdf.ValueTypeNames.Asset).Set(Sdf.AssetPath(f'{name}-roughness.png'))
    tex.CreateInput('sourceColorSpace',Sdf.ValueTypeNames.Token).Set('raw')
    tex.CreateInput('wrapS',Sdf.ValueTypeNames.Token).Set('repeat'); tex.CreateInput('wrapT',Sdf.ValueTypeNames.Token).Set('repeat')
    tex.CreateInput('st',Sdf.ValueTypeNames.Float2).ConnectToSource(UsdShade.Shader.Get(stage,'/Ground/Material/ST').ConnectableAPI(),'result')
    surf.GetInput('roughness').ConnectToSource(tex.ConnectableAPI(),'r')
    stage.GetRootLayer().Save()
    preview=Image.new('RGB',(1536,1536)); tile=img.resize((512,512))
    for y in range(3):
        for x in range(3): preview.paste(tile,(x*512,y*512))
    out=preview_dir;out.mkdir(parents=True,exist_ok=True)
    preview.save(out/f'{name}-3x3.jpg',quality=94)
    # Boundary jump versus ordinary adjacent-pixel differences, not a proof of seamlessness.
    arr=np.asarray(img,dtype=np.float32)
    score={'x_seam':float(np.abs(arr[:,0]-arr[:,-1]).mean()),'y_seam':float(np.abs(arr[0]-arr[-1]).mean()),'interior':float((np.abs(np.diff(arr,axis=0)).mean()+np.abs(np.diff(arr,axis=1)).mean())/2)}
    import json
    (out/f'{name}-seam.json').write_text(json.dumps(score,indent=2)+'\n')
    print(name,score)

if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('name',choices=['leaves','mud','moss','path']);parser.add_argument('source',type=Path)
    parser.add_argument('--tile-m', type=float, default=2.0, help='Physical width and height of one UV repeat in metres')
    parser.add_argument('--preview-dir', type=Path, default=Path('out/t7-ground'))
    args=parser.parse_args();prepare(args.source,args.name,args.tile_m,args.preview_dir)
