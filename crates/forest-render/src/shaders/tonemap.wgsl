// ---- Filmic tonemap（ACES，Stephen Hill 擬合）。輸入已 pre-exposed 的 HDR。----

@group(0) @binding(0) var hdr_tex: texture_2d<f32>;
// x 對比、y 飽和度（1 = 不變）。
@group(0) @binding(1) var<uniform> grade: vec4<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vi: u32) -> VsOut {
    let uv = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    var o: VsOut;
    o.pos = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    return o;
}

fn rrt_odt_fit(v: vec3<f32>) -> vec3<f32> {
    let a = v * (v + 0.0245786) - 0.000090537;
    let b = v * (0.983729 * v + 0.4329510) + 0.238081;
    return a / b;
}

fn aces_fitted(c: vec3<f32>) -> vec3<f32> {
    // sRGB → ACES AP1 + RRT 飽和度。
    var v = vec3<f32>(
        dot(vec3<f32>(0.59719, 0.35458, 0.04823), c),
        dot(vec3<f32>(0.07600, 0.90834, 0.01566), c),
        dot(vec3<f32>(0.02840, 0.13383, 0.83777), c),
    );
    v = rrt_odt_fit(v);
    // ODT → sRGB。
    let o = vec3<f32>(
        dot(vec3<f32>(1.60475, -0.53108, -0.07367), v),
        dot(vec3<f32>(-0.10208, 1.10813, -0.00605), v),
        dot(vec3<f32>(-0.00327, -0.07276, 1.07602), v),
    );
    return clamp(o, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055, c * 12.92, c <= vec3<f32>(0.0031308));
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
}

@fragment
fn fs_tonemap(in: VsOut) -> @location(0) vec4<f32> {
    let at=vec2<i32>(in.pos.xy);
    let size=vec2<i32>(textureDimensions(hdr_tex));
    let center=textureLoad(hdr_tex,at,0).rgb;
    if grade.z>0.5 {
        let k=clamp(log2(1.0+center.r)/5.0,0.0,1.0);
        let color=clamp(vec3<f32>(1.5-abs(k*4.0-3.0),1.5-abs(k*4.0-2.0),1.5-abs(k*4.0-1.0)),vec3<f32>(0.0),vec3<f32>(1.0));
        return vec4<f32>(select(color,vec3<f32>(0.0),center.r<0.5),1.0);
    }
    var sum=vec3<f32>(0.0);
    var lo=center;var hi=center;
    let offsets=array<vec2<i32>,4>(vec2<i32>(-1,0),vec2<i32>(1,0),vec2<i32>(0,-1),vec2<i32>(0,1));
    for(var i=0u;i<4u;i++) {
        let c=textureLoad(hdr_tex,clamp(at+offsets[i],vec2<i32>(0),size-1),0).rgb;
        sum+=c;lo=min(lo,c);hi=max(hi,c);
    }
    let contrast=max(max((hi-lo).r,(hi-lo).g),(hi-lo).b);
    let amount=0.20/(1.0+contrast*4.0);
    let hdr=clamp(center+amount*(center-sum*0.25),lo,hi);
    var c = aces_fitted(max(hdr, vec3<f32>(0.0)));
    // 調色在顯示線性空間：飽和度繞亮度、對比繞中灰（0.18）。
    let luma = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    c = max(mix(vec3<f32>(luma), c, grade.y), vec3<f32>(0.0));
    c = clamp(0.18 * pow(c / 0.18, vec3<f32>(grade.x)), vec3<f32>(0.0), vec3<f32>(1.0));
    // 輸出是 sRGB 格式：在 sRGB 編碼空間加 ±1 LSB 的三角分佈抖動，再解回線性交給硬體編碼，
    // 讓天空等平滑漸層不出現 8-bit 色帶。
    let n = hash12(in.pos.xy) + hash12(in.pos.xy + vec2<f32>(17.3, 5.1)) - 1.0;
    let s = linear_to_srgb(c) + vec3<f32>(n / 255.0);
    let out = srgb_to_linear(clamp(s, vec3<f32>(0.0), vec3<f32>(1.0)));
    return vec4<f32>(out, 1.0);
}
