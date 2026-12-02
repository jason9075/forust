//! 所有可即時調整的畫面參數集中在 [`RenderTuning`]：renderer 每幀讀它，
//! 視窗的調參面板只是它的編輯器，headless 用 `--tuning file.toml` 載入同一份。
//!
//! 檔案格式是 TOML，每個欄位都有預設值（缺的欄位取預設），所以舊檔在新增參數後仍可載入。

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::air::AirSettings;
use crate::shadow::ShadowSettings;

/// 太陽。方位角 0 = +X（東），90 = +Y（北）。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SunTuning {
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    /// 大氣頂端太陽照度（lux）。
    pub illuminance: f32,
    /// 色溫（K）。5778 = 不染色。
    pub temperature_k: f32,
    /// 開啟時方位與仰角由 `time_h` / `day_of_year` 算出（北緯 23.5°）。
    pub use_time: bool,
    /// 當地太陽時（小時）。
    pub time_h: f32,
    pub day_of_year: f32,
}

impl Default for SunTuning {
    fn default() -> Self {
        Self {
            azimuth_deg: 290.0,
            elevation_deg: 50.0,
            illuminance: 120_000.0,
            temperature_k: 5778.0,
            use_time: false,
            time_h: 14.0,
            day_of_year: 150.0,
        }
    }
}

impl SunTuning {
    /// 實際使用的（方位角, 仰角），度。
    pub fn angles(&self) -> (f32, f32) {
        if !self.use_time {
            return (self.azimuth_deg, self.elevation_deg);
        }
        let lat = 23.5f32.to_radians();
        let dec = (23.44f32.to_radians())
            * (std::f32::consts::TAU * (284.0 + self.day_of_year) / 365.0).sin();
        let h = ((self.time_h - 12.0) * 15.0).to_radians();
        let sin_el = lat.sin() * dec.sin() + lat.cos() * dec.cos() * h.cos();
        let el = sin_el.clamp(-1.0, 1.0).asin();
        // 東 = +X、北 = +Y 的太陽方向。
        let east = -dec.cos() * h.sin();
        let north = lat.cos() * dec.sin() - lat.sin() * dec.cos() * h.cos();
        (
            north.atan2(east).to_degrees().rem_euclid(360.0),
            el.to_degrees(),
        )
    }

    pub fn dir(&self) -> Vec3 {
        let (az, el) = self.angles();
        let (sa, ca) = az.to_radians().sin_cos();
        let (se, ce) = el.to_radians().sin_cos();
        Vec3::new(ce * ca, ce * sa, se)
    }

    /// 色溫的線性 RGB 染色，5778 K 為 (1,1,1)，亮度（G）維持 1。
    pub fn tint(&self) -> [f32; 3] {
        fn rgb(k: f32) -> [f32; 3] {
            // Tanner Helland 的黑體近似（sRGB 編碼值），再解成線性。
            let t = k.clamp(1500.0, 20000.0) / 100.0;
            let r = if t <= 66.0 {
                255.0
            } else {
                329.698_73 * (t - 60.0).powf(-0.133_204_76)
            };
            let g = if t <= 66.0 {
                99.470_8 * t.ln() - 161.119_57
            } else {
                288.122_17 * (t - 60.0).powf(-0.075_514_85)
            };
            let b = if t >= 66.0 {
                255.0
            } else if t <= 19.0 {
                0.0
            } else {
                138.517_73 * (t - 10.0).ln() - 305.044_8
            };
            [r, g, b].map(|c| (c.clamp(0.0, 255.0) / 255.0).powf(2.2))
        }
        let (c, n) = (rgb(self.temperature_k), rgb(5778.0));
        let v = [c[0] / n[0], c[1] / n[1], c[2] / n[2]];
        let g = v[1].max(1e-3);
        [v[0] / g, 1.0, v[2] / g]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExposureTuning {
    /// 曝光值（ISO 100）。自動曝光開啟時只當初始值。
    pub ev100: f32,
    pub auto: bool,
    /// 自動曝光補償（EV，正值＝更亮）。
    pub compensation: f32,
    /// tonemap 後的對比（1 = 不變，以中灰為軸）。
    pub contrast: f32,
    /// tonemap 後的飽和度（1 = 不變）。
    pub saturation: f32,
}

impl Default for ExposureTuning {
    fn default() -> Self {
        Self {
            ev100: 13.8,
            auto: true,
            // Retain sunlit crown brightness after inter-crown shadow visibility
            // lowers the logarithmic exposure meter (T24 paired-scene check).
            compensation: 0.51,
            contrast: 1.0,
            saturation: 1.0,
        }
    }
}

/// 積雲層。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CloudTuning {
    pub enabled: bool,
    /// 有雲的面積比例 0..1（改動時重建雲場貼圖）。
    pub coverage: f32,
    /// 雲底高度（公尺，相對地形 z = 0）。
    pub base_m: f32,
    /// Spatial cloud-base relief and soft boundary thickness (metres).
    pub base_variation_m: f32,
    pub base_softness_m: f32,
    /// 最高雲頂相對雲底（公尺）。
    pub depth_m: f32,
    /// 消光係數（1/km）。
    pub density_per_km: f32,
    /// 邊緣侵蝕強度（1 = 預設的花椰菜細節，0 = 平滑團塊）。
    pub erosion: f32,
    /// 風吹去的方向（度，0 = +X）。
    pub wind_dir_deg: f32,
    /// 風速（m/s）。
    pub wind_speed: f32,
    /// 雲影強度 0..1（厚雲下的日光被擋掉的比例）。
    pub shadow_strength: f32,
}

impl Default for CloudTuning {
    fn default() -> Self {
        Self {
            enabled: true,
            coverage: crate::clouds::COVERAGE,
            base_m: 2900.0,
            base_variation_m: 600.0,
            base_softness_m: 350.0,
            depth_m: 1050.0,
            density_per_km: 4.5,
            erosion: 1.0,
            wind_dir_deg: 20.556,
            wind_speed: 8.544,
            shadow_strength: 0.78,
        }
    }
}

impl CloudTuning {
    /// 風速向量（m/s）。
    pub fn wind(&self) -> [f32; 2] {
        dir_speed(self.wind_dir_deg, self.wind_speed)
    }
}

fn dir_speed(deg: f32, speed: f32) -> [f32; 2] {
    let (s, c) = deg.to_radians().sin_cos();
    [c * speed, s * speed]
}

/// 大範圍的藍霾（指數高度霧，解析積分）。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HazeTuning {
    /// 基準高度的消光係數（1/km）。0 = 關閉。
    pub density_per_km: f32,
    /// 高度尺度（公尺）：每上升這麼多，濃度降為 1/e。
    pub scale_height_m: f32,
    /// 基準高度（公尺）。`None` = 地形最低點。
    pub base_height_m: Option<f32>,
    pub max_opacity: f32,
}

impl Default for HazeTuning {
    fn default() -> Self {
        Self {
            // Dense valley air has a short vertical column: long mountain
            // sightlines turn blue while overhead clouds retain contrast.
            // sky.wgsl integrates beyond the clear local crown zone.
            density_per_km: 0.65,
            scale_height_m: 800.0,
            base_height_m: None,
            max_opacity: 0.93,
        }
    }
}

/// 谷霧／雲海：填在低處的體積霧層，上表面起伏、緩慢流動。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ValleyFogTuning {
    pub enabled: bool,
    /// 霧層內部的消光係數（1/km）。
    pub density_per_km: f32,
    /// 霧頂高度（公尺，相對地形最低點）。
    pub top_m: f32,
    /// 霧頂由濃到淡的過渡厚度（公尺）。
    pub soft_m: f32,
    /// 霧頂起伏的振幅（公尺）。
    pub billow_m: f32,
    /// 起伏的水平尺度（公尺）。
    pub billow_scale_m: f32,
    /// 流動方向（度）與速度（m/s）。
    pub flow_dir_deg: f32,
    pub flow_speed: f32,
    /// 自陰影強度 0..1（霧層深處與背光面變暗的程度）。
    pub self_shadow: f32,
}

impl Default for ValleyFogTuning {
    fn default() -> Self {
        Self {
            enabled: true,
            density_per_km: 0.0,
            top_m: 260.0,
            soft_m: 90.0,
            billow_m: 70.0,
            billow_scale_m: 2600.0,
            flow_dir_deg: 35.0,
            flow_speed: 2.0,
            self_shadow: 0.7,
        }
    }
}

/// 山嵐：貼著迎風坡與稜線上升的薄霧。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MistTuning {
    pub enabled: bool,
    /// 霧林帶內貼地處的消光係數（1/km）。
    pub density_per_km: f32,
    /// 離地厚度尺度（公尺）。
    pub height_m: f32,
    /// 迎風坡偏好 0..1（0 = 各坡向相同）。
    pub windward: f32,
    /// 破碎程度 0..1（0 = 均勻一層，1 = 一縷一縷）。
    pub patchiness: f32,
    /// 霧團的水平尺度（公尺）。
    pub scale_m: f32,
    /// 風向（度，吹去的方向）與飄移速度（m/s）。
    pub wind_dir_deg: f32,
    pub drift_speed: f32,
    /// 霧林帶（等效海拔 1500–2500 m）以外的濃度比例。
    pub outside_belt: f32,
}

impl Default for MistTuning {
    fn default() -> Self {
        Self {
            enabled: true,
            density_per_km: 0.0,
            height_m: 70.0,
            windward: 0.6,
            patchiness: 0.7,
            scale_m: 900.0,
            wind_dir_deg: 35.0,
            drift_speed: 3.0,
            outside_belt: 0.3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AtmosphereTuning {
    /// Rayleigh 散射倍率（1 = 地球；越大天越藍、遠山越藍）。
    pub rayleigh: f32,
    /// Mie（氣膠霾）倍率（1 = 預設的濕潤山谷，能見度約 50 km）。
    pub mie: f32,
}

impl Default for AtmosphereTuning {
    fn default() -> Self {
        Self {
            rayleigh: 1.0,
            mie: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VegetationTuning {
    /// 各層保留比例（喬木、林下、地被）；GPU 固定 rank 稀疏，不重新散佈。
    pub density: [f32; 3],
    /// LOD 選擇的螢幕誤差預算（像素；越大越粗、越快）。
    pub lod_px: f32,
    /// 陰影 pass 的誤差預算倍數。
    pub shadow_lod_scale: f32,
    /// 林下層淡出 / 完整出現的螢幕高度（像素）。
    pub understory_px: [f32; 2],
    /// 地被層淡出 / 完整出現的螢幕高度（像素）。
    pub ground_px: [f32; 2],
    /// 林下層投影的最遠距離（公尺）。
    pub understory_shadow_m: f32,
    /// 樹最遠繪製距離（公尺）。
    pub tree_max_m: f32,
    /// 風向（度）與強度。
    pub wind_dir_deg: f32,
    pub wind_strength: f32,
    /// 植被 pass 4× MSAA + alpha-to-coverage（葉緣與次像素葉片的移動閃爍）。
    pub msaa: bool,
}

impl Default for VegetationTuning {
    fn default() -> Self {
        Self {
            density: [1.0; 3],
            lod_px: 96.0,
            shadow_lod_scale: 8.0,
            understory_px: [32.0, 84.0],
            // Tiny distant ground plants are mostly hidden by the retained understory.
            // Cull those submissions before spending full leaf overdraw on them.
            ground_px: [34.0, 92.0],
            understory_shadow_m: 13.0,
            tree_max_m: 2600.0,
            wind_dir_deg: 36.87,
            wind_strength: 1.0,
            msaa: false,
        }
    }
}

impl VegetationTuning {
    /// (風向 x, 風向 y, 強度)。
    pub fn wind(&self) -> [f32; 3] {
        let d = dir_speed(self.wind_dir_deg, 1.0);
        [d[0], d[1], self.wind_strength]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GiTuning {
    pub enabled: bool,
    /// 螢幕空間追蹤半徑（公尺）。
    pub radius_m: f32,
    /// 近場接觸陰影基準長度（公尺）；隨視距擴展到冠間尺度，0停用。
    pub contact_m: f32,
}

impl Default for GiTuning {
    fn default() -> Self {
        Self {
            enabled: true,
            radius_m: 3.0,
            contact_m: 0.6,
        }
    }
}

/// 天氣造成的表面狀態。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherTuning {
    /// 濕度 0..1：地表與葉面變暗、變亮澤。
    pub wetness: f32,
}

impl Default for WeatherTuning {
    fn default() -> Self {
        Self { wetness: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DebugView {
    #[default]
    Off,
    /// 陰影 cascade 上色。
    Cascade,
    /// 等效海拔（植物帶）色階。
    Elevation,
    /// 濕度遮罩。
    Moisture,
    /// 只看霧與雲的不透明度。
    Fog,
    Lod,
    Overdraw,
}

impl DebugView {
    pub const ALL: [Self; 7] = [
        Self::Off,
        Self::Cascade,
        Self::Elevation,
        Self::Moisture,
        Self::Fog,
        Self::Lod,
        Self::Overdraw,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "關閉",
            Self::Cascade => "陰影 cascade",
            Self::Elevation => "等效海拔",
            Self::Moisture => "濕度",
            Self::Fog => "霧／雲不透明度",
            Self::Lod => "LOD 顏色（綠近、黃中、紅粗、紫voxel）",
            Self::Overdraw => "植被 overdraw（剔除後、alpha test前片元數）",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WaterTuning {
    pub enabled: bool,
    /// Diagnostic only: paint the resolved water coverage magenta.
    pub coverage_debug: bool,
    pub absorption: f32,
    pub reflection: f32,
    pub foam: f32,
    pub shore_m: f32,
    pub wave_strength: f32,
    pub flow_speed: f32,
    pub ssr: bool,
}
impl Default for WaterTuning {
    fn default() -> Self {
        Self {
            enabled: true,
            coverage_debug: false,
            absorption: 1.0,
            reflection: 1.0,
            foam: 1.0,
            shore_m: 0.35,
            wave_strength: 1.0,
            flow_speed: 1.0,
            ssr: true,
        }
    }
}

/// 半解析度體積霧的取樣品質；不配置 froxel 或逐棵資料。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VolumeTuning {
    pub reach_m: f32,
    pub steps: u32,
}

impl Default for VolumeTuning {
    fn default() -> Self {
        Self {
            reach_m: 16000.0,
            steps: 64,
        }
    }
}

/// Metres for band amplitudes and wavelength. Bank buffer is a fraction of
/// the existing near-water mask fringe.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MicroReliefTuning {
    pub gain: f32,
    pub litter_m: f32,
    pub moss_m: f32,
    pub trail_m: f32,
    pub shoulder_m: f32,
    pub wavelength_m: f32,
    pub persistence: f32,
    pub bank_buffer: f32,
}

impl Default for MicroReliefTuning {
    fn default() -> Self {
        Self {
            gain: 1.0,
            litter_m: 0.38,
            moss_m: 0.21,
            trail_m: 0.022,
            shoulder_m: 0.20,
            wavelength_m: 3.0,
            persistence: 0.34,
            bank_buffer: 0.15,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RenderTuning {
    pub sun: SunTuning,
    pub exposure: ExposureTuning,
    pub clouds: CloudTuning,
    pub haze: HazeTuning,
    pub valley_fog: ValleyFogTuning,
    pub mist: MistTuning,
    pub volume: VolumeTuning,
    pub water: WaterTuning,
    pub micro_relief: MicroReliefTuning,
    /// 林下薄霧與光束。
    pub air: AirSettings,
    pub atmosphere: AtmosphereTuning,
    pub vegetation: VegetationTuning,
    pub shadow: ShadowSettings,
    pub gi: GiTuning,
    pub weather: WeatherTuning,
    pub taa: bool,
    /// 地形 z = 0 的海拔（公尺，植物帶）。啟動時生效：改動後存檔，重新啟動。
    pub base_elevation_m: f32,
    pub debug_view: DebugView,
}

impl Default for RenderTuning {
    fn default() -> Self {
        Self {
            sun: SunTuning::default(),
            exposure: ExposureTuning::default(),
            clouds: CloudTuning::default(),
            haze: HazeTuning::default(),
            valley_fog: ValleyFogTuning::default(),
            mist: MistTuning::default(),
            volume: VolumeTuning::default(),
            water: WaterTuning::default(),
            micro_relief: MicroReliefTuning::default(),
            air: AirSettings::default(),
            atmosphere: AtmosphereTuning::default(),
            vegetation: VegetationTuning::default(),
            shadow: ShadowSettings::default(),
            gi: GiTuning::default(),
            weather: WeatherTuning::default(),
            taa: true,
            base_elevation_m: forest_terrain::zones::ZonedTerrainParams::default().base_elevation,
            debug_view: DebugView::Off,
        }
    }
}

impl RenderTuning {
    pub fn from_toml(text: &str) -> anyhow::Result<Self> {
        Ok(toml::from_str(text)?)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).expect("tuning serializes")
    }

    pub fn load(path: &std::path::Path) -> anyhow::Result<Self> {
        use anyhow::Context;
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("read tuning {}", path.display()))?;
        Self::from_toml(&text).with_context(|| format!("parse tuning {}", path.display()))
    }

    pub fn save(&self, path: &std::path::Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent()
            && !dir.as_os_str().is_empty()
        {
            std::fs::create_dir_all(dir)?;
        }
        Ok(std::fs::write(path, self.to_toml())?)
    }
}

/// 天氣預設組：一次切換雲量、霧量、濕度與光線，其餘參數不動。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weather {
    Clear,
    Cloudy,
    Foggy,
    SeaOfClouds,
}

impl Weather {
    pub const ALL: [Self; 4] = [Self::Clear, Self::Cloudy, Self::Foggy, Self::SeaOfClouds];

    pub fn name(self) -> &'static str {
        match self {
            Self::Clear => "clear",
            Self::Cloudy => "cloudy",
            Self::Foggy => "foggy",
            Self::SeaOfClouds => "sea-of-clouds",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Clear => "晴",
            Self::Cloudy => "多雲",
            Self::Foggy => "起霧",
            Self::SeaOfClouds => "雲海清晨",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.name() == s)
    }

    /// 把這組天氣寫進 `t`。只動天氣相關的群組（太陽、雲、霾、谷霧、山嵐、濕度、曝光補償）。
    pub fn apply(self, t: &mut RenderTuning) {
        let d = RenderTuning::default();
        t.sun = SunTuning {
            use_time: false,
            ..d.sun
        };
        t.clouds = d.clouds;
        t.haze = d.haze;
        t.valley_fog = d.valley_fog;
        t.mist = d.mist;
        t.weather = d.weather;
        t.exposure.compensation = d.exposure.compensation;
        match self {
            Self::Clear => {}
            Self::Cloudy => {
                t.clouds.coverage = 0.72;
                t.clouds.base_m = 1500.0;
                t.clouds.depth_m = 900.0;
                t.clouds.shadow_strength = 0.85;
                t.haze.density_per_km = 0.16;
                t.mist.density_per_km = 0.8;
                t.mist.height_m = 60.0;
                t.weather.wetness = 0.35;
            }
            Self::Foggy => {
                // Keep opaque cumulus above the ridges; visibility between ridges
                // comes from valley fog and thin, terrain-relative windward wisps.
                t.clouds.coverage = 0.6;
                t.clouds.base_m = 1700.0;
                t.clouds.depth_m = 700.0;
                t.clouds.erosion = 0.7;
                t.clouds.shadow_strength = 0.75;
                t.haze.density_per_km = 0.3;
                t.valley_fog.density_per_km = 6.0;
                t.valley_fog.top_m = 330.0;
                t.valley_fog.soft_m = 120.0;
                t.valley_fog.billow_m = 150.0;
                t.valley_fog.billow_scale_m = 1200.0;
                t.mist.density_per_km = 7.0;
                t.mist.height_m = 42.0;
                t.mist.patchiness = 0.95;
                t.mist.scale_m = 240.0;
                t.mist.windward = 0.8;
                t.mist.outside_belt = 0.65;
                t.weather.wetness = 0.8;
            }
            Self::SeaOfClouds => {
                t.sun.azimuth_deg = 75.0;
                t.sun.elevation_deg = 11.0;
                t.sun.temperature_k = 5200.0;
                t.clouds.coverage = 0.16;
                t.clouds.base_m = 3600.0;
                t.haze.density_per_km = 0.07;
                t.valley_fog.density_per_km = 20.0;
                t.valley_fog.top_m = 430.0;
                t.valley_fog.soft_m = 60.0;
                t.valley_fog.self_shadow = 0.45;
                t.valley_fog.billow_m = 170.0;
                t.valley_fog.billow_scale_m = 1400.0;
                t.valley_fog.flow_speed = 1.2;
                t.mist.density_per_km = 0.35;
                t.mist.height_m = 55.0;
                t.weather.wetness = 0.55;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_round_trip_and_partial_files() {
        let mut t = RenderTuning::default();
        t.sun.azimuth_deg = 123.0;
        t.haze.base_height_m = Some(40.0);
        t.debug_view = DebugView::Cascade;
        Weather::Foggy.apply(&mut t);
        assert_eq!(RenderTuning::from_toml(&t.to_toml()).unwrap(), t);
        // 缺的欄位取預設；舊檔不會因新增參數而失效。
        let partial = RenderTuning::from_toml("[clouds]\ncoverage = 0.7\n").unwrap();
        assert_eq!(partial.clouds.coverage, 0.7);
        assert_eq!(partial.clouds.base_m, CloudTuning::default().base_m);
        assert_eq!(partial.sun, SunTuning::default());
        assert!(RenderTuning::from_toml("[clouds]\ncoverage = \"x\"").is_err());
    }

    #[test]
    fn defaults_match_the_previous_constants() {
        let t = RenderTuning::default();
        let w = t.clouds.wind();
        assert!((w[0] - 8.0).abs() < 2e-3 && (w[1] - 3.0).abs() < 2e-3);
        let v = t.vegetation.wind();
        assert!((v[0] - 0.8).abs() < 1e-4 && (v[1] - 0.6).abs() < 1e-4);
        assert_eq!(t.sun.tint(), [1.0, 1.0, 1.0]);
        assert!((t.sun.dir().length() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn time_of_day_moves_the_sun_east_to_west() {
        let mut s = SunTuning {
            use_time: true,
            day_of_year: 80.0,
            ..Default::default()
        };
        s.time_h = 8.0;
        let morning = s.dir();
        s.time_h = 12.0;
        let noon = s.dir();
        s.time_h = 16.0;
        let evening = s.dir();
        assert!(morning.x > 0.5 && evening.x < -0.5);
        assert!(noon.z > morning.z && noon.z > evening.z && noon.z > 0.85);
        let warm = SunTuning {
            temperature_k: 3500.0,
            ..Default::default()
        }
        .tint();
        assert!(warm[0] > 1.1 && warm[2] < 0.8);
    }

    #[test]
    fn weather_presets_differ_and_clear_is_the_default() {
        let mut t = RenderTuning::default();
        Weather::SeaOfClouds.apply(&mut t);
        assert!(t.valley_fog.density_per_km > 10.0);
        Weather::Clear.apply(&mut t);
        assert_eq!(t, RenderTuning::default());
        for w in Weather::ALL {
            assert_eq!(Weather::parse(w.name()), Some(w));
        }
    }
}
