#!/usr/bin/env python3
"""T21 fixed 1440p accepted lake: reflected sky must not form isolated shore dots.

Use the default clear lake pose, T19-B accepted-scene, 120+ frames and TAA.
The cyan/local-contrast definition is the existing water_pinpoints.py rule;
these two bank crops isolate the reported subpixel wet wedges, with zero dots.

Optional second argument: the `--depth-out` reversed-Z dump of the same pose
(any binary; the geometry is identical). A candidate is then ignored only when
its 5x5 depth neighbourhood spans a view-distance ratio above 1.10, i.e. it
lies on the silhouette of a foreground crown against the water behind it: an
anti-aliased blend of green and blue is not a reflection. A wet wedge meets
its bank continuously in depth (ratio about 1.01), so shore dots stay counted
and their tolerance stays zero. Colour thresholds are unchanged.
"""
import sys
import cv2
import numpy as np

SILHOUETTE_RATIO = 1.10

image = cv2.imread(sys.argv[1])
assert image is not None and image.shape[:2] == (1440, 2560)
b, g, r = cv2.split(image.astype(float))
median = cv2.medianBlur(image[:, :, 1], 5).astype(float)
cyan = (b > r * 1.8) & (g > r * 1.3) & (g > median + 20)
region = np.zeros(cyan.shape, dtype=bool)
region[760:830, 1500:1600] = True
region[1020:1100, 780:860] = True
candidates = cyan & region
if len(sys.argv) > 2:
    z = np.fromfile(sys.argv[2], dtype="<f4")
    assert z.size == 1440 * 2560, "depth dump must match the 2560x1440 capture"
    z = np.maximum(z.reshape(1440, 2560), 1e-12)
    kernel = np.ones((5, 5), np.uint8)
    silhouette = cv2.dilate(z, kernel) / cv2.erode(z, kernel) > SILHOUETTE_RATIO
    print(f"crown-silhouette candidates ignored: {int((candidates & silhouette).sum())}")
    candidates &= ~silhouette
count = int(candidates.sum())
print(f"isolated shore reflection pixels: {count}, expected 0")
assert count == 0, "subpixel shore reflection produces isolated cyan dots"
