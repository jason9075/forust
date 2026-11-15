#!/usr/bin/env python3
"""Stream a complete walk; report flow-compensated residuals and worst pairs.
These metrics locate frames for visual review, not a substitute for the GPU
world-height contract or inspection of the full path video.
"""
import argparse,json
from pathlib import Path
import cv2
import numpy as np
p=argparse.ArgumentParser();p.add_argument('directory',type=Path);a=p.parse_args()
files=sorted(a.directory.glob('frame-[0-9]*.png'),key=lambda p:int(p.stem.split('-')[-1]))
rows=[];prev=None
for i,file in enumerate(files):
    raw=cv2.imread(str(file));cur=cv2.resize(raw,(320,180),interpolation=cv2.INTER_AREA)[60:]
    if i>=40 and prev is not None:
        flow=cv2.calcOpticalFlowFarneback(cv2.cvtColor(cur,cv2.COLOR_BGR2GRAY),cv2.cvtColor(prev,cv2.COLOR_BGR2GRAY),None,.5,2,15,2,5,1.1,0)
        yy,xx=np.mgrid[:cur.shape[0],:cur.shape[1]].astype(np.float32);x=xx+flow[:,:,0];y=yy+flow[:,:,1]
        valid=(x>=0)&(x<cur.shape[1]-1)&(y>=0)&(y<cur.shape[0]-1)
        old=cv2.remap(prev.astype(np.float32),x,y,cv2.INTER_LINEAR)
        gain=np.clip(np.mean(cur[valid])/max(np.mean(old[valid]),1),.95,1.05)
        delta=np.abs(cur.astype(np.float32)-old*gain)[valid]
        rows.append({'frame':i,'mae':float(delta.mean()),'large_fraction':float(np.mean(np.max(delta,axis=1)>32))})
    prev=cur
assert len(files)>=1200,'Missing consecutive walk frames'
print(json.dumps({'frames':len(files),'pairs':len(rows),'mean_residual_rgb8':float(np.mean([r['mae'] for r in rows])),'mean_large_change_fraction':float(np.mean([r['large_fraction'] for r in rows])),'worst_pairs':sorted(rows,key=lambda r:r['mae'],reverse=True)[:12]},indent=2))
