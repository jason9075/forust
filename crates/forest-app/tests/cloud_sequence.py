#!/usr/bin/env python3
"""Streaming image regression harness; frozen-time sky must stop flickering."""
import argparse, json
from pathlib import Path
import numpy as np
from PIL import Image
p=argparse.ArgumentParser();p.add_argument('directory',type=Path);p.add_argument('--max-mae',type=float,default=0.3);p.add_argument('--start',type=int,default=40);a=p.parse_args()
files=sorted(a.directory.glob('frame-[0-9]*.png'))[a.start:]
assert len(files)>10,'Need consecutive frames after warm-up'
prev=None;maes=[];p99=[]
for file in files:
    with Image.open(file) as im:
        # Upper quarter is sky-only in the pinned mid camera; excludes horizon.
        cur=np.asarray(im.convert('RGB'),dtype=np.float32)[:im.height//4]
    if prev is not None:
        delta=np.abs(cur-prev);maes.append(float(delta.mean()));p99.append(float(np.percentile(delta,99)))
    prev=cur
result={'pairs':len(maes),'sky_mean_abs_rgb8':float(np.mean(maes)),'sky_max_pair_mae':max(maes),'sky_p99_rgb8':float(np.mean(p99))}
print(json.dumps(result,indent=2));assert max(maes)<=a.max_mae,f'cloud flicker: {max(maes):.4f} > {a.max_mae}'
