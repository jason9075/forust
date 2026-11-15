//! Equivalent elevation in metres for Taiwan's broad vegetation transitions.
//!
//! +Y is north, +X east. A colder/wetter aspect has a *higher* equivalent
//! elevation, so a species belt starts at a lower actual elevation there.
//! These are art-directed habitat proxies, not a meteorological simulation.
use crate::{Terrain, TerrainParams, fbm, generate, sample, spatial_blur};
use rayon::prelude::*;

/// Additive parameters: existing `TerrainParams` struct literals remain valid.
#[derive(Clone, Debug)]
pub struct ZonedTerrainParams {
    pub terrain: TerrainParams,
    /// Actual elevation of the terrain's local zero, in metres above sea level.
    pub base_elevation: f32,
}

impl Default for ZonedTerrainParams {
    fn default() -> Self {
        Self {
            terrain: TerrainParams::default(),
            base_elevation: 1900.0,
        }
    }
}

impl TerrainParams {
    pub fn with_base_elevation(self, base_elevation: f32) -> ZonedTerrainParams {
        ZonedTerrainParams {
            terrain: self,
            base_elevation,
        }
    }
}

/// Row-major `terrain.size²` texels. Upload `equivalent_elevation` as R32Float.
#[derive(Clone, Debug, PartialEq)]
pub struct ElevationLayers {
    pub base_elevation: f32,
    pub equivalent_elevation: Vec<f32>,
    /// Convex ridge exposure, 0 sheltered .. 1 exposed; ~200 m neighbourhood.
    pub ridge_exposure: Vec<f32>,
}

/// Existing geometry, drainage, trail and scatter masks remain unchanged.
pub fn generate_with_zones(params: &ZonedTerrainParams) -> (Terrain, ElevationLayers) {
    let terrain = generate(&params.terrain);
    let layers = elevation_layers(&terrain, params.base_elevation, params.terrain.seed);
    (terrain, layers)
}

/// Reuse a terrain from `generate_with_trail` without regenerating or copying it.
/// Actual altitude is always `base_elevation + terrain.heights[i]`; do not add
/// the base to geometry/cameras. Corrections are bounded to ±400 m.
pub fn elevation_layers(terrain: &Terrain, base_elevation: f32, seed: u32) -> ElevationLayers {
    assert!(base_elevation.is_finite());
    let n = terrain.size as usize;
    let cell = terrain.meters_per_texel;
    assert!(n > 0 && cell.is_finite() && cell > 0.0);
    assert_eq!(terrain.heights.len(), n * n);
    assert_eq!(terrain.moisture.len(), n * n);
    let mut broad = terrain.heights.clone();
    spatial_blur(&mut broad, n, (12.0 / cell).ceil() as usize, 2);
    let mut regional = broad.clone();
    spatial_blur(&mut regional, n, (100.0 / cell).ceil() as usize, 2);
    let extent = (n - 1) as f32 * cell;
    let grid_n = ((extent / 64.0).ceil() as usize + 1).clamp(2, 512);
    let mut climate = vec![0.0; grid_n * grid_n];
    for (i, value) in climate.iter_mut().enumerate() {
        let x = (i % grid_n) as f32 * extent / (grid_n - 1) as f32;
        let y = (i / grid_n) as f32 * extent / (grid_n - 1) as f32;
        *value = fbm(
            x / 900.0 + 3.7,
            y / 900.0 + 8.2,
            seed.wrapping_add(10101),
            2,
        ) * 90.0;
    }
    let mut elevation = vec![0.0; n * n];
    let mut exposure = vec![0.0; n * n];
    let scale = (grid_n - 1) as f32 / (n - 1).max(1) as f32;
    elevation
        .par_iter_mut()
        .zip(exposure.par_iter_mut())
        .enumerate()
        .for_each(|(i, (value, ridge))| {
            let (x, y) = (i % n, i / n);
            let (l, r, b, t) = (
                x.saturating_sub(1),
                (x + 1).min(n - 1),
                y.saturating_sub(1),
                (y + 1).min(n - 1),
            );
            let dx = (broad[y * n + r] - broad[y * n + l]) / ((r - l).max(1) as f32 * cell);
            let dy = (broad[t * n + x] - broad[b * n + x]) / ((t - b).max(1) as f32 * cell);
            let inv = (1.0 + dx * dx + dy * dy).sqrt().recip();
            let north = (-dy * inv * 2.0).clamp(-1.0, 1.0);
            let windward =
                (-(dx + dy) * std::f32::consts::FRAC_1_SQRT_2 * inv * 2.0).clamp(-1.0, 1.0);
            let tpi = (broad[i] - regional[i]) / 45.0;
            *ridge = tpi.clamp(0.0, 1.0);
            let valley = (-tpi).clamp(0.0, 1.0);
            let wet = terrain.moisture[i].clamp(0.0, 1.0);
            let perturbation = sample(&climate, grid_n, x as f32 * scale, y as f32 * scale);
            let correction = (160.0 * north + 140.0 * windward + 140.0 * (wet - 0.5)
                - 90.0 * *ridge
                + 60.0 * valley
                + perturbation)
                .clamp(-400.0, 400.0);
            *value = base_elevation + terrain.heights[i] + correction;
        });
    ElevationLayers {
        base_elevation,
        equivalent_elevation: elevation,
        ridge_exposure: exposure,
    }
}

/// Smooth species support: full weight inside [min,max], fading over `fade_m`
/// on *each outside edge*. Adjacent belts therefore mix over 2×fade_m.
pub fn elevation_weight(elevation: f32, range: [f32; 2], fade_m: f32) -> f32 {
    assert!(range[0].is_finite() && range[1].is_finite() && range[0] <= range[1]);
    assert!(fade_m.is_finite() && fade_m > 0.0);
    crate::smooth(range[0] - fade_m, range[0], elevation)
        * (1.0 - crate::smooth(range[1], range[1] + fade_m, elevation))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plane(north: bool) -> Terrain {
        let mut terrain = generate(&TerrainParams {
            size: 64,
            meters_per_texel: 8.0,
            ..Default::default()
        });
        for (i, h) in terrain.heights.iter_mut().enumerate() {
            let y = (i / 64) as f32;
            *h = 250.0 + (if north { -1.0 } else { 1.0 }) * (y - 32.0) * 4.0;
        }
        terrain.moisture.fill(0.5);
        terrain
    }
    #[test]
    fn windward_north_belt_starts_lower() {
        let north = elevation_layers(&plane(true), 1900.0, 42);
        let south = elevation_layers(&plane(false), 1900.0, 42);
        let i = 32 * 64 + 32; // equal physical altitude, seed, moisture and position
        assert!(north.equivalent_elevation[i] - south.equivalent_elevation[i] > 400.0);
        // To reach equivalent 2500m requires less actual elevation on north.
        let north_boundary = 2500.0 - (north.equivalent_elevation[i] - 2150.0);
        let south_boundary = 2500.0 - (south.equivalent_elevation[i] - 2150.0);
        assert!(north_boundary < south_boundary - 400.0);
    }
    #[test]
    fn reproducible_and_base_does_not_move_geometry() {
        let params = TerrainParams {
            size: 64,
            ..Default::default()
        };
        let terrain = generate(&params);
        let a = elevation_layers(&terrain, 1900.0, params.seed);
        assert_eq!(a, elevation_layers(&terrain, 1900.0, params.seed));
        let b = elevation_layers(&terrain, 300.0, params.seed);
        for (a, b) in a.equivalent_elevation.iter().zip(b.equivalent_elevation) {
            assert!((a - b - 1600.0).abs() < 0.001);
        }
        assert_eq!(ZonedTerrainParams::default().base_elevation, 1900.0);
        assert_eq!(
            generate_with_zones(&params.with_base_elevation(2900.0))
                .0
                .heights,
            terrain.heights
        );
    }
    #[test]
    fn belt_is_soft_and_not_a_horizontal_contour() {
        let mut t = plane(true);
        t.heights.fill(600.0);
        for (i, wet) in t.moisture.iter_mut().enumerate() {
            *wet = (i % 64) as f32 / 63.0;
        }
        let a = elevation_layers(&t, 1900.0, 42);
        let weights: Vec<_> = a
            .equivalent_elevation
            .iter()
            .map(|&z| elevation_weight(z, [0.0, 2500.0], 125.0))
            .collect();
        let lo = weights.iter().copied().fold(f32::INFINITY, f32::min);
        let hi = weights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(
            hi - lo > 0.2,
            "constant true elevation still varies with microclimate"
        );
        assert!(weights.iter().any(|&w| w > 0.0 && w < 1.0));
        for y in 0..64 {
            for x in 0..63 {
                assert!((weights[y * 64 + x] - weights[y * 64 + x + 1]).abs() < 0.1);
            }
        }
        let mut flat = t.clone();
        flat.moisture.fill(0.5);
        let noisy = elevation_layers(&flat, 1900.0, 42);
        assert!(
            noisy
                .equivalent_elevation
                .windows(2)
                .any(|p| (p[1] - p[0]).abs() > 0.01)
        );
    }
}
