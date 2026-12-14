mod bake;
mod ground;
mod voxel;

use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Instant,
};

use anyhow::{Context, Result, anyhow, bail};
use forest_asset::{
    AssetView, FORMAT_VERSION, MappedAsset,
    representation::{MappedVoxelVolume, VoxelView},
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const FORMAT_SIGNATURE: &[u8] = b"forest-bake-2026-11-14-clod-bc7-v1";

#[derive(Debug, Deserialize, Serialize)]
struct Manifest {
    schema: u32,
    library_root: String,
    assets: Vec<ManifestAsset>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct ManifestAsset {
    id: String,
    name: String,
    source: String,
    kind: String,
    layer: String,
    density_per_m2: f32,
    catalog_faces: u64,
    /// Preserve the near scaffold below this local Z in whole-tree bark simplification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    whole_bark_base_height_m: Option<f32>,
    /// Rasterize the original leaf geometry and its texture colour for small spray-card trees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    voxel_from_leaves: Option<bool>,
    /// Equivalent altitude, metres. None keeps legacy manifests readable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    elevation: Option<[f32; 2]>,
    /// Fade outside each support edge; adjacent belts mix over twice this width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    elevation_fade_m: Option<f32>,
    /// Preferred relative drainage moisture interval, 0..1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    moisture_preference: Option<[f32; 2]>,
}

impl ManifestAsset {
    fn validate_habitat(&self) -> Result<()> {
        if let Some([lo, hi]) = self.elevation
            && (!lo.is_finite() || !hi.is_finite() || lo > hi)
        {
            bail!("{}: invalid elevation interval", self.id);
        }
        if let Some(width) = self.elevation_fade_m
            && (!width.is_finite() || width <= 0.0)
        {
            bail!("{}: elevation fade must be positive finite metres", self.id);
        }
        if let Some([lo, hi]) = self.moisture_preference
            && (!lo.is_finite()
                || !hi.is_finite()
                || !(0.0..=1.0).contains(&lo)
                || hi > 1.0
                || hi < lo)
        {
            bail!("{}: invalid moisture preference interval", self.id);
        }
        Ok(())
    }
}

struct BakeSummary {
    asset: ManifestAsset,
    duration_ms: u128,
    skipped: bool,
    source_faces: usize,
    lod_faces: BTreeMap<u32, u64>,
    clusters: usize,
    textures: usize,
    bytes: u64,
    meshes: usize,
    instances: usize,
}

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("bake") => {
            let mut manifest_path = None;
            let mut output_path = None;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--manifest" => manifest_path = args.next().map(PathBuf::from),
                    "--out" => output_path = args.next().map(PathBuf::from),
                    _ => bail!("unknown bake argument `{arg}`"),
                }
            }
            let manifest_path = manifest_path.ok_or_else(usage)?;
            let output_path = output_path.ok_or_else(usage)?;
            bake_manifest(&manifest_path, &output_path)
        }
        Some("ground") => {
            let mut source = None;
            let mut out = None;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--source" => source = args.next().map(PathBuf::from),
                    "--out" => out = args.next().map(PathBuf::from),
                    _ => bail!("unknown ground argument `{arg}`"),
                }
            }
            ground::bake(&source.ok_or_else(usage)?, &out.ok_or_else(usage)?)
        }
        Some("inspect") => {
            let file = args.next().ok_or_else(usage)?;
            if args.next().is_some() {
                return Err(usage());
            }
            inspect_file(Path::new(&file))
        }
        Some("voxelize") => {
            let mut manifest_path = None;
            let mut asset_dir = None;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--manifest" => manifest_path = args.next().map(PathBuf::from),
                    "--assets" => asset_dir = args.next().map(PathBuf::from),
                    _ => bail!("unknown voxelize argument `{arg}`"),
                }
            }
            voxelize_manifest(
                &manifest_path.ok_or_else(usage)?,
                &asset_dir.ok_or_else(usage)?,
            )
        }
        _ => Err(usage()),
    }
}

fn usage() -> anyhow::Error {
    anyhow!(
        "usage: forest-bake ground --source assets/ground --out baked/ground.fground | forest-bake bake --manifest assets/forest.toml --out baked/ | forest-bake voxelize --manifest assets/forest.toml --assets baked/ | forest-bake inspect <file>"
    )
}

fn bake_manifest(manifest_path: &Path, output_path: &Path) -> Result<()> {
    let manifest_text = fs::read_to_string(manifest_path)
        .with_context(|| format!("could not read manifest {}", manifest_path.display()))?;
    let manifest: Manifest = toml::from_str(&manifest_text)
        .with_context(|| format!("could not parse manifest {}", manifest_path.display()))?;
    if manifest.schema != 1 {
        bail!("unsupported manifest schema {}", manifest.schema);
    }
    if manifest.assets.is_empty() {
        bail!("manifest contains no assets");
    }
    for asset in &manifest.assets {
        asset.validate_habitat()?;
        if let Some(z) = asset.whole_bark_base_height_m
            && (!z.is_finite() || z <= 0.0)
        {
            bail!(
                "{}: whole_bark_base_height_m must be positive and finite",
                asset.id
            );
        }
    }
    let root = project_root();
    let library_root = expand_path(&manifest.library_root)?;
    let output_path = if output_path.is_absolute() {
        output_path.to_owned()
    } else {
        env::current_dir()?.join(output_path)
    };
    fs::create_dir_all(&output_path)?;

    // Bound the whole asset working set, including pxr subprocesses. This also
    // caps concurrent hero trees at two regardless of RAYON_NUM_THREADS.
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build()?;
    let results: Vec<Result<BakeSummary>> = pool.install(|| {
        manifest
            .assets
            .par_iter()
            .map(|asset| bake_one(asset, &library_root, &output_path, &root))
            .collect()
    });
    let mut summaries = Vec::with_capacity(results.len());
    for result in results {
        summaries.push(result?);
    }

    println!(
        "{:28} {:>12} {:>38} {:>10} {:>10} {:>11} {:>9}",
        "asset",
        "source faces",
        "LOD faces (levels)",
        "clusters",
        "textures",
        "file MiB",
        "bake sec"
    );
    println!("{}", "-".repeat(128));
    for summary in &summaries {
        let lod_text = summary
            .lod_faces
            .iter()
            .map(|(level, faces)| format!("L{level}:{faces}"))
            .collect::<Vec<_>>()
            .join(" ");
        println!(
            "{:28} {:>12} {:>38} {:>10} {:>10} {:>11.2} {:>8.2}{}",
            summary.asset.id,
            summary.source_faces,
            lod_text,
            summary.clusters,
            summary.textures,
            summary.bytes as f64 / (1024.0 * 1024.0),
            summary.duration_ms as f64 / 1000.0,
            if summary.skipped { " (cached)" } else { "" },
        );
    }
    println!(
        "\n{} assets written under {}",
        summaries.len(),
        output_path.display()
    );
    Ok(())
}

fn bake_one(
    asset: &ManifestAsset,
    library_root: &Path,
    output_root: &Path,
    project_root: &Path,
) -> Result<BakeSummary> {
    let started = Instant::now();
    eprintln!("baking {}", asset.id);
    let source = library_root.join(&asset.source);
    if !source.is_file() {
        bail!("{} source does not exist: {}", asset.id, source.display());
    }
    let extractor = project_root.join("tools/usd_extract.py");
    let input_hash = compute_input_hash(&source, &extractor, asset, project_root)?;
    let output_path = output_root.join(format!("{}.fasset", asset.id));
    if let Ok(mapped) = MappedAsset::open(&output_path)
        && let Ok(view) = mapped.view()
        && view.header().input_hash == input_hash
    {
        ensure_voxel(asset, &output_path, output_root)?;
        return summary_from_view(asset.clone(), started.elapsed().as_millis(), true, &view);
    }

    let intermediate = output_root.join(".intermediate").join(&asset.id);
    fs::create_dir_all(&intermediate)?;
    let result = Command::new("python3")
        .arg(&extractor)
        .arg(&source)
        .arg("--out")
        .arg(&intermediate)
        .current_dir(project_root)
        .output()
        .with_context(|| format!("could not launch pxr extractor for {}", asset.id))?;
    if !result.status.success() {
        bail!(
            "pxr extraction failed for {}: {}{}",
            asset.id,
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
    eprint!("{}", String::from_utf8_lossy(&result.stdout));

    let encoded = bake::build_asset(&intermediate, &input_hash, asset.whole_bark_base_height_m)
        .with_context(|| format!("could not bake {}", asset.id))?;
    let temporary = output_path.with_extension("fasset.tmp");
    {
        let mut file = File::create(&temporary)?;
        file.write_all(&encoded)?;
        file.sync_all()?;
    }
    drop(encoded);
    let correction = Command::new("python3")
        .arg(project_root.join("tools/compensate_lods.py"))
        .arg(&temporary)
        .arg("--report")
        .arg(output_path.with_extension("coverage.json"))
        .arg("--source-scene")
        .arg(intermediate.join("scene.json"))
        .output()
        .context("could not launch coverage calibration")?;
    eprint!("{}", String::from_utf8_lossy(&correction.stdout));
    if !correction.status.success() {
        bail!(
            "coverage calibration failed for {}: {}",
            asset.id,
            String::from_utf8_lossy(&correction.stderr)
        );
    }
    // Never publish an invalid v2 extension, including a malformed calibration.
    MappedAsset::open(&temporary)?.view()?;
    fs::rename(&temporary, &output_path)?;
    let mapped = MappedAsset::open(&output_path)?;
    let view = mapped.view()?;
    ensure_voxel(asset, &output_path, output_root)?;
    summary_from_view(asset.clone(), started.elapsed().as_millis(), false, &view)
}

fn voxelize_manifest(manifest_path: &Path, asset_dir: &Path) -> Result<()> {
    let manifest_text = fs::read_to_string(manifest_path)
        .with_context(|| format!("could not read manifest {}", manifest_path.display()))?;
    let manifest: Manifest = toml::from_str(&manifest_text)
        .with_context(|| format!("could not parse manifest {}", manifest_path.display()))?;
    if manifest.schema != 1 || manifest.assets.is_empty() {
        bail!("voxelize requires a nonempty schema-1 manifest");
    }
    fs::create_dir_all(asset_dir)?;
    let mut total_bytes = 0u64;
    let mut count = 0usize;
    for asset in &manifest.assets {
        if !is_tree_kind(&asset.kind) && !understory_voxel_candidate(asset) {
            continue;
        }
        let asset_path = asset_dir.join(format!("{}.fasset", asset.id));
        let written = ensure_voxel(asset, &asset_path, asset_dir)?;
        if written.is_none() && !asset_dir.join(format!("{}.fvox", asset.id)).exists() {
            continue;
        }
        let bytes = written.unwrap_or_else(|| {
            fs::metadata(asset_dir.join(format!("{}.fvox", asset.id)))
                .map(|metadata| metadata.len())
                .unwrap_or(0)
        });
        total_bytes = total_bytes.saturating_add(bytes);
        count += 1;
        println!(
            "{:28} {:>9.2} MiB{}",
            asset.id,
            bytes as f64 / (1024.0 * 1024.0),
            if written.is_none() { " (cached)" } else { "" }
        );
    }
    if count == 0 {
        bail!("manifest contains no tree, sapling, or medium_tree assets");
    }
    println!(
        "\n{} voxel sidecars under {} ({:.2} MiB total)",
        count,
        asset_dir.display(),
        total_bytes as f64 / (1024.0 * 1024.0)
    );
    Ok(())
}

/// Returns the sidecar byte count when it was written and `None` when its hash matched.
fn ensure_voxel(
    asset: &ManifestAsset,
    asset_path: &Path,
    output_root: &Path,
) -> Result<Option<u64>> {
    if !is_tree_kind(&asset.kind) && !understory_voxel_candidate(asset) {
        return Ok(None);
    }
    if !is_tree_kind(&asset.kind) {
        let mapped = MappedAsset::open(asset_path)
            .with_context(|| format!("could not map asset {}", asset_path.display()))?;
        let view = mapped
            .view()
            .with_context(|| format!("invalid asset {}", asset_path.display()))?;
        if view.header().bounds_max[2] < UNDERSTORY_VOXEL_MIN_HEIGHT {
            return Ok(None);
        }
    }
    let voxel_path = output_root.join(format!("{}.fvox", asset.id));
    if let Ok(mapped) = MappedVoxelVolume::open(&voxel_path)
        && let Ok(view) = mapped.view()
        && let Ok(mapped_asset) = MappedAsset::open(asset_path)
        && let Ok(asset_view) = mapped_asset.view()
        && view.matches_asset(&asset_view.header().input_hash)
        && view.cells().iter().any(|cell| cell[3] > 0)
    {
        return Ok(None);
    }
    let mapped = MappedAsset::open(asset_path)
        .with_context(|| format!("could not map tree asset {}", asset_path.display()))?;
    let view = mapped
        .view()
        .with_context(|| format!("invalid tree asset {}", asset_path.display()))?;
    let from_leaves = asset.voxel_from_leaves.unwrap_or(false);
    let tints = if is_tree_kind(&asset.kind) && !from_leaves {
        Vec::new()
    } else {
        material_texture_means(&view, &output_root.join(".intermediate").join(&asset.id))
    };
    let mut bytes = voxel::build(&view, &tints, from_leaves)
        .with_context(|| format!("could not voxelize {}", asset.id))?;
    if from_leaves {
        // Match the final mesh in two horizontal views and from above before
        // publishing. Only the density channel of occupied cells is adjusted.
        let mut child = Command::new("python3")
            .arg(project_root().join("tools/sapling_voxel.py"))
            .arg(asset_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        child
            .stdin
            .take()
            .context("missing voxel calibration stdin")?
            .write_all(&bytes)?;
        let output = child.wait_with_output()?;
        let volume = VoxelView::from_bytes(&bytes)?;
        if !output.status.success() || output.stdout.len() != volume.cells().len() {
            bail!("sapling voxel density calibration failed for {}", asset.id);
        }
        let offset = volume.header().data_offset as usize;
        for (cell, density) in bytes[offset..]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(output.stdout)
        {
            cell[3] = density;
        }
    }
    let voxel_view = VoxelView::from_bytes(&bytes)?;
    if !voxel_view.matches_asset(&view.header().input_hash) {
        bail!("voxel hash mismatch for {}", asset.id);
    }
    if !voxel_view.cells().iter().any(|cell| cell[3] > 0) {
        bail!("voxel volume for {} contains no occupied cells", asset.id);
    }
    let byte_count = bytes.len() as u64;
    atomic_write(&voxel_path, &bytes)?;
    let mapped_voxel = MappedVoxelVolume::open(&voxel_path)?;
    let verified = mapped_voxel.view()?;
    if !verified.matches_asset(&view.header().input_hash)
        || !verified.cells().iter().any(|cell| cell[3] > 0)
    {
        bail!("published voxel sidecar for {} failed validation", asset.id);
    }
    eprintln!(
        "wrote {} ({:.2} MiB)",
        voxel_path.display(),
        byte_count as f64 / (1024.0 * 1024.0)
    );
    Ok(Some(byte_count))
}

/// T53: mean linear colour of each material's base-color texture over its
/// opaque texels, read from the extractor's intermediate PNGs. Materials
/// without a readable texture keep 1 (factor only). A far volume of a
/// silvergrass tussock is otherwise the generic canopy green.
fn material_texture_means(view: &AssetView<'_>, intermediate: &Path) -> Vec<[f32; 3]> {
    let Ok(materials) = view.materials() else {
        return Vec::new();
    };
    let scene: Option<serde_json::Value> = fs::read(intermediate.join("scene.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let lookup = |name: &str| -> Option<[f32; 3]> {
        let entry = scene.as_ref()?["materials"]
            .as_array()?
            .iter()
            .find(|m| m["name"].as_str() == Some(name))?;
        let file = entry["textures"]["base_color"]["file"].as_str()?;
        let cutoff = entry["alpha_cutoff"].as_f64().unwrap_or(0.5) as f32;
        let image = image::open(intermediate.join(file)).ok()?.into_rgba8();
        let srgb = |c: u8| {
            let c = c as f32 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let (mut sum, mut n) = ([0.0f64; 3], 0.0f64);
        for px in image.pixels().step_by(3) {
            if (px[3] as f32 / 255.0) < cutoff {
                continue;
            }
            for (s, &c) in sum.iter_mut().zip(&px.0[..3]) {
                *s += srgb(c) as f64;
            }
            n += 1.0;
        }
        (n > 0.0).then(|| sum.map(|s| (s / n) as f32))
    };
    materials
        .iter()
        .map(|m| {
            view.string(m.name)
                .ok()
                .and_then(lookup)
                .unwrap_or([1.0; 3])
        })
        .collect()
}

/// T53: understorey plants this tall keep a far volume after their mesh fades.
const UNDERSTORY_VOXEL_MIN_HEIGHT: f32 = 0.8;
/// Denser mats (arrow bamboo) would multiply far instances; the terrain paints them.
const UNDERSTORY_VOXEL_MAX_DENSITY: f32 = 0.4;

fn understory_voxel_candidate(asset: &ManifestAsset) -> bool {
    asset.layer == "understory"
        && matches!(
            asset.kind.as_str(),
            "fern" | "shrub" | "grass" | "groundcover"
        )
        // Arrow bamboo shares a dense stand between several variants.
        && !asset.id.starts_with("taiwan_arrow_bamboo_")
        && asset.density_per_m2 <= UNDERSTORY_VOXEL_MAX_DENSITY
}

fn is_tree_kind(kind: &str) -> bool {
    matches!(kind, "hero" | "sapling" | "medium_tree")
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension(format!(
        "{}.tmp",
        path.extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("bin")
    ));
    {
        let mut file = File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    fs::rename(&temporary, path)?;
    Ok(())
}

fn compute_input_hash(
    source: &Path,
    extractor: &Path,
    asset: &ManifestAsset,
    project_root: &Path,
) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    hash.update(FORMAT_SIGNATURE);
    hash.update(FORMAT_VERSION.to_le_bytes());
    hash.update(serde_json_bytes(asset)?);
    let mut file = File::open(source)?;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
    }
    let extractor_bytes = fs::read(extractor)
        .with_context(|| format!("could not read extractor {}", extractor.display()))?;
    hash.update(extractor_bytes);
    for relative in [
        "tools/beech_lod.py",
        "tools/fern_lod.py",
        "tools/shrub_lod.py",
        "crates/forest-bake/src/main.rs",
        "crates/forest-bake/src/bake.rs",
        "crates/forest-asset/src/lib.rs",
        "crates/forest-bake/src/whole.rs",
        "tools/compensate_lods.py",
        "tools/preview_lods.py",
        "tools/preview_raster.c",
    ] {
        hash.update(fs::read(project_root.join(relative))?);
    }
    if asset.voxel_from_leaves.unwrap_or(false) {
        hash.update(fs::read(
            project_root.join("crates/forest-bake/src/voxel.rs"),
        )?);
        hash.update(fs::read(project_root.join("tools/sapling_voxel.py"))?);
    }
    Ok(hash.finalize().into())
}

fn serde_json_bytes<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    Ok(toml::to_string(value)?.into_bytes())
}

fn summary_from_view(
    asset: ManifestAsset,
    duration_ms: u128,
    skipped: bool,
    view: &AssetView<'_>,
) -> Result<BakeSummary> {
    let meshes = view.meshes()?;
    let lods = view.lods()?;
    let mut lod_faces = BTreeMap::new();
    let max_level = lods.iter().map(|lod| lod.level).max().unwrap_or(0);
    for level in 0..=max_level {
        let mut faces = 0;
        for mesh in meshes {
            let chain = &lods[mesh.first_lod as usize..(mesh.first_lod + mesh.lod_count) as usize];
            if let Some(lod) = chain.get(level as usize).or_else(|| chain.last()) {
                faces += u64::from(lod.triangle_count);
            }
        }
        lod_faces.insert(level, faces);
    }
    let source_faces = meshes
        .iter()
        .map(|mesh| mesh.index_count / 3)
        .map(|count| count as usize)
        .sum();
    let bytes = view.header().file_bytes;
    Ok(BakeSummary {
        asset,
        duration_ms,
        skipped,
        source_faces,
        lod_faces,
        clusters: view.header().cluster_count as usize,
        textures: view.header().texture_count as usize,
        bytes,
        meshes: meshes.len(),
        instances: view.header().instance_count as usize,
    })
}

fn inspect_file(path: &Path) -> Result<()> {
    if path.extension().is_some_and(|e| e == "fground") {
        let mapped = forest_asset::ground::MappedGround::open(path)?;
        let view = mapped.view()?;
        println!("ground: {:#?}", view.header());
        return Ok(());
    }
    let mapped =
        MappedAsset::open(path).with_context(|| format!("could not map {}", path.display()))?;
    let view = mapped
        .view()
        .with_context(|| format!("invalid asset {}", path.display()))?;
    let summary = summary_from_view(
        ManifestAsset {
            id: path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("asset")
                .to_owned(),
            name: String::new(),
            source: String::new(),
            kind: String::new(),
            layer: String::new(),
            density_per_m2: 0.0,
            catalog_faces: 0,
            voxel_from_leaves: None,
            whole_bark_base_height_m: None,
            elevation: None,
            elevation_fade_m: None,
            moisture_preference: None,
        },
        0,
        false,
        &view,
    )?;
    println!("Asset: {}", path.display());
    println!(
        "Format: v{}; {:.2} MiB",
        view.header().version,
        summary.bytes as f64 / (1024.0 * 1024.0)
    );
    println!(
        "Bounds: min {:?}, max {:?}; sphere {:?}",
        view.header().bounds_min,
        view.header().bounds_max,
        view.header().bounding_sphere
    );
    println!(
        "Meshes: {}; prototypes: {}; PointInstancer transforms: {}",
        summary.meshes,
        view.header().prototype_count,
        summary.instances
    );
    println!("Source geometry faces: {}", summary.source_faces);
    println!(
        "LOD faces: {}",
        summary
            .lod_faces
            .iter()
            .map(|(level, faces)| format!("L{level} {faces}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!("Meshlet clusters: {}", summary.clusters);
    let whole = view.whole_tree_lods()?;
    if !whole.is_empty() {
        println!(
            "Whole-tree LOD faces: {}",
            whole
                .iter()
                .map(|l| format!(
                    "L{} {} (error {:.4} m)",
                    l.level,
                    l.index_count / 3,
                    l.geometric_error
                ))
                .collect::<Vec<_>>()
                .join(", ")
        );
        println!(
            "Whole-tree switch error: {:.4} m; one indexed draw; no PointInstancer reads",
            view.geometry_footer().unwrap().switch_error
        );
    }
    println!(
        "Coverage-corrected discrete LODs: {}",
        view.geometry_lods()?.len() - whole.len()
    );

    let mut formats = BTreeMap::new();
    for texture in view.textures()? {
        let format = match texture.format {
            forest_asset::TEXTURE_BC7_RGBA => "BC7 base color",
            forest_asset::TEXTURE_BC5_RG => "BC5 normal",
            forest_asset::TEXTURE_BC4_R => "BC4 mask",
            forest_asset::TEXTURE_BC7_ORM => "BC7 ORM",
            _ => "unknown",
        };
        *formats.entry(format).or_insert(0usize) += 1;
    }
    println!(
        "Textures: {}",
        formats
            .iter()
            .map(|(format, count)| format!("{count} {format}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!("File bytes: {}", summary.bytes);
    Ok(())
}

fn expand_path(value: &str) -> Result<PathBuf> {
    if let Some(rest) = value.strip_prefix("~/") {
        return Ok(
            PathBuf::from(env::var_os("HOME").ok_or_else(|| anyhow!("HOME is not set"))?)
                .join(rest),
        );
    }
    if value == "~" {
        return Ok(PathBuf::from(
            env::var_os("HOME").ok_or_else(|| anyhow!("HOME is not set"))?,
        ));
    }
    let path = PathBuf::from(value);
    if path.is_absolute() {
        Ok(path)
    } else {
        Ok(env::current_dir()?.join(path))
    }
}

fn project_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

#[cfg(test)]
mod habitat_tests {
    use super::*;

    #[test]
    fn legacy_manifests_and_new_habitat_fields_parse() {
        let text = "id='test'\nname='test'\nsource='test.usdz'\nkind='hero'\nlayer='tree'\ndensity_per_m2=0.01\ncatalog_faces=10\n";
        let legacy: ManifestAsset = toml::from_str(text).unwrap();
        legacy.validate_habitat().unwrap();
        assert!(legacy.elevation.is_none());
        let added = format!(
            "{text}elevation=[1500,2500]\nelevation_fade_m=125\nmoisture_preference=[0.4,1.0]\n"
        );
        let asset: ManifestAsset = toml::from_str(&added).unwrap();
        asset.validate_habitat().unwrap();
        assert_eq!(asset.elevation, Some([1500.0, 2500.0]));
        let mut invalid = asset.clone();
        invalid.elevation = Some([3000.0, 1500.0]);
        assert!(invalid.validate_habitat().is_err());
        invalid = asset.clone();
        invalid.elevation_fade_m = Some(0.0);
        assert!(invalid.validate_habitat().is_err());
        invalid = asset;
        invalid.moisture_preference = Some([-0.1, 1.0]);
        assert!(invalid.validate_habitat().is_err());
    }
}
