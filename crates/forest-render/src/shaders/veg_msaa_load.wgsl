// Copies the single-sample opaque targets into the vegetation MSAA targets:
// every sample of a pixel starts as the terrain/voxel content already drawn.
@group(0) @binding(0) var src_hdr: texture_2d<f32>;
@group(0) @binding(1) var src_albedo: texture_2d<f32>;
@group(0) @binding(2) var src_normal: texture_2d<f32>;
@group(0) @binding(3) var src_depth: texture_depth_2d;
struct Out {
    @location(0) hdr: vec4<f32>, @location(1) albedo: vec4<f32>, @location(2) normal: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}
@vertex fn vs(@builtin(vertex_index) id: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((id << 1u) & 2u), f32(id & 2u));
    return vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}
@fragment fn fs(@builtin(position) p: vec4<f32>) -> Out {
    let at = vec2<i32>(p.xy);
    var o: Out;
    o.hdr = textureLoad(src_hdr, at, 0);
    o.albedo = textureLoad(src_albedo, at, 0);
    o.normal = textureLoad(src_normal, at, 0);
    o.depth = textureLoad(src_depth, at, 0);
    return o;
}
