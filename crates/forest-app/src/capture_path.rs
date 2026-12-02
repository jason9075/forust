//! Reproducible diagnostic paths; camera-only CPU work per frame.
use anyhow::{Result, bail};
use forest_render::{Camera, Renderer};
use glam::Vec3;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Walk,
    /// Fixed 10 m horizontal view of tree foliage for a 600-frame wind recording.
    Wind,
    /// Fixed 2 m view of understorey foliage.
    WindFern,
    /// Explicit --pos/--look, no target search or camera motion.
    WindFixed,
    Fern,
    Tree,
    Sky,
    Handoff,
    /// Continuous 2.5 km -> 4 m fly-in to the handoff leaf target, for showcase videos.
    Flyin,
    /// Walk-speed approach to one understorey whole-plant asset (`--capture-species`).
    Shrub,
    /// Twelve-metre near-bed walk, following the explicit camera heading.
    Riverbed,
    /// Fixed position, yaw turning 30 degrees over the path: rotation-only TAA noise.
    Pan,
    /// Straight 280 m flight along the explicit view direction: what appears
    /// while zooming in on a clearing.
    Approach,
}
impl Kind {
    pub fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "walk" => Self::Walk,
            "wind" => Self::Wind,
            "wind-fern" => Self::WindFern,
            "wind-fixed" => Self::WindFixed,
            "fern" => Self::Fern,
            "tree" => Self::Tree,
            "sky" => Self::Sky,
            "handoff" => Self::Handoff,
            "flyin" => Self::Flyin,
            "shrub" => Self::Shrub,
            "riverbed" => Self::Riverbed,
            "pan" => Self::Pan,
            "approach" => Self::Approach,
            _ => bail!("unknown capture path {s}"),
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Walk => "walk",
            Self::Wind => "wind",
            Self::WindFern => "wind-fern",
            Self::WindFixed => "wind-fixed",
            Self::Fern => "fern",
            Self::Tree => "tree",
            Self::Sky => "sky",
            Self::Handoff => "handoff",
            Self::Flyin => "flyin",
            Self::Shrub => "shrub",
            Self::Riverbed => "riverbed",
            Self::Pan => "pan",
            Self::Approach => "approach",
        }
    }
}
pub struct Path {
    pub kind: Kind,
    pub target: Vec3,
    pub species: String,
    normal: Vec3,
    base: Camera,
}
impl Path {
    pub fn new(kind: Kind, renderer: &Renderer, base: Camera, species: &str) -> Result<Self> {
        let (target, normal, species) = if !matches!(
            kind,
            Kind::Walk | Kind::Sky | Kind::WindFixed | Kind::Riverbed | Kind::Pan | Kind::Approach
        ) {
            let understorey = matches!(kind, Kind::Fern | Kind::Shrub | Kind::WindFern);
            let t = renderer
                .capture_target(base.position, u32::from(understorey), species)
                .ok_or_else(|| anyhow::anyhow!("no leaf target for {}", kind.name()))?;
            (t.point, t.normal, t.species)
        } else {
            (
                base.position + base.forward() * 100.0,
                Vec3::Z,
                String::new(),
            )
        };
        Ok(Self {
            kind,
            target,
            normal,
            species,
            base,
        })
    }
    pub fn camera(
        &self,
        f: f32,
        terrain: &forest_terrain::Terrain,
        trail: &forest_render::trail::Trail,
        water: Option<&forest_terrain::water::Water>,
        relief: forest_render::tuning::MicroReliefTuning,
    ) -> (Camera, f32) {
        let mut c = self.base;
        let height = |xy| {
            forest_render::micro_relief::ground_height_tuned(terrain, trail, water, xy, relief)
        };
        match self.kind {
            Kind::Walk => {
                let start = trail.camera_distance().min(trail.length() - 212.0).max(0.0);
                let p = trail.point(start + 200.0 * f);
                let q = trail.point(start + 200.0 * f + 12.0);
                c.position = p.extend(height(p) + 1.6);
                c.look_at(q.extend(height(q) + 1.0));
                (c, 200.0 * f)
            }
            Kind::Riverbed => {
                let heading = self.base.forward().truncate().normalize_or(glam::Vec2::X);
                let p = self.base.position.truncate() + heading * (12.0 * f);
                let q = p + heading * 3.0;
                c.position = p.extend(height(p) + 1.2);
                c.look_at(q.extend(height(q) + 0.15));
                (c, 12.0 * f)
            }
            Kind::Fern | Kind::Tree => {
                // Log spacing gives the last centimetres the same relative pixel motion
                // as the first metres, instead of accelerating into the near plane.
                let d = 5.0 * 0.01_f32.powf(f);
                c.position = self.target + self.normal * d;
                c.look_at(self.target);
                (c, d)
            }
            Kind::Shrub => {
                // 14 m -> 1 m at a constant 3.6 cm per frame: every level change of
                // the plant passes through the view, at eye height above the ground.
                let d = 14.0 - 13.0 * f;
                let away = (self.base.position - self.target).truncate();
                let p = self.target.truncate() + away.normalize_or(glam::Vec2::X) * d;
                c.position = p.extend(height(p) + 1.5);
                c.look_at(self.target);
                (c, d)
            }
            Kind::Wind | Kind::WindFern => {
                let d = if self.kind == Kind::Wind { 10.0 } else { 2.0 };
                let away = (self.base.position - self.target)
                    .truncate()
                    .normalize_or(glam::Vec2::X);
                let p = self.target.truncate() + away * d;
                c.position = p.extend(height(p) + 1.6);
                c.look_at(self.target);
                (c, d)
            }
            Kind::WindFixed => (c, 0.0),
            Kind::Approach => {
                c.position = self.base.position + self.base.forward() * (280.0 * f);
                (c, 280.0 * f)
            }
            Kind::Pan => {
                c.yaw += 30.0_f32.to_radians() * f;
                (c, 30.0 * f)
            }
            Kind::Sky => {
                c.pitch = 55.0_f32.to_radians();
                (c, 0.0)
            }
            Kind::Handoff => {
                let d = 30.0 * 100.0_f32.powf(f);
                let direction = Vec3::new(-0.5, -0.8, 0.30).normalize();
                c.position = self.target + direction * d;
                c.look_at(self.target);
                (c, d)
            }
            Kind::Flyin => {
                // Log spacing keeps the apparent approach speed constant from 2.5 km to 4 m.
                let d = 2500.0 * (4.0_f32 / 2500.0).powf(f);
                let direction = Vec3::new(-0.5, -0.8, 0.30).normalize();
                c.position = self.target + direction * d;
                c.look_at(self.target);
                (c, d)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn approach_has_bounded_relative_step_and_reaches_five_centimetres() {
        let distances: Vec<f32> = (0..360)
            .map(|i| 5.0 * 0.01_f32.powf(i as f32 / 359.0))
            .collect();
        assert!((distances[359] - 0.05).abs() < 1e-6);
        assert!(
            distances
                .windows(2)
                .all(|p| p[1] < p[0] && p[1] / p[0] > 0.98)
        );
    }
}
