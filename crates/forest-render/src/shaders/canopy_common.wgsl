fn representation_noise(pixel:vec2<f32>)->f32 {
    let sample=select(0.0,frame.exposure.w%16.0,frame.taa.w>0.5);
    return fract(52.9829189*fract(dot(pixel+vec2<f32>(5.588238,3.137)*sample,vec2<f32>(0.06711056,0.00583715))));
}
