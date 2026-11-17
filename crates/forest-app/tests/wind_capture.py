#!/usr/bin/env python3
"""Fixed-camera 10-second wind replay. Run via tools/capped, DISPLAY=:1.

Bend/flutter controls are isolated build variants of production WGSL, not
alternative shader implementations. Use out/t35/build.py to reproduce them.
Frames are pruned after a report, representative pairs and movie are saved.
"""
import argparse,json,os,subprocess
from pathlib import Path
import cv2
import numpy as np
cv2.setNumThreads(1)

def analyze(directory,keep=False):
    files=sorted(directory.glob('frame-[0-9]*.png'))
    assert len(files)==600, f'need 600 consecutive frames, got {len(files)}'
    first=cv2.imread(str(files[0]));h,w=first.shape[:2]
    # Fixed, normalized ROIs. Report each separately; no automatic moving crop.
    rois={'crown':(.20,.16,.80,.70),'branch':(.35,.38,.65,.68),'understorey':(.12,.60,.88,.95)}
    data={k:[] for k in rois}; flow=[];previous=None
    for i,p in enumerate(files):
        image=cv2.imread(str(p));hsv=cv2.cvtColor(image,cv2.COLOR_BGR2HSV)
        for k,(x0,y0,x1,y1) in rois.items():
            patch=hsv[int(y0*h):int(y1*h),int(x0*w):int(x1*w)]
            mask=(patch[:,:,0]>=18)&(patch[:,:,0]<=100)&(patch[:,:,1]>35)&(patch[:,:,2]>25)
            # Coverage and occupied width per row: robust to isolated pixels.
            widths=np.sum(mask,axis=1)
            data[k].append({'frame':i,'seconds':i/60,'coverage':float(mask.mean()),'width_px':float(np.percentile(widths,75))})
        small=cv2.resize(image,(320,180),interpolation=cv2.INTER_AREA)
        if previous is not None:flow.append(float(np.abs(small.astype(float)-previous).mean()))
        previous=small
    report={'frames':600,'seconds':10,'rois':rois,'series':data,'summary':{},'adjacent_mae_max':max(flow)}
    for k,rows in data.items():
        report['summary'][k]={}
        for key in ['coverage','width_px']:
            a=np.array([r[key] for r in rows]);report['summary'][k][key]={'mean':float(a.mean()),'std':float(a.std()),'range':float(np.ptp(a)),'cv':float(a.std()/max(a.mean(),1e-8))}
    assert report['adjacent_mae_max'] <= 14.0, 'fixed wind capture has an abrupt visual jump'
    (directory/'report.json').write_text(json.dumps(report,indent=2)+'\n')
    picks=[0,int(np.argmax(flow)),int(np.argmax(flow))+1,599]
    for i in sorted(set(picks)):
        image=cv2.imread(str(files[i]));cv2.imwrite(str(directory/f'sample-{i:03}.jpg'),image)
    subprocess.run(['ffmpeg','-loglevel','error','-y','-framerate','60','-i',str(directory/'frame-%03d.png'),'-c:v','libx264','-crf','19','-pix_fmt','yuv420p',str(directory/'wind.mp4')],check=True)
    if not keep:
        for p in files:p.unlink()
    print(directory,report['summary'],flush=True)
    return report

def run(a):
    a.out.mkdir(parents=True,exist_ok=True)
    cmd=[str(a.app.resolve()),'--headless','--camera','ground','--capture-path',a.path,'--capture-frames','--scene-cache',str(a.scene),'--manifest','out/t19/manifest.toml','--frames','600','--size','960x540','--no-auto-exposure','--ev100','11.3','--out',str(a.out/'frame.png'),'--timings',str(a.out/'timing.json'),*a.flags]
    with (a.out/'run.log').open('w') as log:
        subprocess.run(['tools/capped','--',*cmd],env=dict(os.environ,DISPLAY=':1'),stdout=log,stderr=subprocess.STDOUT,check=True)
    analyze(a.out,a.keep)

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--app',type=Path,required=True);p.add_argument('--out',type=Path,required=True);p.add_argument('--scene',type=Path,default=Path('out/t33/accepted-scene.bin'));p.add_argument('--path',choices=['wind','wind-fern','wind-fixed'],default='wind');p.add_argument('--keep',action='store_true');p.add_argument('flags',nargs=argparse.REMAINDER)
    a=p.parse_args();a.flags=[v for v in a.flags if v!='--'];run(a)
