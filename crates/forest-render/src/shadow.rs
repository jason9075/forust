//! Cascaded shadow map 的 CPU 端擬合：bounding sphere + texel snapping（相機旋轉時穩定）。

use glam::{Mat4, Vec3, Vec4};

use crate::camera::{Camera, frustum_planes, look_to_rh, orthographic_rh};
use crate::uniforms::{SHADOW_CASCADES, ShadowUniforms};

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ShadowSettings {
    pub map_size: u32,
    /// 最遠陰影距離（公尺，沿相機前方）。
    pub max_distance: f32,
    /// 對數 / 線性分割混合（1 = 純對數）。
    pub split_lambda: f32,
    /// 光源方向上往太陽延伸多少公尺以涵蓋視錐外的遮擋物。
    pub caster_extent: f32,
    /// normal offset（以 texel 為單位）。
    pub normal_bias: f32,
}

impl Default for ShadowSettings {
    fn default() -> Self {
        Self {
            map_size: 2048,
            max_distance: 4000.0,
            split_lambda: 0.9,
            caster_extent: 3000.0,
            normal_bias: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Cascade {
    pub view_proj: Mat4,
    pub planes: [Vec4; 6],
    pub split_far: f32,
    pub texel_world: f32,
}

pub fn split_distances(near: f32, far: f32, lambda: f32) -> [f32; SHADOW_CASCADES] {
    let n = SHADOW_CASCADES as f32;
    let mut out = [0.0; SHADOW_CASCADES];
    for (i, o) in out.iter_mut().enumerate() {
        let t = (i + 1) as f32 / n;
        let log = near * (far / near).powf(t);
        let lin = near + (far - near) * t;
        *o = lambda * log + (1.0 - lambda) * lin;
    }
    out[SHADOW_CASCADES - 1] = far;
    out
}

/// 依相機與太陽方向擬合各 cascade。`sun_dir` 指向太陽。
pub fn fit_cascades(
    camera: &Camera,
    aspect: f32,
    sun_dir: Vec3,
    s: &ShadowSettings,
) -> [Cascade; SHADOW_CASCADES] {
    let splits = split_distances(camera.near.max(0.5), s.max_distance, s.split_lambda);
    let fwd = camera.forward();
    let up_hint = if fwd.cross(Vec3::Z).length_squared() < 1e-6 {
        Vec3::Y
    } else {
        Vec3::Z
    };
    let right = fwd.cross(up_hint).normalize();
    let up = right.cross(fwd);
    let ty = (camera.fov_y * 0.5).tan();
    let tx = ty * aspect;

    let light_up = if sun_dir.cross(Vec3::Z).length_squared() < 1e-4 {
        Vec3::X
    } else {
        Vec3::Z
    };
    let light_rot = look_to_rh(Vec3::ZERO, -sun_dir, light_up);

    let mut prev = 0.0f32;
    std::array::from_fn(|i| {
        let (n, f) = (prev, splits[i]);
        prev = f;
        let mut corners = [Vec3::ZERO; 8];
        for (k, d) in [n, f].into_iter().enumerate() {
            let c = camera.position + fwd * d;
            let (x, y) = (right * tx * d, up * ty * d);
            corners[k * 4] = c - x - y;
            corners[k * 4 + 1] = c + x - y;
            corners[k * 4 + 2] = c - x + y;
            corners[k * 4 + 3] = c + x + y;
        }
        let center = corners.iter().copied().sum::<Vec3>() / 8.0;
        let radius = corners
            .iter()
            .map(|c| c.distance(center))
            .fold(0.0f32, f32::max);
        // 半徑量化：相機移動時不抖動。
        let radius = (radius * 16.0).ceil() / 16.0;
        let texel = 2.0 * radius / s.map_size as f32;

        let mut c_ls = light_rot.transform_point3(center);
        c_ls.x = (c_ls.x / texel).floor() * texel;
        c_ls.y = (c_ls.y / texel).floor() * texel;
        // look_to_rh 看向 -Z：前方的點 z 為負。
        let near = -(c_ls.z + radius + s.caster_extent);
        let far = -(c_ls.z - radius);
        let proj = orthographic_rh(
            c_ls.x - radius,
            c_ls.x + radius,
            c_ls.y - radius,
            c_ls.y + radius,
            near,
            far,
        );
        let view_proj = proj * light_rot;
        Cascade {
            view_proj,
            planes: frustum_planes(&view_proj),
            split_far: f,
            texel_world: texel,
        }
    })
}

pub fn shadow_uniforms(
    cascades: &[Cascade; SHADOW_CASCADES],
    s: &ShadowSettings,
) -> ShadowUniforms {
    ShadowUniforms {
        view_proj: cascades.map(|c| c.view_proj.to_cols_array_2d()),
        splits: cascades.map(|c| c.split_far),
        texel_world: cascades.map(|c| c.texel_world),
        params: [
            s.map_size as f32,
            1.0 / s.map_size as f32,
            s.normal_bias,
            SHADOW_CASCADES as f32,
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_monotonic() {
        let s = split_distances(0.5, 4000.0, 0.9);
        assert!(s.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(s[SHADOW_CASCADES - 1], 4000.0);
    }

    #[test]
    fn rotation_does_not_change_texel_grid() {
        // 只旋轉相機時，各 cascade 的世界 texel 尺寸不變，且投影原點落在 texel 格上。
        let st = ShadowSettings::default();
        let sun = Vec3::new(0.4, 0.3, 0.8).normalize();
        let mut cam = Camera {
            position: Vec3::new(100.0, 200.0, 50.0),
            ..Default::default()
        };
        let a = fit_cascades(&cam, 16.0 / 9.0, sun, &st);
        cam.yaw += 0.7;
        cam.pitch -= 0.2;
        let b = fit_cascades(&cam, 16.0 / 9.0, sun, &st);
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.texel_world, y.texel_world);
            // 世界原點投影後的 texel 座標小數部分一致（格子對齊）。
            let px = |c: &Cascade| {
                let p = c.view_proj * Vec4::new(0.0, 0.0, 0.0, 1.0);
                let t = (p.x * 0.5 + 0.5) * st.map_size as f32;
                t - t.floor()
            };
            let (fa, fb) = (px(x), px(y));
            let d = (fa - fb).abs();
            assert!(d.min(1.0 - d) < 1e-2, "texel 對齊漂移 {fa} vs {fb}");
        }
    }

    /// Walking (translation plus the small rotation of following a path) must
    /// move every cascade in whole shadow texels: a sub-texel shift would
    /// re-rasterise all shadow edges differently each frame.
    #[test]
    fn walking_moves_cascades_by_whole_texels() {
        let st = ShadowSettings::default();
        let sun = crate::RenderTuning::default().sun.dir();
        let mut cam = Camera {
            position: Vec3::new(3966.9, 4827.9, 254.2),
            ..Default::default()
        };
        let first = fit_cascades(&cam, 16.0 / 9.0, sun, &st);
        for step in 1..=240 {
            cam.position += Vec3::new(0.017, 0.166, 0.006);
            cam.yaw += 0.0007 * (step as f32 * 0.3).sin();
            let now = fit_cascades(&cam, 16.0 / 9.0, sun, &st);
            for (a, b) in first.iter().zip(&now) {
                assert_eq!(a.texel_world, b.texel_world);
                // Clip-space offset between the two fits, in texels.
                let pa = a.view_proj * Vec4::W;
                let pb = b.view_proj * Vec4::W;
                for d in [pb.x - pa.x, pb.y - pa.y] {
                    let texels = d * 0.5 * st.map_size as f32;
                    assert!(
                        (texels - texels.round()).abs() < 0.02,
                        "step {step}: cascade moved {texels} texels"
                    );
                }
            }
        }
    }

    #[test]
    fn receivers_inside_cascade() {
        let st = ShadowSettings::default();
        let sun = Vec3::new(-0.5, 0.2, 0.6).normalize();
        let cam = Camera {
            position: Vec3::new(0.0, 0.0, 30.0),
            ..Default::default()
        };
        let cs = fit_cascades(&cam, 1.5, sun, &st);
        // 相機前方 10 m 的點必在第 0 層內，深度在 0..1。
        let p = cam.position + cam.forward() * 10.0;
        let c = cs[0].view_proj * p.extend(1.0);
        let ndc = c.truncate() / c.w;
        assert!(ndc.x.abs() < 1.0 && ndc.y.abs() < 1.0);
        assert!((0.0..1.0).contains(&ndc.z));
        // 沿太陽方向往上 2000 m 的遮擋物仍在深度範圍內且更靠近光源。
        let q = p + sun * 2000.0;
        let cq = cs[0].view_proj * q.extend(1.0);
        assert!(cq.z / cq.w >= 0.0 && cq.z / cq.w < ndc.z);
    }
}
