# Milestones

各 milestone 的截圖路徑與量測數據。每個 agent 只編輯自己的段落。

## M0 / M1

### T1 — 2026-11-14

環境：NVIDIA GeForce RTX 3080 Ti（Vulkan，wgpu 30），2560×1440，headless，release，300 幀（前 30 幀 warm-up 不計），地形為當日 T3 版本（seed 1，2048² @ 1 m）。指令：

```
forest-app --headless --camera <ground|mid|aerial> --size 2560x1440 --frames 300 \
           --out out/m1/<cam>.png --timings out/m1/<cam>.json
```

| pass（GPU ms） | ground | mid | aerial |
|---|---:|---:|---:|
| atmosphere-luts（sky-view / AP LUT、SH） | 0.037 | 0.037 | 0.039 |
| shadow:terrain（4 cascade 合計） | 0.309 | 0.308 | 0.124 |
| terrain | 0.554 | 0.693 | 0.682 |
| sky+atmosphere（天空、AP、高度霧） | 0.079 | 0.084 | 0.082 |
| tonemap | 0.044 | 0.044 | 0.045 |
| **GPU 幀（首 pass 開始到末 pass 結束）** | **1.074** | **1.223** | **1.020** |
| 地形節點（主視角 / 陰影） | 139 / 1026 | 132 / 928 | 95 / 293 |
| 地形三角形（主視角） | 225 k | 227 k | 142 k |

- 截圖：`out/m1/ground.png`、`out/m1/mid.png`、`out/m1/aerial.png`；計時 JSON 同名 `.json`。鳥瞰下地形（含陰影）0.81 ms，符合「≤ ~1 ms」。
- 已親眼檢查三張圖：地平線由 sky-view LUT 與以地平線天空色為霧色的高度霧銜接，地形外鏡像延伸 4 圈（約 10 km 見方）不露邊；額外以低太陽（仰角 10–12°，相機左側）渲染確認山脊陰影投向背光側、無 acne 與漏光；ACES 色調不過曝、不發灰。
- 天空環境光量級（端到端測試）：中景相機處天空輻照度 E(up) ≈ 8.5 k lux（偏藍）、地面日光 ≈ 89 k lux（偏暖），EV100 13.8。
- 視窗模式（`DISPLAY=:0`）實際啟動 8 秒：448 幀、無 panic；標題列顯示 CPU 幀時間與各 pass GPU 毫秒（Fifo 垂直同步 60 fps；低負載下 GPU 降頻，視窗模式的 GPU 毫秒高於 headless，benchmark 以 headless 為準）。
- 已知缺陷：terrain pass 的程序化材質（4 組 fbm）是主要成本，可改烘焙細節貼圖；陰影尚未做 SDSM（鳥瞰時近 cascade 覆蓋空中）；鏡像延伸的外圈地形會重複；尚無 TAA，細節法線在遠處靠 footprint 淡出抑制閃爍。

## 資產管線

## 地形

### T3 — 2026-11-14（驗收修正版）

- 前版 257² D8 放大方案已移除：其平行水系、方塊空地與邊界處理不符合驗收，前版 0.459 秒不是本版品質的效能基準。
- 預設 seed=1、2048²、1 m/texel：水系在 **1024² 核心 + 四周各 16 格 halo（1056²）** 計算；priority-flood 填窪（含平地微小排水梯度）、MFD（坡降權重指數 1.25）流量累積，四輪 implicit stream-power 下切與守恆 talus 熱侵蝕，最後重算流量。高度與水系同座標重建，不再於解算後扭曲網格。halo 隔離侵蝕出口邊界，法線與曲率使用範圍外真實高度作中央差分。
- 多層旋轉梯度噪聲、domain warp、主谷與支脊構形；最終高度確實為 **0.00–220.00 m**。空地在輸出解析度直接算 domain-warped quintic gradient fbm，使用隨位置變化的過渡寬度；分位數校準後 `clearing_openness > 0.5` 面積 **14.97%**（不含陡坡與河道額外排除植被的面積）。新增 `clearing_openness` 圖層，原 API 簽名與取樣語意保留。
- `cargo run --release -p forest-terrain --example dump`：本機單執行緒 CPU 生成連續三次 **2.800 / 2.806 / 2.802 秒**，平均 **2.803 秒**；包含全部輸出圖層，不含 PNG 編碼、overview 縮圖與編譯，低於 3 秒目標。未更動 GPU 渲染路徑。
- dump 固定輸出 `out/terrain/height-hillshade.png`、`trees.png`、`shrubs.png`、`grass.png`、`bare.png`、`moisture.png`，以及 **`out/terrain/overview.png`**。overview 為 1536×1024、4×4 面積平均縮圖；由左到右、由上到下依序為高度 hillshade、樹、灌木、草、裸地、濕度。
- 已親眼重看最終 overview 六張圖：有清楚主谷與支脊、彎曲樹枝狀匯流；未見前版水平平行水系、方塊／十字空地、硬林緣、周邊黑框、底部矩形或 shrubs 斜向接縫。測試另外捕捉並修正封閉盆地不排水與邊界植被異常。
- `cargo fmt -p forest-terrain --check`、`cargo clippy -p forest-terrain --all-targets -- -D warnings`、`cargo test -p forest-terrain` 全數通過；**8 tests** 覆蓋封閉盆地、負高度與平邊界填窪、斜向 MFD 降雨守恆、跨噪聲格點連續性、多 seed 空地佔比與平滑度、邊界遮罩、逐位元重現／高度／單位法線／陡坡低樹密度、單 texel。
- 限制：仍為 heightfield 上的離線地貌近似，不是完整水流／輸沙模擬；濕度為相對集水面積指標。1024² 水文解算對應約 2 m 網格，未解出 1 m 以下細溝。確定性為同平台／建置逐位元可重現，未承諾跨架構浮點一致。

#### 植被密度與濕度修正（最新）

- 保留已驗收的高度與水系解算；植被新增獨立 `vegetation_slopes`（弧度）：在原水文高度上作三輪 separable box filter，預設每輪半徑約 6 m、有效平滑尺度約 12–14 m，再求坡度。幾何法線與 `slopes` 保持原始細節。遮罩不再直接乘逐 texel 曲率或逐步衰減的微地形坡度；坡度超過 40° 才開始明顯排除，57° 完全排除。河道排除也先以公尺尺度平滑。
- trees 一般森林基準 0.66，低海拔谷地／濕潤緩坡提升至約 0.98；只有陡坡、河道、空地與最高山脊顯著降低。shrubs 在林緣提高；grass 在空地與林緣高，密林下約 0.4。預設輸出實測（以 u8 遮罩 / 255 統計，f64 累加）：**trees 平均 0.6392，83.80% 面積 > 0.5；shrubs 平均 0.4701；grass 平均 0.4669**。空地指標仍為 14.97%，高度仍為 0–220 m。
- 填窪高於真實床面 0.002–0.04 m 的區域，逐漸將人工流量導出的濕度上限降至 0.48，再作約 10 m 濕度濾波，去除原本亮白扇形／三角形。只改派生濕度，不改已驗收的流向、流量與侵蝕高度。
- 重新 dump 並親眼檢視 `out/terrain/overview.png`：樹密度呈平滑大片森林、谷地高密度，林緣與空地保留；遮罩微地形細絲大幅降低，濕度不再出現亮白扇形塊。六張原圖路徑同上；dump 現在直接印出各遮罩平均密度與 >0.5 面積比例。
- 最新 release 生成 **2.890 秒**（全部圖層，不含 PNG 與縮圖編碼；同機、同預設參數）。避免每 texel 重複計算四次粗尺度高度取樣，改為先求平滑坡度圖再插值。
- **11 tests 通過**：新增預設 2048² trees 平均 0.55–0.70、覆蓋至少 60%、shrubs 平均 0.40–0.50；植被坡度相鄰變化低於幾何坡度的 25%；填窪濕度不飽和成扇；空間濾波保常數／抑制微細紋理。原有生態坡度測試改查植被尺度坡度。
- 本輪驗證時，共用工作樹的 `crates/forest-asset/src/lib.rs` 被其他工作移除，原 workspace 的 Cargo 在 manifest 載入階段失敗。未修改他人目錄；以 `/tmp/forest-terrain-validation/Cargo.toml` 建立同名獨立 workspace、相同 edition／依賴／profile，`[lib]` 與 `[[example]]` 直接指向本 repo 的實際檔案。其 `cargo test -p forest-terrain`、`cargo clippy -p forest-terrain --all-targets -- -D warnings` 與 `cargo fmt -p forest-terrain --check` 通過；上述最新 dump 亦由這份暫存 manifest 執行。整合時需先恢復 asset crate target 才能從原 workspace 重跑。
