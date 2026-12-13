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

@compute @workgroup_size(16, 16)
fn hiz_from_depth(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst = vec2<i32>(textureDimensions(hiz_dst));
    let id = vec2<i32>(gid.xy);
    if any(id >= dst) {
        return;
    }
    let src = vec2<i32>(textureDimensions(hiz_src_depth));
    var m: f32;
    if id.x < dst.x - 1 && id.y < dst.y - 1 {
        let lo = id * 2;
        let d00 = textureLoad(hiz_src_depth, lo, 0);
        let d10 = textureLoad(hiz_src_depth, lo + vec2<i32>(1, 0), 0);
        let d01 = textureLoad(hiz_src_depth, lo + vec2<i32>(0, 1), 0);
        let d11 = textureLoad(hiz_src_depth, lo + vec2<i32>(1, 1), 0);
        m = min(min(d00, d10), min(d01, d11));
    } else {
        let r = src_range(id, dst, src);
        m = min_depth(r[0], r[1]);
    }
    textureStore(hiz_dst, id, vec4<f32>(m));
}

@compute @workgroup_size(16, 16)
fn hiz_downsample(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst = vec2<i32>(textureDimensions(hiz_dst));
    let id = vec2<i32>(gid.xy);
    if any(id >= dst) {
        return;
    }
    let src = vec2<i32>(textureDimensions(hiz_src));
    var m: f32;
    if id.x < dst.x - 1 && id.y < dst.y - 1 {
        let lo = id * 2;
        let d00 = textureLoad(hiz_src, lo, 0).r;
        let d10 = textureLoad(hiz_src, lo + vec2<i32>(1, 0), 0).r;
        let d01 = textureLoad(hiz_src, lo + vec2<i32>(0, 1), 0).r;
        let d11 = textureLoad(hiz_src, lo + vec2<i32>(1, 1), 0).r;
        m = min(min(d00, d10), min(d01, d11));
    } else {
        let r = src_range(id, dst, src);
        m = min_hiz(r[0], r[1]);
    }
    textureStore(hiz_dst, id, vec4<f32>(m));
}
