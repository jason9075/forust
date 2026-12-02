// World-locked band heights. The coarse mesh represents the zero-detail
// parent; the three bands successively require 0.5, 0.25 and 0.125 m sampling.
const MICRO_REACH: f32 = 27.0;
const MICRO_SPACING: f32 = 0.125;
struct MicroRelief {
    layers: vec4<f32>, // litter, moss, tread and shoulder amplitude (m)
    shape: vec4<f32>,  // gain, wavelength (m), persistence and bank cutoff
};

fn micro_peak(cfg: MicroRelief) -> f32 {
    return max(0.001,max(max(cfg.layers.x,cfg.layers.y),max(cfg.layers.z,cfg.layers.w)));
}

fn micro_mix_bits(x: u32) -> u32 {
    var h = (x ^ (x >> 16u))*0x7feb352du;
    h = (h ^ (h >> 15u))*0x846ca68bu;
    return h ^ (h >> 16u);
}

fn micro_hash(p: vec2<i32>, seed: u32) -> f32 {
    let h = micro_mix_bits(bitcast<u32>(p.x) ^ micro_mix_bits(bitcast<u32>(p.y) ^ seed));
    return f32(h >> 8u) * (2.0 / 16777215.0) - 1.0;
}

fn micro_noise(p: vec2<f32>, seed: u32) -> f32 {
    let i = vec2<i32>(floor(p));
    let t = fract(p);
    let u = t*t*(3.0-2.0*t);
    return mix(
        mix(micro_hash(i,seed),micro_hash(i+vec2<i32>(1,0),seed),u.x),
        mix(micro_hash(i+vec2<i32>(0,1),seed),micro_hash(i+vec2<i32>(1,1),seed),u.x),
        u.y);
}

// The morph parameter is a mesh footprint in metres. Each octave hands off
// independently to its parent. The full-resolution surface stays stationary.
fn micro_bands(distance_m: f32, limit: f32) -> vec3<f32> {
    let spacing = MICRO_SPACING + clamp((distance_m-15.0)/12.0,0.0,1.0)*0.875;
    return 1.0-smoothstep(vec3<f32>(0.50,0.25,0.125)*limit,vec3<f32>(1.0,0.50,0.25)*limit,vec3<f32>(spacing));
}

fn micro_height(p: vec2<f32>, tread: f32, moisture: f32, water: f32, cfg: MicroRelief) -> vec3<f32> {
    let trail = 1.0-smoothstep(0.55,2.85,tread);
    let moss = smoothstep(0.48,0.75,moisture);
    let cover = 1.0-smoothstep(0.0,cfg.shape.w,water);
    let r = cfg.shape.z*mix(1.0,0.55,moss);
    let f = 1.0/cfg.shape.y;
    let n = vec3<f32>(micro_noise(p*f,0x4d21u),micro_noise(p*(f*2.0),0x9b39u),micro_noise(p*(f*4.0),0x7dc1u));
    let amp = mix(mix(cfg.layers.x,cfg.layers.y,moss),cfg.layers.z,trail);
    var h = n*vec3<f32>(1.0,r,r*r)*(amp/(1.0+r+r*r));
    // The 1.0 m drain and 1.3 m berm meet with zero slope. Their amplitudes
    // bound crossfall at maximum gain. Use the 0.25 m band for both so the
    // profile fades as its shortest lobe falls below four sample intervals.
    let drain = 1.0-smoothstep(0.0,0.50,abs(tread-1.05));
    let berm = 1.0-smoothstep(0.0,0.65,abs(tread-2.20));
    h.y += cfg.layers.w*(berm*(0.16+0.06*n.x)-0.26*drain);
    return h*cover;
}

fn micro_sample(p: vec2<f32>, uv: vec2<f32>, trail: vec4<f32>,
    trail_tex: texture_2d<f32>, aux: texture_2d<f32>, banks: texture_2d<f32>,
    depth: texture_2d<f32>, lin: sampler, cfg: MicroRelief) -> vec3<f32> {
    let wet = textureSampleLevel(banks,lin,uv,0.0).r;
    if wet >= cfg.shape.w || textureSampleLevel(depth,lin,uv,0.0).r > 0.0 {
        return vec3<f32>(0.0);
    }
    return micro_height(p,trail_distance(p,trail,trail_tex,lin),
        textureSampleLevel(aux,lin,uv,0.0).r,wet,cfg);
}

// The alternating grid is nested for power-of-two subdivisions. These three
// corners and weights describe the actual triangle containing p.
struct MicroTriangle {
    a: vec2<f32>,
    b: vec2<f32>,
    c: vec2<f32>,
    w: vec3<f32>,
};

fn micro_triangle(p: vec2<f32>, spacing: f32) -> MicroTriangle {
    let cell = floor(p/spacing);
    let q = cell*spacing;
    let f = p/spacing-cell;
    let x = vec2<f32>(spacing,0.0);
    let y = x.yx;
    if (i32(cell.x)+i32(cell.y))%2 == 0 {
        if f.y <= f.x { return MicroTriangle(q,q+x,q+x+y,vec3<f32>(1.0-f.x,f.x-f.y,f.y)); }
        return MicroTriangle(q,q+x+y,q+y,vec3<f32>(1.0-f.y,f.x,f.y-f.x));
    }
    if f.x+f.y <= 1.0 { return MicroTriangle(q,q+x,q+y,vec3<f32>(1.0-f.x-f.y,f.x,f.y)); }
    return MicroTriangle(q+x,q+x+y,q+y,vec3<f32>(1.0-f.y,f.x+f.y-1.0,1.0-f.x));
}

fn micro_root_offset(p: vec3<f32>, bands: u32, eye: vec3<f32>, cfg: vec2<f32>) -> f32 {
    let d2 = dot(p-eye,p-eye);
    if d2 >= MICRO_REACH*MICRO_REACH || bands == 0u { return 0.0; }
    return dot(unpack4x8snorm(bands).xyz*cfg.x,micro_bands(sqrt(d2),cfg.y));
}
