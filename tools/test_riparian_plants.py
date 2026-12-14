"""Bank herb geometry and catalog checks. Run under tools/capped."""
import json
from pathlib import Path
import random
import tomllib
import unittest

import numpy as np

import riparian_plants as plants


class BankPlants(unittest.TestCase):
    def test_shapes_and_manifest(self):
        assets = Path(__file__).resolve().parents[1] / 'assets'
        entries = {e['id']: e for e in tomllib.loads((assets/'forest.toml').read_text())['assets']}
        counts = {e['id']: e['expanded_triangles']
                  for e in json.loads((assets/'riparian/sources.json').read_text())}
        for family in plants.FAMILIES:
            ids = [family, family+'_02', family+'_03']
            self.assertAlmostEqual(sum(entries[name]['density_per_m2'] for name in ids), .18)
            reed = family == 'riparian_reed'
            heights, spans = [], []
            for i, name in enumerate(ids):
                with self.subTest(name=name):
                    entry = entries[name]
                    self.assertTrue(entry['riparian'])
                    self.assertEqual(entry['layer'], 'understory')
                    self.assertEqual(entry['kind'], 'grass' if reed else 'fern')
                    self.assertEqual(Path(entry['source']).stem, name)
                    for key in ('elevation', 'elevation_fade_m', 'moisture_preference'):
                        self.assertEqual(entry[key], entries[family][key])
                    self.assertEqual(plants.VARIANTS[name], (family, i))
                    builder = plants.reed if reed else plants.sword_fern
                    leaves, stems, plume = builder(i, random.Random(1700+sum(map(ord, name))))
                    self.assertEqual(bool(plume and plume.indices), reed and i != 1)
                    parts = [g for g in (leaves, stems, plume) if g and g.indices]
                    faces = sum(len(g.indices)//3 for g in parts)
                    self.assertEqual(faces, entry['catalog_faces'])
                    self.assertEqual(faces, counts[name])
                    self.assertLessEqual(faces, 20000)
                    for g in parts:
                        self.assertEqual(len(g.uvs), len(g.points))
                        a, b, c = np.asarray(g.points)[np.reshape(g.indices, (-1, 3)).T]
                        area = np.linalg.norm(np.cross(b-a, c-a), axis=1)
                        self.assertTrue(np.all(area > 1e-12))
                    # No blade should cross into another colour in the atlas.
                    bands = np.floor(4*np.asarray(leaves.uvs)[:, 0])
                    self.assertTrue((np.ptp(bands[np.reshape(leaves.indices, (-1, 3))], axis=1) == 0).all())
                    self.assertLess(np.min(stems.points, axis=0)[2], 0)
                    heights.append(max(np.max(g.points, axis=0)[2] for g in parts))
                    spans.append(np.ptp(leaves.points, axis=0)[:2].max())
            if reed:
                self.assertGreater(heights[0], heights[2]+.3)
                self.assertGreater(heights[2], heights[1]+.3)
            else:
                self.assertLess(heights[2], min(heights[:2]))
                self.assertLess(spans[1], spans[0])
                self.assertLess(spans[0], spans[2])
