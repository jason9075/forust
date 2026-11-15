#!/usr/bin/env python3
"""Preview every manifest entry serially, then build labeled contact sheets.

Run with tools/capped. Per-asset LOD0/coarsest images and JSON reports remain
available at full size; sheets are navigation aids, not substitutes for review.
"""
import argparse
from pathlib import Path
import subprocess
import sys
import tomllib

from PIL import Image, ImageDraw


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--manifest', type=Path, required=True)
    parser.add_argument('--baked', type=Path, default=Path('baked'))
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--size', type=int, default=480)
    parser.add_argument('--sheets-only', action='store_true')
    parser.add_argument('--tree-review', action='store_true')
    args = parser.parse_args()
    entries = tomllib.loads(args.manifest.read_text())['assets']
    args.out.mkdir(parents=True, exist_ok=True)
    for entry in entries:
        target = args.out / (entry['id'] + '.jpg')
        if not args.sheets_only:
            subprocess.run([sys.executable, str(Path(__file__).with_name('preview_lods.py')),
                            str(args.baked / (entry['id'] + '.fasset')),
                            *(['--tree-review','--views','side','top','below'] if args.tree_review else ['--endpoints']),
                            '--size', str(args.size), '--out', str(target)], check=True)
    for start in range(0, len(entries), 8):
        page = Image.new('RGB', (1440, 4 * 390), (20, 31, 27))
        draw = ImageDraw.Draw(page)
        for index, entry in enumerate(entries[start:start + 8]):
            x, y = (index % 2) * 720, (index // 2) * 390
            with Image.open(args.out / (entry['id'] + '.jpg')) as source:
                source.thumbnail((720, 360))
                page.paste(source, (x, y + 30))
            draw.text((x + 8, y + 8), entry['id'], fill='white')
        page.save(args.out / f'contact-{start // 8 + 1:02}.jpg')


if __name__ == '__main__':
    main()
