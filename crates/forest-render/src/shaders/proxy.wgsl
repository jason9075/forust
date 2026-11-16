struct ProxyParams { grid:vec4<f32>, range:vec4<f32>, }
@group(3) @binding(0) var<uniform> proxy_params:ProxyParams;
@group(3) @binding(1) var proxy_surface:texture_2d<f32>;
fn proxy_at(xy:vec2<f32>)->vec4<f32> {
    if proxy_params.grid.w<0.5 { return vec4<f32>(0.0); }
    let period=proxy_params.range.xy;
    let mirrored=(1.0-abs(fract((xy-proxy_params.grid.xy)/period*0.5)*2.0-1.0))*period;
    let size=vec2<i32>(textureDimensions(proxy_surface));
    let p=clamp(mirrored/proxy_params.grid.z-0.5,vec2<f32>(0.0),vec2<f32>(size-1));
    let b=vec2<i32>(floor(p));let f=fract(p);
    let a=textureLoad(proxy_surface,b,0);let c=textureLoad(proxy_surface,min(b+vec2<i32>(1,0),size-1),0);
    let d=textureLoad(proxy_surface,min(b+vec2<i32>(0,1),size-1),0);let e=textureLoad(proxy_surface,min(b+vec2<i32>(1,1),size-1),0);
    return mix(mix(a,c,f.x),mix(d,e,f.x),f.y);
}

// M6 implicit crown field. Hash cells are evaluated, never stored as tree
// instances; macro density/moisture/character come from the baked block proxy.
// Belt inputs for the crown field: x tree cover, y conifer share, z stature.
// Sampled once per vertex / fragment; the 8 m zone texels make it constant
// across the self-shadow taps a few metres away.
fn proxy_zone(xy:vec2<f32>,ground:f32)->vec3<f32> {
    let zone=textureSampleLevel(zone_tex,height_sampler,terrain_uv(xy),0.0).rg;
    let elev=frame.zone.x+ground+zone.x;
    return vec3<f32>(zone_tree_cover(elev,zone.y),zone_conifer(elev),zone_height(elev)/ZONE_HEIGHT_1);
}
// The same world-locked, irregular field as the accepted T24 fallback. The
// baked columns supply macro density; this never reads instance transforms.
fn proxy_lift(xy: vec2<f32>, belt: vec3<f32>) -> f32 {
    let block_data=proxy_at(xy);
    let n=textureSampleLevel(normal_tex,material_sampler,terrain_uv(xy),3.0).xyz;
    let cover=smoothstep(0.05,0.35,block_data.w)*belt.x*smoothstep(0.34202015,0.5,n.z);
    return cover*ZONE_HEIGHT_1*belt.z*0.8;
}
fn proxy_crowns(xy:vec2<f32>,belt:vec3<f32>)->vec4<f32> {
    let ground=height_at(xy,0.0);
    let c=far_crown_cells(xy/CROWN_CELL,far_crown_blend(vec3<f32>(xy,ground)));
    let lift=proxy_lift(xy,belt);
    return vec4<f32>(ground+lift*(0.55+0.45*c.x),c.yz,c.x);
}
fn proxy_shell(xy:vec2<f32>,belt:vec3<f32>)->f32 {
    return height_at(xy,0.0)+proxy_lift(xy,belt);
}
@vertex
fn vs_proxy(@builtin(vertex_index) vid:u32,@builtin(instance_index) inst:u32)->VsOut {
    let node=nodes[inst];
    let farthest=distance(frame.camera_pos.xy,node.origin+node.size*0.5)+node.size*0.708;
    let vertical=max(abs(frame.camera_pos.z-proxy_params.range.z),abs(frame.camera_pos.z-proxy_params.range.w));
    if length(vec2<f32>(farthest,vertical))<frame.canopy.z {
        var culled:VsOut;culled.pos=vec4<f32>(0.0,0.0,0.0,1.0);culled.world=vec3<f32>(0.0);return culled;
    }
    let v=terrain_vertex_grid(vid,inst,PROXY_GRID_N);
    // T20: the 64² node grid cannot sample 12 m crowns 2 km away, so vertices
    // form a shell at crown-top level and fs_proxy cuts the crown silhouettes out.
    let shell=proxy_shell(v.world.xy,proxy_zone(v.world.xy,v.world.z));
    var out:VsOut;out.world=vec3<f32>(v.world.xy,shell);
    out.pos=frame.view_proj*vec4<f32>(out.world,1.0);return out;
}
struct ProxyOut {
    @location(0) direct: vec4<f32>,
    @location(1) albedo: vec4<f32>,
    @location(2) normal: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};
fn proxy_output(shaded: GOut, hit: vec3<f32>) -> ProxyOut {
    let clip = frame.view_proj * vec4<f32>(hit, 1.0);
    return ProxyOut(shaded.direct, shaded.albedo, shaded.normal, clip.z / clip.w);
}
@fragment
fn fs_proxy(in:VsOut)->ProxyOut {
    let dist=distance(frame.camera_pos.xyz,in.world);
    let block_data=proxy_at(in.world.xy);
    let ground_z=height_at(in.world.xy,0.0);
    let belt=proxy_zone(in.world.xy,ground_z);
    let weight=proxy_weight(dist)*smoothstep(0.05,0.35,block_data.w)*belt.x;
    if representation_noise(in.pos.xy)>=weight { discard; }
    // March the view ray from the shell into the crown field: the first point
    // under a crown top is the visible leaf surface; a ray that slips between
    // crowns is discarded, so distant ridges get a broken crown silhouette.
    let ray=normalize(in.world-frame.camera_pos.xyz);
    let step_t=3.5/max(length(ray.xy),0.25);
    var p=in.world;
    // Only silhouette rays need the implicit field. Interior slopes keep
    // the envelope, just like T24, instead of marching every shaded pixel.
    let broad_n=textureSampleLevel(normal_tex,material_sampler,terrain_uv(p.xy),3.0).xyz;
    if dot(-ray,broad_n)<0.22 {
        var crown=proxy_crowns(p.xy,belt);
        var prev_gap=p.z-crown.x;
        var hit=prev_gap<=0.0;
        for(var i=0;i<6 && !hit;i++) {
            let q=p+ray*step_t;
            let c=proxy_crowns(q.xy,belt);
            let gap=q.z-c.x;
            if gap<=0.0 {
                p=mix(p,q,clamp(prev_gap/max(prev_gap-gap,1e-3),0.0,1.0));
                hit=true;
            } else { p=q;prev_gap=gap; }
        }
        if !hit {
            let end_ground=height_at(p.xy,0.0);
            let end_belt=proxy_zone(p.xy,end_ground);
            if p.z>proxy_shell(p.xy,end_belt) { discard; }
            // The budget ended inside forest: retain the entry envelope.
            p=in.world;
        }
    }
    var hit_in=in;hit_in.world=p;
    // Keep the accepted terrain crown-ball material on the displaced proxy.
    var out=shade_terrain(hit_in,height_at(p.xy,0.0));
    if u32(frame.zone.z)==5u {out.direct=vec4<f32>(debug_lod_color(7u)*2.5,1.0);out.albedo=vec4<f32>(0.0,0.0,0.0,1.0);return proxy_output(out,p);}
    // Lighting/occlusion stays in the shared terrain crown material and GI;
    // a second unfiltered crown tint/self-shadow would create an LOD band.
    return proxy_output(out,p);
}
