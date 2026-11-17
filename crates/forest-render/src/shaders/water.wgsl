// Water is drawn after opaque GI and before the shared fog/atmosphere composite.
struct WaterParams { optical:vec4<f32>, surface:vec4<f32> };
@group(1) @binding(0) var scene_color:texture_2d<f32>;
@group(1) @binding(1) var scene_depth:texture_depth_2d;
@group(1) @binding(2) var bed_height:texture_2d<f32>;
@group(1) @binding(3) var<uniform> water:WaterParams;
// Routed water depth (m) on the terrain grid; zero on dry cells.
@group(1) @binding(4) var water_depth:texture_2d<f32>;
// Screen-space refraction sampling coordinates; shared by depth and colour.
fn refraction_sample_uv(uv:vec2<f32>,offset:vec2<f32>,texel:vec2<f32>)->vec2<f32> {
    // Fade before looking up depth: clamping an off-screen candidate repeats
    // the last bed row/column and validates a different ray from the colour.
    // Reserve the linear filter footprint. At the outer pixel centre the
    // offset is exactly zero; smoothstep gives a C1 transition on all sides.
    let room=max(min(uv,1.0-uv)-0.5*texel,vec2<f32>(0.0));
    let fade=smoothstep(vec2<f32>(0.0),max(vec2<f32>(0.025),2.0*abs(offset)),room);
    return uv+offset*min(fade.x,fade.y);
}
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
// Value noise with its analytic gradient (quintic fade: C2, no lattice creases
// in a reflected normal). Returns (value-0.5, d/dx, d/dy).
fn water_noised(p:vec2<f32>)->vec3<f32> {
    let i=floor(p); let f=p-i; let c=vec2<i32>(i);
    let u=f*f*f*(f*(f*6.0-15.0)+10.0);
    let du=30.0*f*f*(f*(f-2.0)+1.0);
    let a=edge_hash(c); let b=edge_hash(c+vec2<i32>(1,0));
    let d=edge_hash(c+vec2<i32>(0,1)); let e=edge_hash(c+vec2<i32>(1,1));
    return vec3<f32>(a+(b-a)*u.x+(d-a)*u.y+(a-b-d+e)*u.x*u.y-0.5,
        du*vec2<f32>((b-a)+(a-b-d+e)*u.y,(d-a)+(a-b-d+e)*u.x));
}
// One octave of stream chop: gradient (per metre) of amplitude*noise(R q f).
// A fixed rotation per octave keeps lattice axes from lining up; the Gaussian
// footprint term removes wavelengths the pixel cannot resolve.
fn chop_octave(q:vec2<f32>,octave:u32,foot:f32)->vec2<f32> {
    let freq=array<f32,4>(0.42,0.95,2.15,4.9);
    let height=array<f32,4>(0.105,0.058,0.026,0.011);
    let rot=array<vec2<f32>,4>(vec2<f32>(0.819,0.574),vec2<f32>(-0.342,0.940),
        vec2<f32>(0.966,-0.259),vec2<f32>(0.423,0.906));
    let r=rot[octave]; let f=freq[octave];
    let n=water_noised(vec2<f32>(r.x*q.x-r.y*q.y,r.y*q.x+r.x*q.y)*f+f32(octave)*17.3);
    let span=f*foot;
    return vec2<f32>(r.x*n.y+r.y*n.z,-r.y*n.y+r.x*n.z)*(f*height[octave]*exp(-2.0*span*span));
}
// Irregular turbulent chop. Sums of a few sinusoids interfere into a regular
// lattice of sky-bright facets (a checkerboard on an inlet chute, evenly
// spaced transverse bars in a gorge). The largest eddies are standing waves
// held by the bed, so they stay world-locked and only breathe; finer chop
// rides the two bounded advection phases. Slopes along the flow are damped:
// the surface reads as streaks drawn out downstream, without rotating any
// kilometre-scale coordinate by a varying flow direction.
fn river_ripple(q:vec2<f32>,qa:vec2<f32>,qb:vec2<f32>,blend:f32,time:f32,
    direction:vec2<f32>,foot:f32)->vec2<f32> {
    let breathe=vec2<f32>(sin(time*0.31),cos(time*0.23))*0.35;
    var standing=chop_octave(q+breathe,0u,foot);
    var moving=vec2<f32>(0.0);
    for(var i=1u;i<4u;i++) {
        moving+=mix(chop_octave(qa,i,foot),chop_octave(qb,i,foot),blend);
    }
    // Two blended phases average to 1/sqrt(2) contrast mid-cycle; restore it.
    moving*=1.0/sqrt(blend*blend+(1.0-blend)*(1.0-blend));
    let g=standing+moving;
    return g-direction*(dot(g,direction)*0.55);
}
// Foam texture integrated along the local flow line: continuous streaks a few
// metres long, well below the 2 m routing grid in width.
fn foam_streak(q:vec2<f32>,direction:vec2<f32>)->f32 {
    var sum=0.0;
    for(var i=0;i<5;i++) {
        let s=(f32(i)-2.0)*0.55;
        sum+=edge_noise((q+direction*s)*1.9+vec2<f32>(5.2,1.3))
            +0.5*edge_noise((q+direction*s*0.5)*4.6+vec2<f32>(2.7,9.1));
    }
    return sum/7.5;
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
    // Short cycles and a capped drift: the offset is flow x elapsed time, so
    // where speed changes across the channel a long cycle shears the chop
    // into bright arcs. Fast water still reads as fast through the foam.
    let drift=in.flow*min(1.0,2.5/max(speed,0.001));
    let phase=fract(time/2.5);
    let qa=in.world.xy-drift*(phase*2.5);
    let qb=in.world.xy-drift*(fract(phase+0.5)*2.5);
    let phase_blend=abs(phase*2.0-1.0);
    let q=in.world.xy; // Stable, world-locked foam coverage.
    let lake=clamp(in.kind,0.0,1.0);
    let calm=mix(1.0,0.06,lake);
    // Broad, low-amplitude lake ripples keep the opposite shore legible in SSR.
    let wave_q=q*mix(1.0,0.15,lake);
    let amp=water.surface.x*calm;
    var n=normalize(vec3<f32>(amp*(sin(dot(wave_q,vec2<f32>(1.7,0.8))+time*0.6)*0.16+sin(wave_q.y*6.2-time)*0.07),amp*(cos(dot(wave_q,vec2<f32>(0.6,2.2))-time*0.4)*0.16+cos(wave_q.x*5.7+time)*0.07),1.0));
    let ripple_foot=max(length(dpdx(q)),length(dpdy(q)));
    if lake<1.0 {
        let g=river_ripple(q,qa,qb,phase_blend,time,direction*min(speed*4.0,1.0),ripple_foot);
        let river_n=normalize(vec3<f32>(-amp*g,1.0));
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
    // Routed bed depth determines surface existence and shore coverage. Opaque
    // stone silhouettes are not shores: their screen-space derivatives must
    // never widen the shore fade or discard the continuous water sheet.
    let depth=in.world.z-0.015-bed;
    var optical_depth=depth;
    if distance(frame.camera_pos.xyz,in.world)<40.0 {
        // Opaque depth includes the real stones. Raised submerged surfaces have
        // a shorter absorbing path than the underlying heightmap bed.
        let z=textureLoad(scene_depth,vec2<i32>(in.clip.xy),0);
        if z>0.0 {
            let clip=vec4<f32>(uv*vec2<f32>(2.0,-2.0)+vec2<f32>(-1.0,1.0),z,1.0);
            let point=frame.inv_view_proj*clip;
            optical_depth=min(depth,max(0.0,in.world.z-0.015-point.z/point.w));
        }
    }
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
        var refract_offset=n.xy*0.003*min(optical_depth,2.0);
        var optical_path=max(optical_depth,0.0);
        let optical_near=1.0-smoothstep(20.0,40.0,distance(frame.camera_pos.xyz,in.world));
        if optical_near>0.0 {
            // Snell's law in world space; project the difference from the
            // unrefracted bed intersection, so geometry perspective matters.
            let transmitted=refract(-view,n,1.0/1.333);
            let path=min(max(optical_depth,0.0)/max(-transmitted.z,0.25),8.0);
            let straight=in.world-view*(max(optical_depth,0.0)/max(view.z,0.25));
            let bent=in.world+transmitted*path;
            let a=frame.view_proj*vec4<f32>(straight,1.0);
            let b=frame.view_proj*vec4<f32>(bent,1.0);
            let delta=(b.xy/max(b.w,0.1)-a.xy/max(a.w,0.1))*vec2<f32>(0.5,-0.5);
            let offset=delta/max(1.0,length(delta)/0.012);
            refract_offset=mix(refract_offset,offset,optical_near);
            optical_path=mix(optical_path,path,optical_near);
        }
        var refract_uv=refraction_sample_uv(uv,refract_offset,frame.resolution.zw);
        if optical_near>0.0 {
            // Validate the actual, edge-faded colour coordinate. A foreground
            // bank/tree or missing depth uses the unshifted bed, never a
            // clamped off-screen colour sample.
            let z=textureLoad(scene_depth,vec2<i32>(refract_uv*frame.resolution.xy),0);
            let valid=z>0.0 && frame.camera_pos.w/z>(frame.view_proj*vec4<f32>(in.world,1.0)).w+0.02;
            if !valid { refract_uv=uv; }
        }
        let refracted=textureSampleLevel(scene_color,linear_clamp,refract_uv,0.0).rgb;
        let absorption=exp(-mix(vec3<f32>(0.75,0.18,0.11),vec3<f32>(0.85,0.23,0.14),optical_near)*optical_path*water.optical.x);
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
        var streak=0.5;
        if in.foam>0.0 && fine_w>0.0 {
            streak=mix(foam_streak(qa,direction),foam_streak(qb,direction),phase_blend);
            // Restore the contrast two blended phases lose mid-cycle.
            streak=0.5+(streak-0.5)/sqrt(phase_blend*phase_blend+(1.0-phase_blend)*(1.0-phase_blend));
        }
        // Resolved, the patch outline itself is frayed by the streaks; a
        // smooth metre-scale blob edge is what read as a white slab.
        let foam_cover=smoothstep(0.48,0.92,pattern+(streak-0.5)*1.1*fine_w);
        let fine=smoothstep(0.36,0.66,streak);
        // Applied after the saturating clamp below: strong rapids otherwise
        // stay a solid slab whatever the fine pattern does.
        let foam_break=mix(0.72,0.18+1.02*fine,fine_w);
        let foam=water.optical.z*in.foam*foam_cover*(1.0-lake);
        let whitewater=(sky+sunlight*max(sun_direction().z,0.0)/PI)*pre_exposure()*0.8;
        color=mix(color,whitewater,clamp(foam,0.0,0.85)*foam_break);
        // A metre-wide wet wedge can be smaller than one distant pixel.
        // Integrate its coverage over the depth footprint before mixing a
        // high-contrast sky reflection with the opaque bank beneath it.
        let shore_width=max(max(water.optical.w,0.01),depth_footprint*2.0);
        let shore=smoothstep(0.0,shore_width,depth);
        color=mix(textureSampleLevel(scene_color,linear_clamp,uv,0.0).rgb,color,shore);
        // Regression captures measure water coverage independently of stone
        // albedo, absorption and foam. No extra pass or attachment is needed.
        if water.surface.w>0.5 {color=vec3<f32>(shore,0.0,shore);}
    }
    o.direct=vec4<f32>(color,1.0);o.albedo=vec4<f32>(0.0,0.0,0.0,1.0);o.normal=vec4<f32>(encode_normal(n),motion_vector(in.world,in.world));return o;
}
