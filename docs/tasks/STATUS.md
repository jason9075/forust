# 現況交接（2026-11-14 收工）

所有工作都在 `master`，沒有其他分支或工作樹。逐輪的歷史紀錄見 `docs/milestones.md` 與 git log；本檔只寫現況。

## 畫面與效能

目標畫面是 `docs/look-target.md` 的台灣山林（參考照片在 `~/Pictures/taiwan_mountain/`）。目前的狀態：

- **樹冠**：mid / aerial 已是飽和的黃綠到墨綠，樹冠閉合，有成片的林相色塊。
- **天空與遠景**：積雲與雲影已有，遠山呈藍色層次。
- **還不像照片的地方**：
  - 2.5 km 外的樹冠沒有幾何輪廓。
  - 近中景喬木是放大的灌木型資產，葉片卡呈尖刺狀。

RTX 3080 Ti、1440p、120 幀（`out/wrap/`）：

| 視角 | 預設參數 | `--voxels --proxy` | 預算 |
|---|---:|---:|---:|
| ground | 15.15 ms | 10.98 ms | 10.5 |
| mid | 23.94 ms | 11.84 ms | 11 |
| aerial | 15.05 ms | 6.27 ms | 6 |

預設參數下，瓶頸是植被主 pass（mid 1 億個三角形）。voxel / proxy 是解法，但兩者尚未驗收，所以預設關閉。開啟後三個視角都還超出預算 0.3–0.8 ms。

## Milestone 完成度

| | 狀態 |
|---|---|
| M0 視窗 / 計時 | 完成 |
| M1 地形 | 完成。8 km（4096² @ 2 m）、落差 900 m，有林相色塊圖層 |
| M2 GPU 散佈 / 剔除 / indirect | 完成 |
| M3 Hi-Z | 完成。俯視時效果有限 |
| M4 cluster LOD | 資產已含叢集階層，執行期仍用離散 LOD 加 v2 整棵 LOD |
| M5 voxel 中遠景 | 烘焙與 runtime 已接線（`--voxels`），未驗收：只有係數色、無風、交接帶未以相機路徑驗證 |
| M6 無實例 proxy | 烘焙與 runtime 已接線（`--proxy`），未驗收：遠處網格間距跟著地形 LOD 變粗，輪廓不足 |
| M7 visibility buffer | 未開始 |
| M8 hybrid GI | 近場完成（SSAO 式 visibility bitmask + SSIL + contact shadow），遠場 voxel GI 未開始 |

T5 / T6 的畫面工作已在 master，但驗收未過，原因見上面的效能表與已知問題。

## 已知問題

- **喬木資產**：沒有符合條件的 10–20 m 帶葉圓冠闊葉喬木。
  - 現行 manifest 把枇杷 / 柳等 2–7 m 的植株放大 3–5 倍充當喬木。
  - `assets/forest-next.toml`（黑赤楊 / 鵝耳櫪原生尺度）是實驗候選，不是預設：粗 LOD 的葉片卡邊長約 3–5 m，未通過 0.6 m 的上限。
- **voxel sidecar（`.fvox` v1）**：沒有貼圖導出的葉色與 alpha 覆蓋率。
- **proxy 雜湊**：renderer 複製了 baker 私有的 proxy 雜湊算法，需要 `forest-asset` 提供公開的 helper。
- **TAA 動態驗證**：最終資產上的 60 幀靜止 / 移動差分驗證還沒重跑。
- **畫面細節**：雲邊緣偏軟；小空地在陰影裡像暗洞；零碎的小裸地偏多（照片裡是少數幾塊大的開墾地 / 崩塌地）。

## 下次開工的建議順序

1. **定案喬木資產**（資產端）：選出原生尺度的成熟樹冠，換掉放大 3–5 倍的灌木。要先解決葉片卡過大的問題：改覆蓋率補償策略，或讓原型直接交接給 voxel。之後再重建效能基準。
2. **`.fvox` v2**（資產端）：烘進貼圖導出的線性葉色與 alpha 覆蓋率，並提供公開的 proxy recipe / hash helper。
3. **voxel / proxy 收斂**（渲染端）：
   - proxy 網格改用獨立的螢幕尺度，2.5 km 外仍保有 12 m 樹冠輪廓。
   - 壓低 voxel 與重疊交接帶的成本，到 ground ≤ 10.5 / mid ≤ 11 / aerial ≤ 6 ms 後改成預設開。
4. **TAA 驗證**：60 幀 TAA 靜止 / 移動差分驗證，加上交接帶的相機路徑驗證。
5. **地形**：裸地集中成 6–12 塊 0.5–3 ha 的大塊。
6. 之後依序：M4 cluster LOD runtime → M7 → M8 遠場。

## 操作須知

- **記憶體**：任何會載入資產或烘焙的程式（含 `cargo test` / `cargo run`）一律用 `tools/capped [GB] -- …`，預設 12 GB。被殺掉就修程式，不要調高上限。
- **X 顯示**：是 `:1`，headless 截圖也帶 `DISPLAY=:1`。
- **四視角截圖**：mid / aerial / ground / 逆光，逆光用 `--camera ground --sun-azimuth 15 --sun-elevation 20`。
  - 範例：`forest-app --headless --camera mid --size 2560x1440 --frames 120 --out out/x.png --timings out/x.json`
  - 截圖要與三張參考照片並排自評。
- **傳圖**：`tools/discord-post "說明" 圖檔...`；webhook 在未追蹤的 `.env`。
- **額度規則（使用者指定）**：每完成一個子項先跑 `ai-usage`。任一帳號 Session (5h) 剩餘 < 5% 就停，停之前把工作樹整理到可建置、測試通過，並更新本檔。
- **Commit 規則**：各 agent 只 add 自己擁有的目錄，commit 訊息用英文祈使句。
