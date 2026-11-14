// ---- Hi-Z 金字塔（reverse-Z：每個 texel 存區域內最小深度＝最遠）。----

@group(0) @binding(0) var hiz_src_depth: texture_depth_2d;
@group(0) @binding(1) var hiz_src: texture_2d<f32>;
@group(0) @binding(2) var hiz_dst: texture_storage_2d<r32float, write>;

fn min_depth(lo: vec2<i32>, hi: vec2<i32>) -> f32 {
    var m = 1.0;
    for (var y = lo.y; y <= hi.y; y++) {
        for (var x = lo.x; x <= hi.x; x++) {
            m = min(m, textureLoad(hiz_src_depth, vec2<i32>(x, y), 0));
        }
    }
    return m;
}

fn min_hiz(lo: vec2<i32>, hi: vec2<i32>) -> f32 {
    var m = 1.0;
    for (var y = lo.y; y <= hi.y; y++) {
        for (var x = lo.x; x <= hi.x; x++) {
            m = min(m, textureLoad(hiz_src, vec2<i32>(x, y), 0).r);
        }
    }
    return m;
}

fn src_range(id: vec2<i32>, dst: vec2<i32>, src: vec2<i32>) -> array<vec2<i32>, 2> {
    let lo = id * 2;
    var hi = lo + 1;
    // 來源為奇數邊長時，最後一個 texel 多涵蓋一列 / 一行。
    if id.x == dst.x - 1 {
        hi.x = src.x - 1;
    }
    if id.y == dst.y - 1 {
        hi.y = src.y - 1;
    }
    return array<vec2<i32>, 2>(lo, min(hi, src - 1));
}

@compute @workgroup_size(8, 8)
fn hiz_from_depth(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst = vec2<i32>(textureDimensions(hiz_dst));
    let id = vec2<i32>(gid.xy);
    if any(id >= dst) {
        return;
    }
    let r = src_range(id, dst, vec2<i32>(textureDimensions(hiz_src_depth)));
    textureStore(hiz_dst, id, vec4<f32>(min_depth(r[0], r[1])));
}

@compute @workgroup_size(8, 8)
fn hiz_downsample(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst = vec2<i32>(textureDimensions(hiz_dst));
    let id = vec2<i32>(gid.xy);
    if any(id >= dst) {
        return;
    }
    let r = src_range(id, dst, vec2<i32>(textureDimensions(hiz_src)));
    textureStore(hiz_dst, id, vec4<f32>(min_hiz(r[0], r[1])));
}
