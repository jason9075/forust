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
