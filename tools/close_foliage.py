"""Connected single-leaf geometry and native-resolution PBR for T11 assets.

No crossed broadleaf sprites. Leaf bases, petioles and rachises share positions.
Small conifer sprays are botanical branchlet units; single needles/fascicles use
their own high-resolution tiles, never a broadleaf material.
"""
import math
import os
import json
from functools import lru_cache
from pathlib import Path
import numpy as np
from PIL import Image
from pxr import Gf
import gen_tree as gt

ROOT=Path(__file__).resolve().parent.parent/'assets/foliage'


def maps(name,out):
    result={role:Path(os.path.relpath(ROOT/(name+'-'+suffix+'.png'),out)).as_posix()
            for role,suffix in [('base_color','base'),('normal','normal'),('roughness','roughness')]}
    for role,suffix in [('transmission','transmission'),('back_color','back')]:
        path=ROOT/(name+'-'+suffix+'.png')
        if path.exists():result[role]=Path(os.path.relpath(path,out)).as_posix()
    return result


def tile(cell):
    return ((cell%2)*.5,(cell//2)*.5,(cell%2+1)*.5,(cell//2+1)*.5)


@lru_cache(None)
def opaque_uv(atlas,cell,needle=False):
    # Sampling an assumed petiole UV erased whole tubes when a spray had a
    # transparent gap at that location. Select an actually opaque source texel.
    with Image.open(ROOT/(atlas+'-base.png')) as image:pixels=np.array(image)
    grid=1 if atlas.endswith(('_twig','_leaf')) else 2
    n=pixels.shape[0]//grid;x0,y0=cell%grid*n,cell//grid*n
    yy,xx=np.nonzero(pixels[y0:y0+n,x0:x0+n,3]>=245)
    target_y=.12*n if atlas=='scale_fern' and cell==0 else .85*n
    target_x=n*.5
    if needle:
        # T42: thin lateral twigs read as needle mass. Sampling the woody
        # axis tinted every offline spray card and whole LOD orange-brown.
        target_x,target_y=n*.22,n*.45
    selected=np.argmin((xx-target_x)**2+(yy-target_y)**2)
    return ((x0+xx[selected]+.5)/pixels.shape[1],1-(y0+yy[selected]+.5)/pixels.shape[0])


def append(dst,src,origin=(0,0,0),yaw=0,scale=1):
    c,s=math.cos(yaw),math.sin(yaw)
    rot=np.array([[c,-s,0],[s,c,0],[0,0,1.]])
    base=len(dst.points)
    dst.points.extend(tuple(np.array(origin)+rot@np.array(p)*scale) for p in src.points)
    dst.normals.extend(tuple(rot@np.array(n)) for n in src.normals)
    dst.uvs.extend(src.uvs)
    dst.indices.extend(i+base for i in src.indices)
    dst.cards.extend([i+base for i in card] for card in src.cards)


def stem(g,points,radius,uv,sides=4):
    start=len(g.points)
    g.tube(points,[radius]*len(points),sides)
    # A small opaque petiole sample; UV is constant, so cutout cannot erase wood.
    g.uvs[start:]=[uv]*(len(g.points)-start)


def single(cell,length,aspect=.55,bend=.12,atlas='broad',simple=False,sessile=False):
    g=gt.Geometry();u0,v0,u1,v1=tile(cell)
    if atlas.endswith('_twig'):u0,v0,u1,v1=0,0,1,1
    # Four bent patches preserve both camber and transverse fold in CLOD
    # and authored whole-LOD metadata. Sessile micro-pinnules stay economical.
    nx,ny=(1,1) if simple or sessile else (2,2)
    # Geometry aspect is the botanical blade's aspect, not an atlas square's.
    # Crop transparent gutters or the alpha silhouette is narrowed twice.
    box,size=unit_bounds(atlas,cell)
    u0,v0,u1,v1=box[0]/size,box[1]/size,box[2]/size,box[3]/size
    for j in range(ny+1):
        t=j/ny
        for i in range(nx+1):
            x=(i/nx-.5)*length*aspect
            fold=.10 if atlas in ['broad','understory'] else .04
            z=length*(bend*math.sin(t*math.pi)+fold*(1-(2*x/max(length*aspect,.0001))**2)*math.sin(t*math.pi))
            g.points.append((x,t*length,z))
            dzdx=-8*fold*x/max(length*aspect*aspect,.0001)*math.sin(t*math.pi)
            dzdy=(bend+fold*(1-(2*x/max(length*aspect,.0001))**2))*math.pi*math.cos(t*math.pi)
            g.normals.append(tuple(gt.unit([-dzdx,-dzdy,1])))
            u,v=u0+i/nx*(u1-u0),1-v1+t*(v1-v0)
            if atlas=='scale_fern' and cell==0:
                # This drooping source spray's stem is at the TOP of the scan.
                u=u0+u1-u;v=2-v0-v1-v
            g.uvs.append((u,v))
    for j in range(ny):
        for i in range(nx):
            a=j*(nx+1)+i;b=a+nx+1
            g.indices.extend([a,a+1,b+1,a,b+1,b])
    for j in range(ny):
        for i in range(nx):
            a=j*(nx+1)+i;b=a+nx+1
            g.cards.append([a,a+1,b+1,b])
    # The transparent gutter occupies ~3% of a tile; visible petiole bridges it.
    uv=opaque_uv(atlas,cell)
    if not sessile:stem(g,[(0,0,0),(0,length*.16,length*bend*.45)],length*.008,uv,sides=3)
    return g


@lru_cache(None)
def unit_bounds(atlas,cell):
    quality=json.loads((ROOT/'quality.json').read_text())
    return quality['units'][atlas][cell]['bbox'],quality['source_resolution'][atlas][0]


def needle_cluster(cell,width=.52,atlas='micro'):
    """Two-ranked individual needles, each with a native >500-texel tile.

    Needles attach directly to their twig; they have no broadleaf petiole.
    Single quads have the correct thin alpha silhouette and mapped groove.
    """
    if atlas.endswith('_twig'):return compact_needles(width,atlas)
    g=gt.Geometry();uv=opaque_uv(atlas,cell)
    with (ROOT/'quality.json').open() as file:quality=json.load(file)
    box=quality['units'][atlas][cell]['bbox'];size=quality['source_resolution'][atlas][0]
    u0,v0,u1,v1=box[0]/size,1-box[3]/size,box[2]/size,1-box[1]/size
    length=width*.9
    stem(g,[(0,0,0),(0,length*.5,0),(0,length,0)],.0025,uv)
    for k in range(16):
        side=-1 if k%2 else 1;t=.08+k*.055
        a=np.array([0,length*t,0]);b=a+[side*.16,.08,.006]
        stem(g,[a,b],.0009,uv,sides=3)
        direction=gt.unit(b-a);perp=np.array([-direction[1],direction[0],0])
        for j in range(18):
            s=-1 if j%2 else 1;base=a+(b-a)*(.10+.85*j/18)
            tip=base+perp*s*.030+direction*.008
            across=direction*.0016;start=len(g.points)
            g.points.extend(tuple(p) for p in [base-across,base+across,tip+across,tip-across])
            g.normals.extend([(0,0,1)]*4);g.uvs.extend([(u0,v0),(u1,v0),(u1,v1),(u0,v1)])
            g.indices.extend([start,start+1,start+2,start,start+2,start+3]);g.cards.append([start,start+1,start+2,start+3])
    return g


def compact_needles(width,atlas):
    """Eight needles per native macro tile; two attached twig planes per site.

    Each real needle retains >256 texels, while a whole tree can contain a few
    million needles at the same triangle order as the existing tree sources.
    """
    g=gt.Geometry();uv=opaque_uv(atlas,0);green=opaque_uv(atlas,0,needle=True);length=width*.9
    stem(g,[(0,0,0),(0,length*.5,0),(0,length,0)],.0016,uv)
    for k in range(16):
        side=-1 if k%2 else 1;t=.08+k*.055
        a=np.array([0,length*t,0]);b=a+[side*.16,.08,.006]
        stem(g,[a,b],.0006,green,sides=3)
        direction=gt.unit(b-a);base_yaw=math.atan2(-direction[0],direction[1])
        for j in range(8):
            origin=a+(b-a)*(.08+.86*j/8)
            for plane in [-1,1]:
                height=.028 if atlas=='juniper_twig' else .04
                unit=single(0,height,.0468/height,atlas=atlas,sessile=True)
                angle=math.radians(plane*(20 if atlas=='hemlock_twig' else 50))
                rot=np.array([[math.cos(angle),0,math.sin(angle)],[0,1,0],[-math.sin(angle),0,math.cos(angle)]])
                unit.points=[tuple(rot@np.array(p)) for p in unit.points]
                unit.normals=[tuple(rot@np.array(n)) for n in unit.normals]
                append(g,unit,origin,base_yaw+(-1 if j%2 else 1)*.6)
    return g


def hinoki_fan():
    """One flattened, forked scale-leaf spray, with drooping fingertip shoots."""
    atlas = 'hinoki_leaf'
    box, _ = unit_bounds(atlas, 0)
    aspect = (box[2]-box[0])/(box[3]-box[1])
    uv = opaque_uv(atlas, 0)
    g = gt.Geometry()
    midrib = np.array([(0, 0, 0), (.025, .35, .035), (.015, .68, .02), (.065, .94, -.045)])
    stem(g, midrib, .004, uv)
    for i, t in enumerate([.19, .26, .41, .49, .61, .73, .87]):
        side = -1 if i % 2 else 1
        segment = t*(len(midrib)-1)
        a = int(segment)
        base = midrib[a]+(midrib[a+1]-midrib[a])*(segment-a)
        width = .12+.25*math.sin(math.pi*t)
        mid = base+np.array([side*width*.56, .11, .025])
        tip = base+np.array([side*width, .22+.10*(1-t), -.025-.045*t])
        stem(g, [base, mid, tip], .002, uv, sides=3)
        for j in range(5):
            u = j/4
            origin = base+(mid-base)*min(2*u, 1)+(tip-mid)*max(2*u-1, 0)
            # The texture already contains a complete, finely divided spray.
            # Splay it along the fork, narrowing toward its hanging tip.
            yaw = -side*(.76+(-1 if j % 2 else 1)*.37*(1-u))
            leaf = single(0, .22-.065*u, aspect, atlas=atlas, simple=True)
            # Keep the finger arched in profile, including the scale leaves
            # themselves. Their tips turn below the supporting woody axis.
            pitch = .08-.48*u*u
            c, s = math.cos(pitch), math.sin(pitch)
            tilt = np.array([[1, 0, 0], [0, c, -s], [0, s, c]])
            leaf.points = [tuple(tilt@p) for p in leaf.points]
            leaf.normals = [tuple(tilt@n) for n in leaf.normals]
            append(g, leaf, origin, yaw)
    append(g, single(0, .18, aspect, atlas=atlas, simple=True), midrib[-1], -.12)
    return g


def branchlet(cell=0,width=.55,atlas='broad',conifer=False,sprays=None,whole_blades=False):
    g=gt.Geometry();u0,v0,u1,v1=tile(cell)
    uv=opaque_uv(atlas,cell)
    length=width*.9
    stem(g,[(0,0,0),(0,length*.5,.012),(0,length,.018)],.002 if not conifer else .003,uv)
    # T42 species atlases: one native specimen per image (cell 0).
    scaleish=atlas in ('scale_fern','red_cypress_leaf','hinoki_leaf','taiwania_leaf')
    fascicle=atlas in ('needles','pine_two_leaf','pine_five_leaf')
    count=sprays or (14 if not conifer else (40 if scaleish else 18))
    whorled=atlas=='broad' and cell==2 and not conifer
    if whorled:count=15
    for i in range(count):
        t=.14+.80*i/(count-1)
        side=1 if i%2 else -1
        origin=np.array([0,t*length,.018*t])
        yaw=side*(1.05 if not conifer else .85)
        L=(.115 if not conifer else .15)*(1-(.12 if not conifer else .28)*t)
        if whorled:
            t=.55+.18*(i//5);origin=np.array([0,t*length,.018*t])
            yaw=(i%5)*math.tau/5+(i//5)*.25;L=.07
        if atlas=='understory' and cell==3:L=.14*(1-.3*t)
        if atlas=='micro':L=.022*(1-.3*t)
        aspect=({'broad':[.45,.62,.50,.10],
                 'understory':[.85,.32,.75,.18],
                 'scale_fern':[.45,.90,.60,.12],
                 'needles':[.80,.80,.70,.85]}.get(atlas))
        if aspect is None:
            box,_=unit_bounds(atlas,cell);aspect=(box[2]-box[0])/(box[3]-box[1])
        else:aspect=aspect[cell]
        leaf=single(cell,L,aspect=aspect,atlas=atlas,simple=conifer)
        if whole_blades:
            # Keep the bent fine mesh. Sample the complete alpha silhouette
            # when the whole-plant LOD thins this branchlet.
            lower_left, lower_right, upper_left, upper_right = leaf.cards
            leaf.cards = [[lower_left[0], lower_right[1], upper_right[2], upper_left[3]]]
        if fascicle and conifer:
            # Pine fascicles spiral around a twig, rather than forming a flat
            # fern-like row. Keep each real two-/five-needle unit attached.
            phi=i*2.39996323
            forward=gt.unit([.75*math.cos(phi),.65,.75*math.sin(phi)])
            right=gt.unit(np.cross(forward,[0,0,1]))
            rotation=np.column_stack([right,forward,np.cross(right,forward)])
            leaf.points=[tuple(rotation@np.array(p)) for p in leaf.points]
            leaf.normals=[tuple(rotation@np.array(n)) for n in leaf.normals]
            yaw=0
        if not conifer:
            # Alternating torsion and droop break the flat two-ranked tabletop.
            pitch=.25*math.sin(i*2.39996)-.12
            roll=side*(.22+.17*math.sin(i*1.73))
            rx=np.array([[1,0,0],[0,math.cos(pitch),-math.sin(pitch)],[0,math.sin(pitch),math.cos(pitch)]])
            ry=np.array([[math.cos(roll),0,math.sin(roll)],[0,1,0],[-math.sin(roll),0,math.cos(roll)]])
            rotation=rx@ry
            leaf.points=[tuple(rotation@np.array(p)) for p in leaf.points]
            leaf.normals=[tuple(rotation@np.array(n)) for n in leaf.normals]
        append(g,leaf,origin,yaw)
    return g


def tilt_leaf(leaf,side,row,variant):
    angle=side*(.25+.35*math.sin(row*1.73+variant))
    c,s=math.cos(angle),math.sin(angle)
    rotation=np.array([[c,0,s],[0,1,0],[-s,0,c]])
    leaf.points=[tuple(rotation@np.array(p)) for p in leaf.points]
    leaf.normals=[tuple(rotation@np.array(n)) for n in leaf.normals]


def frond(length=2.,pairs=14,author_cards=False,style='feather',variant=0):
    g=gt.Geometry();uv=opaque_uv('micro',0)
    def center(t):return np.array([length*.035*math.sin(t*3.7+variant)*t,length*t,length*((.62+.035*variant)*math.sin(math.pi*t*.88)-(.13+.02*variant)*t)])
    stem(g,[center(t) for t in np.linspace(0,1,18)],length*.003,uv,sides=3)
    for row in range(pairs):
        t=.12+.84*row/pairs
        spread=length*.21*math.sin(math.pi*t)**.75
        if style=='narrow':spread*=.62
        elif style=='triangular':spread=length*max(.30*(1-t)**.65,.07)
        elif style=='once':spread=length*.13*math.sin(math.pi*t)**.6
        for side in [-1,1]:
            start=center(t)
            if style=='once':
                leaf=single(0,spread,aspect=.36,bend=.08,atlas='micro',sessile=True)
                tilt_leaf(leaf,side,row,variant)
                append(g,leaf,start,-side*math.pi/2+.25+.12*math.sin(row*2.4+variant))
                continue
            # T46: pinnae sweep toward the frond tip and arch down; pinnules
            # angle forward along the pinna (not a rigid right-angled comb,
            # which read as chevrons from above and stray dashes from the side).
            end=start+np.array([side*spread,length*(.10+.035*math.sin(row*1.7+variant))+spread*.35,-spread*(.16+.05*math.sin(row*1.41+side))])
            mid=start*.5+end*.5+np.array([0,0,spread*.10])
            costa=[start*(1-u)**2+2*mid*u*(1-u)+end*u*u for u in np.linspace(0,1,3)]
            stem(g,costa,length*.0011,uv,sides=3)
            heading=math.atan2(-(end-start)[0],(end-start)[1])
            for j in range(8):
                u=.06+.86*j/8
                p=start*(1-u)**2+2*mid*u*(1-u)+end*u*u
                for k in [-1,1]:
                    # Each pinnule samples ONE 590-texel source leaf.
                    leaf=single(0,length*.045*(1-.38*u),aspect=.44,bend=.08,atlas='micro',sessile=True)
                    tilt_leaf(leaf,side,row+j,variant)
                    append(g,leaf,p,heading+k*(math.pi/2-.48))
    if not author_cards:g.cards=[]  # Standalone ferns keep the arched rachis.
    return g


def broad_builder(tile,width=.5,fern=False,**kwargs):
    return frond(author_cards=True) if fern else branchlet(int(round(tile[0]*2))+2*int(round(tile[1]*2)),width)


def config(out):
    return {'whole_targets':[36000,12000,4000,2000], 'bark':[maps('broad_bark_'+str(i),out) for i in range(1,4)],'fern_bark':maps('wet_log',out),
            'leaves':[maps('broad',out)],'tiles':[tile(0),tile(1)],
            'fern':maps('micro',out),'geometry_builder':broad_builder}
