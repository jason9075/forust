"""Geometry compensation regression checks; execute through tools/capped."""
import unittest
from types import SimpleNamespace
import numpy as np
from compensate_lods import repair


class CoverageTests(unittest.TestCase):
    def test_legacy_growth_caps_leaf_triangle_span_without_moving_center(self):
        vertices=np.array([[0,0,0,0,0],[1,0,0,1,0],[0,1,0,0,1]],dtype=np.float32)
        asset=SimpleNamespace(max_leaf_edge=.8,header=SimpleNamespace(bounds_min=[-10]*3,bounds_max=[10]*3),
            materials=[tuple([0]*13+[4])],geometry=lambda _: (vertices,np.arange(3,dtype=np.uint32),np.zeros(3,dtype=np.uint32)))
        grown=repair(asset,[0],np.array([20,20,20]))[0]
        self.assertLessEqual(float(np.linalg.norm(grown[[1,2,0]]-grown,axis=1).max()),.80001)
        np.testing.assert_allclose(grown.mean(axis=0),vertices[:,:3].mean(axis=0),atol=1e-6)

    def test_paired_card_growth_preserves_shared_diagonal(self):
        vertices=np.array([[0,0,0,0,0],[1,0,0,1,0],[1,1,0,1,1],
                           [0,0,0,0,0],[1,1,0,1,1],[0,1,0,0,1]],dtype=np.float32)
        asset=SimpleNamespace(paired_cards=True,header=SimpleNamespace(bounds_min=[-10]*3,bounds_max=[10]*3),
            materials=[tuple([0]*13+[4])],geometry=lambda _: (vertices,np.arange(6,dtype=np.uint32),np.zeros(6,dtype=np.uint32)))
        grown=repair(asset,[0],np.array([2,2,2]))[0]
        np.testing.assert_array_equal(grown[0],grown[3])
        np.testing.assert_array_equal(grown[2],grown[4])
        np.testing.assert_allclose(grown[[0,1,2,5]].mean(axis=0),[.5,.5,0])

    def test_growth_preserves_uv_and_centers_and_does_not_grow_bark(self):
        vertices=np.array([[0,0,0,0,0],[1,0,0,1,0],[0,1,0,0,1],
                           [2,0,0,0,0],[3,0,0,1,0],[2,1,0,0,1]],dtype=np.float32)
        original=vertices.copy()
        asset=SimpleNamespace(header=SimpleNamespace(bounds_min=[-10]*3,bounds_max=[10]*3),
            materials=[tuple([0]*13+[4]),tuple([0]*13+[8])],
            geometry=lambda _: (vertices,np.arange(6,dtype=np.uint32),np.array([0,0,0,1,1,1])))
        grown=repair(asset,[0],np.array([2,2,2]))[0]
        np.testing.assert_allclose(grown[:3].mean(axis=0),vertices[:3,:3].mean(axis=0),atol=1e-6)
        np.testing.assert_array_equal(grown[3:],vertices[3:,:3])
        np.testing.assert_array_equal(vertices,original)
        old_area=np.linalg.norm(np.cross(vertices[1,:3]-vertices[0,:3],vertices[2,:3]-vertices[0,:3]))
        new_area=np.linalg.norm(np.cross(grown[1]-grown[0],grown[2]-grown[0]))
        self.assertAlmostEqual(float(new_area/old_area),4)


if __name__=='__main__': unittest.main()
