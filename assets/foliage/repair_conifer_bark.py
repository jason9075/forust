#!/usr/bin/env python3
"""Calibrate hemlock-family grey-brown bark, preserve luminance fissures and native size.
Updates the self-contained USDZ textures; rebake printed subset afterwards.
"""
import json,tempfile,zipfile,shutil,tomllib
from pathlib import Path
import numpy as np
from PIL import Image
from pxr import UsdUtils,Sdf
import sys
sys.path.insert(0,str(Path(__file__).resolve().parents[2]/'tools'))
from prepare_tree_bark import linear,srgb

root=Path(__file__).resolve().parents[2];out=root/'out/t15';out.mkdir(parents=True,exist_ok=True)
path=root/'assets/foliage/hemlock-base.png'
if not (out/'hemlock-before.png').exists():shutil.copy2(path,out/'hemlock-before.png')
a=linear(np.asarray(Image.open(path).convert('RGB'),dtype=np.float32)/255)
y=a@np.array([.2126,.7152,.0722]);tint=np.array([1.10,1.0,.82]);rgb=y[:,:,None]*tint
rgb*=.075/float((rgb@np.array([.2126,.7152,.0722])).mean())
Image.fromarray(np.uint8(np.rint(np.clip(srgb(rgb),0,1)*255))).save(path)
m=tomllib.loads((root/'assets/forest.toml').read_text());selected=[]
for entry in m['assets']:
 source=(Path(m['library_root']).expanduser()/entry['source']).resolve()
 with zipfile.ZipFile(source) as z:
  matches=[n for n in z.namelist() if n.endswith('/hemlock-base.png')]
  if not matches:continue
  with tempfile.TemporaryDirectory(dir=out) as temp:
   folder=Path(temp);z.extractall(folder);first=z.namelist()[0]
   shutil.copy2(path,folder/matches[0])
   packed=folder/'fixed.usdz'
   assert UsdUtils.CreateNewUsdzPackage(Sdf.AssetPath(str(folder/first)),str(packed))
   with zipfile.ZipFile(packed) as verify:
    import re
    refs=set(re.findall('@([^@]+)@',verify.read(verify.namelist()[0]).decode()))
    assert refs <= set(verify.namelist()), refs-set(verify.namelist())
   shutil.copy2(packed,source)
 selected.append(entry)
text='schema = 1\nlibrary_root = '+json.dumps(m['library_root'])+'\n'
for entry in selected:
 text+='\n[[assets]]\n'
 for key,value in entry.items():text+=key+' = '+json.dumps(value)+'\n'
(out/'conifer-manifest.toml').write_text(text)
print('updated native hemlock bark and',len(selected),'USDZ assets:',[e['id'] for e in selected])
