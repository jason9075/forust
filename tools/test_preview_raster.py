"""Match the USD UV conversion performed by the runtime CPU loader."""
import ctypes
from pathlib import Path
import subprocess
import tempfile
import unittest

import numpy as np


class RasterUvTests(unittest.TestCase):
    def test_usd_v_up_matches_runtime_cpu_unpack_and_png_rows(self):
        with tempfile.TemporaryDirectory() as directory:
            library = Path(directory) / 'raster.so'
            subprocess.run(['cc', '-shared', '-fPIC', '-O2', str(Path(__file__).with_name('preview_raster.c')), '-lm', '-o', str(library)], check=True)
            render = ctypes.CDLL(str(library)).forest_preview
            ptr = ctypes.c_void_p
            render.argtypes = [ptr,ptr,ctypes.c_size_t,ptr,ctypes.c_size_t,ptr,ctypes.c_int,ptr,ptr,ptr,ctypes.c_int,ctypes.c_int,ptr,ctypes.c_float]
            points = np.array([[-1,-1,1,.25,.875],[1,-1,1,.25,.875],[0,1,1,.25,.875]], dtype=np.float32)
            indices = np.array([0,1,2], dtype=np.uint32)
            transforms = np.eye(4,dtype=np.float32)
            camera = np.array([0,0,0,1,0,0,0,1,0,0,0,1,32,38,0,15],dtype=np.float32)
            rgb = np.zeros((64,64,3),dtype=np.uint8)
            depth = np.full((64,64),-np.inf,dtype=np.float32)
            texture = np.array([[[255,0,0,255]],[[0,0,255,255]]],dtype=np.uint8)
            factor = np.ones(4,dtype=np.float32)
            render(points.ctypes.data,indices.ctypes.data,3,transforms.ctypes.data,1,camera.ctypes.data,64,rgb.ctypes.data,depth.ctypes.data,texture.ctypes.data,1,2,factor.ctypes.data,.5)
            covered = rgb[np.isfinite(depth)]
            self.assertGreater(len(covered),50)
            self.assertTrue(np.all(covered == [255,0,0]))


if __name__ == '__main__':
    unittest.main()
