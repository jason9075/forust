# forest-render

wgpu 30 + WGSL 的森林渲染器。`Renderer::render` 每幀依序執行：

```
atmosphere-luts（compute：sky-view / aerial perspective LUT、天空 SH）
→ features.prepare（compute / 上傳；地形 CDLOD 選擇；植被散佈與剔除）
→ shadow：每個 cascade 依序呼叫 features.shadow(c)
→ opaque：features.opaque（寫 HDR + 深度）
→ sky+atmosphere（全螢幕：天空、aerial perspective、高度霧）
→ auto-exposure（GPU 測光，非同步讀回後逐幀調整 EV100）
→ tonemap（ACES → sRGB 輸出，sRGB 空間 ±1 LSB 抖動）
```

## 加一個新 pass

實作 `RenderFeature`，用 `Renderer::add_feature(Box::new(..))` 註冊（地形永遠是第一個）。每個 hook 自己開 pass，**標籤就是 GPU timestamp 的名稱**；同一標籤一幀內可出現多次，計時會加總（例如每個 cascade 一次 `shadow:trees`）。

```rust
impl RenderFeature for Trees {
    fn name(&self) -> &str { "trees" }
    fn prepare(&mut self, ctx: &mut FrameCtx) {
        let mut pass = ctx.begin_compute("trees:cull");   // GPU 散佈 / 剔除
        // ...
    }
    fn shadow(&mut self, ctx: &mut FrameCtx, cascade: u32) {
        let shared = ctx.shared;
        let mut pass = ctx.begin_shadow("shadow:trees", cascade);
        pass.set_bind_group(0, shared.shadow_bind_group(cascade), &[]);
        // vs 用 shadow.view_proj[cascade.index]
    }
    fn opaque(&mut self, ctx: &mut FrameCtx) {
        let shared = ctx.shared;
        let mut pass = ctx.begin_opaque("trees");
        pass.set_bind_group(0, &shared.frame_bind_group, &[]);
    }
}
```

- 第一個開某個 target 的 pass 會清除它（`begin_opaque` 清 HDR + 深度，`begin_shadow` 清該層），之後的 pass 都是 `Load`。
- Shader：`shaders::FRAME_PRELUDE` 接在自己的 WGSL 前面，就能用共用 struct、`@group(0)` binding 與 `sun_shadow()`、`sky_irradiance()`、`sun_illuminance()`、`pre_exposure()`。自己的資源放 `@group(1)` 以後。
- Pipeline：layout 的 group 0 用 `shared.frame_layout`（不透明）或 `shared.shadow_pass_layout`（陰影）；深度狀態用 `shared.opaque_depth_state()` / `shared.shadow_depth_state()`；shadow pipeline 設 `unclipped_depth: shared.unclipped_depth`。
- CPU 端可用 `ctx.view`（相機矩陣、frustum 平面、各 cascade 的 view-proj 與平面）。地形高度 / 法線 / 遮罩貼圖在 `Renderer::terrain_gpu()`（GPU 散佈直接取樣）。
- `stats()` 回傳的數字會寫進 headless 的 JSON。

## Uniform 佈局（`uniforms.rs` ↔ `shaders/common_types.wgsl`，有測試檢查 offset）

`@group(0)`（不透明 / 後製）：

| binding | 內容 |
|---|---|
| 0 | `FrameUniforms`：view、proj、view_proj、inv_view_proj、camera_pos（w=near）、sun_dir（xyz 指向太陽，w=大氣頂照度 lux）、resolution、exposure（x=pre-exposure）、fog、world、camera_forward |
| 1 | `ShadowUniforms`：4 個 cascade 的 view_proj、splits（view depth 公尺）、texel_world、params |
| 2 / 3 | shadow map（`texture_depth_2d_array`）/ 比較 sampler（`LessEqual`） |
| 4 | `SkyLighting`（storage, read）：L2 SH 輻照度（lux，已卷積）+ 地面日光照度 |
| 5 / 6 | linear clamp sampler / transmittance LUT |

Shadow pass 的 `@group(0)`：binding 0、1 同上，7 = `CascadeIndex`。

## 慣例

- **座標**：世界 Z-up、公尺、右手。地形 texel `(x, y)` 在世界 `(x, y) * m_per_texel`，原點在地形角落；地形外以鏡像延伸 4 圈（只有視覺）。
- **主深度**：reverse-Z、無限遠投影。近平面 = 1、無限遠 = 0；清成 0，比較 `GreaterEqual`。depth == 0 代表天空。
- **Shadow map**：一般 Z（0 = 靠近太陽），清成 1，比較 `LessEqual`，`Depth32Float` 2048² × 4 層，cascade 以 bounding sphere + texel snapping 擬合。
- **光照單位**：照度 lux、亮度 cd/m²。寫進 HDR（`Rgba16Float`）的值一律先乘 `pre_exposure()`（= 1 / (1.2·2^EV100)），避免 f16 溢位。
- **大氣**：Hillaire 2020（transmittance / multi-scattering / sky-view / AP 3D LUT），公里單位，Mie 霾比晴朗預設濃 10 倍。

## 植被 pass（`vegetation/`）

```text
載入（CPU，一次）  forest.toml + baked/*.fasset
  library.rs   只讀表頭估算展開規模 → 超過上限（PointInstancer 巨型樹）在配置前排除
               展開可接受的資產 → 合併頂點（VegVertex 32 B，vertex pulling）+ 全域 index
               每級 LOD 一段 index range，分不透明 / alpha-test 兩段；葉片卡片的遠景稀疏化等級
  feature.rs   BC 貼圖從 mmap 直接 write_texture（CPU 不保留 mip），binding array

每幀（GPU）
  veg:scatter  只在相機跨 32 m tile 時：tile 請求 → compute 以 jittered grid + 遮罩 + 物種適性
               寫入固定 slot（樹：全地形一次；林下 9×9 tile；地被 5×5 tile）
  veg:cull     對 pass 2..5（cascade）與 pass 0（phase 1：上一幀可見者）各跑
               clear → classify（視錐 / 距離稀疏化 / LOD → atomicAdd bucket）
               → build（bucket 前綴和 + DrawIndexedIndirect 命令 + 命令數）→ compact（可見清單）
  shadow:veg   cascade 0..2：multi_draw_indexed_indirect_count（不透明 / alpha-test 兩次）
  veg:phase1   主視角畫 phase 1
  veg:hiz      從深度（地形 + phase 1）建 Hi-Z 金字塔（reverse-Z 取 min）
  veg:cull2    pass 1（phase 2）：所有視錐內實例對 Hi-Z 測試、更新可見位元，只輸出 phase 1 沒畫的
  veg:phase2   主視角畫 phase 2
```

- bucket = (資產, LOD)，命令的 `first_instance` 指向該 bucket 在可見清單的起點；VS 以 `instance_index` 取可見清單 → 實例 → 資產。
- 佈局：`vegetation/gpu_types.rs` ↔ `shaders/veg_common.wgsl` / `veg_cull.wgsl` / `veg_scatter.wgsl` / `veg_draw.wgsl`（`layouts_match_wgsl` 測試比對）。
- 物種分佈規則在 `vegetation/species.rs`（濕度、遮蔭、坡度、海拔、叢聚尺度、縮放），權重取 manifest 的 `density_per_m2`。
- 設定：`VegetationSettings`（LOD 像素預算、陰影 LOD 倍數、林下 / 地被淡出距離、投影的 cascade 數、風、Hi-Z 開關）。
- M4（cluster LOD）會沿用合併頂點 buffer；只需另加 cluster 表與 cluster 級的 classify。

## 驗證

`forest-app --headless --camera <ground|mid|aerial> --size 2560x1440 --frames N --out out/x.png --timings out/x.json`

植被：`--baked DIR --manifest TOML`（預設 `baked/`、`assets/forest.toml`）、`--no-hiz`、`--no-veg`、`--lod-px N`、`--yaw/--pitch`（覆寫相機方向）。
載入資產的執行檔與測試一律用 `tools/capped GB -- …` 執行。
