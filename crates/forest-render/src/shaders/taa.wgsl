struct Params {
    inverse: mat4x4<f32>, previous: mat4x4<f32>,
    controls: vec4<f32>, jitter: vec4<f32>, sky_camera:vec4<f32>,
    // xy = cloud layer displacement since the previous frame (metres).
    cloud: vec4<f32>,
}
@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var current: texture_2d<f32>;
@group(0) @binding(2) var motion: texture_2d<f32>;
@group(0) @binding(3) var depth: texture_depth_2d;
@group(0) @binding(4) var history: texture_2d<f32>;
@group(0) @binding(5) var old_depth: texture_2d<f32>;
@group(0) @binding(6) var output: texture_storage_2d<rgba16float,write>;
@group(0) @binding(7) var next_depth: texture_storage_2d<r32float,write>;
fn yc(c:vec3<f32>)->vec3<f32> { return vec3<f32>(dot(c,vec3<f32>(0.25,0.5,0.25)),(c.r-c.b)*0.5,(-c.r+2.0*c.g-c.b)*0.25); }
fn rgb(c:vec3<f32>)->vec3<f32> {return vec3<f32>(c.x+c.y-c.z,c.x+c.z,c.x-c.y-c.z);}
// Bilinear history reconstruction, with explicit bounds for border reprojection.
fn history_at(uv:vec2<f32>,size:vec2<i32>)->vec3<f32> {
    let xy=uv*vec2<f32>(size)-0.5;let b=vec2<i32>(floor(xy));let f=fract(xy);
    let a=textureLoad(history,clamp(b,vec2<i32>(0),size-1),0).rgb;
    let c=textureLoad(history,clamp(b+vec2<i32>(1,0),vec2<i32>(0),size-1),0).rgb;
    let d=textureLoad(history,clamp(b+vec2<i32>(0,1),vec2<i32>(0),size-1),0).rgb;
    let e=textureLoad(history,clamp(b+vec2<i32>(1,1),vec2<i32>(0),size-1),0).rgb;
    return mix(mix(a,c,f.x),mix(d,e,f.x),f.y);
}
// Reconstruct the jittered raster onto the stable display pixel grid.
fn current_at(uv:vec2<f32>,size:vec2<i32>)->vec3<f32> {
    let xy=uv*vec2<f32>(size)-0.5;let b=vec2<i32>(floor(xy));let f=fract(xy);
    let a=textureLoad(current,clamp(b,vec2<i32>(0),size-1),0).rgb;
    let c=textureLoad(current,clamp(b+vec2<i32>(1,0),vec2<i32>(0),size-1),0).rgb;
    let d=textureLoad(current,clamp(b+vec2<i32>(0,1),vec2<i32>(0),size-1),0).rgb;
    let e=textureLoad(current,clamp(b+vec2<i32>(1,1),vec2<i32>(0),size-1),0).rgb;
    return mix(mix(a,c,f.x),mix(d,e,f.x),f.y);
}
@compute @workgroup_size(8,8)
fn resolve(@builtin(global_invocation_id) id:vec3<u32>) {
    let size=vec2<i32>(textureDimensions(current));let at=vec2<i32>(id.xy);
    if any(at>=size) {return;}
    let uv=(vec2<f32>(at)+0.5)/vec2<f32>(size);
    let raster_uv=uv+p.jitter.xy;
    let raster_at=clamp(vec2<i32>(raster_uv*vec2<f32>(size)),vec2<i32>(0),size-1);
    let z=textureLoad(depth,raster_at,0);
    let now=current_at(raster_uv,size);
    let linear=select(0.0,p.controls.z/max(z,1e-20),z>0.0);
    textureStore(next_depth,at,vec4<f32>(linear,0.0,0.0,0.0));
    var previous_uv=uv+textureLoad(motion,raster_at,0).zw;
    var expected=0.0;
    if z>0.0 {
        let w=p.inverse*vec4<f32>(raster_uv*vec2<f32>(2.0,-2.0)+vec2<f32>(-1.0,1.0),z,1.0);
        let clip=p.previous*vec4<f32>(w.xyz/w.w,1.0);expected=clip.w;
    } else {
        // Infinite sky is rotation-only; camera translations must not move it.
        let w=p.inverse*vec4<f32>(raster_uv*vec2<f32>(2.0,-2.0)+vec2<f32>(-1.0,1.0),0.0,1.0);
        let ray=normalize(w.xyz);
        var previous_point=vec4<f32>(ray,0.0);
        if p.sky_camera.w>p.sky_camera.z && ray.z>0.012 {
            let t=(p.sky_camera.w-p.sky_camera.z)/ray.z;
            let world=p.sky_camera.xyz+ray*t-vec3<f32>(p.cloud.xy,0.0);
            previous_point=vec4<f32>(world,1.0);
        }
        let clip=p.previous*previous_point;
        previous_uv=clip.xy/clip.w*vec2<f32>(0.5,-0.5)+0.5;
    }
    var result=now;
    if p.controls.x>0.5 && all(previous_uv>vec2<f32>(0.0)) && all(previous_uv<vec2<f32>(1.0)) {
        let old_at=clamp(vec2<i32>(previous_uv*vec2<f32>(size)),vec2<i32>(0),size-1);
        // Last frame's depth came from a different jitter offset, so a leaf
        // edge pixel can hold the leaf in one frame and the far crown in the
        // next. With a still or slow camera, accept history when any 3x3
        // neighbour matches the reprojected depth; a strict single-pixel test
        // rejects nearly every foliage edge. Moving views keep the strict test
        // so disocclusions do not drag stale leaves along (ghost trails).
        let speed=length((previous_uv-uv)*vec2<f32>(size));
        let reach=select(0,1,speed<1.5);
        // Dithered coverage (LOD and voxel cross-fades, distant crowns) puts
        // the crown in a pixel one frame and the slope behind it the next, so
        // the reprojected depth alternates between two surfaces. With a slow
        // view, also accept history whose depth lies inside the current 3x3
        // depth range: both surfaces are present now, so this is no
        // disocclusion, and the colour clip below still bounds the blend.
        var near_now=1e20;var far_now=0.0;
        for(var y=-reach;y<=reach;y++) {for(var x=-reach;x<=reach;x++) {
            let d=textureLoad(depth,clamp(raster_at+vec2<i32>(x,y),vec2<i32>(0),size-1),0);
            let l=select(1e20,p.controls.z/max(d,1e-20),d>0.0);
            near_now=min(near_now,l);far_now=max(far_now,l);
        }}
        var matched=false;
        for(var y=-reach;y<=reach;y++) {for(var x=-reach;x<=reach;x++) {
            let old_z=textureLoad(old_depth,clamp(old_at+vec2<i32>(x,y),vec2<i32>(0),size-1),0).r;
            let old_l=select(1e20,old_z,old_z>0.0);
            matched=matched || (z==0.0 && old_z==0.0) || (z>0.0 && expected>0.0 && abs(old_z-expected)<max(0.1,expected*0.015))
                || (reach>0 && old_l>=near_now*0.985 && old_l<=far_now*1.015);
        }}
        if matched {
            var mean=vec3<f32>(0.0);var square=vec3<f32>(0.0);var lo=vec3<f32>(1e20);var hi=vec3<f32>(-1e20);
            for(var y=-1;y<=1;y++) {for(var x=-1;x<=1;x++) {
                let v=yc(textureLoad(current,clamp(raster_at+vec2<i32>(x,y),vec2<i32>(0),size-1),0).rgb);
                mean+=v;square+=v*v;lo=min(lo,v);hi=max(hi,v);
            }}
            mean/=9.0;let sigma=sqrt(max(square/9.0-mean*mean,vec3<f32>(0.0)));
            // Variance clip tightens only with motion: a still view keeps the
            // full 3x3 range, so sub-pixel leaves and dither converge instead
            // of being snapped back to the current frame every frame.
            let moving=clamp(speed/4.0,0.0,1.0);
            let gamma=mix(2.5,1.25,moving);
            lo=max(lo,mean-gamma*sigma);hi=min(hi,mean+gamma*sigma);
            let old=rgb(clamp(yc(history_at(previous_uv,size)*p.controls.y),lo,hi));
            let weight=mix(0.97,0.65,clamp(speed/20.0,0.0,1.0));
            // Luminance weighting keeps bright alpha edges from dominating history.
            let a=1.0/(1.0+yc(now).x);let b=1.0/(1.0+max(yc(old).x,0.0));
            result=(now*a*(1.0-weight)+old*b*weight)/(a*(1.0-weight)+b*weight);
        }
    }
    textureStore(output,at,vec4<f32>(max(result,vec3<f32>(0.0)),1.0));
}
