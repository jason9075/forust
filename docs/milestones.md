# Milestones

各 milestone 的截圖路徑與量測數據。每個 agent 只編輯自己的段落。

## M0 / M1

### T1 — 2026-11-14

環境：NVIDIA GeForce RTX 3080 Ti（Vulkan，wgpu 30），2560×1440，headless，release，300 幀（前 30 幀 warm-up 不計），地形為當日 T3 版本（seed 1，2048² @ 1 m）。指令：

```
forest-app --headless --camera <ground|mid|aerial> --size 2560x1440 --frames 300 \
           --out out/m1/<cam>.png --timings out/m1/<cam>.json
```

| pass（GPU ms） | ground | mid | aerial |
|---|---:|---:|---:|
| atmosphere-luts（sky-view / AP LUT、SH） | 0.037 | 0.037 | 0.039 |
| shadow:terrain（4 cascade 合計） | 0.309 | 0.308 | 0.124 |
| terrain | 0.554 | 0.693 | 0.682 |
| sky+atmosphere（天空、AP、高度霧） | 0.079 | 0.084 | 0.082 |
| tonemap | 0.044 | 0.044 | 0.045 |
| **GPU 幀（首 pass 開始到末 pass 結束）** | **1.074** | **1.223** | **1.020** |
| 地形節點（主視角 / 陰影） | 139 / 1026 | 132 / 928 | 95 / 293 |
| 地形三角形（主視角） | 225 k | 227 k | 142 k |

- 截圖：`out/m1/ground.png`、`out/m1/mid.png`、`out/m1/aerial.png`；計時 JSON 同名 `.json`。鳥瞰下地形（含陰影）0.81 ms，符合「≤ ~1 ms」。
- 已親眼檢查三張圖：地平線由 sky-view LUT 與以地平線天空色為霧色的高度霧銜接，地形外鏡像延伸 4 圈（約 10 km 見方）不露邊；額外以低太陽（仰角 10–12°，相機左側）渲染確認山脊陰影投向背光側、無 acne 與漏光；ACES 色調不過曝、不發灰。
- 天空環境光量級（端到端測試）：中景相機處天空輻照度 E(up) ≈ 8.5 k lux（偏藍）、地面日光 ≈ 89 k lux（偏暖），EV100 13.8。
- 視窗模式（`DISPLAY=:0`）實際啟動 8 秒：448 幀、無 panic；標題列顯示 CPU 幀時間與各 pass GPU 毫秒（Fifo 垂直同步 60 fps；低負載下 GPU 降頻，視窗模式的 GPU 毫秒高於 headless，benchmark 以 headless 為準）。
- 已知缺陷：terrain pass 的程序化材質（4 組 fbm）是主要成本，可改烘焙細節貼圖；陰影尚未做 SDSM（鳥瞰時近 cascade 覆蓋空中）；鏡像延伸的外圈地形會重複；尚無 TAA，細節法線在遠處靠 footprint 淡出抑制閃爍。

## M2 / M3

### T4 — 2026-11-14

環境：RTX 3080 Ti（Vulkan，wgpu 30），2560×1440，headless，release，300 幀（前 30 幀暖機），自動曝光已收斂。資產：`out/t4-baked/` + 開發 manifest `out/t4/forest-dev.toml`（見下方「選材」）。指令：

```
tools/capped 10 -- forest-app --headless --camera <cam> --size 2560x1440 --frames 300 \
  --baked out/t4-baked --manifest out/t4/forest-dev.toml --out out/m2/<cam>.png --timings out/m2/<cam>.json [--no-hiz]
```

| GPU ms | ground | ground（Hi-Z 關） | mid | mid（Hi-Z 關） | aerial | aerial（Hi-Z 關） |
|---|---:|---:|---:|---:|---:|---:|
| veg:cull（陰影 + phase 1） | 0.14 | 0.13 | 0.15 | 0.13 | 0.14 | 0.12 |
| shadow:terrain | 0.31 | 0.31 | 0.28 | 0.28 | 0.12 | 0.12 |
| shadow:veg（cascade 0–2） | 2.02 | 2.01 | 1.31 | 1.31 | 0.32 | 0.32 |
| terrain | 0.58 | 0.58 | 0.82 | 0.81 | 0.70 | 0.70 |
| veg:phase1 | 3.90 | — | 5.72 | — | 1.77 | — |
| veg:hiz + veg:cull2 | 0.08 | 0.03 | 0.09 | 0.03 | 0.08 | 0.03 |
| veg:phase2 | 0.01 | 4.79 | 0.00 | 5.61 | 0.00 | 1.77 |
| 其他（大氣、曝光、tonemap） | 0.20 | 0.20 | 0.20 | 0.20 | 0.20 | 0.20 |
| **GPU 幀** | **7.35** | **8.15** | **8.68** | **8.49** | **3.45** | **3.36** |
| 目標 | ≤ 12.5 | | ≤ 10 | | ≤ 10 | |
| 主視角可見實例 | 6,173 | 11,400 | 22,394 | 24,605 | 28,503 | 28,504 |
| 主視角植被三角形 | 12.7 M | 19.8 M | 19.1 M | 19.2 M | 3.7 M | 3.7 M |
| 陰影實例 / 三角形 | 40.3 k / 7.4 M | 同左 | 36.5 k / 4.2 M | 同左 | 20.1 k / 1.0 M | 同左 |

- 截圖：`out/m2/ground.png`、`out/m2/mid.png`、`out/m2/aerial.png`、逆光 `out/m2/ground-backlit.png`（太陽方位 135°、仰角 18°，相機 yaw 160° pitch 22°；7.78 ms）、四合一 `out/m2/overview.png`。Hi-Z 關閉的對照圖為 `*-nohiz.png`。
- 實例 slot 共 262,416 個（樹 64×64 tile × 32、林下 81 × 1024、地被 25 × 1936）；地形全域的樹在啟動時一次生成，林下 / 地被只在相機跨 tile 時重算。CPU 每幀工作量與實例數無關。
- Hi-Z：ground（樹幹與灌叢互相遮擋）主視角三角形 19.8 M → 12.7 M、8.15 → 7.35 ms；mid / aerial 從上方看樹冠，alpha-test 樹冠的深度到處是孔洞，Hi-Z 幾乎剔不掉東西，開 / 關差異在量測誤差內（+0.1–0.2 ms 的 Hi-Z 建構成本）。急轉 150° 的端到端測試（`tests/vegetation_gpu.rs`）與不做遮擋剔除的參考畫面逐像素一致（差異 0 像素）。
- 已親眼看過：ground 有樹幹、樹冠、灌叢、蕨類、草、落葉與穿過樹冠的光斑；mid 俯視空地與林緣；aerial 為連綿樹冠；逆光時樹冠在太陽附近透光發亮。順帶修掉 T1 的鳥瞰天空色帶（sRGB 空間抖動 + sky-view LUT 288×180）與河道白色岩石條紋（改為深色濕泥 / 礫石）。
- 選材：`assets/forest.toml` 的 `EuropeanHornbeam_Forest_*` / 樹苗全是**冬季無葉**版本（貼圖 `TwoSided_Winter_Albedo`，JPG 無 alpha），畫出來是褐色多邊形；megaplant hero 樹與 huckleberry 灌木展開後 0.08–4 億頂點，載入時在配置前排除（等 T2 的 v2 整棵合併 LOD）。因此開發 manifest 暫以 RuralAustralia `SM_Tree_M_01–04 / S_01 / L_01`（帶 alpha 的綠葉、單一 mesh）代替喬木、加 `SM_Elderberry_09` 灌木；尤加利不是溫帶樹種，這是暫代，需要使用者 / T2 決定正式選材。預設路徑（`baked/` + `assets/forest.toml`）同樣可執行（mid 1.5 ms，冬季樹）。
- 已知缺陷：遠景葉片用「卡片重排取前綴 + 放大」的稀疏化等級（只重排已烘焙三角形，不做簡化），應改由 baker 離線產生；地形外圈以樹密度上色代表樹冠，與真實樹冠亮度仍不完全一致（M6 範疇）；尚無 TAA，遠處 alpha-test 葉片靠 baker 的覆蓋率保持 mip 與 Golus 銳化抑制閃爍，只以靜態截圖驗證過。

### T5（進行中）— 2026-11-14

因額度中斷而暫停。畫面目標已改為 `docs/look-target.md`（台灣山林）。目前畫面與 T4 相同，沒有壞掉的部分。WIP 截圖在 `out/t5/wip-{ground,mid,aerial}.png`：2560×1440，dev manifest，120 幀，地形已是 T3 的新版。

| 視角 | GPU 幀 | 主視角植被三角形 |
|---|---:|---:|
| ground | 7.92 ms | 12.4M |
| mid | 9.37 ms | 19.1M |
| aerial | 3.73 ms | 3.7M |

**已完成並啟用（畫面不變）：**
- **G-buffer MRT**：不透明 pass 輸出三個 target：
  - HDR 光照
  - albedo（`Rgba8UnormSrgb`，a = 天空可見度）
  - 八面體法線與 motion vector（`Rgba16Float`）
- **Motion vector**：植被的計算包含風動畫的頂點位移（`wind_pose` 以本幀與上一幀時間各算一次）。
- **新 uniform**：`FrameUniforms` 新增 `unjittered_view_proj`、`prev_view_proj` 與 `taa`（jitter 與上一幀時間），版面配置有測試涵蓋。

**做到一半（未接線、不影響畫面）：**
- **`shaders/gi.wgsl`**：GI shader 已寫完，但尚未編譯驗證，也沒加進 `shaders.rs`。內容包括：
  - visibility bitmask AO 與 SSIL（半解析度：prep → trace → temporal）
  - 全解析度 resolve：深度感知上採樣、contact shadow、多重彈跳 AO，以混合 `src + dst·a` 疊加到 HDR
  - 對應的 Rust 端（`gi.rs`：texture、bind group、pass）還沒寫。
- **環境光**：仍在前向 shader 裡計算（有 `TODO(T5 GI)` 標記）。GI resolve 接上後要從 terrain / veg shader 移除，改在延遲 pass 加。

**下一步（依 look-target 重排優先序）：**
1. **TAA**：
   - Halton jitter：投影矩陣 `z_axis.xy -= jitter`。
   - 解析：Catmull-Rom 取樣歷史、YCoCg variance clipping、Karis luma 權重；歷史要依曝光比例縮放。
   - 天空的重投影以齊次座標計算。
   - 銷利化：tonemap 時套 CAS。
   - hashed alpha：alpha test 的門檻用 IGN × 幀號隨機化。
2. **接上 GI**：建 `gi.rs`，把它排在 opaque 之後、大氣合成之前。
3. **色調**：要飽和黃綠到墨綠，不能灰白。做法：
   - 葉片 albedo 校正到線性 0.05–0.15。
   - 空氣透視改成藍色層次。
   - 近處不加霧。
4. **雲**：程序化積雲天空 + 2D 雲影遮罩，成本 ≤ 0.5 ms。
5. **mid / aerial 樹冠**：
   - 連綿閉合、有體積感：樹冠頂亮、縫隙暗的大尺度遮蔽。
   - 遠處不露地：改進遠景樹冠的地形填色。
   - 每棵樹與每一片的色調變化加大。
6. **林床**：
   - 近處建一層高密度草層。
   - 地形材質用 hex-tiling 貼上真實貼圖。可用的來源：`T_ForestScan_01`、`T_ForestGround_01`、`T_MossyEmbankment_01` 的 atlas，需要裁出 island 內的矩形再做 bounded bombing；`T_LC_GroundSoilExcavated_00A` 本身可平鋪。
   - 資產需先烘到 `out/t5-baked/`。

**已知問題：**
- mid 視角是 9.4 ms，扣掉 TAA / GI / 雲之後只剩約 1.6 ms 預算（目標 ≤ 11 ms），植被主 pass 需要先優化。
- 尤加利樹本身就是灰綠色，與台灣闊葉林不符；hero v2 接上後要換樹種。
- `prev_time` 取的是錄製結束時間，比上一幀 uniform 的時間略晚，motion vector 有些微誤差（TAA 接上時修正）。

## 資產管線

### T2 v1 — 2026-11-14（歷史基線；驗收以以下 v2 為準）

- 交付 `tools/usd_extract.py`、`forest-asset` 的 v1 mmap 契約、`forest-bake bake/inspect`、`assets/forest.toml` 與 `crates/forest-asset/README.md`。選集共 18 筆：兩種 hero 各兩變體、三棵 Hornbeam Forest、苗木、灌木、蕨、草、地被、枯木與樹樁；每筆附散佈層與密度。
- USD 抽取維持 Z-up／公尺，按材質三角化、保留原型與 PointInstancer transform。修正 face-varying normal/UV 使用不同索引卻同值時未焊接的問題；真實 UV 接縫仍保留。烘焙包含 20-byte 頂點、切線符號／風權重、離散 LOD、meshopt CLOD DAG、BC7 base color／ORM、BC5 normal 與保 alpha coverage 的完整 mip 鏈。
- 最低離散 LOD 採整份儲存幾何約 1,800 面的共同預算（按來源面數分攤、每個 mesh 至少一面），使用 UV 權重、permissive collapse 與 prune。`inspect` 依各 mesh 的鏈長 clamp 到最後一級再加總，避免漏掉短鏈的樹葉。CLOD 的共享群組邊界鎖定與離散 LOD 簡化分開。
- 重啟後重新編譯、檢查 Python 語法、重新烘焙全部資產；所有 `.fasset` 逐檔 mmap／驗證／inspect 成功，無 `.fasset.tmp` 殘留。未修改資產庫或 T2 以外的 crate，也未提交 git。

實測指令（release；baker 固定兩個 asset 工作槽，最多同時兩棵 hero；所有子程序繼承整個 scope 的上限）：

```sh
tools/capped 12 -- cargo build --release -p forest-bake
tools/capped 16 -- /usr/bin/time -v target/release/forest-bake bake --manifest assets/forest.toml --out baked/
tools/capped 12 -- target/release/forest-bake inspect baked/tree_black_poplar_a.fasset
tools/capped 12 -- python3 tools/preview_lods.py baked/tree_black_poplar_a.fasset --out out/t2/hero-lods.png
tools/capped 12 -- python3 tools/preview_lods.py baked/hornbeam_forest_01.fasset --out out/t2/hornbeam-lods.png
```

- 全量 **299.95 秒**，產物 **610.23 MiB**。cgroup `memory.peak` **1,304,432,640 bytes（1.215 GiB，含 extractor 子程序與被計帳的檔案快取）**；確認 `memory.max = 17,179,869,184`、`memory.swap.max = 0`。`time -v` 的單程序最大 RSS 為 **595,240 KiB**，與整個 scope 峰值是不同量測。中間 geometry 改用 mmap；runtime reader 也以 mmap slices 提供資料，不從 header count 配置 Vec。
- 增量重跑 **18/18 cached，0.16 秒**。來源 USDZ、manifest entry、extractor／baker／格式原始碼參與 SHA-256；最終資產以暫存檔寫入、sync 後 rename。數據：`out/t2/bake.log`、`bake-memory.json`、`incremental.log`、`inspect-all.txt`、`summary.json`。

下表原始面數取自 catalog；LOD0 是實際抽取的有效三角形（原型只計一次，抽取會略過重複點的退化三角形），兩種口徑可能不同。LOD 欄為從 LOD0 到最末級的完整序列；面數加總包含短鏈 mesh 的最後一級。烘焙秒數包含 pxr 抽取，不包含 Rust 編譯。

| 資產 | 原始 catalog 面數 | LOD 面數（L0 起，原型各計一次） | 叢集 | 貼圖 | MiB | bake 秒 |
|---|---:|---|---:|---:|---:|---:|
| tree_black_poplar_a | 881996 | 863679 → 431837 → 172721 → 68700 → 21293 → 4190 → 1691 | 49405 | 7 | 86.92 | 101.94 |
| tree_black_poplar_b | 1161152 | 1126987 → 563489 → 225388 → 90143 → 27991 → 5523 → 1693 | 45616 | 7 | 89.15 | 96.37 |
| black_alder_a | 1030036 | 1006530 → 503265 → 201261 → 79491 → 24658 → 4799 → 1856 | 24627 | 7 | 65.86 | 52.20 |
| black_alder_b | 941838 | 925004 → 462501 → 184959 → 73969 → 22920 → 4396 → 1869 | 22100 | 7 | 62.03 | 49.38 |
| hornbeam_forest_01 | 12649 | 12649 → 6259 → 2489 → 1773 | 1190 | 7 | 33.13 | 7.14 |
| hornbeam_forest_02 | 29852 | 29852 → 14851 → 5875 → 2359 → 1781 | 2020 | 7 | 34.44 | 7.87 |
| hornbeam_forest_05 | 13871 | 13871 → 6897 → 2736 → 1793 | 1107 | 9 | 43.84 | 9.49 |
| hornbeam_seedling_03 | 1565 | 1565 | 60 | 5 | 21.40 | 4.63 |
| hornbeam_sapling_07 | 23082 | 23082 → 11477 → 4551 → 1813 → 1798 | 934 | 5 | 22.49 | 5.23 |
| huckleberry_oak_shrub_a | 193211 | 189604 → 94801 → 37918 → 15154 → 4667 → 1764 | 5165 | 4 | 24.98 | 26.97 |
| beech_fern_05 | 3757 | 3757 → 1879 → 1799 | 196 | 3 | 16.25 | 5.98 |
| silver_lady_fern_01 | 1758 | 1758 | 43 | 3 | 16.06 | 5.91 |
| grass_00a | 1920 | 1920 → 1800 | 66 | 3 | 16.10 | 4.45 |
| grass_tall_00a | 1904 | 1904 → 1797 | 51 | 3 | 16.10 | 5.74 |
| dead_leaves_01 | 4922 | 4922 → 2461 → 1800 | 245 | 3 | 16.29 | 5.98 |
| wood_anemone_a | 18098 | 17873 → 8934 → 3560 → 1699 | 453 | 4 | 16.83 | 18.04 |
| log_medium | 20415 | 20415 → 10199 → 4069 → 1781 | 551 | 3 | 11.62 | 3.03 |
| rotten_stump_01 | 15891 | 15891 → 7946 → 3177 → 1797 | 422 | 3 | 16.74 | 4.85 |

- 已親眼檢查 `out/t2/hero-lods.png`（黑楊 A，LOD0／3／6）及 `out/t2/hornbeam-lods.png`（Hornbeam Forest 01，LOD0／1／3）。CPU 預覽直接讀烘焙檔的量化 position／UV 與 BC7 mip0，逐像素 UV 取樣、alpha test、深度測試，渲染全部 PointInstancer 實例，不抽樣幾何、不在記憶體展開整棵樹。三張 panel 都保留樹形與葉片，未見 UV 錯位。PNG 是無光照材質檢查，未更動 GPU 渲染路徑。
- 黑楊 A 展開面數：**113,651,199 → 9,090,721 → 230,159**；640² panel 覆蓋 **28,456 → 28,312 → 24,114 pixels**。Hornbeam：**12,649 → 6,259 → 1,773** 面；覆蓋 **27,858 → 23,110 → 12,858 pixels**。同尺寸放大看最低級會有明顯葉片稀疏，尤其 Hornbeam；應依幾何誤差在遠距離選用。幾何刪減的覆蓋損失不同於 mip alpha coverage，後者不能補回已刪的葉片。
- `tools/capped 12 -- cargo fmt -p forest-asset -p forest-bake --check`、`cargo clippy -p forest-asset -p forest-bake --all-targets -- -D warnings`、`cargo test -p forest-asset -p forest-bake`（後兩者同樣由 capped 執行）全過：**7 Rust tests**，包含 mmap／貼圖 round-trip、全部 13 個 header table 的 hostile count/offset、逐 byte 截斷、惡意 mip 範圍、meshopt 連續網格 fixture 的所有群組誤差 cut 無內部裂邊且投影面積守恆、屬性接縫下仍達最低 LOD 預算。
- `tools/capped 12 -- python3 tools/test_usd_extract.py`：**2 tests 通過**，涵蓋 face-varying 同值焊接／真實 UV 接縫，以及原型局部 transform 與 PointInstancer transform 合成。預覽 C helper 亦通過 `-Wall -Wextra -Werror -fsyntax-only`。
- 整個 workspace 的 `tools/capped 12 -- cargo fmt --check` 仍回傳 1：差異位於其他任務的 `forest-app`／`forest-render`（詳 `out/t2/workspace-fmt.log`）；遵守 T2 目錄範圍，未替他人修改。T2 所有擁有的 Rust 檔案 fmt 均通過。
- 已知限制：1–2k 目標指儲存的網格／原型面數，並非所有實例展開後的整棵 hero；runtime 應維持兩層資料，不能把 hero LOD0 全部複製成 CPU 頂點陣列。最低 LOD 葉片會變稀，後續 voxel／proxy 可承接遠景。葉片／樹皮旗標來自材質命名啟發式；未為「position/normal/UV 同值但切線 handedness 不同」的 corner 額外拆點。CLOD 無裂縫測試覆蓋 fixture 的群組誤差 cuts；camera-dependent 選擇須依 README 的共享 group sphere/error 決策，不能各 cluster 獨立投影自己的 culling sphere。

### T2 v2 — 2026-11-14（整棵 LOD 與投影覆蓋驗收）

本段取代上方 v1 的最低面數／覆蓋驗收結論；上方保留作為修正前基線。

- 格式升至 **v2**，保留 312-byte header 與全部 v1 表格／欄位語意；reader 同時讀 v1/v2。檔尾新增 64-byte footer、24-byte 含材質 ID 頂點、88-byte 幾何 LOD。近景原型／實例／CLOD 不變，遠景用整棵單一 indexed draw；一般網格透過獨立 corrected LOD 取代稀疏幾何。決策與 ABI：`docs/adr/0003-whole-tree-lod-v2.md`、`crates/forest-asset/README.md`。
- 每個內部實例只展開原型最低 LOD，串流寫按材質分開的 scratch，再 mmap 排序；展開前作 checked count／四百萬面上限檢查。靜態樹幹低模完整保留在每一級，先預留面數再分配枝葉；葉片用三維空間群組代表卡片與面積補償，樹皮用 meshopt sloppy，會被 sloppy 抹掉的細枝改用分散來源面。從未把 1.14 億／7.55 億面的 LOD0 配置成完整 CPU 陣列。
- 未改動的完整 LOD0 作投影參考，實際 BC7 mip0、逐像素 alpha／depth、全部樹內實例；方向固定 `(0.7,-0.7,0.6)`、`(-0.8,-0.2,0.3)`、`(0.3,0.2,1.0)`，每向 640²、相同相機與 AABB。每級擴張保留葉片、重建 normal／tangent／風權重後重新量化，再檢查最終資料：整棵 LOD 覆蓋像素數差 **<10%**，一般網格各級 **<15%**。失敗不 rename 發布。無語意的 `UnrealMaterial` 以位置連通性辨識多個小葉片組件，因此 Hornbeam 的 JPEG／實體幾何葉片也有補償。
- 全量重新烘焙 **18/18 成功**，仍是 `tools/capped 16 --`、固定兩個 asset 工作槽，最多兩棵 hero 同時。**538.21 秒、649.59 MiB**；整個 scope `memory.peak` **1,579,909,120 bytes（1.471 GiB）**，`memory.max=17,179,869,184`、`memory.swap.max=0`，`time -v` 單程序最大 RSS **538,200 KiB**。相對 v1 增加離線覆蓋校準時間及 39.36 MiB 幾何；不涉及 GPU 渲染路徑改動。赤楊 A 的 LOD0 參考實際渲染 **755,258,442** 面，未抽樣。
- 逐檔 `forest-bake inspect`／mmap／v2 reference validation 成功，無 `.fasset.tmp` 殘留；增量重跑 **18/18 cached**。數據與逐檔完整輸出：`out/t2-v2/bake.log`、`bake-memory.json`、`incremental.log`、`summary.json`、`inspect-all.txt`；各資產覆蓋原始數據為 `baked/<id>.coverage.json`。下表最大覆蓋差取該資產全部驗收 LOD、三個方向的最大絕對百分比；近景儲存面數仍按原型各計一次，整棵欄才是一次 draw 的實際面數。

| 資產 | catalog 面數 | 近景儲存 LOD 面數（L0 起） | 整棵 LOD 面數 | 叢集 | 貼圖 | MiB | 秒 | 最大覆蓋差 |
|---|---:|---|---|---:|---:|---:|---:|---:|
| tree_black_poplar_a | 881996 | 863679 → 431837 → 172721 → 68700 → 21293 → 4190 → 1691 | 59005 → 19455 → 5689 → 1939 | 49405 | 7 | 93.82 | 127.55 | 5.44% |
| tree_black_poplar_b | 1161152 | 1126987 → 563489 → 225388 → 90143 → 27991 → 5523 → 1693 | 59536 → 19780 → 5906 → 1957 | 45616 | 7 | 96.13 | 122.79 | 3.23% |
| black_alder_a | 1030036 | 1006530 → 503265 → 201261 → 79491 → 24658 → 4799 → 1856 | 56209 → 18641 → 5436 → 1806 | 24627 | 7 | 72.44 | 202.63 | 3.87% |
| black_alder_b | 941838 | 925004 → 462501 → 184959 → 73969 → 22920 → 4396 → 1869 | 57302 → 18419 → 5469 → 1784 | 22100 | 7 | 68.68 | 85.21 | 4.55% |
| hornbeam_forest_01 | 12649 | 12649 → 6259 → 2489 → 1773 | — | 1190 | 7 | 33.97 | 8.88 | 3.08% |
| hornbeam_forest_02 | 29852 | 29852 → 14851 → 5875 → 2359 → 1781 | — | 2020 | 7 | 36.44 | 12.33 | 3.36% |
| hornbeam_forest_05 | 13871 | 13871 → 6897 → 2736 → 1793 | — | 1107 | 9 | 44.74 | 11.30 | 1.12% |
| hornbeam_seedling_03 | 1565 | 1565 | — | 60 | 5 | 21.40 | 4.90 | 0.00% |
| hornbeam_sapling_07 | 23082 | 23082 → 11477 → 4551 → 1813 → 1798 | — | 934 | 5 | 23.01 | 7.59 | 1.99% |
| huckleberry_oak_shrub_a | 193211 | 189604 → 94801 → 37918 → 15154 → 4667 → 1764 | 56993 → 17793 → 5092 → 1583 | 5165 | 4 | 31.51 | 38.92 | 7.05% |
| beech_fern_05 | 3757 | 3757 → 1879 → 1799 | — | 196 | 3 | 16.54 | 7.06 | 1.18% |
| silver_lady_fern_01 | 1758 | 1758 | — | 43 | 3 | 16.06 | 6.26 | 0.00% |
| grass_00a | 1920 | 1920 → 1800 | — | 66 | 3 | 16.25 | 5.23 | 0.02% |
| grass_tall_00a | 1904 | 1904 → 1797 | — | 51 | 3 | 16.24 | 6.83 | 0.03% |
| dead_leaves_01 | 4922 | 4922 → 2461 → 1800 | — | 245 | 3 | 16.63 | 6.93 | 0.25% |
| wood_anemone_a | 18098 | 17873 → 8934 → 3560 → 1699 | 1699 → 1699 → 1699 → 1699 | 453 | 4 | 17.37 | 19.74 | 0.32% |
| log_medium | 20415 | 20415 → 10199 → 4069 → 1781 | — | 551 | 3 | 11.62 | 4.00 | 2.84% |
| rotten_stump_01 | 15891 | 15891 → 7946 → 3177 → 1797 | — | 422 | 3 | 16.74 | 5.43 | 1.61% |

黑楊 A 的正式 `out/t2/hero-lods.png` 已加入四級整棵 LOD；以下為主預覽方向，所有方向的最壞差異為 **5.44%**。

| 表徵 | 實際三角形 | 覆蓋像素 | 相對 LOD0 | 幾何誤差 m |
|---|---:|---:|---:|---:|
| 原始 LOD0 | 113651199 | 28456 | 0% | 0 |
| whole 0 | 59005 | 28378 | -0.27% | 0.7620 |
| whole 1 | 19455 | 28076 | -1.34% | 1.6007 |
| whole 2 | 5689 | 27901 | -1.95% | 6.8086 |
| whole 3 | 1939 | 27475 | -3.45% | 21.2230 |

Hornbeam Forest 01（一般網格、原始 LOD0 **27,858 pixels**）的正式 `out/t2/hornbeam-lods.png`：

| 級別 | 三角形 | 主方向覆蓋像素 | 相對 LOD0 |
|---|---:|---:|---:|
| LOD0 | 12649 | 27858 | +0.00% |
| near mid | 6259 | 27902 | +0.16% |
| near lowest | 1773 | 28580 | +2.59% |

- Hornbeam 最低級由 v1 的 12,858 pixels（−54%）修正為 **28,580 pixels（+2.59%）**，三方向所有級別最大差 **3.08%**。已親眼看過上述兩張最終 PNG：四級整棵 LOD 均保留樹幹，樹冠不再因減面而變空；UV 無錯位。2k 放大仍能看見較大的葉簇卡片，應按誤差在遠處使用。PNG 為無光照離線檢查，不是 GPU benchmark。
- `tools/capped 12 -- cargo fmt --check`、`tools/capped 12 -- cargo clippy -p forest-asset -p forest-bake --all-targets -- -D warnings`、`tools/capped 12 -- cargo test -p forest-asset -p forest-bake` 全過：**12 Rust tests**，新增 v1 相容／v2 round-trip、切換邊界、NaN budget、惡意 footer count/offset、串流合併四級預算與每級樹幹保留、跨空間排序分段的幾何誤差、匿名材質的實體葉片辨識。原本 CLOD cut 無裂縫與讀檔防巨大配置測試仍通過。Python **3 tests**（USD 抽取兩項、覆蓋補償保留 UV／中心且不擴張樹皮一項）亦通過。
- 執行期接法：新增 `whole_tree_lods()`／`select_tree_geometry(world_error)`／`geometry_vertices()`／`geometry_indices()`；幾何使用獨立 quantizer 與每頂點 material id，整棵畫出後不要再提交靜態樹幹或樹內實例。一般網格查 `corrected_lod(global_lod_index)` 並以其 error 選級、替代原範圍。`coverage_scale` 僅供診斷，位置已補償，不可再乘一次。T4 的載入預算須按原型／整棵 buffer 評估，不可按 LOD0 的 CPU 展開量排除所有 hero 或配置巨大陣列；詳 README。
- 限制：覆蓋面積的三向驗收不是任意視角／解析度的形式保證；細葉分布與遮孔仍會改變。原型近景的舊離散鏈原樣保留，其最低級仍可能較稀，執行期必須依門檻改走新整棵鏈；舊 v1 路徑不會自動受益。新增整棵與一般補償幾何的 normal/tangent 已重建；近景舊切線 seam 限制仍同 v1。未修改 forest-render，也未 commit。

## 地形

### T3 — 2026-11-14（驗收修正版）

- 前版 257² D8 放大方案已移除：其平行水系、方塊空地與邊界處理不符合驗收，前版 0.459 秒不是本版品質的效能基準。
- 預設 seed=1、2048²、1 m/texel：水系在 **1024² 核心 + 四周各 16 格 halo（1056²）** 計算；priority-flood 填窪（含平地微小排水梯度）、MFD（坡降權重指數 1.25）流量累積，四輪 implicit stream-power 下切與守恆 talus 熱侵蝕，最後重算流量。高度與水系同座標重建，不再於解算後扭曲網格。halo 隔離侵蝕出口邊界，法線與曲率使用範圍外真實高度作中央差分。
- 多層旋轉梯度噪聲、domain warp、主谷與支脊構形；最終高度確實為 **0.00–220.00 m**。空地在輸出解析度直接算 domain-warped quintic gradient fbm，使用隨位置變化的過渡寬度；分位數校準後 `clearing_openness > 0.5` 面積 **14.97%**（不含陡坡與河道額外排除植被的面積）。新增 `clearing_openness` 圖層，原 API 簽名與取樣語意保留。
- `cargo run --release -p forest-terrain --example dump`：本機單執行緒 CPU 生成連續三次 **2.800 / 2.806 / 2.802 秒**，平均 **2.803 秒**；包含全部輸出圖層，不含 PNG 編碼、overview 縮圖與編譯，低於 3 秒目標。未更動 GPU 渲染路徑。
- dump 固定輸出 `out/terrain/height-hillshade.png`、`trees.png`、`shrubs.png`、`grass.png`、`bare.png`、`moisture.png`，以及 **`out/terrain/overview.png`**。overview 為 1536×1024、4×4 面積平均縮圖；由左到右、由上到下依序為高度 hillshade、樹、灌木、草、裸地、濕度。
- 已親眼重看最終 overview 六張圖：有清楚主谷與支脊、彎曲樹枝狀匯流；未見前版水平平行水系、方塊／十字空地、硬林緣、周邊黑框、底部矩形或 shrubs 斜向接縫。測試另外捕捉並修正封閉盆地不排水與邊界植被異常。
- `cargo fmt -p forest-terrain --check`、`cargo clippy -p forest-terrain --all-targets -- -D warnings`、`cargo test -p forest-terrain` 全數通過；**8 tests** 覆蓋封閉盆地、負高度與平邊界填窪、斜向 MFD 降雨守恆、跨噪聲格點連續性、多 seed 空地佔比與平滑度、邊界遮罩、逐位元重現／高度／單位法線／陡坡低樹密度、單 texel。
- 限制：仍為 heightfield 上的離線地貌近似，不是完整水流／輸沙模擬；濕度為相對集水面積指標。1024² 水文解算對應約 2 m 網格，未解出 1 m 以下細溝。確定性為同平台／建置逐位元可重現，未承諾跨架構浮點一致。

#### 植被密度與濕度修正（2048² 前版預設，歷史記錄）

- 保留已驗收的高度與水系解算；植被新增獨立 `vegetation_slopes`（弧度）：在原水文高度上作三輪 separable box filter，預設每輪半徑約 6 m、有效平滑尺度約 12–14 m，再求坡度。幾何法線與 `slopes` 保持原始細節。遮罩不再直接乘逐 texel 曲率或逐步衰減的微地形坡度；坡度超過 40° 才開始明顯排除，57° 完全排除。河道排除也先以公尺尺度平滑。
- trees 一般森林基準 0.66，低海拔谷地／濕潤緩坡提升至約 0.98；只有陡坡、河道、空地與最高山脊顯著降低。shrubs 在林緣提高；grass 在空地與林緣高，密林下約 0.4。預設輸出實測（以 u8 遮罩 / 255 統計，f64 累加）：**trees 平均 0.6392，83.80% 面積 > 0.5；shrubs 平均 0.4701；grass 平均 0.4669**。空地指標仍為 14.97%，高度仍為 0–220 m。
- 填窪高於真實床面 0.002–0.04 m 的區域，逐漸將人工流量導出的濕度上限降至 0.48，再作約 10 m 濕度濾波，去除原本亮白扇形／三角形。只改派生濕度，不改已驗收的流向、流量與侵蝕高度。
- 重新 dump 並親眼檢視 `out/terrain/overview.png`：樹密度呈平滑大片森林、谷地高密度，林緣與空地保留；遮罩微地形細絲大幅降低，濕度不再出現亮白扇形塊。六張原圖路徑同上；dump 現在直接印出各遮罩平均密度與 >0.5 面積比例。
- 最新 release 生成 **2.890 秒**（全部圖層，不含 PNG 與縮圖編碼；同機、同預設參數）。避免每 texel 重複計算四次粗尺度高度取樣，改為先求平滑坡度圖再插值。
- **11 tests 通過**：新增預設 2048² trees 平均 0.55–0.70、覆蓋至少 60%、shrubs 平均 0.40–0.50；植被坡度相鄰變化低於幾何坡度的 25%；填窪濕度不飽和成扇；空間濾波保常數／抑制微細紋理。原有生態坡度測試改查植被尺度坡度。
- 本輪驗證時，共用工作樹的 `crates/forest-asset/src/lib.rs` 被其他工作移除，原 workspace 的 Cargo 在 manifest 載入階段失敗。未修改他人目錄；以 `/tmp/forest-terrain-validation/Cargo.toml` 建立同名獨立 workspace、相同 edition／依賴／profile，`[lib]` 與 `[[example]]` 直接指向本 repo 的實際檔案。其 `cargo test -p forest-terrain`、`cargo clippy -p forest-terrain --all-targets -- -D warnings` 與 `cargo fmt -p forest-terrain --check` 通過；上述最新 dump 亦由這份暫存 manifest 執行。整合時需先恢復 asset crate target 才能從原 workspace 重跑。

#### 台灣亞熱帶山林目標（最新）— 2026-11-14

- `TerrainParams::default` 已改為 **seed=1、4096² @ 2 m、relief=900 m**；`extent_m()` 回報 **8192 m** 見方。主谷收窄成蜿蜒 V 形，兩側以 ridged noise／domain warp 形成層疊支稜，保留 priority-flood、MFD、四輪 stream-power 與 talus 解算。高度輸出為 **0.00–900.00 m**。
- 新增公開 `Terrain::forest_character`，每 texel 為 0..=1 的大尺度林相選擇值，斑塊尺度約數百公尺，可供 renderer 改變樹種或葉色。清空地與林相色塊先在 32 m 左右的自然圖層尺度計算，再插值到輸出網格；所有大網格獨立 texel pass 以 Rayon 並行，維持固定 seed 的逐位元結果。
- 預設 release dump 的生成段 **1.114 秒**（不含 PNG 編碼與 overview 縮圖）；全程由 `tools/capped 8 -- cargo run --release -p forest-terrain --example dump` 執行。結果：trees 平均 **0.8796**、93.16% texel >0.5；`clearing_openness >0.5` **3.69%**；裸地／溪溝遮罩 >0.5 **5.64%**；30–45° 植被坡度占 **26.01%**、>55° 占 **0.05%**；開口坡地中 40–55° 的樹密度平均 **0.9562**。shrubs 平均 0.4328、grass 0.2556。
- 預設值調整會改變 renderer 所見的地形世界界限：相較前版，尺寸由 2048 m 見方增至 8192 m，垂直落差由 220 m 增至 900 m；使用 default 的 camera preset、地形 bounds／culling、距離與高度相關霧效需依新範圍校準。本輪保留 `TerrainParams`、`Terrain` 既有方法與取樣語意，僅加 `forest_character` 圖層；未改 renderer。
- dump 輸出 `out/terrain/height-hillshade.png`、`trees.png`、`shrubs.png`、`grass.png`、`bare.png`、`moisture.png`、`forest-character.png`，以及 2048×1024 `overview.png`（4 欄×2 列，末格留白）。已檢視 hillshade、bare、forest-character 與 overview 縮圖：中央主谷清楚、支稜分層，溪溝呈細線匯流，開口呈稀疏斑塊，林相值為平滑的數百公尺色塊。
- `cargo fmt -p forest-terrain --check`、`cargo clippy -p forest-terrain --all-targets -- -D warnings`、`cargo test -p forest-terrain` 均通過；**11 tests**。測試涵蓋預設參數與 900 m 高差、trees 平均 ≥0.85、開口與 bare 3–6%、40–55°坡樹密度、林相值範圍／確定性、水文守恆與邊界。
- 限制：4096² 是輸出網格，水文／主地形解算仍以 1024² 核心加 halo 執行（本預設約 8 m 解算間距），再插值到 2 m；1–8 m 以下地形細節與細溝沒有被模擬。這是滿足 8 秒生成目標的精度取捨，後續可在不變更輸出 API 下追加高頻細節層。

### M5/M6 — 2026-11-14（烘焙端首版，等待 renderer 接線）

- 依 `docs/adr/0004-voxel-and-landscape-proxy-sidecars.md` 新增可選 sidecar 契約；`.fasset` v2 header、table 與 64-byte geometry footer 保持不變。`forest-asset` 提供 `.fvox`／`.fproxy` 的 little-endian header、範圍／溢位／排序驗證、hash 檢查與 mmap view。
- M5 用整棵樹最細 whole-tree LOD 產生本地 64-cell 長軸、RGBA8 volume；缺少 whole-tree LOD 時才展開來源最低 level 的網格與 prototype transforms，保留四百萬面上限。13 個喬木、竹與棕櫚 sidecar 全數生成於 `baked/*.fvox`，合計 **7.00 MiB**；最後重建 **0.53 秒、最大 RSS 84,512 KiB**，0 swap。RGB 是 material base-color factor 平均，A 是近似光學密度；首版不解 BC7 貼圖或 cutout alpha。
- M6 `baked/forest.fproxy` 使用 default 4096² @ 2 m、900 m relief，網格 **512×512×57**、cell **16 m**、每 chunk **16³**，只保存非空區塊，共 **1,483 / 4,096 chunks、23.21 MiB**。RGBA = forest character／moisture／tree density／冠層佔據率；無逐棵 transform。生成、序列化、mmap 回讀共 **1.39 秒**，`time -v` 最大 RSS **774,720 KiB**，無 swap；全程 `tools/capped 8 --`。
- `cargo test -p forest-asset -p forest-bake -p forest-terrain` 通過 **30 tests**（10／9／11），`cargo clippy -p forest-asset -p forest-bake -p forest-terrain --all-targets -- -D warnings` 通過；格式以各 p3 crate `cargo fmt` 完成。測試包含兩種 sidecar 的 ABI／round-trip／錯誤輸入、葉片體素密度、稀疏 terrain proxy 與原地形密度／確定性。
- 本輪只產生遠景烘焙資料，未更動 renderer，也沒有 GPU 畫面或 GPU timestamp 可供比較；M5/M6 runtime 選取、shader 解碼與視覺驗收仍待接線。proxy 是粗略森林包絡，不保留單棵樹形；voxel 色彩／alpha 近似限制如上，不能視為貼圖精確替身。
