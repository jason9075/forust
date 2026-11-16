//! 所有 pass 共用的 GPU 資料佈局。與 `shaders/common.wgsl` 逐欄位對齊；
//! 改一邊就改另一邊（`tests::layouts_match_wgsl` 會檢查大小與 offset）。

use bytemuck::{Pod, Zeroable};

pub const SHADOW_CASCADES: usize = 4;

/// 每幀相機與環境參數。`@group(0) @binding(0)`。
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct FrameUniforms {
    pub view: [[f32; 4]; 4],
    pub proj: [[f32; 4]; 4],
    pub view_proj: [[f32; 4]; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    /// xyz = 相機世界座標（公尺），w = 近平面（公尺）。
    pub camera_pos: [f32; 4],
    /// xyz = 指向太陽的單位向量，w = 大氣頂端太陽照度（lux）。
    pub sun_dir: [f32; 4],
    /// (寬, 高, 1/寬, 1/高)。
    pub resolution: [f32; 4],
    /// x = pre-exposure 乘數（所有寫進 HDR 的輻射亮度先乘它），y = EV100，z = 時間（秒），w = 幀號。
    pub exposure: [f32; 4],
    /// 高度霧：x = 基準高度的消光係數（1/m），y = 高度衰減（1/m），z = 基準高度（m），w = 最大不透明度。
    pub fog: [f32; 4],
    /// x = 地形邊長（m），y = 地形 z=0 的海拔（km，給大氣用），z = 每 texel 公尺數，w = 地形 texel 數。
    pub world: [f32; 4],
    /// xyz = 相機前方單位向量，w = 垂直 fov（弧度）。
    pub camera_forward: [f32; 4],
    /// 本幀不含 jitter 的 view-proj（motion vector 用）。
    pub unjittered_view_proj: [[f32; 4]; 4],
    /// 上一幀不含 jitter 的 view-proj。
    pub prev_view_proj: [[f32; 4]; 4],
    /// enabled, cloud base height (m), inverse density field scale, reserved.
    pub canopy: [f32; 4],
    /// x = 開關，y = 雲底高度（m），z = 雲層厚度（m），w = 消光係數（1/m）。
    pub clouds: [f32; 4],
    /// xy = UV jitter, z = previous wind time, w = TAA enabled.
    pub taa: [f32; 4],
    /// 林間小徑：xy = 距離圖原點，zw = 範圍（公尺）（見 `trail.rs`）。
    pub trail: [f32; 4],
    /// x = 地形 z=0 的海拔（公尺，植物帶用；與大氣的 `world.y` 無關），y = 濕度，z = 除錯檢視。
    pub zone: [f32; 4],
    /// xy = 雲場的風位移（m），z = 侵蝕強度，w = 雲影強度。
    pub cloud_shape: [f32; 4],
    /// 谷霧：x = 消光（1/m），y = 霧頂 z（m），z = 過渡厚度（m），w = 起伏振幅（m）。
    pub valley: [f32; 4],
    /// xy = 流動位移（m），z = 1/起伏尺度，w = 自陰影強度。
    pub valley2: [f32; 4],
    /// 山嵐：x = 消光（1/m），y = 離地厚度（m），z = 迎風偏好，w = 破碎程度。
    pub mist: [f32; 4],
    /// xy = 風向，z = 1/霧團尺度，w = 累積飄移（m）。
    pub mist2: [f32; 4],
    /// 地形高度範圍（m）、體積積分最遠距離（m）、樣本數。
    pub volume: [f32; 4],
    /// Cloud-base relief, boundary thickness (m), reserved.
    pub cloud_profile: [f32; 4],
}

/// Cascaded shadow map 參數。`@group(0) @binding(1)`。
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ShadowUniforms {
    /// 世界 → 光源 clip（深度 0 = 靠近太陽，一般 Z，非 reverse）。
    pub view_proj: [[[f32; 4]; 4]; SHADOW_CASCADES],
    /// 各 cascade 的遠端 view depth（公尺，沿相機前方）。
    pub splits: [f32; 4],
    /// 各 cascade 一個 shadow texel 的世界尺寸（公尺）。
    pub texel_world: [f32; 4],
    /// x = map 邊長，y = 1/邊長，z = normal offset（texel），w = cascade 數。
    pub params: [f32; 4],
}

/// Shadow pass 用：目前畫的是哪個 cascade。`@group(0) @binding(7)`（shadow pass 專用 group）。
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct CascadeIndex {
    pub index: u32,
    pub _pad: [u32; 3],
}

/// GPU 每幀由天空算出的環境光（只在 GPU 端寫入）。`@group(0) @binding(4)`。
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SkyLighting {
    /// L2 SH 的輻照度係數（lux），已乘上餘弦卷積 A_l；著色時乘上基底函數即為 E(n)。
    pub sh: [[f32; 4]; 9],
    /// rgb = 穿過大氣後的地面太陽照度（lux）。
    pub sun_illuminance: [f32; 4],
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::shaders::wgsl_struct_layout as layout_of;

    #[test]
    fn layouts_match_wgsl() {
        let src = crate::shaders::COMMON_TYPES;
        let (size, members) = layout_of(src, "FrameUniforms");
        assert_eq!(size as usize, std::mem::size_of::<FrameUniforms>());
        let expect = [
            ("view", std::mem::offset_of!(FrameUniforms, view)),
            ("proj", std::mem::offset_of!(FrameUniforms, proj)),
            ("view_proj", std::mem::offset_of!(FrameUniforms, view_proj)),
            (
                "inv_view_proj",
                std::mem::offset_of!(FrameUniforms, inv_view_proj),
            ),
            (
                "camera_pos",
                std::mem::offset_of!(FrameUniforms, camera_pos),
            ),
            ("sun_dir", std::mem::offset_of!(FrameUniforms, sun_dir)),
            (
                "resolution",
                std::mem::offset_of!(FrameUniforms, resolution),
            ),
            ("exposure", std::mem::offset_of!(FrameUniforms, exposure)),
            ("fog", std::mem::offset_of!(FrameUniforms, fog)),
            ("world", std::mem::offset_of!(FrameUniforms, world)),
            (
                "camera_forward",
                std::mem::offset_of!(FrameUniforms, camera_forward),
            ),
            (
                "unjittered_view_proj",
                std::mem::offset_of!(FrameUniforms, unjittered_view_proj),
            ),
            (
                "prev_view_proj",
                std::mem::offset_of!(FrameUniforms, prev_view_proj),
            ),
            ("canopy", std::mem::offset_of!(FrameUniforms, canopy)),
            ("clouds", std::mem::offset_of!(FrameUniforms, clouds)),
            ("taa", std::mem::offset_of!(FrameUniforms, taa)),
            ("trail", std::mem::offset_of!(FrameUniforms, trail)),
            ("zone", std::mem::offset_of!(FrameUniforms, zone)),
            (
                "cloud_shape",
                std::mem::offset_of!(FrameUniforms, cloud_shape),
            ),
            ("valley", std::mem::offset_of!(FrameUniforms, valley)),
            ("valley2", std::mem::offset_of!(FrameUniforms, valley2)),
            ("mist", std::mem::offset_of!(FrameUniforms, mist)),
            ("mist2", std::mem::offset_of!(FrameUniforms, mist2)),
            ("volume", std::mem::offset_of!(FrameUniforms, volume)),
            (
                "cloud_profile",
                std::mem::offset_of!(FrameUniforms, cloud_profile),
            ),
        ];
        assert_eq!(members.len(), expect.len());
        for ((wn, wo), (rn, ro)) in members.iter().zip(expect) {
            assert_eq!(wn, rn);
            assert_eq!(*wo as usize, ro, "欄位 {rn} offset 不一致");
        }

        let (size, members) = layout_of(src, "ShadowUniforms");
        assert_eq!(size as usize, std::mem::size_of::<ShadowUniforms>());
        let expect = [
            ("view_proj", std::mem::offset_of!(ShadowUniforms, view_proj)),
            ("splits", std::mem::offset_of!(ShadowUniforms, splits)),
            (
                "texel_world",
                std::mem::offset_of!(ShadowUniforms, texel_world),
            ),
            ("params", std::mem::offset_of!(ShadowUniforms, params)),
        ];
        for ((wn, wo), (rn, ro)) in members.iter().zip(expect) {
            assert_eq!(wn, rn);
            assert_eq!(*wo as usize, ro, "欄位 {rn} offset 不一致");
        }

        let (size, _) = layout_of(src, "SkyLighting");
        assert_eq!(size as usize, std::mem::size_of::<SkyLighting>());
        let (size, _) = layout_of(src, "CascadeIndex");
        assert_eq!(size as usize, std::mem::size_of::<CascadeIndex>());
    }
}
