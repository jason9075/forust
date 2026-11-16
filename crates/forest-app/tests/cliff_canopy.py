#!/usr/bin/env python3
"""Detect the smooth green curtains in the fixed T17 terrain-only lake fixture.

Render --camera lake --no-veg --size 1280x720 --frames 60 with the T17 cache.
The ROI contains the reviewed cliff, not the surrounding normal forest canopy.
"""
import argparse
import cv2
import numpy as np


def check(path):
    image = cv2.imread(path)
    assert image is not None
    image = cv2.resize(image, (1280, 720), interpolation=cv2.INTER_AREA).astype(float)
    cliff = image[230:430, 30:220]
    green = (cliff[:, :, 1] > cliff[:, :, 2] * 1.05) & (cliff[:, :, 0] < cliff[:, :, 1] * .9)
    average = cv2.blur(cliff, (5, 5))
    variance = cv2.blur(cliff * cliff, (5, 5)) - average * average
    smooth = np.sqrt(variance.clip(0).mean(axis=2)) < 2
    fraction = float((green & smooth).mean())
    print(f"{path}: smooth green cliff fraction {fraction:.4f}, limit 0.10")
    assert fraction < .10, "XY-projected canopy stretches down the cliff"


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('image')
    check(parser.parse_args().image)
