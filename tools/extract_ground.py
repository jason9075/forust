#!/usr/bin/env python3
"""Extract four USD PreviewSurface forest-floor materials; never infer PNG filenames."""
import argparse
import json
import math
from pathlib import Path
from pxr import Usd, UsdGeom, UsdShade


def extract(source):
    result = []
    for name in ('leaves', 'mud', 'moss', 'path'):
        stage = Usd.Stage.Open(str(source / f'{name}.usda'))
        if not stage or UsdGeom.GetStageUpAxis(stage) != 'Z' or UsdGeom.GetStageMetersPerUnit(stage) != 1:
            raise ValueError(f'{name}: expected Z-up metres')
        mat = UsdShade.Material.Get(stage, '/Ground/Material')
        shader, _, _ = mat.ComputeSurfaceSource()
        if not shader or shader.GetIdAttr().Get() != 'UsdPreviewSurface':
            raise ValueError(f'{name}: expected UsdPreviewSurface')
        metadata = stage.GetRootLayer().customLayerData
        width = float(metadata['tileWidthM'])
        height = float(metadata['tileHeightM'])
        relief = float(metadata['heightScaleM'])
        if not all(math.isfinite(v) and v > 0 for v in (width, height, relief)) or width != height:
            raise ValueError(f'{name}: expected positive finite square tile size and relief in metres')
        item = {'tile_size_m': width, 'height_scale_m': relief}
        for role, input_name in [('base_color', 'diffuseColor'), ('normal', 'normal'), ('roughness', 'roughness'), ('height', 'displacement')]:
            connection = shader.GetInput(input_name).GetConnectedSource()
            if not connection:
                raise ValueError(f'{name}: missing {role}')
            tex = UsdShade.Shader(connection[0].GetPrim())
            if tex.GetIdAttr().Get() != 'UsdUVTexture':
                raise ValueError(f'{name}: expected UsdUVTexture')
            asset = tex.GetInput('file').Get()
            path = Path(asset.resolvedPath)
            if not path.is_file():
                raise ValueError(f'{name}: missing texture {asset}')
            item[role] = str(path)
        result.append(item)
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    args = parser.parse_args()
    print(json.dumps(extract(args.source.resolve())))
