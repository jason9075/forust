// ---- 積雲：天氣場控制覆蓋，多層圓團密度；天空與地面雲影共用靜態場。----
// R為相交球冠的雲頂，GB為侵蝕細節；只依世界位置與風平移取樣。

const CLOUD_TILE: f32 = 32000.0; // 高度場的平鋪週期（m），= clouds.rs FIELD_TILE_M
// 最高的雲頂相對雲底（m）與消光係數（1/m）來自調參：frame.clouds.zw。

// 低於山脊、或相機已進入／高於雲層時，由半解析度 air pass 共用消光積分。
fn cloud_air_weight() -> f32 {
    if frame.clouds.x < 0.5 { return 0.0; }
    if frame.clouds.y <= frame.volume.y { return 1.0; }
    // 在相機碰到雲底前連續交接，穿越雲底不切換成另一張硬邊畫面。
    return smoothstep(frame.clouds.y - 300.0, frame.clouds.y - 50.0, frame.camera_pos.z);
}

fn cloud_in_air() -> bool { return cloud_air_weight() > 0.0; }

fn cloud_uv(xy: vec2<f32>) -> vec2<f32> {
    return (xy - frame.cloud_shape.xy) / CLOUD_TILE;
}

// 雲頂高度（相對雲底，m）。
fn cloud_top(xy: vec2<f32>, lod: f32) -> f32 {
    return textureSampleLevel(cloud_field, linear_repeat, cloud_uv(xy), lod).r * frame.clouds.z;
}

// 地面 / 植被受到的太陽透射率（雲影）。薄雲邊緣半透，厚雲底下仍有前向散射的殘光。
fn cloud_transmittance(world: vec3<f32>) -> f32 {
    if frame.clouds.x < 0.5 || frame.sun_dir.z < 0.08 || world.z >= frame.clouds.y {
        return 1.0;
    }
    let l = frame.sun_dir.xyz;
    let q = world.xy + l.xy / l.z * (frame.clouds.y + 150.0 - world.z);
    let h = cloud_top(q, 2.5);
    return 1.0 - frame.cloud_shape.w * smoothstep(20.0, 300.0, h);
}

// 點 p 的密度 0..1。z = 相對雲底的高度。
// 取樣位置依高度做水平位移（domain warp）：側面不是直上直下的柱面，而是一層層鼓出的團塊。
fn cloud_density_at(xy: vec2<f32>, z: f32, lod: f32, fine: bool) -> f32 {
    if z <= -frame.cloud_profile.x || z >= frame.clouds.z + frame.cloud_profile.x {
        return 0.0;
    }
    let uv = cloud_uv(xy);
    let far_filter=1.5*smoothstep(15000.0,50000.0,distance(xy,frame.camera_pos.xy));
    let warp=textureSampleLevel(cloud_field,linear_repeat,uv*6.0+vec2<f32>(z,-z*0.7)*0.00003,lod+2.6).gb-0.5;
    let weather=textureSampleLevel(cloud_field,linear_repeat,uv+warp*(160.0/CLOUD_TILE),lod+far_filter);
    let top=weather.r*frame.clouds.z;
    let local_z=z-(weather.g+weather.b-1.0)*frame.cloud_profile.x;
    if top<=local_z {return 0.0;}
    // Erosion noise decorrelates with height in 180 m layers (two blended slices).
    // A continuous z-shear of one 2D slice drew parallel diagonal streaks through the deck.
    let zl=local_z/180.0;
    let k=floor(zl);
    let f=zl-k;
    let o=vec2<f32>(k*0.37,k*0.61);
    let duv=uv*25.0;
    var detail=textureSampleLevel(cloud_field,linear_repeat,duv+o,lod+3.1).gb;
    // Sun probes only need the bulk: one slice is enough there.
    if fine {
        detail=mix(detail,textureSampleLevel(cloud_field,linear_repeat,duv+o+vec2<f32>(0.37,0.61),lod+3.1).gb,f*f*(3.0-2.0*f));
    }
    let edge=min((top-local_z)/235.0,1.0);
    let soft=smoothstep(0.05,0.62,edge-((1.0-detail.x)*0.44+(1.0-detail.y)*0.22)*frame.cloud_shape.z);
    let base=smoothstep(0.0,frame.cloud_profile.y*(0.32+0.68*detail.y),local_z);
    return soft*base*weather.a;
}

fn cloud_density(xy: vec2<f32>, z: f32, lod: f32) -> f32 {
    return cloud_density_at(xy, z, lod, true);
}

fn cloud_hg(c: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / (4.0 * PI * pow(max(1.0 + g2 - 2.0 * g * c, 1e-4), 1.5));
}

// 沿視線積分雲層。回傳 rgb = 輻射亮度（cd/m²，未曝光），a = 透射率。noise ∈ [0,1) 用來抖動步進起點。
fn cloud_march(dir: vec3<f32>, noise: f32) -> vec4<f32> {
    let cam = frame.camera_pos.xyz;
    let base = frame.clouds.y;
    if frame.clouds.x < 0.5 || cloud_air_weight() >= 1.0 || dir.z < 0.012 || cam.z >= base {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let t0 = max(0.0,(base - frame.cloud_profile.x - cam.z) / dir.z);
    if t0 > 70000.0 {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let span = min((frame.clouds.z + 2.0*frame.cloud_profile.x) / dir.z, 14000.0);
    let steps = u32(clamp(ceil(span / 160.0), 30.0, 86.0));
    let dt = span / f32(steps);
    // 步距越長取越粗的 mip：遠處的雲是預先濾過的平滑團塊，不會因取樣不足而閃爍。
    let lod = clamp(log2(dt / (CLOUD_TILE / 1024.0)) - 0.5, 0.0, 6.0);
    let l = frame.sun_dir.xyz;
    let cos_t = dot(dir, l);
    let e_sun = sun_illuminance();
    let phase = 0.12 + 0.55 * cloud_hg(cos_t, 0.55);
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
        // Exact empty-space mip skip: mip 3 (250 m/texel, 500 m bilinear footprint > 160 m max warp)
        // is 0 only when all 64 underlying weather texels are strictly empty.
        let coarse_r = textureSampleLevel(cloud_field, linear_repeat, cloud_uv(p.xy), max(lod + 2.0, 3.0)).r;
        if coarse_r <= 0.001 {
            was_empty = true;
            continue;
        }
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
            seg = t + 0.5 * dt - hi;
            t = hi + 0.5 * seg;
            p = cam + dir * t;
            dens = cloud_density(p.xy, p.z - base, lod);
        }
        was_empty = false;
        let z = p.z - base;

        // Two sunward volume probes provide self-shadow within the overlapping lobes.
        let s1 = p + l * 160.0;
        let s2 = p + l * 480.0;
        let d1 = cloud_density_at(s1.xy, s1.z - base, lod + 1.0, false);
        let d2 = cloud_density_at(s2.xy, s2.z - base, lod + 2.0, false);
        let depth = dens * 72.0 + d1 * 235.0 + d2 * 160.0;
        // Beer + multi-scattering powder: crisp white sunlit cumulus cauliflower tops, cool shaded bases.
        let powder = 1.0 - 0.32 * exp(-dens * 5.5);
        let sun_t = (exp(-depth * 0.0056) * 0.68 + exp(-depth * 0.00105) * 0.36) * mix(1.0, powder, smoothstep(0.15, 0.85, clamp(z / frame.clouds.z, 0.0, 1.0)));
        let hrel = clamp(z / frame.clouds.z, 0.0, 1.0);
        // 雲底與團塊之間的凹處收不到天空光：底部是藍灰色的暗面，體積感來自這個明暗差。
        let amb = sky_up * vec3<f32>(0.94, 0.98, 1.06) * mix(0.26, 1.04, hrel * hrel) + ground * (1.0 - hrel);
        let silver = 1.0 + 0.42 * (1.0-dens) * pow(max(cos_t,0.0),7.0);
        // Sunlight reaching the flat base has crossed the whole column: grey underside.
        let lum = e_sun * phase * sun_t * silver * mix(0.50, 1.06, smoothstep(0.0, 0.34, hrel)) + amb * 1.06;
        let alpha = 1.0 - exp(-dens * frame.clouds.w * seg * (1.0 - cloud_air_weight()));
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
