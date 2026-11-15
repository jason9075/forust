fn representation_noise(pixel:vec2<f32>)->f32 {
    let sample=select(0.0,frame.exposure.w%16.0,frame.taa.w>0.5);
    return fract(52.9829189*fract(dot(pixel+vec2<f32>(5.588238,3.137)*sample,vec2<f32>(0.06711056,0.00583715))));
}
fn proxy_weight(distance_m:f32)->f32 {
    if frame.canopy.w<=frame.canopy.z { return 0.0; }
    return smoothstep(frame.canopy.z,frame.canopy.w,distance_m);
}
