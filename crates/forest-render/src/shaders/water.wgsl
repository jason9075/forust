// Water is drawn after opaque GI and before the shared fog/atmosphere composite.
struct WaterParams { optical:vec4<f32>, surface:vec4<f32> };
@group(1) @binding(0) var scene_color:texture_2d<f32>;
@group(1) @binding(1) var scene_depth:texture_depth_2d;
@group(1) @binding(2) var bed_height:texture_2d<f32>;
@group(1) @binding(3) var<uniform> water:WaterParams;
struct WaterVertex {
    @builtin(position) clip:vec4<f32>,
    @location(0) world:vec3<f32>, @location(1) flow:vec2<f32>,
    @location(2) foam:f32, @location(3) kind:f32,
};
@vertex fn vs_main(@location(0) position:vec3<f32>, @location(1) depth:f32,
    @location(2) flow:vec2<f32>, @location(3) foam:f32, @location(4) kind:f32)->WaterVertex {
    var o:WaterVertex; o.world=position; o.clip=frame.view_proj*vec4<f32>(position,1.0);
    o.flow=flow; o.foam=foam; o.kind=kind; return o;
}
fn reflected_scene(p:vec3<f32>,r:vec3<f32>,fallback:vec3<f32>)->vec3<f32> {
    if water.surface.z<0.5 {return fallback;}
    let dims=vec2<i32>(textureDimensions(scene_depth));
    var previous_delta=-1000.0;
    var previous_distance=0.0;
    for(var i=1u;i<=32u;i++) {
        let distance=0.6*f32(i)+0.45*f32(i*i);
        let q=p+r*distance; let clip=frame.view_proj*vec4<f32>(q,1.0);
        if clip.w<=0.0 {break;}
        let uv=clip.xy/clip.w*vec2<f32>(0.5,-0.5)+0.5;
        if any(uv<=vec2<f32>(0.01)) || any(uv>=vec2<f32>(0.99)) {break;}
        let z=textureLoad(scene_depth,clamp(vec2<i32>(uv*vec2<f32>(dims)),vec2<i32>(0),dims-1),0);
        if z<=0.0 {previous_delta=-1000.0; previous_distance=distance; continue;}
        let delta=clip.w-frame.camera_pos.w/z;
        if delta>=0.0 && previous_delta<0.0 && i>1u {
            // Refine the crossing before applying thickness. Testing only the
            // coarse march endpoint creates alternating hit/miss contour rings.
            var lo=previous_distance;
            var hi=distance;
            var hit_uv=uv;
            var hit_delta=delta;
            for(var j=0u;j<6u;j++) {
                let mid=(lo+hi)*0.5;
                let c=frame.view_proj*vec4<f32>(p+r*mid,1.0);
                let u=c.xy/c.w*vec2<f32>(0.5,-0.5)+0.5;
                let d=textureLoad(scene_depth,clamp(vec2<i32>(u*vec2<f32>(dims)),vec2<i32>(0),dims-1),0);
                let gap=c.w-frame.camera_pos.w/max(d,1e-10);
                if gap>=0.0 {hi=mid;hit_uv=u;hit_delta=gap;} else {lo=mid;}
            }
            let edge=smoothstep(0.0,0.12,min(min(hit_uv.x,hit_uv.y),min(1.0-hit_uv.x,1.0-hit_uv.y)));
            let confidence=1.0-smoothstep(0.3,1.5,hit_delta);
            return mix(fallback,textureSampleLevel(scene_color,linear_clamp,hit_uv,0.0).rgb,edge*confidence);
        }
        previous_delta=delta;
        previous_distance=distance;
    }
    return fallback;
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
    let q=in.world.xy-direction*time*speed;
    let lake=clamp(in.kind,0.0,1.0);
    let calm=mix(1.0,0.06,lake);
    // Broad, low-amplitude lake ripples keep the opposite shore legible in SSR.
    let wave_q=q*mix(1.0,0.15,lake);
    let amp=water.surface.x*calm;
    var n=normalize(vec3<f32>(amp*(sin(dot(wave_q,vec2<f32>(1.7,0.8))+time*0.6)*0.16+sin(wave_q.y*6.2-time)*0.07),amp*(cos(dot(wave_q,vec2<f32>(0.6,2.2))-time*0.4)*0.16+cos(wave_q.x*5.7+time)*0.07),1.0));
    // Derivatives stay in uniform flow, including bridge pixels.
    let world_dx=dpdx(in.world);
    let world_dy=dpdy(in.world);
    let geometric=normalize(cross(world_dx,world_dy));
    let grid_uv=(in.world.xy/frame.world.z+0.5)/frame.world.w;
    let bed=textureSampleLevel(bed_height,linear_clamp,grid_uv,0.0).r;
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
        let reflected=reflect(-view,n);
        let fallback=sky*mix(vec3<f32>(0.3,0.48,0.78),vec3<f32>(0.7,0.78,0.92),pow(1.0-max(reflected.z,0.0),3.0))*pre_exposure();
        var reflection=vec3<f32>(0.0);
        let reflection_distance=distance(frame.camera_pos.xyz,in.world);
        if reflection_distance>250.0 {
            // Integrate the pixel's surface, view and ripple-normal footprint.
            // A point normal gives a zero-width reflected ray even when its
            // outgoing cone spans several bank / sky texels at long range.
            for (var y=0; y<2; y++) {
                for (var x=0; x<2; x++) {
                    let sub=(vec2<f32>(f32(x),f32(y))-0.5)*0.57735027;
                    let p=in.world+world_dx*sub.x+world_dy*sub.y;
                    let sn=normalize(n+normal_dx*sub.x+normal_dy*sub.y);
                    let sv=normalize(frame.camera_pos.xyz-p);
                    reflection+=reflected_scene(p+sn*0.04,reflect(-sv,sn),fallback)*0.25;
                }
            }
            if reflection_distance<350.0 {
                let center=reflected_scene(in.world+n*0.04,reflected,fallback);
                reflection=mix(center,reflection,smoothstep(250.0,350.0,reflection_distance));
            }
        } else {
            reflection=reflected_scene(in.world+n*0.04,reflected,fallback);
        }
        let refracted=textureSampleLevel(scene_color,linear_clamp,clamp(uv+n.xy*0.003*min(depth,2.0),vec2<f32>(0.001),vec2<f32>(0.999)),0.0).rgb;
        let absorption=exp(-vec3<f32>(0.75,0.18,0.11)*depth*water.optical.x);
        let body=vec3<f32>(0.012,0.065,0.057)*sky*pre_exposure();
        let fresnel=0.02+0.98*pow(1.0-max(dot(n,view),0.0),5.0);
        color=mix(refracted*absorption+body*(1.0-absorption),reflection,clamp(fresnel*water.optical.y,0.0,1.0));
        let glint=pow(max(dot(normalize(sun_direction()+view),n),0.0),mix(180.0,650.0,clamp(in.kind,0.0,1.0)));
        let sunlight=sun_illuminance()*cloud_transmittance(in.world)
            * sun_shadow(in.world,vec3<f32>(0.0,0.0,1.0));
        color+=sunlight*pre_exposure()*glint*0.16;
        // World-space, warped multi-scale patches, never a sinusoidal grid.
        // Routing supplies changes in longitudinal slope, not slope itself:
        // a uniform incline is reflective water, not an evenly spaced rapid.
        let foam_q=q*0.22+vec2<f32>(sin(q.y*0.071),cos(q.x*0.093))*1.8;
        let pattern=edge_noise(foam_q)+0.35*edge_noise(q*0.71+vec2<f32>(8.3,2.1));
        let foam_cover=smoothstep(0.48,0.92,pattern);
        let foam=water.optical.z*in.foam*foam_cover*(1.0-lake);
        let whitewater=(sky+sunlight*max(sun_direction().z,0.0)/PI)*pre_exposure()*0.8;
        color=mix(color,whitewater,clamp(foam,0.0,0.85));
        // A metre-wide wet wedge can be smaller than one distant pixel.
        // Integrate its coverage over the depth footprint before mixing a
        // high-contrast sky reflection with the opaque bank beneath it.
        let shore_width=max(max(water.optical.w,0.01),depth_footprint*2.0);
        let shore=smoothstep(0.0,shore_width,depth);
        color=mix(textureSampleLevel(scene_color,linear_clamp,uv,0.0).rgb,color,shore);
    }
    o.direct=vec4<f32>(color,1.0);o.albedo=vec4<f32>(0.0,0.0,0.0,1.0);o.normal=vec4<f32>(encode_normal(n),motion_vector(in.world,in.world));return o;
}
