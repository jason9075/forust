"""Run with tools/capped. Check clumps without expanding instances."""
import math
import random
import unittest

import numpy as np

import arrow_bamboo
import gen_tree


class BambooTests(unittest.TestCase):
    def test_shoots_grow_from_nodes_and_fit_the_far_budget(self):
        for variant, habit in arrow_bamboo.HABITS.items():
            with self.subTest(variant=variant):
                body = gen_tree.Geometry()
                shoots = arrow_bamboo.clump(random.Random(variant), body, habit)
                self.assertEqual(len(shoots), habit.stems * habit.shoots)
                # The baker's rank must visit every shoot once.
                self.assertEqual(math.gcd(73, len(shoots)), 1)
                self.assertEqual(len(body.cards), 2 * habit.stems)
                self.assertLessEqual(2 * (len(body.cards) + len(shoots)), 512)
                # The six-sided culm rings repeat one vertex at the UV seam.
                rings = np.asarray(body.points).reshape(-1, 7, 3)
                centers = rings[:, :6].mean(axis=1)
                for point, rotation, scale in shoots:
                    self.assertLess(np.linalg.norm(centers-point, axis=1).min(), 1e-7)
                    self.assertGreater(scale, 0)
                    self.assertAlmostEqual(rotation.GetLength(), 1., delta=.002)
                for lower, upper in zip(body.cards[::2], body.cards[1::2]):
                    self.assertEqual(lower[2:], upper[1::-1])

    def test_branchlets_leave_the_projection_half_of_the_atlas_free(self):
        for variant, habit in arrow_bamboo.HABITS.items():
            twig = arrow_bamboo.branchlet(random.Random(variant), habit)
            uv = np.asarray(twig.uvs)
            self.assertTrue((uv[:, 0] > .51).all())
            self.assertLess(uv[:, 1].min(), .5)
            self.assertGreater(uv[:, 1].max(), .5)
            np.testing.assert_allclose(np.linalg.norm(twig.normals, axis=1), 1.)


if __name__ == '__main__':
    unittest.main()
