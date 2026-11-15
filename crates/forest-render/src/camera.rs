//! 自由相機。世界座標 Z-up、公尺；投影為 reverse-Z、無限遠。

use glam::{Mat4, Vec3, Vec4};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub position: Vec3,
    /// 繞 +Z 的方位角（弧度），0 = 看向 +X，π/2 = 看向 +Y。
    pub yaw: f32,
    /// 仰角（弧度），正值向上看。
    pub pitch: f32,
    /// 垂直視角（弧度）。
    pub fov_y: f32,
    /// 近平面（公尺）。reverse-Z 無限遠投影下沒有遠平面。
    pub near: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: Vec3::new(0.0, 0.0, 10.0),
            yaw: 0.0,
            pitch: 0.0,
            fov_y: 60f32.to_radians(),
            // 2 cm: a leaf 10 cm from the lens must not be clipped (reverse-Z float depth
            // keeps far precision regardless of the near distance).
            near: 0.02,
        }
    }
}

impl Camera {
    pub fn forward(&self) -> Vec3 {
        let (sp, cp) = self.pitch.sin_cos();
        let (sy, cy) = self.yaw.sin_cos();
        Vec3::new(cp * cy, cp * sy, sp)
    }

    /// 水平右方向（不含 pitch）。
    pub fn right(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        Vec3::new(sy, -cy, 0.0)
    }

    pub fn view(&self) -> Mat4 {
        look_to_rh(self.position, self.forward(), Vec3::Z)
    }

    /// reverse-Z 無限遠：近平面 → depth 1，無限遠 → depth 0。
    pub fn proj(&self, aspect: f32) -> Mat4 {
        perspective_infinite_reverse_rh(self.fov_y, aspect, self.near)
    }

    /// 朝向 `target`。
    pub fn look_at(&mut self, target: Vec3) {
        let d = (target - self.position).normalize_or(Vec3::X);
        self.yaw = d.y.atan2(d.x);
        self.pitch = d.z.clamp(-1.0, 1.0).asin();
    }

    /// 依移動輸入（相機座標：x 右、y 前、z 世界上）與滑鼠增量更新。
    pub fn fly(&mut self, move_local: Vec3, look_delta: (f32, f32), dt: f32, speed: f32) {
        self.yaw -= look_delta.0;
        self.pitch = (self.pitch - look_delta.1).clamp(-1.55, 1.55);
        let f = self.forward();
        let delta = self.right() * move_local.x + f * move_local.y + Vec3::Z * move_local.z;
        self.position += delta * speed * dt;
    }
}

/// 右手座標 view 矩陣（看向 -Z）。
pub fn look_to_rh(eye: Vec3, dir: Vec3, up: Vec3) -> Mat4 {
    let f = dir.normalize();
    let s = f.cross(up).normalize();
    let u = s.cross(f);
    Mat4::from_cols(
        Vec4::new(s.x, u.x, -f.x, 0.0),
        Vec4::new(s.y, u.y, -f.y, 0.0),
        Vec4::new(s.z, u.z, -f.z, 0.0),
        Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
    )
}

/// reverse-Z、無限遠透視投影（depth：近平面 1、無限遠 0）。
pub fn perspective_infinite_reverse_rh(fov_y: f32, aspect: f32, near: f32) -> Mat4 {
    let f = 1.0 / (0.5 * fov_y).tan();
    Mat4::from_cols(
        Vec4::new(f / aspect, 0.0, 0.0, 0.0),
        Vec4::new(0.0, f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 0.0, -1.0),
        Vec4::new(0.0, 0.0, near, 0.0),
    )
}

/// 右手正交投影，depth 0..1（near → 0，far → 1）。
pub fn orthographic_rh(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> Mat4 {
    let rw = 1.0 / (right - left);
    let rh = 1.0 / (top - bottom);
    let r = 1.0 / (near - far);
    Mat4::from_cols(
        Vec4::new(2.0 * rw, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0 * rh, 0.0, 0.0),
        Vec4::new(0.0, 0.0, r, 0.0),
        Vec4::new(-(left + right) * rw, -(top + bottom) * rh, r * near, 1.0),
    )
}

/// 從 view-projection 抽出 6 個平面（法向朝內，`dot(n, p) + d >= 0` 在內）。
/// 對 wgpu 的 0..1 深度：同時適用一般與 reverse-Z、透視與正交。
pub fn frustum_planes(view_proj: &Mat4) -> [Vec4; 6] {
    let r0 = view_proj.row(0);
    let r1 = view_proj.row(1);
    let r2 = view_proj.row(2);
    let r3 = view_proj.row(3);
    let planes = [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2];
    planes.map(|p| {
        let len = p.truncate().length();
        if len > 0.0 { p / len } else { p }
    })
}

/// AABB 是否與 frustum 相交（保守）。
pub fn aabb_in_frustum(planes: &[Vec4; 6], min: Vec3, max: Vec3) -> bool {
    planes.iter().all(|p| {
        let n = p.truncate();
        let v = Vec3::select(n.cmpge(Vec3::ZERO), max, min);
        n.dot(v) + p.w >= 0.0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_z_infinite() {
        let cam = Camera {
            position: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            ..Default::default()
        };
        let vp = cam.proj(16.0 / 9.0) * cam.view();
        let near = vp * Vec3::new(cam.near, 0.0, 0.0).extend(1.0);
        assert!((near.z / near.w - 1.0).abs() < 1e-5, "近平面 depth 應為 1");
        let far = vp * Vec3::new(1.0e7, 0.0, 0.0).extend(1.0);
        let d = far.z / far.w;
        assert!((0.0..1e-6).contains(&d), "極遠處 depth 應趨近 0，得到 {d}");
        // 上方的點在 NDC y > 0（Z-up）。
        let up = vp * Vec3::new(10.0, 0.0, 1.0).extend(1.0);
        assert!(up.y > 0.0);
        // 右方（-Y，因為看向 +X）在 NDC x > 0。
        let right = vp * Vec3::new(10.0, -1.0, 0.0).extend(1.0);
        assert!(right.x > 0.0);
    }

    /// Close-up viewing: a leaf 10 cm in front of the lens is inside the frustum
    /// (the near plane used to be 10 cm, clipping it away).
    #[test]
    fn leaf_ten_centimetres_ahead_is_not_clipped() {
        let cam = Camera {
            position: Vec3::ZERO,
            ..Default::default()
        };
        assert!(cam.near <= 0.05);
        let planes = frustum_planes(&(cam.proj(16.0 / 9.0) * cam.view()));
        let leaf = Vec3::new(0.10, 0.0, 0.0);
        assert!(aabb_in_frustum(
            &planes,
            leaf - Vec3::splat(0.01),
            leaf + Vec3::splat(0.01)
        ));
        let clip = cam.proj(16.0 / 9.0) * cam.view() * leaf.extend(1.0);
        assert!((0.0..=1.0).contains(&(clip.z / clip.w)));
    }

    #[test]
    fn frustum_culling() {
        let cam = Camera {
            position: Vec3::ZERO,
            ..Default::default()
        };
        let planes = frustum_planes(&(cam.proj(1.0) * cam.view()));
        assert!(aabb_in_frustum(
            &planes,
            Vec3::new(50.0, -1.0, -1.0),
            Vec3::new(51.0, 1.0, 1.0)
        ));
        assert!(!aabb_in_frustum(
            &planes,
            Vec3::new(-51.0, -1.0, -1.0),
            Vec3::new(-50.0, 1.0, 1.0)
        ));
        // 無限遠投影：非常遠的物體仍可見。
        assert!(aabb_in_frustum(
            &planes,
            Vec3::new(1.0e6, -1.0, -1.0),
            Vec3::new(1.0e6 + 1.0, 1.0, 1.0)
        ));
    }

    #[test]
    fn forward_matches_yaw_pitch() {
        let mut c = Camera::default();
        c.look_at(c.position + Vec3::new(0.0, 3.0, 3.0));
        assert!((c.forward() - Vec3::new(0.0, 1.0, 1.0).normalize()).length() < 1e-5);
    }
}
