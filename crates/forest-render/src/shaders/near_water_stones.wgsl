// Runtime instance category, outside RGB and the existing detail/host bits.
const RIPARIAN_STONE: u32 = 1u << 29u;

fn near_stone_coverage(distance_m:f32)->f32 {
    return 1.0-smoothstep(18.0,30.0,distance_m);
}
fn near_stone_sorting(speed_mps:f32,cascade:f32)->f32 {
    return max(smoothstep(0.2,1.5,speed_mps),clamp(cascade,0.0,1.0));
}
fn near_stone_scale(random:f32,sorting:f32,boulder:bool,height:f32)->f32 {
    if boulder {
        // Both authored boulders have the same exposed-height/diameter ratio.
        return mix(0.35,0.65,random)*0.925/max(height,0.925);
    }
    return mix(mix(0.18,0.42,random),mix(0.40,0.80,random),sorting);
}

// Stable instance variations shrink inside the existing conservative bounds.
fn near_stone_shape(rank:f32)->vec3<f32> {
    return mix(vec3<f32>(0.78,0.72,0.58),vec3<f32>(1.0,1.0,0.94),fract(rank*vec3<f32>(17.31,31.73,47.17)));
}
fn near_stone_rotation(rank:f32)->mat3x3<f32> {
    let a=(fract(rank*vec2<f32>(23.71,41.13))-0.5)*0.10;
    let x=mat3x3<f32>(vec3<f32>(1.0,0.0,0.0),vec3<f32>(0.0,cos(a.x),sin(a.x)),vec3<f32>(0.0,-sin(a.x),cos(a.x)));
    let y=mat3x3<f32>(vec3<f32>(cos(a.y),0.0,-sin(a.y)),vec3<f32>(0.0,1.0,0.0),vec3<f32>(sin(a.y),0.0,cos(a.y)));
    return y*x;
}

fn pcg2d(v_in: vec2<u32>) -> vec2<u32> {
    var v = v_in * 1664525u + 1013904223u;
    v.x += v.y * 1664525u;
    v.y += v.x * 1664525u;
    v = v ^ (v >> vec2<u32>(16u));
    v.x += v.y * 1664525u;
    v.y += v.x * 1664525u;
    v = v ^ (v >> vec2<u32>(16u));
    return v;
}

fn hash2i(p: vec2<i32>) -> f32 {
    return f32(pcg2d(bitcast<vec2<u32>>(p)).x) * (1.0 / 4294967296.0);
}

// value noise 與解析導數：(值 -1..1, d/dx, d/dy)。
fn noised(x: vec2<f32>) -> vec3<f32> {
    let pf = floor(x);
    let p = vec2<i32>(pf);
    let w = x - pf;
    let u = w * w * w * (w * (w * 6.0 - 15.0) + 10.0);
    let du = 30.0 * w * w * (w * (w - 2.0) + 1.0);
    let a = hash2i(p);
    let b = hash2i(p + vec2<i32>(1, 0));
    let c = hash2i(p + vec2<i32>(0, 1));
    let d = hash2i(p + vec2<i32>(1, 1));
    let k1 = b - a;
    let k2 = c - a;
    let k4 = a - b - c + d;
    let v = a + k1 * u.x + k2 * u.y + k4 * u.x * u.y;
    return vec3<f32>(v * 2.0 - 1.0, 2.0 * du * vec2<f32>(k1 + k4 * u.y, k2 + k4 * u.x));
}


fn wet_surface_level(height_tex:texture_2d<f32>,water_depth_tex:texture_2d<f32>,xy:vec2<f32>,meters_per_texel:f32) -> vec2<f32> {
    let q = xy / meters_per_texel;
    let base = vec2<i32>(floor(q));
    let f = fract(q);
    let dims = vec2<i32>(textureDimensions(height_tex));
    var sum = 0.0;
    var mass = 0.0;
    for (var y=0; y<2; y++) {
        for (var x=0; x<2; x++) {
            let g = clamp(base+vec2<i32>(x,y),vec2<i32>(0),dims-1);
            let d = textureLoad(water_depth_tex,g,0).r;
            if d > 0.002 {
                let w = select(1.0-f.x,f.x,x==1)*select(1.0-f.y,f.y,y==1);
                sum += (textureLoad(height_tex,g,0).r+d)*w;
                mass += w;
            }
        }
    }
    return vec2<f32>(sum/max(mass,1e-6),mass);
}
// Identical moving light field for relief and real stone surfaces.
fn water_caustic_wave(hit:vec2<f32>,optical_depth:f32,nl:f32,time:f32)->f32 {
    let warp=noised(hit*1.7+vec2<f32>(time*0.23,-time*0.17));
    let focus=noised(hit*4.2+warp.yz*0.28+vec2<f32>(-time*0.31,time*0.19));
    let ridge=1.0-smoothstep(0.025,0.16,abs(focus.x));
    return (ridge*1.8-0.22)*smoothstep(0.015,0.12,optical_depth)
        * exp(-optical_depth*0.9)*smoothstep(0.0,0.4,nl);
}
