#!/usr/bin/env python3
"""T17-A bounded native-scale riparian USD assets; run via tools/capped.

Visual Taiwan bank forms, not botanical scans. Reuses the established USD
material/packager and whole-asset LOD route; no new asset format.
"""
import json
import math
from pathlib import Path
import random

import numpy as np
from PIL import Image
from pxr import Gf, Sdf, Usd, UsdGeom, Vt
import gen_tree as gt

OUT = Path('assets/riparian')
ROCK_RINGS, ROCK_SIDES = 14, 28


def normals(g, weld=False):
    p=np.asarray(g.points); f=np.asarray(g.indices).reshape(-1,3)
    n=np.cross(p[f[:,1]]-p[f[:,0]],p[f[:,2]]-p[f[:,0]])
    total=np.zeros_like(p)
    for k in range(3): np.add.at(total,f[:,k],n)
    if weld:
        # UV seams and pole fans duplicate positions, but share a smooth normal.
        _, inverse=np.unique(np.round(p,12),axis=0,return_inverse=True)
        merged=np.zeros((int(inverse.max())+1,3))
        np.add.at(merged,inverse,total)
        total=merged[inverse]
    total/=np.maximum(np.linalg.norm(total,axis=1,keepdims=True),1e-12)
    g.normals=[tuple(v) for v in total]


def textures():
    y,x=np.mgrid[:512,:512]/512
    rng=np.random.default_rng(1701)
    grit=rng.random((512,512))-.5
    # Native 512² stochastic mineral field; no periodic contour stripes.
    spectrum=np.fft.rfft2(rng.normal(size=(512,512)))
    frequency=np.fft.fftfreq(512)[:,None]**2+np.fft.rfftfreq(512)[None,:]**2
    def band(radius):
        values=np.fft.irfft2(spectrum*np.exp(-2*math.pi**2*radius**2*frequency),s=(512,512))
        return values/max(float(values.std()),1e-8)
    field=.7+.055*band(28)+.045*band(7)+.025*band(1.5)+.045*grit
    vein=np.exp(-((band(16)-1.1)/.025)**2)*.3
    for name,colour,rough in [('dry',(149,143,130),.86),('wet',(64,66,62),.32)]:
        rgb=np.stack([field*c+vein*12 for c in colour],axis=2)
        Image.fromarray(np.uint8(np.clip(rgb,0,255))).save(OUT/f'{name}-base.png')
        Image.fromarray(np.uint8(np.clip(rough*255+grit*18,0,255))).save(OUT/f'{name}-roughness.png')
    dy,dx=np.gradient(field)
    n=np.stack([-dx*.8,dy*.8,np.ones_like(x)],axis=2); n/=np.linalg.norm(n,axis=2,keepdims=True)
    Image.fromarray(np.uint8(n*127.5+127.5)).save(OUT/'stone-normal.png')
    # Native analytic parallel venation and midrib; solid leaf outlines are mesh.
    field=.85+.09*np.cos(x*80)+.04*grit+.13*np.exp(-((x-.5)/.025)**2)
    for name,colour in [('blade',(54,101,27)),('fern',(39,88,26))]:
        Image.fromarray(np.uint8(np.stack([field*c for c in colour],axis=2))).save(OUT/f'{name}-base.png')


def add_rock(g, center, diameter, rng, aspect=(1,.72,.55)):
    rings,sides=ROCK_RINGS,ROCK_SIDES
    start=len(g.points)
    phase=rng.random()*6
    for i in range(rings+1):
        t=math.pi*i/rings
        for j in range(sides+1):
            a=2*math.pi*(j % sides)/sides
            warp=1+.07*math.sin(3*a+phase)*math.sin(t)**2+.035*math.cos(7*a+t*3)*math.sin(t)**2
            local=np.array([math.sin(t)*math.cos(a),math.sin(t)*math.sin(a),math.cos(t)])*np.array(aspect)*diameter*.5*warp
            if i==0 or i==rings:
                # Every sector must meet the exact same pole (sin(pi) is not 0).
                local=np.array([0.,0.,(1. if i==0 else -1.)*aspect[2]*diameter*.5])
            # Origin cuts the lower 25%: pieces can be partly buried naturally.
            g.points.append(tuple(local+center))
            g.uvs.append((j/sides*diameter, t/math.pi*diameter))
    local=np.asarray(g.points[start:])-center
    local*=diameter/float(np.ptp(local,axis=0).max())
    g.points[start:]=[tuple(p+center) for p in local]
    for i in range(rings):
        for j in range(sides):
            a=start+i*(sides+1)+j; b=a+sides+1
            if i>0: g.indices.extend([a,b,a+1])
            if i<rings-1: g.indices.extend([a+1,b,b+1])


def ribbon(g, base, angle, length, rise, width, droop=.0, steps=10):
    start=len(g.points)
    direction=np.array([math.cos(angle),math.sin(angle),0.])
    side=np.array([-math.sin(angle),math.cos(angle),0.])
    for j in range(steps+1):
        t=j/steps
        center=np.array(base)+direction*length*t+[0,0,rise*math.sin(t*math.pi*.66)-droop*t*t]
        for k in range(3):
            p=center+side*(k-1)*width*.5*max(.008,math.sin(math.pi*t)**.6)
            p[2]+=abs(k-1)*width*.12*math.sin(math.pi*t)
            g.points.append(tuple(p));g.uvs.append((k/2,t))
    for j in range(steps):
        for k in range(2):
            a=start+j*3+k;g.indices.extend([a,a+1,a+4,a,a+4,a+3])


def plume(g,base,height,rng):
    # Loose branched beige panicle; no crossed alpha billboard or solid cone.
    for j in range(7):
        z=j/7*height
        for k in range(3):
            a=k*2.399+j*1.13
            reach=(.04+.12*math.sin(j/7*math.pi))*height/.4
            root=np.array(base)+[0,0,z]
            tip=root+[math.cos(a)*reach,math.sin(a)*reach,height*.25]
            g.tube([root,tip],[.004,.001],sides=3)


def generate(name):
    rng=random.Random(1700+sum(map(ord,name)))
    stage=Usd.Stage.CreateInMemory()
    root=UsdGeom.Xform.Define(stage,'/Tree');stage.SetDefaultPrim(root.GetPrim())
    UsdGeom.SetStageUpAxis(stage,'Z');UsdGeom.SetStageMetersPerUnit(stage,1)
    root.GetPrim().CreateAttribute('forest:riparian',Sdf.ValueTypeNames.Bool).Set(True)
    # Tiny source meshes must retain separate pebbles/pinnae at the first switch.
    targets=([7400,7000,6500,6000] if 'fern' in name else [4000,3600,3300,3000]) if ('cobble' not in name and 'boulder' not in name) else [6000,3000,1500,750]
    root.GetPrim().CreateAttribute('forest:wholeLodTriangleTargets',Sdf.ValueTypeNames.IntArray).Set(targets)
    if 'fern' in name or 'reed' in name or 'miscanthus' in name:
        root.GetPrim().CreateAttribute('forest:wholeLodMinimumTriangles',Sdf.ValueTypeNames.Int).Set(targets[-1])
    parts=[]
    if 'cobble' in name or 'boulder' in name:
        g=gt.Geometry()
        if 'cobble' in name:
            variant=int(name[-2:])-1
            layout=[(0,0,1.5),(1.15,.25,.85),(-.85,.65,.55),(-1.1,-.45,.36),(.8,-.8,.24),(.35,.85,.16),(-.3,-.9,.1),(1.4,-.4,.22),(-1.2,.2,.3)]
            for x,y,d in layout:
                a=variant*1.31
                c=[x*math.cos(a)-y*math.sin(a),x*math.sin(a)+y*math.cos(a),d*.13]
                add_rock(g,c,d,rng,aspect=(1,rng.uniform(.65,.85),rng.uniform(.45,.65)))
        else:
            d=2.0 if name.endswith('01') else 2.8
            add_rock(g,[0,0,d*.13],d,rng,aspect=(1,.74,.65))
        mats={}
        for kind in ['wet','dry']:
            mats[kind]=gt.material(stage,kind.title()+'Stone',{'base_color':f'{kind}-base.png','normal':'stone-normal.png','roughness':f'{kind}-roughness.png'},(1,1,1),.8)
        if 'boulder' in name:
            mats['moss']=gt.material(stage,'Moss',{'base_color':'../ground/moss-base.png','normal':'../ground/moss-normal.png','roughness':'../ground/moss-roughness.png'},(1,1,1),.9)
        buckets={kind:[] for kind in mats}
        for tri in np.array(g.indices).reshape(-1,3):
            p=np.array([g.points[k] for k in tri]);center=p.mean(axis=0)
            if 'boulder' in name and center[2]>d*.32 and center[1]>-.2*d:
                kind='moss'
            elif 'cobble' in name:
                # Whole wet/dry stones avoid a faceted painted waterline. At
                # runtime bank moisture chooses the group, depth clips burial.
                rock_index=int(tri[0])//((ROCK_RINGS+1)*(ROCK_SIDES+1))
                kind='wet' if (rock_index+variant)%3==2 else 'dry'
            else: kind='wet' if center[2]<0.0 else 'dry'
            buckets[kind].extend(tri.tolist())
        normals(g,weld=True)
        # Fail generation if a later deformation reopens either pole fan.
        stride=(ROCK_RINGS+1)*(ROCK_SIDES+1)
        for start in range(0,len(g.points),stride):
            for offset in (0,ROCK_RINGS*(ROCK_SIDES+1)):
                pole=slice(start+offset,start+offset+ROCK_SIDES+1)
                assert np.ptp(np.asarray(g.points)[pole],axis=0).max()<1e-10
                assert np.ptp(np.asarray(g.normals)[pole],axis=0).max()<1e-10
        for kind,indices in buckets.items():
            if not indices:continue
            piece=gt.Geometry();piece.points=g.points;piece.normals=g.normals;piece.uvs=g.uvs;piece.indices=indices
            parts.append((kind,piece,mats[kind]))
    else:
        leaves=gt.Geometry();stems=gt.Geometry();flowers=gt.Geometry()
        fern='fern' in name; reed='reed' in name
        mat=gt.material(stage,'LivingLeaves',{'base_color':('fern' if fern else 'blade')+'-base.png'},(1,1,1),.82,leaf=True)
        stem=gt.material(stage,'Stems',{},(.12,.20,.035),.8)
        flower=gt.material(stage,'Panicles',{},(.36,.28,.15),.9)
        if fern:
            stems.tube([[0,0,-.02],[0,0,.06]],[.028,.018],sides=8)
            # Arching rachises with distinct paired narrow tapering pinnae.
            for k in range(13):
                a=k*2.39996; direction=np.array([math.cos(a),math.sin(a),0.])
                length=rng.uniform(.46,.78);rise=rng.uniform(.25,.5)
                path=[direction*length*t+[0,0,.045+rise*math.sin(t*math.pi*.72)] for t in np.linspace(0,1,16)]
                stems.tube(path,np.linspace(.006,.001,16),sides=5)
                for j in range(2,28):
                    t=j/28; base=direction*length*t+[0,0,.045+rise*math.sin(t*math.pi*.72)]
                    reach=.095*math.sin(t*math.pi)**.6
                    for sign in [-1,1]:ribbon(leaves,base,a+sign*1.13,reach,.014,.021,droop=.012,steps=2)
        elif reed:
            for k in range(8):
                a=k*2.39996; base=np.array([math.cos(a)*.28,math.sin(a)*.28,0.])
                h=rng.uniform(1.9,2.65);lean=np.array([rng.uniform(-.15,.15),rng.uniform(-.15,.15),h])
                stems.tube([base+lean*t for t in np.linspace(0,1,8)],np.linspace(.012,.004,8),sides=7)
                for j in range(3,9):
                    t=j/10;ribbon(leaves,base+lean*t,a+j*2.4,rng.uniform(.38,.65),.09,.042,droop=.13)
                plume(flowers,base+lean,.38,rng)
        else:
            for k in range(66):
                a=k*2.39996+rng.uniform(-.2,.2)
                base=[math.cos(a)*rng.uniform(.02,.18),math.sin(a)*rng.uniform(.02,.18),.02]
                ribbon(leaves,base,a,rng.uniform(.45,.9),rng.uniform(.7,1.4),.025,droop=.35)
            for k in range(6):
                a=k*2.39996;h=rng.uniform(1.4,1.8);base=np.array([math.cos(a)*.12,math.sin(a)*.12,0.])
                top=base+[math.cos(a)*.18,math.sin(a)*.18,h]
                stems.tube([base,top],[.006,.002],sides=6);plume(flowers,top,.28,rng)
        for label,g,m in [('leaves',leaves,mat),('stems',stems,stem),('panicles',flowers,flower)]:
            if g.indices:normals(g);parts.append((label,g,m))
    proto='/Tree/Parts/Prototypes/Group';UsdGeom.Xform.Define(stage,proto)
    count=0
    for label,g,m in parts:
        g.mesh(stage,proto+'/'+label,m);count+=len(g.indices)//3
    assert count<=20000,(name,count)
    inst=UsdGeom.PointInstancer.Define(stage,'/Tree/Parts')
    inst.CreatePrototypesRel().SetTargets([Sdf.Path(proto)]);inst.CreateProtoIndicesAttr([0])
    inst.CreatePositionsAttr(Vt.Vec3fArray([Gf.Vec3f(0)]))
    root.GetPrim().SetCustomData({'expandedTriangles':count,'description':'T17-A native-scale Taiwan riparian visual form'})
    path=OUT/(name+'.usda');stage.GetRootLayer().Export(str(path));gt.deterministic_package(path,path.with_suffix('.usdz'))
    report={'id':name,'expanded_triangles':count}
    print(report);return report


if __name__=='__main__':
    OUT.mkdir(parents=True,exist_ok=True);textures()
    names=[f'riparian_cobbles_{i:02}' for i in range(1,4)]+[f'riparian_moss_boulder_{i:02}' for i in range(1,3)]+['riparian_miscanthus','riparian_reed','riparian_sword_fern']
    reports=[generate(name) for name in names]
    (OUT/'sources.json').write_text(json.dumps(reports,indent=2)+'\n')
