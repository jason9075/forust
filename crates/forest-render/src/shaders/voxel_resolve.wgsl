@group(0) @binding(4) var<uniform> frame:FrameUniforms;
@group(0) @binding(0) var depth:texture_depth_2d;
@group(0) @binding(1) var color:texture_2d<f32>;
@group(0) @binding(2) var albedo:texture_2d<f32>;
@group(0) @binding(3) var normal:texture_2d<f32>;
@vertex fn vs(@builtin(vertex_index) id:u32)->@builtin(position) vec4<f32> {
    let uv=vec2<f32>(f32((id<<1u)&2u),f32(id&2u));
    return vec4<f32>(uv*vec2<f32>(2.0,-2.0)+vec2<f32>(-1.0,1.0),0.0,1.0);
}
struct Output {
    @location(0) color:vec4<f32>,@location(1) albedo:vec4<f32>,@location(2) normal:vec4<f32>,@builtin(frag_depth) depth:f32,
}
@fragment fn fs(@builtin(position) p:vec4<f32>)->Output {
    let size=vec2<i32>(textureDimensions(depth));
    let at=clamp(vec2<i32>(p.xy*0.5),vec2<i32>(0),size-1);
    let d=textureLoad(depth,at,0);
    if d<=0.0 { discard; }
    let world=world_from_depth(frame.inv_view_proj,p.xy*frame.resolution.zw,d);
    let distance_m=distance(frame.camera_pos.xyz,world);
    let noise=representation_noise(p.xy);
    if noise>=smoothstep(frame.canopy.x,frame.canopy.y,distance_m) || noise<proxy_weight(distance_m) { discard; }
    let xy=p.xy*0.5-0.5;let base=vec2<i32>(floor(xy));let f=fract(xy);
    var c=vec4<f32>(0.0);var a=vec4<f32>(0.0);var weights=0.0;
    for(var i=0;i<4;i++) {
        let off=vec2<i32>(i&1,i>>1);let q=clamp(base+off,vec2<i32>(0),size-1);
        let z=textureLoad(depth,q,0);
        let w=select(1.0-f.x,f.x,off.x==1)*select(1.0-f.y,f.y,off.y==1)*select(0.0,1.0,z>0.0 && abs(z-d)<0.01*d);
        c+=textureLoad(color,q,0)*w;a+=textureLoad(albedo,q,0)*w;weights+=w;
    }
    var out:Output;
    out.color=c/max(weights,1e-5);out.albedo=a/max(weights,1e-5);
    out.normal=textureLoad(normal,at,0);out.depth=d;
    return out;
}
