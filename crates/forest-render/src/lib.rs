//! 森林渲染器（wgpu + WGSL）。座標 Z-up、公尺；主相機 reverse-Z 無限遠投影。
//!
//! 怎麼加新的 pass 見 `README.md`。

pub mod air;
pub mod atmosphere;
pub mod camera;
mod clouds;
pub mod exposure;
mod floor_gen;
mod forest_floor;
mod representations;
// Temporary name used only by the vegetation wiring owned by T31.
use representations as forest_proxy;
pub mod frame;
mod gi;
pub mod gpu;
pub mod presets;
pub mod renderer;
pub mod shaders;
pub mod shadow;
mod taa;
pub mod terrain;
mod textures;
pub mod timing;
pub mod tonemap;
pub mod trail;
pub mod tuning;
pub mod uniforms;
pub mod vegetation;
pub mod zones;

pub use air::AirSettings;
pub use camera::Camera;
pub use frame::{FrameCtx, RenderFeature, Shared, Targets, ViewState};
pub use gpu::Gpu;
pub use presets::CameraPreset;
pub use renderer::{RenderSettings, Renderer};
pub use timing::FrameTimings;
pub use tuning::{RenderTuning, Weather};

mod water;
