"""End-to-end authoring contracts; run with tools/capped."""
from pathlib import Path
import random
import tempfile
import unittest
from unittest.mock import patch
import zipfile

from pxr import Gf, Usd, UsdGeom
import close_foliage
import gen_tree
import lowland_trees
import spray_cards
import tree_forms
import numpy as np


class Scaffold(gen_tree.Geometry):
    def __init__(self):
        super().__init__()
        self.segments = []

    def tube(self, path, *args, **kwargs):
        self.segments.extend(zip(path[:-1], path[1:]))
        super().tube(path, *args, **kwargs)


class TreeContracts(unittest.TestCase):
    def assert_attached(self, body, points):
        # An ellipsoid of detached sprays can pass silhouette checks. Check
        # the distance to the actual finite branch segments, in metres.
        a, b = np.asarray(body.segments).transpose(1, 0, 2)
        d = b-a
        length2 = (d*d).sum(axis=1)
        for p in points:
            t = np.clip(((p-a)*d).sum(axis=1)/length2, 0, 1)
            self.assertLess(np.linalg.norm(p-a-d*t[:, None], axis=1).min(), 1e-6)

    def test_sprays_follow_branches_through_the_live_crown(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            config = close_foliage.config(root)
            for family, seed, budget in [('shade_tree', 8628, 295000), ('suppressed', 8528, 94000),
                                         ('sapling', 8728, 64000), ('competitive', 8128, 960000),
                                         ('dominant', 8228, 1340000), ('subcanopy', 8328, 900000)]:
                for variant in (1, 2, 3):
                    with self.subTest(family=family, variant=variant):
                        # Record the actual trunk mesh, excluding the
                        # separate tubes inside the leaf prototypes.
                        bodies = {}

                        class RecordedGeometry(Scaffold):
                            def mesh(self, stage, path, material):
                                bodies[path] = self
                                return super().mesh(stage, path, material)

                        with patch.object(gen_tree, 'Geometry', RecordedGeometry):
                            report = gen_tree.generate(family, variant, seed+variant, root, config)
                        stage = Usd.Stage.Open(str(root/(report['id']+'.usdz')))
                        leaves = UsdGeom.PointInstancer.Get(stage, '/Tree/Leaves')
                        points = np.asarray(leaves.GetPositionsAttr().Get())
                        self.assert_attached(bodies['/Tree/trunk_branch_mesh'], points)
                        # Epiphytes grow below the host's first live branch.
                        if report['epiphytic_fronds']:
                            points = points[np.asarray(leaves.GetProtoIndicesAttr().Get()) < 2]
                        height, clear = report['height_m'], report['clear_bole_m']
                        self.assertGreater(points[:, 2].max(), .91*height)
                        self.assertGreater(np.ptp(points[:, 2]), .70*(height-clear))
                        self.assertTrue(np.all(points[:, 2] > clear-.2))
                        self.assertLess(report['expanded_triangles'], budget)
                        # The baker needs a step below 20% so the last
                        # two prototype levels can both use spray cards.
                        self.assertLess(1800/report['unique_triangles'], .20)

    def test_lowland_crowns_have_attached_sprays_and_distinct_profiles(self):
        for family, seed, cell in [('banyan', 10740, 0), ('trema', 10813, 1)]:
            twig = close_foliage.forked_spray(close_foliage.tile(cell))
            profiles = []
            for variant in (1, 2, 3):
                with self.subTest(family=family, variant=variant):
                    body = Scaffold()
                    sprays = lowland_trees.build(family, variant, random.Random(seed+variant), body)
                    points = np.array([p for p, _, _ in sprays])
                    self.assert_attached(body, points)
                    triangles = (len(body.indices)+len(sprays)*len(twig.indices))//3
                    self.assertLessEqual(triangles, 1_440_000)
                    self.assertGreater(np.min(np.asarray(body.points)[:, 2]), -.04)
                    profiles.append(points[:, 2].max()/np.ptp(points[:, 0]))
                    # Only mature figs have prop roots away from the trunk.
                    props = [b for a, b in body.segments
                             if b[2] < .001 and a[2] > .1 and np.linalg.norm(b[:2]) > 1.]
                    self.assertEqual(bool(props), family == 'banyan')
            self.assertLess(profiles[1], profiles[0])
            self.assertLess(profiles[0], profiles[2])

    def test_tree_fern_has_attached_fronds_above_and_below_the_rosette(self):
        faces = len(close_foliage.tree_fern_frond().indices)//3
        for variant in (1, 2):
            body = Scaffold()
            stem = np.array([[0., 0., 0.], [.2, .1, 3.5]])
            fronds = list(tree_forms.tree_fern(variant, random.Random(8428+variant),
                                               body, gen_tree.Geometry(), stem, .23))
            self.assertEqual(len(fronds), 31)
            self.assert_attached(body, [p for p, _, _ in fronds])
            rises = [Gf.Matrix4d().SetRotate(Gf.Quatd(q)).TransformDir(Gf.Vec3d(0, 1, 0))[2]
                     for _, q, _ in fronds]
            self.assertGreater(max(rises), .5)
            self.assertLess(min(rises), -.4)
            self.assertLess(len(body.indices)//3 + faces*len(fronds), 72000)

    def test_tree_fern_lod_preserves_the_arch_without_duplicating_triangles(self):
        frond = close_foliage.tree_fern_frond()
        p, uv, n = (np.asarray(attr)[frond.indices] for attr in
                    (frond.points, frond.uvs, frond.normals))
        base, tip = spray_cards.frond_panels(p, uv, n)
        self.assertEqual(len(base[0])+len(tip[0]), len(p))
        np.testing.assert_allclose(base[3], tip[3])
        self.assertGreater(base[5][2], .4)
        self.assertLess(tip[5][2], -.4)
        for vertices, coords, normals, hinge, right, up, normal, _ in (base, tip):
            self.assertGreater(len(vertices), 0)
            self.assertEqual(len(vertices), len(coords))
            self.assertEqual(len(vertices), len(normals))
            self.assertLess(np.abs((vertices-hinge) @ normal).max(), .35)

    def test_red_cypress_fans_grow_on_wood_within_budget(self):
        body = Scaffold()
        faces = len(close_foliage.cypress_fan('red_cypress_leaf').indices)//3
        height, sprays, candidates = tree_forms.build(
            'red_cypress', random.Random(10230), body, 38., 8., 3.1, faces)
        self.assertEqual(len(sprays), candidates)
        self.assertLessEqual(len(body.indices)//3 + faces*len(sprays), 1_300_000)
        points = np.array([p for p, _, _ in sprays])
        self.assertGreater(points[:, 2].max(), .94*height)
        self.assertGreater(np.ptp(points[:, 2]), .42*height)
        self.assert_attached(body, points)
        trunk = np.asarray(body.points)
        chest = trunk[trunk[:, 2] == 1.3, :2]
        np.testing.assert_allclose(np.ptp(chest, axis=0), 3.1, rtol=.05)
        self.assertAlmostEqual(trunk[:, 2].min(), 0.)

    def test_hemlock_has_a_continuous_leader_and_deep_crown(self):
        body = Scaffold()
        faces = len(close_foliage.hemlock_spray(.52).indices)//3
        height, sprays, count = tree_forms.build(
            'hemlock', random.Random(10011), body, 24., 8.4, .85, faces)
        self.assertEqual(len(sprays), count)
        self.assertLessEqual(len(body.indices)//3 + faces*count, 1_300_000)
        points = np.array([p for p, _, _ in sprays])
        self.assert_attached(body, points)
        self.assertAlmostEqual(points[:, 2].max(), height)
        self.assertGreater(np.ptp(points[:, 2]), height*.60)
        self.assertGreater(np.ptp(points[:, 0]), height*.48)
        self.assertGreater(np.sum(points[:, 2] > .85*height), 200)

    def test_groves_have_attached_fans_and_different_culm_profiles(self):
        import arrow_bamboo
        import bamboo_grove
        profiles = {}
        for variant, habit in bamboo_grove.GROVES.items():
            name = 'taiwan_bamboo_grove_'+variant
            rng = random.Random(sum(ord(c)*(i+1) for i,c in enumerate(name)))
            body = Scaffold()
            twig = arrow_bamboo.branchlet(rng, habit)
            sprays = bamboo_grove.build(rng, body, habit)
            points = np.array([p for p, _, _ in sprays])
            self.assert_attached(body, points)
            self.assertLessEqual((len(body.indices)+len(twig.indices)*len(sprays))//3, 550000)
            self.assertEqual(sum(a[2] == 0 for a, _ in body.segments), habit.stems)
            self.assertLess(np.min(points[:, 2]), .5*habit.height)
            self.assertGreater(len(sprays), 1800)
            profiles[variant] = points[:, 2].max(), np.ptp(points[:, :2], axis=0).mean()
        self.assertGreater(profiles['a'][0], profiles['c'][0])
        self.assertLess(profiles['a'][1], profiles['c'][1])

    def test_fir_variants_keep_complete_fans_and_distinct_profiles(self):
        self.check_conifer('fir', 10156, 24., 3.9, .65)

    def test_spruce_keeps_leader_and_lateral_tips_within_budget(self):
        self.check_conifer('spruce', 10083, 32., 4.4, .75)

    def test_taiwania_has_flared_roots_and_complete_distinct_crowns(self):
        from gen_zone_trees import TAIWANIA_SIZES
        faces = len(close_foliage.taiwania_spray().indices)//3
        profiles = []
        for variant, (h, dbh, radius) in enumerate(TAIWANIA_SIZES, 1):
            body = Scaffold()
            # The fluted stem has its own mesh builder, separate from tube().
            with patch.object(tree_forms, 'fluted_bole', wraps=tree_forms.fluted_bole) as stem:
                height, sprays, count = tree_forms.build(
                    'taiwania', random.Random(10375+variant), body, h, radius, dbh,
                    faces, variant=variant)
            path = stem.call_args.args[1]
            body.segments.extend(zip(path[:-1], path[1:]))
            self.assertEqual(len(sprays), count)
            self.assertLessEqual(len(body.indices)//3 + count*faces, 1_300_000)
            points = np.asarray([p for p, _, _ in sprays])
            self.assert_attached(body, points)
            wood = np.asarray(body.points)
            self.assertGreater(np.ptp(wood[wood[:, 2] == 0, 0]), 1.6*dbh)
            np.testing.assert_allclose(np.ptp(wood[wood[:, 2] == 1.3, :2], axis=0), dbh, rtol=.08)
            self.assertGreaterEqual(points[:, 2].max(), height)
            profiles.append((np.ptp(points[:, 2])/height, np.linalg.norm(points[:, :2].mean(axis=0))))
        mature, spire, veteran = profiles
        self.assertGreater(spire[0], mature[0]+.1)
        self.assertGreater(mature[0], veteran[0])
        self.assertGreater(veteran[1], max(mature[1], spire[1])+1.)

    def check_conifer(self, family, seed, h, r, dbh):
        faces = len(close_foliage.needle_cluster(0, atlas=family+'_twig').indices)//3
        profiles = []
        for variant in (1, 2, 3):
            body = Scaffold()
            height, sprays, candidates = tree_forms.build(
                family, random.Random(seed+variant), body, h, r, dbh, faces, variant=variant)
            self.assertEqual(len(sprays), candidates)
            self.assertLessEqual(len(body.indices)//3 + faces*len(sprays), 1_300_000)
            points = np.array([p for p, _, _ in sprays])
            self.assert_attached(body, points)
            z = points[:, 2]
            self.assertAlmostEqual(z.max(), height)
            if family == 'spruce':
                self.assertGreaterEqual(np.sum(z > height-1.1), 9)
                # The sheltered spire has a longer clear bole.
                if variant == 2:
                    self.assertTrue(.20 < z.min()/height < .25)
                else:
                    self.assertLess(z.min(), height*.20)
            lower = points[z < height*.40, :2]
            upper = points[z > height*.85, :2]
            width = np.ptp(lower, axis=0).mean()
            self.assertGreater(width, 2*np.ptp(upper, axis=0).mean())
            profiles.append((height, width, np.linalg.norm(upper.mean(axis=0))))
        full, spire, ridge = profiles
        self.assertGreater(spire[0], full[0])
        self.assertLess(spire[1], full[1])
        self.assertLess(ridge[0], full[0])
        self.assertGreater(ridge[2], max(full[2], spire[2])+.5)

    def test_needle_fringe_preserves_the_close_cutout(self):
        from PIL import Image
        for family in ('fir', 'spruce', 'hemlock'):
            with Image.open(close_foliage.ROOT/(family+'_twig-base.png')) as source:
                rgba = np.array(source.convert('RGBA').resize((1024, 1024), Image.LANCZOS))
            original = rgba.copy()
            spray_cards.pad_needles(rgba, spruce=family == 'spruce')
            visible = original[..., 3] >= 128
            np.testing.assert_array_equal(rgba[..., 3] >= 128, visible)
            np.testing.assert_array_equal(rgba[visible], original[visible])
            self.assertGreater(rgba[..., 3].mean(), original[..., 3].mean())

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
