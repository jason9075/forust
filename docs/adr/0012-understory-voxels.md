# 0012 林下植物的遠景 voxel

狀態：採納（2026-12-04，T53；使用者選定「逐株 voxel」而非聚合體積）。

## 問題

林下層實例依投影像素淡出（高林下 32–84 px、地被 34–92 px）。1440p 下 2 m 灌叢約 50–140 m 就消失，之後只剩地形著色；M5 的 voxel 只給喬木。結果是遠處林下、尤其開闊芒草坡（ADR 0011）看起來是裸地。把像素門檻減半讓網格畫更遠，ground 視角 +4.4 ms，不可行。

## 決定

- **烘焙**：`forest-bake` 對林下層（`layer = understory`）的 fern / shrub / grass / groundcover 種類，高度 ≥ 0.8 m 且密度 ≤ 0.4 /m² 者也輸出 `.fvox`（ADR 0004 格式不變）。密度上限排除箭竹這類密毯（遠處由地形箭竹照片負責）。喬木的 voxel 不變。
- **顏色**：v1 voxel 只存材質 base-color factor，林下植物大多是白色 factor，結果全是預設樹冠綠，芒草遠看不是淡金。林下 voxel 改乘「該材質 base-color 貼圖在不透明 texel 上的線性平均色」，取自抽取器的中間 PNG（`baked/.intermediate/<id>/`）。只用在林下：喬木遠景色與地形樹冠殼（ADR 0005）維持一致，不動。
- **執行期**：`Voxels::load` 也載入林下層的 `.fvox`（原本 understory 的 medium_tree 早有 `.fvox` 但沒載入）。有 volume 的林下實例：
  - 實例保留到網格門檻的 `UNDERSTORY_VOXEL_PX_SCALE = 0.5` 倍像素，且不超過 `UNDERSTORY_VOXEL_MAX = 300 m`（依 rank 錯開在 240–300 m 淡出）。
  - 網格在原本淡出的地方（同一條 rank 錯開的像素坡道）把畫面交給 volume：剔除時網格份額 = 原像素覆蓋率，份額 0 只畫 volume，0–1 兩者都畫，以既有的 representation noise 互補抖動（與喬木同機制，`temporal_coverage` 的 geometry 抖動不再限喬木，林下連木質一起交棒）。
  - volume 的覆蓋率 = 交棒份額 × 實例遠端覆蓋率，在半解析度 voxel resolve 抖動。
  - 串流半徑（`radius_for`）對有 volume 的物種放大到新門檻，上限 300 m。
- `CullViewGpu` / WGSL `CullView` 末尾新增 `understory_voxel: vec4`（x 門檻倍數、y 最遠距離），偏移測試涵蓋。

## 替代方案與取捨

- **聚合林下體積**（相機周圍的 2.5D 體積貼圖，GPU 依散佈規則估每格高度／密度／色，ray-march 一層 0–3 m）：涵蓋地被、成本固定，但是全新管線、沒有單株輪廓、和實例淡出對齊較難。使用者選了逐株。
- **地形彩繪替身／林下殼**（類 ADR 0005）：便宜，但無輪廓或要動 terrain prepass 的不變量。
- **單純降低像素門檻**：ground +4.4 ms。
- 逐株 voxel 的成本隨實例數成長；用 0.5 倍門檻與 300 m 上限控制。低矮地被（< 0.8 m）與密毯仍只靠地形著色。

## 量測（2560×1440，`tools/bench.py`，對照 T52 完成後）

| 視角 | 改前 | 改後 | 備註 |
| --- | ---: | ---: | --- |
| ground | 17.12 ms | 17.06 ms | voxel pass +0.36 ms |
| mid | 15.34 ms | 15.01 ms | 林冠遮住林下，幾乎無差 |
| aerial | 10.47 ms | 10.24 ms | |
| 芒草坡遠景（base 900，pos 4390,4560,680） | 13.96 ms | 14.51 ms | 200–300 m 的裸坡長出芒草 |

整幀差異在雜訊（±2–3%）內。對照圖 `out/t53/cmp-far2.jpg`。

## 已知限制

- 300 m 外仍是地形著色；芒草坡的地形遠景色（淡金灰）與 voxel 的花穗色不完全一致，交界可見。
- voxel 色是材質平均，不分貼圖內的部位（同一張貼圖裡的花穗與莖混色）。
- voxel 著色沿用喬木的樹冠光照（自遮蔽橢球、穿透），林下在林冠陰影下靠 CSM。
