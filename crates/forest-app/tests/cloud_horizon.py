#!/usr/bin/env python3
"""Reject the horizontal cloud wall in the fixed cloudy aerial fixture.

Render 80+ frames with --camera aerial --weather cloudy, at 1280x720 or
2560x1440, using the T17 water-scene cache. The original shader scores 46.5.
This gate is specific to that camera, not a general cloud quality metric.
"""
import argparse

import numpy as np
from PIL import Image


def check(path):
    rgb = np.asarray(
        Image.open(path).convert("RGB").resize((640, 360)), dtype=np.float32
    )
    # A horizontal wall changes most columns together; separate lobes average out.
    delta = (rgb[4:] - rgb[:-4]).mean(axis=1)
    score = np.linalg.norm(delta, axis=1)
    sky = score[:140]  # Fixed fixture's sky and horizon, before the foreground.
    peak = float(sky.max())
    row = int(sky.argmax()) + 2
    print(f"{path}: coherent sky edge {peak:.3f} RGB8 over 4 rows at y={row}; limit 25")
    assert peak < 25.0, "straight cloud-base edge across the sky"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image")
    check(parser.parse_args().image)
