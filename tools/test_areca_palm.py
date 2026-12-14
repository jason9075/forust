"""Geometry checks for the three lowland palms. Run through tools/capped."""
import random
import unittest

import numpy as np

import areca_palm
from gen_tree import Geometry


class PalmContracts(unittest.TestCase):
    def test_each_leaflet_starts_on_the_rachis(self):
        for i, (_, pairs, *_) in enumerate(areca_palm.FRONDS):
            with self.subTest(frond=i):
                g = areca_palm.frond(i, random.Random(42))
                cards = np.array(g.points)[g.cards]
                strip, blades = cards[:-2*pairs], cards[-2*pairs:]
                np.testing.assert_allclose(strip[:-1, [3, 2]], strip[1:, :2])
                # The eight far strips span alternate rings. Recover every
                # centre from opposing points of the original six-sided tube.
                path = np.array(g.points[:17*7]).reshape(17, 7, 3)[:, [0, 3]].mean(axis=1)
                a, delta = path[:-1], np.diff(path, axis=0)
                for root in blades[:, :2].mean(axis=1):
                    t = np.sum((root-a)*delta, axis=1)/np.sum(delta**2, axis=1)
                    nearest = a + np.clip(t, 0, 1)[:, None]*delta
                    self.assertLess(np.linalg.norm(nearest-root, axis=1).min(), 1e-6)
                np.testing.assert_allclose(np.linalg.norm(g.normals, axis=1), 1., atol=1e-6)

    def test_attached_crowns_and_distinct_habits(self):
        for variant, count, bunches in [(1, 11, 2), (2, 9, 0), (3, 12, 1)]:
            with self.subTest(variant=variant):
                body, shaft = Geometry(), Geometry()
                protos, placements = areca_palm.build(variant, random.Random(36), body, shaft)
                self.assertEqual(len(placements), count+bunches)
                self.assertEqual({i for *_, i in placements}, set(range(len(protos))))
                centres = np.array([p for p, *_ in placements[:count]])
                self.assertTrue(np.all(np.diff(centres[:, 2]) < 0))
                self.assertLess(np.ptp(centres[:, :2], axis=0).max(), 1e-6)
                self.assertGreater(centres[-1, 2], np.max(body.points, axis=0)[2])
                self.assertLess(centres[0, 2], np.max(shaft.points, axis=0)[2])
                self.assertEqual(np.linalg.norm(centres[0, :2]) > 1., variant == 3)
                self.assertEqual(centres[0, 2] < 7., variant == 2)
                for p, _, _, proto in placements[count:]:
                    self.assertLess(p[2], centres[-1, 2])
                    self.assertEqual(proto, len(areca_palm.FRONDS))
                    fruit = protos[proto]
                    cards = np.array(fruit.uvs)[fruit.cards]
                    self.assertEqual(np.count_nonzero(cards[:, :, 0].min(axis=1) > .5), 15)
                # Reserve 400 of the last 2000 triangles for the stem.
                self.assertLessEqual(sum(len(protos[i].cards)*2 for *_, i in placements), 1600)
