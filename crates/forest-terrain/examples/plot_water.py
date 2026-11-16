"""Stream/mmap the capped water_diagnostics output; no engine dependencies."""
import pathlib
import sys
import numpy as np
import matplotlib
matplotlib.use('Agg')
import matplotlib.pyplot as plt
from PIL import Image

root = pathlib.Path(sys.argv[1] if len(sys.argv)>1 else 'out/t16-terrain/after-c')
n = int(next(l.split('=')[1] for l in (root/'metrics.txt').read_text().splitlines() if l.startswith('size=')))
cell = 8192/n
bed = np.memmap(root/'bed.f32', dtype='<f4', mode='r', shape=(n,n))
depth = np.memmap(root/'water-depth.f32', dtype='<f4', mode='r', shape=(n,n))
surface = np.memmap(root/'water-surface.f32', dtype='<f4', mode='r', shape=(n,n))
lake = np.memmap(root/'lake-id.u16', dtype='<u2', mode='r', shape=(n,n))
yy, xx = np.where(lake>0)
cy, cx = int(np.mean(yy)), int(np.mean(xx))
fig, axes = plt.subplots(1,3,figsize=(17,5.5),layout='constrained')
for ax, name, title in zip(axes, ['rivers','depth','banks'], ['Accumulated river network (blue), lake (cyan)','Water depth on hillshade','Banks: wet blue / riparian green / cobble red']):
    ax.imshow(Image.open(root/f'{name}.png'), extent=(0,8.192,8.192,0))
    ax.scatter([cx*cell/1000],[cy*cell/1000],marker='o',s=100,facecolors='none',edgecolors='white')
    ax.set(xlabel='world X (km)',ylabel='world Y (km)',title=title)
fig.savefig(root/'water-overview.jpg',dpi=150)
plt.close(fig)
fig, axes = plt.subplots(1,3,figsize=(17,5),layout='constrained')
r = int(100/cell)
x0,x1=max(0,cx-r),min(n,cx+r+1)
y0,y1=max(0,cy-r),min(n,cy+r+1)
b = bed[y0:y1,x0:x1]
d = depth[y0:y1,x0:x1]
s = surface[y0:y1,x0:x1]
l = lake[y0:y1,x0:x1]
extent=(x0*cell,x1*cell,y1*cell,y0*cell)
gy,gx=np.gradient(b,cell)
shade=np.clip((-gx*.5-gy*.4+.76)/np.sqrt(1+gx*gx+gy*gy),0,1)
axes[0].imshow(shade,cmap='gray',extent=extent)
axes[0].imshow(np.ma.masked_where(d<=0,d),cmap='viridis_r',extent=extent,vmin=0,vmax=max(3,float(d.max())) )
axes[0].contour(np.arange(x0,x1)*cell,np.arange(y0,y1)*cell,b,levels=12,linewidths=.5,colors='white',alpha=.6)
axes[0].set(title='Lake and open river: depth + bed contours',xlabel='world X (m)',ylabel='world Y (m)')
axes[1].imshow(shade,cmap='gray',extent=extent)
valid=np.ma.masked_where(l==0,s)
im=axes[1].imshow(valid,cmap='coolwarm',extent=extent,vmin=float(valid.min())-.02,vmax=float(valid.max())+.02)
fig.colorbar(im,ax=axes[1],label='water surface (m)')
axes[1].set(title=f'Horizontal lake: range {np.ptp(surface[lake>0]):.8f} m',xlabel='world X (m)')
# Row through most lake vertices, showing inlet/lip and dry banks.
y = y0+int(np.argmax(np.sum(l>0,axis=1)))
x=np.arange(x0,x1)*cell
axes[2].plot(x,bed[y,x0:x1],color='saddlebrown',label='bed')
axes[2].plot(x,np.ma.masked_where(depth[y,x0:x1]<=0,surface[y,x0:x1]),color='dodgerblue',label='water')
axes[2].fill_between(x,bed[y,x0:x1],surface[y,x0:x1],where=depth[y,x0:x1]>0,color='skyblue',alpha=.5)
axes[2].set(title=f'Lake cross-section Y={y*cell:.0f} m',xlabel='world X (m)',ylabel='Z (m)')
axes[2].legend()
fig.savefig(root/'lake-detail.jpg',dpi=160)
plt.close(fig)
print(f'lake_vertices={len(xx)} lake_surface_range_m={np.ptp(surface[lake>0])} max_water_depth_m={depth.max()}')

# CPU-only camera checks: heightfield/water geometry, no renderer or assets.
# These views check water sightlines and horizon framing, not final shading.
import re
metrics = (root/'metrics.txt').read_text()
for name in ['river','lake']:
    match = re.search(name+r'_camera=Some\(Camera \{ position: \[([^]]+)\], forward: \[([^]]+)\]', metrics)
    if match is None:
        continue
    eye=np.fromstring(match[1],sep=',',dtype=np.float32)
    forward=np.fromstring(match[2],sep=',',dtype=np.float32)
    right=np.cross(forward,[0,0,1]); right/=np.linalg.norm(right)
    up=np.cross(right,forward)
    width,height=640,360
    sy,sx=np.mgrid[0:height,0:width]
    u=(sx+.5-width/2)/width*2*np.tan(np.deg2rad(65/2))
    v=(height/2-sy-.5)/width*2*np.tan(np.deg2rad(65/2))
    rays=(forward+u[:,:,None]*right+v[:,:,None]*up).astype(np.float32)
    rays/=np.linalg.norm(rays,axis=2)[:,:,None]
    rgb=np.zeros((height,width,3),np.float32)+[.52,.70,.84]
    pending=np.ones((height,width),bool)
    for distance in np.geomspace(.5,11500,600):
        yy,xx=np.where(pending)
        if not len(xx): break
        p=eye+rays[yy,xx]*distance
        inside=(p[:,0]>=0)&(p[:,1]>=0)&(p[:,0]<(n-1)*cell)&(p[:,1]<(n-1)*cell)
        yy,xx,p=yy[inside],xx[inside],p[inside]
        fx,fy=p[:,0]/cell,p[:,1]/cell
        ix,iy=fx.astype(int),fy.astype(int)
        tx,ty=fx-ix,fy-iy
        bh=(bed[iy,ix]*(1-tx)+bed[iy,ix+1]*tx)*(1-ty)+(bed[iy+1,ix]*(1-tx)+bed[iy+1,ix+1]*tx)*ty
        wet=depth[iy,ix]>0
        wh=surface[iy,ix]
        hit=p[:,2]<=np.where(wet,np.maximum(bh,wh),bh)
        yy,xx,ix,iy,bh,wet,wh=yy[hit],xx[hit],ix[hit],iy[hit],bh[hit],wet[hit],wh[hit]
        gx=(bed[iy,ix+1]-bed[iy,ix])/cell
        gy=(bed[iy+1,ix]-bed[iy,ix])/cell
        shade=np.clip((-.5*gx-.4*gy+.76)/np.sqrt(1+gx*gx+gy*gy),.18,1)
        colors=shade[:,None]*np.array([.42,.53,.32])
        colors[wet & (wh>bh)]=[.06,.38,.50]
        haze=1-np.exp(-distance/7000)
        rgb[yy,xx]=colors*(1-haze)+np.array([.52,.70,.84])*haze
        pending[yy,xx]=False
    Image.fromarray(np.uint8(np.clip(rgb,0,1)*255)).save(root/f'{name}-camera.jpg',quality=94)

from collections import deque
remaining=set(np.flatnonzero(depth>0).tolist())
components=0
closed_components=0
while remaining:
    components+=1
    queue=deque([remaining.pop()])
    reaches_edge=False
    while queue:
        i=queue.popleft()
        y,x=divmod(i,n)
        reaches_edge |= x==0 or y==0 or x==n-1 or y==n-1
        for dy in [-1,0,1]:
            for dx in [-1,0,1]:
                xx,yy=x+dx,y+dy
                if xx<0 or yy<0 or xx>=n or yy>=n:
                    continue
                j=yy*n+xx
                if j in remaining:
                    remaining.remove(j)
                    queue.append(j)
    closed_components+=not reaches_edge
print(f'water_components={components} components_without_map_outlet={closed_components}')
assert closed_components==0, 'isolated water patches'
