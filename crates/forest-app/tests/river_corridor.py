#!/usr/bin/env python3
"""Check the T18 diagnostic Terrain/Water fixture for the missing crown clearance.

Usage: tools/capped -- python3 crates/forest-app/tests/river_corridor.py scene.bin
T17's 4096 fixture has 1355497 violations. Uses mmap, not bulk asset loading.
"""
import struct
import sys
from pathlib import Path

import numpy as np


def check(scene):
    with open(scene, "rb") as file:
        assert file.read(8) == b"T9REPLAY"
        size, cell = struct.unpack("<If", file.read(8))
    count = size * size
    depth = np.memmap(Path(scene).with_suffix(".water"), dtype="<f4",
                      offset=8 + 4 * count, shape=(size, size))
    wet = depth > 0
    mask = np.memmap(scene, dtype="u1", offset=24 + 4 * count,
                     shape=(size, size, 4))[:, :, 0]
    violations = 0
    radius = int(10 / cell)
    for dy in range(-radius, radius + 1):
        for dx in range(-radius, radius + 1):
            if dx * dx + dy * dy > (10 / cell) ** 2:
                continue
            a = wet[max(0, dy):min(size, size + dy), max(0, dx):min(size, size + dx)]
            b = mask[max(0, -dy):min(size, size - dy), max(0, -dx):min(size, size - dx)]
            violations += int(np.count_nonzero(a & (b > 0)))
    print(f"tree roots within 10 m of water: {violations} violations")
    assert violations == 0, "mature crowns close the stream's sky opening"


if __name__ == "__main__":
    check(sys.argv[1])
