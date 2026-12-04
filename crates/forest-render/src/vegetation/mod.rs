//! 植被：資產庫、GPU 散佈、剔除 / LOD / indirect draw、Hi-Z、葉片著色。資料流見 `README.md`。

pub mod census;
pub mod feature;
pub mod gpu_types;
pub mod library;
pub mod species;
pub mod tiles;

pub use feature::{VegStats, VegetationFeature, VegetationSettings};

mod voxels;

mod voxel_pass;

mod msaa;

#[cfg(test)]
mod mask_tests;
#[cfg(test)]
mod temporal_tests;
