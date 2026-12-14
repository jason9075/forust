#!/usr/bin/env python3
"""Offline multi-view coverage calibration of additive v2 leaf geometry.

Coverage uses the original instanced geometry, or the retained L2 for arrow bamboo.
The compiled CPU rasterizer samples the actual baked BC7 alpha at every pixel.
"""
import argparse
import json
import os
from pathlib import Path
import numpy as np

from preview_lods import AssetPreview, DIRECTIONS, FOOTER, GEOMETRY_LOD, GEOMETRY_VERTEX


def oct_encode(v):
    v = v / np.maximum(np.abs(v).sum(axis=1,keepdims=True),1e-20)
    xy = v[:,:2].copy(); folded=v[:,2]<0
    xy[folded] = (1-np.abs(xy[folded,::-1]))*np.where(xy[folded]>=0,1,-1)
    return np.rint(np.clip(xy,-1,1)*32767).astype('<i2')


def repair(asset, ids, scale):
    result={}
    for id in ids:
        vertices,indices,materials = asset.geometry(id)
        if not np.array_equal(indices,np.arange(len(vertices),dtype=np.uint32)):
            raise ValueError('coverage calibration requires deindexed triangles')
        p=vertices[:,:3].astype(np.float64).reshape(-1,3,3)
        centers=p.mean(axis=1,keepdims=True)
        leaf=np.array([bool(asset.materials[int(m)][13]&5) for m in materials[::3]])
        if getattr(asset, 'bamboo_chain', False):
            # The upper-left atlas quadrant is the whole-shoot projection.
            # Keep retained L2 triangles and all culm attachment points fixed.
            leaf &= vertices[:,3].reshape(-1,3).max(axis=1) < .51
        fern = getattr(asset, 'fern_ribbons', False) and id > 0
        if fern:
            # Opaque rachis ribbons occupy the last atlas cell. Keep seams welded.
            uv = vertices[:,3:5].reshape(-1,3,2)
            leaf &= ~((uv[:,:,0] > .93) & (uv[:,:,1] < .07)).all(axis=1)
        paired = fern or getattr(asset, 'paired_cards', False)
        if paired:
            ids = np.flatnonzero(leaf)
            if len(ids)%2 or not np.array_equal(ids[1::2], ids[::2]+1):
                raise ValueError('authored card triangles must remain consecutive pairs')
            # One rectangle center for both triangles. Independent triangle
            # growth tears the shared diagonal and duplicates pieces of leaves.
            first, second = ids[::2], ids[1::2]
            center = (p[first,0]+p[first,1]+p[first,2]+p[second,2])/4
            centers[first,0] = center
            centers[second,0] = center
        grown=p.copy(); grown[leaf]=centers[leaf]+(p[leaf]-centers[leaf])*scale
        if paired and getattr(asset, 'preserve_twig_length', False):
            # In crossed sprays, V follows the shoot. Widen along the local
            # U edge instead of moving the base behind its attachment point.
            # Use a scalar in the card frame so the authored length survives
            # even for tilted shoots. The normal area search fits the width.
            half_width = (p[first, 1] - p[first, 0]) * .5
            offset = half_width * (np.prod(scale)**(2/3) - 1)
            grown[first] = p[first] + offset[:, None, :] * np.array([-1, 1, 1])[None, :, None]
            grown[second] = p[second] + offset[:, None, :] * np.array([-1, 1, -1])[None, :, None]
        maximum = getattr(asset, 'max_leaf_edge', None)
        if maximum is not None and not fern:
            tri = grown[leaf]
            edge = np.linalg.norm(tri[:,[1,2,0]]-tri,axis=2).max(axis=1)
            shrink = np.minimum(1,maximum/np.maximum(edge,1e-12))
            grown[leaf] = centers[leaf]+(tri-centers[leaf])*shrink[:,None,None]
        # Twig overrides are prototype-local and may extend below local Z=0.
        if not getattr(asset, 'beech_projections', False) or id < asset.whole_count:
            grown=np.clip(grown,np.array(asset.header.bounds_min),np.array(asset.header.bounds_max))
        result[id]=np.ascontiguousarray(grown.reshape(-1,3),dtype=np.float32)
    return result


def fit(asset, ids, reference, level=None, whole=None, tolerance=0.1, directions=DIRECTIONS):
    evaluations={}
    def evaluate(scale):
        key=tuple(float(x) for x in scale)
        if key in evaluations: return evaluations[key]
        positions=repair(asset,ids,np.array(scale))
        counts=[]; ious=[]
        for direction,ref in zip(directions,reference):
            _,mask,_=asset.draw(level or 0,whole,direction,positions=positions)
            counts.append(int(mask.sum()))
            ious.append(float((mask&ref).sum()/max(1,(mask|ref).sum())))
        ratios=np.array(counts)/np.array([m.sum() for m in reference])
        loss=float(np.max(np.abs(ratios-1)))
        evaluations[key]=(loss,counts,ious,ratios)
        return evaluations[key]
    # Monotonic area search, followed by anisotropic refinement if oblique and
    # overhead views need different compensation. No camera-facing billboards.
    low,high=0.25,2.0
    if not ids:
        loss,counts,ious,ratios=evaluate([1,1,1])
        if loss>=tolerance: raise RuntimeError(f'non-foliage LOD coverage failed: {ratios.tolist()}')
        return {},dict(scale=[1,1,1],coverage=counts,relative_difference=(ratios-1).tolist(),iou=ious)
    while evaluate([high]*3)[3].mean()<1 and high<128: high*=2
    best=np.ones(3); best_loss=evaluate(best)[0]
    for _ in range(13):
        mid=(low+high)/2; score=evaluate([mid]*3)
        if score[0]<best_loss: best=np.full(3,mid); best_loss=score[0]
        if score[3].mean()<1: low=mid
        else: high=mid
    for step in [0.3,0.18,0.1,0.05,0.025]:
        if getattr(asset, "fern_ribbons", False) and whole and best_loss < tolerance:
            break
        for _ in range(4):
            improved=False
            for axis in range(3):
                for delta in [-step,step]:
                    candidate=best.copy(); candidate[axis]*=1+delta
                    loss=evaluate(candidate)[0]
                    if loss<best_loss:
                        best=candidate; best_loss=loss; improved=True
            if not improved or best_loss<tolerance*0.65: break
        if best_loss<tolerance*0.65: break
    if best_loss>=tolerance:
        # Tied worst views can stall axis-at-a-time minimax descent. Search
        # coupled axes; aggregate error only breaks ties. Acceptance below
        # still uses the original maximum error threshold in every view.
        def objective(candidate):
            metrics=evaluate(candidate)
            return metrics[0]+.05*float(np.mean(np.abs(metrics[3]-1)))
        objective_best=objective(best)
        for step in [.18,.10,.05,.025,.0125,.006,.003]:
            for _ in range(6):
                selected=best.copy();selected_score=objective_best
                for a in range(3):
                    for b in range(a,3):
                        for sa in [-1,1]:
                            for sb in [-1,1]:
                                candidate=best.copy();candidate[a]*=1+sa*step
                                if b!=a:candidate[b]*=1+sb*step
                                score=objective(candidate)
                                if score<selected_score:selected,selected_score=candidate,score
                if selected_score>=objective_best:break
                best,objective_best=selected,selected_score
                if evaluate(best)[0]<tolerance:break
            if evaluate(best)[0]<tolerance:break
    loss,counts,ious,ratios=evaluate(best)
    if loss>=tolerance:
        raise RuntimeError(f'coverage tolerance failed: level={level} whole={whole} ratios={ratios.tolist()} scales={best.tolist()}')
    return repair(asset,ids,best),dict(scale=best.tolist(),coverage=counts,relative_difference=(ratios-1).tolist(),iou=ious)


def write_geometry(asset,id,positions,scale):
    record=list(asset.geometry_lods[id]); original,_,materials=asset.geometry(id)
    p=positions.astype(np.float64)
    displacement=float(np.linalg.norm(p-original[:,:3],axis=1).max())
    minimum=p.min(axis=0); maximum=p.max(axis=0); quant=(maximum-minimum)/65535
    raw=np.frombuffer(asset.blob,dtype=GEOMETRY_VERTEX,count=record[3],offset=asset.footer[6]+record[2]*24)
    raw['pos']=np.rint(np.divide(p-minimum,quant,out=np.zeros_like(p),where=quant>0)).clip(0,65535).astype('<u2')
    tri=p.reshape(-1,3,3); e1=tri[:,1]-tri[:,0]; e2=tri[:,2]-tri[:,0]
    n=np.cross(e1,e2); n/=np.maximum(np.linalg.norm(n,axis=1,keepdims=True),1e-20)
    uv=original[:,3:].reshape(-1,3,2).astype(float); d1=uv[:,1]-uv[:,0]; d2=uv[:,2]-uv[:,0]
    det=d1[:,0]*d2[:,1]-d1[:,1]*d2[:,0]
    tangent=(e1*d2[:,1:2]-e2*d1[:,1:2])/np.where(np.abs(det)>1e-20,det,1)[:,None]
    tangent-=n*(tangent*n).sum(axis=1,keepdims=True)
    tangent/=np.maximum(np.linalg.norm(tangent,axis=1,keepdims=True),1e-20)
    # Coverage fitting deforms foliage. Keep the authored shading frame on
    # the stationary scaffold and on the retained arrow-bamboo L2 leaves.
    leaf_material = np.array([bool(mat[13] & 5) for mat in asset.materials])
    update = leaf_material[materials]
    if getattr(asset, 'bamboo_chain', False):
        update &= original[:,3] < .51
    raw['oct'][update,:2]=np.repeat(oct_encode(n),3,axis=0)[update]
    raw['oct'][update,2:]=np.repeat(oct_encode(tangent),3,axis=0)[update]
    height=np.maximum(asset.header.bounds_max[2]-asset.header.trunk_origin[2],1e-5)
    raw['wind'][:,1]=np.rint(np.clip((p[:,2]-asset.header.trunk_origin[2])/height,0,1)*255).astype('u1')
    radial=np.linalg.norm(p[:,:2]-np.array(asset.header.trunk_origin[:2]),axis=1)
    radius=max(np.linalg.norm(np.array(asset.header.bounds_max[:2])-np.array(asset.header.bounds_min[:2]))/2,1e-5)
    handedness = raw['wind'][:,0] & 128
    handedness[update] = np.repeat(np.where(det<0,128,0).astype('u1'),3)[update]
    raw['wind'][:,0]=np.rint(np.clip(radial/radius,0,1)*127).astype('u1') | handedness
    del raw
    center=(minimum+maximum)/2
    record[6]+=displacement+float(np.linalg.norm(quant))
    record[7]=max(scale); record[8:11]=minimum; record[11:14]=quant
    record[18:22]=[*center,float(np.linalg.norm(maximum-minimum)/2)]
    asset.geometry_lods[id]=tuple(record)
    GEOMETRY_LOD.pack_into(asset.blob,asset.footer[5]+id*88,*record)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('asset',type=Path); parser.add_argument('--report',type=Path,required=True)
    parser.add_argument('--source-scene',type=Path)
    args=parser.parse_args()
    asset=AssetPreview(args.asset,args.asset.parent/'.coverage-build',writable=True)
    scene = json.loads(args.source_scene.read_text()) if args.source_scene else {}
    beech = scene.get('source') == 'SK_European_Beech_Saplings_01_A.usdz'
    asset.beech_projections = beech
    asset.fern_ribbons = scene.get('fern_ribbons', False)
    asset.paired_cards = scene.get('shrub_shoots', False) or beech or any(mesh.get('leaf_cards') for mesh in scene.get('meshes', []))
    # Legacy triangle reservoirs must not recover coverage by inventing metre-
    # scale bare leaf triangles. Intact authored twig cards use their complete
    # alpha silhouette; this cap is for the legacy fragment representation.
    asset.max_leaf_edge = 1.0 if asset.whole_count and not asset.paired_cards else None
    asset.bamboo_chain = scene.get('source', '').startswith('taiwan_arrow_bamboo_') and any(
        m['prototype_id'] < 0 and m.get('leaf_cards') for m in scene.get('meshes', []))
    asset.preserve_twig_length = (asset.paired_cards and asset.whole_count > 0 and
                                  scene.get('source', '').startswith('taiwan_bamboo_grove_'))
    reference_level = max(m[9] for m in asset.meshes)-1 if asset.bamboo_chain else 0
    sapling = beech or scene.get('source', '').startswith('taiwan_sapling_')
    directions = DIRECTIONS + [(1,0,0), (0,1,0), (1,1,0)] if sapling else DIRECTIONS
    if scene.get('shrub_shoots'):
        directions = [*directions, (1, 0, 0), (0, 1, 0), (1e-7, 0, 1)]
    if beech:
        directions = [*directions, (1e-7,0,1)]
    near_limit = .05 if sapling else .15
    whole_limit = .05 if sapling else (.055 if asset.bamboo_chain else .1)
    reference=[]
    for direction in directions:
        _,mask,_=asset.draw(reference_level,direction=direction,corrected=False)
        reference.append(mask)
    report={'reference_prototype_level':reference_level,'paired_cards':asset.paired_cards,'legacy_leaf_edge_max_m':asset.max_leaf_edge,'size':asset.size,'directions':directions,'reference_pixels':[int(m.sum()) for m in reference],'levels':[]}
    if asset.preserve_twig_length:
        report['preserve_twig_length'] = True
    print(f'coverage prototype {reference_level} {report["reference_pixels"]}',flush=True)
    repaired={}
    # Near prototype levels replaced by spray cards are compensated too, also
    # when whole-tree LODs exist (T42): a card is the front projection of a
    # 3D twig (needles in a +-50 degree V), so seen from varying angles it
    # covered 25-32% less than LOD0 in the 20-80 m range.
    jobs=[]
    for level in range(1,max(l[4] for l in asset.lods)+1):
        ids=[]
        for mesh in asset.meshes:
            source=mesh[8]+min(level,mesh[9]-1)
            if source in asset.overrides: ids.append(asset.overrides[source])
        if ids or not asset.whole_count: jobs.append((sorted(set(ids)),level,None,near_limit))
    jobs+=[([i],None,i,whole_limit) for i in range(asset.whole_count)]
    if not jobs: jobs=[([],0,None,0.15)]
    for ids,level,whole,tolerance in jobs:
        positions,metrics=fit(asset,ids,reference,level,whole,tolerance,directions)
        repaired.update({i:(p,metrics['scale']) for i,p in positions.items()})
        report['levels'].append(dict(level=level,whole=whole,**metrics))
        print(f'coverage level={level} whole={whole}: {metrics}',flush=True)
    for id,(positions,scale) in repaired.items(): write_geometry(asset,id,positions,scale)
    # Recheck quantized final data, not only the floating-point trial geometry.
    asset.geometry_cache.clear()
    previous=0.0
    for i in range(asset.whole_count):
        record=list(asset.geometry_lods[i]); record[6]=max(record[6],previous); previous=record[6]
        asset.geometry_lods[i]=tuple(record); GEOMETRY_LOD.pack_into(asset.blob,asset.footer[5]+i*88,*record)
    if asset.whole_count:
        footer=list(asset.footer); footer[8]=asset.geometry_lods[0][6]
        FOOTER.pack_into(asset.blob,len(asset.blob)-64,*footer)
    for item in report['levels']:
        final=[]
        for direction,ref in zip(directions,reference):
            _,mask,_=asset.draw(item['level'] or 0,item['whole'],direction)
            final.append(int(mask.sum()))
        relative=(np.array(final)/np.array(report['reference_pixels'])-1).tolist()
        limit=whole_limit if item['whole'] is not None else near_limit
        if max(abs(x) for x in relative)>=limit: raise RuntimeError(f'quantized coverage failed: {relative}')
        item['coverage']=final; item['relative_difference']=relative
    asset.blob.flush(); os.fsync(asset.file.fileno()); asset.close()
    args.report.write_text(json.dumps(report,indent=2)+'\n')


if __name__=='__main__': main()
