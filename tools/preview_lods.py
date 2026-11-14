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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('asset', type=Path)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--size', type=int, default=640)
    args = parser.parse_args()
    if not 32 <= args.size <= 4096:
        raise ValueError('size must be 32..4096')
    args.out.parent.mkdir(parents=True, exist_ok=True)
    library = args.out.parent / 'preview_raster.so'
    subprocess.run(['cc', '-shared', '-fPIC', '-O3', str(Path(__file__).with_name('preview_raster.c')), '-lm', '-o', str(library)], check=True)
    render = ctypes.CDLL(str(library.resolve())).forest_preview
    ptr = ctypes.c_void_p
    render.argtypes = [ptr, ptr, ctypes.c_size_t, ptr, ctypes.c_size_t, ptr, ctypes.c_int, ptr, ptr, ptr, ctypes.c_int, ctypes.c_int, ptr, ctypes.c_float]
    render.restype = None
    with args.asset.open('rb') as file, mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as blob:
        header = Header.from_buffer_copy(blob[:ctypes.sizeof(Header)])
        if ctypes.sizeof(Header) != 312 or bytes(blob[:8]) != b'FOREST\0\0' or header.version != 1 or header.file_bytes != len(blob) or header.header_bytes != 312:
            raise ValueError('invalid asset header')
        materials = read_table(blob, header.material_offset, header.material_count, MATERIAL)
        meshes = read_table(blob, header.mesh_offset, header.mesh_count, MESH)
        lods = read_table(blob, header.lod_offset, header.lod_count, LOD)
        instances = read_table(blob, header.instance_offset, header.instance_count, INSTANCE)
        textures = read_table(blob, header.texture_offset, header.texture_count, struct.Struct('<8I'))
        mips = read_table(blob, header.mip_offset, header.mip_count, struct.Struct('<2IQ2I'))
        if header.vertex_count * VERTEX.size > len(blob) - header.vertex_offset:
            raise ValueError('vertex stream exceeds file')
        if header.index_count * 4 > len(blob) - header.index_offset:
            raise ValueError('index stream exceeds file')
        images = {}
        for material in materials:
            texture_id = material[10]
            if texture_id in images:
                continue
            if texture_id == 0xFFFFFFFF:
                images[texture_id] = np.full((1, 1, 4), 255, dtype=np.uint8)
                continue
            texture = textures[texture_id]
            if texture[2] != 1:
                raise ValueError('base color must be BC7')
            mip = mips[texture[6]]
            width, height, offset, length, _ = mip
            if offset < header.texture_data_offset or length != ((width+3)//4)*((height+3)//4)*16 or offset + length > len(blob):
                raise ValueError('invalid BC7 payload')
            image = Image.frombytes('RGBA', (width, height), blob[offset:offset+length], 'bcn', (7, 'BC7'))
            images[texture_id] = np.ascontiguousarray(image)

        center = (np.array(header.bounds_min) + np.array(header.bounds_max)) / 2
        direction = np.array([0.7, -0.7, 0.6]); direction /= np.linalg.norm(direction)
        right = np.cross(direction, [0, 0, 1]); right /= np.linalg.norm(right)
        up = np.cross(right, direction)
        corners = np.array([[x,y,z] for x in [header.bounds_min[0],header.bounds_max[0]] for y in [header.bounds_min[1],header.bounds_max[1]] for z in [header.bounds_min[2],header.bounds_max[2]]]) - center
        projected = corners @ np.array([right, up]).T
        scale = min((args.size-28)/np.ptp(projected[:,0]), (args.size-52)/np.ptp(projected[:,1]))
        camera = np.array([*center, *right, *up, *direction, args.size/2, args.size/2+12, 0, scale], dtype=np.float32)
        max_level = max(lod[4] for lod in lods)
        panels = []
        report = []
        for level in [0, max_level//2, max_level]:
            rgb = np.full((args.size,args.size,3), [20,31,27], dtype=np.uint8)
            depth = np.full((args.size,args.size), -np.inf, dtype=np.float32)
            faces = 0
            for mesh_id, mesh in enumerate(meshes):
                first_vertex, count, material_id, proto_id = mesh[2], mesh[3], mesh[6], mesh[7]
                chain = lods[mesh[8]:mesh[8]+mesh[9]]
                lod = chain[min(level, len(chain)-1)]
                indices = np.frombuffer(blob, dtype='<u4', count=lod[2], offset=header.index_offset+lod[1]*4).copy()
                if len(indices) and (indices.min() < first_vertex or indices.max() >= first_vertex + count):
                    raise ValueError('LOD references another mesh')
                indices -= first_vertex
                raw = np.frombuffer(blob, dtype=np.dtype([('pos','<u2',3), ('oct','<i2',4), ('uv','<u2',2), ('wind','u1',2)]), count=count, offset=header.vertex_offset+first_vertex*20)
                vertices = np.empty((count,5), dtype=np.float32)
                vertices[:,:3] = raw['pos'] * np.array(mesh[15:18]) + np.array(mesh[12:15])
                vertices[:,3:] = raw['uv'] * np.array(mesh[20:22]) + np.array(mesh[18:20])
                del raw
                if not np.isfinite(vertices).all():
                    raise ValueError('invalid position/UV')
                transforms = np.array([np.eye(4).flatten()] if proto_id == 0xFFFFFFFF else [item[2:] for item in instances if item[0] == proto_id], dtype=np.float32).reshape(-1,16)
                material = materials[material_id]
                image = images[material[10]]
                factor = np.array(material[2:6], dtype=np.float32)
                render(vertices.ctypes.data, indices.ctypes.data, len(indices), transforms.ctypes.data, len(transforms), camera.ctypes.data, args.size, rgb.ctypes.data, depth.ctypes.data, image.ctypes.data, image.shape[1], image.shape[0], factor.ctypes.data, material[8])
                faces += len(indices)//3 * len(transforms)
                del indices
            coverage = int(np.isfinite(depth).sum())
            if coverage == 0:
                raise ValueError('empty render')
            panel = Image.fromarray(rgb)
            draw = ImageDraw.Draw(panel)
            draw.rectangle((0,0,args.size,24), fill=(8,13,12))
            draw.text((8,6), f'LOD {level} | {faces:,} triangles | {coverage:,} pixels', fill=(238,236,215))
            panels.append(panel)
            report.append({'level':level,'expanded_triangles':faces,'covered_pixels':coverage})
            print(report[-1], flush=True)
        output = Image.new('RGB',(args.size*3,args.size))
        for index,panel in enumerate(panels):
            output.paste(panel,(index*args.size,0))
        output.save(args.out)
        args.out.with_suffix('.json').write_text(json.dumps(report,indent=2)+'\n')
        print(f'saved {args.out}')


if __name__ == '__main__':
    main()


