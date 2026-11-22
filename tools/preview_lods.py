#!/usr/bin/env python3
"""Rasterize LOD0, an intermediate LOD, and the lowest LOD from a .fasset.

The preview uses the quantized positions/UVs in the baked file and source
BC7 mip payloads. All PointInstancer transforms are rendered, without expanding
the asset into a second geometry array. Requires NumPy, Pillow and a C compiler.
"""

from __future__ import annotations

import argparse
import ctypes
import json
import math
import subprocess
import numpy as np
import mmap
from pathlib import Path
import struct

from PIL import Image, ImageDraw


class Header(ctypes.LittleEndianStructure):
    _fields_ = [
        ("magic", ctypes.c_char * 8), ("version", ctypes.c_uint32), ("header_bytes", ctypes.c_uint32), ("file_bytes", ctypes.c_uint64),
        ("input_hash", ctypes.c_ubyte * 32), ("bounds_min", ctypes.c_float * 3), ("bounds_max", ctypes.c_float * 3),
        ("bounding_sphere", ctypes.c_float * 4), ("trunk_origin", ctypes.c_float * 3), ("position_scale", ctypes.c_float * 3),
        ("uv_min", ctypes.c_float * 2), ("uv_scale", ctypes.c_float * 2), ("flags", ctypes.c_uint32), ("reserved0", ctypes.c_uint32),
        ("vertex_count", ctypes.c_uint32), ("index_count", ctypes.c_uint32), ("material_count", ctypes.c_uint32),
        ("lod_count", ctypes.c_uint32), ("mesh_count", ctypes.c_uint32), ("cluster_count", ctypes.c_uint32),
        ("cluster_vertex_count", ctypes.c_uint32), ("cluster_triangle_byte_count", ctypes.c_uint32),
        ("prototype_count", ctypes.c_uint32), ("instance_count", ctypes.c_uint32), ("texture_count", ctypes.c_uint32),
        ("mip_count", ctypes.c_uint32), ("string_byte_count", ctypes.c_uint32), ("reserved1", ctypes.c_uint32),
        ("vertex_offset", ctypes.c_uint64), ("index_offset", ctypes.c_uint64), ("material_offset", ctypes.c_uint64),
        ("lod_offset", ctypes.c_uint64), ("mesh_offset", ctypes.c_uint64), ("cluster_offset", ctypes.c_uint64),
        ("cluster_vertex_offset", ctypes.c_uint64), ("cluster_triangle_offset", ctypes.c_uint64),
        ("prototype_offset", ctypes.c_uint64), ("instance_offset", ctypes.c_uint64), ("texture_offset", ctypes.c_uint64),
        ("mip_offset", ctypes.c_uint64), ("string_offset", ctypes.c_uint64), ("texture_data_offset", ctypes.c_uint64),
    ]


MATERIAL = struct.Struct("<2I4f4f4I")
MESH = struct.Struct("<12I10f")
LOD = struct.Struct("<5If")
INSTANCE = struct.Struct("<2I16f")
PROTOTYPE = struct.Struct("<6I")
VERTEX = struct.Struct("<3H2h2h2H2B")


def read_table(blob, offset, count, record):
    if offset < ctypes.sizeof(Header) or count * record.size > len(blob) - offset:
        raise ValueError("table exceeds asset file")
    return [record.unpack_from(blob, offset + index * record.size) for index in range(count)]

FOOTER = struct.Struct('<8s4I3QfIQ')
GEOMETRY_LOD = struct.Struct('<6I16f')
PACKED = np.dtype([('pos','<u2',3),('oct','<i2',4),('uv','<u2',2),('wind','u1',2)])
GEOMETRY_VERTEX = np.dtype(PACKED.descr + [('material','<u4')])
DIRECTIONS = [(0.7,-0.7,0.6),(-0.8,-0.2,0.3),(0.3,0.2,1.0)]


class AssetPreview:
    def __init__(self, path, directory, size=640, writable=False):
        self.file = Path(path).open('r+b' if writable else 'rb')
        self.blob = mmap.mmap(self.file.fileno(),0,access=mmap.ACCESS_WRITE if writable else mmap.ACCESS_READ)
        self.header = h = Header.from_buffer_copy(self.blob[:312])
        if bytes(self.blob[:8]) != b'FOREST\0\0' or h.version not in (1,2) or h.file_bytes != len(self.blob) or h.header_bytes != 312:
            raise ValueError('invalid asset header')
        self.size = size
        self.materials = read_table(self.blob,h.material_offset,h.material_count,MATERIAL)
        self.meshes = read_table(self.blob,h.mesh_offset,h.mesh_count,MESH)
        self.lods = read_table(self.blob,h.lod_offset,h.lod_count,LOD)
        self.instances = read_table(self.blob,h.instance_offset,h.instance_count,INSTANCE)
        self.footer = FOOTER.unpack_from(self.blob,len(self.blob)-64) if h.version == 2 else None
        self.geometry_lods = read_table(self.blob,self.footer[5],self.footer[1],GEOMETRY_LOD) if self.footer else []
        self.whole_count = self.footer[2] if self.footer else 0
        self.overrides = {r[0]:i for i,r in enumerate(self.geometry_lods) if r[0] != 0xFFFFFFFF}
        textures = read_table(self.blob,h.texture_offset,h.texture_count,struct.Struct('<8I'))
        mips = read_table(self.blob,h.mip_offset,h.mip_count,struct.Struct('<2IQ2I'))
        self.images = {}
        for mat in self.materials:
            tex = mat[10]
            if tex in self.images: continue
            if tex == 0xFFFFFFFF:
                self.images[tex] = np.full((1,1,4),255,dtype=np.uint8); continue
            t = textures[tex]; w,ht,off,length,_ = mips[t[6]]
            if t[2] != 1 or off+length > len(self.blob) or length != ((w+3)//4)*((ht+3)//4)*16:
                raise ValueError('invalid BC7 base color')
            self.images[tex] = np.ascontiguousarray(Image.frombytes('RGBA',(w,ht),self.blob[off:off+length],'bcn',(7,'BC7')))
        directory = Path(directory); directory.mkdir(parents=True,exist_ok=True)
        # Each concurrent bake uses a distinct output directory/library name.
        library = directory / (Path(path).name+'.raster.so')
        subprocess.run(['cc','-shared','-fPIC','-O3',str(Path(__file__).with_name('preview_raster.c')),'-lm','-o',str(library)],check=True)
        self.render = ctypes.CDLL(str(library.resolve())).forest_preview
        ptr = ctypes.c_void_p
        self.render.argtypes = [ptr,ptr,ctypes.c_size_t,ptr,ctypes.c_size_t,ptr,ctypes.c_int,ptr,ptr,ptr,ctypes.c_int,ctypes.c_int,ptr,ctypes.c_float]
        self.render.restype = None
        self.identity = np.eye(4,dtype=np.float32).reshape(1,16)
        self.legacy_cache = {}
        self.geometry_cache = {}

    def close(self):
        self.blob.close(); self.file.close()

    def camera(self, direction):
        h = self.header; size = self.size
        center = (np.array(h.bounds_min)+np.array(h.bounds_max))/2
        direction = np.array(direction,dtype=float); direction /= np.linalg.norm(direction)
        right = np.cross(direction,[0,0,1]); right /= np.linalg.norm(right)
        up = np.cross(right,direction)
        corners = np.array([[x,y,z] for x in [h.bounds_min[0],h.bounds_max[0]] for y in [h.bounds_min[1],h.bounds_max[1]] for z in [h.bounds_min[2],h.bounds_max[2]]])-center
        projected = corners @ np.array([right,up]).T
        scale = min((size-28)/max(np.ptp(projected[:,0]),1e-6),(size-52)/max(np.ptp(projected[:,1]),1e-6))
        return np.array([*center,*right,*up,*direction,size/2,size/2+12,0,scale],dtype=np.float32)

    def geometry(self, id):
        if id in self.geometry_cache: return self.geometry_cache[id]
        r = self.geometry_lods[id]
        raw = np.frombuffer(self.blob,dtype=GEOMETRY_VERTEX,count=r[3],offset=self.footer[6]+r[2]*24)
        vertices = np.empty((r[3],5),dtype=np.float32)
        vertices[:,:3] = raw['pos']*np.array(r[11:14])+np.array(r[8:11])
        vertices[:,3:] = raw['uv']*np.array(r[16:18])+np.array(r[14:16])
        materials = raw['material'].copy(); del raw
        indices = np.frombuffer(self.blob,dtype='<u4',count=r[5],offset=self.footer[7]+r[4]*4).copy()
        if len(indices) == 0 or indices.min() < r[2] or indices.max() >= r[2]+r[3]: raise ValueError('v2 indices out of bounds')
        indices -= r[2]
        self.geometry_cache[id] = (vertices,indices,materials)
        return self.geometry_cache[id]

    def legacy(self, mesh_id, level):
        mesh = self.meshes[mesh_id]; lod_id = mesh[8]+min(level,mesh[9]-1)
        key = (mesh_id,lod_id)
        if key in self.legacy_cache: return self.legacy_cache[key]
        lod = self.lods[lod_id]
        raw = np.frombuffer(self.blob,dtype=PACKED,count=mesh[3],offset=self.header.vertex_offset+mesh[2]*20)
        vertices = np.empty((mesh[3],5),dtype=np.float32)
        vertices[:,:3] = raw['pos']*np.array(mesh[15:18])+np.array(mesh[12:15])
        vertices[:,3:] = raw['uv']*np.array(mesh[20:22])+np.array(mesh[18:20]); del raw
        indices = np.frombuffer(self.blob,dtype='<u4',count=lod[2],offset=self.header.index_offset+lod[1]*4).copy()
        if len(indices) and (indices.min()<mesh[2] or indices.max()>=mesh[2]+mesh[3]): raise ValueError('legacy indices out of bounds')
        indices -= mesh[2]
        transforms = self.identity if mesh[7] == 0xFFFFFFFF else np.array([i[2:] for i in self.instances if i[0]==mesh[7]],dtype=np.float32).reshape(-1,16)
        self.legacy_cache[key] = (vertices,indices,transforms,mesh[6])
        return self.legacy_cache[key]

    def draw(self, level=0, whole=None, direction=DIRECTIONS[0], corrected=True, positions=None, camera=None):
        rgb = np.full((self.size,self.size,3),[20,31,27],dtype=np.uint8)
        depth = np.full((self.size,self.size),-np.inf,dtype=np.float32)
        camera = self.camera(direction) if camera is None else camera; faces = 0
        def submit(vertices,indices,transforms,material_id):
            nonlocal faces
            mat = self.materials[material_id]; image = self.images[mat[10]]; factor = np.array(mat[2:6],dtype=np.float32)
            self.render(vertices.ctypes.data,indices.ctypes.data,len(indices),transforms.ctypes.data,len(transforms),camera.ctypes.data,self.size,rgb.ctypes.data,depth.ctypes.data,image.ctypes.data,image.shape[1],image.shape[0],factor.ctypes.data,mat[8])
            faces += len(indices)//3*len(transforms)
        def geometry(id, transforms=None):
            transforms = self.identity if transforms is None else transforms
            vertices,indices,materials = self.geometry(id)
            if positions is not None and id in positions:
                vertices = vertices.copy(); vertices[:,:3] = positions[id]
            triangle_mats = materials[indices.reshape(-1,3)[:,0]]
            for material in np.unique(triangle_mats):
                selected = np.ascontiguousarray(indices.reshape(-1,3)[triangle_mats==material].flatten())
                submit(vertices,selected,transforms,int(material))
        if whole is not None:
            geometry(whole)
        else:
            for mesh_id,mesh in enumerate(self.meshes):
                lod_id = mesh[8]+min(level,mesh[9]-1)
                # Prototype overrides are prototype-local: draw once per instance.
                if corrected and lod_id in self.overrides: geometry(self.overrides[lod_id],self.legacy(mesh_id,level)[2])
                else: submit(*self.legacy(mesh_id,level))
        return Image.fromarray(rgb),np.isfinite(depth),faces


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('asset',type=Path); parser.add_argument('--out',type=Path,required=True)
    parser.add_argument('--size',type=int,default=640)
    parser.add_argument('--endpoints',action='store_true',help='Show textured LOD0 and the coarsest runtime LOD side by side')
    parser.add_argument('--tree-review',action='store_true',help='LOD0, middle whole-tree LOD and coarsest whole-tree LOD')
    parser.add_argument('--views',nargs='+',choices=['oblique','side','top','below'],default=['oblique'])
    args = parser.parse_args()
    if not 32 <= args.size <= 4096: raise ValueError('size must be 32..4096')
    asset = AssetPreview(args.asset,args.out.parent,args.size)
    height = float(asset.header.bounds_max[2] - asset.header.bounds_min[2])
    maximum = max(l[4] for l in asset.lods)
    modes = [('LOD0',0,None),('near mid',maximum//2,None),('near lowest',maximum,None)]
    modes += [(f'whole {i}',0,i) for i in range(asset.whole_count)]
    if args.endpoints:
        modes = [modes[0], modes[-1]]
    if args.tree_review:
        modes = [('LOD0',0,None)] + ([(f'whole {asset.whole_count//2}',0,asset.whole_count//2),
                                      (f'whole {asset.whole_count-1}',0,asset.whole_count-1)]
                                     if asset.whole_count else [('middle',maximum//2,None),('coarsest',maximum,None)])
    directions = {'oblique':DIRECTIONS[0], 'side':(.7,-.7,.025),
                  'top':(.00001,-.00001,1), 'below':(.7,-.7,-.65)}
    jobs = [(view,label,level,whole) for view in args.views for label,level,whole in modes]
    panels=[]; report=[]; references={}
    for view,label,level,whole in jobs:
        panel,mask,faces = asset.draw(level,whole,directions[view])
        reference=references.get(view)
        label=view+' '+label
        covered=int(mask.sum()); reference=reference or max(covered,1); references[view]=reference
        item={'label':label,'expanded_triangles':faces,'covered_pixels':covered,'relative_difference':covered/reference-1}
        item['native_height_m'] = height
        if whole is not None:
            vertices, indices, materials = asset.geometry(whole)
            triangles = vertices[:, :3][indices.reshape(-1, 3)]
            leaf = np.array([bool(asset.materials[int(m)][13] & 5)
                             for m in materials[indices.reshape(-1, 3)[:, 0]]])
            edges = np.linalg.norm(triangles[:, [1, 2, 0]] - triangles, axis=2).max(axis=1)
            item['max_leaf_triangle_edge_m'] = float(edges[leaf].max()) if leaf.any() else 0.0
            item['leaf_triangles_over_0_6m'] = int((edges[leaf] > 0.6).sum())
        report.append(item); print(item,flush=True)
        draw=ImageDraw.Draw(panel); draw.rectangle((0,0,args.size,24),fill=(8,13,12))
        draw.text((8,6),f'{label} | {faces:,} tri | {covered:,} px ({covered/reference-1:+.1%})',fill=(238,236,215))
        panels.append(panel)
    columns=min(4,len(modes)); rows=math.ceil(len(panels)/columns)
    output=Image.new('RGB',(args.size*columns,args.size*rows),(20,31,27))
    for i,panel in enumerate(panels): output.paste(panel,((i%columns)*args.size,(i//columns)*args.size))
    output.save(args.out); args.out.with_suffix('.json').write_text(json.dumps(report,indent=2)+'\n')
    asset.close()


if __name__=='__main__': main()


