# T3 程序化地形與散佈遮罩

你擁有：`crates/forest-terrain/`。其他目錄唯讀。

## 目標

把 `forest_terrain::generate()` 的佔位實作換成看起來像真實溫帶山谷的地形，並產生驅動植被 GPU 散佈的遮罩。渲染器（另一個 agent 正在寫）已經依賴現有公開 API：`TerrainParams`、`Terrain`、`generate`、`height_at`、`extent_m` 的簽名與語意不可破壞，可以新增欄位與函式。

## 交付

1. **高度場**：多層 fbm / ridged noise + domain warp，再做水力侵蝕與熱力侵蝕，要有可辨識的山脊、谷地、河道、沖積平緩區。預設參數（2048²、1 m/texel、落差 ~220 m）下生成時間 ≤ 3 秒（可用 `rayon`）。相同參數逐位元可重現（平行化不可影響結果）。
2. **散佈遮罩** `scatter_masks`（`[樹, 灌木/蕨類, 草/地被, 裸地]`）：由坡度、曲率、海拔、濕度（河道流量累積）、噪聲共同決定。陡坡與河道裸露、谷地濕潤處樹密、山脊稀疏、要有自然的林間空地與林緣漸變，不要均勻一片。
3. 新增對渲染有用的圖層 / 函式（例如法線、坡度、濕度、河道遮罩），並在 doc comment 寫明單位與範圍。
4. `examples/dump.rs`：把高度（hillshade）、四個遮罩、濕度輸出成 PNG 到 `out/terrain/`。

## 完成條件

- `cargo fmt --check`、`cargo clippy -p forest-terrain --all-targets -- -D warnings`、`cargo test -p forest-terrain` 通過；測試涵蓋可重現性、高度範圍、遮罩與坡度的關係（陡坡樹密度低）。
- **親眼看過** dump 出的 PNG，確認地形有真實的侵蝕樣貌、遮罩分佈自然；不滿意就調到滿意。
- 生成時間與 PNG 路徑寫進 `docs/milestones.md` 的「地形」段落。

## 約束

- 純 CPU、不依賴 GPU crate。
- 不要 `git commit`；需要新的 workspace dependency 時可在根 `Cargo.toml` 加一行，其他別人的檔案不要動。
- 完成後最後一則訊息列出：做了什麼、量測數據、已知缺陷。
