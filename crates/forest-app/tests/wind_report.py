#!/usr/bin/env python3
"""Rebuild T35 figures from production GPU probe JSON and fixed-camera reports.

Use tools/capped -- python3 crates/forest-app/tests/wind_report.py out/t35.
Intrinsic area/edge measurements distinguish deformation from valid perspective
and rigid motion. Screen-space coverage also includes lighting, alpha sampling,
background foliage and ROI clipping; the still control measures that noise floor.
"""
import json,sys
from pathlib import Path
import numpy as np
import matplotlib
matplotlib.use('Agg')
import matplotlib.pyplot as plt
from PIL import Image,ImageDraw


def load(p):
    return json.loads(p.read_text())


def main(root):
    summary={'geometry':{},'captures':{}}
    fig,axes=plt.subplots(3,3,figsize=(16,10),sharex=True)
    colors={'before':'#d44935','draft':'#bf8c18','final':'#198153'}
    for tag in colors:
        rows=load(root/f'probe-{tag}.json');summary['geometry'][tag]=[]
        for r in rows:
            if r['mode']!='all':continue
            layer=r['layer'];area=np.asarray(r['area_ratio']);centers=np.asarray(r['centers']);time=np.arange(len(area))/60
            travel=np.linalg.norm(centers-centers[0],axis=1)
            axes[0,layer].plot(time,(area-1)*100,label=tag,color=colors[tag])
            axes[1,layer].plot(time,np.asarray(r['edge_series'])*100,color=colors[tag])
            axes[2,layer].plot(time,travel*100,color=colors[tag])
            summary['geometry'][tag].append({'layer':layer,'area_cv':float(area.std()/area.mean()),'area_error_max':float(np.abs(area-1).max()),'edge_error_max':r['max_edge_strain'],'travel_m':r['travel_m']})
    for i,name in enumerate(['Tree','Understorey','Groundcover']):
        axes[0,i].set_title(name);axes[2,i].set_xlabel('Time (s)')
    for i,label in enumerate(['Card area change (%)','Maximum edge strain (%)','Centre travel (cm)']):axes[i,0].set_ylabel(label)
    axes[0,0].legend()
    for a in axes.flat:a.grid(alpha=.2)
    fig.suptitle('T35 actual production WGSL: preserve geometry without reducing wind',fontsize=16)
    fig.tight_layout();fig.savefig(root/'geometry-timeseries.png',dpi=150);plt.close(fig)

    fig,axes=plt.subplots(2,2,figsize=(15,8),sharex=True)
    for row,route in enumerate(['wind','wind-fern']):
        for tag in ['before','final']:
            name=f'{tag}-{route}-wind';r=load(root/name/'report.json');summary['captures'][name]=r['summary']
            for col,roi in enumerate(['crown','understorey']):
                x=r['series'][roi];axes[row,col].plot([v['seconds'] for v in x],[v['coverage']*100 for v in x],label=tag,color=colors[tag],alpha=.85)
        still=load(root/f'before-{route}-still'/'report.json')
        for col,roi in enumerate(['crown','understorey']):
            x=still['series'][roi];axes[row,col].plot([v['seconds'] for v in x],[v['coverage']*100 for v in x],label='no wind',color='#555555',alpha=.5)
            axes[row,col].set_title(f'{route}, fixed {roi} ROI');axes[row,col].set_ylabel('Green coverage (%)');axes[row,col].grid(alpha=.2)
    axes[0,0].legend();axes[1,0].set_xlabel('Time (s)');axes[1,1].set_xlabel('Time (s)')
    fig.suptitle('Fixed-camera captures (960x540, 600 frames / 10 seconds)');fig.tight_layout();fig.savefig(root/'capture-timeseries.png',dpi=150);plt.close(fig)
    for p in root.glob('*/report.json'):
        r=load(p)
        if 'summary' in r:summary['captures'][p.parent.name]=r['summary']
    (root/'wind-summary.json').write_text(json.dumps(summary,indent=2)+'\n')

    def sheet(name,items,cols=2):
        canvas=Image.new('RGB',(960*cols,568*((len(items)+cols-1)//cols)),(25,25,25));draw=ImageDraw.Draw(canvas)
        for i,(title,path) in enumerate(items):
            x=i%cols*960;y=i//cols*568
            draw.text((x+8,y+7),title,fill='white');canvas.paste(Image.open(path).convert('RGB').resize((960,540)),(x,y+28))
        canvas.save(root/name,quality=94)
    sheet('wind-before-after.jpg',[(f'{tag}: 5 m branch view, t={frame/60:.3f} s',root/f'leaf-{tag}-wind'/f'sample-{frame:03}.jpg') for frame in [0,599] for tag in ['before','final']])
    sheet('fern-before-after.jpg',[(f'{tag}: 2 m understorey, t={frame/60:.3f} s',root/f'{tag}-wind-fern-wind'/f'sample-{frame:03}.jpg') for frame in [0,599] for tag in ['before','final']])
    items=[]
    for title,name in [('Before: all wind','leaf-before-wind'),('Before: no wind','leaf-before-still'),('Before: no bend','leaf-no-bend-wind'),('Before: no flutter','leaf-no-flutter-wind'),('Before: no TAA','leaf-before-no-taa'),('After: all wind','leaf-final-wind')]:items.append((title,root/name/'sample-599.jpg'))
    sheet('wind-ablation.jpg',items,3)
    print(json.dumps(summary['geometry'],indent=2))


if __name__=='__main__':main(Path(sys.argv[1] if len(sys.argv)>1 else 'out/t35'))
