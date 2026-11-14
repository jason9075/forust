# 進度交接（2026-11-14 16:45，Claude 5 小時額度用盡前）

已提交：骨架與 ADR、T3 地形（第一版山谷）、T1 執行期核心（M0/M1）、T2 資產管線 v1、T4 GPU 植被（M2/M3）、畫面目標（`docs/look-target.md`）。

未提交、進行中（各 agent 完成後由首腦驗收再提交）：

- **p4 Claude Opus — T5 畫面寫實度**（`docs/tasks/T5-image-quality.md` + 台灣山林追加項）：因額度收尾，狀態見 `docs/milestones.md`「T5（進行中）」。
- **p2 Codex — T2 補件**：megaplant 整棵合併 LOD 鏈（格式 v2）、一般網格最低 LOD 的覆蓋率補償。完成後要通知 T5 / 渲染端接上 hero 樹。
- **p3 Codex — 資產審計**（`docs/asset-audit.md`，亞熱帶闊葉選集）→ 接著**地形改版**（8 km、落差 ~900 m、整座山長滿、林相色塊圖層）。地形預設值改變後渲染端的相機 preset、cascade 距離、散佈範圍要跟著驗證。

接下來的順序：

1. 驗收 p2 / p3 的產出並提交；依審計結果更新 `assets/forest.toml`（T2 擁有）並重新烘焙。
2. 渲染端接上 v2 hero 樹與新地形，完成 T5，與參考照片並排驗收。
3. M5 voxel 中遠景 + M6 無實例 proxy（山景是主要視角，優先於 M4）：baker 產生每棵樹的 voxel 表徵與區塊 proxy；地形外圈目前是鏡像且沒有樹。
4. M4 cluster LOD 執行期（資產已含叢集階層）。
5. M7 visibility buffer、M8 voxel GI（近場 SSAO/SSIL 已在 T5）。

注意：執行一律 `tools/capped`；重開機後 X 顯示是 `:1`；截圖用 `tools/discord-post` 傳給使用者。

## 17:35 更新：Claude 額度用盡，改由 Codex 自主推進

規則（使用者指定）：每完成一個子項先跑 `ai-usage`；任一 Codex 帳號的 Session (5h) 剩餘 < 5% 就停：把工作樹整理到可建置、測試通過，在本檔寫下狀態後停止。
這段期間各 agent 可以自己 `git commit`（只 add 自己擁有的目錄；訊息用英文祈使句），每個里程碑截圖用 `tools/discord-post` 傳給使用者。

- **p2 Codex — 渲染端**（擁有 `crates/forest-render/`、`crates/forest-app/`）：接上資產格式 v2 的 hero 樹（`crates/forest-asset/README.md` 的 `select_tree_geometry()` / `corrected_lod()`）→ 適配新地形 → 完成 `docs/tasks/T5-image-quality.md` 與 `docs/milestones.md`「T5（進行中）」列的剩餘項。驗收以 `docs/look-target.md` 的參考照片並排比較為準。
- **p3 Codex — 資產與地形**（擁有 `crates/forest-terrain/`、`crates/forest-asset/`、`crates/forest-bake/`、`tools/`、`assets/`）：地形改版收尾 → 依 `docs/asset-audit.md` 改寫 `assets/forest.toml` 成亞熱帶闊葉選集並全量重烘 → 開始 M5/M6 的烘焙端（每棵樹的 voxel 表徵、區塊 proxy；先寫 `docs/adr/0004` 說明資料結構）。
