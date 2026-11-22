// Resolves the vegetation MSAA targets back to the single-sample opaque
// targets. Radiance and albedo are box-averaged (the antialiased leaf edge);
// depth, normal and motion come from the nearest sample (reverse-Z: largest),
// because an averaged octahedral normal or depth describes no real surface.
@group(0) @binding(0) var ms_hdr: texture_multisampled_2d<f32>;
@group(0) @binding(1) var ms_albedo: texture_multisampled_2d<f32>;
@group(0) @binding(2) var ms_normal: texture_multisampled_2d<f32>;
@group(0) @binding(3) var ms_depth: texture_depth_multisampled_2d;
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
    let n = i32(textureNumSamples(ms_depth));
    var o: Out;
    o.hdr = vec4<f32>(0.0);
    o.albedo = vec4<f32>(0.0);
    o.depth = -1.0;
    for (var s = 0; s < n; s++) {
        o.hdr += textureLoad(ms_hdr, at, s);
        o.albedo += textureLoad(ms_albedo, at, s);
        let d = textureLoad(ms_depth, at, s);
        if d > o.depth {
            o.depth = d;
            o.normal = textureLoad(ms_normal, at, s);
        }
    }
    o.hdr /= f32(n);
    o.albedo /= f32(n);
    return o;
}
