"""Regression checks for twig-scale foliage. Run via tools/capped."""
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest

import numpy as np
from PIL import Image

from compensate_lods import repair
from shrub_lod import shoot_groups
from usd_extract import thicken_needle_sprays


class ShootTests(unittest.TestCase):
    def test_every_tier_covers_source_faces_once(self):
        for form, count, sizes in [('juniper', 660, [17, 9, 3, 1]),
                                   ('rhododendron', 260, [16, 10, 4, 2])]:
            faces = np.arange(count*3).reshape(count, 3)
            tiers = shoot_groups(faces, form)
            self.assertEqual([len(tier) for tier in tiers], sizes)
            for tier in tiers:
                np.testing.assert_array_equal(np.sort(np.vstack(tier).ravel()), faces.ravel())
            with self.assertRaises(ValueError):
                shoot_groups(faces[:-1], form)

    def test_bamboo_width_preserves_both_endpoints_and_area(self):
        base, u, v = np.array([[1., 1., 1.], [1., -1., 0.], [1., 1., 2.]])
        quad = np.array([base, base+u, base+u+v, base, base+u+v, base+v])
        asset = SimpleNamespace(
            paired_cards=True, preserve_twig_length=True,
            header=SimpleNamespace(bounds_min=[-10]*3, bounds_max=[10]*3),
            materials=[(0,)*13+(4,)],
            geometry=lambda _: (quad, np.arange(6), np.zeros(6, dtype=int)))
        grown = repair(asset, [0], np.full(3, 1.25))[0]
        for edge in [[0, 1], [4, 5]]:
            np.testing.assert_allclose(grown[edge].mean(0), quad[edge].mean(0))
        np.testing.assert_allclose(grown[1]-grown[0], u*1.25**2)
        np.testing.assert_array_equal(grown[[0, 2]], grown[[3, 4]])

    def test_needle_filter_stays_inside_card(self):
        pixels = np.zeros((16, 32, 4), dtype=np.uint8)
        pixels[:, :16] = [43, 74, 14, 110]
        pixels[7, 18, 3] = 255
        textures = {key: {'file': 'base.png'} for key in ['base_color', 'opacity']}
        scene = {'materials': [{'textures': textures}], 'meshes': [
            {'material': 0, 'leaf_cards': [{'uvs': [[.5625, 0], [.75, 0], [.75, 1], [.5625, 1]]}]}]}
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            (directory/'textures').mkdir()
            Image.fromarray(pixels).save(directory/'base.png')
            thicken_needle_sprays(scene, directory)
            self.assertEqual(textures['base_color'], textures['opacity'])
            with Image.open(directory/textures['opacity']['file']) as image:
                result = np.array(image)
        np.testing.assert_array_equal(result[:, :18], pixels[:, :18])
        self.assertEqual(result[7, 20, 3], 255)
        self.assertEqual(result[7, 21, 3], 0)


if __name__ == '__main__':
    unittest.main()
