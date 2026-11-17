// Interpolating Catmull-Rom Hermite kernel shared with forest-terrain/reconstruction.rs.
fn c1_tangent(a:f32,b:f32)->f32 {
    return (a+b)*0.5;
}
fn c1_cubic(p:vec4<f32>,t:f32)->f32 {
    let d=p.z-p.y;
    let a=c1_tangent(p.y-p.x,d);
    let b=c1_tangent(d,p.w-p.z);
    return p.y+t*(a+t*(3.0*d-2.0*a-b+t*(a+b-2.0*d)));
}
fn c1_tap(tex:texture_2d<f32>,p:vec2<i32>)->f32 {
    let hi=vec2<i32>(textureDimensions(tex))-vec2<i32>(1);
    let a=clamp(p,vec2<i32>(0),hi);
    let delta=p-a;
    let v=textureLoad(tex,a,0).r;
    if all(delta==vec2<i32>(0)) {return v;}
    let b=clamp(a-sign(delta),vec2<i32>(0),hi);
    let vx=textureLoad(tex,vec2<i32>(b.x,a.y),0).r;
    let vy=textureLoad(tex,vec2<i32>(a.x,b.y),0).r;
    let vxy=textureLoad(tex,b,0).r;
    let d=vec2<f32>(abs(delta));
    return v+(v-vx)*d.x+(v-vy)*d.y+(v-vx-vy+vxy)*d.x*d.y;
}
fn c1_derivative(p:vec4<f32>,t:f32)->f32 {
    let d=p.z-p.y;
    let a=c1_tangent(p.y-p.x,d);
    let b=c1_tangent(d,p.w-p.z);
    return a+t*(2.0*(3.0*d-2.0*a-b)+t*3.0*(a+b-2.0*d));
}
// (height, dheight/dgrid.x, dheight/dgrid.y), same taps as the CPU kernel.
fn c1_reconstruct(tex:texture_2d<f32>,grid:vec2<f32>)->vec3<f32> {
    let hi=vec2<i32>(textureDimensions(tex))-vec2<i32>(1);
    let p=clamp(grid,vec2<f32>(0.0),vec2<f32>(hi));
    let base=vec2<i32>(floor(p));
    let f=fract(p);
    var rows=vec4<f32>(0.0);
    var dx=vec4<f32>(0.0);
    for(var y=0;y<4;y++) {
        var taps=vec4<f32>(0.0);
        for(var x=0;x<4;x++) {taps[x]=c1_tap(tex,base+vec2<i32>(x-1,y-1));}
        rows[y]=c1_cubic(taps,f.x);
        dx[y]=c1_derivative(taps,f.x);
    }
    return vec3<f32>(c1_cubic(rows,f.y),c1_cubic(dx,f.y),c1_derivative(rows,f.y));
}
fn c1_height(tex:texture_2d<f32>,grid:vec2<f32>)->f32 {
    return c1_reconstruct(tex,grid).x;
}

// Exact original 2 m raster surface between vertices. Fine patches must lie
// on these parent triangles when their C1 weight reaches zero, not on a
// bilinear saddle that would pop when the CPU stops subdividing the tile.
fn terrain_parent_height(tex:texture_2d<f32>,grid:vec2<f32>)->f32 {
    let hi=vec2<i32>(textureDimensions(tex))-vec2<i32>(2);
    let cell=clamp(vec2<i32>(floor(grid)),vec2<i32>(0),hi);
    let f=clamp(grid-vec2<f32>(cell),vec2<f32>(0.0),vec2<f32>(1.0));
    let a=textureLoad(tex,cell,0).r;
    let b=textureLoad(tex,cell+vec2<i32>(1,0),0).r;
    let c=textureLoad(tex,cell+vec2<i32>(1,1),0).r;
    let d=textureLoad(tex,cell+vec2<i32>(0,1),0).r;
    if (cell.x+cell.y)%2==0 {
        if f.y<=f.x {return a*(1.0-f.x)+b*(f.x-f.y)+c*f.y;}
        return a*(1.0-f.y)+c*f.x+d*(f.y-f.x);
    }
    if f.x+f.y<=1.0 {return a*(1.0-f.x-f.y)+b*f.x+d*f.y;}
    return b*(1.0-f.y)+c*(f.x+f.y-1.0)+d*(1.0-f.x);
}
