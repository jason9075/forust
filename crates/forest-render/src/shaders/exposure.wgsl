// ---- 自動曝光測光：HDR（已 pre-exposed）的中央加權對數平均亮度。單一 workgroup。----

@group(0) @binding(0) var hdr: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> meter: array<f32, 4>;

const GRID_X: u32 = 64u;
const GRID_Y: u32 = 36u;
var<workgroup> acc_l: array<f32, 256>;
var<workgroup> acc_w: array<f32, 256>;

@compute @workgroup_size(256)
fn meter_main(@builtin(local_invocation_index) lid: u32) {
    let dims = vec2<f32>(textureDimensions(hdr));
    var sl = 0.0;
    var sw = 0.0;
    for (var i = lid; i < GRID_X * GRID_Y; i += 256u) {
        let g = vec2<f32>(f32(i % GRID_X), f32(i / GRID_X));
        let uv = (g + 0.5) / vec2<f32>(f32(GRID_X), f32(GRID_Y));
        let c = textureLoad(hdr, vec2<i32>(uv * dims), 0).rgb;
        let lum = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
        // 中央加權，畫面上緣（多半是天空）權重較低。
        let d = (uv - vec2<f32>(0.5, 0.55)) * vec2<f32>(1.6, 2.0);
        let w = exp(-dot(d, d)) * mix(0.35, 1.0, smoothstep(0.0, 0.45, uv.y));
        // 高光（雲、天空）只算到比中灰亮約 1.7 stop：亮雲不會把地景壓暗。
        sl += w * clamp(log2(max(lum, 1e-6)), -12.0, -0.9);
        sw += w;
    }
    acc_l[lid] = sl;
    acc_w[lid] = sw;
    workgroupBarrier();
    for (var s = 128u; s > 0u; s >>= 1u) {
        if lid < s {
            acc_l[lid] += acc_l[lid + s];
            acc_w[lid] += acc_w[lid + s];
        }
        workgroupBarrier();
    }
    if lid == 0u {
        meter[0] = acc_l[0] / max(acc_w[0], 1e-6);
    }
}
