#!/usr/bin/env python3
"""Audit every canopy-tree bark material from actual BC7 mip0, one mmap at a time.
Run through tools/capped. Both texture and material-factor linear Y must be <=.25.
Untextured materials use their linear factor, not a fictitious white texture.
"""
import argparse,json,mmap,struct,sys,tomllib
from pathlib import Path
import numpy as np
from PIL import Image
sys.path.insert(0,str(Path(__file__).resolve().parents[2]/'tools'))
from preview_lods import Header,MATERIAL,read_table
from prepare_tree_bark import linear


def audit(manifest,baked):
    rows=[]
    for entry in tomllib.loads(manifest.read_text())['assets']:
        if entry['layer']!='tree':continue
        found=0
        with (baked/(entry['id']+'.fasset')).open('rb') as f:
            with mmap.mmap(f.fileno(),0,access=mmap.ACCESS_READ) as blob:
                h=Header.from_buffer_copy(blob[:312])
                textures=read_table(blob,h.texture_offset,h.texture_count,struct.Struct('<8I'))
                mips=read_table(blob,h.mip_offset,h.mip_count,struct.Struct('<2IQ2I'))
                for i,mat in enumerate(read_table(blob,h.material_offset,h.material_count,MATERIAL)):
                    if mat[13]&5:continue
                    found+=1
                    name=blob[h.string_offset+mat[0]:h.string_offset+mat[0]+mat[1]].decode()
                    raw=None
                    if mat[10]==0xffffffff:
                        rgb=np.ones((1,1,3),dtype=np.float32)
                    else:
                        tex=textures[mat[10]]
                        assert tex[2]==1,'bark base colour must be BC7 RGBA, uploaded as sRGB'
                        w,ht,offset,length,_=mips[tex[6]]
                        image=Image.frombytes('RGBA',(w,ht),blob[offset:offset+length],'bcn',(7,'BC7'))
                        rgb=linear(np.asarray(image)[:,:,:3].astype(np.float32)/255)
                        raw=float((rgb@np.array([.2126,.7152,.0722])).mean())
                    effective=float(((rgb*np.array(mat[2:5]))@np.array([.2126,.7152,.0722])).mean())
                    rows.append(dict(id=entry['id'],material=name,material_index=i,texture_y=raw,material_y=effective))
        assert found,entry['id']+' has no audited bark material'
    return rows


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--manifest',type=Path,default=Path('assets/forest.toml'))
    p.add_argument('--baked',type=Path,default=Path('baked'))
    p.add_argument('--out',type=Path,default=Path('out/t15/bark-audit.json'))
    a=p.parse_args();rows=audit(a.manifest,a.baked)
    bad=[r for r in rows if r['material_y']>.25 or r['texture_y'] is not None and r['texture_y']>.25]
    a.out.parent.mkdir(parents=True,exist_ok=True);a.out.write_text(json.dumps(dict(limit=.25,materials=rows,failures=bad),indent=2)+'\n')
    print(len(rows),'bark materials;',len(bad),'failures; max material Y',max(r['material_y'] for r in rows))
    assert not bad,bad
