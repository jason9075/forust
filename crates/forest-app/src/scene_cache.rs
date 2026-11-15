//! Optional diagnostic replay cache. Streams existing generated CPU layers;
//! not an engine asset format and never used without --scene-cache.
use anyhow::{Context, Result, ensure};
use forest_render::trail::Trail;
use forest_terrain::{Terrain, TerrainParams};
use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
};

fn u32_in(r: &mut impl Read) -> Result<u32> {
    let mut b = [0; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}
fn f32_in(r: &mut impl Read) -> Result<f32> {
    Ok(f32::from_bits(u32_in(r)?))
}
fn floats_in(r: &mut impl Read, n: usize) -> Result<Vec<f32>> {
    (0..n).map(|_| f32_in(r)).collect()
}
fn floats_out(w: &mut impl Write, v: &[f32]) -> Result<()> {
    for x in v {
        w.write_all(&x.to_le_bytes())?;
    }
    Ok(())
}

pub fn load(path: &Path, p: &TerrainParams) -> Result<(Terrain, Trail)> {
    let mut r = BufReader::new(File::open(path)?);
    let mut magic = [0; 8];
    r.read_exact(&mut magic)?;
    ensure!(&magic == b"T9REPLAY", "invalid diagnostic scene cache");
    ensure!(
        u32_in(&mut r)? == p.size
            && f32_in(&mut r)? == p.meters_per_texel
            && u32_in(&mut r)? == p.seed
            && f32_in(&mut r)? == p.relief_m,
        "scene cache parameters differ"
    );
    ensure!(
        p.size <= 8192,
        "diagnostic scene cache exceeds terrain limit"
    );
    let n = (p.size as usize)
        .checked_mul(p.size as usize)
        .context("scene dimensions overflow")?;
    let heights = floats_in(&mut r, n)?;
    let mut scatter_masks = vec![[0; 4]; n];
    for m in &mut scatter_masks {
        r.read_exact(m)?;
    }
    let normals = (0..n)
        .map(|_| Ok([f32_in(&mut r)?, f32_in(&mut r)?, f32_in(&mut r)?]))
        .collect::<Result<Vec<_>>>()?;
    let t = Terrain {
        size: p.size,
        meters_per_texel: p.meters_per_texel,
        heights,
        scatter_masks,
        normals,
        slopes: floats_in(&mut r, n)?,
        moisture: floats_in(&mut r, n)?,
        channels: floats_in(&mut r, n)?,
        clearing_openness: floats_in(&mut r, n)?,
        vegetation_slopes: floats_in(&mut r, n)?,
        forest_character: floats_in(&mut r, n)?,
    };
    let count = u32_in(&mut r)? as usize;
    ensure!(count <= 16384, "diagnostic trail too long");
    let points = (0..count)
        .map(|_| Ok([f32_in(&mut r)?, f32_in(&mut r)?, f32_in(&mut r)?]))
        .collect::<Result<Vec<_>>>()?;
    ensure!(r.read(&mut [0])? == 0, "scene cache trailing data");
    Ok((t, Trail::new(forest_terrain::trail::Trail { points })))
}

pub fn save(path: &Path, p: &TerrainParams, t: &Terrain, trail: &Trail) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("partial");
    let mut w = BufWriter::new(File::create(&tmp)?);
    w.write_all(b"T9REPLAY")?;
    w.write_all(&p.size.to_le_bytes())?;
    floats_out(&mut w, &[p.meters_per_texel])?;
    w.write_all(&p.seed.to_le_bytes())?;
    floats_out(&mut w, &[p.relief_m])?;
    floats_out(&mut w, &t.heights)?;
    for m in &t.scatter_masks {
        w.write_all(m)?;
    }
    for n in &t.normals {
        floats_out(&mut w, n)?;
    }
    for field in [
        &t.slopes,
        &t.moisture,
        &t.channels,
        &t.clearing_openness,
        &t.vegetation_slopes,
        &t.forest_character,
    ] {
        floats_out(&mut w, field)?;
    }
    w.write_all(&(trail.source.points.len() as u32).to_le_bytes())?;
    for point in &trail.source.points {
        floats_out(&mut w, point)?;
    }
    w.flush()?;
    drop(w);
    std::fs::rename(tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_keeps_geometry_scatter_and_route_identical() {
        let p = TerrainParams {
            size: 32,
            relief_m: 5.0,
            ..Default::default()
        };
        let (t, source, _) = forest_terrain::generate_with_trail(&p);
        let trail = Trail::new(source);
        let path = std::env::temp_dir().join(format!("forest-replay-{}.bin", std::process::id()));
        save(&path, &p, &t, &trail).unwrap();
        let (r, route) = load(&path, &p).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(t.heights, r.heights);
        assert_eq!(t.normals, r.normals);
        assert_eq!(t.scatter_masks, r.scatter_masks);
        assert_eq!(t.moisture, r.moisture);
        assert_eq!(trail.source, route.source);
    }
}
