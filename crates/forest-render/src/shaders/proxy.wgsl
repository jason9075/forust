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
fn proxy_crowns(xy:vec2<f32>,belt:vec3<f32>)->vec4<f32> {
    let block_data=proxy_at(xy);
    let ground=height_at(xy,0.0);
    // Belts: no crowns above the treeline or in arrow-bamboo meadows; envelope
    // height and crown shape follow the belt (tall cloud-forest giants, conifer spires).
    let conifer=belt.y;
    let stature=belt.z;
    let cover=smoothstep(0.05,0.35,block_data.w)*belt.x;
    let terrain_n=textureSampleLevel(normal_tex,material_sampler,terrain_uv(xy),0.0).xyz;
    let terrain_gradient=-terrain_n.xy/max(terrain_n.z,0.15);
    var best=vec4<f32>(ground+3.0,0.0,0.0,0.0);
    let spacing=12.0;let cell=vec2<i32>(floor(xy/spacing));
    for(var y=-1;y<=1;y++) { for(var x=-1;x<=1;x++) {
        let c=cell+vec2<i32>(x,y);
        let bits=pcg2d(bitcast<vec2<u32>>(c));
        let random=vec2<f32>(bits)/4294967296.0;
        let center=(vec2<f32>(c)+0.2+random*0.6)*spacing;
        let radius=spacing*mix(0.58,0.8,random.x)*mix(1.0,0.72,conifer);
        let delta=(xy-center)/radius;let r2=dot(delta,delta);
        if r2<1.0 {
            let dome=mix(sqrt(1.0-r2),1.0-sqrt(r2),conifer*0.8);
            let height=(7.0+block_data.y*2.5+random.y*2.5)*stature;
            let z=ground+dot(center-xy,terrain_gradient)+6.0+height*dome;
            if z>best.x {
                let gradient=-height*delta/(radius*max(dome,0.15));
                best=vec4<f32>(z,gradient,dome);
            }
        }
    } }
    return vec4<f32>(mix(ground,best.x,cover),best.yz*cover,best.w);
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
    let crown=proxy_crowns(v.world.xy,proxy_zone(v.world.xy,v.world.z));
    var out:VsOut;out.world=vec3<f32>(v.world.xy,crown.x);
    out.pos=frame.view_proj*vec4<f32>(out.world,1.0);return out;
}
@fragment
fn fs_proxy(in:VsOut)->GOut {
    let dist=distance(frame.camera_pos.xyz,in.world);
    let block_data=proxy_at(in.world.xy);
    let ground_z=height_at(in.world.xy,0.0);
    let belt=proxy_zone(in.world.xy,ground_z);
    let weight=proxy_weight(dist)*smoothstep(0.05,0.35,block_data.w)*belt.x;
    if representation_noise(in.pos.xy)>=weight { discard; }
    let crown=proxy_crowns(in.world.xy,belt);
    let surface=vec3<f32>(in.world.xy,crown.x+0.25);
    let l=sun_direction();
    var self_shadow=1.0;
    if l.z>0.05 {
        for(var i=1;i<=2;i++) {
            let t=f32(i)*8.0;
            let q=surface+l*t;
            let top=proxy_crowns(q.xy,belt).x;
            self_shadow=min(self_shadow,smoothstep(-0.5,1.0,q.z-top));
        }
    }
    // Keep the accepted terrain crown-ball material on the displaced proxy.
    var out=shade_terrain(in,ground_z);
    if u32(frame.zone.z)==5u {out.direct=vec4<f32>(debug_lod_color(7u)*2.5,1.0);out.albedo=vec4<f32>(0.0,0.0,0.0,1.0);return out;}
    out.direct=vec4<f32>(out.direct.rgb*self_shadow,1.0);
    return out;
}
