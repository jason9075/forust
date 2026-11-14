@group(1) @binding(0) var output:texture_storage_2d<rgba16float,write>;
@compute @workgroup_size(8,8)
fn generate(@builtin(global_invocation_id) id:vec3<u32>) {
    let size=textureDimensions(output);
    if any(id.xy>=size) { return; }
    let uv=(vec2<f32>(id.xy)+0.5)/vec2<f32>(size);
    let phi=uv.x*2.0*PI;let theta=uv.y*0.5*PI;
    let dir=vec3<f32>(sin(theta)*cos(phi),sin(theta)*sin(phi),cos(theta));
    let cloud=cloud_layer(dir);
    textureStore(output,id.xy,vec4<f32>(min(cloud.rgb,vec3<f32>(60000.0)),cloud.a));
}
