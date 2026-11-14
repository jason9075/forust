// A bounded 650m cloud slab; sky integration and a single-column shadow
// approximation sample the same moving 3D density. No hardware ray tracing.
fn cloud_hash(p:vec3<i32>)->f32 {
    var h=bitcast<u32>(p.x)*374761393u+bitcast<u32>(p.y)*668265263u+bitcast<u32>(p.z)*2246822519u;
    h=(h^(h>>13u))*1274126177u;h=h^(h>>16u);
    return f32(h&0x00ffffffu)/16777216.0;
}
fn cloud_noise(p:vec3<f32>)->f32 {
    let b=vec3<i32>(floor(p));let f=fract(p);let w=f*f*(3.0-2.0*f);
    let a=mix(mix(cloud_hash(b),cloud_hash(b+vec3<i32>(1,0,0)),w.x),mix(cloud_hash(b+vec3<i32>(0,1,0)),cloud_hash(b+vec3<i32>(1,1,0)),w.x),w.y);
    let c=mix(mix(cloud_hash(b+vec3<i32>(0,0,1)),cloud_hash(b+vec3<i32>(1,0,1)),w.x),mix(cloud_hash(b+vec3<i32>(0,1,1)),cloud_hash(b+vec3<i32>(1,1,1)),w.x),w.y);
    return mix(a,c,w.z);
}
fn cloud_density(world:vec3<f32>)->f32 {
    let p=(world-vec3<f32>(frame.exposure.z*vec2<f32>(8.0,3.0),0.0))*vec3<f32>(frame.clouds.z,frame.clouds.z,1.0/420.0);
    let n=cloud_noise(p)*0.75+cloud_noise(p*2.1+17.0)*0.18+cloud_noise(p*4.3+43.0)*0.07;
    let z=world.z-frame.clouds.y;
    let weather=cloud_noise(vec3<f32>(p.xy*0.6,17.0));
    let thickness=mix(350.0,1100.0,smoothstep(0.35,0.75,weather));
    let profile=smoothstep(0.0,100.0,z)*(1.0-smoothstep(thickness*0.6,thickness,z));
    return max(n-0.58,0.0)*8.0*profile;
}
fn cloud_transmittance(world:vec3<f32>)->f32 {
    if frame.clouds.x<0.5 || frame.sun_dir.z<0.08 || world.z>=frame.clouds.y { return 1.0; }
    let height=frame.clouds.y+300.0;
    let q=world.xy+frame.sun_dir.xy/frame.sun_dir.z*(height-world.z);
    return exp(-cloud_density(vec3<f32>(q,height))*2.5);
}
fn cloud_layer(dir:vec3<f32>)->vec4<f32> {
    if frame.clouds.x<0.5 || dir.z<0.02 { return vec4<f32>(0.0,0.0,0.0,1.0); }
    let entry=max((frame.clouds.y-frame.camera_pos.z)/dir.z,0.0);
    let exit=min((frame.clouds.y+1100.0-frame.camera_pos.z)/dir.z,40000.0);
    if exit<=entry { return vec4<f32>(0.0,0.0,0.0,1.0); }
    let step=(exit-entry)/64.0;
    let jitter=0.5;
    let ambient=sky_irradiance(vec3<f32>(0.0,0.0,1.0))/PI*0.6+sun_illuminance()/PI*0.22;
    let sun=sun_illuminance()/PI*0.65;
    var radiance=vec3<f32>(0.0);var trans=1.0;
    for(var i=0u;i<64u;i++) {
        let p=frame.camera_pos.xyz+dir*(entry+step*(f32(i)+jitter));
        let density=cloud_density(p);
        if density>0.001 {
            let light_density=cloud_density(p+frame.sun_dir.xyz*180.0);
            let opacity=(1.0-exp(-density*step*0.009))*(1.0-smoothstep(14000.0,40000.0,length(p-frame.camera_pos.xyz)));
            radiance+=trans*opacity*(ambient+sun*exp(-light_density*4.0));
            trans*=1.0-opacity;
        }
        if trans<0.01 { break; }
    }
    return vec4<f32>(radiance,trans);
}
