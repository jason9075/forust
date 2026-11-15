#!/usr/bin/env python3
"""Offline T13 leaf optics packing, using the existing USD baker/BC7 encoder.

Run tools/capped -- python3 assets/foliage/pack_optics.py after forest-bake.
ORM alpha carries transmission; TextureRecord.flags carries versioned underside
RGB multipliers (UNORM / 100). No geometry, source hash, format or voxel changes.
Runtime reads only baked data. Temporary USD/PNG encoder inputs stay under out/.
The T12 underside is a constant linear RGB ratio of the front image, so this
stores its independent colour exactly to 1%, without another shader texture tap.
"""
import argparse,hashlib,json,mmap,os,shutil,struct,subprocess,sys,tomllib,zipfile
from pathlib import Path
import numpy as np
from PIL import Image
from pxr import Sdf,Usd,UsdShade,UsdGeom
ROOT=Path(__file__).resolve().parents[2];sys.path.insert(0,str(ROOT/'tools'))
import gen_tree as gt
from prepare_tree_bark import linear
from preview_lods import Header,MATERIAL,read_table
TEX=struct.Struct('<8I');MIP=struct.Struct('<2IQ2I')
OPTICS=0x81000000


def image(z,path):
    import io
    return Image.open(io.BytesIO(z.read(str(path)))).copy()


def source_optics(path,groups,directory):
    stage=Usd.Stage.Open(str(path));result={}
    with zipfile.ZipFile(path) as z:
        for prim in stage.Traverse():
            if not prim.IsA(UsdShade.Material):continue
            shader=UsdShade.Shader.Get(stage,str(prim.GetPath())+'/Surface')
            transmission=shader.GetInput('forest:transmission') if shader else None
            if not transmission:continue
            transpath=transmission.Get().path
            rough=UsdShade.Shader.Get(stage,str(prim.GetPath())+'/Roughness').GetInput('file').Get().path
            raw_t=z.read(transpath);raw_r=z.read(rough)
            key=hashlib.sha256(raw_t+raw_r).hexdigest()[:16]
            if key not in groups:
                r=np.asarray(image(z,rough).convert('L'));t=np.asarray(image(z,transpath).convert('L'))
                packed=np.stack([np.full_like(r,255),r,np.zeros_like(r),t],axis=-1)
                png=directory/(key+'.png');Image.fromarray(packed).save(png)
                stage2=Usd.Stage.CreateInMemory();root=UsdGeom.Xform.Define(stage2,'/Data');stage2.SetDefaultPrim(root.GetPrim())
                mat=gt.material(stage2,'OpticalData',{'base_color':png.name},(1,1,1),.8)
                g=gt.Geometry();g.points=[(0,0,0),(1,0,0),(1,1,0),(0,1,0)];g.normals=[(0,0,1)]*4;g.uvs=[(0,0),(1,0),(1,1),(0,1)];g.indices=[0,1,2,0,2,3];g.mesh(stage2,'/Data/Quad',mat)
                UsdGeom.SetStageUpAxis(stage2,'Z');UsdGeom.SetStageMetersPerUnit(stage2,1)
                usd=directory/(key+'.usda');stage2.GetRootLayer().Export(str(usd));gt.deterministic_package(usd,usd.with_suffix('.usdz'))
                groups[key]=key
            ratio=np.ones(3)
            back=shader.GetInput('forest:backColor')
            if back:
                basepath=UsdShade.Shader.Get(stage,str(prim.GetPath())+'/BaseColor').GetInput('file').Get().path
                front=np.asarray(image(z,basepath).convert('RGBA'));rear=np.asarray(image(z,back.Get().path).convert('RGB'))
                a=linear(front[:,:,:3]/255.);b=linear(rear/255.);valid=(front[:,:,3]>230)&(a.min(axis=2)>.002)
                ratio=np.median(b[valid]/a[valid],axis=0)
            values=np.rint(np.clip(ratio,.01,2.55)*100).astype(int)
            flags=OPTICS|int(values[0])|int(values[1])<<8|int(values[2])<<16
            result[prim.GetName()]=(key,flags)
    return result


def tables(blob):
    h=Header.from_buffer_copy(blob[:312]);return h,read_table(blob,h.material_offset,h.material_count,MATERIAL),read_table(blob,h.texture_offset,h.texture_count,TEX),read_table(blob,h.mip_offset,h.mip_count,MIP)


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--baked',type=Path,default=ROOT/'baked');p.add_argument('--out',type=Path,default=ROOT/'out/t13/optics');p.add_argument('--manifest',type=Path,default=ROOT/'assets/forest.toml');a=p.parse_args()
    directory=a.out/'source';directory.mkdir(parents=True,exist_ok=True);data=tomllib.loads(a.manifest.read_text());library=Path(data['library_root']).expanduser()
    groups={};mapping={}
    for entry in data['assets']:
        source=library/entry['source']
        if '/assets/close/' in str(source) or '/assets/attachments/' in str(source):mapping[entry['id']]=source_optics(source,groups,directory)
    manifest='schema = 1\nlibrary_root = '+json.dumps(str(directory.resolve()))+'\n'
    for key in groups:manifest+=f'\n[[assets]]\nid="{key}"\nname="OpticalData"\nsource="{key}.usdz"\nkind="data"\nlayer="groundcover"\ndensity_per_m2=0.0\ncatalog_faces=2\n'
    (a.out/'encoder.toml').write_text(manifest)
    subprocess.run([str(ROOT/'tools/capped'),'--',str(ROOT/'target/release/forest-bake'),'bake','--manifest',str(a.out/'encoder.toml'),'--out',str(a.out/'encoded')],check=True)
    report=[]
    for name,optics in mapping.items():
        if not optics:continue
        path=a.baked/(name+'.fasset');tmp=path.with_suffix('.optics-tmp');shutil.copyfile(path,tmp)
        with tmp.open('r+b') as f,mmap.mmap(f.fileno(),0) as blob:
            h,materials,textures,mips=tables(blob);count=0
            for m in materials:
                mname=blob[h.string_offset+m[0]:h.string_offset+m[0]+m[1]].decode()
                if mname not in optics:continue
                key,flags=optics[mname];texture_id=m[12];target=textures[texture_id]
                with (a.out/'encoded'/(key+'.fasset')).open('rb') as source,mmap.mmap(source.fileno(),0,access=mmap.ACCESS_READ) as encoded:
                    eh,em,et,ep=tables(encoded);src=et[em[0][10]]
                    assert target[4:8]==src[4:8] or (target[4:6]==src[4:6] and target[7]==src[7])
                    for old,new in zip(mips[target[6]:target[6]+target[7]],ep[src[6]:src[6]+src[7]]):
                        assert old[:2]==new[:2] and old[3]==new[3]
                        blob[old[2]:old[2]+old[3]]=encoded[new[2]:new[2]+new[3]]
                struct.pack_into('<I',blob,h.texture_offset+texture_id*32+12,flags);count+=1
            blob.flush();os.fsync(f.fileno())
        os.replace(tmp,path);report.append({'id':name,'materials':count})
    (a.out/'packing.json').write_text(json.dumps(report,indent=2)+'\n');print('Packed',sum(r['materials'] for r in report),'materials in',len(report),'assets')


if __name__=='__main__':main()
