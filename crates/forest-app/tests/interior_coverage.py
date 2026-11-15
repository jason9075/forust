#!/usr/bin/env python3
"""Regression screen for bare trail shoulders, using the real renderer debug mask.

DISPLAY=:1 tools/capped -- python3 crates/forest-app/tests/interior_coverage.py \
  --scene-cache out/t13c/scene.bin --out out/t14/coverage-final

Counts magenta ground within 30 m and >1.2 m from the trail centre. Occlusion
includes all vegetation, trunks, rocks and logs, not unique plant coverage.
The separate native-resolution default screenshots must still be reviewed for
species variety, depth and a clear view above the low trail margin. This test
uses fixed lighting/debug output, not performance acceptance. Pillow/numpy needed.
"""
import argparse
import json
import os
import subprocess
from pathlib import Path

import numpy as np
from PIL import Image

MIN_OCCLUSION = 0.80


def run(args):
    args.out.mkdir(parents=True, exist_ok=True)
    rows = {}
    for elevation in (300, 1900, 2900):
        counts = {}
        cases = [('bare', args.app, ['--no-veg']), ('after', args.app, [])]
        if args.baseline_app:
            cases.append(('before', args.baseline_app, []))
        for label, app, extra in cases:
            stem = args.out / f'{label}-{elevation}'
            command = ['tools/capped', '--', str(app.resolve()), '--headless',
                       '--camera', 'ground', '--base-elevation', str(elevation),
                       '--size', '960x540', '--frames', '48', '--scene-cache',
                       str(args.scene_cache or args.out / 'scene.bin'),
                       '--freeze-time', '--no-auto-exposure', '--no-gi', '--no-air',
                       '--out', str(stem.with_suffix('.png')),
                       '--timings', str(stem.with_suffix('.json')), *extra]
            with stem.with_suffix('.log').open('w') as log:
                subprocess.run(command, env=dict(os.environ, DISPLAY=':1',
                               FOREST_COVER_DEBUG='30'), stdout=log,
                               stderr=subprocess.STDOUT, check=True)
            image = np.asarray(Image.open(stem.with_suffix('.png')).convert('RGB'),
                               dtype=np.float32)
            r, g, b = image[:, :, 0], image[:, :, 1], image[:, :, 2]
            counts[label] = int(((r > 100) & (b > 100) & (r > g * 1.8)
                                 & (b > g * 1.8)).sum())
        assert counts['bare'] > 10000, 'debug ground missing or wrong preset'
        rows[elevation] = dict(counts, after_occlusion=1 - counts['after'] / counts['bare'])
        if 'before' in counts:
            rows[elevation]['before_occlusion'] = 1 - counts['before'] / counts['bare']
        print(elevation, rows[elevation], flush=True)
    report = {'min_occlusion': MIN_OCCLUSION, 'bands': rows}
    (args.out / 'report.json').write_text(json.dumps(report, indent=2) + '\n')
    assert all(r['after_occlusion'] >= MIN_OCCLUSION for r in rows.values()), \
        'bare trail shoulder regression; inspect native default screenshots too'


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--app', type=Path, default=Path('target/release/forest-app'))
    parser.add_argument('--baseline-app', type=Path)
    parser.add_argument('--scene-cache', type=Path)
    parser.add_argument('--out', type=Path, default=Path('out/interior-coverage'))
    run(parser.parse_args())
