#!/usr/bin/env python3
"""Apply the accepted T11 mixing policy to manifest weights, preserving IDs.

These are scene selection supports, not claims about total botanical ranges.
Actual equivalent altitude still comes from forest-terrain and the renderer.
"""
import json
from pathlib import Path
import re
import tomllib


def main():
    path=Path('assets/forest.toml');text=path.read_text();entries=tomllib.loads(text)['assets'];audit=[]
    special={
        'taiwan_hemlock_01':([2550,3150],.024,[.35,.95],100),
        'taiwan_spruce_01':([2600,3100],.007,[.45,1.],125),
        'taiwan_spruce_02':([2600,3100],.006,[.45,1.],125),
        'taiwan_spruce_03':([2600,3100],.005,[.45,1.],125),
        'taiwan_fir_01':([3100,3600],.010,[.2,.85],150),
        'taiwan_fir_02':([3100,3600],.008,[.2,.85],150),
        'taiwan_fir_03':([3100,3600],.007,[.2,.85],150),
        'taiwan_red_cypress_01':([1500,2450],.00012,[.60,1.],150),
        'taiwan_hinoki_01':([1500,2450],.00008,[.60,1.],150),
        'taiwan_taiwania_01':([1600,2500],.000045,[.55,1.],150),
        'taiwan_taiwania_02':([1600,2500],.000030,[.55,1.],150),
        'taiwan_taiwania_03':([1600,2500],.000025,[.55,1.],150),
        'taiwan_pine_two_01':([900,3000],.00015,[.02,.45],175),
        'taiwan_pine_five_01':([2530,3150],.007,[.15,.70],100),
        'taiwan_banyan_01':([0,850],.010,[.35,1.],180),
        'taiwan_banyan_02':([0,850],.008,[.35,1.],180),
        'taiwan_banyan_03':([0,850],.007,[.35,1.],180),
        'taiwan_trema_01':([0,1600],.014,[.15,.8],180),
        'taiwan_trema_02':([0,1600],.012,[.15,.8],180),
        'taiwan_trema_03':([0,1600],.009,[.15,.8],180),
        'fern_01':([0,1250],.22,[.45,1.],180),
        'fern_06':([0,1450],.24,[.45,1.],180),
        'fern_04':([1000,2800],.28,[.60,1.],220),
        'fern_05':([1200,2800],.32,[.60,1.],220),
        'beech_fern_05':([900,2800],.18,[.6,1.],200),
        'floor_feather_fern':([1200,2800],.30,[.65,1.],220),
        'floor_moss_rock':([1200,4000],.10,[.65,1.],220),
        'taiwan_arrow_bamboo_01':([2400,3800],.36,[.15,.85],175),
        'taiwan_arrow_bamboo_02':([2400,3800],.30,[.15,.85],175),
        'taiwan_arrow_bamboo_03':([2400,3800],.24,[.15,.85],175),
    }
    for e in entries:
        name=e['id'];values=special.get(name)
        if re.fullmatch(r'taiwan_(competitive|dominant|subcanopy)_\d+',name):
            values=([450,2450],e['density_per_m2'],[.3,1.],175)
        elif 'tree_fern' in name:values=([0,1450],e['density_per_m2'],[.55,1.],180)
        elif 'taro' in name:values=([0,1300],.18,[.55,1.],180)
        elif 'bamboo_grove' in name:values=([0,1450],e['density_per_m2'],[.35,.9],180)
        elif 'palm' in name:values=([0,1200],e['density_per_m2'],[.4,1.],180)
        if not values:continue
        elevation,density,moisture,fade=values
        fields={'elevation':elevation,'density_per_m2':density,'moisture_preference':moisture,'elevation_fade_m':float(fade)}
        pattern=r'(\[\[assets\]\]\nid = "'+re.escape(name)+r'"\n)(.*?)(?=\n\[\[assets\]\]|\Z)'
        def replace(m):
            block=m[2]
            for field,value in fields.items():block=re.sub(r'^'+field+r' = .*$',field+' = '+json.dumps(value),block,flags=re.M)
            return m[1]+block
        text=re.sub(pattern,replace,text,flags=re.S)
        audit.append({'id':name,'before':{k:e[k] for k in fields},'after':fields})
    path.write_text(text)
    Path('assets/close/habitat-changes.json').write_text(json.dumps(audit,indent=2)+'\n')
    print(f'Updated {len(audit)} species habitat policies')


if __name__=='__main__':main()
