#!/usr/bin/env python3
"""Validate T11 native texels, PBR channels, packaged geometry and LOD budgets.

Run through tools/capped. Samples attachments against scaffold triangles without
expanding any instances; the maximum memory depends on one source asset only.
"""
import argparse
import json
import struct
from pathlib import Path
import tomllib
import numpy as np
from PIL import Image
from scipy.spatial import cKDTree
from pxr import Usd,UsdGeom
from prepare_species_textures import BARK
from prepare_tree_bark import linear, srgb
from preview_lods import AssetPreview,read_table
from validate_forest_floor import source_report


def distance_to_triangles(point,tri):
    a,b,c=tri[:,0],tri[:,1],tri[:,2]
    normal=np.cross(b-a,c-a);length=np.linalg.norm(normal,axis=1)
    normal/=np.maximum(length[:,None],1e-12)
    plane=np.einsum('ij,ij->i',point-a,normal)
    projected=point-normal*plane[:,None]
    inside=np.ones(len(tri),dtype=bool)
    distances=[]
    for u,v in [(a,b),(b,c),(c,a)]:
        edge=v-u
        inside&=np.einsum('ij,ij->i',np.cross(edge,projected-u),normal)>=-1e-10
        t=np.clip(np.einsum('ij,ij->i',point-u,edge)/np.maximum(np.einsum('ij,ij->i',edge,edge),1e-12),0,1)
        distances.append(np.linalg.norm(point-(u+edge*t[:,None]),axis=1))
    d=np.min(distances,axis=0)
    d[inside&(length>1e-10)]=np.abs(plane[inside&(length>1e-10)])
    return float(d.min())


def inside_closed_mesh(point,tri):
    # Winding-independent ray parity also handles authored two-sided end caps.
    # Used only when a root is farther from the surface: a root embedded in a
    # thick bole is attached, rather than floating at that positive distance.
    direction=np.array([.71231,.38119,.58973])
    e1=tri[:,1]-tri[:,0];e2=tri[:,2]-tri[:,0]
    h=np.cross(direction,e2);det=np.einsum('ij,ij->i',e1,h)
    valid=np.abs(det)>1e-12;inv=np.zeros_like(det);inv[valid]=1/det[valid]
    s=point-tri[:,0];u=inv*np.einsum('ij,ij->i',s,h)
    q=np.cross(s,e1);v=inv*(q@direction);t=inv*np.einsum('ij,ij->i',e2,q)
    hits=valid&(u>=0)&(v>=0)&(u+v<=1)&(t>1e-8)
    return int(hits.sum())%2==1


def attachments(stage):
    prototype_paths=[];points=[]
    for p in stage.Traverse():
        if p.IsA(UsdGeom.PointInstancer):
            inst=UsdGeom.PointInstancer(p);prototype_paths+=inst.GetPrototypesRel().GetTargets()
            points.extend(np.asarray(inst.GetPositionsAttr().Get(),dtype=float).tolist())
    tri=[]
    for p in stage.Traverse():
        if p.IsA(UsdGeom.Mesh) and not any(p.GetPath().HasPrefix(path) for path in prototype_paths):
            mesh=UsdGeom.Mesh(p);vertices=np.asarray(mesh.GetPointsAttr().Get());ids=np.asarray(mesh.GetFaceVertexIndicesAttr().Get()).reshape(-1,3)
            tri.append(vertices[ids])
    if not points or not tri:return None
    tri=np.concatenate(tri);tree=cKDTree(tri.mean(axis=1));worst=0
    for point in np.asarray(points)[np.linspace(0,len(points)-1,min(96,len(points)),dtype=int)]:
        _,ids=tree.query(point,k=min(48,len(tri)))
        gap=distance_to_triangles(point,tri[np.atleast_1d(ids)])
        if gap>.026 and inside_closed_mesh(point,tri):gap=0.
        worst=max(worst,gap)
    return worst


def check_grove_culms(asset, name):
    """A matching leaf silhouette can hide disconnected stems in whole LODs."""
    from scipy.sparse import coo_matrix
    from scipy.sparse.csgraph import connected_components
    from bamboo_grove import GROVES

    habit = GROVES[name.rsplit('_', 1)[1]]
    assert asset.whole_count == 4, (name, asset.whole_count)
    for level in range(asset.whole_count):
        vertices, indices, materials = asset.geometry(level)
        triangles = indices.reshape(-1, 3)
        wood = [not (asset.materials[m][13] & 4) for m in materials[triangles[:, 0]]]
        # Weld the UV seams using the decoded positions before walking edges.
        points, ids = np.unique(vertices[triangles[wood], :3].reshape(-1, 3),
                                axis=0, return_inverse=True)
        a, b, c = ids.reshape(-1, 3).T
        edges = coo_matrix((np.ones(2*len(a)), (np.r_[a, b], np.r_[b, c])),
                           shape=(len(points), len(points)))
        _, labels = connected_components(edges, directed=False)
        roots = np.unique(labels[points[:, 2] < .05])
        assert len(roots) == habit.stems, (name, level, 'culm count', len(roots))
        for root in roots:
            top = points[labels == root, 2].max()
            assert top > habit.height*.5, (name, level, 'broken culm', top)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--manifest', type=Path, default=Path('assets/forest.toml'))
    p.add_argument('--baked', type=Path, default=Path('baked'))
    p.add_argument('--out', type=Path, default=Path('out/t11-a/validation.json'))
    a = p.parse_args()
    data=tomllib.loads(a.manifest.read_text());library=Path(data['library_root']).expanduser()
    quality=json.loads(Path('assets/foliage/quality.json').read_text())
    assert all(u['native_long_edge_texels']>=256 for units in quality['units'].values() for u in units)
    for name,value in quality['bark'].items():
        if name.startswith('broad_bark'):
            assert .08<=np.dot(value['mean_linear_rgb'],[.2126,.7152,.0722])<=.2
        elif name in BARK:
            # T42 species bark (including fir) is clamped before the sRGB8
            # round trip. quality.json records the decoded channel extrema.
            lo, hi = linear(np.rint(255*srgb(np.array([.025, .30])))/255)
            low, high = value['linear_channel_range']
            assert lo-1e-7 <= low <= high <= hi+1e-7, name
        else:assert .0499<=value['linear_channel_range'][0]<=value['linear_channel_range'][1]<=.2001
    report=[]
    for e in data['assets']:
        if '/assets/close/' not in e['source']:continue
        source=library/e['source'];s=source_report(source,1_440_000)
        assert s['unique_triangles']==e['catalog_faces'],(e['id'],s['unique_triangles'],e['catalog_faces'])
        stage=Usd.Stage.Open(str(source));gap=attachments(stage)
        assert gap is None or gap<.026,(e['id'],'floating foliage root',gap)
        asset=AssetPreview(a.baked/(e['id']+'.fasset'),a.out.parent/'.validate',64)
        textures=read_table(asset.blob,asset.header.texture_offset,asset.header.texture_count,struct.Struct('<8I'))
        mips=read_table(asset.blob,asset.header.mip_offset,asset.header.mip_count,struct.Struct('<2IQ2I'))
        alpha_reports=[];seen=set()
        for material in asset.materials:
            if material[13]&4:
                assert material[11]!=0xffffffff and material[12]!=0xffffffff,(e['id'],'missing normal/ORM')
                tex=material[10]
                if tex in seen:continue
                seen.add(tex);texture=textures[tex];target=None;errors=[]
                for mip in mips[texture[6]:texture[6]+texture[7]]:
                    w,h,offset,length,_=mip
                    if min(w,h)<16:break
                    image=Image.frombytes('RGBA',(w,h),asset.blob[offset:offset+length],'bcn',(7,'BC7'))
                    coverage=float((np.asarray(image)[:,:,3]>=128).mean())
                    if target is None:target=coverage
                    error=abs(coverage-target);errors.append({'size':[w,h],'coverage':coverage,'absolute_error':error})
                    assert error<.04+4/(w*h),(e['id'],'BC7 alpha coverage drift',w,h,target,coverage)
                alpha_reports.append({'texture':tex,'mips':errors})
        near=[]
        for level in range(max(l[4] for l in asset.lods)+1):
            count=0
            for mesh in asset.meshes:
                lod=asset.lods[mesh[8]+min(level,mesh[9]-1)]
                copies=1 if mesh[7]==0xffffffff else sum(i[0]==mesh[7] for i in asset.instances)
                count+=lod[2]//3*copies
            near.append(count)
        whole=[r[5]//3 for r in asset.geometry_lods[:asset.whole_count]]
        assert near[0]==s['expanded_triangles'],(e['id'],'stale bake',near[0],s['expanded_triangles'])
        if e['id'].startswith('taiwan_bamboo_grove_'):
            check_grove_culms(asset, e['id'])
        if e['id'].startswith('taiwan_arrow_bamboo_'):
            targets = stage.GetDefaultPrim().GetAttribute('forest:wholeLodTriangleTargets').Get()
            assert len(whole) == len(targets) == 4 and whole[-1] <= 512, (e['id'], whole)
            assert all(n <= cap for n, cap in zip(whole, targets)), (e['id'], whole, targets)
        report.append({'id':e['id'],'source':s,'near_lod_triangles':near,'whole_lod_triangles':whole,'sampled_attachment_gap_m':gap,'alpha_mips':alpha_reports,'bounds_min_m':list(asset.header.bounds_min),'bounds_max_m':list(asset.header.bounds_max)})
        asset.close();print(e['id'],near,whole,'attachment',gap,flush=True)
    a.out.parent.mkdir(parents=True,exist_ok=True);a.out.write_text(json.dumps(report,indent=2)+'\n')


if __name__=='__main__':main()
