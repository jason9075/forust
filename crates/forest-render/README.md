# forest-render

wgpu 30 + WGSL 的森林渲染器。`Renderer::render` 每幀依序執行：

```
atmosphere-luts（compute：sky-view / aerial perspective LUT、天空 SH）
→ features.prepare（compute / 上傳；地形 CDLOD 選擇）
→ shadow：每個 cascade 依序呼叫 features.shadow(c)
→ opaque：features.opaque（寫 HDR + 深度）
→ sky+atmosphere（全螢幕：天空、aerial perspective、高度霧）
→ tonemap（ACES → sRGB 輸出）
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

## 驗證

`forest-app --headless --camera <ground|mid|aerial> --size 2560x1440 --frames N --out out/x.png --timings out/x.json`
