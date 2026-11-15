# 台灣亞熱帶山林植被資產審計

審計目標依 `docs/look-target.md` 與 `~/Pictures/taiwan_mountain/{009.jpg,20240527_001.jpg,topimg01.jpg}`：高密度闊葉林、圓團狀冠層、鮮亮至深綠的層次，並加入竹、蕨、棕櫚、藤蔓與林下層。三張照片已逐張檢視；`out/audit/tree-contact-01.jpg` 至 `tree-contact-03.jpg` 是 131 個樹資產的點雲縮圖接觸表。

## 審計結果與讀值方式

`out/audit/assets.csv` 有 **525 列、0 個 USDZ 讀取錯誤**，包含 `trees`、`shrubs`、`ferns`、`grass`、`flowers_groundcover`、`dead_wood` 與新增的 `vines`。每個 USDZ 逐檔用 `pxr.Usd.Stage` 開啟、處理後釋放；`zipfile` 也逐檔、逐貼圖開關。程式不保留跨資產幾何，只對目前樹資產保留最多 30,000 個點的縮圖樣本；面數統計逐 mesh 讀 `faceVertexCounts`，展開 Megaplant 時用 `PointInstancer.protoIndices` 的直方圖加權各原型三角形數。

`prototype_face_sum` 是每個 USD mesh 幾何只算一次的面數（與 catalog 的 `catalog_face_sum` 可交叉核對）；`expanded_triangle_count` 則是靜態網格三角形數，或樹幹三角形加各原型按實例分佈展開後的三角形數。尺寸是 X×Y×Z 公尺。`prototype_count` 對靜態 mesh 為 1，對 PointInstancer 為原型關係數；`tree_internal_instance_count` 取 USD 中實際的 proto index 數。

CSV 的 `materials_json` 為每材質列出 base color 檔名、通道、alpha 通道存在與否、覆蓋率及平均 RGB；另外列出獨立 opacity 貼圖與所用通道。覆蓋率是在 128×128 貼圖縮圖上以通道值 **≥128/255** 計算。很多資產的 base color 是 JPG，透明剪裁另由 AoRT PNG 的 R 通道提供；這些會標示為「base color 無 alpha、opacity R mask 可用」，不能把兩者混為一談。平均葉色是可辨識葉材質的 sRGB 平均色，不是打光後的畫面顏色。`suspected_winter` / `suspected_deadwood` 是名稱、貼圖字樣與葉材質顏色的提示值，不是物種學判定。

樹冠欄位將 catalog 的整株尺寸比例與 pxr 點雲縮圖一起檢視；`width_height_ratio` 是點雲水平寬度 / 高度。自動標籤門檻為 `<0.48` 柱狀、`0.48–0.96` 圓團、`≥0.96` 傘狀，照片視覺複核後再用於選材。Megaplant 的點雲顯示實例中心，對枝葉實際填充度只是縮圖估計。

| 子類別 | 數量 | base color 有 alpha | 有效葉片 cutout（base alpha 或 opacity mask） |
| --- | ---: | ---: | ---: |
| trees | 131 | 50 | 81 |
| shrubs | 43 | 12 | 39 |
| ferns | 31 | 0 | 31 |
| grass | 18 | 3 | 15 |
| flowers_groundcover | 143 | 13 | 143 |
| vines | 85 | 0 | 25 |
| dead_wood | 74 | 0 | 0（預期） |

## 推薦選集

### 喬木冠層：四個視覺家族，各取兩個變體

這是目前資料庫內最接近照片的綠葉、帶 cutout、寬冠選集。**生態上並非四種台灣常綠樹**：只有 Japanese Medlar（枇杷）可作亞熱帶常綠闊葉主樹；Goat Willow、Black Alder、Hornbeam 是溫帶樹種，只適合暫時做綠葉輪廓與林冠密度原型。若要求物種也符合台灣常綠林，這份資產庫不足以提供 4–6 種成熟喬木，應補購或取得台灣／東亞常綠樹資產，不能把暫代品當成最終生態組成。

| 家族 / 變體 | 冠形（點雲 W/H） | 原型 / 樹內實例 | 原型面數 → 展開三角形 | 尺寸 X×Y×Z m；材質數 | 葉色與貼圖 alpha / cutout | 選用理由與限制 |
| --- | --- | ---: | ---: | --- | --- | --- |
| `SK_Japanese_Medlar_01_A` | 圓團 (0.937) | 8 / 132 | 174,007 → 1,654,334 | 5.455×4.239×4.875；17 | `T_Japanese_Medlar_01_Foliage_CA_diffA_5198988b1c.png`，base alpha 覆蓋 55.82%；`#646B33` | 最符合常綠闊葉與照片的寬葉形，作主樹。 |
| `SK_Japanese_Medlar_01_C` | 圓團 (0.880) | 8 / 25 | 155,093 → 413,393 | 2.805×3.116×2.432；17 | 同上，55.82%；`#646B33` | 同家族較小冠幅，作幼樹與中層變化。 |
| `SK_Goat_Willow_01_A` | 圓團 (0.887) | 33 / 2,373 | 1,124,018 → 22,292,182 | 8.583×7.174×9.082；65 | `T_Goat_Willow_01_Foliage_CA_diffA_a1c60ae0d1.png`，base alpha 54.27%；`#525432` | 接觸表是濃密圓團冠，適合水線與谷底；柳屬落葉，僅作視覺暫代。 |
| `SK_Goat_Willow_01_C` | 圓團 (0.807) | 17 / 934 | 357,602 → 6,235,644 | 4.523×4.303×5.083；33 | 同上，54.27%；`#545534` | 較小、同樣密實，避免整片樹冠尺寸一致。 |
| `SK_Black_Alder_01_B` | 圓團／偏直立 (0.507) | 3 / 661 | 941,838 → 167,528,073 | 6.695×6.766×11.413；7 | `T_Black_Alder_Foliage_01_CA_diffA_e787beb942.png`，base alpha 70.21%；`#4A5B25` | 深綠冠層可補中景高度；縮圖較錐形，比例低於照片中的球狀冠。 |
| `SK_Black_Alder_01_D` | 圓團／偏直立 (0.505) | 3 / 1,817 | 1,002,950 → 462,908,348 | 9.617×10.111×17.562；7 | 同上，70.21%；`#4A5B25` | 提供高層輪廓，但展開成本高，只稀疏用於背景層；同為落葉樹。 |
| `Tree_Hornbeam_01_A` | 圓團 (0.681) | 7 / 2,130 | 1,714,672 → 429,096,451 | 14.052×14.273×16.561；15 | `T_Hornbeam_01_Foliage_CA_diffA_4c58a88f2e.png`，base alpha 56.78%；`#475505` | 點雲與葉片縮圖濃密、冠幅寬；展開三角形極高，只作少量 hero 樹。 |
| `Tree_Hornbeam_01_C` | 圓團 (0.487，門檻邊緣) | 4 / 379 | 1,013,013 → 68,485,081 | 8.704×9.452×14.383；9 | 同上，56.78%；`#475505` | 較窄的同家族補尺寸；Hornbeam 是溫帶落葉樹，非台灣最終物種。 |

Black Alder 與 Hornbeam 的原型面數很高；點雲看起來合適不代表適合高密度散佈。密集區優先用 Japanese Medlar 與 Goat Willow 的較小變體。樹苗可先用 `SK_Japanese_Medlar_01_C/D`（約 1.9–2.4 m、同一綠葉 alpha 貼圖）維持常綠樹種一致；若需名稱明確的幼苗資產，`SK_European_Beech_Saplings_01_A/C` 有 `T_European_Beech_Foliage_01_CA_diffA_23cf289963.png`（alpha 覆蓋 69.02%，`#49591B`），但它是落葉山毛櫸且點雲較疏，僅能作臨時幼樹。

`Tree_Elder_01_C/D` 另適合矮樹層：兩者圓團冠，尺寸分別 2.090×1.897×2.087 m、1.890×2.247×2.933 m；面數 491,631 / 172,145，展開三角形 20,384,300 / 12,228,300，材質 17 / 15；葉色 `#5F7033`，`T_Elder_01_Foliage_CA_diffA_1f34a73ec4.png` alpha 覆蓋 62.55%。這是小型落葉接骨木，放林下，不計入四個主冠層家族。

### 林下與伴生層

下表每個變體都是 CSV 中的一列；同一家族共享的貼圖遮罩列在「葉色 / mask」。靜態資產原型數為 1、內部實例數為 0。

| 層 / 變體 | 面數 → 展開三角形；尺寸 X×Y×Z m；材質 | 葉色 / mask | 理由 |
| --- | --- | --- | --- |
| **灌木** `Plant_Bilberry_01_A/B` | 17,038→34,671 / 24,198→56,461；0.481×0.472×0.420 / 0.496×0.507×0.435；13 材質 | `#5F691F`；`T_Bilberry_01_CA_diffA_d5f02198e6.png` base alpha 覆蓋 75.28% | 低矮濃綠灌叢，面數比大型 Spindle megaplant 輕。 |
| **灌木** `SM_Elderberry_08/09` | 11,079 / 21,255 三角形；2.299×2.243×1.491 / 2.043×1.952×1.647；各 1 材質 | `#535524`；`T_Elderberry_01_AoRT_chR_cf06c890d6.png` 的 R 通道 mask 覆蓋 35.60% | 較高的灌叢輪廓；溫帶種，作形狀變化。 |
| **蕨** `SM_Fern_01/02` | 1,714 / 1,163 三角形；1.563×1.880×1.032 / 1.667×1.755×0.950；各 1 材質 | `#4E4F23`；base color `T_Fern_01_BC_diff_da43978cf9.jpg` 無 alpha，`T_Fern_01_AoRT_chR_a7500bb5b0.png` R mask 11.95% | 大型展開葉片作近景；在樹蔭下使用，顏色偏暗。 |
| **蕨** `SM_SilverLadyFern_01/02` | 1,758 / 1,526 三角形；1.267×1.210×0.618 / 1.342×1.089×0.570；各 1 材質 | `#625D29`；`T_SilverLadyFern_01_BC_diff_af743bdde0.jpg` 無 alpha，`T_SilverLadyFern_01_AoRT_chR_bc23b6bf02.png` R mask 13.81% | 冠形較低，與大型 Fern 交錯。 |
| **高草** `SM_GrassTall_00A/01A` | 1,904 / 1,776 三角形；0.793×0.627×0.662 / 0.715×0.792×0.704；各 1 材質 | `#41421B`；`T_LS_GrassTall_00A_BaseColor_diffA_50f9f582cb.png` 本身有 alpha，覆蓋 7.45% | 草叢剪影清楚、直接用 base alpha；用於林緣與崩塌空地。 |
| **竹** `Tree_Giant_Bamboo_01_A/C` | 30,762 faces→1,315,209 / 33,583→1,303,446 三角形；4.992×4.616×14.347 / 4.462×5.512×17.143；各 7 材質；3 原型、254 / 244 內部實例 | `#545B2B`；`T_Giant_Bamboo_01_Foliage_CA_diffA_26ba3ed959.png` base alpha 60.31% | 保留高直竹叢作台灣山林辨識層，不當作闊葉冠層。 |
| **姑婆芋** `SM_Taro_03/05` | 1,142 / 1,830 三角形；1.636×1.240×1.065 / 1.295×1.272×1.333；各 1 材質 | `#586009`；`T_Taro_01_BC_diff_05c909678e.jpg` 無 alpha，`T_Taro_01_AoRT_chR_f2effd132b.png` R mask 47.72% | 大葉、寬葉剪影貼近林下濕潤區。 |
| **野薑** `SM_JungleGinger_01/07` | 3,214 / 2,805 三角形；0.634×0.702×1.884 / 0.793×0.559×1.723；各 1 材質 | `#9B954C`；`T_JungleGinger_01_BC_diff_00a7c5d9e5.jpg` 無 alpha，`T_JungleGinger_01_AoRT_chR_94f7b39372.png` R mask 19.61% | 直立寬葉作濕潤林下層；平均色偏黃綠，少量混用。 |
| **棕櫚** `SM_ArecaPalm_01/02` | 2,539 / 2,685 三角形；1.785×2.000×1.420 / 2.551×1.836×2.514；各 1 材質 | `#62660E`；`T_ArecaPalm_01_BC_diff_6b7b1344ba.jpg` 無 alpha，`T_ArecaPalm_01_AoRT_chR_0f3cb115c4.png` R mask 11.46% | 小型羽狀棕櫚作林緣與局部點綴，不要均勻鋪滿山坡。 |
| **藤蔓** `SM_EnglishIvy_01`、`SM_Ivy_10` | 2,926 / 80,173 三角形；0.971×0.092×0.662 / 0.847×0.577×1.431；各 1 材質 | `#7B7D4C`、`#5B5935`；base color 為 JPG，`T_EnglishIvy_01_AoRT_chR_8f4e029998.png` R mask 21.33% / `T_Ivy_01_AoRT_chR_8d5d6156fa.png` R mask 22.85% | 可作樹幹與岩面附生層；資產是常春藤外觀，不是台灣原生藤種。 |
| **枯木** `SM_DeadTree_00A` | 104,481 三角形；8.482×8.931×11.134；2 材質 | 非葉片資產，無 cutout 要求 | 枯立木作稀疏剪影，避免變成大面積枯林。 |
| **倒木 / 樹根** `SM_LargeFallenTree_01`、`SM_MossyForestRoots_01` | 25,493 / 30,882 三角形；3.545×0.739×0.309 / 3.031×3.022×0.222；各 1 材質 | 非葉片資產 | 放溪溝、崩塌邊緣與少量林床，不作一般地被。 |

資料庫沒有名稱或形狀可確認為筆筒樹 / Cyathea 的樹蕨資產。`SM_GrassTree_*` 是草樹型 rosette，不是樹蕨；可以做少量特殊輪廓，不能替代台灣樹蕨。

## 明確排除與注意事項

- `SM_EuropeanHornbeam_Forest_*` 與 `SM_EuropeanHornbeam_Sapling/Seedling_*`：USD 材質連到 `T_EuropeanHornbeam_TwoSided_Winter_Albedo...jpg` 等 Winter JPG，base color 沒 alpha，也沒有可用 opacity cutout；`suspected_winter=true`。不符合帶葉要求。
- `Tree_Black_Poplar_01_A-D` 與 `Tree_Silver_Birch_01_A-D`：全部點雲柱狀（W/H 約 0.15–0.45），不符合照片圓團樹冠。即使有葉片 alpha，展開後約 17.8M–136.3M 三角形；不選作密集主冠層。
- `SM_DistantTree_01/02`：只有 16 / 12 三角形的遠景卡片，即 impostor，不作近中景植被。
- `SM_Tree_L/M/S`（Rural Australia）：接觸表輪廓雖然寬圓，但 base color 貼圖平均偏灰褐（如 `SM_Tree_M_01` 為 `#9A8978`），葉材質沒有可用 cutout；不符合飽滿綠葉的照片與 alpha 條件。
- `SK_Black_Alder`、`SK_Goat_Willow`、`Tree_Hornbeam`、Beech saplings、Elder 等是溫帶落葉種；即使目前貼圖是帶葉綠色，也只建議做畫面原型。嚴格的台灣常綠林需要補充常綠闊葉物種。
- `vines` 中只有 25/85 個資產有 base alpha 或 opacity mask；例如 `SM_IvyForTrees_*` 沒有可辨識的葉材質貼圖，不推薦。挑選時看 CSV 的 `leaf_cutout_material_count` 與材質明細。
- `dead_wood` 的 74 個資產不應要求葉片 alpha；依尺寸與枯木名稱使用少量倒木、根系與枯立木即可。

重跑完整審計（需 Python 3、Pillow、USD `pxr`）：

```sh
tools/capped 8 -- python3 tools/audit_assets.py
```

## T7 逐筆貼圖目視複核（2026-11-15；取代上面的推薦選集）

已先用看圖工具看 `in_forest.JPG`、`out/wrap/ground.jpg` 與三張山景照片。
舊的點雲與平均色只能用來篩選，不能作視覺驗收。這輪把原 manifest 每筆都由
`tools/preview_lods.py --endpoints` 光柵化實際 BC7 base color / alpha，LOD0 與
runtime 最粗 LOD 並排，逐筆目視。**每筆圖**為 `out/t7-assets/<id>.jpg`；
四張索引表 `contact-01.jpg`～`contact-04.jpg`。JSON 保留原生高度、像素覆蓋及粗 LOD 葉片邊長。
不以覆蓋率相近等同於形狀合格；以下淘汰判斷以圖為準。

### 原選集全部 30 筆

| ID | 判定與原因 |
| --- | --- |
| `japanese_medlar_a` | 移除：原生僅 4.87 m；最粗葉片成尖刺，放大後更明顯，不再當主冠層。 |
| `japanese_medlar_c` | 移除：原生僅 2.43 m；低矮分枝與大星狀葉卡，不適合作成熟樹或近景幼樹。 |
| `goat_willow_b` | 移除：多幹灌叢、枝下高低；粗 LOD 三角尖刺。 |
| `goat_willow_c` | 移除：灌叢尺度，粗 LOD 碎裂尖葉卡；不再放大。 |
| `black_alder_b` | 移除：LOD0 帶綠葉，粗 LOD 成巨大扁三角葉卡。 |
| `black_alder_d` | 移除：LOD0 帶綠葉，粗 LOD 成巨大星形，最大葉片三角邊 7.99 m。 |
| `hornbeam_a` | 移除：粗 LOD 一大片尖角葉卡；不以密集樹冠掩飾。 |
| `hornbeam_c` | 移除：細直幹與枝下高最接近目標，但粗 LOD 碎片尖葉，未通過。 |
| `beech_sapling_a` | 移除：粗 LOD 大葉卡、分裂三角形，輪廓不像小葉樹苗。 |
| `giant_bamboo_a` | 保留：直竹幹、窄葉片的竹叢輪廓可辨；局部使用，不代替闊葉冠層。 |
| `giant_bamboo_c` | 保留：與 A 混合竹叢；長葉卡仍限制近看品質，不放大。 |
| `areca_palm_01` | 保留並改為 understory：僅 1.42 m，羽葉輪廓完整，不當喬木。 |
| `areca_palm_02` | 保留並改為 understory：2.51 m 羽葉棕櫚，只少量點綴。 |
| `bilberry_a` | 移除：粗 LOD 葉片碎裂、果實顯眼；低灌木也不採用。 |
| `bilberry_b` | 移除：粗 LOD 細碎三角葉卡、果實與稀疏枝條。 |
| `elderberry_08` | 移除：紅果／花點及粗 LOD 角葉搶眼，和濃綠林下不搭。 |
| `elderberry_09` | 移除：紅果團尤其顯眼、葉片粗化，不採用。 |
| `fern_01` | 保留：原生 1.03 m、細羽葉完整；有局部褐色老葉，降低比重。 |
| `silver_lady_fern_01` | 移除：整株偏黃褐，不用調色硬救。 |
| `grass_tall_00a` | 移除：稀疏暗色乾草束，正是原畫面的孤立深色草簇。 |
| `grass_tall_01a` | 移除：稀疏暗色高草束，不適合濕潤閉合林床。 |
| `taro_03` | 移除：有顯眼黃色垂葉；改用葉片健康的 taro_05。 |
| `taro_05` | 保留：原生 1.33 m，綠色大葉完整；濕地小群，不放大到遮滿鏡頭。 |
| `jungle_ginger_01` | 移除：根部與下半部大量枯黃葉，疏長莖，非健康濃綠群落。 |
| `jungle_ginger_07` | 移除：大量下垂枯黃葉，原畫面黃綠直線感明顯。 |
| `english_ivy_01` | 移除：薄片且偏白斑葉，缺附著面；一般散佈會懸空。 |
| `ivy_10` | 移除：垂直附著藤片，需要宿主幹／岩面，不能一般貼地散佈；粗 LOD 碎葉。 |
| `dead_tree_00a` | 移除：枯立木本身完整，但 11 m 冬季枝冠不屬本次林床選集；不混入 groundcover。 |
| `large_fallen_tree_01` | 移除：掃描帶土裙邊，灰白板狀倒木；改用較小、獨立的褐色枯枝。 |
| `mossy_forest_roots_01` | 移除：扁圓土餅、看不出清楚根系；散佈會出現圓盤邊緣。 |

### 新增候選複核

第一輪 13 筆：`out/t7-assets/candidates/<id>.jpg`；第二輪 11 筆：
`out/t7-assets/candidates2/<id>.jpg`（白樺另見 `out/t7-assets/silver_birch_a.jpg`）；
枯枝：`out/t7-assets/branches/old_branch_01.jpg`。均為含貼圖 LOD0／最粗 LOD，非點雲。

| 候選 | 判定與原因 |
| --- | --- |
| `fern_04`, `fern_05`, `fern_06` | 採用：0.66–0.91 m 高、1.59–2.02 m 寬；細羽葉、深綠主體，適合重疊成片；少量自然褐色老葉。 |
| `beech_fern_05` | 採用：0.217 m 高、0.49 m 寬，鮮綠且羽片清晰；原生尺度鋪低層，不再放大 2.6 倍。 |
| `money_04`, `money_05` | 採用：0.11 / 0.10 m 高、約 0.38 / 0.24 m 寬的匍匐綠葉草本，無搶眼花朵，粗 LOD 無大尖角。MoneyPlant 僅作外觀暫代，未宣稱台灣原生物種。 |
| `old_branch_01` | 採用：0.97×0.25×0.21 m 褐色獨立枯枝，粗 LOD 保形；少量散佈。 |
| `fern_02` | 淘汰：褐色乾枯葉占比太高，輪廓疏。 |
| `silver_lady_fern_02`, `silver_lady_fern_03` | 淘汰：黃褐老葉多；03 幾乎只剩稀薄乾葉。 |
| `groundcover_01`, `groundcover_06` | 淘汰：蓮座狀且帶顯眼褐色爛葉，不像照片的濃綠林下。 |
| `clover_02` | 淘汰：淺黃白花點突出、植株稀疏，像草坪而非森林。 |
| `arrowhead_01` | 淘汰：白脈斑葉太醒目，觀葉盆栽感強。 |
| `moss_01` | 淘汰：直立 0.16 m 淡黃枝狀卡片，不是貼地苔毯；苔由 ground 材質表現。 |
| `dead_leaves_01`, `dead_leaves_12` | 淘汰：散落綠黃圓葉，重現「浮萍綠點」毛病，不能當紅褐濕落葉。等待另一資產端的 generated litter cards。 |
| `scatter_02_i` | 淘汰：淡白尤加利葉三角卡，顏色與形狀都不搭。 |
| `ginger_06`, `ginger_08`, `ginger_09` | 淘汰：大量枯黃垂葉；08 上部雖綠，下部仍太黃。庫中沒有通過本輪的健康野薑。 |
| `taro_07` | 淘汰：整株枯黃破葉。 |
| `lily_03` | 淘汰：葉尖褐斑／枯黃顯眼，使用健康綠色 money variants。 |
| `wood_anemone_a` | 淘汰：白花主體明顯、溫帶林地花卉感，非本次無花濃綠地被。 |

### 細高直幹：最接近的三個，皆未入正式選集

沒有找到同時符合細直幹、高枝下高、綠色帶葉與合格粗 LOD 的成熟闊葉喬木；
因此本輪**不補造假喬木**。`Tree_Giant_Bamboo` 可提供竹幹層，不可補成闊葉森林。
樹幹與樹冠分開縮放也不能修復粗 LOD 葉卡；沒有對 USD 做此失真處理。

| 候選 | 接近處 | 尚缺之處／不採用原因 |
| --- | --- | --- |
| `Tree_Hornbeam_01_C` | 14.38 m，單直幹、下部較乾淨；原 manifest 中枝下高最接近。 | 粗 LOD 巨大碎裂葉卡（最大三角邊 3.55 m），溫帶落葉種；不可僅憑幹形保留。 |
| `Tree_Silver_Birch_01_A` | 原生 15.65 m，細直單幹與疏透樹冠。 | 白樺樹皮、柱狀溫帶林相，非照片斑駁深色闊葉幹；另烘焙並目視確認。 |
| `SM_EuropeanHornbeam_Forest_05` | 12.88 m，單幹、下段少枝，幹冠比例接近林內樹。 | 貼圖褐灰冬季色、無有效 cutout，粗 LOD 又呈三角片；正式淘汰。 |

另看 `tree_black_poplar_a/b` 與 `hornbeam_forest_01/02` 的貼圖圖：黑楊柱狀、
26–33 m 太高且粗 LOD 尖片；Forest 01/02 同為褐灰冬季卡片，不列前三。

### 散佈契約

正式逐筆散佈層、密度、成群半徑與原生尺度限制同步寫在 `docs/tasks/STATUS.md`。
密度是「成片區內」的建議株 / m²，各物種不同群落遮罩不能直接全相加鋪滿整座山。
renderer 現有 `density_per_m2` 實際作 species 權重，另有 layer target / capacity；
若僅換 manifest，不能保證 70% 像素覆蓋率。這項視覺驗收由 B 軌的散佈與小徑接線完成。

### Generated cards 最終補齊（15 筆正式選集）

另一資產端交付 `assets/ground-cards.toml` 的兩張圖，先看 RGBA 原圖，再以 USD→baker→BC7
實際光柵化逐張目視：`out/t7-assets/cards/generated_{litter,herb}_card.jpg`。
紅褐落葉有細枝、破孔與自然枯葉色，無綠色浮萍點；小草本為低矮完整綠葉、夾小蕨，
無紅花或巨大尖角。兩者皆 32 三角形，LOD0 就是最粗 LOD，alpha 剪裁輪廓乾淨；
原圖邊緣的彩色低 alpha 雜點未在 cutoff 後的實際 BC7 預覽形成顯眼邊框。
採用 `generated_litter_card`（0.48 m 寬）與 `generated_herb_card`（0.4 m 寬），
散佈層、成片密度及群聚係數已寫在 STATUS。卡片幾何是微起伏貼地網格，不能當直立植物。

正式 manifest 的外部 `library_root` 不變，本地卡片 source 用
`../../rust-forest/assets/ground/cards/*.usdz`（相對於 `~/projects/game_assets/unreal-usd`）
連回本 repo；原檔和 USDZ 由 ground 資產端管理。本輪不改它的 package 腳本。

### 最終驗證／效能

15 筆 `forest-bake inspect` 全過、4 筆 tree-kind `.fvox` 經 voxelize 驗證 hash 與非空；
12 + 11 個資產／baker 測試、fmt、clippy -D warnings 全過。新選集 fasset
241.08 MiB（舊 923.08 MiB）。同執行檔／ground 路徑／1440p／120 幀／固定時間，
GPU 16.2410→13.7619 ms。逐 pass 表與可重跑命令見 STATUS，圖已送 Discord。

已目視 `reference-before-after.jpg`：地面落葉與低層植被改善，但刪除不合格喬木後成了
竹林，並沒有補出照片的常綠闊葉森林；這是本輪最明顯的剩餘缺陷。竹只能局部成叢，
renderer 需避免 tree layer 正規化把稀疏竹權重鋪滿所有樹位。沒有合格資產時，
仍不把不合格的巨葉卡喬木補回 manifest。地被 ≥70% 與整體 T7 四項毛病均非第一眼
破綻的驗收尚未成立；本段記錄是 A2–5 資產交付，不等於 B 軌畫面驗收。

## T8 程序化常綠闊葉喬木（2026-11-15）

T7 資產驗收已由使用者通過。本輪依 T8 生成新的成熟樹冠，不把先前淘汰的巨葉卡灌木補回去。
已重新看 `in_forest.JPG`、`topimg01.jpg`、`20240527_001.jpg`：乾淨細直高幹、頂部圓團／傘冠、
多個相互重疊的次級葉團。這是樟科／殼斗科觀感的程序化視覺原型，未宣稱特定台灣原生物種。

`tools/gen_tree.py` 固定種子，廣義圓柱三次曲線掃掠、根部輕微膨大、依分枝數分配管徑；
主枝／次枝／末梢枝連接到重疊橢球冠包絡內。葉簇為 3 片微彎交叉卡片，每片原生邊長 0.5 m、
實例縮放 0.88–1.12；只映一格 2×2 atlas，小葉本身約 6–12 cm，原型去除完全透明的三角形。
葉色以成熟深綠為主，約 13% 新葉。PointInstancer 保留 8 原型、2,880–3,456 葉簇，
未把 100 萬面級植株展開成 CPU 物件。USD 為 Z-up、公尺，原點在幹基，樹皮 U=0.5 m、V=1 m 平鋪。

### 固定種子／原生尺度

| ID | 幹高 m | 胸徑 cm | 枝下高 m | 葉簇實例 | LOD0 展開三角形 |
| --- | ---: | ---: | ---: | ---: | ---: |
| `taiwan_competitive_01` | 20.30 | 18.7 | 13.40 | 2,880 | 569,264 |
| `taiwan_competitive_02` | 20.20 | 19.7 | 13.33 | 2,880 | 571,448 |
| `taiwan_competitive_03` | 20.23 | 18.1 | 13.36 | 2,880 | 571,667 |
| `taiwan_dominant_01` | 18.82 | 31.3 | 10.35 | 3,456 | 681,563 |
| `taiwan_dominant_02` | 19.10 | 31.3 | 10.51 | 3,456 | 681,695 |
| `taiwan_dominant_03` | 19.06 | 32.1 | 10.48 | 3,456 | 682,439 |
| `taiwan_subcanopy_01` | 13.02 | 15.2 | 7.42 | 2,912 | 574,431 |
| `taiwan_subcanopy_02` | 12.70 | 14.8 | 7.24 | 2,912 | 575,049 |
| `taiwan_subcanopy_03` | 13.03 | 14.7 | 7.42 | 2,912 | 576,588 |
| `taiwan_tree_fern_01` | 3.31 | 22.5 | 3.31 | 31 | 698,472 |
| `taiwan_tree_fern_02` | 4.14 | 25.0 | 4.14 | 31 | 699,156 |

樹蕨的「幹高」是羽葉基部高度，完整含冠高度另由烘焙 bounds 檢查；兩棵各 31 片放射狀羽葉（22 成年、9 幼葉），
單原型沿主軸彎曲，葉尖下垂；樹蕨不套闊葉樹的高枝下高／上千葉簇要求。

### 粗 LOD 不能再是碎紙

第一輪沿用舊 baker：原型 LOD 把卡片壓成長條，再隨機取細分三角片並擴面，粗階段變成碎紙。
即使三向像素覆蓋通過，也未通過目視。已修正：產生器在 USD 中附
`forest:leafCardPoints` / `forest:leafCardUVs`，抽取器保留原始完整四邊形；whole-tree LOD
按空間順序取**完整卡片的兩個三角形**，保住完整小枝圖集 UV，並為葉冠預留低階面數。
舊資產沒有此 metadata，保持一般有界 seed 流程。runtime 格式與 renderer API 未改。

檢查 CPU loader 後確認 `1-v` 是正確的：runtime 在進 WGSL 前已翻 V。B 先前只看 WGSL 而錯改，現已撤回，並加不對稱紅／藍測試。A 的 top-left atlas 轉成標準 USD V 向上，normal Y 也轉換。
這會影響校準工具 hash，因此正式選集全部重烘。Rust 回歸測試驗證 1800 面枝幹不吃光 2k 樹預算，
並驗證每張被保留的卡片仍有完整成對 UV；USD 測試驗證卡片座標與 UV 跨抽取邊界不丟失。

### 目視迭代

- `out/t8/prototype-lods.jpg`：純色初版，樹形可用但粗卡片膨大。
- `dominant-review.jpg`：帶貼圖初版，仍為三角碎紙，淘汰。
- `dominant-cards-review.jpg`：完整卡片修正後，粗階保住葉簇輪廓。
- `out/t8/review/taiwan_*.jpg`：所有 9 棵喬木逐張看過，側視／俯視／仰視各含 LOD0、約 6k、約 2k。
  高幹、次級冠團與密實輪廓均合格；dominant 02 有少數自然冠內孔隙，未形成空心冠。
- 樹蕨第一輪幹基呈瓶形、羽葉太平，退回修改為均勻褐色直幹與下垂羽葉，另看最終預覽後定案。

最粗完整葉簇卡會有覆蓋率擴面，**不可把粗卡幾何最大三角邊誤當實際單片葉長**：
一張卡內有 8–20 片葉；本輪目標是粗 LOD 仍為連續冠團、無巨大裸三角碎片。
原生卡片 side=0.5 m；若未來要求每個遠階三角形也 ≤0.6 m，需要提高低階幾何預算或提早交接 voxel，
本輪沒有暗中把 2k 預算提高，也沒有宣稱通過該不同的數值門檻。

### 竹只作本地小叢

`gen_tree.py --bamboo-groves` 從 catalog 精確選 T7 已驗收的竹 A/C，保持 USD 內部 PointInstancer，
各組成 5 根相距約 0.6–1.5 m 的小叢，輸出 `taiwan_bamboo_grove_a/c.usdz`。
正式 manifest 移除單根 `giant_bamboo_a/c`，改以兩個低權重竹叢與九個闊葉主樹競爭；
不需要修改 renderer，就能避免每次抽到竹都只是孤立單根。這兩筆不是新生成的闊葉樹，
原始竹貼圖仍來自已審計的庫內 USD，複製到 `assets/trees/bamboo-textures/` 並封入 USDZ。


### T8 最終定案與證據

已依 A 第二輪退件修整冠團重疊、管徑、樹蕨冠心／葉柄痕／暖褐莖；九棵喬木最粗各 2k、兩樹蕨 538／576 面，逐型三視角目視通過。正式樹圖 `out/t8/review-release/`；竹圖以 `out/t8/groves-final/` 為準，五竿竹最粗約 20k、舊庫補償葉邊限 1 m，已移除巨片。原生卡片 0.5 m，粗階可擴面，未宣稱所有粗卡幾何邊 ≤0.6 m。

26 筆全量 bake／inspect、13 套自足 USDZ／hash／原生尺寸／展開面數、15 個 voxel sidecar 通過（`out/t8/validation.json`）；24 Rust + 9 Python tests、fmt／clippy 通過。逐筆完整含冠高度、層、密度、縮放 0.85–1.2 與群聚建議見 STATUS 最末節。場景 `out/t8/scene-comparison.jpg` 已目視：闊葉冠層取代全域竹。相同執行檔 1440p 預設 ground 14.821→44.021、mid 15.842→77.097、aerial 10.650→32.341 ms，效能退步未解，逐 pass 交接 Fable；不以資產驗收宣稱 renderer 預算通過。


## T8 首腦退件後的資產修整（2026-11-15）

使用者指出原場景像白楊人工林、棒棒糖冠與中層空缺。舊 T8 首輪通過的是管線與方向，不能沿用它作最終外觀結論。本輪新 imagegen 樹皮保留原圖與 prompt，衍生色階以線性平均亮度 0.090／0.128／0.174 校準，增加深縱紋、綠苔與白灰地衣；A 原始貼圖不覆寫。

原九棵成熟木以 DBH 8–40 cm、不同幹傾斜／S 彎、部分附生蕨與細藤拉開變體。優勢木冠幅約 10–12 m、冠厚約幹高 40%、多個重疊橢球成傘冠；競爭／中層木也增寬冠。另新增各三棵 suppressed／shade_tree／sapling，分別供細幹小稀冠的被壓木、1 m 起分枝的 3–6 m 林下木、大灌木與低樹苗使用。

成本自查不偽造小 error：修整前固定 mid 的九個闊葉提交面數全是 2,000 倍數，已在最粗；主視角共 130.63M 植被面。近原型細分可減少，遠處大量 2k 樹仍須 renderer 遠階與剔除處理。`tools/audit_tree_lods.py` 串流讀表，給出各級展開／唯一面數、真實 error 與像素高度估計；實測與建議切換表見 STATUS 本輪最終節。
