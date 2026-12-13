# 0011 開闊草坡（芒草原）分布區

狀態：採納（2026-12-04，T52）。

T51 的芒草（`miscanthus_*`、`alpine_miscanthus_autumn`）只能用海拔與濕度選位置，結果是林下零星幾叢，畫不出陽明山式「整片芒草坡、林緣夾著零星孤立木」的畫面（參考 `out/miscanthus/reference.jpg`）。散佈沒有「這裡不是森林」的概念：只有森林界線與 2650 m 以上的箭竹草原（`zone_meadow`）會讓喬木退場。

## 決定

- 新增一個植物帶函數 `zone_grassland(e, field, correction, trail_d, p)`（`common_types.wgsl`）。在等效海拔 300–2500 m（兩側各 150 m 漸變）的曝露稜線與乾燥面上，用既有的草原場 `zone_tex.g`（稜線曝露 + 噪聲）決定哪裡是開闊草坡，再乘上世界座標的 ~520 m／~150 m 斑塊噪聲，讓只有一部分稜線變成草坡。~26 m 噪聲把邊界打碎，林緣不沿等高線成一道牆。
- 向陽：`zone_tex.r`（等效海拔修正）在向陽、背風、乾燥處為負，草原場加上 `−correction/200 × 0.12`。不新增貼圖通道，三個呼叫點拿到的是同一個值。
- 步道：步道經過向陽一側（correction < ~45 m）且落在 ~240 m 噪聲斑塊內時，兩側 5–16 m 是芒草（參考照的「步道穿過芒草坡」）。陰濕溝谷段維持森林；`ground` 基準相機所在段落因此不受影響。用未加噪聲的步道距離貼圖，散佈、地形著色、地形殼頂點一致。
- 覆蓋：base 900 m 約 5.6% 面積、步道 16% 長度；base 1900 m 約 3.5%、步道 12%。
- 喬木退場只經由 `zone_tree_cover`：多乘 `1 − 0.92 × grassland`。散佈、地形遠景樹冠色、地形殼（ADR 0005 的冠頂高度）三者共用同一個函數，所以近景實例、遠景樹冠與地殼對「哪裡沒有樹」的答案一致。林緣的樹依覆蓋率逐漸變疏變矮，草坡中央保留約 8% 的孤立木。
- 林下層與地被層：草坡內遮罩至少等於 grassland。物種表新增一欄 `grassland`（GPU `Species`、Rust `SpeciesGpu` 逐欄位對齊）：在草坡中央的適性倍數。非河岸芒草 ×4（成片，約每 m² 一叢），其他草、石頭、高山灌叢與箭竹 ×1，灌木 ×0.45，蕨、落葉、倒木、陰生草本 ×0.12。草坡內叢聚噪聲的下限由 0.06 提高到 0.6，連成草毯而不是裸地上的草叢。芒草的遮蔭偏好改為 −0.6（陽性植物），不再在閉鎖林冠下冒出白色花穗；並比照箭竹設為步道邊矮化（`mid_layer = −1`）：T51 起 2 m 花穗長在步道邊，walk 路線鏡頭掃過花穗，temporal suite 在 cc9f854 已失敗（10 次 spike，最大 22.5），改後通過。
- 地形著色：草坡是草皮而非林床。落葉色乘 `1 − grassland`，泥土斜坡比照空地壓低。近景（60 m 內）保留有貼圖的草皮／土層，草叢之間是深色枯草；25–80 m 起底色混向芒草遠景的橄欖綠到淡金（線性 albedo 0.08/0.09/0.036 → 0.25/0.205/0.12，參考照山坡 R > G），代表遠處的花穗。只用淡金平塗的近景在日照下像一片發白的沙地。遠景開闊色的細節沿用已取樣的草地照片，不為草坡另取箭竹照片。
- 芒草色：林下層的去黃壓暗（R ×0.72）讓淡金花穗變藍灰，草坡主角（`grassland > 1.5`）改用接近中性的色調；花穗貼圖由奶白（241,227,197）改為淡金（206,182,138），逆光的銀白交給引擎的透射。
- Rust 鏡像 `forest_render::zones::grassland`／`ZoneMap::sample` 逐式對應 WGSL，有常數比對測試；`examples/grassland_sites.rs` 用它列出草坡位置與離步道距離，供擺相機。

## 替代方案與取捨

- **在 CPU 地形遮罩（`scatter_masks`）裡挖出草坡**：散佈與地殼自動一致，但要改 `forest-terrain` 的遮罩、場景快取與所有讀遮罩的路徑，且遮罩是 2 m 解析度的整張圖。放在植物帶函數裡只多幾次值噪聲，沿用既有的 `zone_tree_cover` 共用點。
- **只調芒草的物種權重**：不動喬木，芒草仍在樹冠下，畫不出開闊草坡。
- **獨立的草坡紋理／遮罩貼圖**：多一張 GPU 貼圖與烘焙步驟；目前的形狀規則用噪聲就能表達，等需要手繪指定位置再考慮。
- **把草坡當空地（`aux.z` clearing）**：空地有「林下層畫到串流邊緣」的特例（T45），套到大面積草坡會重演高山灌叢帶 +5 ms 的成本。草坡的林下實例照一般像素尺寸淡出，遠處由地形著色接手。

## 量測（T52，2560×1440，`tools/bench.py`，300 幀；基準為 cc9f854，跑兩次估雜訊）

| 視角 | 改前（兩次） | 改後 | terrain pass |
| --- | ---: | ---: | ---: |
| ground | 16.49／16.48 ms | 17.00／17.12 ms | +0.01 ms |
| mid | 14.82／15.13 ms | 15.08／15.34 ms | +0.11 ms |
| aerial | 10.28／10.01 ms | 10.22／10.47 ms | +0.19 ms |

（改後第二欄含向陽／步道規則與近景枯草，terrain pass 取較新一次。）

整幀差異在兩次基準的雜訊（±2–3%）內；可歸因的是 terrain pass 在中遠景多出的草坡著色。ground 視角 15% 像素改變，來自芒草不再長在林冠下與林下物種重抽。

## 已知限制

- 開闊處日照比林下亮很多，自動曝光以林下為準時草坡偏亮。
- 遠處（實例淡出後）草坡只是地形著色，沒有輪廓。

## Amendment (T57, 2026-12-04)

The user judged the grass slope's core mixed with small trees. Two sources, both removed:

- `zone_tree_cover_with` now multiplies by `1 − grassland` (was `1 − 0.92 × grassland`): no lone canopy trees in the core; the edge still thins the forest gradually, and scatter, far canopy colour and the terrain shell stay consistent through the same function.
- `grassland_preference`: woody understorey (`medium_tree` — saplings, shade/suppressed trees, tree ferns, palms — `shrub`, liana/root/epiphyte attachments, juniper, rhododendron) is 0 in the core (was 0.12, shrubs 0.45, juniper/rhododendron 1.0). The forest-edge thicket boost multiplied those back up to ×7. Arrow bamboo, other grasses and rocks stay at 1.

1440p: benchmark views within noise; grass-slope views ±0.15 ms. Comparison `out/t57/grass-compare.jpg`.

### 2026-12-13 箭竹與芒草交界

箭竹在等效海拔 2,225 m 起淡入，與芒草坡上緣重疊。原本林下規則後段把喜光和 26 m 群落覆寫成喜陰、8 m 小叢，密林平均比同帶無樹地更密。保留喜光與 26 m 群落，密度倍率由 3.5 降至 2，步道旁仍矮化。僅調降密度會同時削弱高山草原，因此也沿用既有草坡適性插值，在芒草坡核心給箭竹 ×0.12，讓兩種草在邊緣混生。高山箭竹草原的草坡遮罩為零，沒有這層抑制。普查與測時見 M2 紀錄。
