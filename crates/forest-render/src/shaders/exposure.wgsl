// HDR centre-weighted logarithmic meter plus a continuous bright-region mean.
// Both fit the existing single workgroup and 16-byte readback.
@group(0) @binding(0) var hdr: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> meter: array<f32, 4>;
const GRID_X: u32 = 64u;
const GRID_Y: u32 = 36u;
var<workgroup> acc_l: array<f32, 256>;
var<workgroup> acc_w: array<f32, 256>;
var<workgroup> bright_l: array<f32, 256>;
var<workgroup> bright_w: array<f32, 256>;

@compute @workgroup_size(256)
fn meter_main(@builtin(local_invocation_index) lid: u32) {
    let dims = vec2<f32>(textureDimensions(hdr));
    var sl = 0.0;
    var sw = 0.0;
    var hl = 0.0;
    var hw = 0.0;
    for (var i = lid; i < GRID_X * GRID_Y; i += 256u) {
        let g = vec2<f32>(f32(i % GRID_X), f32(i / GRID_X));
        let uv = (g + 0.5) / vec2<f32>(f32(GRID_X), f32(GRID_Y));
        let c = textureLoad(hdr, vec2<i32>(uv * dims), 0).rgb;
        let lum = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
        // Continuous weights avoid histogram-bin exposure oscillation. Clamp
        // individual contributions; a sun pixel must not dominate the sky gaps.
        let high = smoothstep(0.5, 1.0, lum);
        hl += min(lum, 8.0) * high;
        hw += high;
        // The original centre weighting and logarithmic key remain unchanged.
        let d = (uv - vec2<f32>(0.5, 0.55)) * vec2<f32>(1.6, 2.0);
        let w = exp(-dot(d, d)) * mix(0.35, 1.0, smoothstep(0.0, 0.45, uv.y));
        sl += w * clamp(log2(max(lum, 1e-6)), -12.0, -0.6);
        sw += w;
    }
    acc_l[lid] = sl;
    acc_w[lid] = sw;
    bright_l[lid] = hl;
    bright_w[lid] = hw;
    workgroupBarrier();
    for (var s = 128u; s > 0u; s >>= 1u) {
        if lid < s {
            acc_l[lid] += acc_l[lid + s];
            acc_w[lid] += acc_w[lid + s];
            bright_l[lid] += bright_l[lid + s];
            bright_w[lid] += bright_w[lid + s];
        }
        workgroupBarrier();
    }
    if lid == 0u {
        meter[0] = acc_l[0] / max(acc_w[0], 1e-6);
        meter[1] = bright_l[0] / max(bright_w[0], 1e-6);
        meter[2] = bright_w[0] / f32(GRID_X * GRID_Y);
    }
}
