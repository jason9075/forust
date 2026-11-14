# T1 執行期核心：M0 + M1 + 寫實光照基礎

你擁有：`crates/forest-render/`、`crates/forest-app/`。其他目錄唯讀。

## 目標

一個能跑、能量測、能自己截圖驗證的 wgpu 渲染器，畫出寫實光照下的地形。之後的植被 pass（GPU 散佈、cluster LOD、voxel、GI）會由別的 agent 加進來，所以 pass 之間的接縫要清楚。

## 交付

1. **M0**：winit 視窗、wgpu 裝置（Vulkan）、自由相機（WASD + 滑鼠，Z-up 公尺，reverse-Z 無限遠投影）、每個 pass 的 GPU timestamp、幀時間顯示（視窗標題或 overlay 皆可）。
2. **Headless 模式**（agent 驗證與 benchmark 的唯一入口，必做）：
   `forest-app --headless --camera <ground|mid|aerial> --size 2560x1440 --frames N --out out/x.png --timings out/x.json`
   離屏渲染 N 幀、存 PNG、輸出各 pass 的平均 GPU 毫秒（JSON）。三個相機 preset 對應 AGENTS.md 的 benchmark 視角，位置由地形高度決定、可重現。
3. **M1 地形**：用 `forest_terrain::generate()`（另一個 agent 正在把佔位實作換成真的；只依賴它的公開 API）。網格要有距離 LOD（clipmap 或 chunk LOD 皆可），2 km 見方地形在鳥瞰下不應超過 ~1 ms。地表材質先用程序化（依坡度 / 高度混合草地、泥土、岩石，加細節法線），不依賴外部貼圖。
4. **光照基礎**（寫實度的關鍵）：
   - HDR（`Rgba16Float`）+ 物理單位感的曝光 + filmic tonemap（ACES 或 AgX）。
   - 物理式天空 / 大氣散射（太陽方向可調），天空同時提供環境光（SH 或低解析 cubemap）。
   - 太陽方向光 + cascaded shadow maps（穩定、texel snapping、PCF 或 PCSS）。shadow pass 要能讓之後的植被 pass 一起畫進去。
   - 空氣透視 / 高度霧，讓遠景有深度。
5. **給後續 pass 的接縫**：共用的 camera / sun / shadow uniform、深度與 HDR target、一個註冊 pass 的簡單方式（各 pass 自帶 timestamp 標籤）。在 `crates/forest-render/README.md` 用半頁寫明怎麼加一個新 pass、uniform 佈局、座標與深度慣例。

## 完成條件

- `cargo fmt --check`、`cargo clippy -p forest-render -p forest-app --all-targets -- -D warnings`、`cargo test -p forest-render -p forest-app` 通過。
- 三個 preset 各跑一次 headless，**親眼看過 PNG**（用 Read 工具讀圖），確認：地平線正確、陰影方向與太陽一致、無 shadow acne / 漏光、色調不過曝不發灰。有問題就修到沒有。
- 把三張截圖路徑與各 pass 毫秒數寫進 `docs/milestones.md` 的 M0、M1 段落（RTX 3080 Ti、1440p）。
- 視窗模式實際啟動過（`DISPLAY=:0` 可用），確認不 panic。

## 約束

- wgpu 30、WGSL；不支援 web，不用為 WebGPU 相容性妥協（可直接用原生 feature）。
- Rust struct 與 WGSL struct 逐欄位對齊（`#[repr(C)]` + `bytemuck`）。
- 不要 `git commit`；不要改 workspace 根的 `Cargo.toml` 以外別人的檔案（需要新 workspace dependency 時可以加一行）。
- 完成後最後一則訊息列出：做了什麼、量測數據、已知缺陷。
