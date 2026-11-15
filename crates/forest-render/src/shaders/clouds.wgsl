// ---- 積雲：平的雲底 + 高度場雲頂（cloud_field.r），天空逐像素 ray march，地面雲影取同一個場。----
// 貼圖由 `clouds.rs` 產生：r 雲頂高度比例，g 花椰菜細節，b 絮狀細節。

const CLOUD_TILE: f32 = 32000.0; // 高度場的平鋪週期（m），= clouds.rs FIELD_TILE_M
const CLOUD_DEPTH: f32 = 1050.0;      // 最高的雲頂相對雲底（m）
const CLOUD_SIGMA: f32 = 0.010;       // 消光係數（1/m）

fn cloud_uv(xy: vec2<f32>) -> vec2<f32> {
    return (xy - frame.exposure.z * vec2<f32>(8.0, 3.0)) / CLOUD_TILE;
}

// 雲頂高度（相對雲底，m）。
fn cloud_top(xy: vec2<f32>, lod: f32) -> f32 {
    return textureSampleLevel(cloud_field, linear_repeat, cloud_uv(xy), lod).r * CLOUD_DEPTH;
}

// 地面 / 植被受到的太陽透射率（雲影）。薄雲邊緣半透，厚雲底下仍有前向散射的殘光。
fn cloud_transmittance(world: vec3<f32>) -> f32 {
    if frame.clouds.x < 0.5 || frame.sun_dir.z < 0.08 || world.z >= frame.clouds.y {
        return 1.0;
    }
    let l = frame.sun_dir.xyz;
    let q = world.xy + l.xy / l.z * (frame.clouds.y + 150.0 - world.z);
    let h = cloud_top(q, 2.5);
    return mix(1.0, 0.27, smoothstep(20.0, 420.0, h));
}

// 點 p 的密度 0..1。z = 相對雲底的高度。
// 取樣位置依高度做水平位移（domain warp）：側面不是直上直下的柱面，而是一層層鼓出的團塊。
fn cloud_density(xy: vec2<f32>, z: f32, lod: f32) -> f32 {
    if z <= 0.0 || z >= CLOUD_DEPTH {
        return 0.0;
    }
    let uv = cloud_uv(xy);
    let warp = textureSampleLevel(cloud_field, linear_repeat, uv * 6.0 + vec2<f32>(z, -z * 0.7) * 0.00035, lod + 2.6).gb - 0.5;
    let top = textureSampleLevel(cloud_field, linear_repeat, uv + warp * (230.0 / CLOUD_TILE), lod).r * CLOUD_DEPTH;
    if top <= z {
        return 0.0;
    }
    let detail = textureSampleLevel(cloud_field, linear_repeat, uv * 13.0 + vec2<f32>(z, -z) * 0.0004, lod + 3.7).gb;
    let edge = min((top - z) / 280.0, 1.0);
    let base = clamp(z / 40.0, 0.0, 1.0);
    // 邊緣不是一刀切的輪廓：密度由外往內緩升（外圈是半透明的絮狀水氣，被細節噪聲侵蝕成絲），
    // 核心才不透明。smoothstep 的平方讓最外圈特別稀薄。
    let shape = edge - (1.0 - detail.x) * 0.6 - (1.0 - detail.y) * 0.18 * (1.0 - edge);
    let soft = smoothstep(0.0, 0.62, shape);
    return soft * soft * base;
}

fn cloud_hg(c: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / (4.0 * PI * pow(max(1.0 + g2 - 2.0 * g * c, 1e-4), 1.5));
}

// 沿視線積分雲層。回傳 rgb = 輻射亮度（cd/m²，未曝光），a = 透射率。noise ∈ [0,1) 用來抖動步進起點。
fn cloud_march(dir: vec3<f32>, noise: f32) -> vec4<f32> {
    let cam = frame.camera_pos.xyz;
    let base = frame.clouds.y;
    if frame.clouds.x < 0.5 || dir.z < 0.012 || cam.z >= base {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let t0 = (base - cam.z) / dir.z;
    if t0 > 70000.0 {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let span = min(CLOUD_DEPTH / dir.z, 14000.0);
    let steps = 34u;
    let dt = span / f32(steps);
    // 步距越長取越粗的 mip：遠處的雲是預先濾過的平滑團塊，不會因取樣不足而閃爍。
    let lod = clamp(log2(dt / (CLOUD_TILE / 1024.0)) - 0.5, 0.0, 6.0);
    let l = frame.sun_dir.xyz;
    let cos_t = dot(dir, l);
    let e_sun = sun_illuminance();
    let phase = 0.21 + 0.45 * cloud_hg(cos_t, 0.55);
    let sky_up = sky_irradiance(vec3<f32>(0.0, 0.0, 1.0)) / PI;
    // 雲底受地面（森林）反射的光：偏暗的灰綠。
    let ground = (e_sun * max(l.z, 0.0) + sky_up * PI) / PI * vec3<f32>(0.07, 0.09, 0.07);
    var radiance = vec3<f32>(0.0);
    var trans = 1.0;
    var was_empty = true;
    for (var i = 0u; i < steps; i++) {
        var t = t0 + (f32(i) + noise) * dt;
        var seg = dt;
        var p = cam + dir * t;
        var dens = cloud_density(p.xy, p.z - base, lod);
        if dens <= 0.002 {
            was_empty = true;
            continue;
        }
        if was_empty && i > 0u {
            // 剛進入雲：二分找出表面，輪廓才不會隨抖動的步進起點跳動。
            var lo = t - dt;
            var hi = t;
            for (var k = 0; k < 4; k++) {
                let mid = 0.5 * (lo + hi);
                let q = cam + dir * mid;
                if cloud_density(q.xy, q.z - base, lod) > 0.002 {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            seg = t - hi + 0.25 * dt;
            t = hi + 0.1 * dt;
            p = cam + dir * t;
            dens = max(cloud_density(p.xy, p.z - base, lod), dens * 0.5);
        }
        was_empty = false;
        let z = p.z - base;
        let top = cloud_top(p.xy, lod);
        // 往太陽方向的光學深度：以高度場估計上方還有多厚的雲。
        let s1 = p + l * 160.0;
        let s2 = p + l * 480.0;
        let d1 = cloud_density(s1.xy, s1.z - base, lod + 1.0);
        let d2 = max(cloud_top(s2.xy, lod + 2.0) - (s2.z - base), 0.0);
        let depth = d1 * 200.0 + min(d2, 340.0) * 0.8 + max(top - z, 0.0) * 0.22;
        // Beer + powder：迎光面亮、深處暗，但不會全黑（多重散射）。
        let sun_t = exp(-depth * 0.0075) * 0.78 + exp(-depth * 0.0012) * 0.22;
        let hrel = clamp(z / max(top, 1.0), 0.0, 1.0);
        // 雲底與團塊之間的凹處收不到天空光：底部是藍灰色的暗面，體積感來自這個明暗差。
        let amb = sky_up * mix(0.30, 1.0, hrel * hrel) + ground * (1.0 - hrel);
        let lum = e_sun * phase * sun_t + amb * 1.05;
        let alpha = 1.0 - exp(-dens * CLOUD_SIGMA * seg);
        radiance += trans * alpha * lum;
        trans *= 1.0 - alpha;
        if trans < 0.02 {
            trans = 0.0;
            break;
        }
    }
    // 遠處的雲溶進霾裡（由呼叫端與天空亮度混合）。
    let fade = exp(-t0 / 26000.0);
    return vec4<f32>(radiance * fade, 1.0 - (1.0 - trans) * fade);
}
