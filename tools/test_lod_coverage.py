"""Geometry compensation regression checks; execute through tools/capped."""
import unittest
from types import SimpleNamespace
import numpy as np
from compensate_lods import repair, write_geometry
from preview_lods import GEOMETRY_LOD, GEOMETRY_VERTEX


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

    def test_write_geometry_preserves_bark_shading_frame(self):
        # Same triangle and UVs, one copy in each material. Its flat frame is
        # +Z/+X, deliberately different from the smooth authored bark frame.
        vertices = np.tile(np.array([[0,0,0,0,0], [1,0,0,1,0], [0,1,0,0,1]],
                                    dtype=np.float32), (2,1))
        count = len(vertices)
        blob = bytearray(GEOMETRY_LOD.size + count * GEOMETRY_VERTEX.itemsize)
        raw = np.frombuffer(blob, dtype=GEOMETRY_VERTEX, offset=GEOMETRY_LOD.size)
        authored = [[12000,8000,-1000,7000], [0,21000,-21000,0], [30000,0,0,24000]]
        raw['oct'][:] = authored * 2
        raw['wind'][:,0] = 128
        record = [0,0,0,count,0,count] + [0.] * 16
        asset = SimpleNamespace(
            blob=blob, geometry_lods=[record], footer=[0]*6 + [GEOMETRY_LOD.size],
            materials=[(0,)*13 + (4,), (0,)*13 + (8,)],
            header=SimpleNamespace(bounds_min=[0]*3, bounds_max=[1]*3, trunk_origin=[0]*3),
            geometry=lambda _: (vertices, np.arange(count), np.repeat([0,1],3)),
        )
        write_geometry(asset, 0, vertices[:,:3], [1,1,1])
        np.testing.assert_array_equal(raw['oct'][3:], authored)
        np.testing.assert_array_equal(raw['wind'][3:,0] & 128, 128)
        np.testing.assert_array_equal(raw['oct'][:3], [[0,0,32767,0]] * 3)
        np.testing.assert_array_equal(raw['wind'][:3,0] & 128, 0)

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
