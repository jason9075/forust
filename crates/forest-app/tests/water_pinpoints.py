#!/usr/bin/env python3
"""Fixed T18 1440p lake view: submerged stone highlights must not become cyan dots."""
import sys
import cv2

image = cv2.imread(sys.argv[1])
assert image is not None and image.shape[:2] == (1440, 2560)
b, g, r = cv2.split(image.astype(float))
median = cv2.medianBlur(image[:, :, 1], 5).astype(float)
cyan = (b > r * 1.8) & (g > r * 1.3) & (g > median + 20)
cyan[:700] = False
count = int(cyan.sum())
print(f"cyan pinpoints: {count} pixels, limit 150")
assert count < 150, "air/stone specular leaks through the water into cyan pinpoints"
