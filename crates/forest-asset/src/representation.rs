//! Memory-mappable M5 tree volumes and M6 landscape proxy sidecars.
//!
//! Sidecars are optional and versioned independently from `.fasset`; callers must
//! compare their input hash with the corresponding baked asset or terrain recipe.

use std::{fs::File, mem::size_of, path::Path};

use bytemuck::{Pod, Zeroable};
use memmap2::{Mmap, MmapOptions};

use crate::AssetError;

pub const VOXEL_MAGIC: [u8; 8] = *b"FVOX1\0\0\0";
pub const PROXY_MAGIC: [u8; 8] = *b"FPROXY1\0";
pub const REPRESENTATION_VERSION: u32 = 1;
pub const VOXEL_CHANNEL_BASE_COLOR_DENSITY: u32 = 1;
pub const PROXY_CHANNEL_CHARACTER_MOISTURE_DENSITY_OCCUPANCY: u32 = 1;
pub const VOXEL_GENERATOR_VERSION: u32 = 1;
pub const MAX_VOXEL_AXIS: u32 = 96;
pub const MAX_PROXY_AXIS: u32 = 16_384;
pub const MAX_PROXY_CHUNKS: u32 = 1_048_576;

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

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ProxyHeader {
    pub magic: [u8; 8],
    pub version: u32,
    pub header_bytes: u32,
    pub file_bytes: u64,
    pub input_hash: [u8; 32],
    pub origin: [f32; 3],
    pub cell_size: [f32; 3],
    pub chunk_cells: [u32; 3],
    pub grid_cells: [u32; 3],
    pub chunk_count: u32,
    pub channel_layout: u32,
    pub chunk_table_offset: u64,
    pub data_offset: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ProxyChunkRecord {
    pub data_offset: u64,
    pub data_bytes: u32,
    pub coord: [u32; 3],
}

#[derive(Clone, Debug)]
pub struct ProxyChunkWriteData {
    pub coord: [u32; 3],
    /// x-fastest, then y, then z; RGBA channels follow ProxyHeader.channel_layout.
    pub cells: Vec<[u8; 4]>,
}

#[derive(Clone, Debug)]
pub struct ProxyWriteData {
    pub input_hash: [u8; 32],
    pub origin: [f32; 3],
    pub cell_size: [f32; 3],
    pub chunk_cells: [u32; 3],
    pub grid_cells: [u32; 3],
    /// Must be unique and sorted by (z, y, x); empty chunks are omitted.
    pub chunks: Vec<ProxyChunkWriteData>,
}

pub fn encode_forest_proxy(data: &ProxyWriteData) -> Result<Vec<u8>, AssetError> {
    if !cfg!(target_endian = "little") {
        return Err(AssetError(
            "sidecar writer requires a little-endian host".into(),
        ));
    }
    validate_proxy_metadata(
        data.origin,
        data.cell_size,
        data.chunk_cells,
        data.grid_cells,
    )?;
    let chunk_count = u32::try_from(data.chunks.len())
        .map_err(|_| AssetError("proxy has too many chunks".into()))?;
    if chunk_count > MAX_PROXY_CHUNKS {
        return Err(AssetError("proxy chunk count exceeds safety limit".into()));
    }
    let expected_cells = volume_cell_count(data.chunk_cells)?;
    let expected_bytes = u32::try_from(
        expected_cells
            .checked_mul(4)
            .ok_or_else(|| AssetError("proxy chunk byte length overflow".into()))?,
    )
    .map_err(|_| AssetError("proxy chunk exceeds 32-bit byte count".into()))?;
    let chunk_table_offset = size_of::<ProxyHeader>();
    let table_bytes = data
        .chunks
        .len()
        .checked_mul(size_of::<ProxyChunkRecord>())
        .ok_or_else(|| AssetError("proxy table length overflow".into()))?;
    let mut cursor = align16(
        chunk_table_offset
            .checked_add(table_bytes)
            .ok_or_else(|| AssetError("proxy table end overflow".into()))?,
    );
    let mut records = Vec::with_capacity(data.chunks.len());
    let mut previous_coord = None;
    for chunk in &data.chunks {
        validate_chunk_coord(chunk.coord, data.grid_cells, data.chunk_cells)?;
        if previous_coord
            .is_some_and(|previous| chunk_sort_key(previous) >= chunk_sort_key(chunk.coord))
        {
            return Err(AssetError("proxy chunks are duplicated or unsorted".into()));
        }
        previous_coord = Some(chunk.coord);
        if chunk.cells.len() != expected_cells || chunk.cells.iter().all(|cell| cell[3] == 0) {
            return Err(AssetError(
                "proxy chunks must have the fixed cell count and nonzero occupancy".into(),
            ));
        }
        records.push(ProxyChunkRecord {
            data_offset: cursor as u64,
            data_bytes: expected_bytes,
            coord: chunk.coord,
        });
        cursor = align16(
            cursor
                .checked_add(expected_bytes as usize)
                .ok_or_else(|| AssetError("proxy file length overflow".into()))?,
        );
    }
    let file_bytes = cursor;
    let header = ProxyHeader {
        magic: PROXY_MAGIC,
        version: REPRESENTATION_VERSION,
        header_bytes: size_of::<ProxyHeader>() as u32,
        file_bytes: file_bytes as u64,
        input_hash: data.input_hash,
        origin: data.origin,
        cell_size: data.cell_size,
        chunk_cells: data.chunk_cells,
        grid_cells: data.grid_cells,
        chunk_count,
        channel_layout: PROXY_CHANNEL_CHARACTER_MOISTURE_DENSITY_OCCUPANCY,
        chunk_table_offset: chunk_table_offset as u64,
        data_offset: align16(chunk_table_offset + table_bytes) as u64,
    };
    let mut bytes = Vec::with_capacity(file_bytes);
    bytes.extend_from_slice(bytemuck::bytes_of(&header));
    bytes.extend_from_slice(bytemuck::cast_slice(&records));
    bytes.resize(header.data_offset as usize, 0);
    for (chunk, record) in data.chunks.iter().zip(&records) {
        bytes.resize(record.data_offset as usize, 0);
        bytes.extend_from_slice(bytemuck::cast_slice(&chunk.cells));
    }
    bytes.resize(file_bytes, 0);
    Ok(bytes)
}

#[derive(Clone, Copy)]
pub struct ProxyView<'a> {
    bytes: &'a [u8],
    header: &'a ProxyHeader,
    chunks: &'a [ProxyChunkRecord],
}

impl<'a> ProxyView<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Result<Self, AssetError> {
        if !cfg!(target_endian = "little") {
            return Err(AssetError(
                "zero-copy sidecar views require a little-endian host".into(),
            ));
        }
        if bytes.len() < size_of::<ProxyHeader>() {
            return Err(AssetError("proxy file is shorter than its header".into()));
        }
        if !(bytes.as_ptr() as usize).is_multiple_of(std::mem::align_of::<ProxyHeader>()) {
            return Err(AssetError(
                "proxy bytes are not aligned for the header".into(),
            ));
        }
        let header = bytemuck::try_from_bytes::<ProxyHeader>(&bytes[..size_of::<ProxyHeader>()])
            .map_err(|_| AssetError("proxy header could not be read".into()))?;
        if header.magic != PROXY_MAGIC || header.version != REPRESENTATION_VERSION {
            return Err(AssetError("invalid or unsupported proxy sidecar".into()));
        }
        if header.header_bytes as usize != size_of::<ProxyHeader>()
            || header.file_bytes != bytes.len() as u64
            || header.chunk_table_offset != size_of::<ProxyHeader>() as u64
            || header.channel_layout != PROXY_CHANNEL_CHARACTER_MOISTURE_DENSITY_OCCUPANCY
            || header.chunk_count > MAX_PROXY_CHUNKS
        {
            return Err(AssetError("invalid proxy header extent or channels".into()));
        }
        validate_proxy_metadata(
            header.origin,
            header.cell_size,
            header.chunk_cells,
            header.grid_cells,
        )?;
        let table_bytes = (header.chunk_count as usize)
            .checked_mul(size_of::<ProxyChunkRecord>())
            .ok_or_else(|| AssetError("proxy table length overflow".into()))?;
        let table_end = (header.chunk_table_offset as usize)
            .checked_add(table_bytes)
            .ok_or_else(|| AssetError("proxy table end overflow".into()))?;
        if header.data_offset as usize != align16(table_end)
            || header.data_offset > header.file_bytes
        {
            return Err(AssetError("invalid proxy data offset".into()));
        }
        let table = bytes
            .get(header.chunk_table_offset as usize..table_end)
            .ok_or_else(|| AssetError("proxy chunk table is out of bounds".into()))?;
        let chunks: &[ProxyChunkRecord] = bytemuck::try_cast_slice(table)
            .map_err(|_| AssetError("proxy chunk table alignment is invalid".into()))?;
        let expected_cells = volume_cell_count(header.chunk_cells)?;
        let expected_bytes = expected_cells
            .checked_mul(4)
            .ok_or_else(|| AssetError("proxy chunk byte length overflow".into()))?;
        let mut previous_end = header.data_offset;
        let mut previous_coord = None;
        for chunk in chunks {
            validate_chunk_coord(chunk.coord, header.grid_cells, header.chunk_cells)?;
            if previous_coord
                .is_some_and(|previous| chunk_sort_key(previous) >= chunk_sort_key(chunk.coord))
            {
                return Err(AssetError("proxy chunks are duplicated or unsorted".into()));
            }
            previous_coord = Some(chunk.coord);
            let end = chunk
                .data_offset
                .checked_add(u64::from(chunk.data_bytes))
                .ok_or_else(|| AssetError("proxy chunk range overflow".into()))?;
            if chunk.data_offset % 16 != 0
                || chunk.data_offset < previous_end
                || chunk.data_bytes as usize != expected_bytes
                || end > header.file_bytes
            {
                return Err(AssetError("invalid proxy chunk data range".into()));
            }
            previous_end = end;
        }
        Ok(Self {
            bytes,
            header,
            chunks,
        })
    }

    pub fn header(&self) -> &'a ProxyHeader {
        self.header
    }

    pub fn matches_input(&self, input_hash: &[u8; 32]) -> bool {
        &self.header.input_hash == input_hash
    }

    pub fn chunks(&self) -> &'a [ProxyChunkRecord] {
        self.chunks
    }

    pub fn chunk_cells(&self, chunk: &ProxyChunkRecord) -> Result<&'a [[u8; 4]], AssetError> {
        if !self
            .chunks
            .iter()
            .any(|candidate| std::ptr::eq(candidate, chunk))
        {
            return Err(AssetError(
                "proxy chunk does not belong to this view".into(),
            ));
        }
        let start = usize::try_from(chunk.data_offset)
            .map_err(|_| AssetError("proxy chunk offset exceeds address space".into()))?;
        let end = start
            .checked_add(chunk.data_bytes as usize)
            .ok_or_else(|| AssetError("proxy chunk range overflow".into()))?;
        let bytes = self
            .bytes
            .get(start..end)
            .ok_or_else(|| AssetError("proxy chunk is out of bounds".into()))?;
        bytemuck::try_cast_slice(bytes)
            .map_err(|_| AssetError("proxy chunk cell alignment is invalid".into()))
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

pub struct MappedForestProxy {
    _file: File,
    map: Mmap,
}

impl MappedForestProxy {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, AssetError> {
        let file = File::open(path).map_err(|error| AssetError(error.to_string()))?;
        // SAFETY: the mapping is read-only and the owning file remains open.
        let map = unsafe { MmapOptions::new().map(&file) }
            .map_err(|error| AssetError(error.to_string()))?;
        Ok(Self { _file: file, map })
    }

    pub fn view(&self) -> Result<ProxyView<'_>, AssetError> {
        ProxyView::from_bytes(&self.map)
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

fn validate_proxy_metadata(
    origin: [f32; 3],
    cell_size: [f32; 3],
    chunk_cells: [u32; 3],
    grid_cells: [u32; 3],
) -> Result<(), AssetError> {
    for axis in 0..3 {
        if !origin[axis].is_finite()
            || !cell_size[axis].is_finite()
            || cell_size[axis] <= 0.0
            || chunk_cells[axis] == 0
            || chunk_cells[axis] > 64
            || grid_cells[axis] == 0
            || grid_cells[axis] > MAX_PROXY_AXIS
        {
            return Err(AssetError("invalid proxy grid metadata".into()));
        }
    }
    Ok(())
}

fn validate_chunk_coord(
    coord: [u32; 3],
    grid_cells: [u32; 3],
    chunk_cells: [u32; 3],
) -> Result<(), AssetError> {
    for axis in 0..3 {
        if coord[axis] >= grid_cells[axis].div_ceil(chunk_cells[axis]) {
            return Err(AssetError("proxy chunk coordinate is out of bounds".into()));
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

fn chunk_sort_key(coord: [u32; 3]) -> (u32, u32, u32) {
    (coord[2], coord[1], coord[0])
}

const fn align16(value: usize) -> usize {
    (value + 15) & !15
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

    #[test]
    fn landscape_proxy_round_trips_sparse_sorted_chunks() {
        assert_eq!(size_of::<ProxyHeader>(), 128);
        assert_eq!(size_of::<ProxyChunkRecord>(), 24);
        let cells = vec![[120, 90, 240, 200]; 2 * 2 * 2];
        let encoded = encode_forest_proxy(&ProxyWriteData {
            input_hash: [9; 32],
            origin: [0.0; 3],
            cell_size: [16.0; 3],
            chunk_cells: [2; 3],
            grid_cells: [4, 4, 4],
            chunks: vec![
                ProxyChunkWriteData {
                    coord: [1, 0, 0],
                    cells: cells.clone(),
                },
                ProxyChunkWriteData {
                    coord: [0, 0, 1],
                    cells: cells.clone(),
                },
            ],
        })
        .unwrap();
        let view = ProxyView::from_bytes(&encoded).unwrap();
        assert!(view.matches_input(&[9; 32]));
        assert_eq!(view.chunks().len(), 2);
        assert_eq!(view.chunks()[0].coord, [1, 0, 0]);
        assert_eq!(view.chunk_cells(&view.chunks()[1]).unwrap(), cells);
    }

    #[test]
    fn landscape_proxy_rejects_duplicate_or_unsorted_chunks() {
        let chunk = ProxyChunkWriteData {
            coord: [0, 0, 0],
            cells: vec![[0, 0, 0, 1]],
        };
        let result = encode_forest_proxy(&ProxyWriteData {
            input_hash: [0; 32],
            origin: [0.0; 3],
            cell_size: [1.0; 3],
            chunk_cells: [1; 3],
            grid_cells: [2; 3],
            chunks: vec![chunk.clone(), chunk],
        });
        assert!(result.is_err());
    }
}
