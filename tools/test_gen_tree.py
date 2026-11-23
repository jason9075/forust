"""End-to-end authoring contracts; run with tools/capped."""
from pathlib import Path
import tempfile
import unittest
import zipfile

from pxr import Gf, Usd, UsdGeom
import gen_tree


class TreeContracts(unittest.TestCase):
    def test_juvenile_fronds_grow_upward_at_every_azimuth(self):
        for azimuth in [0,45,90,135,180,225,270,315]:
            rotation=gen_tree.frond_rotation(azimuth,60)
            direction=Gf.Matrix4d().SetRotate(Gf.Quatd(rotation)).TransformDir(Gf.Vec3d(0,1,0))
            self.assertGreater(direction[2],.85)

    def test_repeatable_packaged_tree_preserves_instancing_and_native_bole(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            config = gen_tree.placeholder(root)
            first = gen_tree.generate('competitive', 1, 8129, root, config)
            second = gen_tree.generate('competitive', 1, 8129, root, config)
            self.assertEqual(first['sha256'], second['sha256'])
            with zipfile.ZipFile(root / 'taiwan_competitive_01.usdz') as archive:
                for member in archive.infolist():
                    self.assertNotIn('..', Path(member.filename).parts)
                    offset = member.header_offset+30+len(member.filename.encode())+len(member.extra)
                    self.assertEqual(offset%64, 0)
                    self.assertEqual(member.compress_type, zipfile.ZIP_STORED)
            self.assertTrue(12 <= first['height_m'] <= 22)
            self.assertTrue(.08 <= first['dbh_m'] <= .40)
            # T47: crowns start lower (reference trail photo: low-branching
            # subtropical broadleaf canopy); 0.38-0.42 of height is still a
            # closed-forest clear bole, and the upper bound is unchanged.
            self.assertTrue(.35 <= first['clear_bole_fraction'] <= .7)
            self.assertTrue(300000 <= first['expanded_triangles'] <= 1500000)
            stage = Usd.Stage.Open(str(root / 'taiwan_competitive_01.usdz'))
            self.assertEqual(UsdGeom.GetStageUpAxis(stage), 'Z')
            self.assertEqual(UsdGeom.GetStageMetersPerUnit(stage), 1)
            instancer = UsdGeom.PointInstancer.Get(stage, '/Tree/Leaves')
            self.assertGreaterEqual(len(instancer.GetProtoIndicesAttr().Get()), 1000)
            self.assertLessEqual(len(instancer.GetPrototypesRel().GetTargets()), 12)
            self.assertEqual(len(instancer.GetPositionsAttr().Get()), first['leaf_instances'])
            # The first actual scaffold starts above the clean bole, and the
            # trunk mesh is the only static mesh; leaf meshes stay prototypes.
            body = UsdGeom.Mesh.Get(stage, '/Tree/trunk_branch_mesh')
            self.assertTrue(body)
            self.assertEqual(min(p[2] for p in body.GetPointsAttr().Get()), 0)

    def test_regeneration_and_mature_variants_have_distinct_sizes(self):
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory); config=gen_tree.placeholder(root)
            reports=[gen_tree.generate('dominant',i,8228+i,root,config) for i in [1,2,3]]
            self.assertGreater(reports[-1]['dbh_m']/reports[0]['dbh_m'],1.6)
            self.assertGreater(reports[-1]['lean_m']/reports[0]['lean_m'],4)
            for report in reports:
                # T46 open dome: the crown reaches down to just above the clear bole.
                self.assertAlmostEqual(report['crown_depth_m'],report['height_m']-report['clear_bole_m'])
                self.assertGreater(report['crown_depth_m']/report['height_m'],.5)
                self.assertTrue(4.2 <= report['crown_radius_m'] <= 5.8)
            shade=gen_tree.generate('shade_tree',1,8629,root,config)
            sapling=gen_tree.generate('sapling',1,8729,root,config)
            self.assertEqual(shade['clear_bole_m'],1.0)
            self.assertTrue(3 <= shade['height_m'] <= 6)
            self.assertTrue(1 <= sapling['height_m'] <= 3)
            self.assertLess(sapling['expanded_triangles'],100000)


if __name__ == '__main__':
    unittest.main()
