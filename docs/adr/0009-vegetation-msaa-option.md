# 0009 植被 pass 可選 4× MSAA + alpha-to-coverage

日期：2026-11-22；狀態：已實作，預設關閉（使用者要求加入選項）。

## 背景

T37-D 修好 TAA 收斂後，移動中剩下的閃爍來自次像素葉片的幾何鋸齒：單取樣下，一片葉子落不落在像素中心每幀不同。TAA 只能事後平均，在移動且歷史被拒絕的地方就會閃。

## 決定

- 植被兩個主 phase 可選擇畫進私有的 4× MSAA target（`vegetation/msaa.rs`）。
  - 每個 phase 前用全螢幕 pass 把單取樣的 HDR／albedo／法線＋motion／深度載入每個 sample。
  - 畫完再 resolve 回單取樣 target：輻射與 albedo 取平均；深度、法線、motion 取最近的 sample，因為平均後的八面體法線或深度不對應任何真實表面。
- 葉片 masked pipeline 開 alpha-to-coverage（`fs_masked_a2c`）：alpha 邊緣銳化成一像素寬，由硬體轉成 0–4 個 sample。單取樣路徑不變（dither alpha test）。
- 開關：`[vegetation] msaa`（調參檔；面板「反鋸齒（AA）」區，與 TAA 並列，植被群組的重設不動它）、`--veg-msaa`。預設關閉。
- 其他 pass（地形、voxel、GI、TAA、陰影）維持單取樣。
  - 這是對支柱 3「visibility buffer／延遲著色、壓低 overdraw」的有限例外：只影響植被，且是選項。
  - 開啟時植被 overdraw 成本明顯上升。

## 量測（2560×1440，交錯 2 輪）

| 視角 | 關 | 開 | 主要來源 |
|---|---|---|---|
| ground | 15.07 ms | 25.28 ms | veg:phase1 6.63 → 15.32 ms |
| mid | 14.46 ms | 16.02 ms | |
| aerial | 9.49 ms | 10.24 ms | |

- 4 個 load／resolve pass 合計 0.6–1.4 ms。
- 2× 的 ground phase1 是 13.9 ms；4× 不開 A2C 是 15.3 ms。成本不是 sample 頻寬也不是 A2C，而是多重取樣讓原本落在像素中心之間、不會被光柵化的次像素葉片三角形也被光柵化。它們正是會閃的那些，所以這是方法本身的成本。
- 閃爍：
  - 靜止 1.35 → 0.89。
  - 五路動態 0 失敗：walk 1.78 → 1.46、tree 0.80 → 0.70、handoff 2.82 → 2.58。
  - TAA 對照差 10.1 → 8.9。

## 替代方案

- **全畫面 MSAA**：地形與 GI 也要多重取樣，成本更高，也與延遲著色衝突。
- **超取樣**：成本約 4×。
- **FXAA／SMAA**：無法處理次像素葉片。
- **物體空間 hashed dither**：T37-D 實測 dither 不是移動閃爍來源。

## 代價

- ground 視角約 +10 ms，遠超效能目標，因此預設關閉，用於錄影或截圖。
- 4× target 約 350 MB VRAM（1440p），只在第一次啟用時配置。
