#!/usr/bin/env python3
"""Measure native size and whole-LOD leaf triangle spans without USD expansion.

Triangles are a conservative lower bound for connected card size. A passing
triangle limit alone does not prove that a connected textured card is small.
Run through tools/capped; exits 1 if a 6k–20k LOD exceeds --limit.
"""
import argparse
import json
import math
from pathlib import Path

import numpy as np
from preview_lods import AssetPreview


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('asset', type=Path)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--limit', type=float, default=0.6)
    args = parser.parse_args()
    if not math.isfinite(args.limit) or args.limit <= 0:
        parser.error('--limit must be finite and positive')
    asset = AssetPreview(args.asset, args.out.parent, 64)
    report = {'asset': args.asset.stem,
              'native_height_m': float(asset.header.bounds_max[2] - asset.header.bounds_min[2]),
              'limit_m': args.limit, 'levels': []}
    try:
        for level in range(asset.whole_count):
            vertices, indices, materials = asset.geometry(level)
            triangles = indices.reshape(-1, 3)
            leaf = np.array([bool(asset.materials[int(m)][13] & 5)
                             for m in materials[triangles[:, 0]]])
            points = vertices[:, :3][triangles]
            edges = np.linalg.norm(points[:, [1, 2, 0]] - points, axis=2).max(axis=1)[leaf]
            report['levels'].append({'level': level, 'triangles': len(triangles),
                                     'max_leaf_edge_m': float(edges.max()) if len(edges) else 0.0,
                                     'oversized_leaf_triangles': int((edges > args.limit).sum())})
    finally:
        asset.close()
    intermediate = [item for item in report['levels'] if 5000 <= item['triangles'] <= 21000]
    report['accepted'] = bool(intermediate) and all(
        item['oversized_leaf_triangles'] == 0 for item in intermediate)
    args.out.write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps(report, indent=2))
    raise SystemExit(0 if report['accepted'] else 1)


if __name__ == '__main__':
    main()
