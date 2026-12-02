#!/usr/bin/env python3
"""Derive approximate height/normal/roughness from generated albedo and author USD.

Run only on selected imagegen output. Height is a luminance heuristic, not a scan.
The user explicitly permits derived height and requires height-derived normals.
"""
import argparse
from pathlib import Path
import numpy as np
from PIL import Image
from scipy.ndimage import gaussian_filter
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


def cyclic_strip(first, second):
    """Quilt a pair of 2 m patches, including the overlap at the repeat boundary."""
    overlap = 256  # 40 cm at 640 texels per metre
    stride = first.shape[1] - overlap

    def join(left, right):
        tail = left[:, stride:]
        head = right[:, :overlap]
        difference = tail.astype(np.float32) - head
        error = np.mean(difference * difference, axis=2)
        # Find a connected minimum-colour-error cut. Fix both endpoints so that
        # the second (transposed) pass preserves the first strip's periodicity.
        middle = overlap // 2
        cost = np.full(overlap, np.inf)
        cost[middle] = error[0, middle]
        step = np.empty(error.shape, dtype=np.int8)
        for y in range(1, len(error)):
            padded = np.pad(cost, 1, constant_values=np.inf)
            candidates = np.stack((padded[:-2], cost, padded[2:]))
            step[y] = np.argmin(candidates, axis=0) - 1
            cost = error[y] + candidates.min(axis=0)
        cut = np.empty(len(error), dtype=np.int32)
        cut[-1] = middle
        for y in range(len(error) - 1, 0, -1):
            cut[y - 1] = cut[y] + step[y, cut[y]]
        alpha = np.clip((np.arange(overlap) - cut[:, None]) / 4 + 0.5, 0, 1)
        seam = tail + (head.astype(np.float32) - tail) * alpha[:, :, None]
        return np.concatenate((np.rint(seam).astype(np.uint8), right[:, overlap:stride]), axis=1)

    return np.concatenate((join(second, first), join(first, second)), axis=1)


def quilt(source, variant):
    def patch(path):
        with Image.open(path) as image:
            return np.array(image.convert('RGB').resize((1280, 1280), Image.Resampling.LANCZOS))

    def periodic_page(image):
        upper = cyclic_strip(image, np.rot90(image, 2))
        lower = cyclic_strip(np.rot90(image, 1), np.rot90(image, 3))
        return cyclic_strip(upper.swapaxes(0, 1), lower.swapaxes(0, 1)).swapaxes(0, 1)

    original = periodic_page(patch(source)).astype(np.float32)
    alternate = periodic_page(patch(variant)).astype(np.float32)
    # Match the broad exposure and white balance while keeping local mineral and leaf colour.
    variant_mean = alternate.mean(axis=(0, 1), dtype=np.float64)
    gain = original.mean(axis=(0, 1), dtype=np.float64) / np.maximum(variant_mean, 1.0)
    alternate = np.clip(alternate * gain.astype(np.float32) ** 0.9, 0, 255)
    # Periodic metre-scale pockets, with irregular boundaries that follow the local relief.
    phase = np.arange(2048, dtype=np.float32) * (2 * np.pi / 2048)
    x, y = phase[None, :], phase[:, None]
    pockets = (np.sin(x + 1.4 * np.sin(y)) + 0.72 * np.cos(2 * y - x + 0.7)
               + 0.42 * np.sin(2 * x + y) + 0.19 * np.cos(5 * y + x))
    brightness_delta = (alternate[:, :, 1] - original[:, :, 1]) / 255
    weight = np.clip(0.5 + (pockets + brightness_delta) * 6, 0, 1)[:, :, None]
    result = original + weight * (alternate - original)
    return Image.fromarray(np.rint(result).astype(np.uint8))


def prepare(source, name, tile_m=2.0, preview_dir=Path('out/t7-ground'), variant=None):
    if tile_m <= 0:
        raise ValueError('tile size must be positive metres')
    dest = Path('assets/ground'); dest.mkdir(parents=True, exist_ok=True)
    if variant is None:
        img = Image.open(source).convert('RGB').resize((2048,2048), Image.Resampling.LANCZOS)
    else:
        # Two 1.6 m strides in each direction; inputs depict 2 m square each.
        img = quilt(source, variant)
        tile_m *= 1.6
    img.save(dest / f'{name}-base.png')
    rgb = np.asarray(img, dtype=np.float32)/255
    lum = rgb @ np.array([0.2126,0.7152,0.0722], np.float32)
    # Remove broad pigment/exposure changes before estimating silhouettes.
    # These bands use the finished quilt (including seams), in its own UVs.
    detail = gaussian_filter(lum, 1.25, mode='wrap')
    body = gaussian_filter(detail, 4, mode='wrap')
    substrate = gaussian_filter(body, 18, mode='wrap')
    contrast = gaussian_filter(abs(detail - substrate), 14, mode='wrap') + 0.032
    profile = 0.32 * np.tanh((body - substrate) / contrast)
    profile += 0.18 * np.tanh((detail - body) / contrast)
    amplitude = {'leaves': 1.0, 'mud': 0.64, 'moss': 0.82, 'path': 0.68}[name]
    height_bytes = np.rint((0.5 + amplitude * profile) * 255).astype(np.uint8)
    Image.fromarray(height_bytes).save(dest / f'{name}-height.png')
    height = height_bytes.astype(np.float32) / 255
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
        'heightMethod': 'local contrast at leaf-body and edge scales',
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
    parser.add_argument('--tile-m', type=float, default=2.0, help='Width and height of one input tile in metres (the quilted repeat is 1.6 times wider)')
    parser.add_argument('--preview-dir', type=Path, default=Path('out/t7-ground'))
    parser.add_argument('--variant', type=Path, help='Second albedo image with the same physical footprint')
    args=parser.parse_args();prepare(args.source,args.name,args.tile_m,args.preview_dir,args.variant)
