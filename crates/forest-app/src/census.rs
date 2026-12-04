//! `--species-census PREFIX`: whole-terrain species counts for the lod-viewer
//! distribution map (`tools/lod-viewer/map.html`). Writes `PREFIX.json`,
//! `PREFIX.counts.u16` (`[species][y][x]`) and `PREFIX.env.f32` (`[channel][y][x]`).

use anyhow::{Context, Result};
use forest_render::Renderer;
use forest_render::vegetation::census::ENV_CHANNELS;
use std::path::Path;

pub fn write(renderer: &Renderer, prefix: &str, manifest: &str, base_elevation: f32) -> Result<()> {
    let start = std::time::Instant::now();
    let census = renderer
        .species_census()
        .context("--species-census 需要植被（不可與 --no-veg 併用）")?;
    let plane = (census.bins_per_side * census.bins_per_side) as usize;
    eprintln!(
        "species census: {} species, {}² bins @ {} m, {:.1} s",
        census.species.len(),
        census.bins_per_side,
        census.bin_size,
        start.elapsed().as_secs_f32()
    );
    let prefix = Path::new(prefix);
    if let Some(dir) = prefix.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let with = |ext: &str| prefix.with_extension(ext);
    let counts: Vec<u16> = census.counts.iter().map(|&c| c.min(65535) as u16).collect();
    std::fs::write(with("counts.u16"), bytemuck::cast_slice(&counts))?;
    std::fs::write(with("env.f32"), bytemuck::cast_slice(&census.env))?;
    let species: Vec<serde_json::Value> = census
        .species
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let plane = &census.counts[i * plane..(i + 1) * plane];
            serde_json::json!({
                "id": s.id,
                "kind": s.kind,
                "layer": s.layer,
                "bank_variant": s.bank_variant,
                "total": plane.iter().map(|&c| c as u64).sum::<u64>(),
                "max": plane.iter().copied().max().unwrap_or(0),
            })
        })
        .collect();
    let env: Vec<serde_json::Value> = ENV_CHANNELS
        .iter()
        .enumerate()
        .map(|(k, name)| {
            let v = &census.env[k * plane..(k + 1) * plane];
            let (lo, hi) = v
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), &x| {
                    (a.min(x), b.max(x))
                });
            serde_json::json!({ "name": name, "min": lo, "max": hi })
        })
        .collect();
    let meta = serde_json::json!({
        "manifest": manifest,
        "base_elevation": base_elevation,
        "bin_size": census.bin_size,
        "bins": census.bins_per_side,
        "extent": census.bin_size * census.bins_per_side as f32,
        "species": species,
        "env": env,
    });
    std::fs::write(with("json"), serde_json::to_vec_pretty(&meta)?)?;
    eprintln!("species census → {}", with("json").display());
    Ok(())
}
