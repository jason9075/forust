#!/usr/bin/env python3
"""Author small ground-hugging cutout meshes and self-contained USDZ packages."""
from pathlib import Path
import argparse
import numpy as np
from scipy.ndimage import gaussian_filter
from PIL import Image
from pxr import Sdf, Usd, UsdGeom, UsdShade, UsdUtils
from prepare_ground_maps import material


def package(name, image_path, width, relief):
    dest=Path('assets/ground/cards');dest.mkdir(parents=True,exist_ok=True)
    image=Image.open(image_path)
    if image.mode!='RGBA': raise ValueError('imagegen output must have real alpha')
    alpha=np.asarray(image.getchannel('A'))
    if alpha.min()!=0 or np.count_nonzero(alpha<128)<alpha.size*0.1: raise ValueError('missing transparent background')
    if max(alpha[0].max(),alpha[-1].max(),alpha[:,0].max(),alpha[:,-1].max())>=128: raise ValueError('cutout touches canvas edge')
    if name == 'litter_card':
        rgba = np.array(image)
        # Nearby opaque leaves and dark interstices indicate sheltered contact.
        rgb = rgba[:, :, :3].astype(np.float32) / 255
        density = gaussian_filter(alpha.astype(np.float32) / 255, 7)
        luma = rgb @ np.array([0.2126, 0.7152, 0.0722], np.float32)
        contact = density * (1 - luma)
        # Darken the leaf margins touching the soil without outlining every vein.
        margin = 1 - gaussian_filter(alpha.astype(np.float32) / 255, 3)
        soil = luma[:, :, None] * np.array([1.08, 0.97, 0.84], np.float32)
        weathered = 0.58 * rgb + 0.42 * soil
        rgba[:, :, :3] = np.rint(weathered * (0.72 - 0.19 * contact - 0.18 * margin)[:, :, None] * 255)
        image = Image.fromarray(rgba)
    image.save(dest/f'{name}.png')
    file=dest/f'{name}.usda'
    stage=Usd.Stage.CreateNew(str(file))
    root=UsdGeom.Xform.Define(stage,'/LeafCard');stage.SetDefaultPrim(root.GetPrim())
    UsdGeom.SetStageUpAxis(stage,'Z');UsdGeom.SetStageMetersPerUnit(stage,1)
    mesh=UsdGeom.Mesh.Define(stage,'/LeafCard/leaf_mesh')
    points=[];uvs=[];indices=[]
    n=8 if name == 'herb_card' else 4
    for y in range(n+1):
        for x in range(n+1):
            u=x/n;v=y/n
            z=0.004+relief*np.sin(np.pi*u)*np.sin(np.pi*v)
            if name == 'herb_card':
                # Match the two off-centre grass tufts and the low runner between them.
                left = np.exp(-((u-.30)/.23)**2 - ((v-.65)/.25)**2)
                right = np.exp(-((u-.70)/.22)**2 - ((v-.34)/.25)**2)
                z = .004 + relief * (left * .84 + right)
            points.append(((u-0.5)*width,(v-0.5)*width,float(z)));uvs.append((u,1-v))
    for y in range(n):
        for x in range(n):
            a=y*(n+1)+x;b=a+1;c=a+n+2;d=a+n+1
            indices.extend([a,b,c,a,c,d])
    mesh.CreatePointsAttr(points);mesh.CreateFaceVertexCountsAttr([3]*(len(indices)//3));mesh.CreateFaceVertexIndicesAttr(indices)
    mesh.CreateSubdivisionSchemeAttr('none');mesh.CreateDoubleSidedAttr(True)
    UsdGeom.PrimvarsAPI(mesh).CreatePrimvar('st',Sdf.ValueTypeNames.TexCoord2fArray,'vertex').Set(uvs)
    mat,_=material(stage,'/LeafCard',name,f'{name}.png',0.85,cutout=True)
    UsdShade.MaterialBindingAPI.Apply(mesh.GetPrim()).Bind(mat)
    stage.GetRootLayer().Save()
    package=dest/f'{name}.usdz'
    if package.exists():package.unlink()
    if not UsdUtils.CreateNewUsdzPackage(Sdf.AssetPath(str(file)),str(package)): raise RuntimeError('USD packaging failed')
    print(name, image.size, 'alpha coverage',float((alpha>=128).mean()),'metres',width,'triangles',len(indices)//3)

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('name',choices=['litter_card','herb_card']);p.add_argument('image',type=Path);a=p.parse_args()
    package(a.name,a.image,0.48 if a.name=='litter_card' else 0.68,0.008 if a.name=='litter_card' else 0.21)
