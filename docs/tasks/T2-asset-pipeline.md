# T2 資產管線：USD → 已烘焙植被資產

你擁有：`tools/`、`crates/forest-asset/`、`crates/forest-bake/`、`assets/`（新建）。其他目錄唯讀。先讀 `docs/assets.md` 與 `docs/adr/0002-usd-via-pxr-extract.md`。

## 目標

把資產庫（`~/projects/game_assets/unreal-usd/`，repo 外、唯讀）裡挑出的溫帶森林植被，烘焙成執行期可直接 mmap / 上傳 GPU 的二進位資產。執行期渲染器（另一個 agent 正在寫，wgpu）之後只依賴 `forest-asset` crate 讀檔。

## 交付

1. **`tools/usd_extract.py`**（Python `pxr`，本機已安裝）：讀一個 `.usdz`，輸出中間檔：三角化網格（position / normal / uv、依材質分組）、`UsdPreviewSurface` 參數與貼圖（從 usdz 解出）、`PointInstancer`（原型 + 每個實例的 transform）。Z-up 公尺維持不變。
2. **`forest-asset`**：格式定義 + 讀寫。`#[repr(C)]` + `bytemuck`，小端、可 mmap、有 magic 與版本。必須包含：
   - 緊湊頂點（量化 position / oct 法線與切線 / 量化 uv，目標 ≤ 16–20 bytes）。
   - 材質表：base color / normal / ORM 貼圖索引、alpha cutoff、雙面、**葉片或樹皮**旗標（葉片要做次表面透光與風）。
   - **離散 LOD 鏈**（M2 用）：每級的 index 範圍與幾何誤差，最低一級 ≤ ~1–2k 三角形。
   - **Meshlet 叢集階層**（M4 用，Nanite 式）：每個叢集的 bounding sphere、法線錐、自身誤差與 parent 誤差 / parent 球（執行期用「parent 誤差 > 閾值 ≥ 自身誤差」選叢集，無裂縫）。用 `meshopt` crate。
   - 資產的 AABB / bounding sphere、樹幹基部原點、給風動畫用的每頂點資料（例如離樹幹的距離 / 高度權重）。
   - 貼圖：含 mip 的 GPU 壓縮格式（BC7 base color、BC5 法線、BC4/BC7 ORM；alpha-test 貼圖的 mip 要保覆蓋率，避免遠處樹葉消失）。
3. **`forest-bake`**（binary）：`forest-bake bake --manifest assets/forest.toml --out baked/`、`forest-bake inspect <file>`（印出各 LOD 三角形數、叢集數、貼圖、大小）。可平行、可增量（輸入沒變就跳過）。
4. **`assets/forest.toml`**：溫帶森林選集，用 `catalog.json` 挑：2–3 種 hero megaplant 樹（各 2 個變體）、Hornbeam Forest 中模樹數棵、樹苗、灌木、蕨類、草、地被、枯木 / 樹樁。每筆標註散佈圖層（樹 / 林下 / 地被）與建議密度。
5. `PointInstancer`（megaplant）：選一種做法並在 `crates/forest-asset/README.md` 說明——展開成單一網格再建叢集，或保留「原型 + 實例」兩層。以執行期最省記憶體、LOD 品質最好為準。
6. `crates/forest-asset/README.md`：格式佈局、座標 / 量化慣例、執行期如何選 LOD 與叢集的虛擬碼。

## 完成條件

- `cargo fmt --check`、`cargo clippy -p forest-asset -p forest-bake --all-targets -- -D warnings`、`cargo test -p forest-asset -p forest-bake` 通過；測試涵蓋讀寫 round-trip 與「叢集階層任一 cut 都無裂縫」的不變量。
- `assets/forest.toml` 全部資產實際烘焙成功到 `baked/`，`inspect` 的摘要表貼進 `docs/milestones.md` 的「資產管線」段落（每個資產：原始面數、各 LOD 面數、叢集數、檔案大小、烘焙時間）。
- 至少對一棵 hero 樹與一棵中模樹**親眼驗證**烘焙結果：寫個小工具把 LOD0 / 中間 LOD / 最低 LOD 光柵化成 PNG（CPU 軟體光柵或 Python 皆可），確認輪廓保留、葉片沒有消失、UV 沒壞。

## 約束

- 資產庫唯讀；烘焙產物只寫到 `baked/`（不進 git）。
- 不要 `git commit`；需要新的 workspace dependency 時可在根 `Cargo.toml` 加一行，其他別人的檔案不要動。
- 完成後最後一則訊息列出：做了什麼、摘要表、已知缺陷。
