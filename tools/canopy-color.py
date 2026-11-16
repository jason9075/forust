#!/usr/bin/env python3
"""Compare photograph/render canopy colour without changing either image.

Repeat --sample LABEL IMAGE X0,Y0,X1,Y1 (normalised, explicitly chosen canopy
ROIs). Outputs annotated ROIs, normalised histograms and machine-readable JSON.
Only green/yellow-green pixels (HSV H=35..170 deg, S>=0.20) enter statistics;
reported coverage exposes mask bias. Bright/dark terciles are proxies for lit
and shaded crowns, not an estimate of physical albedo or matched illumination.
Requires Pillow and numpy. No auto exposure, white balance or image matching.
"""
import argparse
import colorsys
import json
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw


def measure(path, roi):
    image = Image.open(path).convert('RGB')
    rgb = np.asarray(image, dtype=np.float64) / 255.0
    x0, y0, x1, y1 = roi
    if not (0 <= x0 < x1 <= 1 and 0 <= y0 < y1 <= 1):
        raise ValueError('ROI must have increasing normalised bounds within [0,1]')
    box = (int(x0*image.width), int(y0*image.height), int(x1*image.width), int(y1*image.height))
    crop = image.crop(box)
    hsv = np.asarray(crop.convert('HSV'), dtype=np.float64) / 255.0
    raw = np.asarray(crop, dtype=np.float64) / 255.0
    mask = (hsv[..., 0] >= 35/360) & (hsv[..., 0] <= 170/360) & (hsv[..., 1] >= .20)
    if mask.sum() < 100:
        raise ValueError(f'{path}: fewer than 100 canopy pixels')
    pixels = raw[mask]
    h, s = hsv[..., 0][mask]*360, hsv[..., 1][mask]
    linear = np.where(pixels <= .04045, pixels/12.92, ((pixels+.055)/1.055)**2.4)
    y = linear @ np.array([.2126, .7152, .0722])
    p33, p67 = np.quantile(y, [1/3, 2/3])
    def group(selected):
        colour = pixels[selected].mean(axis=0)
        return dict(linear_luminance_mean=float(y[selected].mean()),
                    srgb_mean=colour.tolist(), hue_deg_mean=float(h[selected].mean()),
                    saturation_mean=float(s[selected].mean()))
    report = dict(image=str(path), roi=list(roi), pixels=int(mask.sum()),
                  canopy_fraction=float(mask.mean()), all=group(np.ones(len(y), dtype=bool)),
                  bright_tercile=group(y >= p67), dark_tercile=group(y <= p33),
                  full_image_white_clip_fraction=float((rgb.min(axis=2) >= 250/255).mean()),
                  full_image_any_channel_clip_fraction=float((rgb.max(axis=2) >= 250/255).mean()))
    hist = {}
    for name, values, bins, bounds in [('linear_luminance', y, 32, (0, 1)),
                                     ('hue_degrees', h, 36, (0, 360)),
                                     ('saturation', s, 20, (0, 1))]:
        counts, edges = np.histogram(values, bins=bins, range=bounds)
        hist[name] = dict(edges=edges.tolist(), probability=(counts/len(y)).tolist())
    report['histograms'] = hist
    ImageDraw.Draw(image).rectangle(box, outline='magenta', width=max(2, image.width//400))
    return report, image


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--sample', nargs=3, action='append', required=True, metavar=('LABEL', 'IMAGE', 'ROI'))
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    reports = {}
    annotated = []
    for label, path, text in args.sample:
        if label in reports:
            raise ValueError('sample labels must be unique')
        roi = tuple(map(float, text.split(',')))
        if len(roi) != 4:
            raise ValueError('ROI needs four normalised bounds')
        report, im = measure(Path(path), roi)
        reports[label] = report
        im.thumbnail((640, 400))
        annotated.append((label, im))
    (args.out/'report.json').write_text(json.dumps(reports, indent=2)+'\n')
    sheet = Image.new('RGB', (640*len(annotated), 430), '#181818')
    draw = ImageDraw.Draw(sheet)
    for i, (label, im) in enumerate(annotated):
        draw.text((i*640+8, 8), label, fill='white')
        sheet.paste(im, (i*640, 30))
    sheet.save(args.out/'rois.jpg')
    plot = Image.new('RGB', (1000, 700), 'white')
    draw = ImageDraw.Draw(plot)
    for row, key in enumerate(['linear_luminance', 'hue_degrees', 'saturation']):
        top = 40 + row*210
        draw.text((15, top), key+' (probability per bin)', fill='black')
        max_p = max(max(r['histograms'][key]['probability']) for r in reports.values())
        draw.rectangle((50, top+25, 950, top+175), outline='gray')
        for index, (label, report) in enumerate(reports.items()):
            colour = tuple(int(c*220) for c in colorsys.hsv_to_rgb(index/len(reports), .9, .8))
            values = report['histograms'][key]['probability']
            points = [(50+(j+.5)*900/len(values), top+175-value/max_p*145) for j, value in enumerate(values)]
            draw.line(points, fill=colour, width=2)
            draw.text((50+index*180, top+183), label, fill=colour)
    plot.save(args.out/'histograms.png')
    for label, r in reports.items():
        print(label, 'coverage', round(r['canopy_fraction'], 3),
              'bright', r['bright_tercile'], 'dark', r['dark_tercile'])


if __name__ == '__main__':
    main()
