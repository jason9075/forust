//! 印出植被庫的展開規模（用 tools/capped 執行）。
use forest_render::vegetation::library::VegLibraryData;
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| "baked".into());
    let t0 = std::time::Instant::now();
    let manifest = std::env::args()
        .nth(2)
        .unwrap_or_else(|| "assets/forest.toml".into());
    let lib = VegLibraryData::load(manifest.as_ref(), &dir)?;
    println!(
        "load {:.2}s, CPU {} MB, vertices {}, indices {}, materials {}, textures {}",
        t0.elapsed().as_secs_f32(),
        lib.cpu_bytes() >> 20,
        lib.vertices.len(),
        lib.indices.len(),
        lib.materials.len(),
        lib.texture_count
    );
    for (id, why) in &lib.rejected {
        println!("排除 {id}: {why}");
    }
    for a in &lib.assets {
        let lods: Vec<String> = a
            .lods
            .iter()
            .map(|l| format!("{}t e{:.3}", l.triangles(), l.error))
            .collect();
        println!(
            "{:<24} {:<11} h={:5.1} r={:5.1} verts {:>7} | {}",
            a.id,
            a.kind,
            a.height(),
            a.sphere[3],
            a.vertex_count,
            lods.join("  ")
        );
    }
    for (i, m) in lib.materials.iter().enumerate() {
        println!(
            "mat {i}: flags {:#x} cutoff {} ss {} rough {} color {:?} tex {} {} {}",
            m.flags,
            m.alpha_cutoff,
            m.subsurface,
            m.roughness,
            m.base_color,
            m.base_tex,
            m.normal_tex,
            m.orm_tex
        );
    }
    Ok(())
}
