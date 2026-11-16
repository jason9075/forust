#!/usr/bin/env python3
"""Fixed T18 foggy-mid 1440p fixture: far mist must merge into blue aerial haze.

The reviewed ribbon is dark and nearly neutral; the surrounding far ridges are
blue. This narrow horizon ROI excludes the near green forest and the bright sky.
"""
import sys
import cv2

image = cv2.imread(sys.argv[1])
assert image is not None and image.shape[:2] == (1440, 2560)
b, g, r = cv2.split(image[395:445].astype(float))
count = int(((r > b * .85) & (g < 160)).sum())
print(f"dark neutral horizon pixels: {count}, limit 200")
assert count < 200, "unresolved shadowed mist forms a dark ribbon over far ridges"
