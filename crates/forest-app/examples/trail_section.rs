//! Diagnostic: terrain cross-sections perpendicular to the trail (cut-bank height / slope).
use forest_render::trail::Trail;
use glam::Vec2;
fn main() {
    let p = forest_terrain::TerrainParams::default();
    let (t, trail, _) = forest_terrain::generate_with_trail(&p);
    let trail = Trail::new(trail);
    let walk: f32 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(145.0);
    let start = trail.camera_distance().min(trail.length() - 212.0);
    let sun = forest_render::RenderSettings::default().sun_dir();
    for ds in [-4.0f32, 0.0, 4.0, 8.0, 12.0] {
        let s = start + walk + ds;
        let a = trail.point(s);
        let b = trail.point(s + 1.0);
        let dir = (b - a).normalize();
        let side = Vec2::new(-dir.y, dir.x);
        println!(
            "s={:.1} centre=({:.1},{:.1}) z={:.2}",
            walk + ds,
            a.x,
            a.y,
            t.height_at(a.x, a.y)
        );
        let mut line = String::new();
        for k in -12..=12 {
            let q = a + side * k as f32;
            let h = t.height_at(q.x, q.y) - t.height_at(a.x, a.y);
            let e = 1.0;
            let dx = (t.height_at(q.x + e, q.y) - t.height_at(q.x - e, q.y)) / (2.0 * e);
            let dy = (t.height_at(q.x, q.y + e) - t.height_at(q.x, q.y - e)) / (2.0 * e);
            let n = glam::Vec3::new(-dx, -dy, 1.0).normalize();
            line += &format!(
                "[{k:+} h{h:+.1} s{:.0}° nl{:+.2}] ",
                n.z.acos().to_degrees(),
                n.dot(sun)
            );
        }
        println!("{line}");
    }
}
