//! Additive slope exposure for cliff and talus materials, not a new terrain ABI.
use crate::{Terrain, smooth};

/// Row-major `terrain.size²`, normalized UNORM8 [rock, scree]. Same metre grid.
/// Rock starts above 60° and reaches full exposure at 78°; ordinary steep
/// Taiwanese forest slopes remain wooded. Scree is the depositional apron.
pub fn exposure_layers(terrain: &Terrain) -> Vec<[u8; 2]> {
    terrain
        .slopes
        .iter()
        .zip(&terrain.channels)
        .map(|(&s, &channel)| {
            let rock = smooth(60.0_f32.to_radians(), 78.0_f32.to_radians(), s);
            let scree = smooth(33.0_f32.to_radians(), 48.0_f32.to_radians(), s)
                * (1.0 - smooth(50.0_f32.to_radians(), 62.0_f32.to_radians(), s))
                * smooth(0.15, 0.7, channel);
            [rock, scree].map(|v| (v * 255.0).round() as u8)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn forested_slopes_are_not_classified_as_cliffs() {
        let mut t = crate::generate(&crate::TerrainParams {
            size: 8,
            ..Default::default()
        });
        for degrees in [45.0_f32, 52.0, 55.0, 60.0, 70.0, 80.0] {
            t.slopes.fill(degrees.to_radians());
            t.channels.fill(0.0);
            let layers = super::exposure_layers(&t);
            let rock = layers[0][0];
            if degrees <= 60.0 {
                assert_eq!(rock, 0, "forest slope {degrees}°");
            } else if degrees >= 78.0 {
                assert_eq!(rock, 255, "true cliff {degrees}°");
            } else {
                assert!((1..255).contains(&rock), "broken forest margin {degrees}°");
            }
        }
    }

    #[test]
    fn mountain_slopes_shift_without_losing_relief_or_exposure() {
        let t = crate::generate(&crate::TerrainParams {
            size: 1024,
            meters_per_texel: 8.0,
            ..Default::default()
        });
        let mean =
            t.slopes.iter().map(|s| s.to_degrees() as f64).sum::<f64>() / t.slopes.len() as f64;
        let target = t
            .slopes
            .iter()
            .filter(|s| (35.0..45.0).contains(&s.to_degrees()))
            .count() as f64
            / t.slopes.len() as f64;
        assert!((32.0..40.0).contains(&mean), "mean {mean}");
        assert!(target > 0.22, "35–45° fraction {target}");
        let lo = t.heights.iter().copied().fold(f32::INFINITY, f32::min);
        let hi = t.heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!((hi - lo - 900.0).abs() < 0.01);
        let layers = super::exposure_layers(&t);
        assert_eq!(layers.len(), t.heights.len());
        assert!(layers.iter().any(|p| p[0] > 127));
        assert!(layers.iter().any(|p| p[1] > 127));
    }
}
