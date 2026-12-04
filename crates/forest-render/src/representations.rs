//! Shared geometry/voxel transition distances; M6 uses the terrain crown shell.
pub const GEOMETRY_FADE_START: f32 = 110.0;
pub const GEOMETRY_FADE_END: f32 = 180.0;
/// T53: understorey plants with a volume keep their instance down to this
/// fraction of the mesh fade thresholds (projected pixels). The mesh hands
/// over to the volume where it used to fade out.
pub const UNDERSTORY_VOXEL_PX_SCALE: f32 = 0.5;
/// T53: farthest understorey volume (metres), staggered per plant.
pub const UNDERSTORY_VOXEL_MAX: f32 = 300.0;
