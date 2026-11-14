fn representation_noise(pixel:vec2<f32>)->f32 {
    let p=vec2<u32>(floor(pixel));
    let sample=select(0u,u32(frame.exposure.w)%16u,frame.taa.w>0.5);
    var h=p.x+p.y*65537u+sample*747796405u;
    h=(h^(h>>16u))*2246822519u;h=(h^(h>>13u))*3266489917u;h=h^(h>>16u);
    return f32(h>>8u)/16777216.0;
}
fn proxy_weight(distance_m:f32)->f32 {
    if frame.canopy.w<=frame.canopy.z { return 0.0; }
    return smoothstep(frame.canopy.z,frame.canopy.w,distance_m);
}
fn canopy_palette(character:f32)->vec3<f32> {
    return vec3<f32>(0.045,0.13,0.022)*mix(0.84,1.16,clamp(character,0.0,1.0));
}
