# T4 GPU-driven 植被：M2 + M3 + 葉片著色

你擁有：`crates/forest-render/`、`crates/forest-app/`。其他目錄唯讀。這是 T1 的延續。

## 目標

在 T1 的地形上長出一片**看起來像真的**、而且跑得動的森林。樹與草不是 CPU 物件：散佈、剔除、LOD 選擇都在 compute shader，CPU 每幀工作量與實例數無關。

## 輸入

- 已烘焙資產：`forest-asset` crate（T2 正在收尾；格式見 `crates/forest-asset/src/lib.rs` 與之後的 README，只透過它的公開讀取 API 使用，格式小改時跟著調整）。選集與每筆的散佈圖層 / 建議密度在 `assets/forest.toml`，產物在 `baked/`（T2 完成全量烘焙前，可用 `cargo run -p forest-bake -- bake` 自己烘幾個來開發）。
- 散佈遮罩與地形圖層：`forest_terrain`（樹平均密度 0.64；另有坡度、濕度、河道圖層）。

## 交付

1. **資產上傳**：頂點 / 索引合併成大 buffer，貼圖用 texture binding array（原生 feature，不必顧 WebGPU），材質表進 storage buffer。這輪用資產的**離散 LOD 鏈**；meshlet 叢集階層留給下一個任務，但 buffer 佈局不要擋路。
2. **GPU 散佈（M2）**：compute 依遮罩 + 可重現的 jittered hash 產生實例（位置貼地、隨機 yaw、縮放、物種 / 變體、色調變化）。分層：樹（全地形）、林下灌木蕨類樹苗（中距離內）、草與地被（近距離內，密度隨距離漸稀而不是硬切）。物種依濕度 / 海拔 / 林緣分佈，不要均勻混雜。以 tile 為單位只在相機移動時重算。
3. **GPU 剔除 + indirect draw**：視錐剔除、依螢幕空間誤差選 LOD、輸出 `multi_draw_indirect_count`。陰影 cascade 各自剔除，用較粗的 LOD。
4. **Hi-Z 遮擋剔除（M3）**：深度金字塔 + 兩階段（上一幀可見者先畫，再測其餘），相機快速移動不可出現物件閃現消失。
5. **葉片與樹皮著色**（寫實度關鍵）：alpha-test 用 alpha-to-coverage 或 hashed alpha（遠處葉片不可消失或閃爍）、雙面法線、葉片次表面透光（逆光時發亮）、樹冠內部的自遮蔽 / AO 近似（讓樹冠有體積感而不是平塗）、樹皮法線貼圖、每實例色調變化、頂點風動畫（主幹擺動 + 枝葉抖動，用資產的風權重）。地形在樹下要變暗（植被陰影已由 CSM 提供；另依樹密度加 AO）並換成落葉 / 林床材質。
6. **順手修掉 T1 的缺陷**：鳥瞰地平線附近的天空有明顯色帶（LUT 量化；加 dither 或改插值）；河道兩側被塗成白色岩石條紋很假，河床應是深色濕泥 / 礫石。

## 完成條件

- `cargo fmt --check`、clippy（`-p forest-render -p forest-app --all-targets -- -D warnings`）、測試通過；Rust / WGSL struct 佈局有測試比對。
- 三個 preset 的 headless 截圖**親眼看過**並反覆改到：ground 像站在密林裡（樹幹、樹冠、林下層、草、光斑與陰影）；mid 看得到林緣與空地；aerial 是連綿樹冠而非稀疏的樹。逆光視角再截一張確認透光效果。看起來塑膠、平塗、發灰、稀疏都算沒完成。
- 效能（RTX 3080 Ti、1440p、headless）：記錄三個 preset 各 pass 毫秒、可見實例數、三角形數。這輪遠景還沒有 voxel / proxy，目標是 ground ≤ 12.5 ms、mid ≤ 10 ms、aerial ≤ 10 ms；達不到就寫明瓶頸在哪個 pass。Hi-Z 開 / 關各量一次。
- 數據與截圖路徑寫進 `docs/milestones.md` 的 M2 / M3 段落；`crates/forest-render/README.md` 補上植被 pass 的資料流。

## 約束

- 不要 `git commit`。根 `Cargo.toml` 可加依賴行；別人的目錄不要動（發現 `forest-asset` 或 `forest-terrain` 缺東西，在最後報告裡列出需求）。
- 完成後最後一則訊息列出：做了什麼、量測數據、已知缺陷、對資產 / 地形的需求。
