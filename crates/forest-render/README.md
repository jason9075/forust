# forest-render

wgpu 30 + WGSL 的森林渲染器。`Renderer::render` 每幀依序執行：

```
atmosphere-luts（compute：sky-view / aerial perspective LUT、天空 SH）
（雲沒有獨立 pass：積雲在 sky+atmosphere 逐像素 ray march，見下方）
→ features.prepare（compute / 上傳；地形 CDLOD 選擇；植被散佈與剔除）
→ shadow：每個 cascade 依序呼叫 features.shadow(c)
→ terrain:depth（有植被時先填深度；--no-terrain-prepass 可對照）
→ opaque：features.opaque（寫 HDR + 深度）
→ terrain（預通道啟用時，只著色仍可見的地面）
→ gi:prep / trace / temporal / resolve（半解析度 AO/SSIL、接觸陰影；環境光只合成一次）
→ sky+atmosphere（全螢幕：天空、aerial perspective、高度霧）
→ taa（compute：風動畫 motion vector、YCoCg variance clipping、曝光補償；resolved HDR）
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
| 8 / 9 | 雲場貼圖（`clouds.rs`，靜態）/ linear repeat sampler |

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
  library.rs   只讀表頭估算儲存規模；v1 展開超限者在配置前排除
               v2 hero 原型保留一次 + GPU 內部 transform；一般網格合併頂點（VegVertex 32 B，vertex pulling）+ 全域 index
               v2 corrected_lod 使用烘焙覆蓋率幾何；whole_tree_lods 接在原型 LOD 後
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

- bucket = (資產, LOD)，命令的 `first_instance` 為 0；`draw_index` 查 DrawInfo，定位可見清單及內部 transform。近景每個原型一個命令，instance_count = 外部樹數 × 內部實例數；整棵 LOD 每棵樹一個實例，直接走 identity 路徑，不讀內部 transform。
- 佈局：`vegetation/gpu_types.rs` ↔ `shaders/veg_common.wgsl` / `veg_cull.wgsl` / `veg_scatter.wgsl` / `veg_draw.wgsl`（`layouts_match_wgsl` 測試比對）。
- 物種分佈規則在 `vegetation/species.rs`（濕度、遮蔭、坡度、海拔、叢聚尺度、縮放），權重取 manifest 的 `density_per_m2`。
- 設定：`VegetationSettings`（LOD 像素預算、陰影 LOD 倍數、林下 / 地被淡出距離、投影的 cascade 數、風、Hi-Z 開關）。
- M4（cluster LOD）會沿用合併頂點 buffer；只需另加 cluster 表與 cluster 級的 classify。

## 驗證

`forest-app --headless --camera <ground|mid|aerial> --size 2560x1440 --frames N --out out/x.png --timings out/x.json`

植被：`--baked DIR --manifest TOML`（預設 `baked/`、`assets/forest.toml`）、`--no-hiz`、`--no-veg`、`--lod-px N`、`--yaw/--pitch`（覆寫相機方向）。
`--no-gi` 停用 AO/SSIL/contact shadow，保留相同的延遲天空環境光，供成對比較。地形會從指定 baked 目錄讀 `dead_leaves_01.fasset` 的 BC base color/normal/ORM；缺少時保留程序化林床。
TAA 預設開啟，`--no-taa` 可做固定時間對照。`--capture-frames --frames 60` 儲存靜止相機的 000/029/030/058/059；`--motion-test` 使用相同輸出影格，沿相機右方移動 3 m、前方 0.5 m。Headless 風動畫固定 1/60 s 每幀。
載入資產的執行檔與測試一律用 `tools/capped GB -- …` 執行。

### v2 hero 與地形適配（p2）

LOD 依幾何誤差 × 實例縮放 × 投影倍率 / 到包圍球的距離，選擇預算內最粗一級。近景 tracer 暫保留原型鏈最後兩級，後接四級整棵 LOD；M4 才接完整 cluster 選擇。`FOREST_VEG_V1=1` 可在相同檔案上重現舊載入決策供比較。

目前預設 LOD 預算 96 px（T6 為了閉合樹冠把喬木密度提高約 1.3 倍後，以較早切換到整棵 LOD 抵銷三角形數）、植被陰影 2 cascades / 500 m、幾何→voxel 240–360 m、voxel→proxy 1.8–2.6 km。三段表徵目前仍在驗證，不能當作 T5 驗收完成。一般網格的 v2 覆蓋率補償不再重複做執行期葉片稀疏化。

8 km 地形散佈改用二維 workgroup dispatch，避免超過 Vulkan 單軸 65535 上限。CDLOD 距離與 morph 使用同一個 XY 距離，morph 後座標取同一高度 mip，避免高落差節點接縫。

### Distant canopy / clouds (not T5 acceptance)

M5 remains opt-in (`--voxels`), pending colour/transition acceptance: validated `.fvox` hashes, GPU cull/indirect bins, half-resolution volume ray marching, actual hit depth, depth-aware full-resolution G-buffer resolve, and conservative Hi-Z rejection before volume reads. Missing/stale volumes retain geometry. The 240–360m overlap emits both representations; a shared full-resolution dither predicate chooses complementary pixels. Volume colour is limited by the v1 factor-only bake, with a provisional green palette for generic white materials. Voxel wind is not yet animated.

M6 remains opt-in (`--proxy`), pending skyline/performance acceptance, using `forest.fproxy`: a bounded column surface read from the macro volume, sampled by terrain geometry/materials from1.8–2.6km and mirrored outside the central tile. It validates the producer recipe/source hash; the temporary validator mirrors the baker's private hash recipe until p3 exposes a shared helper. An independent denser grid samples an implicit crown field for silhouette relief; shading retains the T6 crown-ball material, with local canopy self-shadow probes. It does not read per-tree transforms.

Clouds are on by default (`--no-clouds` disables). `clouds.rs` bakes a tileable cloud field at startup (R = cloud-top height above a flat base, G/B = erosion detail; 1024², 32 km period, `@group(0) @binding(8)` with the repeat sampler at binding 9). The sky pass ray-marches it per sky pixel (30 steps, mip chosen from step length, bisection on the first hit so silhouettes do not dither); `cloud_transmittance()` projects a surface point along the sun onto the same field for cloud shadows. There is no separate cloud pass: the cost is inside `sky+atmosphere`.

### Canopy look (T6)

One definition of "canopy green" is shared by every tree representation (`common_types.wgsl`): `CANOPY_ALBEDO`, `tree_cover()` (tree mask → actual cover; only the cores of clearings stay bare) and `stand_tint()` (terrain `forest_character` → deep / mid / fresh-leaf multiplier). Scatter writes the stand tint, a ~40 m grove variation and a per-tree brightness into each instance tint, so geometry and voxel crowns agree; the terrain samples the same character texture (`TerrainGpu::character`, terrain binding 8, scatter binding 8) for its distant canopy colour. Tree-layer leaves keep their texture detail relative to the texture mean but converge on the shared hue, and are lit with an ellipsoid crown normal (bright top, dark sides and gaps). Beyond ~100 m the ground under tree cover shows dark understory green instead of soil, and the distant terrain canopy gets Worley "crown balls" (normal, albedo and sky visibility) that fade out as the pixel footprint approaches crown size.

The haze is a tall (800 m scale height) height fog whose in-scatter colour is taken from the sky above the horizon, so ridges recede through green → blue-green → pale blue. Exposure metering caps highlights at ~2 stops above the key so clouds do not darken the land.

Per-asset `veg_triangles:<id>` counters identify geometry cost, including12 box triangles per voxel instance. Full-resolution geometry/voxel timing labels remain separate.
