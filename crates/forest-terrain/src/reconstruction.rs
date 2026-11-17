//! Interpolating C1 reconstruction of the vertex grid, in texel coordinates.
//! Keep the scalar kernel identical to renderer `terrain_reconstruction.wgsl`.
fn tangent(a: f32, b: f32) -> f32 {
    (a + b) * 0.5
}
fn cubic(p: [f32; 4], t: f32) -> [f32; 2] {
    let d = p[2] - p[1];
    let a = tangent(p[1] - p[0], d);
    let b = tangent(d, p[3] - p[2]);
    let c = 3.0 * d - 2.0 * a - b;
    let e = a + b - 2.0 * d;
    [
        p[1] + t * (a + t * (c + t * e)),
        a + t * (2.0 * c + t * 3.0 * e),
    ]
}
/// Interpolates vertices exactly, has shared first derivatives at cell edges,
/// using the tensor Catmull–Rom kernel. Boundary taps extrapolate the edge slope (affine fields stay affine).
pub fn sample_c1(values: &[f32], n: usize, x: f32, y: f32) -> f32 {
    sample_c1_gradient(values, n, x, y)[0]
}
/// Height and analytic XY derivatives (height per texel), from the same kernel.
pub fn sample_c1_gradient(values: &[f32], n: usize, x: f32, y: f32) -> [f32; 3] {
    let x = x.clamp(0.0, (n - 1) as f32);
    let y = y.clamp(0.0, (n - 1) as f32);
    let (ix, iy) = (x.floor() as isize, y.floor() as isize);
    let row: [[f32; 2]; 4] = std::array::from_fn(|r| {
        let yy = iy + r as isize - 1;
        let y0 = yy.clamp(0, n as isize - 1);
        let dy = yy - y0;
        let y1 = (y0 - dy.signum()).clamp(0, n as isize - 1);
        let at = |row: isize, xx: isize| {
            let x0 = xx.clamp(0, n as isize - 1);
            let dx = xx - x0;
            let x1 = (x0 - dx.signum()).clamp(0, n as isize - 1);
            let a = values[row as usize * n + x0 as usize];
            a + (a - values[row as usize * n + x1 as usize]) * dx.abs() as f32
        };
        cubic(
            std::array::from_fn(|c| {
                let xx = ix + c as isize - 1;
                let a = at(y0, xx);
                a + (a - at(y1, xx)) * dy.abs() as f32
            }),
            x - ix as f32,
        )
    });
    let height_dy = cubic(row.map(|r| r[0]), y - iy as f32);
    let dx = cubic(row.map(|r| r[1]), y - iy as f32)[0];
    [height_dy[0], dx, height_dy[1]]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reconstruction_is_interpolating_c1_and_does_not_overshoot() {
        let n = 8;
        let h: Vec<_> = (0..n * n)
            .map(|i| ((i % n) as f32).powi(2) + (i / n) as f32 * 0.1)
            .collect();
        for y in 0..n {
            for x in 0..n {
                assert_eq!(sample_c1(&h, n, x as f32, y as f32), h[y * n + x]);
            }
        }
        for k in 2..6 {
            let x = k as f32;
            let e = 0.002;
            let v = sample_c1(&h, n, x, 3.4);
            let left = (v - sample_c1(&h, n, x - e, 3.4)) / e;
            let right = (sample_c1(&h, n, x + e, 3.4) - v) / e;
            assert!(
                (left - right).abs() < 0.04,
                "derivative seam: {left} / {right}"
            );
            for j in 0..100 {
                let v = sample_c1(&h, n, x + j as f32 / 100.0, 3.0);
                assert!(v >= h[3 * n + k] && v <= h[3 * n + k + 1]);
            }
        }
    }
}
