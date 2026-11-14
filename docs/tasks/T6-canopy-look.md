# T6 樹冠與天空的「台灣山林」觀感（Fable）

工作樹：`~/projects/rust-forest-fable`（分支 `fable-canopy`，從 master `c79a9de` 分出；`baked/` 是指向主工作樹的 symlink，唯讀）。你擁有該工作樹裡的 `crates/forest-render/`、`crates/forest-app/`。主工作樹同時有另一個 agent（Codex）在同兩個目錄做「遠景 voxel / proxy 預設開啟」（`--voxels` / `--proxy` 的品質、交界 crossfade、proxy 表面的樹冠凹凸）——那塊不要碰，避免衝突；你做的是它以外的畫面觀感。

先讀：`AGENTS.md`、`docs/look-target.md` 並看三張參考照片、`docs/tasks/STATUS.md` 最後幾節（Codex 這幾小時的改動摘要）、`crates/forest-render/README.md`。再看現況：`~/projects/rust-forest/out/p2/checkpoint/{ground,mid,aerial,backlight}.png`。

## 目標

讓 mid 與 aerial 截圖和參考照片並排時，樹冠、色調、天空屬於同一個世界。現況與照片的落差（依重要性）：

1. **樹冠不閉合**：mid 近處稜線上樹像一顆顆分開的球，樹間露出土色地面與崩塌地。照片裡樹冠連綿相接、看不到地面。提高喬木密度 / 樹冠尺寸與變化、讓樹下地形在中距離以上呈樹冠色的深綠、崩塌地與空地降到照片的稀少程度（散佈端在 compute shader；遮罩本身屬於 `forest-terrain`，需要改就列需求）。同時守住效能——密度加倍不能讓三角形數加倍：調 LOD 誤差閾值、整棵合併 LOD 的切換距離。
2. **樹冠的體積感與色彩層次**：照片的樹冠是一球一球的——球頂受光鮮亮（黃綠到翠綠）、球與球之間的縫隙深墨綠，並有成片的樹種 / 新葉色塊（`forest-terrain` 有「林相色塊」圖層）。現在的樹冠偏平、色相單一、像塑膠。處理葉片的 albedo / 透光 / 高光、樹冠尺度的遮蔽（樹冠內 AO、樹與樹之間的天光遮蔽）、每棵樹與每片林的色相 / 明度變化。
3. **亮度連續性**：aerial 近處森林整片過暗、遠處過亮。檢查自動曝光的測光、雲影覆蓋、幾何樹與遠景地形著色之間的亮度 / 飽和度是否一致。
4. **積雲**：`--clouds` 的雲扁平糊。要有積雲的團塊感：雲底平而暗、雲頂鼓起受光、邊緣有細節；雲影保留。成本 ≤ 0.6 ms，做好後預設開啟。
5. **藍色空氣透視**：近山綠、中景藍綠、遠山淡藍、稜線一層疊一層（對照 `009.jpg`、`topimg01.jpg`）。

## 完成條件

- 每一項改完都截 mid / aerial / ground / 逆光四張（1440p headless，`tools/capped`，`DISPLAY=:1`），**用 Read 與三張參考照片並排看**，自問「最不像照片的是哪一點」，修它，再看。至少迭代到上列五項都不再是第一眼的破綻。
- 效能不退步：改動前先量一次基準（同一 binary、同參數），完成後 ground ≤ 基準、mid ≤ 11 ms、aerial ≤ 6 ms（雲預設開啟後含雲）。各 pass 毫秒列表。
- `cargo fmt --check`、clippy `-D warnings`、測試（`-p forest-render -p forest-app`）通過。
- 在你的分支上 commit（小步、英文祈使句訊息）。完成前 `git fetch . master:master` 不適用——直接 `git rebase master`（主工作樹的 master 會持續前進），自行解衝突並重跑測試與截圖，讓分支可以 fast-forward 合併。
- 四張最終截圖用 `tools/discord-post "說明與數據" 圖檔...` 傳給使用者；在最後訊息列出：做了什麼、前後數據、已知缺陷、對地形 / 資產的需求。不要改 `docs/`（最後報告給我，由我整合）。
