// Experimental M5 volume path; separate entry points preserve mesh early-Z.
struct VoxelInfo { minimum:vec4<f32>, maximum:vec4<f32>, }
@group(1) @binding(10) var<storage,read> voxel_info:array<VoxelInfo>;
@group(1) @binding(11) var volumes:binding_array<texture_3d<f32>,VOXEL_COUNT>;
@group(2) @binding(0) var geometry_hiz:texture_2d<f32>;
@group(2) @binding(1) var voxel_occ_depth:texture_depth_2d;
struct VoxelVertex {
    @builtin(position) clip:vec4<f32>,
    @location(0) local:vec3<f32>,
    @location(1) @interpolate(flat) instance:u32,
    // Preserve the established two-lane stage IO layout; the second lane is zero.
    // A scalar carrier raised RTX 3080 Ti mid-view voxel cost by ~0.27 ms.
    @location(2) @interpolate(flat) blend:vec2<f32>,
};
@vertex
fn vs_voxel(@builtin(vertex_index) vid:u32,@builtin(instance_index) iid:u32,@builtin(draw_index) draw:u32)->VoxelVertex {
    let info=draw_info[dp.command_base.x+draw];
    let instance=visible[info.visible_first+iid];
    let inst=instances[instance];
    let volume=voxel_info[inst.asset];
    let ring=vid>>2u;
    let corner_xy=vec2<f32>(f32(vid&1u),f32((vid>>1u)&1u));
    let hull_bits=bitcast<u32>(volume.maximum.w);
    var z_frac=f32(ring)*0.5;
    var xy_scale=1.0;
    if hull_bits!=0u {
        let z_lo=f32(hull_bits&63u)/63.0;
        let z_mid=f32((hull_bits>>6u)&63u)/63.0;
        let z_hi=f32((hull_bits>>12u)&63u)/63.0;
        let s_bot=f32((hull_bits>>18u)&127u)/127.0;
        let s_top=f32((hull_bits>>25u)&127u)/127.0;
        z_frac=select(select(z_lo,z_mid,ring==1u),z_hi,ring>=2u);
        xy_scale=select(select(s_bot,1.0,ring==1u),s_top,ring>=2u);
    }
    let center_xy=(volume.minimum.xy+volume.maximum.xy)*0.5;
    let half_xy=(volume.maximum.xy-volume.minimum.xy)*0.5*xy_scale;
    let p=vec3<f32>(center_xy+(corner_xy*2.0-1.0)*half_xy,mix(volume.minimum.z,volume.maximum.z,z_frac));
    let world=grounded_pos(inst,instance_temporal[instance])+rotate_z(p,inst.yaw)*inst.scale;
    var out:VoxelVertex;
    out.clip=frame.view_proj*vec4<f32>(world,1.0);out.local=p;out.instance=instance;
    let packed=instance_temporal[instance].x;
    // Volume share times the instance's far coverage (1 for trees; staggered
    // fade-out for understorey volumes, T53).
    out.blend=vec2<f32>(f32((packed>>6u)&255u)/255.0*f32(packed&63u)/63.0,0.0);
    return out;
}
fn albedo_trans(n:vec3<f32>)->f32 { return 0.35*max(dot(-n,sun_direction()),0.0)+0.12; }
fn voxel_normal(v:vec3<f32>)->vec3<f32> {
    if dot(v,v)<1e-10 { return vec3<f32>(0.0,0.0,1.0); }
    return normalize(v);
}
struct VoxelOutput {
    @location(0) direct:vec4<f32>,
    @location(1) albedo:vec4<f32>,
    @location(2) normal:vec4<f32>,
    @builtin(frag_depth) depth:f32,
};
// Ray-march step in cells along the dominant axis.
const VOXEL_STEP_CELLS:f32=1.2;
@fragment
fn fs_voxel(in:VoxelVertex,@builtin(front_facing) front:bool)->VoxelOutput {
    if !front || (in.blend.x+in.blend.y)<=0.0 { discard; }
    // Reverse-Z min pyramid is conservative over all four full-size pixels, and
    // voxel_occ_depth holds closer half-res voxel bands drawn earlier this pass.
    // Reject occluded boxes before any volume reads; frag_depth otherwise
    // prevents the hardware from doing early depth rejection for ray marching.
    let hs=vec2<i32>(textureDimensions(geometry_hiz));
    let px=clamp(vec2<i32>(in.clip.xy),vec2<i32>(0),hs-1);
    let hz=textureLoad(geometry_hiz,px,0).r;
    let vd=textureLoad(voxel_occ_depth,px,0);
    let occ=max(hz,vd);
    if occ>0.0 && in.clip.z<occ { discard; }
    let inst=instances[in.instance];
    let info=voxel_info[inst.asset];
    let volume=u32(info.minimum.w);
    let minimum=info.minimum.xyz;let maximum=info.maximum.xyz;let extent=maximum-minimum;
    let hull_bits=bitcast<u32>(info.maximum.w);
    var box_min=minimum;var box_max=maximum;
    if hull_bits!=0u {
        box_min.z=mix(minimum.z,maximum.z,f32(hull_bits&63u)/63.0);
        box_max.z=mix(minimum.z,maximum.z,f32((hull_bits>>12u)&63u)/63.0);
    }
    // Micro-relief root offset, as the mesh (T58).
    let root=grounded_pos(inst,instance_temporal[in.instance]);
    let cam_delta=frame.camera_pos.xyz-root;
    let dist=length(cam_delta);
    let cam=rotate_z(cam_delta,-inst.yaw)/inst.scale;
    let ray=normalize(in.local-cam);
    let inv=1.0/(sign(ray)*max(abs(ray),vec3<f32>(1e-6))+vec3<f32>(1e-20));
    let t0=(box_min-cam)*inv;let t1=(box_max-cam)*inv;
    let near=min(t0,t1);let far=max(t0,t1);
    let entry=max(max(near.x,near.y),near.z);let exit=min(min(far.x,far.y),far.z);
    if exit<=max(entry,0.0) { discard; }
    let dimensions=vec3<f32>(textureDimensions(volumes[volume]));
    let cell=extent/dimensions;
    let min_cell_world=max(min(min(cell.x,cell.y),cell.z)*inst.scale,0.02);
    let half_px_world=dist/max(frame.proj[1].y*f32(hs.y)*0.5,1.0);
    let step_cells=clamp(max(VOXEL_STEP_CELLS,(half_px_world/min_cell_world)*0.65),VOXEL_STEP_CELLS,2.6);
    let step=step_cells/max(max(abs(ray.x)/cell.x,abs(ray.y)/cell.y),abs(ray.z)/cell.z);
    // Stochastic transparency: a pixel keeps the crown with probability equal
    // to the ray's opacity, so voxel crowns keep the leaf geometry's sky gaps
    // (TAA resolves the dither). The ray stops as soon as it crosses its
    // per-pixel threshold, so dense crowns cost few samples.
    let keep=max(representation_noise(in.clip.xy+vec2<f32>(71.0,29.0))*0.95,0.02);
    var t=max(entry,0.0)+0.5*step;var opacity=0.0;var color=vec3<f32>(0.0);var hit=t;
    for(var i=0u;i<128u;i++) {
        if t>=exit || opacity>=keep { break; }
        let uv=(cam+ray*t-minimum)/extent;
        let sample=textureLoad(volumes[volume],clamp(vec3<i32>(uv*dimensions),vec3<i32>(0),vec3<i32>(dimensions)-1),0);
        // A cell stores the fraction of a one-cell path its leaves block; a
        // step of `step_cells` cells transmits (1-a)^step_cells. No gain.
        let alpha=1.0-pow(1.0-min(sample.a,0.999),step_cells);
        let weight=(1.0-opacity)*alpha;
        hit=t;
        color+=sample.rgb*weight;opacity+=weight;t+=step;
    }
    if opacity<keep { discard; }
    let local=cam+ray*hit;
    let uv=clamp((local-minimum)/extent,vec3<f32>(0.0),vec3<f32>(1.0));
    let radial=(local-(minimum+maximum)*0.5)/max(extent*0.5,vec3<f32>(0.01));
    let radial_n=voxel_normal(radial+vec3<f32>(0.0,0.0,0.1));
    var local_n=radial_n;
    if dist<950.0 {
        let texel=1.0/dimensions;
        let ac=textureSampleLevel(volumes[volume],linear_clamp,uv,0.0).a;
        let gx=textureSampleLevel(volumes[volume],linear_clamp,uv+vec3<f32>(texel.x,0.0,0.0),0.0).a-ac;
        let gy=textureSampleLevel(volumes[volume],linear_clamp,uv+vec3<f32>(0.0,texel.y,0.0),0.0).a-ac;
        let gz=textureSampleLevel(volumes[volume],linear_clamp,uv+vec3<f32>(0.0,0.0,texel.z),0.0).a-ac;
        let grad_n=voxel_normal(-vec3<f32>(gx,gy,gz)*2.0+radial_n*0.3);
        local_n=voxel_normal(mix(grad_n,radial_n,smoothstep(650.0,950.0,dist)));
    }
    let n=rotate_z(local_n,inst.yaw);
    let world=root+rotate_z(local,inst.yaw)*inst.scale;
    var albedo=color/max(opacity,1e-4);
    // v1 volumes contain factors only; white generic materials have no leaf
    // texels. Use the documented provisional crown palette for those cells.
    if min(min(albedo.r,albedo.g),albedo.b)>0.35 && max(max(albedo.r,albedo.g),albedo.b)-min(min(albedo.r,albedo.g),albedo.b)<0.15 {
        albedo=CANOPY_ALBEDO;
    }
    let tint=vec3<f32>(f32(inst.tint&255u),f32((inst.tint>>8u)&255u),f32((inst.tint>>16u)&255u))/128.0;
    albedo=canopy_reflectance(albedo*tint*crown_top_tint(uv.z));
    // Self-shadow: leaves inside a geometry crown sit in the shade of the
    // leaves above them. March from the hit toward the sun through the same
    // volume so the voxel crown is not lit as an opaque, fully sunlit shell.
    let to_sun=rotate_z(sun_direction(),-inst.yaw);
    let base_step=VOXEL_STEP_CELLS/max(max(abs(ray.x)/cell.x,abs(ray.y)/cell.y),abs(ray.z)/cell.z);
    let sun_taps=select(select(3u,2u,dist>650.0),1u,dist>1200.0);
    let tap_scale=3.0/f32(sun_taps);
    let sun_step=base_step*4.0*tap_scale;
    var sun_t=0.0;
    for(var i=1u;i<=sun_taps;i++) {
        // Filtered samples average 2x2x2 cells, enough for a soft occlusion term.
        let q=(local+to_sun*sun_step*f32(i)-minimum)/extent;
        if any(q<vec3<f32>(0.0)) || any(q>vec3<f32>(1.0)) { break; }
        let a=textureSampleLevel(volumes[volume],linear_clamp,q,0.0).a;
        sun_t+=(1.0-sun_t)*(1.0-pow(1.0-min(a,0.999),VOXEL_STEP_CELLS*4.0*tap_scale));
    }
    // T47 crown self-shadow, the same analytic ellipsoid as the geometry
    // leaves (veg_draw.wgsl: centre at 55% height, radius from the bounds), so
    // both LODs darken the far / under side alike. The 3-sample march above
    // rarely crosses a whole crown, and crowns seen from below were lit as if
    // every voxel faced the sun (plus full leaf transmission).
    let crown_dir=crown_ellipsoid_dir(assets[inst.asset],local);
    let self_shadow=mix(CROWN_SELF_SHADOW_FLOOR,1.0,smoothstep(-0.45,0.35,dot(normalize(crown_dir+vec3<f32>(0.0,0.0,1e-5)),to_sun)));
    let sunlight=sun_illuminance()*cloud_transmittance(world)*sun_shadow(world,n)*(1.0-sun_t)*self_shadow;
    // Wrapped diffuse plus leaf transmission, matching the geometry crowns' brightness.
    let radiance=albedo/PI*sunlight*(max(dot(n,sun_direction())*0.8+0.2,0.0)+albedo_trans(n));
    var out:VoxelOutput;
    // Geometry/voxel coverage [0,1], resolved from the instance, not hit depth.
    let coverage=in.blend.x+in.blend.y;
    out.direct=vec4<f32>(radiance*pre_exposure(),coverage);
    out.albedo=vec4<f32>(albedo,mix(0.3,0.8,uv.z));
    if u32(frame.zone.z)==5u { out.direct=vec4<f32>(debug_lod_color(6u)*2.5,coverage);out.albedo=vec4<f32>(0.0,0.0,0.0,1.0); }
    out.normal=vec4<f32>(encode_normal(n),motion_vector(world,world));
    let clip=frame.view_proj*vec4<f32>(world,1.0);out.depth=clip.z/clip.w;
    return out;
}
