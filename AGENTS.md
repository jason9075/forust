# rust-forest

用 Rust 手寫的**領域特化**植被渲染引擎：只做「大片高密度、高多邊形森林 + 自然地形」，把這件事做到極致。不是通用遊戲引擎；任何為通用性付出的抽象都要先證明它對森林有用。

**畫面目標是台灣山林**（亞熱帶闊葉常綠林的連綿樹冠、陡峭層疊的山、藍色空氣透視）：做任何影響畫面的工作前先讀 `docs/look-target.md` 並看它指向的參考照片。

## 架構支柱

每個功能都應歸屬下列其中一根支柱；歸屬不清時先在 `docs/adr/` 寫下決策再動手。

1. **GPU-driven**：樹木與草不是 CPU 端物件。散佈（procedural scattering，依 mask / 坡度 / 曲率）、視錐剔除、Hi-Z 遮擋剔除都在 compute shader 完成，以 indirect draw 送出。CPU 每幀工作量與樹的數量無關。
2. **三段式幾何 LOD**：
   - 近中景：**CLOD / cluster LOD**（Nanite 式 meshlet 階層，依螢幕空間誤差選擇叢集，無 popping）。
   - 中遠景：**Voxel** 表徵樹冠。不使用 impostor。
   - 極遠景：**無實例資料的 proxy**：以區塊為單位的宏觀表徵，不讀取逐棵 transform。採用地形樹冠殼，見 `docs/adr/0005`。
3. **Visibility buffer / deferred texturing**：先寫 triangle/cluster ID，再統一著色，壓低葉片 overdraw 的 pixel shader 成本。
4. **Hybrid GI，不用硬體光追**：近距離 screen-space（SSAO / SSIL / contact shadows），遠距離複用支柱 2 的 voxel 資料做光照傳播。幾何與光照共享資料結構。

## Milestones

以 **tracer bullet** 推進：每個 milestone 都是可執行、可量測的完整畫面，再逐步替換其中的粗糙部分。依序：

- **M0** 視窗、GPU 裝置、自由相機、GPU timestamp 計時與幀時間 overlay。
- **M1** heightmap 地形。
- **M2** GPU 散佈 + 視錐剔除 + indirect draw（先用單一低模樹）。
- **M3** Hi-Z 遮擋剔除。
- **M4** cluster LOD（離線建構 meshlet 階層 + 執行期選擇）。
- **M5** voxel 中遠景。
- **M6** 無實例 proxy 極遠景（地形樹冠殼，`docs/adr/0005`）。
- **M7** visibility buffer / deferred texturing。
- **M8** hybrid GI。

開始新 milestone 前，確認前一個的畫面與量測數據已記錄在 `docs/milestones.md`。

## 效能是規格

效能退步等同 bug。改動渲染路徑時：

- 用 GPU timestamp 量測各 pass 耗時，附上改動前後數據（同解析度、同相機路徑）。
- 固定的 benchmark 相機路徑至少涵蓋三種視角：地面茂密森林、中景、高空鳥瞰。
- 參考目標（僅供比對量級）：RTX 3080、1440p 原生解析度，平均 ~130 FPS，鳥瞰 ~200 FPS，茂密處 ~80 FPS。

## 程式慣例

- 資料導向：GPU buffer 的佈局（`#[repr(C)]` + `bytemuck`）是設計的核心；Rust struct 與 shader struct 必須逐欄位對齊，改一邊就改另一邊。
- 離線資產處理（meshlet 建構、voxel 化）與執行期渲染分開成不同 crate / binary；執行期只讀已烘焙好的資料。
- **OpenUSD 是唯一的資產格式**（`.usdz` / `.usda` / `.usdc`，`upAxis = Z`、公尺）：baker 只讀 USD，場景與植被實例化也以 USD（reference / `PointInstancer`）表達。其他格式的資產先在引擎外轉成 USD 再進來。引擎內部座標同樣採 Z-up 公尺。挑選、讀取或烘焙植被資產前，先讀 `docs/assets.md`。
- 先在 `docs/adr/NNNN-title.md` 記錄重大且難以反悔的選擇（圖形 API、shader 語言、資產格式、叢集簡化演算法），寫明替代方案與取捨。

## 已定的技術選擇

- 只做原生桌面（Linux 為主），不支援 web。
- 圖形後端 `wgpu` + WGSL（`docs/adr/0001`）；mesh shader 仍屬實驗性，cluster LOD 以 compute 剔除 + indirect draw 實作。
- USD 讀取：Python `pxr` 抽取成中間檔，Rust `forest-bake` 烘焙（`docs/adr/0002`）。
- 極遠景用地形樹冠殼；terrain prepass 與 shading 共用同一個 `vs_main`，主 pass 以 Equal 比對 prepass 深度（`docs/adr/0005`）。
- 近水地形：水系雕刻在源頭保持平滑，執行期在近水走廊局部細分並平滑重建（`docs/adr/0006`）。

其他重大且難以反悔的選擇由使用者拍板：提出比較與建議，不要自行選定。

## Workspace

- `crates/forest-terrain`：CPU 程序化地形（預設 8 km：4096² @ 2 m、落差 900 m）、散佈遮罩與林相色塊（無 GPU 依賴）。
- `crates/forest-asset`：已烘焙資產的二進位格式，baker 與執行期共用的契約。
- `crates/forest-bake`：離線 baker（binary）：整棵 LOD（v2）、`.fvox` voxel。`tools/`：Python USD 抽取與 LOD 預覽 / 檢查。
- `assets/forest.toml`：目前的植被選集（亞熱帶闊葉，依 `docs/asset-audit.md`）；`assets/forest-next.toml` 是未驗收的候選。
- `crates/forest-render`：wgpu 渲染器（library）。`crates/forest-app`：視窗 / headless 執行檔。
- 烘焙產物放 `baked/`、截圖與量測輸出放 `out/`，兩者都不進 git。

多個 agent 同時在同一個工作樹開發：只改任務指派給你的目錄，驗證指令加 `-p <你的 crate>`。commit 只 add 自己擁有的目錄（英文祈使句訊息），共用文件由首腦整合。任務說明在 `docs/tasks/`，**現況與下次開工順序在 `docs/tasks/STATUS.md`**。截圖用 `DISPLAY=:1`，傳給使用者用 `tools/discord-post`。

**記憶體上限（必守）**：這台機器 46 GB RAM、多個 agent 共用，曾因單一程式吃到 40 GB 而整機當掉。任何會載入資產或跑烘焙的執行檔、example、測試，一律包在 `tools/capped [GB] -- <指令>` 裡跑（預設 12 GB；`cargo run` / `cargo test` 也包進去）。被殺掉代表程式有 bug 或設計太耗記憶體，修掉它而不是調高上限。大檔用 mmap 或串流處理，不要整批讀進 `Vec`。cargo 平行度已在 `.cargo/config.toml` 限為 8。

**agent 各自一個 scope**：2026-11-16 `systemd-oomd` 因記憶體壓力殺掉整個終端機 scope（當時 16.4 GB，另有 Steam 7.9 GB），所有 agent 同時中斷。之後啟動 agent 一律用 `tools/agent-scope [GB] -- <agent 指令>`，讓每個 agent 與它的子行程在自己的 scope 裡；`cargo build` / `clippy` / `test` 也算會吃記憶體的指令，同樣包 `tools/capped`。同一時間最多一個 agent 在編譯或烘焙。

## 完成標準

一項工作完成時：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test` 全數通過；涉及渲染的改動附上截圖或量測數據；有對應的 ADR / milestone 紀錄更新。
