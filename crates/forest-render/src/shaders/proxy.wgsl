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
fn proxy_crowns(xy:vec2<f32>)->vec4<f32> {
    let block_data=proxy_at(xy);
    let cover=smoothstep(0.05,0.35,block_data.w);
    let ground=height_at(xy,0.0);
    var best=vec4<f32>(ground+3.0,0.0,0.0,0.0);
    let spacing=12.0;let cell=vec2<i32>(floor(xy/spacing));
    for(var y=-1;y<=1;y++) { for(var x=-1;x<=1;x++) {
        let c=cell+vec2<i32>(x,y);
        let bits=pcg2d(bitcast<vec2<u32>>(c));
        let random=vec2<f32>(bits)/4294967296.0;
        let center=(vec2<f32>(c)+0.2+random*0.6)*spacing;
        let radius=spacing*mix(0.58,0.8,random.x);
        let delta=(xy-center)/radius;let r2=dot(delta,delta);
        if r2<1.0 {
            let dome=sqrt(1.0-r2);
            let height=7.0+block_data.y*2.5+random.y*2.5;
            let z=height_at(center,0.0)+6.0+height*dome;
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
    let v=terrain_vertex_grid(vid,inst,PROXY_GRID_N);
    let crown=proxy_crowns(v.world.xy);
    var out:VsOut;out.world=vec3<f32>(v.world.xy,crown.x);
    out.pos=frame.view_proj*vec4<f32>(out.world,1.0);return out;
}
@fragment
fn fs_proxy(in:VsOut)->GOut {
    let dist=distance(frame.camera_pos.xyz,in.world);
    let block_data=proxy_at(in.world.xy);
    let weight=proxy_weight(dist)*smoothstep(0.05,0.35,block_data.w);
    if representation_noise(in.pos.xy)>=weight { discard; }
    let crown=proxy_crowns(in.world.xy);
    let n=normalize(vec3<f32>(-crown.y,-crown.z,1.0));
    let surface=vec3<f32>(in.world.xy,crown.x+0.25);
    let l=sun_direction();
    var self_shadow=1.0;
    if l.z>0.05 {
        for(var i=1;i<=3;i++) {
            let t=f32(i)*5.0;
            let q=surface+l*t;
            let top=proxy_crowns(q.xy).x;
            self_shadow=min(self_shadow,smoothstep(-0.5,1.0,q.z-top));
        }
    }
    let albedo=canopy_palette(block_data.z)*mix(0.72,1.12,crown.w);
    let ao=mix(0.18,0.72,crown.w);
    let sun=sun_illuminance()*cloud_transmittance(in.world)*sun_shadow(in.world,n)*self_shadow;
    var out:GOut;out.direct=vec4<f32>(albedo/PI*sun*max(dot(n,l),0.0)*pre_exposure(),1.0);
    out.albedo=vec4<f32>(albedo,ao);out.normal=vec4<f32>(encode_normal(n),motion_vector(in.world,in.world));
    return out;
}
