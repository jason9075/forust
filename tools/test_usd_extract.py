"""Regression fixtures for the USD extraction boundary (run via tools/capped)."""
import json
from pathlib import Path
import tempfile
import unittest

from pxr import Gf, Sdf, Usd, UsdGeom, UsdUtils
from usd_extract import extract, leaf_card_metadata


class ExtractTests(unittest.TestCase):
    def test_authored_leaf_card_uses_prototype_space_and_keeps_atlas_uvs(self):
        stage = Usd.Stage.CreateInMemory()
        prim = UsdGeom.Mesh.Define(stage,'/Tree/Leaf').GetPrim()
        prim.CreateAttribute('forest:leafCardPoints',Sdf.ValueTypeNames.Point3fArray).Set([(0,0,0),(1,0,0),(1,1,0),(0,1,0)])
        prim.CreateAttribute('forest:leafCardUVs',Sdf.ValueTypeNames.TexCoord2fArray).Set([(.5,1),(1,1),(1,.5),(.5,.5)])
        result = leaf_card_metadata(prim,Gf.Matrix4d().SetTranslate(Gf.Vec3d(0,0,2)))
        self.assertEqual(result[0]['points'][0],[0,0,2])
        self.assertEqual(result[0]['points'][2],[1,1,2])
        self.assertEqual(result[0]['uvs'][0],[.5,1])
        self.assertEqual(result[0]['uvs'][2],[1,.5])

    def test_face_varying_indices_weld_equal_attributes(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            stage = Usd.Stage.CreateNew(str(root / 'mesh.usda'))
            UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
            UsdGeom.SetStageMetersPerUnit(stage, 1)
            mesh = UsdGeom.Mesh.Define(stage, '/Tree')
            stage.SetDefaultPrim(mesh.GetPrim())
            mesh.CreatePointsAttr([(0,0,0), (1,0,0), (1,1,0), (0,1,0)])
            mesh.CreateFaceVertexCountsAttr([3,3])
            mesh.CreateFaceVertexIndicesAttr([0,1,2,0,2,3])
            mesh.CreateNormalsAttr([(0,0,1)] * 6)
            mesh.SetNormalsInterpolation(UsdGeom.Tokens.faceVarying)
            uv = UsdGeom.PrimvarsAPI(mesh).CreatePrimvar('st', Sdf.ValueTypeNames.TexCoord2fArray, UsdGeom.Tokens.faceVarying)
            uv.Set([(0,0),(1,0),(1,1),(0,0),(1,1),(0,1)])
            stage.GetRootLayer().Save()
            UsdUtils.CreateNewUsdzPackage(Sdf.AssetPath(str(root / 'mesh.usda')), str(root / 'mesh.usdz'))
            extract(root / 'mesh.usdz', root / 'ir')
            scene = json.loads((root / 'ir' / 'scene.json').read_text())
            self.assertEqual(scene['meshes'][0]['vertex_count'], 4)
            self.assertEqual(scene['source_triangles'], 2)
            # A real UV seam at the shared origin must stay split.
            uv.Set([(0,0),(1,0),(1,1),(0.25,0),(1,1),(0,1)])
            stage.GetRootLayer().Save()
            UsdUtils.CreateNewUsdzPackage(Sdf.AssetPath(str(root / 'mesh.usda')), str(root / 'seam.usdz'))
            extract(root / 'seam.usdz', root / 'seam-ir')
            scene = json.loads((root / 'seam-ir' / 'scene.json').read_text())
            self.assertEqual(scene['meshes'][0]['vertex_count'], 5)

    def test_point_instancer_keeps_prototypes_and_transforms(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            stage = Usd.Stage.CreateNew(str(root / 'tree.usda'))
            UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
            UsdGeom.SetStageMetersPerUnit(stage, 1)
            tree = UsdGeom.Xform.Define(stage, '/Tree')
            stage.SetDefaultPrim(tree.GetPrim())
            tree.GetPrim().CreateAttribute('forest:wholeLodMinimumTriangles',Sdf.ValueTypeNames.Int).Set(20000)
            twig = UsdGeom.Xform.Define(stage, '/Tree/Prototypes/Twig')
            twig.AddTranslateOp().Set((0,0,2))
            mesh = UsdGeom.Mesh.Define(stage, '/Tree/Prototypes/Twig/Geom')
            mesh.CreatePointsAttr([(0,0,0),(1,0,0),(0,1,0)])
            mesh.CreateFaceVertexCountsAttr([3])
            mesh.CreateFaceVertexIndicesAttr([0,1,2])
            instancer = UsdGeom.PointInstancer.Define(stage, '/Tree/Instances')
            instancer.CreatePrototypesRel().SetTargets([twig.GetPath()])
            instancer.CreateProtoIndicesAttr([0,0])
            instancer.CreatePositionsAttr([(1,2,3),(4,5,6)])
            stage.GetRootLayer().Save()
            UsdUtils.CreateNewUsdzPackage(Sdf.AssetPath(str(root / 'tree.usda')), str(root / 'tree.usdz'))
            extract(root / 'tree.usdz', root / 'ir')
            scene = json.loads((root / 'ir' / 'scene.json').read_text())
            self.assertEqual(scene['source_triangles'], 1)
            self.assertEqual(len(scene['prototypes']), 1)
            self.assertEqual([i['prototype_id'] for i in scene['instances']], [0,0])
            self.assertEqual(scene['instances'][0]['transform'][12:15], [1,2,5])
            self.assertEqual(scene['instances'][1]['transform'][12:15], [4,5,8])


if __name__ == '__main__':
    unittest.main()
