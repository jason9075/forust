// Water is drawn after opaque GI and before the shared fog/atmosphere composite.
struct WaterParams { optical:vec4<f32>, surface:vec4<f32> };
@group(1) @binding(0) var scene_color:texture_2d<f32>;
@group(1) @binding(1) var scene_depth:texture_depth_2d;
@group(1) @binding(2) var bed_height:texture_2d<f32>;
@group(1) @binding(3) var<uniform> water:WaterParams;
// Routed water depth (m) on the terrain grid; zero on dry cells.
@group(1) @binding(4) var water_depth:texture_2d<f32>;
struct WaterVertex {
    @builtin(position) clip:vec4<f32>,
    @location(0) world:vec3<f32>, @location(1) flow:vec2<f32>,
    @location(2) foam:f32, @location(3) kind:f32,
    @location(4) surface_normal:vec3<f32>,
};
@vertex fn vs_main(@location(0) position:vec3<f32>, @location(1) parent_height:f32,
    @location(2) flow:vec2<f32>, @location(3) foam:f32, @location(4) kind:f32,
    @location(5) normal:vec3<f32>)->WaterVertex {
    // The extra scalar was previously an unused vertex depth. Keep the
    // accepted routed triangles at distance; reconstruct only resolved water.
    let near=1.0-smoothstep(80.0,140.0,distance(frame.camera_pos.xyz,position));
    var p=position;
    if kind<1.5 { p.z=mix(parent_height,position.z,near); }
    var o:WaterVertex; o.world=p; o.clip=frame.view_proj*vec4<f32>(p,1.0);
    o.flow=flow; o.foam=foam; o.kind=kind;
    o.surface_normal=normalize(mix(vec3<f32>(0.0,0.0,1.0),normal,near));
    return o;
}
// Interpolate reciprocal view depth on continuous surfaces. Nearest depth
// makes a grazing reflection's thickness jump once per source pixel. Never
// interpolate across a foreground silhouette or a sky/geometry boundary.
fn reflection_depth(uv:vec2<f32>, continuous:f32)->f32 {
    let dims=vec2<i32>(textureDimensions(scene_depth));
    let nearest=textureLoad(scene_depth,clamp(vec2<i32>(uv*vec2<f32>(dims)),vec2<i32>(0),dims-1),0);
    if continuous<=0.0 { return nearest; }
    let px=uv*vec2<f32>(dims)-0.5;
    let base=vec2<i32>(floor(px));
    let a=textureLoad(scene_depth,clamp(base,vec2<i32>(0),dims-1),0);
    let b=textureLoad(scene_depth,clamp(base+vec2<i32>(1,0),vec2<i32>(0),dims-1),0);
    let c=textureLoad(scene_depth,clamp(base+vec2<i32>(0,1),vec2<i32>(0),dims-1),0);
    let d=textureLoad(scene_depth,clamp(base+vec2<i32>(1,1),vec2<i32>(0),dims-1),0);
    let lo=min(min(a,b),min(c,d));
    let hi=max(max(a,b),max(c,d));
    if lo<=0.0 || hi>lo*1.10 { return nearest; }
    let f=fract(px);
    return mix(nearest,mix(mix(a,b,f.x),mix(c,d,f.x),f.y),continuous);
}
fn reflected_scene(p:vec3<f32>,r:vec3<f32>,fallback:vec3<f32>)->vec3<f32> {
    if water.surface.z<0.5 {return fallback;}
    let continuous=1.0-smoothstep(80.0,140.0,distance(frame.camera_pos.xyz,p));
    var previous_delta=-1000.0;
    var previous_distance=0.0;
    for(var i=1u;i<=32u;i++) {
        let distance=0.6*f32(i)+0.45*f32(i*i);
        let q=p+r*distance; let clip=frame.view_proj*vec4<f32>(q,1.0);
        if clip.w<=0.0 {break;}
        let uv=clip.xy/clip.w*vec2<f32>(0.5,-0.5)+0.5;
        if any(uv<=vec2<f32>(0.01)) || any(uv>=vec2<f32>(0.99)) {break;}
        let z=reflection_depth(uv,continuous);
        if z<=0.0 {previous_delta=-1000.0; previous_distance=distance; continue;}
        let delta=clip.w-frame.camera_pos.w/z;
        if delta>=0.0 && previous_delta<0.0 && i>1u {
            // Refine the crossing before applying thickness. Testing only the
            // coarse march endpoint creates alternating hit/miss contour rings.
            var lo=previous_distance;
            var hi=distance;
            var hit_uv=uv;
            var hit_delta=delta;
            for(var j=0u;j<select(6u,12u,continuous>0.0);j++) {
                let mid=(lo+hi)*0.5;
                let c=frame.view_proj*vec4<f32>(p+r*mid,1.0);
                let u=c.xy/c.w*vec2<f32>(0.5,-0.5)+0.5;
                let d=reflection_depth(u,continuous);
                let gap=c.w-frame.camera_pos.w/max(d,1e-10);
                if gap>=0.0 {hi=mid;hit_uv=u;hit_delta=gap;} else {lo=mid;}
            }
            let edge=smoothstep(0.0,0.12,min(min(hit_uv.x,hit_uv.y),min(1.0-hit_uv.x,1.0-hit_uv.y)));
            let confidence=1.0-smoothstep(0.3,1.5,hit_delta);
            // The scene copy has no water in it. A ray that reaches the bed of
            // a higher reach upstream has really met that reach's surface:
            // returning the wet bed prints long dark streaks along ripples.
            let hit=p+r*hi;
            let hit_grid=(hit.xy/frame.world.z+0.5)/frame.world.w;
            // Only over wet cells: on a dry bank the march's own thickness
            // puts the hit below the ground and proves nothing. Crowns and
            // bridges above a wet cell remain valid reflections.
            let hit_depth=textureSampleLevel(water_depth,linear_clamp,hit_grid,0.0).r;
            let hit_level=textureSampleLevel(bed_height,linear_clamp,hit_grid,0.0).r+hit_depth;
            let dry=1.0-smoothstep(0.03,0.12,hit_depth)*smoothstep(0.02,0.10,hit_level-hit.z);
            return mix(fallback,textureSampleLevel(scene_color,linear_clamp,hit_uv,0.0).rgb,edge*confidence*dry);
        }
        previous_delta=delta;
        previous_distance=distance;
    }
    return fallback;
}
// Gradient of a continuous, phase-warped height field. Oblique, incommensurate
// wave vectors avoid the old world-X/world-Y crosshatch; the Gaussian pixel
// footprint removes unresolved wavelengths instead of letting them alias.
fn river_ripple(q:vec2<f32>,time:f32,dx:vec2<f32>,dy:vec2<f32>)->vec2<f32> {
    let k=array<vec2<f32>,4>(vec2<f32>(1.7,0.8),vec2<f32>(-0.93,2.17),
        vec2<f32>(4.37,3.11),vec2<f32>(-3.53,5.41));
    let height=array<f32,4>(0.075,0.060,0.012,0.009);
    let drift=array<f32,4>(0.6,-0.4,-1.0,0.8);
    let warp_k=vec2<f32>(0.19,-0.13);
    let warp_phase=dot(q,warp_k)-time*0.12;
    let warp=sin(warp_phase)*0.65;
    let warp_grad=cos(warp_phase)*0.65*warp_k;
    var gradient=vec2<f32>(0.0);
    for(var i=0u;i<4u;i++) {
        let w=1.0+f32(i)*0.37;
        let phase=dot(q,k[i])+drift[i]*time+warp*w+f32(i)*1.73;
        let g=k[i]+warp_grad*w;
        let span=vec2<f32>(dot(g,dx),dot(g,dy));
        let filtered=exp(-0.125*dot(span,span));
        gradient+=g*(height[i]*cos(phase)*filtered);
    }
    return gradient;
}
struct WaterOut { @location(0) direct:vec4<f32>, @location(1) albedo:vec4<f32>, @location(2) normal:vec4<f32> };
@fragment fn fs_main(in:WaterVertex)->WaterOut {
    var o:WaterOut;
    let uv=in.clip.xy*frame.resolution.zw;
    let view=normalize(frame.camera_pos.xyz-in.world);
    let wood=in.kind>1.5;
    let time=frame.exposure.z*water.surface.y;
    let speed=length(in.flow);
    let direction=in.flow/max(speed,0.001);
    // Two bounded advection phases: flow gradients cannot grow with the
    // minutes spent in the window. A phase has zero weight at its reset.
    let phase=fract(time/6.0);
    let qa=in.world.xy-in.flow*(phase*6.0);
    let qb=in.world.xy-in.flow*(fract(phase+0.5)*6.0);
    let phase_blend=abs(phase*2.0-1.0);
    let q=in.world.xy; // Stable, world-locked foam coverage.
    let lake=clamp(in.kind,0.0,1.0);
    let calm=mix(1.0,0.06,lake);
    // Broad, low-amplitude lake ripples keep the opposite shore legible in SSR.
    let wave_q=q*mix(1.0,0.15,lake);
    let amp=water.surface.x*calm;
    var n=normalize(vec3<f32>(amp*(sin(dot(wave_q,vec2<f32>(1.7,0.8))+time*0.6)*0.16+sin(wave_q.y*6.2-time)*0.07),amp*(cos(dot(wave_q,vec2<f32>(0.6,2.2))-time*0.4)*0.16+cos(wave_q.x*5.7+time)*0.07),1.0));
    let qa_dx=dpdx(qa); let qa_dy=dpdy(qa);
    let qb_dx=dpdx(qb); let qb_dy=dpdy(qb);
    if lake<1.0 {
        let ga=river_ripple(qa,time,qa_dx,qa_dy);
        let gb=river_ripple(qb,time,qb_dx,qb_dy);
        let river_n=normalize(vec3<f32>(-amp*mix(ga,gb,phase_blend),1.0));
        n=normalize(mix(river_n,n,smoothstep(0.0,1.0,lake)));
    }
    // Derivatives stay in uniform flow, including bridge pixels.
    let world_dx=dpdx(in.world);
    let world_dy=dpdy(in.world);
    let geometric=normalize(cross(world_dx,world_dy));
    let surface_n=normalize(in.surface_normal);
    let surface_t=normalize(vec3<f32>(surface_n.z,0.0,-surface_n.x));
    if lake<0.5 {n=normalize(surface_t*n.x+cross(surface_n,surface_t)*n.y+surface_n*n.z);}
    let rapid=clamp(in.foam,0.0,1.0)*(1.0-lake)
        *(1.0-smoothstep(80.0,140.0,distance(frame.camera_pos.xyz,in.world)));
    let grid_uv=(in.world.xy/frame.world.z+0.5)/frame.world.w;
    var bed=textureSampleLevel(bed_height,linear_clamp,grid_uv,0.0).r;
    let resolved=1.0-smoothstep(80.0,140.0,distance(frame.camera_pos.xyz,in.world));
    if resolved>0.0 {bed=mix(bed,c1_height(bed_height,in.world.xy/frame.world.z),resolved);}
    let depth=in.world.z-0.015-bed;
    let depth_footprint=fwidth(depth);
    let normal_dx=dpdx(n);
    let normal_dy=dpdy(n);
    var color=vec3<f32>(0.0);
    if wood {
        n=select(-geometric,geometric,geometric.z>=0.0);
        let grain=0.75+0.25*sin(in.world.x*32.0+sin(in.world.y*1.7)*4.0);
        color=vec3<f32>(0.13,0.085,0.045)*grain/PI*(sky_irradiance(n)*0.75+sun_illuminance()*max(dot(n,sun_direction()),0.0)*sun_shadow(in.world,n))*pre_exposure();
    } else {
        if depth<=0.001 {discard;}
        let sky=sky_irradiance(vec3<f32>(0.0,0.0,1.0))/PI;
        // A ripple face tilted past the mirror direction sends its ray back
        // into the water sheet itself (uphill on a sloping reach). That ray
        // would meet more water, never the bed or bank behind it: keep the
        // outgoing direction above the reach's own surface plane.
        let mirror_ray=reflect(-view,n);
        let reflected=normalize(mirror_ray+surface_n*max(0.08-dot(mirror_ray,surface_n),0.0));
        let fallback=sky*mix(vec3<f32>(0.3,0.48,0.78),vec3<f32>(0.7,0.78,0.92),pow(1.0-max(reflected.z,0.0),3.0))*pre_exposure();
        var reflection=vec3<f32>(0.0);
        let reflection_distance=distance(frame.camera_pos.xyz,in.world);
        if reflection_distance>250.0 {
            // Integrate the pixel's surface, view and ripple-normal footprint.
            // A point normal gives a zero-width reflected ray even when its
            // outgoing cone spans several bank / sky texels at long range.
            // Thin river ribbons need the central and edge sites as well as
            // the corners. Integrate the same reconstruction footprint with
            // a higher quadrature order, while broad lake pixels retain 2x2.
            let river=lake<0.5;
            let count=select(2,3,river);
            let nodes=array<f32,3>(-0.38729833,0.0,0.38729833);
            let weights=array<f32,3>(0.27777778,0.44444444,0.27777778);
            for (var y=0; y<count; y++) {
                for (var x=0; x<count; x++) {
                    var sub=(vec2<f32>(f32(x),f32(y))-0.5)*0.8660254;
                    var weight=0.25;
                    if river {sub=vec2<f32>(nodes[x],nodes[y])*1.5;weight=weights[x]*weights[y];}
                    let p=in.world+world_dx*sub.x+world_dy*sub.y;
                    let sn=normalize(n+normal_dx*sub.x+normal_dy*sub.y);
                    let sv=normalize(frame.camera_pos.xyz-p);
                    var sample=reflected_scene(p+sn*0.04,reflect(-sv,sn),fallback);
                    if water.surface.x>0.0 {
                        // Calm patches retain a central smooth-water lobe;
                        // unresolved capillary slopes add a finite spread.
                        // Keeping both avoids a coarse quartet missing a thin
                        // bank entirely and switching abruptly to all sky.
                        // Thin streams need a broader unresolved slope distribution than
                        // calm lakes; a narrow lobe leaves isolated all-sky bank pixels.
                        let capillary=vec3<f32>(sub*(mix(0.16,0.04,lake)*water.surface.x),0.0);
                        let rn=normalize(sn+capillary);
                        let rough=reflected_scene(p+rn*0.04,reflect(-sv,rn),fallback);
                        sample=mix(sample,rough,0.5);
                    }
                    reflection+=sample*weight;
                }
            }
            if reflection_distance<350.0 {
                let center=reflected_scene(in.world+n*0.04,reflected,fallback);
                reflection=mix(center,reflection,smoothstep(250.0,350.0,reflection_distance));
            }
        } else {
            reflection=fallback;
            // A reach steeper than about ten degrees is a chute, not a tilted
            // mirror: its coherent ripple faces otherwise smear grazing bank
            // and stem reflections into long dark streaks down the slope.
            let mirror=(1.0-smoothstep(0.35,0.8,rapid))*smoothstep(0.972,0.992,surface_n.z);
            if mirror>0.0 {reflection=mix(fallback,reflected_scene(in.world+n*0.04,reflected,fallback),mirror);}
        }
        let refracted=textureSampleLevel(scene_color,linear_clamp,clamp(uv+n.xy*0.003*min(depth,2.0),vec2<f32>(0.001),vec2<f32>(0.999)),0.0).rgb;
        let absorption=exp(-vec3<f32>(0.75,0.18,0.11)*depth*water.optical.x);
        let body=vec3<f32>(0.012,0.065,0.057)*sky*pre_exposure();
        let fresnel=0.02+0.98*pow(1.0-max(dot(n,view),0.0),5.0);
        color=mix(refracted*absorption+body*(1.0-absorption),reflection,clamp(fresnel*water.optical.y*(1.0-rapid*0.8),0.0,1.0));
        let glint=pow(max(dot(normalize(sun_direction()+view),n),0.0),mix(180.0,650.0,clamp(in.kind,0.0,1.0)));
        let sunlight=sun_illuminance()*cloud_transmittance(in.world)
            * sun_shadow(in.world,vec3<f32>(0.0,0.0,1.0));
        color+=sunlight*pre_exposure()*glint*0.16*(1.0-rapid*0.95);
        // World-space, warped multi-scale patches, never a sinusoidal grid.
        // Routing supplies changes in longitudinal slope, not slope itself:
        // a uniform incline is reflective water, not an evenly spaced rapid.
        let foam_q=q*0.22+vec2<f32>(sin(q.y*0.071),cos(q.x*0.093))*1.8;
        let pattern=edge_noise(foam_q)+0.35*edge_noise(q*0.71+vec2<f32>(8.3,2.1));
        // Metre-scale cells alone read as white slabs. While the pixel still
        // resolves them, break each patch into flow-aligned streaks and
        // sub-metre flecks; farther away keep the same mean cover.
        let foam_foot=max(length(world_dx.xy),length(world_dy.xy));
        let fine_w=clamp(0.45/max(foam_foot,1e-3)-0.5,0.0,1.0);
        let side=vec2<f32>(-direction.y,direction.x);
        let streak=edge_noise(vec2<f32>(dot(q,direction)*0.6,dot(q,side)*3.4)+vec2<f32>(5.2,1.3));
        let fleck=edge_noise(q*4.3+vec2<f32>(2.7,9.1));
        let fine=smoothstep(0.30,0.80,streak*0.65+fleck*0.35);
        let foam_cover=smoothstep(0.48,0.92,pattern);
        // Applied after the saturating clamp below: strong rapids otherwise
        // stay a solid slab whatever the fine pattern does.
        let foam_break=mix(0.72,0.25+0.95*fine,fine_w);
        let foam=water.optical.z*in.foam*foam_cover*(1.0-lake);
        let whitewater=(sky+sunlight*max(sun_direction().z,0.0)/PI)*pre_exposure()*0.8;
        color=mix(color,whitewater,clamp(foam,0.0,0.85)*foam_break);
        // A metre-wide wet wedge can be smaller than one distant pixel.
        // Integrate its coverage over the depth footprint before mixing a
        // high-contrast sky reflection with the opaque bank beneath it.
        let shore_width=max(max(water.optical.w,0.01),depth_footprint*2.0);
        let shore=smoothstep(0.0,shore_width,depth);
        color=mix(textureSampleLevel(scene_color,linear_clamp,uv,0.0).rgb,color,shore);
    }
    o.direct=vec4<f32>(color,1.0);o.albedo=vec4<f32>(0.0,0.0,0.0,1.0);o.normal=vec4<f32>(encode_normal(n),motion_vector(in.world,in.world));return o;
}
