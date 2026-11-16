#!/usr/bin/env python3
"""T21 fixed 1440p accepted lake: reflected sky must not form isolated shore dots.

Use the default clear lake pose, T19-B accepted-scene, 120+ frames and TAA.
The cyan/local-contrast definition is the existing water_pinpoints.py rule;
these two bank crops isolate the reported subpixel wet wedges, with zero dots.
"""
import sys
import cv2
import numpy as np

image = cv2.imread(sys.argv[1])
assert image is not None and image.shape[:2] == (1440, 2560)
b, g, r = cv2.split(image.astype(float))
median = cv2.medianBlur(image[:, :, 1], 5).astype(float)
cyan = (b > r * 1.8) & (g > r * 1.3) & (g > median + 20)
region = np.zeros(cyan.shape, dtype=bool)
region[760:830, 1500:1600] = True
region[1020:1100, 780:860] = True
count = int((cyan & region).sum())
print(f"isolated shore reflection pixels: {count}, expected 0")
assert count == 0, "subpixel shore reflection produces isolated cyan dots"
