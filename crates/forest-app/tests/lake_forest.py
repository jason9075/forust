#!/usr/bin/env python3
"""T19-B fixed 1440p lake view: ordinary left valley slopes must carry forest.

Use the T19 pins and a newly generated scene; old replay masks retain the bug.
The ROI is above water and complements cliff_canopy.py's true cliff fixture.
"""
import argparse
import cv2
import numpy as np


def check(path):
    image = cv2.imread(path)
    assert image is not None and image.shape[:2] == (1440, 2560)
    image = cv2.resize(image, (1280, 720), interpolation=cv2.INTER_AREA).astype(float)
    slope = image[240:420, 20:390]
    # BGR: warm bare rock and blue-grey exposed walls are not forest crowns.
    green = (slope[:, :, 1] > slope[:, :, 2] * 1.15) & (slope[:, :, 1] > slope[:, :, 0] * 1.1)
    fraction = float(np.mean(green))
    print(f"left lake forest fraction {fraction:.4f}, minimum 0.75")
    assert fraction >= .75, "drainage/exposure cleared the ordinary forest slope"


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('image')
    check(parser.parse_args().image)
