//! Shared geometry/voxel transition distances; M6 uses the terrain crown shell.
pub(crate) const GEOMETRY_FADE_START: f32 = 110.0;
pub(crate) const GEOMETRY_FADE_END: f32 = 180.0;
// Temporary compatibility for the vegetation wiring; Shared::proxy_enabled is
// always false and no standalone proxy resources or draw paths remain.
pub(crate) const PROXY_FADE_START: f32 = 1800.0;
pub(crate) const PROXY_FADE_END: f32 = 2600.0;
