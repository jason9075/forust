//! Four-layer forest-floor BC texture arrays. No USD dependency at runtime.
use crate::AssetError;
use bytemuck::{Pod, Zeroable};
use memmap2::{Mmap, MmapOptions};
use std::{fs::File, path::Path};

pub const GROUND_MAGIC: [u8; 8] = *b"FGROUND1";
pub const GROUND_LAYERS: u32 = 4;
pub const GROUND_CHANNELS: u32 = 3;
pub const GROUND_BASE_COLOR: u32 = 0;
pub const GROUND_NORMAL: u32 = 1;
pub const GROUND_ARHM: u32 = 2;
pub const GROUND_LAYER_NAMES: [&str; 4] = ["leaves", "mud", "moss", "path"];

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct GroundHeader {
    pub magic: [u8; 8],
    pub version: u32,
    pub resolution: u32,
    pub mip_count: u32,
    pub layer_count: u32,
    pub tile_size_m: f32,
    pub height_scale_m: f32,
    pub file_bytes: u64,
    pub input_hash: [u8; 32],
    pub reserved: [u32; 2],
}

pub struct GroundMip<'a> {
    pub width: u32,
    pub height: u32,
    pub bytes: &'a [u8],
}

#[derive(Clone, Copy)]
pub struct GroundView<'a> {
    bytes: &'a [u8],
    header: GroundHeader,
}
impl<'a> GroundView<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, AssetError> {
        let fail = || AssetError("invalid ground header or BC mip payload".into());
        let raw = bytes.get(..80).ok_or_else(fail)?;
        let header: GroundHeader = bytemuck::pod_read_unaligned(raw);
        if !cfg!(target_endian = "little")
            || header.magic != GROUND_MAGIC
            || header.version != 1
            || !header.resolution.is_power_of_two()
            || header.resolution > 4096
            || header.mip_count != header.resolution.ilog2() + 1
            || header.layer_count != GROUND_LAYERS
            || header.file_bytes != bytes.len() as u64
            || !header.tile_size_m.is_finite()
            || header.tile_size_m <= 0.0
            || !header.height_scale_m.is_finite()
            || header.height_scale_m <= 0.0
            || header.reserved != [0; 2]
        {
            return Err(fail());
        }
        let view = Self { bytes, header };
        let expected = 80 + GROUND_LAYERS as usize * GROUND_CHANNELS as usize * view.chain_bytes();
        if bytes.len() != expected {
            return Err(fail());
        }
        Ok(view)
    }
    pub fn header(&self) -> &GroundHeader {
        &self.header
    }
    fn level_bytes(&self, level: u32) -> usize {
        let side = (self.header.resolution >> level).max(1) as usize;
        side.div_ceil(4).pow(2) * 16
    }
    fn chain_bytes(&self) -> usize {
        (0..self.header.mip_count)
            .map(|l| self.level_bytes(l))
            .sum()
    }
    /// Channel 0: BC7 sRGB; 1: BC5 linear; 2: BC7 linear ARHM.
    pub fn mip(&self, layer: u32, channel: u32, level: u32) -> Result<GroundMip<'a>, AssetError> {
        if layer >= GROUND_LAYERS || channel >= GROUND_CHANNELS || level >= self.header.mip_count {
            return Err(AssetError("ground mip index out of range".into()));
        }
        let offset = 80
            + (layer * GROUND_CHANNELS + channel) as usize * self.chain_bytes()
            + (0..level).map(|l| self.level_bytes(l)).sum::<usize>();
        let side = (self.header.resolution >> level).max(1);
        Ok(GroundMip {
            width: side,
            height: side,
            bytes: &self.bytes[offset..offset + self.level_bytes(level)],
        })
    }
}

pub struct MappedGround {
    map: Mmap,
}
impl MappedGround {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, AssetError> {
        let file = File::open(path).map_err(|e| AssetError(e.to_string()))?;
        // SAFETY: read-only mapping; callers must not mutate the file while mapped.
        let map =
            unsafe { MmapOptions::new().map(&file) }.map_err(|e| AssetError(e.to_string()))?;
        GroundView::parse(&map)?;
        Ok(Self { map })
    }
    pub fn view(&self) -> Result<GroundView<'_>, AssetError> {
        GroundView::parse(&self.map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Vec<u8> {
        let h = GroundHeader {
            magic: GROUND_MAGIC,
            version: 1,
            resolution: 4,
            mip_count: 3,
            layer_count: 4,
            tile_size_m: 2.0,
            height_scale_m: 0.04,
            file_bytes: 80 + 12 * 48,
            input_hash: [0; 32],
            reserved: [0; 2],
        };
        let mut bytes = bytemuck::bytes_of(&h).to_vec();
        for n in 0..36 {
            bytes.extend_from_slice(&[n; 16]);
        }
        bytes
    }
    #[test]
    fn layout_and_all_subresources() {
        assert_eq!(std::mem::size_of::<GroundHeader>(), 80);
        let bytes = fixture();
        let v = GroundView::parse(&bytes).unwrap();
        for l in 0..4 {
            for c in 0..3 {
                for m in 0..3 {
                    let mip = v.mip(l, c, m).unwrap();
                    assert_eq!(mip.width, 4 >> m);
                    assert_eq!(mip.bytes, &[(l * 9 + c * 3 + m) as u8; 16]);
                }
            }
        }
        assert!(v.mip(4, 0, 0).is_err());
        assert!(v.mip(0, 3, 0).is_err());
        assert!(v.mip(0, 0, 3).is_err());
    }
    #[test]
    fn reject_truncation_and_hostile_headers() {
        let bytes = fixture();
        for end in 0..bytes.len() {
            assert!(GroundView::parse(&bytes[..end]).is_err());
        }
        for offset in [0, 8, 12, 16, 20, 24, 28, 32, 72] {
            let mut corrupt = bytes.clone();
            corrupt[offset..offset + 4].fill(255);
            assert!(GroundView::parse(&corrupt).is_err(), "offset {offset}");
        }
    }
}
