#!/usr/bin/env python3
"""Geometry contracts for connected close-view foliage; run through capped."""
import unittest
import numpy as np
from PIL import Image
import close_foliage as cf


class CloseFoliageTests(unittest.TestCase):
    def test_fern_rachis_arches_up_then_droops(self):
        for style in ['once','narrow','triangular','feather']:
            g=cf.frond(.85,style=style,author_cards=True)
            # stem() emits 18 four-vertex rings for the actual rachis.
            centers=np.asarray(g.points[:72]).reshape(18,4,3).mean(axis=1)
            self.assertGreater(centers[:,2].max(),.85*.30)
            self.assertGreater(centers[:,2].max()-centers[-1,2],.85*.20)
            self.assertGreater(centers[1,2],centers[0,2])
            normals=np.asarray([g.normals[c[0]] for c in g.cards])
            self.assertGreater(float(np.std(normals[:,2])),.03)

    def test_native_leaf_has_transverse_fold_and_curved_lod_patches(self):
        g=cf.single(0,.12,.5,atlas='broad')
        pts=np.asarray(g.points[:9]).reshape(3,3,3)
        self.assertGreater(pts[1,1,2]-pts[1,0,2],.001)
        self.assertEqual(len(g.cards),4)
        # Whole LOD must retain the four bent patches, not flatten the blade.
        self.assertGreater(np.ptp(np.asarray([g.points[i] for c in g.cards for i in c])[:,2]),.006)

    def test_native_pbr_has_resolved_relief_and_waxy_roughness(self):
        for name in ['broad','micro','understory']:
            alpha=np.asarray(Image.open(cf.ROOT/(name+'-base.png')).getchannel('A'))>230
            normal=np.asarray(Image.open(cf.ROOT/(name+'-normal.png')),dtype=float)/127.5-1
            slopes=np.linalg.norm(normal[alpha,:2],axis=1)
            self.assertGreater(float(np.percentile(slopes,90)),.08)
            rough=np.asarray(Image.open(cf.ROOT/(name+'-roughness.png')))/255
            self.assertGreater(float(np.std(rough[alpha])),.025)
            self.assertLess(float(np.median(rough[alpha])),.55)
            trans=np.asarray(Image.open(cf.ROOT/(name+'-transmission.png')))/255
            self.assertGreater(float(np.ptp(trans[alpha])),.10)

    def test_money_plant_packages_are_low_creeping_herbs(self):
        import tempfile
        from pathlib import Path
        from pxr import Usd,UsdGeom
        import gen_t11_assets as generator
        old_out=generator.OUT
        try:
            with tempfile.TemporaryDirectory() as directory:
                generator.OUT=Path(directory)
                generator.plant('money_04')
                stage=Usd.Stage.Open(str(generator.OUT/'money_04.usdz'))
                bbox=UsdGeom.BBoxCache(Usd.TimeCode.Default(),['default','render']).ComputeWorldBound(stage.GetDefaultPrim()).ComputeAlignedRange()
                self.assertLess(float(bbox.GetMax()[2]),.30)
                self.assertLess(float(bbox.GetSize()[0]),.50)
        finally:generator.OUT=old_out

    def test_axis_aligned_twig_tubes_have_no_collapsed_triangles(self):
        import gen_tree as gt
        for axis in np.eye(3):
            g=gt.Geometry();g.tube([axis*t for t in [0,.25,.5]],[.002]*3,4)
            points=np.asarray(g.points);tri=points[np.asarray(g.indices).reshape(-1,3)]
            area=np.linalg.norm(np.cross(tri[:,1]-tri[:,0],tri[:,2]-tri[:,0]),axis=1)
            self.assertTrue(np.all(area>1e-10))

    def test_embedded_roots_are_attached_but_outside_roots_are_not(self):
        import gen_tree as gt
        from validate_close_foliage import inside_closed_mesh
        g=gt.Geometry();g.tube([[0,0,0],[0,.5,0]],[.04,.04],8)
        tri=np.asarray(g.points)[np.asarray(g.indices).reshape(-1,3)]
        self.assertTrue(inside_closed_mesh(np.array([0,.25,0]),tri))
        self.assertFalse(inside_closed_mesh(np.array([.1,.25,0]),tri))

    def test_leaf_width_excludes_atlas_gutters(self):
        length,aspect=.10,.62
        g=cf.single(1,length,aspect,atlas='broad')
        # Verify opaque blade width in metres, not just rectangle width.
        box,size=cf.unit_bounds('broad',1)
        with Image.open(cf.ROOT/'broad-base.png') as image:
            alpha=np.array(image.getchannel('A'))
        _,x=np.nonzero(alpha[box[1]:box[3],box[0]:box[2]]>=128)
        opaque_width=(x.max()-x.min())/(box[2]-box[0])*length*aspect
        self.assertAlmostEqual(opaque_width,length*aspect,delta=.003)
        uv=np.array(g.uvs[:6])
        self.assertAlmostEqual(float(np.ptp(uv[:,0])),(box[2]-box[0])/size)

    def test_all_twig_samples_are_opaque_in_their_actual_atlas(self):
        for atlas in ['broad','needles','scale_fern','understory','micro']:
            with Image.open(cf.ROOT/(atlas+'-base.png')) as image:pixels=np.array(image)
            for cell in range(4):
                u,v=cf.opaque_uv(atlas,cell)
                self.assertGreaterEqual(int(pixels[int((1-v)*len(pixels)),int(u*len(pixels)),3]),245)

    def test_conifer_needles_use_individual_native_leaf_tiles(self):
        for cell in [1,3]:
            g=cf.needle_cluster(cell)
            self.assertEqual(len(g.cards),288)
            for card in g.cards:
                uv=np.array([g.uvs[i] for i in card])
                self.assertGreater(float(np.ptp(uv[:,1]))*1254,256)
                points=np.array([g.points[i] for i in card])
                self.assertLess(float(np.linalg.norm(points[2]-points[0])),.04)

    def test_red_cypress_uv_stem_is_rooted_at_the_top_of_its_source(self):
        g=cf.single(0,.13,atlas='scale_fern',simple=True)
        # The generated drooping spray has the woody stem at the scan's top.
        box,size=cf.unit_bounds('scale_fern',0)
        self.assertAlmostEqual(g.uvs[0][1],1-box[1]/size)

    def test_taiwania_stalks_meet_their_forks_at_opaque_texels(self):
        from unittest.mock import patch
        with patch.object(cf, 'stem', wraps=cf.stem) as stems:
            spray = cf.taiwania_spray()
        self.assertEqual(len(spray.cards), 56)
        with Image.open(cf.ROOT/'taiwania_leaf-base.png') as image:
            alpha = np.asarray(image.getchannel('A'))
        # Project the actual stem attachment onto each card's bottom edge.
        for call, cards in zip(stems.call_args_list[1:], np.array_split(spray.cards, 8), strict=True):
            base, mid, tip = call.args[1]
            roots = np.vstack([np.linspace(base, mid, 4), np.linspace(mid, tip, 4)[1:]])
            for p, (i, j, _, _) in zip(roots, cards):
                a, b = np.asarray(spray.points)[[i, j]]
                t = np.dot(p-a, b-a)/np.dot(b-a, b-a)
                np.testing.assert_allclose(a+t*(b-a), p, atol=1e-8)
                uv = np.asarray(spray.uvs)[[i, j]]
                u, v = (1-t)*uv[0]+t*uv[1]
                self.assertGreaterEqual(alpha[round((1-v)*len(alpha))-1, int(u*len(alpha))], 128)

    def test_macro_needle_units_keep_eight_resolved_needles_and_connected_cost(self):
        import json
        quality=json.loads((cf.ROOT/'quality.json').read_text())
        for atlas in ['hemlock_twig','fir_twig','spruce_twig','juniper_twig']:
            measured=quality['individual_needles'][atlas]
            self.assertEqual(measured['count'],8)
            self.assertGreaterEqual(min(measured['conservative_long_edges_texels']),256)
            g=cf.needle_cluster(0,atlas=atlas)
            # Count lateral combs and terminal buds. Every plane uses the full scan.
            pairs = {'fir_twig': 12*5+4, 'spruce_twig': 10*5+5, 'hemlock_twig': 11*5}.get(atlas, 16*8)
            self.assertEqual(len(g.cards),2*pairs)
            box, size = cf.unit_bounds(atlas, 0)
            extent = (np.array(box[2:])-box[:2])/size
            uv = np.asarray(g.uvs)[g.cards]
            np.testing.assert_allclose(np.ptp(uv, axis=1), np.tile(extent, (2*pairs, 1)))
            self.assertLess(len(g.indices)//3,750)


if __name__=='__main__':unittest.main()
