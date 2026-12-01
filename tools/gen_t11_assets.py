#!/usr/bin/env python3
"""Regenerate the entire selected living foliage set with close-view materials.

Run through tools/capped. Keep IDs and runtime ABI; outputs are self-contained
Z-up metre USDZs with connected petioles and PointInstancer prototypes.
"""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import random
import re
import shutil
import tomllib
import zipfile
import numpy as np
from pxr import Gf,Sdf,Usd,UsdGeom,UsdShade,Vt
import gen_tree as gt
import gen_zone_trees as zones
import close_foliage as cf
import tree_forms

OUT=Path('assets/close')
DEADWOOD_SOURCES={'old_branch_01':'vegetation/dead_wood/SM_OldTreeBranch_01.usdz',
                  'fallen_log_01':'vegetation/dead_wood/SM_Log_S_01.usdz'}


def finish(stage,name):
    root=stage.GetDefaultPrim()
    if not root.GetAttribute('forest:wholeLodTriangleTargets'):
        root.CreateAttribute('forest:wholeLodTriangleTargets',Sdf.ValueTypeNames.IntArray).Set([36000,12000,4000,2000])
    root.CreateAttribute('forest:foliageRevision',Sdf.ValueTypeNames.String).Set('T11 connected native-resolution leaves')
    UsdGeom.SetStageUpAxis(stage,'Z');UsdGeom.SetStageMetersPerUnit(stage,1)
    meshes={p.GetPath():sum(n-2 for n in UsdGeom.Mesh(p).GetFaceVertexCountsAttr().Get()) for p in stage.Traverse() if p.IsA(UsdGeom.Mesh)}
    unique=sum(meshes.values());expanded=0;proto_paths=set();instances=0
    for p in stage.Traverse():
        if p.IsA(UsdGeom.PointInstancer):
            inst=UsdGeom.PointInstancer(p);counts=[]
            for target in inst.GetPrototypesRel().GetTargets():
                paths={p for p in meshes if p.HasPrefix(target)};proto_paths.update(paths)
                counts.append(sum(meshes[p] for p in paths))
            ids=list(inst.GetProtoIndicesAttr().Get());instances+=len(ids);expanded+=sum(counts[i] for i in ids)
    expanded+=sum(n for p,n in meshes.items() if p not in proto_paths)
    assert expanded<=1_440_000,(name,expanded)
    path=OUT/(name+'.usda');stage.GetRootLayer().Export(str(path));gt.deterministic_package(path,path.with_suffix('.usdz'))
    with path.with_suffix('.usdz').open('rb') as file:digest=hashlib.file_digest(file,'sha256').hexdigest()
    report={'id':name,'unique_triangles':unique,'expanded_triangles':expanded,'instances':instances,'sha256':digest}
    path.with_suffix('.json').write_text(json.dumps(report,indent=2)+'\n')
    print(json.dumps(report),flush=True)
    return report


def areca(name):
    """T41 areca palm: ringed single trunk, crownshaft and pinnate fronds.

    _01 is a mature 10 m palm with a hanging old frond and fruit clusters;
    _02 is a young 5 m palm with a leaning trunk and a smaller upright crown.
    """
    variant=int(name[-2:])
    rng=random.Random(sum(ord(c)*(i+1) for i,c in enumerate(name)))
    stage=Usd.Stage.CreateInMemory();root=UsdGeom.Xform.Define(stage,'/Tree');stage.SetDefaultPrim(root.GetPrim())
    leaf=gt.material(stage,'Foliage',cf.maps('areca_leaf',OUT),(1,1,1),.7,leaf=True)
    bark=gt.material(stage,'StemBark',cf.maps('areca_bark',OUT),(1,1,1),.85)
    shaft=gt.material(stage,'Crownshaft',{},(.30,.42,.16),.6)
    body=gt.Geometry();crownshaft=gt.Geometry()
    _,fronds=tree_forms.areca(variant,rng,body,crownshaft)
    protos=[tree_forms.areca_frond(cf,1.9,30,.35),tree_forms.areca_frond(cf,1.7,26,.75)] if variant==1 else \
           [tree_forms.areca_frond(cf,1.5,24,.15),tree_forms.areca_frond(cf,1.6,26,.45)]
    paths=[]
    for i,g in enumerate(protos):
        g.mesh(stage,f'/Tree/Leaves/Prototypes/Frond{i}',leaf);paths.append(f'/Tree/Leaves/Prototypes/Frond{i}')
    body.mesh(stage,'/Tree/Stem',bark);crownshaft.mesh(stage,'/Tree/Crownshaft',shaft)
    inst=UsdGeom.PointInstancer.Define(stage,'/Tree/Leaves');inst.CreatePrototypesRel().SetTargets(paths)
    inst.CreatePositionsAttr(Vt.Vec3fArray([Gf.Vec3f(*map(float,p)) for p,_,_,_ in fronds]))
    inst.CreateOrientationsAttr(Vt.QuathArray([q for _,q,_,_ in fronds]))
    inst.CreateScalesAttr(Vt.Vec3fArray([Gf.Vec3f(float(s)) for _,_,s,_ in fronds]))
    inst.CreateProtoIndicesAttr([i for *_,i in fronds])
    root.GetPrim().CreateAttribute('forest:detailPoint',Sdf.ValueTypeNames.Float3).Set(Gf.Vec3f(*map(float,fronds[3][0])))
    return finish(stage,name)


def plant(name):
    if name == 'generated_herb_card':
        card = Path('assets/ground/cards/herb_card.usda')
        layer = Sdf.Layer.OpenAsAnonymous(str(card))
        stage = Usd.Stage.Open(layer)
        texture = stage.GetAttributeAtPath('/LeafCard/Material/Color.inputs:file')
        texture.Set(Sdf.AssetPath(os.path.relpath(card.with_suffix('.png'), OUT)))
        stage.GetDefaultPrim().CreateAttribute(
            'forest:detailPoint', Sdf.ValueTypeNames.Float3
        ).Set(Gf.Vec3f(.13, -.11, .19))
        return finish(stage, name)
    if name.startswith('areca_palm_'):return areca(name)
    rng=random.Random(sum(ord(c)*(i+1) for i,c in enumerate(name)))
    stage=Usd.Stage.CreateInMemory();root=UsdGeom.Xform.Define(stage,'/Tree');stage.SetDefaultPrim(root.GetPrim())
    body=gt.Geometry();pos=[];rot=[];scales=[]
    base_name=re.sub(r'_v[23]$','',name)
    variant=int(name[-1]) if re.search(r'_v[23]$',name) else 1
    money=base_name.startswith('money_')
    fern='fern' in name
    palm='palm' in name
    bamboo='bamboo_grove' in name
    taro='taro' in name
    ginger='ginger' in name
    vine='vine' in name
    if fern:
        atlas='micro';cell=0
        length,pairs,count,style={
            'fern_01':(.80,18,10,'once'),
            'fern_04':(.85,12,10,'narrow'),
            'fern_05':(.80,11,11,'triangular'),
            'fern_06':(.45,14,15,'once'),
            'beech_fern_05':(.55,9,13,'triangular'),
            'floor_feather_fern':(.55,14,11,'feather'),
        }[base_name]
        proto=cf.frond(length=length,pairs=pairs,style=style,variant=variant-1)
        root.GetPrim().CreateAttribute('forest:frondForm',Sdf.ValueTypeNames.String).Set(style)
    elif palm:
        atlas='understory';cell=3;proto=gt.Geometry()
        uv=(.75,.39)
        cf.stem(proto,[(0,0,0),(0,.8,.2),(0,1.6,-.1)],.012,uv)
        for j in range(20):
            t=.12+j*.04
            for side in [-1,1]:cf.append(proto,cf.single(3,.30*(1-.5*t),.22,atlas='understory'),[0,t*1.6,.2*math.sin(t*math.pi)],side*1.1)
        count=8
    elif taro or ginger:
        atlas='taro_leaf' if taro else 'ginger_leaf';cell=0
        proto=cf.single(cell,.58 if taro else .38, .85 if taro else .32,bend=.08,atlas=atlas)
        count=9 if taro else 26
    elif money:
        atlas='understory';cell=2;proto=cf.single(2,.065,.78,bend=.18,atlas=atlas);count=9
    elif vine:
        atlas='understory';cell=2;proto=cf.single(2,.14,.8,atlas='understory');count=25
    elif bamboo:
        atlas='broad';cell=3;proto=cf.branchlet(3,.55);count=0
    else:
        atlas='understory' if 'money' in name else 'broad';cell=2 if atlas=='understory' else (1 if 'elderberry' in name else 0)
        proto=cf.branchlet(cell,.30 if 'seedling' in name else .48,atlas);count=16 if 'elderberry' in name else 10
    leaf=gt.material(stage,'Foliage',cf.maps(atlas,OUT),(1,1,1),.7,leaf=True)
    # Explicit bark classification prevents the baker's generic opaque-leaf
    # heuristic from mistaking many disconnected small stems for foliage.
    bark=gt.material(stage,'StemBark',cf.maps('wet_log',OUT),(1,1,1),.9)
    if ginger or taro or 'elderberry' in name:
        # T46: ginger pseudostems and taro petioles are green and succulent;
        # wet-log bark made them read as pale bare sticks among the ferns.
        bark=gt.material(stage,'StemBark',cf.maps('bamboo_culm',OUT),(1,1,1),.55)
    def add(p,yaw,scale=1,pitch=0):
        pos.append(Gf.Vec3f(*map(float,p)));rot.append(gt.frond_rotation(yaw,pitch));scales.append(Gf.Vec3f(scale))
    if bamboo:
        for k in range(5):
            a=k*2.39996;base=np.array([math.cos(a)*.9,math.sin(a)*.9,0.]);H=rng.uniform(13.5,17.5)
            def center(t):return base+np.array([math.cos(a)*t*t*1.3,math.sin(a)*t*t*1.3,H*t])
            body.tube([center(t) for t in np.linspace(0,1,35)],np.linspace(.075,.008,35),10)
            for j in range(10,29):
                t=j/30;p=center(t);theta=a+j*2.39996
                for side in [-1,1]:
                    end=p+[math.cos(theta)*side*rng.uniform(.45,1.1),math.sin(theta)*side*rng.uniform(.45,1.1),.25]
                    gt.branch(body,p,end,.011,rng,sides=5)
                    for q in range(4):
                        tip=end+[rng.uniform(-.25,.25),rng.uniform(-.25,.25),rng.uniform(-.2,.3)]
                        body.tube([end,tip],[.003,.001],4);add(tip,math.degrees(theta)+q*80)
    elif fern:
        # T46: fronds rise from a rhizome at ground level. The former 14 cm,
        # 3.6 cm-wide bark stub read as a fern standing on a little trunk.
        body.tube([[0,0,0],[0,0,.035]],[.012,.008],6)
        root.GetPrim().CreateAttribute('forest:plantVariant',Sdf.ValueTypeNames.Int).Set(variant)
        # T47: a 1 m fern at 20-35 m covers 30-60 px; 2000 triangles at the
        # coarsest whole LOD was most of the cost of drawing ferns that far
        # (they now fade in by silhouette size, T47-B).
        root.GetPrim().CreateAttribute('forest:wholeLodTriangleTargets',Sdf.ValueTypeNames.IntArray).Set([12000,4000,1500,700])
        for i in range(count):
            yaw=i*137.507764+rng.uniform(-16,16)
            pitch=rng.uniform(12,38) if i<count-2 else rng.uniform(48,65)
            add([0,0,.035],yaw,rng.uniform(.78,1.12),pitch)
    elif palm:
        for i in range(count):
            a=i*2.39996;rootp=np.array([.07*math.cos(a),.07*math.sin(a),0]);end=rootp+[0,0,rng.uniform(1.4,2.5)]
            gt.branch(body,rootp,end,.025,rng,sides=7);add(end,math.degrees(a),1,rng.uniform(0,35))
    elif taro:
        for i in range(count):
            a=i*2.39996;p=np.array([math.cos(a)*.35,math.sin(a)*.35,rng.uniform(.6,1.15)])
            gt.branch(body,[0,0,0],p,.016,rng,sides=6);add(p,math.degrees(a)-90,rng.uniform(.7,1.1),rng.uniform(10,40))
    elif ginger:
        for k in range(5):
            a=k*2.39996;base=np.array([.2*math.cos(a),.2*math.sin(a),0]);end=base+[.06,.04,rng.uniform(1.3,1.9)]
            # Leaf sheaths clothe the pseudostem nearly to the ground.
            end=base+[.18*math.cos(a),.18*math.sin(a),end[2]]
            body.tube([base,base*.5+end*.5+[0,0,-.05],end],[.013,.010,.005],6)
            for j in range(1,11):
                p=base+(end-base)*j/11;add(p,math.degrees(a)+(180 if j%2 else 0),rng.uniform(.8,1.05),20)
    elif money:
        # Rooted low creeping herb, not a half-metre stem with a horizontal
        # compound branchlet on top (the T11 "tabletops" in the ground view).
        body.tube([[0,0,0],[.025,.01,.018]],[.006,.004],5)
        for i in range(count):
            yaw=i*137.507764+rng.uniform(-30,30);a=math.radians(yaw)
            r=rng.uniform(.035,.15)
            p=np.array([r*math.cos(a),r*math.sin(a),rng.uniform(.045,.13)])
            # T46: one smooth arched petiole. gt.branch's ±10 cm control jitter
            # is tree-scale and kinked these 4-15 cm stalks into zig-zags.
            crown=np.array([.025,.01,.018]);rise=crown+(p-crown)*.45+[0,0,.03+.25*np.linalg.norm(p[:2])]
            body.tube([crown*(1-u)**2+2*rise*u*(1-u)+p*u*u for u in np.linspace(0,1,6)],np.linspace(.0017,.0011,6),4)
            add(p,yaw-90,rng.uniform(.75,1.15),rng.uniform(18,58))
    elif vine:
        # Leaves are rooted to an actual winding climber supported by a snag.
        points=[(.06*math.cos(t*9),.06*math.sin(t*9),t*1.7) for t in np.linspace(0,1,45)]
        body.tube(points,[.006]*len(points),5)
        body.tube([[0,0,0],[.03,0,1.8]],[.045,.018],7)
        for i in range(count):
            t=i/(count-1);p=np.array([.06*math.cos(t*9),.06*math.sin(t*9),t*1.7]);add(p,i*137.5)
    else:
        height=1.9 if 'elderberry' in name else .5
        if 'elderberry' in name:
            # T46: Sambucus chinensis grows as a clump of several leaning
            # stems with pinnate leaves along them, not one 1.9 m pole.
            for k in range(4):
                a=k*2.39996+rng.uniform(-.3,.3);h=height*rng.uniform(.65,1.)
                base=np.array([.06*math.cos(a),.06*math.sin(a),0]);top=base+[.28*math.cos(a),.28*math.sin(a),h]
                body.tube([base,base*.4+top*.6+[0,0,.05],top],[.016,.010,.003],7)
                for i in range(6):
                    t=.35+.6*i/5;p=base+(top-base)*t;b=a+i*2.39996
                    tip=p+np.array([.13*math.cos(b),.13*math.sin(b),.03])
                    gt.branch(body,p,tip,.0035,rng,sides=4,jitter=(0,0))
                    add(tip,math.degrees(b)-90,rng.uniform(.75,1.0),rng.uniform(-10,18))
            count=0
        else:
            body.tube([[0,0,0],[0,0,height]],[.011,.003],7)
        for i in range(count):
            # T46: twigs point radially out (yaw a-90°; the branchlet grows
            # along +Y). yaw=a laid every twig tangentially, a hollow pinwheel
            # from above. Reach and droop vary so tiers are not a stacked ring.
            a=i*2.39996+rng.uniform(-.3,.3);z=height*(.3+.6*i/count);r=(.06+.10*rng.random())*(1.4-.6*i/count)
            p=np.array([r*math.cos(a),r*math.sin(a),z])
            gt.branch(body,[0,0,z*.92],p,.004,rng,sides=4,jitter=(0,0))
            add(p,math.degrees(a)-90,rng.uniform(.8,1.1),rng.uniform(-14,22))
    proto.mesh(stage,'/Tree/Leaves/Prototypes/Attached',leaf)
    if bamboo:
        root.GetPrim().CreateAttribute('forest:wholeLodMinimumTriangles',Sdf.ValueTypeNames.Int).Set(4000)
    if body.indices:body.mesh(stage,'/Tree/Stem',bark)
    inst=UsdGeom.PointInstancer.Define(stage,'/Tree/Leaves');inst.CreatePrototypesRel().SetTargets(['/Tree/Leaves/Prototypes/Attached'])
    inst.CreatePositionsAttr(Vt.Vec3fArray(pos));inst.CreateOrientationsAttr(Vt.QuathArray(rot));inst.CreateScalesAttr(Vt.Vec3fArray(scales));inst.CreateProtoIndicesAttr([0]*len(pos))
    root.GetPrim().CreateAttribute('forest:detailPoint',Sdf.ValueTypeNames.Float3).Set(Gf.Vec3f(*map(float,pos[len(pos)//2])))
    report=finish(stage,name)
    return report


def deadwood(entry,library):
    name=entry['id'];directory=OUT/'dependencies'/name;directory.mkdir(parents=True,exist_ok=True)
    with zipfile.ZipFile(library/DEADWOOD_SOURCES[name]) as package:
        # Trusted local asset packages; root is always first, per USDZ spec.
        root=package.namelist()[0];package.extractall(directory)
    stage=Usd.Stage.Open(str(directory/root))
    bark=gt.material(stage,'WetWood',cf.maps('wet_log',OUT),(1,1,1),.92)
    for p in list(stage.Traverse()):
        if p.IsA(UsdGeom.Mesh) or p.IsA(UsdGeom.Subset):UsdShade.MaterialBindingAPI.Apply(p).Bind(bark)
    remove=[p.GetPath() for p in stage.Traverse() if p.IsA(UsdShade.Material) and p.GetPath()!=bark.GetPath()]
    for path in remove:stage.RemovePrim(path)
    if name=='fallen_log_01':
        ground=cf.ROOT.parent/'ground'
        moss=gt.material(stage,'LogMoss',{role:Path(os.path.relpath(ground/filename,OUT)).as_posix()
            for role,filename in [('base_color','moss-base.png'),('normal','moss-normal.png'),('roughness','moss-roughness.png')]},(1,1,1),.93)
        for p in list(stage.Traverse()):
            if not p.IsA(UsdGeom.Mesh):continue
            mesh=UsdGeom.Mesh(p);v=np.asarray(mesh.GetPointsAttr().Get());ids=np.asarray(mesh.GetFaceVertexIndicesAttr().Get()).reshape(-1,3)
            t=v[ids];n=np.cross(t[:,1]-t[:,0],t[:,2]-t[:,0]);n/=np.maximum(np.linalg.norm(n,axis=1,keepdims=True),1e-9)
            centers=t.mean(axis=1)
            patch=np.sin(centers[:,0]*6+centers[:,1]*5)+np.cos(centers[:,2]*11)
            faces=np.flatnonzero((n[:,2]>.25)&(patch>-.1)).tolist()
            subset=UsdGeom.Subset.Define(stage,str(p.GetPath())+'/T11Moss')
            subset.CreateElementTypeAttr('face');subset.CreateFamilyNameAttr('materialBind');subset.CreateIndicesAttr(faces)
            UsdShade.MaterialBindingAPI.Apply(subset.GetPrim()).Bind(moss)
    report=finish(stage,name)
    shutil.rmtree(directory)
    return report


def main():
    global OUT
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--only')
    p.add_argument('--out',type=Path,default=OUT)
    p.add_argument('--manifest',type=Path,default=Path('assets/forest.toml'))
    args=p.parse_args();OUT=args.out
    OUT.mkdir(parents=True,exist_ok=True)
    manifest=args.manifest;text=manifest.read_text();data=tomllib.loads(text);library=Path(data['library_root']).expanduser()
    reports=[];changed=[]
    for entry in data['assets']:
        name=entry['id']
        if args.only and name!=args.only:continue
        if name in ['generated_litter_card','floor_moss_rock']:continue
        old=entry['source']
        match=re.fullmatch(r'taiwan_(competitive|dominant|subcanopy|suppressed|shade_tree|sapling|tree_fern)_(\d+)',name)
        zone=re.fullmatch(r'taiwan_('+ '|'.join(zones.FORMS) +r')_(\d+)',name)
        if match:
            family,variant=match[1],int(match[2]);index=['competitive','dominant','subcanopy','tree_fern','suppressed','shade_tree','sapling'].index(family)
            report=gt.generate(family,variant,8128+index*100+variant,OUT,cf.config(OUT))
        elif zone:
            report=zones.generate(zone[1],OUT,int(zone[2]),close=True)
        elif entry['kind']=='deadwood' or name in ['old_branch_01','fallen_log_01']:
            report=deadwood(entry,library)
        else:report=plant(name)
        reports.append(report);changed.append(name)
        source=Path(os.path.relpath((OUT/(name+'.usdz')).resolve(),library.resolve())).as_posix()
        # Preserve comments and all other agents' config fields.
        pattern=r'(\[\[assets\]\]\nid = "'+re.escape(name)+r'"\n)(.*?)(?=\n\[\[assets\]\]|\Z)'
        def replace(m):
            block=re.sub(r'^source = .*$', 'source = '+json.dumps(source),m[2],flags=re.M)
            block=re.sub(r'^catalog_faces = .*$', 'catalog_faces = '+str(report['unique_triangles']),block,flags=re.M)
            return m[1]+block
        text=re.sub(pattern,replace,text,flags=re.S)
        manifest.write_text(text)
    # Two lowland functional forms missing from T10's selection.
    if not args.only:
        for name,density in [('lowland_shell_ginger',.18),('lowland_climbing_vine',.04)]:
            if not any(e['id']==name for e in data['assets']):
                report=plant(name);reports.append(report);changed.append(name)
                source=Path(os.path.relpath((OUT/(name+'.usdz')).resolve(),library.resolve())).as_posix()
                text+=f'\n[[assets]]\nid = "{name}"\nname = "{name}"\nsource = "{source}"\nkind = "groundcover"\nlayer = "understory"\ndensity_per_m2 = {density}\ncatalog_faces = {report["unique_triangles"]}\nelevation = [0, 1300]\nelevation_fade_m = 180.0\nmoisture_preference = [0.45, 1.0]\n'
    manifest.write_text(text)
    reports=[json.loads((OUT/(e['id']+'.json')).read_text()) for e in tomllib.loads(text)['assets'] if (OUT/(e['id']+'.json')).exists()]
    (OUT/'generation.json').write_text(json.dumps(reports,indent=2)+'\n')
    print('Changed:',', '.join(changed),flush=True)


if __name__=='__main__':main()
