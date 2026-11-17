#!/usr/bin/env python3
"""Compare water.coverage_debug captures against a frozen reference.

Use identical scene, stones, camera, frame count, fixed exposure, --no-wind,
--no-taa and --no-air. Reference uses T34-D water shading with the same opaque
geometry, so exposed stones remain occluders on both sides. This measures the
water pass, not blue albedo (transparent water can legitimately be colourless).
"""
import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image


def coverage(path):
    rgb = np.asarray(Image.open(path).convert('RGB'), dtype=np.int16)
    return (rgb[:, :, 0] > rgb[:, :, 1] + 32) & (rgb[:, :, 2] > rgb[:, :, 1] + 32)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('reference', type=Path)
    parser.add_argument('candidate', type=Path)
    parser.add_argument('--out', type=Path)
    args = parser.parse_args()
    ref, candidate = coverage(args.reference), coverage(args.candidate)
    assert ref.shape == candidate.shape, 'different capture sizes'
    assert ref.any(), 'empty reference; coverage_debug capture required'
    result = dict(reference_pixels=int(ref.sum()), candidate_pixels=int(candidate.sum()),
                  reference_fraction=float(ref.mean()), candidate_fraction=float(candidate.mean()),
                  lost_reference_pixels=int((ref & ~candidate).sum()),
                  passed=bool(candidate.sum() >= ref.sum()))
    text = json.dumps(result, indent=2)
    print(text)
    if args.out:
        args.out.write_text(text + '\n')
    assert result['passed'], 'water coverage below T34-D reference'


if __name__ == '__main__':
    main()
