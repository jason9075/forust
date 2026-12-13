"""Run with tools/capped -- python3 tools/test_fern_lod.py."""
import json
from pathlib import Path
import tempfile
import unittest
from types import SimpleNamespace
import numpy as np
from PIL import Image

import close_foliage
from compensate_lods import repair
from fern_lod import rachis, split_frond
from usd_extract import extract


class FernLodTests(unittest.TestCase):
    def test_feather_usd_atlas_and_face_budgets(self):
        source = Path(__file__).resolve().parents[1]/'assets/close/floor_feather_fern.usdz'
        if not source.is_file():
            self.skipTest('requires generated close foliage USD packages')
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)/'ir'
            extract(source, out)
            scene = json.loads((out/'scene.json').read_text())
            mesh, = [m for m in scene['meshes'] if m['prototype_id'] >= 0]
            tiers = mesh['projected_tiers'][1:]
            self.assertEqual([len(tier) for tier in tiers], [62, 48, 30])
            body = sum(m['triangles'] for m in scene['meshes'] if m['prototype_id'] < 0)
            with Image.open(out/scene['materials'][-1]['textures']['base_color']['file']) as atlas:
                alpha = np.asarray(atlas.getchannel('A'))
            for tier, budget in zip(tiers, scene['whole_lod_targets'][1:], strict=True):
                self.assertLessEqual(body + 2*len(tier)*len(scene['instances']), budget)
                for card in tier:
                    uv = np.asarray(card['uvs'])
                    x, y = np.rint(uv * alpha.shape[0]).astype(int).T
                    tile = alpha[len(alpha)-y.max():len(alpha)-y.min(), x.min():x.max()]
                    self.assertGreaterEqual(tile.max(), 128)

    def test_coverage_grows_pinnae_without_separating_ribbons(self):
        quad = np.array([[0,0,0,0,0], [1,0,0,1,0], [1,1,0,1,1],
                         [0,0,0,0,0], [1,1,0,1,1], [0,1,0,0,1]], dtype=np.float32)
        strip = quad.copy()
        strip[:,3:] = strip[:,3:]*.05 + [.94,.01]
        vertices = np.vstack((strip, quad))
        asset = SimpleNamespace(
            fern_ribbons=True, paired_cards=False, max_leaf_edge=1.,
            header=SimpleNamespace(bounds_min=[-10]*3, bounds_max=[10]*3),
            materials=[(0,)*13+(4,)],
            geometry=lambda _: (vertices, np.arange(12), np.zeros(12, dtype=int)),
        )
        result = repair(asset, [0, 1], np.full(3, 2.))
        np.testing.assert_array_equal(result[1][:6], strip[:,:3])
        np.testing.assert_allclose(result[1][6], [-.5,-.5,0])
        np.testing.assert_array_equal(result[1][6], result[1][9])
        self.assertLess(np.linalg.norm(result[0][0]-result[0][2]), 1.00001)

    def test_all_pinnae_and_ribbon_edges(self):
        for style, pairs in [('narrow', 12), ('triangular', 11), ('feather', 14)]:
            with self.subTest(style=style):
                frond = close_foliage.frond(.8, pairs=pairs, style=style)
                faces = np.asarray(frond.indices).reshape(-1, 3)
                centers, radius, pinnae = split_frond(np.asarray(frond.points), faces)
                self.assertEqual(pinnae.shape, (2*pairs, 46, 3))
                self.assertAlmostEqual(radius, .8*.003)
                self.assertGreater(centers[:, 2].max()-centers[-1, 2], .2)
                for segments in (6, 10, 17):
                    cards = list(rachis(centers, radius, segments, True))
                    self.assertEqual(len(cards), 2*segments)
                    for strip in (cards[:segments], cards[segments:]):
                        for a, b in zip(strip, strip[1:]):
                            self.assertEqual(a['points'][2:][::-1], b['points'][:2])
                with self.assertRaises(ValueError):
                    split_frond(np.asarray(frond.points), faces[:-1])


if __name__ == '__main__':
    unittest.main()
