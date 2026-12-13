// ---- 半解析度共用介質：林下空氣、谷霧、山嵐、與山相交的低雲。----
// 晴天保留 20 樣本短距離路徑；體積天氣取可調的平方分佈樣本，讀既有地形與 CSM。
// 輸出 rgb = 內散射（pre-exposed），a = 透射率；由 sky.wgsl 的合成 pass 深度感知上採樣。

struct AirParams {
    size: vec4<f32>,   // xy 半解析度大小
    fog: vec4<f32>,    // x 地表消光係數（1/m，霧林帶），y 高度尺度（m），z 最遠距離（m），w 霧林帶外的比例
};

@group(1) @binding(0) var<uniform> air: AirParams;
@group(1) @binding(1) var depth_full: texture_depth_2d;
@group(1) @binding(2) var height_tex: texture_2d<f32>;
@group(1) @binding(3) var out_air: texture_storage_2d<rgba16float, write>;

const AIR_STEPS: u32 = 20u;

fn air_view_ray(uv: vec2<f32>) -> vec3<f32> {
    let right = vec3<f32>(frame.view[0].x, frame.view[1].x, frame.view[2].x);
    let up = vec3<f32>(frame.view[0].y, frame.view[1].y, frame.view[2].y);
    let x = (uv.x * 2.0 - 1.0 + frame.proj[2].x) / frame.proj[0].x;
    let y = (1.0 - uv.y * 2.0 + frame.proj[2].y) / frame.proj[1].y;
    return right * x + up * y + frame.camera_forward.xyz;
}

fn air_ground(xy: vec2<f32>) -> f32 {
    let uv = (xy / frame.world.z + 0.5) / frame.world.w;
    // Distant terrain repeats with MirrorRepeat. Clamping here instead creates
    // a fictitious flat ridge at the edge height, with mist/cloud shadow bands
    // floating in front of the mirrored mountains.
    let mirrored = 1.0 - abs(fract(uv * 0.5) * 2.0 - 1.0);
    return textureSampleLevel(height_tex, linear_clamp, mirrored, 1.0).r;
}

// 太陽可見度：依視深選 cascade，一個硬體比較樣本（光束的柔邊來自步進抖動與 TAA）。
fn air_sun(world: vec3<f32>, depth: f32) -> f32 {
    let count = u32(shadow.params.w);
    var c = 0u;
    loop {
        if c >= count || depth < shadow.splits[c] {
            break;
        }
        c++;
    }
    if c >= count {
        return 1.0;
    }
    let clip = shadow.view_proj[c] * vec4<f32>(world, 1.0);
    let ndc = clip.xyz / clip.w;
    let uv = ndc.xy * vec2<f32>(0.5, -0.5) + 0.5;
    if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) || ndc.z > 1.0 {
        return 1.0;
    }
    return textureSampleCompareLevel(shadow_map, shadow_sampler, uv, i32(c), ndc.z);
}

// 地形上方的谷霧；連續噪聲只平移，頂面可從低谷露出，不以螢幕深度畫平面。
fn valley_density(p: vec3<f32>) -> f32 {
    let uv = (p.xy - frame.valley2.xy) * frame.valley2.z / 8.0;
    let n = textureSampleLevel(cloud_field, linear_repeat, uv, 1.0).gb;
    let detail = textureSampleLevel(cloud_field, linear_repeat, uv * 2.7, 1.0).b;
    let top = frame.valley.y + ((n.x + n.y) - 1.0 + (detail - 0.5) * 0.35) * frame.valley.w;
    return frame.valley.x * smoothstep(-0.5 * frame.valley.z, 0.5 * frame.valley.z, top - p.z);
}

// 迎風坡與稜線的貼地霧。風向上的地形差分同時提供坡向與凸稜偏好。
fn slope_mist(p: vec3<f32>, ground: f32) -> f32 {
    let h = max(p.z - ground, 0.0);
    if frame.mist.x <= 0.0 || p.z < ground || h > frame.mist.y * 6.0 { return 0.0; }
    let wind = frame.mist2.xy;
    let up = air_ground(p.xy + wind * 24.0);
    let down = air_ground(p.xy - wind * 24.0);
    let facing = smoothstep(0.02, 0.5, (up - down) / 48.0);
    let ridge = smoothstep(0.5, 5.0, 2.0 * ground - up - down);
    let windward = mix(1.0, max(facing, ridge) * 0.9 + 0.1, frame.mist.z);
    let uv = (p.xy - wind * (frame.mist2.w - h * 1.5)) * frame.mist2.z / 8.0;
    let noise = textureSampleLevel(cloud_field, linear_repeat, uv, 1.0).gb;
    let patches = mix(1.0, smoothstep(0.25, 0.8, noise.x * 0.65 + noise.y * 0.35), frame.mist.w);
    let elevation = frame.zone.x + ground;
    let belt = smoothstep(1400.0, 1600.0, elevation) * (1.0 - smoothstep(2400.0, 2600.0, elevation));
    return frame.mist.x * exp(-h / frame.mist.y) * windward * patches * mix(frame.zone.w, 1.0, belt);
}

@compute @workgroup_size(8, 8)
fn march(@builtin(global_invocation_id) gid: vec3<u32>) {
    let hs = vec2<u32>(air.size.xy);
    if any(gid.xy >= hs) {
        return;
    }
    let px = vec2<i32>(gid.xy);
    let cam = frame.camera_pos.xyz;
    let scale_h = air.fog.y;
    let low_clouds = cloud_in_air();
    let volumes = frame.valley.x > 0.0 || frame.mist.x > 0.0 || low_clouds;
    let reach = select(air.fog.z, frame.volume.z, volumes);
    // 霧林帶（櫟林到鐵杉雲杉，~1400–3300 m）最濃，低海拔與高山只剩一點水氣。
    let elev = frame.zone.x + cam.z;
    let belt = smoothstep(1400.0, 1700.0, elev) * (1.0 - smoothstep(2400.0, 2850.0, elev));
    let sigma0 = air.fog.x * mix(air.fog.w, 1.0, belt);
    let full = vec2<i32>(textureDimensions(depth_full));
    let q = min(px * 2, full - 1);
    let ray = air_view_ray((vec2<f32>(q) + 0.5) * frame.resolution.zw);
    let ray_len = length(ray);
    let dir = ray / ray_len;
    // 相機離地很高時，視線在 reach 內到不了霧層（6 個高度尺度以上的密度 < 0.3%）。
    // 先檢查 reach 上界可跳過鳥瞰與天空像素的全解析度 depth_full 讀取。
    let cam_h = cam.z - air_ground(cam.xy);
    let clear = cam_h - 6.0 * scale_h;
    if !volumes && (sigma0 <= 0.0 || (clear > 0.0 && (dir.z >= 0.0 || clear > -dir.z * reach))) {
        textureStore(out_air, px, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }
    let d = textureLoad(depth_full, q, 0);
    var t_end = reach;
    if d > 0.0 {
        t_end = min(reach, frame.camera_pos.w / d * ray_len);
    }
    if !volumes && clear > 0.0 && clear > -dir.z * t_end {
        textureStore(out_air, px, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }
    let sun_dir = sun_direction();
    let cos_sun = dot(dir, sun_dir);
    // 霧滴的前向散射（Henyey-Greenstein g = 0.65）與各向同性各半：逆光看光束最亮，側看仍看得到。
    let g = 0.65;
    let hg = (1.0 - g * g) / (4.0 * PI * pow(max(1.0 + g * g - 2.0 * g * cos_sun, 1e-3), 1.5));
    let phase = mix(1.0 / (4.0 * PI), hg, 0.5);
    let raw_sun = sun_illuminance() * phase;
    let sun = raw_sun * cloud_transmittance(cam);
    // 樹冠下的天空光只剩一部分；霧的環境散射取它的各向同性項。
    let ambient = sky_irradiance(vec3<f32>(0.0, 0.0, 1.0)) * (0.18 / (4.0 * PI));
    let jitter = representation_noise(vec2<f32>(px));
    let fwd = dot(dir, frame.camera_forward.xyz);
    var light = vec3<f32>(0.0);
    var trans = 1.0;
    var t0 = 0.0;
    let steps = select(AIR_STEPS, u32(frame.volume.w), volumes);
    let ambient_volume = sky_irradiance(vec3<f32>(0.0, 0.0, 1.0)) * (0.3 / PI);
    for (var i = 0u; i < steps; i++) {
        // 樣本往近處集中（平方分佈）：近處的光束窄，遠處只剩平均的霧色。
        let f1 = f32(i + 1u) / f32(steps);
        let t1 = t_end * f1 * f1;
        let t = mix(t0, t1, jitter);
        let p = cam + dir * t;
        let ground = air_ground(p.xy);
        let h = max(p.z - ground, 0.0);
        let near_sigma = select(0.0, sigma0 * exp(-h / scale_h), t < air.fog.z);
        var valley = 0.0;
        if volumes && p.z > ground {
            valley = valley_density(p);
        }
        // Beyond the resolved terrain wisps, blend into aerial haze. A 42 m
        // surface layer cannot remain a dark opaque contour at the last coarse
        // march intervals, composited in front of distant aerial perspective.
        let mist = slope_mist(p, ground) * (1.0-smoothstep(reach*0.25, reach*0.70, t));
        var cloud = 0.0;
        if low_clouds && p.z > ground {
            let lod = clamp(log2(max((t1 - t0) / 31.25, 1.0)) - 0.5, 0.0, 6.0);
            cloud = cloud_density(p.xy, p.z - frame.clouds.y, lod) * frame.clouds.w * cloud_air_weight()
                * (1.0 - smoothstep(reach * 0.65, reach, t));
        }
        let sigma = near_sigma + valley + mist + cloud;
        let seg = t1 - t0;
        t0 = t1;
        if sigma * seg < 1e-5 {
            continue;
        }
        let step_tr = exp(-sigma * seg);
        let vis = air_sun(p, t * fwd);
        // 一段均勻介質的內散射解析積分：S · (1 − e^{−σΔ})。
        var self_vis = 1.0;
        var valley_ambient = ambient_volume;
        if valley > 0.0 {
            let od = valley * 40.0 + valley_density(p + sun_dir * 120.0) * 120.0
                + valley_density(p + sun_dir * 400.0) * 240.0;
            self_vis = mix(1.0, exp(-od) * 0.65 + exp(-od * 0.2) * 0.35, frame.valley2.w);
            // 雲海頂面收到完整天空光，深處逐漸遮蔽；不是全層同色的平面。
            valley_ambient *= mix(0.6, 3.0, exp(-max(frame.valley.y - p.z, 0.0) / (frame.valley.z * 2.0 + 40.0)));
        }
        var cloud_vis = 1.0;
        if cloud > 0.0 {
            let q1 = p + sun_dir * 160.0;
            let q2 = p + sun_dir * 480.0;
            let od = cloud * 80.0 + frame.clouds.w * (
                cloud_density_at(q1.xy, q1.z - frame.clouds.y, 2.0, false) * 240.0
                + cloud_density_at(q2.xy, q2.z - frame.clouds.y, 3.0, false) * 160.0);
            cloud_vis = exp(-od) * 0.65 + exp(-od * 0.2) * 0.35;
        }
        var volume_sun = sun;
        if volumes { volume_sun = raw_sun * cloud_transmittance(p) * cloud_vis; }
        let source = ((sun * vis + ambient) * near_sigma
            + (volume_sun * vis * self_vis + valley_ambient) * valley
            + (volume_sun * vis + ambient_volume) * mist
            + (raw_sun * vis * cloud_vis * 2.4 + ambient_volume) * cloud) / max(sigma, 1e-8);
        light += trans * source * (1.0 - step_tr);
        trans *= step_tr;
        if trans < 0.005 { break; }
    }
    textureStore(out_air, px, vec4<f32>(light * pre_exposure(), trans));
}
