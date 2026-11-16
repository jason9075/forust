#!/usr/bin/env python3
"""Fixed T18 cloudy-aerial cliff interior must retain resolved rock detail.

The ROI is inside the reviewed flat brown patch, excluding its forest edge.
"""
import sys
import cv2

image = cv2.imread(sys.argv[1])
assert image is not None and image.shape[:2] == (1440, 2560)
cliff = cv2.cvtColor(image, cv2.COLOR_BGR2GRAY).astype(float)[1110:1140, 490:540]
detail = float((cliff - cv2.GaussianBlur(cliff, (0, 0), 3)).std())
print(f"cliff detail RMS: {detail:.3f} RGB8, minimum 1.2")
assert detail > 1.2, "erosion cliffs collapsed to a flat wet-bed material"
