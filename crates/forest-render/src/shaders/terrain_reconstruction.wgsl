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
fn c1_height(tex:texture_2d<f32>,grid:vec2<f32>)->f32 {
    let hi=vec2<i32>(textureDimensions(tex))-vec2<i32>(1);
    let p=clamp(grid,vec2<f32>(0.0),vec2<f32>(hi));
    let base=vec2<i32>(floor(p));
    let f=fract(p);
    var rows=vec4<f32>(0.0);
    for(var y=0;y<4;y++) {
        var taps=vec4<f32>(0.0);
        for(var x=0;x<4;x++) {
            taps[x]=c1_tap(tex,base+vec2<i32>(x-1,y-1));
        }
        rows[y]=c1_cubic(taps,f.x);
    }
    return c1_cubic(rows,f.y);
}
