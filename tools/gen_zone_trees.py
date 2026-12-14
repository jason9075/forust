#!/usr/bin/env python3
"""Deterministic Taiwan vegetation-belt USDZ forms. Run through tools/capped.

Near geometry is branch scaffolds plus PointInstancer foliage prototypes.
No impostors, no flattening of instances and no changes to the renderer ABI.
"""
from dataclasses import dataclass, replace
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import random

import numpy as np
from PIL import Image
from pxr import Gf, Sdf, Usd, UsdGeom, Vt

import gen_tree as gt
import tree_forms


@dataclass(frozen=True)
class Form:
    height: float
    dbh: float
    radius: float
    clear: float
    tiers: int
    atlas: str
    cell: int
    elevation: tuple
    moisture: tuple
    density: float = .004


FORMS = {
    'hemlock': Form(24., .85, 8.4, .75, 6, 'needles', 0, (2400,3100), (.35,.95)),
    'spruce': Form(32., .75, 4.4, .22, 18, 'needles', 2, (2500,3100), (.45,1.)),
    'fir': Form(24., .65, 3.9, .10, 20, 'needles', 1, (3100,3600), (.2,.85)),
    'red_cypress': Form(38., 3.1, 8.0, .49, 12, 'cypress_pine', 0, (1500,2500), (.55,1.), .0008),
    'hinoki': Form(42., 3.7, 8.6, .43, 13, 'cypress_pine', 1, (1500,2500), (.55,1.), .0006),
    'taiwania': Form(40., 1.8, 5.5, .33, 18, 'cypress_pine', 0, (1500,2600), (.45,1.), .001),
    'pine_two': Form(23., .62, 6.6, .57, 8, 'cypress_pine', 2, (900,2900), (.05,.55)),
    'pine_five': Form(25., .68, 5.7, .38, 12, 'cypress_pine', 3, (2300,3100), (.15,.70), .002),
    'juniper': Form(1.35, .16, 2.3, .10, 6, 'needles', 3, (3500,4300), (.05,.65), .18),
    'rhododendron': Form(1.6, .055, 1.3, .16, 6, 'broad', 2, (2900,4100), (.25,.85), .25),
    'banyan': Form(18., 1.25, 8.6, .23, 10, 'broad', 0, (0,650), (.35,1.)),
    'trema': Form(13., .32, 4.8, .38, 8, 'broad', 1, (0,1600), (.15,.8)),
    'arrow_bamboo': Form(2.3, .018, .65, .20, 8, 'blade', 0, (2300,3800), (.15,.85), 1.2),
}


# Height, diameter at breast height, and crown radius in metres.
TAIWANIA_SIZES = ((40., 1.8, 6.6), (44., 1.48, 5.1), (35., 2.48, 8.2))


def path_at(points,t):
    position=min(max(t,0.),1.)*(len(points)-1)
    i=min(int(position),len(points)-2)
    return points[i]+(points[i+1]-points[i])*(position-i)


def generate(family, out, variant=1, close=False):
    form = FORMS[family]
    if close and family == 'taiwania':
        height, dbh, radius = TAIWANIA_SIZES[variant-1]
        form = replace(form, height=height, dbh=dbh, radius=radius)
    lowland = close and family in ('banyan', 'trema')
    if lowland:
        import lowland_trees
        habit = lowland_trees.HABITS[family][variant-1]
        form = replace(form, height=habit.height, radius=habit.radius, dbh=habit.dbh)
    bamboo = close and family == 'arrow_bamboo'
    if bamboo:
        import arrow_bamboo
        import bamboo_lod
        habit = arrow_bamboo.HABITS[variant]
        form = replace(form, height=habit.height, dbh=habit.diameter)
    seed = 10010 + list(FORMS).index(family)*73 + variant
    rng = random.Random(seed)
    name = f'taiwan_{family}_{variant:02}'
    out.mkdir(parents=True, exist_ok=True)
    stage = Usd.Stage.CreateInMemory()
    root = UsdGeom.Xform.Define(stage, '/Tree')
    stage.SetDefaultPrim(root.GetPrim())
    UsdGeom.SetStageUpAxis(stage, 'Z')
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    repo = Path(__file__).resolve().parent.parent
    relative = lambda p: Path(os.path.relpath(p, out)).as_posix()
    bark_root = repo/'assets/trees/textures'
    bark = gt.material(stage, 'Bark', {
        'base_color': relative(bark_root/('bark_mossy_basecolor.png' if family in ['red_cypress','hinoki','banyan'] else 'bark_smooth_basecolor.png')),
        'roughness': relative(bark_root/'bark_smooth_roughness.png')}, (.2,.15,.08), .9)
    if close:
        import close_foliage as cf
        root.GetPrim().CreateAttribute('forest:wholeLodTriangleTargets',Sdf.ValueTypeNames.IntArray).Set([36000,12000,4000,2000])
        # T42: the redesigned species carry their own bark.
        bark_name=family+'_bark' if family in tree_forms.SPECIES else ('broad_bark_2' if family in ['banyan','trema','rhododendron','juniper'] else 'hemlock')
        if lowland:
            bark_name = 'broad_bark_1' if family == 'banyan' else 'broad_bark_3'
        bark = gt.material(stage,'Bark',cf.maps(bark_name,out),(1,1,1),.9)
        if family == 'arrow_bamboo':
            # T46: Yushania culms are smooth yellow-green, not hemlock bark;
            # the grey bark texture read as bright white sticks in the 2400 m
            # ground view.
            bark = gt.material(stage,'Bark',cf.maps('bamboo_culm',out),(1,1,1),.55)
    body = gt.Geometry()
    positions, rotations, scales, ids = [], [], [], []
    prototypes, prototype_faces = [], []
    width = .65 if family not in ['banyan','trema','rhododendron'] else (.30 if family == 'rhododendron' else .55)
    if close:
        if family in ['banyan','trema','rhododendron','arrow_bamboo']:
            atlas='broad';cell={'banyan':0,'trema':1,'rhododendron':2,'arrow_bamboo':3}[family]
        elif family in ['hemlock','spruce','fir','juniper']:
            atlas=family+'_twig';cell=0
        elif family in ['red_cypress','hinoki','taiwania','pine_two','pine_five']:
            atlas=family+'_leaf';cell=0
        else:
            atlas='needles';cell={'hemlock':0,'spruce':1,'fir':1,'pine_two':2,'pine_five':3}[family]
        if bamboo:
            proto = arrow_bamboo.branchlet(rng, habit)
        elif lowland:
            proto = cf.forked_spray(cf.tile(cell), width=.53 if family == 'banyan' else .49)
        elif family == 'taiwania':
            proto = cf.taiwania_spray()
        elif family in ['hinoki', 'red_cypress']:
            proto = cf.cypress_fan(atlas)
        elif family in ['hemlock','spruce','fir','juniper']:
            proto = cf.needle_cluster(cell, width=.30 if family=='juniper' else .52, atlas=atlas)
        else:
            widths = {'pine_two': 1., 'pine_five': 1.}
            sprays = {'pine_two': 80, 'pine_five': 80}
            proto = cf.branchlet(cell, width=widths.get(family, .52), atlas=atlas,
                                 conifer=form.atlas not in ['broad','blade'],
                                 sprays=sprays.get(family))
        foliage_maps = cf.maps(atlas, out)
        if bamboo:
            foliage_maps, twig_card = bamboo_lod.author_branchlet(proto, out, name)
        leaf=gt.material(stage,'Foliage',foliage_maps,(1,1,1),.68,leaf=True)
    elif form.atlas == 'blade':
        leaf = gt.material(stage, 'BambooLeaf', {}, (.10,.24,.025), .75, leaf=True)
        proto = gt.Geometry()
        # One branchlet bearing six curved narrow lanceolate bamboo leaves.
        for i in range(6):
            side = -1 if i%2 else 1
            base = np.array([0.,i*.045,0.])
            direction = np.array([side*.11,.10,.015])
            right = gt.unit(np.cross(direction,[0,0,1]))*.013
            start = len(proto.points)
            for t,w in [(0,0),(.35,1),(.7,.7),(1,0)]:
                center = base+direction*t+[0,0,.025*math.sin(math.pi*t)]
                for sign in [-1,1]:
                    proto.points.append(tuple(center+right*w*sign))
                    proto.normals.append((0,0,1)); proto.uvs.append(((sign+1)/2,t))
            for j in range(3):
                a = start+j*2
                if j > 0: proto.indices.extend([a,a+1,a+3])
                if j < 2: proto.indices.extend([a,a+3,a+2])
    else:
        atlas_path = out/'textures'/(form.atlas+'.png')
        leaf = gt.material(stage,'Foliage', {'base_color':relative(atlas_path)},(1,1,1),.65,leaf=True)
        with Image.open(atlas_path) as image: alpha = np.array(image.getchannel('A'))
        col,row = form.cell%2,form.cell//2
        tile = (col*.5,row*.5,(col+1)*.5,(row+1)*.5)
        proto = gt.leaf_geometry(tile,width=width,alpha=alpha,detail=6)
    mesh = proto.mesh(stage,'/Tree/Leaves/Prototypes/Branchlet',leaf)
    if bamboo:
        mesh.GetPrim().CreateAttribute('forest:leafCardPoints', Sdf.ValueTypeNames.Point3fArray).Set(twig_card)
        mesh.GetPrim().CreateAttribute('forest:leafCardUVs', Sdf.ValueTypeNames.TexCoord2fArray).Set([(0,.5),(.5,.5),(.5,1),(0,1)])
    prototypes.append(mesh.GetPath()); prototype_faces.append(len(proto.indices)//3)

    def foliage(point, scale=1., azimuth=None):
        positions.append(Gf.Vec3f(*[float(v) for v in point]))
        pitch=rng.uniform(-25,25) if azimuth is not None else 0
        rotations.append(gt.orientation(rng) if azimuth is None else
                         Gf.Quath((Gf.Rotation(Gf.Vec3d(1,0,0),pitch)*Gf.Rotation(Gf.Vec3d(0,0,1),azimuth)).GetQuat()))
        scales.append(Gf.Vec3f(scale*rng.uniform(.85,1.12)))
        ids.append(0)

    def attached_foliage(parent,point,scale=1.,azimuth=None):
        if close:
            body.tube([parent,point],[.003,.0018],4)
        foliage(point,scale,azimuth)

    if lowland or bamboo or (close and family in tree_forms.SPECIES):
        if bamboo:
            H, sprays = form.height, arrow_bamboo.clump(rng, body, habit)
        elif lowland:
            H, sprays = form.height, lowland_trees.build(family, variant, rng, body)
        else:
            H,sprays,_=tree_forms.build(family,rng,body,form.height,form.radius,form.dbh,len(proto.indices)//3,variant=variant)
        for p,q,s in sprays:
            positions.append(Gf.Vec3f(*[float(v) for v in p]));rotations.append(q)
            scales.append(Gf.Vec3f(float(s)));ids.append(0)
    else:
        H,R = form.height,form.radius
        lean = np.array([.025*H,-.012*H,0.]) if family in ['hemlock','pine_two','banyan','trema'] else np.zeros(3)
        if family == 'hemlock': lean *= 3
        def trunk(z):
            t = z/H
            return np.array([0.,0.,z])+lean*t*t
        if family == 'arrow_bamboo':
            for stem in range(9):
                az = stem*2.39996
                radius=.50*math.sqrt((stem+.5)/9)
                base = np.array([math.cos(az)*radius,math.sin(az)*radius,0.])
                height = H*rng.uniform(.72,1.15)
                tip = base+np.array([math.cos(az)*.23,math.sin(az)*.23,height])
                body.tube([base,base+(tip-base)*.45,tip],[.009,.008,.0025],6)
                for k in range(3,10):
                    p = base+(tip-base)*k/10
                    theta = az+k*2.39996
                    end = p+np.array([math.cos(theta)*.23,math.sin(theta)*.23,.08])
                    gt.branch(body,p,end,.002,rng,sides=4)
                    foliage(end,1.0,math.degrees(theta))
                    attached_foliage(end,end+[0,0,.08],.85,math.degrees(theta)+60)
        elif family in ['juniper','rhododendron']:
            # Multiple low sinuous stems spreading horizontally; no upright tree crown.
            body.tube([[0,0,0],[0,0,.18]],[form.dbh*.65,form.dbh*.35],8)
            for arm in range(9):
                theta = arm*2.39996
                end = np.array([math.cos(theta)*R*rng.uniform(.65,1),math.sin(theta)*R*rng.uniform(.65,1),H*rng.uniform(.35,.8)])
                middle = end*.45+[0,0,.12]
                arm_path = np.array([[0,0,0],middle,end])
                start_t = .35
                if family == 'juniper':
                    # T46: prostrate, twisting limbs clothed almost to the base.
                    # Straight bare three-point tubes read as grey tentacles.
                    end[2] = H*rng.uniform(.18,.45)
                    side = np.array([-math.sin(theta),math.cos(theta),0.])
                    phase = rng.uniform(0,math.tau)
                    arm_path = np.array([end*t+side*.22*math.sin(t*5.5+phase)*t+[0,0,.18*math.sin(math.pi*t)] for t in np.linspace(0,1,10)])
                    body.tube(arm_path,[form.dbh*.5*(1-.84*t) for t in np.linspace(0,1,10)],7)
                    start_t = .12
                else:
                    # T46: rhododendron stems rise from several points of a
                    # rootstock and curve up into a dome; leaves crowd their
                    # tips. One point fanning straight stems read as a broom.
                    side = np.array([math.cos(theta),math.sin(theta),0.])
                    base = side*rng.uniform(.06,.22)
                    reach = R*rng.uniform(.55,.95)
                    top = H*rng.uniform(.55,.95)
                    arm_path = np.array([base+side*reach*t**1.4+[0,0,top*math.sin(t*math.pi/2)] for t in np.linspace(0,1,8)])
                    body.tube(arm_path,[form.dbh*.5*(1-.8*t) for t in np.linspace(0,1,8)],7)
                    start_t = .5
                for j in range(45 if family=='juniper' else 30):
                    t = rng.uniform(start_t,1.)
                    axis=path_at(arm_path,t)
                    p = axis+np.array([rng.uniform(-.3,.3),rng.uniform(-.3,.3),rng.uniform(.05,.3)])
                    attached_foliage(axis,p,.6 if family=='juniper' else .85)
            for j in range(80):
                p = np.array([rng.uniform(-R*.42,R*.42),rng.uniform(-R*.42,R*.42),rng.uniform(.2,H*.65)])
                attached_foliage([0,0,.12] if family=='juniper' else p-[0,0,.12],p,.6 if family=='juniper' else .85)
        elif family in ['banyan','trema']:
            # Distinct low-spreading versus taller open pioneer branching.
            base_z = H*form.clear
            body.tube([trunk(z) for z in np.linspace(0,H*.75,24)],
                      [form.dbh*.5*(1.45-1.22*t) for t in np.linspace(0,1,24)],18,buttress=True)
            for arm in range(8 if family=='banyan' else 6):
                theta = arm*2.39996
                direction = np.array([math.cos(theta),math.sin(theta),0.])
                end = direction*R*rng.uniform(.45,.80)+[0,0,H*rng.uniform(.57,.78)]
                start = trunk(base_z*rng.uniform(.8,1.9))
                primary=gt.branch(body,start,end,form.dbh*.19,rng,sides=10)
                for twig in range(4):
                    target = end+np.array([rng.uniform(-R*.16,R*.16),rng.uniform(-R*.16,R*.16),rng.uniform(.1,H*.09)])
                    gt.branch(body,path_at(primary,.85),target,.055,rng,sides=6)
                    for j in range(85 if family=='banyan' else 65):
                        # Overlapping lobes, rather than isolated pom-poms at branch tips.
                        offset = np.array([rng.uniform(-1,1) for _ in range(3)])
                        while np.dot(offset,offset)>1:
                            offset = np.array([rng.uniform(-1,1) for _ in range(3)])
                        p = target+offset*np.array([R*.30,R*.30,H*.115])
                        attached_foliage(target,p,1.)
                if family=='banyan' and arm%2==0:
                    # Aerial roots reach the soil and buttressed lateral roots anchor it.
                    a = end
                    body.tube([a,a+[.12,-.1,-a[2]*.5],[a[0]+.22,a[1]-.13,0.]], [.045,.025,.035],7)
            for lobe in range(3):
                theta = lobe*math.tau/3
                center = np.array([math.cos(theta)*R*.22,math.sin(theta)*R*.22,H*.82])
                gt.branch(body,trunk(H*.56),center,form.dbh*.12,rng,sides=7)
                for j in range(150 if family=='banyan' else 90):
                    offset = np.array([rng.uniform(-1,1) for _ in range(3)])
                    if np.dot(offset,offset)>1: continue
                    attached_foliage(center,center+offset*np.array([R*.4,R*.4,H*.11]),1.)
            for k in range(7):
                a = k*math.tau/7
                gt.branch(body,[0,0,.3],[math.cos(a)*form.dbh*1.5,math.sin(a)*form.dbh*1.5,.01],form.dbh*.12,rng,sides=8)
        else:
            # Cone/column versus dome is encoded in scaffold shape, not leaf colour.
            zs = sorted(set([0.,.2,.6,1.3,*np.linspace(1.8,H,36)]))
            radii = [form.dbh*.5*(1.55 if z==0 else max(.025,((H-z)/(H-1.3))**.75)) for z in zs]
            if family == 'hemlock':
                # Mature trees fork into a crooked umbrella scaffold, not one spire.
                zs = sorted(set([z for z in zs if z <= H*.96]+[H*.96]))
                radii = [form.dbh*.5*(1.55 if z==0 else max(.025,((H-z)/(H-1.3))**.75)) for z in zs]
                for k in range(4):
                    angle = k*math.tau/4+.4
                    a = trunk(H*(.42+k*.065))
                    b = trunk(H*.83)+[math.cos(angle)*R*.55,math.sin(angle)*R*.55,0.]
                    gt.branch(body,a,b,form.dbh*.28,rng,sides=10)
            body.tube([trunk(z) for z in zs],radii,20 if form.dbh>2 else 14,repeat_m=2.,buttress=form.dbh>2)
            dome = family in ['hemlock','pine_two','pine_five']
            spreading = family in ['red_cypress','hinoki']
            crown_centers=[]
            if spreading:
                # Old giants retain a straight bole, a broken dry leader and
                # asymmetrical reiterated limbs with broad terminal crown lobes.
                for k in range(8):
                    theta=k*2.39996+rng.uniform(-.35,.35)
                    height=H*(.57+.34*k/7)
                    endpoint=trunk(height)+[math.cos(theta)*R*rng.uniform(.55,1.1),math.sin(theta)*R*rng.uniform(.55,1.1),H*rng.uniform(.025,.09)]
                    gt.branch(body,trunk(height-H*.1),endpoint,form.dbh*.13,rng,sides=10)
                    crown_centers.append(np.array(endpoint))
                for k in range(4):
                    a=trunk(H*(.70+k*.065))
                    gt.branch(body,a,a+[(-1)**k*R*.36,R*.16,H*.09],form.dbh*.035,rng,sides=6)
                for center in crown_centers:
                    for twig in range(22):
                        theta=twig*2.39996
                        end=center+[math.cos(theta)*R*.28,math.sin(theta)*R*.28,rng.uniform(-.65,1.1)]
                        gt.branch(body,center,end,.028,rng,sides=5)
                        for j in range(8):
                            # Populate the volume of each irregular terminal lobe,
                            # rather than a thin ring of tiny tufts at equal radii.
                            offset=np.array([rng.uniform(-1,1) for _ in range(3)])
                            while np.dot(offset,offset)>1:offset=np.array([rng.uniform(-1,1) for _ in range(3)])
                            p=center+offset*np.array([R*.33,R*.33,H*.055])
                            attached_foliage(end,p,1.1)
            for tier in range(0 if spreading else form.tiers):
                t = tier/(form.tiers-1)
                z = H*(form.clear+(.98-form.clear)*t)
                if family=='hemlock':
                    z=H*(.68+.27*t);radius=R*(.64+.30*math.sin(t*math.pi))
                elif family in ['pine_two','pine_five']:
                    z=H*(.56+.36*t)+rng.uniform(-.4,.4);radius=R*(.58+.31*math.sin(t*math.pi))
                elif family in ['red_cypress','hinoki']: radius=R*(1-t)**.5*.90+.15
                else: radius=R*(1-t)**1.05+.04
                arms = 7 if dome else 6
                for arm in range(arms):
                    if family in ['pine_two','pine_five'] and rng.random()<.35:continue
                    theta = arm*math.tau/arms+tier*2.39996+rng.uniform(-.15,.15)
                    radial = np.array([math.cos(theta),math.sin(theta),0.])
                    lateral = np.array([-math.sin(theta),math.cos(theta),0.])
                    length = radius*rng.uniform(.82,1.12)
                    start = trunk(z)
                    dz = (H*.025 if dome else -.3)*(1-t)
                    end = start+radial*length+[0,0,dz]
                    primary=gt.branch(body,start,end,max(.009,form.dbh*.075*(1-t)),rng,sides=7)
                    for twig in range(6):
                        u = .25+.75*twig/5
                        p = path_at(primary,u)
                        for side in [-1,1]:
                            tip = p+lateral*side*length*.15*(1-u*.65)+radial*.18+[0,0,rng.uniform(-.12,.14)]
                            gt.branch(body,p,tip,.006 if form.dbh<2 else .012,rng,sides=4)
                            for j in range(1 if close and family in ['spruce','fir'] else (3 if family=='hemlock' else 2)):
                                attached_foliage(tip,tip+np.array([rng.uniform(-.18,.18),rng.uniform(-.18,.18),rng.uniform(-.14,.14)]),1.0,math.degrees(theta))
                    foliage(end,.85,math.degrees(theta))
            if not spreading and family!='hemlock':foliage(trunk(H-.18),.75)
    body.mesh(stage,'/Tree/Scaffold',bark)
    instancer = UsdGeom.PointInstancer.Define(stage,'/Tree/Leaves')
    instancer.CreatePrototypesRel().SetTargets(prototypes)
    instancer.CreateProtoIndicesAttr(ids)
    instancer.CreatePositionsAttr(Vt.Vec3fArray(positions))
    instancer.CreateOrientationsAttr(Vt.QuathArray(rotations))
    instancer.CreateScalesAttr(Vt.Vec3fArray(scales))
    expanded = len(body.indices)//3 + sum(prototype_faces[i] for i in ids)
    budget=1_440_000 if close else 700000
    if expanded > budget: raise ValueError(f'{name}: expanded geometry budget exceeded: {expanded}')
    root.GetPrim().SetCustomData({'form':family,'heightM':H,'dbhM':form.dbh,'seed':seed,'expandedTriangles':expanded})
    if bamboo:
        root.GetPrim().CreateAttribute('forest:wholeLodTriangleTargets',Sdf.ValueTypeNames.IntArray).Set([8000,2500,768,512])
    if close and family in ['hemlock','fir','pine_two']:
        # The wide, thin umbrella needs enough terminal sprays in all three
        # validation views; 2k loses its canopy despite coverage compensation.
        root.GetPrim().CreateAttribute('forest:wholeLodMinimumTriangles',Sdf.ValueTypeNames.Int).Set(4000)
    path = out/(name+'.usda')
    stage.GetRootLayer().Export(str(path))
    destination = out/(name+'.usdz')
    gt.deterministic_package(path,destination)
    with destination.open('rb') as file: digest = hashlib.file_digest(file,'sha256').hexdigest()
    report = {'id':name,'family':family,'seed':seed,'height_m':H,'dbh_m':form.dbh,'expanded_triangles':expanded,
              'unique_triangles':len(body.indices)//3+sum(prototype_faces),'instances':len(ids),'sha256':digest}
    path.with_suffix('.json').write_text(json.dumps(report,indent=2)+'\n')
    print(report,flush=True)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--family',choices=['all',*FORMS],default='all')
    parser.add_argument('--out',type=Path,default=Path('assets/zones'))
    args = parser.parse_args()
    for family in (FORMS if args.family=='all' else [args.family]):
        generate(family,args.out)
    reports = [json.loads((args.out/f'taiwan_{family}_01.json').read_text())
               for family in FORMS if (args.out/f'taiwan_{family}_01.json').exists()]
    header = 'schema = 1\nlibrary_root = "~/projects/game_assets/unreal-usd"\n'
    for report in reports:
        f = FORMS[report['family']]
        understory = report['family'] in ['juniper','rhododendron','arrow_bamboo']
        header += f'\n[[assets]]\nid = "{report["id"]}"\nname = "{report["id"]}"\nsource = "../../forust/{args.out.as_posix()}/{report["id"]}.usdz"\nkind = "{"groundcover" if understory else "hero"}"\nlayer = "{"understory" if understory else "tree"}"\ndensity_per_m2 = {f.density}\ncatalog_faces = {report["unique_triangles"]}\nelevation = {list(f.elevation)}\nelevation_fade_m = 125.0\nmoisture_preference = {list(f.moisture)}\n'
    (args.out/'selection.toml').write_text(header)


if __name__=='__main__': main()
