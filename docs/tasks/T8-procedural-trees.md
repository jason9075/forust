# T8 程序化台灣闊葉喬木（USD）

資產庫沒有合格的成熟闊葉喬木（見 `docs/asset-audit.md`）：現有的不是溫帶落葉種，就是粗 LOD 葉片成碎片，或是把灌木放大。使用者說「怪怪的資產就不要用」，並允許用 Codex image generation 做貼圖。所以自己生成：**程序化樹木產生器輸出 OpenUSD**，再走既有的 `forest-bake`。

先看 `~/Pictures/taiwan_mountain/in_forest.JPG`（林內：細高直幹）與 `topimg01.jpg`、`20240527_001.jpg`（遠看：一球一球的圓團樹冠）。

## 要生成的樹

亞熱帶常綠闊葉林的冠層樹（樟科 / 殼斗科那一類的觀感，不必是特定物種）：

- **樹幹**：筆直或微彎、細高，胸徑 12–35 cm、樹高 12–22 m，**枝下高佔樹高 50–70%**（林內看到的是一根根乾淨的直幹），基部略有板根 / 膨大。樹皮灰褐、較平滑，帶苔蘚與地衣斑塊（朝上與潮濕側偏綠）。
- **樹冠**：頂部向外展開成圓團 / 傘狀、由數個次級團塊組成（從上方看像花椰菜）；葉片是革質闊葉（長 6–12 cm），深綠有光澤、新葉黃綠。
- 至少 3 個樹型（高瘦冠小的林內競爭木、冠幅大的優勢木、中層小喬木）× 各 3 個隨機變體；另做 **樹蕨（筆筒樹）** 2 個變體：2–5 m 直立褐色莖 + 頂端放射狀大型羽葉。

## A：貼圖（image generation，交付到 `assets/trees/textures/`）

- 樹皮：可垂直無縫平鋪的 base color / height / normal / roughness，2 種（平滑灰褐、帶苔斑），另一張苔蘚 / 地衣遮罩。
- 葉簇圖集：一張 2048² 圖集含 4–6 個**小枝葉簇**（一段細枝帶 8–20 片闊葉，正面平光、純色背景去背成乾淨 alpha，邊緣無白邊），base color + alpha、法線、背光透射色。深綠 / 新葉黃綠各一套。
- 樹蕨羽葉圖集（一片完整羽葉，去背）。
- 檢查：alpha 邊緣乾淨、葉簇輪廓清楚、顏色為線性空間下合理的葉綠（不螢光、不灰）。提示詞存成 `prompts.json`。

## B：產生器（`tools/gen_tree.py`，Python `pxr`，輸出 `assets/trees/*.usdz`）

- 參數化 + 固定亂數種子、可重現。幹與主枝用廣義圓柱（沿樣條掃掠、半徑依 pipe model 遞減、分叉處平順），UV 沿長度平鋪樹皮。
- 枝條結構用 space colonization 或遞迴分枝，受樹冠包絡（多個橢球團塊）約束，讓冠形圓團而不是錐形。
- 葉：在末梢枝上放葉簇卡片（每個葉簇是 2–3 片交叉 / 微彎的四邊形，不是單片平面），數量足以讓樹冠從下、從側、從上看都不透空。**用 `PointInstancer` 表達葉簇實例**（少數原型 × 上千實例），讓既有的 megaplant 兩層管線與整棵合併 LOD 直接適用；葉簇卡片邊長 0.4–0.8 m，符合 0.6 m 左右的葉片卡上限。
- 每頂點資料符合 `forest-asset` 的風權重需求（幹剛、枝柔、葉最柔）。材質用 `UsdPreviewSurface`，葉片材質命名讓 baker 正確標成 LEAF + alpha test。Z-up、公尺、原點在幹基。
- LOD0 面數目標：每棵展開後 0.3–1.5 M 三角形（細節足夠近看，但不需要 megaplant 的上億）。

## 驗收

- 每個樹型出預覽（`tools/preview_lods.py` / `preview_manifest.py`：LOD0、中間、最粗；側視 + 俯視），**親眼檢查**：幹直而細高、枝下高夠、冠圓團不透空、粗 LOD 不成碎片（最粗 2k 級俯視仍是一團綠）。不合格就改產生器，不要交差。
- 加進 `assets/forest.toml`（tree 層為主力、取代放大的灌木型暫代樹；竹改為局部竹叢），全量重烘（`tools/capped 16`，同時最多 2 棵 hero），`inspect` 與 voxel sidecar 通過。在 `docs/tasks/STATUS.md` 寫明新資產名、原生樹高、建議密度與縮放範圍（0.85–1.2，不再放大 3–5 倍）給渲染端。
- fmt / clippy / 測試通過；commit 自己擁有的目錄（`assets/`、`tools/`、`crates/forest-asset/`、`crates/forest-bake/`）；預覽圖用 `tools/discord-post` 傳給使用者。
- `ai-usage`：自己帳號 Session (5h) 剩餘 < 5% 就整理到可用狀態、寫下進度後停止。
