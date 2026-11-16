//! Memory-mappable M5 tree-volume sidecars.
//!
//! Sidecars are optional and versioned independently from `.fasset`; callers must
//! compare their input hash with the corresponding baked asset.

use std::{fs::File, mem::size_of, path::Path};

use bytemuck::{Pod, Zeroable};
use memmap2::{Mmap, MmapOptions};

use crate::AssetError;

pub const VOXEL_MAGIC: [u8; 8] = *b"FVOX1\0\0\0";
pub const REPRESENTATION_VERSION: u32 = 1;
pub const VOXEL_CHANNEL_BASE_COLOR_DENSITY: u32 = 1;
pub const VOXEL_GENERATOR_VERSION: u32 = 1;
pub const MAX_VOXEL_AXIS: u32 = 96;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct VoxelHeader {
    pub magic: [u8; 8],
    pub version: u32,
    pub header_bytes: u32,
    pub file_bytes: u64,
    pub asset_hash: [u8; 32],
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub dimensions: [u32; 3],
    pub cell_size: [f32; 3],
    pub data_offset: u64,
    pub data_bytes: u64,
    pub channel_layout: u32,
    pub generator_version: u32,
}

#[derive(Clone, Debug)]
pub struct VoxelWriteData {
    pub asset_hash: [u8; 32],
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub dimensions: [u32; 3],
    pub cell_size: [f32; 3],
    /// x-fastest, then y, then z. RGB is material base color; A is optical density.
    pub cells: Vec<[u8; 4]>,
}

pub fn encode_voxel_volume(data: &VoxelWriteData) -> Result<Vec<u8>, AssetError> {
    if !cfg!(target_endian = "little") {
        return Err(AssetError(
            "sidecar writer requires a little-endian host".into(),
        ));
    }
    validate_voxel_metadata(
        data.bounds_min,
        data.bounds_max,
        data.dimensions,
        data.cell_size,
    )?;
    let cell_count = volume_cell_count(data.dimensions)?;
    if data.cells.len() != cell_count {
        return Err(AssetError(
            "voxel cell count does not match dimensions".into(),
        ));
    }
    let data_bytes = cell_count
        .checked_mul(4)
        .ok_or_else(|| AssetError("voxel data length overflow".into()))?;
    let header_bytes = size_of::<VoxelHeader>();
    let file_bytes = header_bytes
        .checked_add(data_bytes)
        .ok_or_else(|| AssetError("voxel file length overflow".into()))?;
    let header = VoxelHeader {
        magic: VOXEL_MAGIC,
        version: REPRESENTATION_VERSION,
        header_bytes: header_bytes as u32,
        file_bytes: file_bytes as u64,
        asset_hash: data.asset_hash,
        bounds_min: data.bounds_min,
        bounds_max: data.bounds_max,
        dimensions: data.dimensions,
        cell_size: data.cell_size,
        data_offset: header_bytes as u64,
        data_bytes: data_bytes as u64,
        channel_layout: VOXEL_CHANNEL_BASE_COLOR_DENSITY,
        generator_version: VOXEL_GENERATOR_VERSION,
    };
    let mut bytes = Vec::with_capacity(file_bytes);
    bytes.extend_from_slice(bytemuck::bytes_of(&header));
    bytes.extend_from_slice(bytemuck::cast_slice(&data.cells));
    Ok(bytes)
}

#[derive(Clone, Copy)]
pub struct VoxelView<'a> {
    bytes: &'a [u8],
    header: &'a VoxelHeader,
}

impl<'a> VoxelView<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Result<Self, AssetError> {
        if !cfg!(target_endian = "little") {
            return Err(AssetError(
                "zero-copy sidecar views require a little-endian host".into(),
            ));
        }
        if bytes.len() < size_of::<VoxelHeader>() {
            return Err(AssetError("voxel file is shorter than its header".into()));
        }
        if !(bytes.as_ptr() as usize).is_multiple_of(std::mem::align_of::<VoxelHeader>()) {
            return Err(AssetError(
                "voxel bytes are not aligned for the header".into(),
            ));
        }
        let header = bytemuck::try_from_bytes::<VoxelHeader>(&bytes[..size_of::<VoxelHeader>()])
            .map_err(|_| AssetError("voxel header could not be read".into()))?;
        if header.magic != VOXEL_MAGIC || header.version != REPRESENTATION_VERSION {
            return Err(AssetError("invalid or unsupported voxel sidecar".into()));
        }
        if header.header_bytes as usize != size_of::<VoxelHeader>()
            || header.file_bytes != bytes.len() as u64
            || header.data_offset != size_of::<VoxelHeader>() as u64
            || header.channel_layout != VOXEL_CHANNEL_BASE_COLOR_DENSITY
            || header.generator_version != VOXEL_GENERATOR_VERSION
        {
            return Err(AssetError("invalid voxel header extent or channels".into()));
        }
        validate_voxel_metadata(
            header.bounds_min,
            header.bounds_max,
            header.dimensions,
            header.cell_size,
        )?;
        let expected = volume_cell_count(header.dimensions)?
            .checked_mul(4)
            .ok_or_else(|| AssetError("voxel data length overflow".into()))?;
        if header.data_bytes != expected as u64
            || header.data_offset.checked_add(header.data_bytes) != Some(header.file_bytes)
        {
            return Err(AssetError("invalid voxel payload length".into()));
        }
        Ok(Self { bytes, header })
    }

    pub fn header(&self) -> &'a VoxelHeader {
        self.header
    }

    pub fn matches_asset(&self, input_hash: &[u8; 32]) -> bool {
        &self.header.asset_hash == input_hash
    }

    pub fn cells(&self) -> &'a [[u8; 4]] {
        let start = self.header.data_offset as usize;
        let end = start + self.header.data_bytes as usize;
        bytemuck::cast_slice(&self.bytes[start..end])
    }
}

pub struct MappedVoxelVolume {
    _file: File,
    map: Mmap,
}

impl MappedVoxelVolume {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, AssetError> {
        let file = File::open(path).map_err(|error| AssetError(error.to_string()))?;
        // SAFETY: the mapping is read-only and the owning file remains open.
        let map = unsafe { MmapOptions::new().map(&file) }
            .map_err(|error| AssetError(error.to_string()))?;
        Ok(Self { _file: file, map })
    }

    pub fn view(&self) -> Result<VoxelView<'_>, AssetError> {
        VoxelView::from_bytes(&self.map)
    }
}

fn validate_voxel_metadata(
    bounds_min: [f32; 3],
    bounds_max: [f32; 3],
    dimensions: [u32; 3],
    cell_size: [f32; 3],
) -> Result<(), AssetError> {
    for axis in 0..3 {
        if !bounds_min[axis].is_finite()
            || !bounds_max[axis].is_finite()
            || bounds_max[axis] <= bounds_min[axis]
            || dimensions[axis] == 0
            || dimensions[axis] > MAX_VOXEL_AXIS
            || !cell_size[axis].is_finite()
            || cell_size[axis] <= 0.0
            || dimensions[axis] as f32 * cell_size[axis] + (cell_size[axis] * 1.0e-4).max(1.0e-5)
                < bounds_max[axis] - bounds_min[axis]
        {
            return Err(AssetError(
                "invalid voxel bounds, dimensions, or cell size".into(),
            ));
        }
    }
    Ok(())
}

fn volume_cell_count(dimensions: [u32; 3]) -> Result<usize, AssetError> {
    dimensions.iter().try_fold(1usize, |count, value| {
        count
            .checked_mul(*value as usize)
            .ok_or_else(|| AssetError("volume cell count overflow".into()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voxel_sidecar_round_trips_and_checks_asset_hash() {
        assert_eq!(size_of::<VoxelHeader>(), 128);
        let cells = vec![[32, 128, 64, 255]; 4 * 3 * 2];
        let encoded = encode_voxel_volume(&VoxelWriteData {
            asset_hash: [7; 32],
            bounds_min: [-1.0, -1.5, 0.0],
            bounds_max: [1.0, 1.5, 2.0],
            dimensions: [4, 3, 2],
            cell_size: [0.5, 1.0, 1.0],
            cells: cells.clone(),
        })
        .unwrap();
        let view = VoxelView::from_bytes(&encoded).unwrap();
        assert!(view.matches_asset(&[7; 32]));
        assert!(!view.matches_asset(&[8; 32]));
        assert_eq!(view.cells(), cells);
    }

    #[test]
    fn voxel_sidecar_rejects_oversized_dimensions() {
        let result = encode_voxel_volume(&VoxelWriteData {
            asset_hash: [0; 32],
            bounds_min: [0.0; 3],
            bounds_max: [1.0; 3],
            dimensions: [MAX_VOXEL_AXIS + 1, 1, 1],
            cell_size: [1.0; 3],
            cells: vec![[0; 4]],
        });
        assert!(result.is_err());
    }
}
