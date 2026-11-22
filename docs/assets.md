# 植被資產

引擎只讀 OpenUSD。資產皆為內部部門檔案，可自由使用；因體積大（資產庫約 10.5 GB），資產與烘焙產物留在 repo 外，以路徑引用。主要來源：

`~/projects/game_assets/unreal-usd/`（`README.md` 說明轉檔規則，`catalog.json` 是每個資產的機器可讀索引）

- 每個資產是自足的 `.usdz`：幾何 + `UsdPreviewSurface` + 貼圖（最長邊 2048 px，OpenGL 法線）。
- `metersPerUnit = 1`、`upAxis = Z`、右手座標。
- `catalog.json` 的欄位：`name`、`file`、`subcategory`、`kind`（`mesh` / `megaplant`）、`library`、`faces`、`instances`、`size_m`、`mesh_mode`、`textured`。挑選資產時直接查詢它，不要掃描目錄。

## 依用途分類

### Hero 樹：測試 cluster LOD（M4）

`kind = megaplant`：樹幹是網格，枝葉以 `UsdGeom.PointInstancer` 實例化（`instances` 欄位是實例數）。`catalog.json` 的 `faces` 是**原型各計一次**的面數；展開所有實例後大得多（實測 `Tree_Black_Poplar_01_A`：13 個原型、1,872 個實例，展開約 1.13 億三角形），遠超「每棵數百萬面」的量級。烘焙保留「枝葉原型 + 實例」兩層結構，絕不能在 CPU 端展開整棵樹；遠距離用整棵合併簡化的 LOD。

| 物種 | 變體 | 面數 | 高度 |
| --- | ---: | --- | --- |
| `Tree_Black_Poplar` 黑楊 | 4 | 0.88–1.24M | 18–33 m |
| `Black_Alder` 黑赤楊 | 4 | 0.87–1.03M | 11–18 m |
| `Tree_Hornbeam` 鵝耳櫪 | 4 | 0.86–1.71M | 12–17 m |
| `Tree_Silver_Birch` 白樺 | 4 | 1.0–1.5M | 8–16 m |
| `Goat_Willow` 黃花柳 | 4 | 0.36–1.12M | 3–9 m |
| `Tree_Dead_Pine` 枯松 | 5 | 0.09–0.30M | 8–24 m |
| `Tree_Giant_Bamboo` 巨竹 | 4 | ~31–34k | 14–20 m |
| `Tree_Baltic_Pine_Sapling` 松苗 | 4 | 47–83k | 1–4 m |
| `Tree_European_Aspen_Sapling`、`Norway_Maple_Saplings`、`European_Beech_Saplings` | 各 4 | 7–90k | 1–4 m |
| `Tree_Elder` 接骨木 | 4 | 0.17–2.1M | 2–3 m |

### 中模樹：M2 tracer bullet 與大量實例

單一 mesh，沒有 PointInstancer，最容易先接通管線。

| 物種 | 變體 | 面數 | 高度 |
| --- | ---: | --- | --- |
| `EuropeanHornbeam_Forest`（Megascans） | 10 | 8.5k–408k | 5–16 m |
| `EuropeanHornbeam_Field`（Megascans） | 4 | 23–27k | 12–17 m |
| `Tree_L/M/S`（RuralAustralia 尤加利樹） | 6 | 11–32k | 13–29 m |
| `EuropeanHornbeam_Sapling` / `_Seedling` | 8 / 5 | 0.4k–116k | 0.2–2.2 m |

### 林下層

- 灌木（megaplant）：`Spindle`（2–6 m）、`Greasewood`、`Shrub_Huckleberry_Oak`、`Plant_Bilberry`。
- 灌木（mesh）：`Elderberry` ×13。
- 蕨類：`Fern` ×6、`SilverLadyFern` ×7、`BeechFern` ×15（部分變體高達 418k 面，散佈前先檢查 `faces`）。
- 草：`KikuyuGrass` ×12、Normandy `Grass` / `GrassTall` 各 ×3。
- 地被：`Plant_Wood_Anemone`（megaplant）、`DeadLeaves` ×14、`CustomMoss` ×5、`GroundCover` ×8、`YellowArchangel`、`LilyOfTheValley`、`WhiteWindflower`、`CloverVarieties`。
- 地表散佈：`scatter/` 33 個 RuralAustralia 散佈物（落葉、樹皮、小枝）。

### 林床枯木

`dead_wood/`：`DeadTree`（Normandy 10–14 m、~105k 面）、`Log`、`RottenTreeStump`、`TreeStump`、`BirchTreeStump`、`FallenSpruceTree`、`LargeFallenTree`、`OldFallenTree`、`MossyForestRoots`、`ForestRoots`、`OldTreeBranch`、`DryBranches`、`WoodenSticksAndTwigs`。

### 預設排除

- `crops/`、Highway / Shoreline / Bocage 的網格：是特定關卡生成的整塊網格，不是可重複擺放的資產。
- `textured = false` 的 28 個資產（主要是 vines 與地形）。
- `DistantTree`（Maridalen，12–16 面）：本質是遠景 billboard，與「不用 impostor」的方向衝突。
- 純室內盆栽型植物（`JanetCraigDracaena` 等）。注意：畫面目標是台灣亞熱帶山林（`docs/look-target.md`），所以竹（`Tree_Giant_Bamboo`）、`Taro`（姑婆芋）、`JungleGinger`、蕨類、藤蔓（`vines/`）、棕櫚類都是**適用**的；反而柱狀的黑楊、白樺、冬季無葉的 Hornbeam 不符合林相。

## 整張場景（benchmark 候選）

已擺放好大量植被實例的 USD 場景，適合當固定 benchmark 或驗證大規模實例化：

- `~/projects/fly-sim-engine/assets/environments/zmiiniy/environment.usdc`：約 73,011 個 instances，絕大多數是植被；引用外部 `../game_assets/` 的關卡 USD。
- `~/projects/fly-sim-engine/assets/environments/trench/environment.usdc`：同上，戰壕關卡。
- `~/projects/game_assets/bodycam/`（`environment.usdc`、`export/`、`runtime_export/`，說明見其 `README.md`）：上述關卡的植被層來源。
- `~/projects/fly-sim-engine/assets/environments/coast/`、`village/`：程序化生成的場景，植物實例數約 1 萬 / 3.3 萬（見各自的 `*-manifest.json`）。

`~/projects/fly-sim-engine/assets/external/game_assets/*.usda` 只是上述資產庫中 5 個資產的 wrapper，直接用資產庫即可。

## 遠景資料（T32／ADR 0005）

M5 每資產 `.fvox` 維持原格式與烘焙流程。M6 使用執行期地形樹冠殼，不需要額外 sidecar；`forest.fproxy` 的 producer／reader／recipe hash 已退役，舊檔不再載入，不需重烘或轉檔。見 [ADR 0005](adr/0005-m6-terrain-crown-shell.md)。

## 遠中景 spray card（T37／ADR 0008）

`assets/close` 的喬木資產在產生後還要跑 `tools/spray_cards.py`：每個葉原型以 Blender 渲染成整枝 spray card，whole LOD 與中景原型層級改用它，避免葉卡被覆蓋率校正放大。重新產生 USD 後必須重跑；地被層不套用。
