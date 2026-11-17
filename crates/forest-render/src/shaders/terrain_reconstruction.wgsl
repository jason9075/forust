// C1 Hermite/B-spline kernel; canonical CPU mirror: forest-terrain/src/reconstruction.rs.
// Catmull-Rom tangents, limited to three times the smaller adjacent difference:
// a 12 m lake-wall step in one 2 m cell otherwise rings into a serrated crest
// and a trench at its foot. Ordinary terrain (adjacent differences within 5:1)
// keeps the exact Catmull-Rom surface.
fn c1_tangent(a:f32,b:f32)->f32 {
    let limit=3.0*min(abs(a),abs(b));
    return clamp((a+b)*0.5,-limit,limit);
}
// Directional derivative of c1_tangent for differences moving by (da, db).
fn c1_tangent_jvp(a:f32,da:f32,b:f32,db:f32)->f32 {
    let centre=(a+b)*0.5;
    if abs(centre)<3.0*min(abs(a),abs(b)) {return (da+db)*0.5;}
    let slope=select(sign(b)*db,sign(a)*da,abs(a)<abs(b));
    return 3.0*sign(centre)*slope;
}
fn c1_cubic(p:vec4<f32>,t:f32)->f32 {
    let d=p.z-p.y;
    let a=c1_tangent(p.y-p.x,d);
    let b=c1_tangent(d,p.w-p.z);
    return p.y+t*(a+t*(3.0*d-2.0*a-b+t*(a+b-2.0*d)));
}
// The limiter makes the cubic nonlinear in its taps: the cross derivative is
// the Jacobian-vector product with the taps' own derivatives, not a second
// interpolation of them.
fn c1_cubic_jvp(p:vec4<f32>,dp:vec4<f32>,t:f32)->f32 {
    let d=p.z-p.y;
    let dd=dp.z-dp.y;
    let a=c1_tangent_jvp(p.y-p.x,dp.y-dp.x,d,dd);
    let b=c1_tangent_jvp(d,dd,p.w-p.z,dp.w-dp.z);
    return dp.y+t*(a+t*(3.0*dd-2.0*a-b+t*(a+b-2.0*dd)));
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
// Uniform cubic B-spline weights and their derivatives.
fn c1_bspline(t:f32)->vec4<f32> {
    let s=1.0-t;
    return vec4<f32>(s*s*s,3.0*t*t*t-6.0*t*t+4.0,3.0*s*s*s-6.0*s*s+4.0,t*t*t)/6.0;
}
fn c1_bspline_derivative(t:f32)->vec4<f32> {
    let s=1.0-t;
    return vec4<f32>(-s*s,3.0*t*t-4.0*t,4.0*s-3.0*s*s,t*t)*0.5;
}
// 0 on any slope the source carving allows (T31: at most 2.6 m between
// axis neighbours), 1 at a vertex with a neighbour more than 5 m away in
// height: a cliff the 2 m grid can only store as a plan-view staircase.
fn c1_cliff(c:f32,l:f32,r:f32,d:f32,u:f32)->f32 {
    return smoothstep(3.0,5.0,max(max(abs(c-l),abs(c-r)),max(abs(c-d),abs(c-u))));
}
// (height, dheight/dgrid.x, dheight/dgrid.y), same taps as the CPU kernel.
// Interpolating everywhere except at cliffs: an interpolant must pass through
// every corner of their staircase and turns a straight wall into 2 m flutes
// (and their mirror image into teeth). There the surface blends to the
// approximating B-spline of the same taps. The blend weight has a zero normal
// derivative on cell edges, so the result stays C1.
fn c1_reconstruct(tex:texture_2d<f32>,grid:vec2<f32>)->vec3<f32> {
    let hi=vec2<i32>(textureDimensions(tex))-vec2<i32>(1);
    let p=clamp(grid,vec2<f32>(0.0),vec2<f32>(hi));
    let base=vec2<i32>(floor(p));
    let f=fract(p);
    var taps:array<vec4<f32>,4>;
    var rows=vec4<f32>(0.0);
    var dx=vec4<f32>(0.0);
    for(var y=0;y<4;y++) {
        for(var x=0;x<4;x++) {taps[y][x]=c1_tap(tex,base+vec2<i32>(x-1,y-1));}
        rows[y]=c1_cubic(taps[y],f.x);
        dx[y]=c1_derivative(taps[y],f.x);
    }
    var out=vec3<f32>(c1_cubic(rows,f.y),c1_cubic_jvp(rows,dx,f.y),c1_derivative(rows,f.y));
    let w00=c1_cliff(taps[1][1],taps[1][0],taps[1][2],taps[0][1],taps[2][1]);
    let w10=c1_cliff(taps[1][2],taps[1][1],taps[1][3],taps[0][2],taps[2][2]);
    let w01=c1_cliff(taps[2][1],taps[2][0],taps[2][2],taps[1][1],taps[3][1]);
    let w11=c1_cliff(taps[2][2],taps[2][1],taps[2][3],taps[1][2],taps[3][2]);
    if max(max(w00,w10),max(w01,w11))>0.0 {
        let fade=f*f*(3.0-2.0*f);
        let slope=6.0*f*(1.0-f);
        let w=mix(mix(w00,w10,fade.x),mix(w01,w11,fade.x),fade.y);
        let dw=vec2<f32>(mix(w10-w00,w11-w01,fade.y)*slope.x,
            (mix(w01,w11,fade.x)-mix(w00,w10,fade.x))*slope.y);
        let bx=c1_bspline(f.x);
        let by=c1_bspline(f.y);
        let across=vec4<f32>(dot(taps[0],bx),dot(taps[1],bx),dot(taps[2],bx),dot(taps[3],bx));
        let c1_dbx=c1_bspline_derivative(f.x);
        let across_dx=vec4<f32>(dot(taps[0],c1_dbx),dot(taps[1],c1_dbx),dot(taps[2],c1_dbx),dot(taps[3],c1_dbx));
        let smooth_h=vec3<f32>(dot(across,by),dot(across_dx,by),dot(across,c1_bspline_derivative(f.y)));
        out=mix(out,smooth_h,w)+vec3<f32>(0.0,(smooth_h.x-out.x)*dw);
    }
    return out;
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
