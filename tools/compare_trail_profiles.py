#!/usr/bin/env python3
"""Compare trail cross sections from the app's explicit diagnostic replay caches.

Maps only heights and the tiny polyline, never copies all terrain layers.
The first plot follows each route at walk-start 145 m; the second uses the
same old bank coordinates to separate rerouting from terrain flattening.
Run through tools/capped.
"""
import argparse
import json
from pathlib import Path
import struct
import numpy as np
import matplotlib
matplotlib.use('Agg')
import matplotlib.pyplot as plt


class Scene:
    def __init__(self,path):
        with path.open('rb') as file:
            assert file.read(8)==b'T9REPLAY'
            self.n,self.cell,_,_=struct.unpack('<IfIf',file.read(16))
            file.seek(24+self.n*self.n*44)
            count=struct.unpack('<I',file.read(4))[0]
            self.points=np.frombuffer(file.read(count*12),dtype='<f4').reshape(-1,3).copy()
        self.heights=np.memmap(path,mode='r',offset=24,dtype='<f4',shape=(self.n,self.n))
        self.arc=np.r_[0,np.cumsum(np.linalg.norm(np.diff(self.points[:,:2],axis=0),axis=1))]

    def point(self,s):
        i=int(np.clip(np.searchsorted(self.arc,s)-1,0,len(self.points)-2))
        t=np.clip((s-self.arc[i])/(self.arc[i+1]-self.arc[i]),0,1)
        return self.points[i,:2]*(1-t)+self.points[i+1,:2]*t

    def height(self,p):
        x,y=p/self.cell;ix,iy=int(x),int(y);u,v=x-ix,y-iy
        a=self.heights[iy,ix]*(1-u)+self.heights[iy,ix+1]*u
        b=self.heights[iy+1,ix]*(1-u)+self.heights[iy+1,ix+1]*u
        return float(a*(1-v)+b*v)

    def bank(self,walk):
        s=min(self.arc[-1]/2,self.arc[-1]-212)+walk
        p=self.point(s);d=self.point(s+1)-p;d/=np.linalg.norm(d)
        return p,np.array([-d[1],d[0]])


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('before',type=Path);p.add_argument('after',type=Path)
    p.add_argument('--out',type=Path,required=True);args=p.parse_args()
    scenes=[Scene(args.before),Scene(args.after)]
    x=np.linspace(-8,8,257);fig,axes=plt.subplots(1,2,figsize=(12,4),layout='constrained')
    old,side=scenes[0].bank(145);report=[]
    for scene,label in zip(scenes,['Before','After']):
        root,across=scene.bank(145);zero=scene.height(root)
        heights=[scene.height(root+across*d)-zero for d in x]
        axes[0].plot(x,heights,label=label)
        axes[1].plot(x,[scene.height(old+side*d)-scenes[0].height(old) for d in x],label=label)
        report.append({'label':label,'route_length_m':float(scene.arc[-1]),'position':root.tolist(),'height_offset_at_3m':[scene.height(root+across*d)-zero for d in [-3,3]],'height_offset_at_6m':[scene.height(root+across*d)-zero for d in [-6,6]]})
    for ax,title in zip(axes,['145 m along each route (rerouted)','Same old bank coordinates (route moved away)']):
        ax.set(title=title,xlabel='Across trail (m)',ylabel='Relative height (m)');ax.grid(alpha=.3);ax.legend()
        ax.axvspan(-.65,.65,color='brown',alpha=.1)
    fig.savefig(args.out,dpi=160)
    args.out.with_suffix('.json').write_text(json.dumps(report,indent=2)+'\n')


if __name__=='__main__':main()
