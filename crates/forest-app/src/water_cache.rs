//! Streaming diagnostic sidecar; not an engine asset format. Native little endian on Linux.
use anyhow::{Result, ensure};
use forest_terrain::water::{Camera, Crossing, Lake, Water};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
};
#[derive(Serialize, Deserialize)]
struct Metadata {
    lakes: Vec<(f32, f32, [f32; 3], [f32; 3])>,
    crossings: Vec<([[f32; 3]; 2], f32)>,
    cameras: [Option<([f32; 3], [f32; 3])>; 2],
}
fn read_vec<T: bytemuck::Pod + bytemuck::Zeroable>(r: &mut impl Read, n: usize) -> Result<Vec<T>> {
    let mut v = vec![T::zeroed(); n];
    r.read_exact(bytemuck::cast_slice_mut(&mut v))?;
    Ok(v)
}
pub fn save(path: &Path, water: &Water) -> Result<()> {
    let tmp = path.with_extension("water-partial");
    let mut w = BufWriter::new(File::create(&tmp)?);
    w.write_all(b"T17WATR1")?;
    for bytes in [
        bytemuck::cast_slice(&water.surface_m),
        bytemuck::cast_slice(&water.depth_m),
        bytemuck::cast_slice(&water.velocity_mps),
        bytemuck::cast_slice(&water.banks),
        bytemuck::cast_slice(&water.lake_id),
    ] {
        w.write_all(bytes)?;
    }
    let camera = |c: &Option<Camera>| c.as_ref().map(|c| (c.position, c.forward));
    serde_json::to_writer(
        &mut w,
        &Metadata {
            lakes: water
                .lakes
                .iter()
                .map(|l| (l.surface_m, l.area_m2, l.center, l.outlet))
                .collect(),
            crossings: water
                .crossings
                .iter()
                .map(|c| (c.endpoints, c.clearance_m))
                .collect(),
            cameras: [camera(&water.river_camera), camera(&water.lake_camera)],
        },
    )?;
    w.flush()?;
    drop(w);
    std::fs::rename(tmp, path)?;
    Ok(())
}
pub fn load(path: &Path, n: usize) -> Result<Water> {
    let mut r = BufReader::new(File::open(path)?);
    let mut magic = [0; 8];
    r.read_exact(&mut magic)?;
    ensure!(&magic == b"T17WATR1", "invalid water diagnostic cache");
    let surface_m = read_vec(&mut r, n)?;
    let depth_m = read_vec(&mut r, n)?;
    let velocity_mps = read_vec(&mut r, n)?;
    let banks = read_vec(&mut r, n)?;
    let lake_id = read_vec(&mut r, n)?;
    let m: Metadata = serde_json::from_reader(r)?;
    let camera =
        |v: Option<([f32; 3], [f32; 3])>| v.map(|(position, forward)| Camera { position, forward });
    Ok(Water {
        surface_m,
        depth_m,
        velocity_mps,
        banks,
        lake_id,
        lakes: m
            .lakes
            .into_iter()
            .map(|(surface_m, area_m2, center, outlet)| Lake {
                surface_m,
                area_m2,
                center,
                outlet,
            })
            .collect(),
        crossings: m
            .crossings
            .into_iter()
            .map(|(endpoints, clearance_m)| Crossing {
                endpoints,
                clearance_m,
            })
            .collect(),
        river_camera: camera(m.cameras[0]),
        lake_camera: camera(m.cameras[1]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn streams_water_layers_and_preserves_lake_and_bridge_metadata() {
        let w = Water {
            surface_m: vec![2.0; 16],
            depth_m: vec![0.25; 16],
            velocity_mps: vec![[1.0, -2.0]; 16],
            banks: vec![[32, 64, 128, 255]; 16],
            lake_id: vec![1; 16],
            lakes: vec![Lake {
                surface_m: 2.0,
                area_m2: 64.0,
                center: [1.0, 2.0, 2.0],
                outlet: [3.0, 4.0, 2.0],
            }],
            crossings: vec![Crossing {
                endpoints: [[0.0, 0.0, 3.0], [4.0, 0.0, 3.0]],
                clearance_m: 1.0,
            }],
            river_camera: Some(Camera {
                position: [1.0, 2.0, 3.0],
                forward: [0.0, 1.0, 0.0],
            }),
            lake_camera: None,
        };
        let path = std::env::temp_dir().join(format!("forest-water-{}.bin", std::process::id()));
        save(&path, &w).unwrap();
        let r = load(&path, 16).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(w.surface_m, r.surface_m);
        assert_eq!(w.depth_m, r.depth_m);
        assert_eq!(w.velocity_mps, r.velocity_mps);
        assert_eq!(w.banks, r.banks);
        assert_eq!(w.lake_id, r.lake_id);
        assert_eq!(r.lakes[0].surface_m, 2.0);
        assert_eq!(r.crossings[0].endpoints, w.crossings[0].endpoints);
        assert_eq!(r.river_camera.unwrap().forward, [0.0, 1.0, 0.0]);
        assert!(r.lake_camera.is_none());
    }
}
