//! Leaf texture density of every asset's finest LOD (texels per metre of leaf
//! surface), to judge whether a close-up shows real texels or magnified ones.
//!
//! `tools/capped -- cargo run --release -p forest-render --example leaf_texels -- [manifest] [baked]`

use forest_render::vegetation::library::VegLibraryData;
use glam::{Vec2, Vec3};

const LEAF: u32 = 4;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let manifest = args.next().unwrap_or_else(|| "assets/forest.toml".into());
    let baked = args.next().unwrap_or_else(|| "baked".into());
    let lib = VegLibraryData::load(manifest.as_ref(), baked.as_ref())?;
    println!("asset\tlayer\tleaf_texture\ttexels_per_m\tpx_per_texel_at_0.4m_1440p");
    for a in &lib.assets {
        let Some(lod) = a.lods.first() else { continue };
        let map = forest_asset::MappedAsset::open(&a.path).map_err(|e| anyhow::anyhow!("{e}"))?;
        let view = map.view().map_err(|e| anyhow::anyhow!("{e}"))?;
        let textures = view.textures().map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut ranges = vec![(lod.masked_first, lod.masked_count)];
        if !lod.parts.is_empty() {
            ranges = lod
                .parts
                .iter()
                .filter(|p| p.masked != 0)
                .map(|p| (p.first_index, p.index_count))
                .collect();
        }
        // Texel area and surface area summed over leaf triangles (inner transforms of
        // instanced parts are rigid up to uniform scale, ignored here).
        let (mut texels, mut area, mut size) = (0.0f64, 0.0f64, (0u32, 0u32));
        for (first, count) in ranges {
            for t in (first..first + count).step_by(3) {
                let v: Vec<_> = (0..3)
                    .map(|k| lib.vertices[lib.indices[(t + k) as usize] as usize])
                    .collect();
                let m = lib.materials[(v[0].misc & 0xfff) as usize];
                if m.flags & LEAF == 0 || m.base_tex == u32::MAX {
                    continue;
                }
                let tex = &textures[(m.base_tex - a.texture_base) as usize];
                let p: Vec<Vec3> = v.iter().map(|v| Vec3::from(v.position)).collect();
                let uv: Vec<Vec2> = v.iter().map(|v| Vec2::from(v.uv)).collect();
                let world = (p[1] - p[0]).cross(p[2] - p[0]).length() as f64 * 0.5;
                let uv_area = ((uv[1] - uv[0]).perp_dot(uv[2] - uv[0])).abs() as f64 * 0.5;
                texels += uv_area * tex.width as f64 * tex.height as f64;
                area += world;
                size = (tex.width, tex.height);
            }
        }
        if area > 0.0 {
            let density = (texels / area).sqrt();
            // 1440p, 60° vertical FOV: 1 m at 0.4 m distance spans 1247 / 0.4 pixels.
            println!(
                "{}\t{:?}\t{}x{}\t{:.0}\t{:.1}",
                a.id,
                a.layer,
                size.0,
                size.1,
                density,
                1247.0 / 0.4 / density
            );
        }
    }
    Ok(())
}
