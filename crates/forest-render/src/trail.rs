//! The terrain baker's centreline, sampled once into a local GPU distance field.
use glam::Vec2;
use rayon::prelude::*;

#[derive(Clone, Debug, Default)]
pub struct Trail {
    pub source: forest_terrain::trail::Trail,
}

impl Trail {
    pub fn new(source: forest_terrain::trail::Trail) -> Self {
        Self { source }
    }

    pub fn length(&self) -> f32 {
        self.source
            .points
            .windows(2)
            .map(|p| Vec2::new(p[1][0] - p[0][0], p[1][1] - p[0][1]).length())
            .sum()
    }

    /// Metres along the polyline, clamped to its finite endpoints.
    pub fn point(&self, mut s: f32) -> Vec2 {
        for p in self.source.points.windows(2) {
            let a = Vec2::new(p[0][0], p[0][1]);
            let b = Vec2::new(p[1][0], p[1][1]);
            let length = a.distance(b);
            if s <= length {
                return a.lerp(b, (s / length.max(1e-6)).clamp(0.0, 1.0));
            }
            s -= length;
        }
        self.source
            .points
            .last()
            .map_or(Vec2::ZERO, |p| Vec2::new(p[0], p[1]))
    }

    pub fn camera_distance(&self) -> f32 {
        self.length() * 0.5
    }

    /// xy atlas origin, zw atlas size in metres (FrameUniforms / ScatterParams).
    pub fn gpu(&self) -> [f32; 4] {
        if self.source.points.is_empty() {
            return [0.0, 0.0, 1.0, 1.0];
        }
        let mut lo = Vec2::splat(f32::MAX);
        let mut hi = Vec2::splat(f32::MIN);
        for p in &self.source.points {
            let p = Vec2::new(p[0], p[1]);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        lo = (lo - Vec2::splat(24.0)).floor();
        hi = (hi + Vec2::splat(24.0)).ceil();
        [lo.x, lo.y, hi.x - lo.x, hi.y - lo.y]
    }

    pub(crate) fn upload(&self, gpu: &crate::Gpu) -> wgpu::TextureView {
        let bounds = self.gpu();
        let (width, height) = if self.source.points.len() < 2 {
            (1, 1)
        } else {
            ((bounds[2] * 4.0) as u32, (bounds[3] * 4.0) as u32)
        };
        let mut distances = vec![crate::terrain::f32_to_f16(32.0); (width * height) as usize];
        if width > 1 {
            distances
                .par_chunks_mut(width as usize)
                .enumerate()
                .for_each(|(y, row)| {
                    for (x, value) in row.iter_mut().enumerate() {
                        let p = [
                            bounds[0] + (x as f32 + 0.5) * 0.25,
                            bounds[1] + (y as f32 + 0.5) * 0.25,
                        ];
                        *value =
                            crate::terrain::f32_to_f16(self.source.nearest(p).unwrap().0.min(32.0));
                    }
                });
        }
        let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("terrain-trail-distance"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&distances),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 2),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        tex.create_view(&Default::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finite_polyline_arc_length_and_bounds() {
        let trail = Trail::new(forest_terrain::trail::Trail {
            points: vec![
                [100.0, 200.0, 10.0],
                [103.0, 204.0, 10.4],
                [106.0, 200.0, 10.5],
            ],
        });
        assert_eq!(trail.length(), 10.0);
        assert_eq!(trail.point(5.0), Vec2::new(103.0, 204.0));
        assert_eq!(trail.point(100.0), Vec2::new(106.0, 200.0));
        for i in 0..100 {
            assert!(
                trail
                    .source
                    .nearest(trail.point(i as f32 * 0.1).to_array())
                    .unwrap()
                    .0
                    < 1e-4
            );
        }
        let bounds = trail.gpu();
        assert_eq!(bounds, [76.0, 176.0, 54.0, 52.0]);
    }
}
