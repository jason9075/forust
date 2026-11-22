#!/usr/bin/env python3
"""Repeatable full-scene temporal acceptance. Run through tools/capped, DISPLAY=:1.

run: temporal_suite.py run --app target/release/forest-app --out out/t13/dynamic
check: temporal_suite.py check out/t13/dynamic/fern --kind fern
Fixed gates are declared below, before recording. Draw-instance counts include
LOD overlap (not unique trees), so isolated count changes are logged separately;
a count collapse combined with a visual spike is a failure. Target species must
remain submitted through both 5 m -> 5 cm approaches. A no-TAA handoff replay
checks that temporal accumulation does not merely hide changes with blur.
"""
import argparse,json,os,subprocess
from pathlib import Path
import cv2
import numpy as np
cv2.setNumThreads(1)
GATES={'handoff_mae_max':7.5,'flow_mae_max':14.,'spike_delta':6.,'spike_ratio':2.,'draw_drop':.35,'sky_mae_max':.30,'reference_mae_max':12.}
COUNTS={'walk':1200,'fern':360,'tree':360,'sky':120,'handoff':1200,'bamboo':360,'sapling':360,'shade':360}
# Optional (--paths bamboo,sapling,shade): a 14 m -> 1 m approach to one understorey whole-plant asset.
# The camera pushes through neighbouring leaves, so only the general flow gate and target presence apply.
DEFAULT_PATHS='walk,fern,tree,sky,handoff'
HANDOFF_TARGET='4666.578,3987.0693,563.8517'
SHRUBS={'bamboo':'taiwan_arrow_bamboo','sapling':'taiwan_sapling','shade':'taiwan_shade_tree'}


def check(directory,kind,reference=None):
    files=sorted(directory.glob('frame-[0-9]*.png'),key=lambda p:int(p.stem.split('-')[-1]))
    trace=[json.loads(line) for line in (directory/'frame.jsonl').read_text().splitlines()]
    assert len(files)>=COUNTS[kind] and len(trace)==len(files),'missing consecutive frames or telemetry'
    rows=[];previous=None;failures=[];count_events=[];reference_errors=[];cloud_errors=[];cloud_fractions=[]
    for i,file in enumerate(files):
        raw=cv2.imread(str(file));current=cv2.resize(raw,(320,180),interpolation=cv2.INTER_AREA)
        if reference:
            ref=cv2.imread(str(reference/file.name));assert ref is not None
            ref=cv2.resize(ref,(320,180),interpolation=cv2.INTER_AREA)
            error=float(np.abs(current.astype(float)-ref).mean());reference_errors.append(error)
            if i>8 and error>GATES['reference_mae_max']:failures.append((i,'TAA reference error',error))
        if previous is not None:
            if kind=='sky':
                residual=np.abs(current[:90].astype(float)-previous[:90])
                def cloud_mask(a):
                    a=a[:90].astype(float)
                    return (a[:,:,2]>a[:,:,0]*.65)&(a[:,:,1]>a[:,:,0]*.70)&(a.mean(axis=-1)>40)
                mask=cloud_mask(current)|cloud_mask(previous)
                assert mask.sum()>500,'sky route contains too little cloud to verify flicker'
                cloud_errors.append(float(residual[mask].mean()));cloud_fractions.append(float(mask.mean()))
            else:
                flow=cv2.calcOpticalFlowFarneback(cv2.cvtColor(current,cv2.COLOR_BGR2GRAY),cv2.cvtColor(previous,cv2.COLOR_BGR2GRAY),None,.5,3,19,3,5,1.2,0)
                yy,xx=np.mgrid[:180,:320].astype(np.float32);x=xx+flow[:,:,0];y=yy+flow[:,:,1]
                valid=(x>=2)&(x<318)&(y>=2)&(y<178)
                old=cv2.remap(previous.astype(np.float32),x,y,cv2.INTER_LINEAR)
                residual=np.abs(current.astype(np.float32)-old)[valid]
            mae=float(residual.mean());large=float(np.mean(np.max(residual,axis=-1)>32))
            before=trace[i-1]['stats'].get('veg_instances_main',0);now=trace[i]['stats'].get('veg_instances_main',0)
            drop=(before-now)/max(before,1)
            row={'frame':i,'mae':mae,'large_fraction':large,'draw_count':now,'drop':drop};rows.append(row)
            median=float(np.median([r['mae'] for r in rows[max(0,len(rows)-31):-1]])) if len(rows)>1 else mae
            spike=mae>median+GATES['spike_delta'] and mae>median*GATES['spike_ratio']
            if drop>GATES['draw_drop'] and before>100:count_events.append(row)
            if kind=='sky' and i>8 and max(mae,cloud_errors[-1])>GATES['sky_mae_max']:failures.append((i,'cloud flicker',max(mae,cloud_errors[-1])))
            if kind=='handoff' and mae>GATES['handoff_mae_max']:failures.append((i,'handoff popping',mae))
            if kind!='sky' and (mae>GATES['flow_mae_max'] or (spike and drop>GATES['draw_drop'])):failures.append((i,'temporal spike',mae))
        if kind in ['fern','tree'] or kind in SHRUBS:
            species=trace[i]['species'];submitted=trace[i]['stats'].get('veg_triangles:'+species,0)
            if submitted<=0:failures.append((i,'target disappeared',species))
            if kind not in SHRUBS and i>=len(files)-20:
                depth=trace[i].get('centre_depth_m',float('inf'));distance=trace[i]['progress_m']
                if not distance*.4<depth<distance*2:failures.append((i,'camera is not at the intended leaf surface',depth))
        previous=current
    if kind in ['fern','tree']:
        assert abs(trace[0]['progress_m']-5)<.001 and abs(trace[-1]['progress_m']-.05)<.001
    if kind=='walk':assert abs(trace[-1]['progress_m']-200)<.01
    if kind in SHRUBS:assert abs(trace[0]['progress_m']-14)<.001 and abs(trace[-1]['progress_m']-1)<.001 and trace[0]['species'].startswith(SHRUBS[kind])
    if kind=='handoff':assert trace[0]['progress_m']<110 and trace[-1]['progress_m']>2600
    report={'kind':kind,'frames':len(files),'gates':GATES,'mae_mean':float(np.mean([r['mae'] for r in rows])),'mae_max':max(r['mae'] for r in rows),'worst':sorted(rows,key=lambda r:r['mae'],reverse=True)[:12],'count_events':count_events,'reference_mae_max':max(reference_errors,default=0),'cloud_mae_max':max(cloud_errors,default=0),'cloud_fraction_mean':float(np.mean(cloud_fractions)) if cloud_fractions else 0,'failures':failures}
    (directory/'report.json').write_text(json.dumps(report,indent=2)+'\n');print(kind,len(files),'frames',report['mae_mean'],report['mae_max'],'failures',len(failures),flush=True)
    return not failures


def prune(directory):
    for file in directory.glob('frame-[0-9]*.png'):file.unlink()


def run(args):
    args.out.mkdir(parents=True,exist_ok=True)
    for kind in args.paths.split(','):
        directory=args.out/kind;directory.mkdir(exist_ok=True)
        command=[str(args.app.resolve()),'--headless','--camera','mid' if kind=='sky' else 'ground','--capture-path','shrub' if kind in SHRUBS else kind,'--capture-frames','--size','960x540','--frames',str(COUNTS[kind]),'--scene-cache',str(args.scene_cache or args.out/'scene.bin'),'--no-auto-exposure','--out',str(directory/'frame.png'),'--timings',str(directory/'timing.json')]
        if kind in SHRUBS:command+=['--capture-species',SHRUBS[kind]]
        # Pin the handoff line. The automatic leaf target follows tree geometry,
        # so regenerating a tree moved the 30 m->3 km line through neighbouring
        # crowns (T37) and measured lens-grazing leaves instead of LOD popping.
        # This is the point the automatic pick chose before T37.
        if kind=='handoff':command+=['--capture-target',HANDOFF_TARGET]
        if kind!='sky':command+=['--freeze-time','--no-wind']
        with (directory/'run.log').open('w') as log:subprocess.run(['tools/capped','--',*command],env=dict(os.environ,DISPLAY=':1'),stdout=log,stderr=subprocess.STDOUT,check=True)
        passed=check(directory,kind)
        if kind=='handoff':
            reference=args.out/'handoff-reference';reference.mkdir(exist_ok=True)
            cmd=command.copy();cmd[cmd.index('--out')+1]=str(reference/'frame.png');cmd[cmd.index('--timings')+1]=str(reference/'timing.json');cmd+=['--no-taa']
            with (reference/'run.log').open('w') as log:subprocess.run(['tools/capped','--',*cmd],env=dict(os.environ,DISPLAY=':1'),stdout=log,stderr=subprocess.STDOUT,check=True)
            passed=check(directory,kind,reference)
            if passed and not args.keep_frames:prune(reference)
        # 1200 frames of a route are ~1 GB: keep them only for a failed route, to inspect its worst pairs.
        if passed and not args.keep_frames:prune(directory)
    reports=[json.loads((args.out/k/'report.json').read_text()) for k in args.paths.split(',')]
    assert not any(r['failures'] for r in reports),'temporal acceptance failed; inspect report.json worst pairs'


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);sub=p.add_subparsers(dest='command',required=True)
    r=sub.add_parser('run');r.add_argument('--app',type=Path,default=Path('target/release/forest-app'));r.add_argument('--out',type=Path,default=Path('out/t13/dynamic'));r.add_argument('--paths',default=DEFAULT_PATHS);r.add_argument('--scene-cache',type=Path,help='optional reusable terrain cache; defaults inside output directory')
    r.add_argument('--keep-frames',action='store_true',help='keep frame-*.png of passing routes too (default: only failed routes keep them)')
    c=sub.add_parser('check');c.add_argument('directory',type=Path);c.add_argument('--kind',choices=COUNTS,required=True);c.add_argument('--reference',type=Path)
    a=p.parse_args()
    if a.command=='run':run(a)
    elif not check(a.directory,a.kind,a.reference):raise SystemExit(1)
