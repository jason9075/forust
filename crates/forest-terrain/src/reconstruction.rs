//! Canonical CPU mirror of forest-render `terrain_reconstruction.wgsl`.
//! Coordinates and derivatives are measured in heightmap texels.
//! Keep the scalar kernel identical: water heights, the GPU terrain, water
//! depth and scatter roots must all lie on the same surface.

/// Catmull–Rom tangent limited to three times the smaller adjacent difference.
/// A cliff inside one cell otherwise overshoots into a crest ridge and a foot
/// trench; differences within 5:1 keep the exact Catmull–Rom tangent.
fn tangent(a: f32, b: f32) -> f32 {
    let limit = 3.0 * a.abs().min(b.abs());
    ((a + b) * 0.5).clamp(-limit, limit)
}
/// Directional derivative of [`tangent`] for differences moving by (da, db).
fn tangent_jvp(a: f32, da: f32, b: f32, db: f32) -> f32 {
    let centre = (a + b) * 0.5;
    if centre.abs() < 3.0 * a.abs().min(b.abs()) {
        return (da + db) * 0.5;
    }
    let sign = |v: f32| f32::from(v > 0.0) - f32::from(v < 0.0);
    let slope = if a.abs() < b.abs() {
        sign(a) * da
    } else {
        sign(b) * db
    };
    3.0 * sign(centre) * slope
}
/// (value, d/dt)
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
/// Derivative of the cubic's value when its taps move by `dp`.
fn cubic_jvp(p: [f32; 4], dp: [f32; 4], t: f32) -> f32 {
    let d = p[2] - p[1];
    let dd = dp[2] - dp[1];
    let a = tangent_jvp(p[1] - p[0], dp[1] - dp[0], d, dd);
    let b = tangent_jvp(d, dd, p[3] - p[2], dp[3] - dp[2]);
    dp[1] + t * (a + t * (3.0 * dd - 2.0 * a - b + t * (a + b - 2.0 * dd)))
}
fn bspline(t: f32) -> [f32; 4] {
    let s = 1.0 - t;
    [
        s * s * s,
        3.0 * t * t * t - 6.0 * t * t + 4.0,
        3.0 * s * s * s - 6.0 * s * s + 4.0,
        t * t * t,
    ]
    .map(|v| v / 6.0)
}
fn bspline_derivative(t: f32) -> [f32; 4] {
    let s = 1.0 - t;
    [-s * s, 3.0 * t * t - 4.0 * t, 4.0 * s - 3.0 * s * s, t * t].map(|v| v * 0.5)
}
fn dot(a: [f32; 4], b: [f32; 4]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}
fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// 0 on any slope the source carving allows (T31: at most 2.6 m between axis
/// neighbours), 1 at a vertex with a neighbour more than 5 m away in height:
/// a cliff the 2 m grid can only store as a plan-view staircase.
fn cliff(c: f32, l: f32, r: f32, d: f32, u: f32) -> f32 {
    let step = (c - l)
        .abs()
        .max((c - r).abs())
        .max((c - d).abs())
        .max((c - u).abs());
    smoothstep(3.0, 5.0, step)
}
/// Interpolates vertices exactly with shared first derivatives at cell edges,
/// except at cliffs, where it approximates (see [`sample_c1_gradient`]).
/// Boundary taps extrapolate the edge slope (affine fields stay affine).
pub fn sample_c1(values: &[f32], n: usize, x: f32, y: f32) -> f32 {
    sample_c1_gradient(values, n, x, y)[0]
}
/// Height and analytic XY derivatives (height per texel), from the same kernel.
///
/// An interpolant must pass through every corner of a cliff's plan-view
/// staircase, turning a straight wall into 2 m flutes. At cliff vertices the
/// surface blends to the approximating cubic B-spline of the same taps; the
/// blend weight has a zero normal derivative on cell edges, so it stays C1.
pub fn sample_c1_gradient(values: &[f32], n: usize, x: f32, y: f32) -> [f32; 3] {
    let x = x.clamp(0.0, (n - 1) as f32);
    let y = y.clamp(0.0, (n - 1) as f32);
    let (ix, iy) = (x.floor() as isize, y.floor() as isize);
    let (fx, fy) = (x - ix as f32, y - iy as f32);
    let taps: [[f32; 4]; 4] = std::array::from_fn(|r| {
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
        std::array::from_fn(|c| {
            let xx = ix + c as isize - 1;
            let a = at(y0, xx);
            a + (a - at(y1, xx)) * dy.abs() as f32
        })
    });
    let row = taps.map(|t| cubic(t, fx));
    let heights = row.map(|r| r[0]);
    let height_dy = cubic(heights, fy);
    let mut out = [
        height_dy[0],
        cubic_jvp(heights, row.map(|r| r[1]), fy),
        height_dy[1],
    ];
    let t = &taps;
    let w00 = cliff(t[1][1], t[1][0], t[1][2], t[0][1], t[2][1]);
    let w10 = cliff(t[1][2], t[1][1], t[1][3], t[0][2], t[2][2]);
    let w01 = cliff(t[2][1], t[2][0], t[2][2], t[1][1], t[3][1]);
    let w11 = cliff(t[2][2], t[2][1], t[2][3], t[1][2], t[3][2]);
    if w00.max(w10).max(w01).max(w11) > 0.0 {
        let mix = |a: f32, b: f32, k: f32| a + (b - a) * k;
        let fade = [fx, fy].map(|f| f * f * (3.0 - 2.0 * f));
        let slope = [fx, fy].map(|f| 6.0 * f * (1.0 - f));
        let w = mix(mix(w00, w10, fade[0]), mix(w01, w11, fade[0]), fade[1]);
        let dw = [
            mix(w10 - w00, w11 - w01, fade[1]) * slope[0],
            (mix(w01, w11, fade[0]) - mix(w00, w10, fade[0])) * slope[1],
        ];
        let (bx, by) = (bspline(fx), bspline(fy));
        let across = taps.map(|r| dot(r, bx));
        let across_dx = taps.map(|r| dot(r, bspline_derivative(fx)));
        let smooth = [
            dot(across, by),
            dot(across_dx, by),
            dot(across, bspline_derivative(fy)),
        ];
        let gap = smooth[0] - out[0];
        out = [
            mix(out[0], smooth[0], w),
            mix(out[1], smooth[1], w) + gap * dw[0],
            mix(out[2], smooth[2], w) + gap * dw[1],
        ];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_fields_keep_the_catmull_rom_surface() {
        let n = 8;
        let h: Vec<_> = (0..n * n)
            .map(|i| 0.2 * ((i % n) as f32).powi(2) + (i / n) as f32 * 0.1)
            .collect();
        for y in 0..n {
            for x in 0..n {
                assert_eq!(sample_c1(&h, n, x as f32, y as f32), h[y * n + x]);
            }
        }
        // Catmull–Rom reproduces a quadratic exactly away from the border.
        for j in 0..50 {
            let x = 2.0 + j as f32 * 0.06;
            let g = sample_c1_gradient(&h, n, x, 3.3);
            assert!((g[0] - (0.2 * x * x + 0.33)).abs() < 1e-3, "{x}: {g:?}");
            assert!((g[1] - 0.4 * x).abs() < 1e-3 && (g[2] - 0.1).abs() < 1e-4);
        }
    }

    fn lake_wall(n: usize) -> Vec<f32> {
        (0..n * n)
            .map(|i| {
                let (x, y) = ((i % n) as f32, (i / n) as f32);
                let side = x + (y * 0.5).floor() - 9.0;
                if side < 0.0 {
                    16.0 - side * 0.6
                } else {
                    4.0 - side * 0.7
                }
            })
            .collect()
    }

    /// The accepted T31 lake wall: 12 m inside one cell, on a diagonal.
    #[test]
    fn a_cliff_inside_one_cell_neither_overshoots_nor_trenches() {
        let n = 16;
        let h = lake_wall(n);
        for iy in 30..120 {
            for ix in 30..120 {
                let (x, y) = (ix as f32 * 0.1, iy as f32 * 0.1);
                let (cx, cy) = (x.floor() as usize, y.floor() as usize);
                let mut lo = f32::MAX;
                let mut hi = f32::MIN;
                for yy in cy - 1..=cy + 2 {
                    for xx in cx - 1..=cx + 2 {
                        lo = lo.min(h[yy * n + xx]);
                        hi = hi.max(h[yy * n + xx]);
                    }
                }
                let v = sample_c1(&h, n, x, y);
                // Unlimited Catmull–Rom leaves this range by about a metre.
                assert!(
                    v >= lo - 0.05 && v <= hi + 0.05,
                    "{x},{y}: {v} outside {lo}..{hi}"
                );
            }
        }
    }

    /// Along a straight wall stored as a staircase, the reconstructed foot
    /// and crest must run nearly straight instead of following each stair.
    #[test]
    fn a_staircase_cliff_is_not_fluted() {
        let n = 16;
        let h = lake_wall(n);
        let mut worst = 0.0f32;
        for iy in 40..110 {
            let y = iy as f32 * 0.1;
            // Mid-height crossing of the wall on this row.
            let mut x = 3.0;
            while sample_c1(&h, n, x, y) > 10.0 {
                x += 0.005;
            }
            // The stored wall is x + floor(y/2) = 9: ideal line x = 9.25 - y/2.
            worst = worst.max((x - (9.25 - 0.5 * y) + 0.5).abs());
        }
        assert!(worst < 0.3, "wall contour wanders {worst} cells");
    }

    #[test]
    fn analytic_gradient_matches_the_limited_surface() {
        let n = 6;
        let h = [
            0.0f32, 3.0, -1.0, 7.0, 2.0, 2.5, 4.0, 9.0, 1.0, 6.0, 8.0, 10.0, -2.0, 0.0, 4.0, 12.0,
            16.0, 16.5, 4.0, 3.0, 2.9, 17.0, 16.0, 4.2, 3.1, 2.0, 1.0, 16.0, 15.5, 15.0, 3.0, 2.0,
            1.5, 1.0, 16.2, 15.0,
        ];
        let e = 1e-3;
        for (x, y) in [(1.3, 1.7), (2.6, 2.2), (2.2, 3.4), (3.7, 2.9), (1.5, 3.5)] {
            let g = sample_c1_gradient(&h, n, x, y);
            let dx = (sample_c1(&h, n, x + e, y) - sample_c1(&h, n, x - e, y)) / (2.0 * e);
            let dy = (sample_c1(&h, n, x, y + e) - sample_c1(&h, n, x, y - e)) / (2.0 * e);
            assert!(
                (g[1] - dx).abs() < 0.05 && (g[2] - dy).abs() < 0.05,
                "{x},{y}: analytic {g:?}, numeric {dx} {dy}"
            );
        }
    }
}
