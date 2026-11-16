#!/usr/bin/env python3
"""T24 fixed accepted-scene river/mid occlusion and sunlit-crown acceptance.

Use unchanged T22 canopy-color measurement/ROIs, default clear 1440p captures.
Example: canopy_occlusion.py out/t24/before out/t24/final --out out/t24/color.json
"""
import argparse
import json
from pathlib import Path
import runpy

ROOT = Path(__file__).resolve().parents[3]
measure = runpy.run_path(str(ROOT / 'tools/canopy-color.py'))['measure']
ROIS = {'river': (.02, .05, .50, .95), 'mid': (.35, .60, .92, .94)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('before', type=Path, help='capture filename prefix')
    parser.add_argument('after', type=Path, help='capture filename prefix')
    parser.add_argument('--out', type=Path)
    args = parser.parse_args()
    reports = {}
    failures = []
    for camera, roi in ROIS.items():
        before, _ = measure(Path(f'{args.before}-{camera}.png'), roi)
        after, _ = measure(Path(f'{args.after}-{camera}.png'), roi)
        dark = after['dark_tercile']['linear_luminance_mean']
        bright_ratio = (after['bright_tercile']['linear_luminance_mean'] /
                        before['bright_tercile']['linear_luminance_mean'])
        print(f'{camera}: dark Y {dark:.6f} <= 0.085; bright ratio {bright_ratio:.5f} in [0.95,1.05]; '
              f'coverage {before["canopy_fraction"]:.4f} -> {after["canopy_fraction"]:.4f}')
        reports[camera] = {'before': before, 'after': after, 'bright_ratio': bright_ratio}
        if dark > .085:
            failures.append(f'{camera}: crown gaps too bright')
        if not .95 <= bright_ratio <= 1.05:
            failures.append(f'{camera}: sunlit crown brightness changed by more than 5%')
    if args.out:
        args.out.write_text(json.dumps(reports, indent=2) + '\n')
    assert not failures, '; '.join(failures)


if __name__ == '__main__':
    main()
