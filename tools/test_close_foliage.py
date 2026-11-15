#!/usr/bin/env python3
"""Geometry contracts for connected close-view foliage; run through capped."""
import unittest
import numpy as np
from PIL import Image
import close_foliage as cf


class CloseFoliageTests(unittest.TestCase):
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

    def test_macro_needle_units_keep_eight_resolved_needles_and_connected_cost(self):
        import json
        quality=json.loads((cf.ROOT/'quality.json').read_text())
        for atlas in ['hemlock_twig','fir_twig','spruce_twig','juniper_twig']:
            measured=quality['individual_needles'][atlas]
            self.assertEqual(measured['count'],8)
            self.assertGreaterEqual(min(measured['conservative_long_edges_texels']),256)
            g=cf.needle_cluster(0,atlas=atlas)
            self.assertEqual(len(g.cards),256)
            self.assertLess(len(g.indices)//3,750)


if __name__=='__main__':unittest.main()
