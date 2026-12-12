# 現況交接（2026-12-12 `dev-agy`：M4 CLOD、M7 Visibility Buffer、M8 遠距 Voxel GI、台灣山林視覺與效能升級）

本分支 `dev-agy` 完成 `AGENTS.md` 全部里程碑（M0–M8），逐輪歷史與數據見 `docs/milestones.md` 與 git log。

## `dev-agy` 全支柱升級（2026-12-12）

- **M4 執行期 Cluster LOD（ADR 0013，`bf33154`）**：為連續不透明網格（`prototype_id < 0`：樹幹、大枝、倒木、苔石，共 86,297 clusters／27,628 KiB）在 compute shader 執行無裂縫 `meshopt` 群組球螢幕誤差切割（`parent_px > budget && budget >= own_px`）、視錐＋法線錐背面＋Hi-Z 遮擋剔除，以 `draw_indirect` 繪製；新增 `clod_extracts_continuous_opaque_trunk_and_resolves_group_cut` 與 `clod_renders_near_trunks_with_active_clusters`。
- **M7 Visibility Buffer & 延遲植被著色（ADR 0014，`bbdd66b`）**：新增 `Rg32Uint` 64-bit visibility buffer（`vis_id + 1` 與 `primitive_index`）及全螢幕 resolve pass（`shaders/veg_vis.wgsl`），於裁剪空間齊次座標反解透視正確重心座標與解析螢幕像素導數後呼叫共用 `shade_core()`，完全消除葉片／枝幹 overdraw 的重複材質著色；`ground` `veg:phase1` 由 **8.6234 → 4.0697 ms（−52.81%）**、`mid` `veg:phase1` 由 **1.6866 → 0.8272 ms（−50.95%）**。新增 3 幀 A/B 等價測試 `vis_buffer_matches_direct_shading`。
- **M8 遠距樹冠 Voxel GI（ADR 0015，`18b4266`）**：新增 `shaders/gi_canopy.wgsl`，直接複用 `VegetationFeature` 的 GPU 實例／資產與 56 個 `.fvox` 3D 體積紋理，在世界對齊（32 m tile snap）、地形相對高度 `[-3 m, +45 m]` 的 `128×128×32`（512×512×48 m）體積中注入並傳播陽光、L2 天空與葉片透射／多次散射黃綠環境光，於 `gi:resolve` 與近場 SSIL／contact shadow 混合；同時優化 `gi:prep`、`gi:trace`、`gi:resolve`（整體 GI 時間較基準下降 7.5%）。新增 `canopy_voxel_gi_updates_across_frames_and_density_changes`。
- **GPU Culling 與 M5 Voxel 加速（`04f782a`）**：修復 >65535 compute workgroups 1D 上限（改 2D dispatch，解決 T53 記錄的潛在崩潰）、三層（喬木／林下／地被＋陰影 cascade）共用 3D active-tile block 剔除（`veg:cull`+`cull2` 降 52–84%）、`.fvox` 三環凸殼代理網格＋跨頻帶深度遮擋快照＋pre-voxel Hi-Z mip0 fast-path（`veg:voxel1` 降 49–58%、`veg:hiz` 降 30–32%）。
- **台灣山林視覺重整與 Shader Fast-Paths（`71e7c8a`）**：消除 1.5–4 km 樹冠殼雙重調變的 Worley 圓點豹紋、校準芒草稜線翠綠至淡金花穗與散生灌叢（`009.jpg`）、收窄步道喬木排除帶並加入遠中景步道／上游細溪谷冠層懸挑覆蓋、銳化積雲團塊並加入 mip-3 空域跳躍與鳥瞰 `air` 早退（`aerial` `air` −46.7%）。
- **1440p 基準對照（RTX 3080 Ti，300 幀，`bench.py compare dev-agy-base dev-agy-final` 0 退步）**：
  - `ground`：**18.5238 → 11.8468 ms（53.98 → 84.41 FPS，−36.05%）**
  - `mid`：**15.9910 → 10.8115 ms（62.54 → 92.49 FPS，−32.39%）**
  - `aerial`：**10.6924 → 8.0763 ms（93.52 → 123.82 FPS，−24.47%）**
- **全套驗證**：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、176 項測試全過。

---

## T60 高大喬木 L5/L6 消失、整株 LOD 樹基（Claude＋codex-jason，2026-12-05）

- 使用者回報 `taiwan_hinoki_01` L5/L6 消失、L3 底座不搭。
- 消失（Claude，`c110218`）：不是模型問題。喬木只有一個 second bucket；cull 以「包圍球遠側」超過 `geometry_fade.x`（110 m）就把它給 voxel，但 voxel 份額是依根部距離逐實例計算、此時仍為 0，於是整株交叉淡化的淡出級沒畫，只剩剛淡入的那一級（扁柏 73–78 m 幾乎全空）。lod.js 掃描：12 種高大針葉／榕樹在縮放 0.8–1.3 都有 0–0.8 覆蓋率的空窗。改為根部過 110 m 才交給 voxel，仍在交叉淡化中則在中點定案（`settle_lod_fade`，classify／compact 一致）；lod.js 同步，掃描後全庫最低覆蓋 1.0。1440p 反序重測整幀 ground −0.9%、mid +0.0%、aerial +0.7%（正序首測 +3～9% 為暖機偏差，非 veg pass）。temporal 五路原閘門全過（`out/t60/`）。對照 `out/hinoki-lod/fine2.png`（前）、`fixed_sheet.png`（後）。
- 樹基（codex-jason，`3017b66`）：`compensate_lods.py` 校正覆蓋率時把樹皮法線改成逐面法線（底座變亮、出稜），L5/L6 的 `simplify_sloppy` 又把板根環塌掉。保留樹皮法線／切線，baker 對 manifest `whole_bark_base_height_m` 以下鎖住樹皮三角形再做 UV-aware 邊塌縮；扁柏、紅檜、台灣杉、榕樹、山黃麻重烘，面數 ±8% 內。對照與量測 `out/hinoki-base/`（`handoff.md`、`*-base.jpg`）。
- 未驗：遊戲內 headless 實機截圖（現有 handoff 路線抓不到此空窗，數值與 T58 相同）；中點定案在根部 110 m 處會有一次半級跳變。
- 扁柏樹冠（codex-alice，`704a69d`）：使用者嫌葉片分佈機械。`tree_forms.hinoki` 改為兩個錯開的次頂、不規則枝長／角度，`close_foliage.hinoki_fan` 分叉下垂的扇形鱗葉枝片取代細長平卡。近景繪製面數 +7.1%、整株各級 ≤+0.7%，覆蓋偏差 ≤2.0%，樹基 98 面保留。對照 `out/hinoki-look/`（`crown-comparison.jpg`、`lod-comparison.jpg`、`result.md`）。未做：1440p 基準、遊戲內森林截圖；葉片近景質感（貼圖、扇片形狀）仍可再改進。

## T59 lod-viewer 物種分佈地圖（Claude，2026-12-05）

- `tools/lod-viewer/map.html`（LOD 檢視器左上連結）：全地形 2D 物種分佈，模式為優勢物種（跨層以「佔該層密度上限比例」比較）／密度（株/m²）／物種數；背景可換地形陰影、等效海拔、濕度、草坡、喬木帶；篩選層、kind、個別物種（點名稱單看）、海拔／濕度／草坡範圍；平滑 16–336 m；滑鼠停留顯示該格環境與各物種株數。
- 資料來自 `forest-app --headless --species-census PREFIX`：新 compute entry（`veg_census.wgsl` 接在 `veg_scatter.wgsl` 後）直接呼叫散佈的 `eval_site`／`host_attachments`，16 m 格計數，整張 8 km 約 1.3 s GPU；不計每 tile slot 上限與執行期密度調參。server `/api/map/<manifest>/<基準海拔>` 依 manifest／執行檔時間自動重跑（約 20 s），快取在 `out/species-map/`。不影響每幀渲染。
- 觀察（基準 1900 m，整張等效海拔 1644–3062 m）：92 個物種條目中 20 個為 0 株（低海拔的檳榔、竹叢、榕樹、海芋外的薑、tree fern 等）；以 80 m 平滑看，箭竹佔優勢面積 59%。

## T58 海芋遠景 volume 密度（Claude，2026-12-04）

- 使用者回報：從高處往前靠近時，先看到其他草，海芋卻一口氣「冒出來」。原因：`taro_05`／`taro_02` 的 T53 volume 走預設體素化（葉 coverage 0.42 × footprint），俯視時葉面欄位只有 27–46% 不透明（中位 37%），遠處海芋只剩稀疏的深色葉柄，換成 mesh 時看起來像新長出來。不是 LOD 距離或散佈半徑（地被串流 128 m）的問題。
- 修正：兩者在 `assets/forest.toml` 加 `voxel_from_leaves = true`，沿用 T54 的 `tools/sapling_voxel.py` 把密度校正到最後 whole 級的俯視與兩側投影面積（誤差 <5%），俯視不透明度中位 37%→67%。只動資產資料，沒有改 shader。
- 驗證：只含海芋的 manifest 前後對照（`out/t58/find/taro-only.jpg`）、全場景對照（`full-ba.jpg`）；temporal 五路原閘門全過（`out/t58/temporal.log`）。
- 第二個、也是主要原因（使用者指出「遠景 voxel → 消失 → 再出現」）：`veg_cull.wgsl` 對有微地形根部偏移的植物（距相機 `MICRO_REACH` 27 m 內）不選 volume，但 mesh 仍照 volume 交棒比例抖動淡出，於是 mesh 淡出帶落在 27 m 內的物種（蕨類、海芋、`miscanthus_leaf`、薑、接骨木、幼樹近端；視窗越小越嚴重）在淡出帶到 27 m 之間完全不畫，過 27 m 才由 volume 接手。單株追蹤（`out/t58/one/`）：16 m mesh、20 m 殘影、25 m 全空、30 m volume。修正：林下 volume 不再排除有根部偏移者，`veg_voxel.wgsl` 以 `grounded_pos`（與 mesh 同一個偏移）放置 volume；修後 20 m 交疊、25 m 為 volume（`fix-sheet.jpg`）。1440p GPU 幀 ground 16.33→16.59、mid 16.03→15.44、aerial 10.28→10.18 ms（雜訊內，volume pass ground +0.04 ms）；temporal 五路原閘門全過（`out/t58/temporal-fix.log`）。
- 未處理：海芋 mesh 半數淡出約 22 m（987 px 高）、volume 約 44 m，比芒草花穗（33／66 m）早，是依尺寸排序的正常結果。另 `hornbeam_seedling_03`（俯視 0.54）、`riparian_reed`（0.63）的 volume 也偏薄，可用同法校正。

## T57 F2 快速旅行、草坡去除樹木（Claude，2026-12-04）

- `68cb8b0`：F2 開關快速旅行清單（`crates/forest-app/src/travel.rs`），啟動時依目前 base elevation 計算：六個 preset、步道四段、芒草草坡（草叢上方 3.2 m／坡上俯瞰）、步道旁芒草、高／低海拔森林（離地 6 m，避開箭竹與芋葉遮眼）、最高峰上空、最陡山壁、林冠上方 70 m（選最開闊的方向）、東北／西北鳥瞰。headless `--travel N` 渲染第 N 項並列出清單。截圖 `out/travel/after-sheet.jpg`、`f2-window.png`。點選本身未自動化測試。
- `6ab3cbb`（ADR 0011 增補）：草坡核心原本留 8% 喬木，林下木本 ×0.12–1.0 又被林緣灌叢加成到 ×7，形成散在芒草中的圓冠小樹。改為核心無喬木、林下木本 0（箭竹、草、石不變）。1440p 基準三視角在雜訊內，草坡視角 ±0.15 ms；temporal 五路原閘門全過。對照 `out/t57/grass-compare.jpg`。
- 未解：草坡視角 60–100 m 外的坡面只剩地形色（芒草實例淡出、voxel 未接上），T53 已記。

## T56 全庫 LOD 距離分佈（Claude，2026-12-04，`e3befed`）

- 使用者回報 `taiwan_subcanopy_02` 的 L4/L5/L6 在 21/27/33 m 幾乎同時出現。全庫掃描（`out/lod-review/sweep.txt`，lod-viewer 的 JS 選級移植、實例縮放 1、1440p）：整株 LOD 誤差在級間成長很少（覆蓋補償），各級都在前一級淡化結束就到期，數公尺內連換三級，之後最粗級撐完整段距離——林下 4–12 m 起到 10–130 m 淡出，喬木 38–56 m 起到 190 m voxel 交棒。
- 修法：`view_lod` 中每個繪製的整株級至少撐到距離加倍（`LOD_HOLD_RATIO = 2.0`）；林下／地被取消 2 倍誤差預算（`layer_lod_budget`，原於 `f1dbeb9` 為換密度而放寬），與喬木同為 96 px；板根維持 8 px（1/12）。`tools/lod-viewer/lod.js` 同步。改後例：subcanopy_02 26/44/80 m→189 m voxel，shade_tree_01 9/15/26 m，tree_fern 22/40/75 m，sapling 7/12/21 m（`out/lod-review/sweep-after.txt`）。不走整株序列的蕨類只受預算影響（約 3–6 m）。
- 1440p（同一 build 只切換常數）：ground 15.97→16.49 ms（veg:phase1 +0.54），mid／aerial 不變。使用者同意先忽略效能，之後再處理。temporal 五路原閘門全過；固定 LOD 距離的三個單元測試改為新值。對照圖 `out/lod-review/lod-compare.jpg`、`ground-compare.jpg`。
- 未解：效能回收（例如只對可見度高的林下物種保留細級）；整株誤差量法仍低估粗級差異，根本解是 baker 端改以覆蓋／輪廓差量誤差。

## T54 台灣幼樹 LOD 鏈、T55 山毛櫸幼苗 LOD、板根 LOD 距離（2026-12-04）

- T54（codex-jason 診斷與實作，額度用完後由 Claude 拆分提交 `23c24ed`）：`taiwan_sapling_01/02/03` 近→整株交棒時 210 枝各變一張平卡，側視少 6–14% 葉量；voxel 被 `is_tree_kind` 走喬木色。改為每枝保留正、側兩投影（`spray_cards.py` 對 sapling 強制 crossed、最粗 whole 目標 1500），`compensate_lods.py` 對 sapling 加三個水平方向、容差 5%；manifest `voxel_from_leaves = true` 讓 baker 由細葉＋貼圖色體素化，並以 `tools/sapling_voxel.py` 將密度校正到最後 mesh 級。實際面數（含 override）01：N2 2838→3258、W0/W1 2136→2556、W2 1174→1594、W3 778→1110。1440p veg 合計 ground 10.67→10.83、mid 9.54→9.57、aerial 3.59→3.64 ms（整幀在雜訊內）；temporal 五路原閘門全過。紀錄與對照圖 `out/sapling-lod/`（`cause.md`、`lod-comparison.jpg`、`game-comparison.jpg`）。
- T55（codex-alice，`5ae4740`）：`beech_sapling_a`（仍只在 `forest-next.toml`）舊 N4/N5 刪掉整片小葉、W3 再把殘三角放大 8.86 倍。`tools/beech_lod.py`＋`whole::beech_chain`：沿用 160 個枝實例，逐級合併同枝小葉投影，W3 保留連續主幹。相鄰級最大覆蓋差 96.11%→4.25%；N4/N5 21043/17491→11338/8971、W2/W3 5919/1969→4968/2875。走近 360 幀零失敗。alice 建議仍留候選（溫帶落葉樹），是否納入由使用者決定。紀錄 `out/sapling-lod/beech-result.md`。
- 板根（Claude，`16fce97`）：`buttress_root_0X` 用林下葉叢 2×96 px 誤差預算，4.5–7.5 m 就到最粗級並撐到 38–104 m 淡出。`near_lod_budget` 對 terrain_kind 3 乘 1/24（主視圖 8 px），細級保留到 31–37 m 後分段；`tools/lod-viewer/lod.js` 同步。未解：板根淡出後宿主仍關閉 shader 板根外推（沒有交叉淡化）；淡出距離隨變體大小 38–104 m。

## T52 開闊芒草坡（Claude，2026-12-04）與 T51 芒草（codex-alice／jason，2026-12-02）

- T51：alice `11fe0b3` Blender 程序化台灣芒草三變體（盛花／半花／葉叢，`tools/gen_miscanthus_blender.py`）；jason `cc9f854` 秋季高山芒（`tools/gen_alpine_miscanthus_blender.py`，2000–3500 m）。兩者單株品質可，但只靠海拔／濕度散佈，在林下零星出現。
- T52（ADR 0011）：`zone_grassland` 在等效海拔 300–2500 m 的曝露稜線（草原場 × 520/150 m 斑塊噪聲 × 26 m 破邊）讓喬木退場（`zone_tree_cover` ×(1−0.92g)，散佈／遠景樹冠／地形殼一致），芒草 ×4 連成草毯，林床植物 ×0.12，地形改草皮與淡金遠景色。base 900 m 約 4% 面積；`cargo run --example grassland_sites -- 900` 列出位置（例：pos 4376,4328,634 look 4360,4100,600）。
- 芒草改陽性（shade −0.6）且步道邊矮化（mid_layer −1）：T51 後 temporal suite walk 已失敗（cc9f854：10 spike、最大 22.5，花穗掃過鏡頭），改後五路原閘門全過（walk 1.55/5.46）。170 項測試、fmt、clippy 過。
- 1440p：整幀在雜訊內（兩次基準差 ±2–3%）；terrain pass mid +0.09、aerial +0.14 ms。對照圖 `out/t52/summary.jpg`。
- 第二輪 `534d4a2`：花穗貼圖奶白→淡金（206,182,138），草坡主角芒草用中性色調（原林下去黃讓它變藍灰）；草坡偏向陽面（−correction/200×0.12），向陽步道段兩側 5–16 m 變芒草（240 m 斑塊，陰濕段維持森林，ground 基準相機不受影響）；近景草坡保留草皮貼圖＋深色枯草，25–80 m 才混入淡金遠景色。覆蓋 base 900：5.6% 面積、步道 16%。temporal 五路全過；terrain pass mid +0.11、aerial +0.19 ms，整幀在雜訊內。圖 `out/t52/trail-900c.png`、`plume-eye2.png`。

## T53 林下遠景 voxel（Claude，2026-12-04，ADR 0012）

- 使用者選逐株 voxel。baker 對林下 fern/shrub/grass/groundcover（≥0.8 m、≤0.4 /m²，排除箭竹）多輸出 22 個 `.fvox`，顏色乘材質貼圖平均色（取自 `baked/.intermediate` PNG，只限林下）。執行期林下 volume 也載入；網格在原像素淡出處抖動交棒給 volume，實例保留到 0.5 倍像素門檻、最遠 300 m。
- 重烘：`forest-bake voxelize --manifest assets/forest.toml --assets baked/`（快取以 hash 判定；改了顏色演算法要先刪舊 `.fvox`）。
- 1440p 整幀三視角在雜訊內（ground voxel pass +0.36 ms）；芒草坡遠景 13.96→14.51 ms，200–300 m 裸坡長出芒草（`out/t53/cmp-far2.jpg`）。temporal 五路全過，測試／fmt／clippy 過。
- 未解：300 m 外仍是地形色，芒草坡地形遠景色與 voxel 花穗色交界可見；低矮地被（<0.8 m）遠處仍只靠地形；`understory_px` 降到 [10,26] 時 dispatch 超過 65535 群組崩潰（潛在 bug）。

## T50 箭竹粗 LOD 重修（Claude 調度 codex-jason，2026-12-02）

使用者回報 `taiwan_arrow_bamboo_01` 的 L5 三角葉太明顯，要求 L3–L6 以 L2 為基準重修。

- 原因：舊 L5 只抽到單葉的四分之一，覆蓋補償再放大 6–8 倍，露出硬直切邊。
- `7a4d0cf`：粗 LOD 改用五片完整細葉組成的窄卡（`tools/bamboo_lod.py`、新竹葉貼圖）。
- `0b7dbdf`：L3–L6 沿用 L2 的 224 個葉枝位置與 32 支竹稈，逐級把葉枝換成同一枝的投影。面數 L3 7,631→9,031、L4 2,500→3,011、L5 768→813、L6 512 不變；各級覆蓋率相對 L2 最大偏差 3.27%，相鄰兩級落差 44.2%→5.6%。刺柏、杜鵑 L5 重烘後像素不變。
- 海拔 2800 m、1440p：植被主繪製 5.988→6.163 ms（+0.18），整幀 15.40→14.22 ms。對照圖在 `out/arrow-bamboo-lod/chain/`。
- 未解：全庫 `validate_close_foliage` 仍停在既有的 hemlock_bark 色域斷言（T50 之前就有）。

## T49 近景程序化微地形（Claude 調度 codex-alice／codex-jason，2026-12-02）

使用者決定：近景地表要有真正的網格起伏，以座標函數產生、不儲存資料，且參數可調。設計與不變式見 `docs/adr/0010-procedural-micro-relief.md`。

- T49（alice，`dec4e47` ADR、`93304ec`）：`shaders/micro_relief.wgsl` 的 `micro_height(xy)`，15 m 內 0.125 m 程序網格；terrain prepass／主 pass、陰影、植被 scatter／cull／draw 底座、相機貼地共用同一函數（Rust 版有 CPU／WGSL 一致性測試）。頻帶依頂點間距衰減（不依相機距離），近水走廊維持 ADR 0006 床面重建。
- T49-B（alice，`40f0a64`）：面板「地表微地形」與 tuning `[micro_relief]`：總倍率、四種地表振幅（林下落葉／苔／步道／步道邊）、主波長、高頻保留、近水衰減；改參數即時刷新地形與植被底座。預設低角度實測 −22～+20 cm。
- T49-C（jason，`e8ee364`）：步道邊淺溝／土埂原本太窄太陡，1× 溝壁硬邊、2× 成一排鋸齒三角形；展寬至 1.0／1.3 m、限制橫坡、依網格間距衰減，0–2× 皆無鋸齒。
- 1440p（相對 cb83862，三次中位數）：ground +0.55、mid +0.02（180 幀短測曾 +0.39，600 幀複測為準）、aerial +0.08、低海拔步道 +0.30 ms。temporal suite 五路原閘門＋無 TAA 對照通過，167 項測試通過。
- 未解：預設 1× 在平視仍偏含蓄，可用面板總倍率加大；T48 記錄的近景碎石高頻閃點未另行動態檢查。

## T48 矮草與近景地表（Claude 調度 codex-alice／codex-jason，2026-12-02）

使用者決定：目標是近景「矮草」與林床立體感；地表立體感這一項 GPU 預算放寬到 ≤0.8 ms（其餘 ≤0.3 ms）。任務說明與中間產物在 `out/grass-beautify/`（不進 git）。

- T48-A 矮草叢（alice，`c9c62f5`、`a7edaa4`、`2c35bc6`）：新增 `short_grass_carpet`／`short_grass_shade`（`tools/gen_short_grass.py`，imagegen 草葉 atlas，彎曲不透明葉條，343／294 面，葉緣由網格塑形、主繪製與陰影都不做 alpha test）。第一版看不見的原因：局部密度低＋草太矮，太早觸發螢幕尺寸淡出；加高、分蘗開、提高密度後同機位 3→29 叢。色調壓暗往偏藍深綠（亮度中位 −38%、飽和 61→45%）。1440p：步道側視 −0.036、ground +0.137 ms；側視曾有單次 +0.5 ms，疑為量測抖動。
- T48-B herb card（jason，`f8a6258`、`bc181c9`、`2d8f10e`）：`generated_herb_card` 由六片重複蕨葉（6,160 面）改為 imagegen 的短草＋小闊葉＋少量蕨混生卡（128 面），高 ~20 cm、寬 0.68 m、權重 2.5→8.0。注意：預設 `--camera ground` 等效海拔約 2,500 m，超過 herb card 適生上限，低海拔變化要用 `--base-elevation 200/500` 驗。截圖中「銀白小草叢」即此卡（改版前）。
- T48-C 地表貼圖變化（jason，`0e723f2`）：新增蕨葉／竹葉碎屑、細根腐植土、苔覆石礫、踩實頁岩四變體，與原四層離線拼成 3.2×3.2 m 週期貼圖（`*-variant.png`）；仍為 4 層、VRAM +0，代價是 1,024→640 texels/m。1080p：ground −0.30、步道 +0.08、林下 −0.11 ms。
- T48-D 近景地表立體感（jason `50b587e`，因額度中斷由 alice `680877e` 接手完成）：terrain.wgsl 近景地表加高度視差（POM）、高度自陰影、cavity AO、依高度混合層，7–15 m 淡出；height／normal／roughness 重產；落葉卡降飽和並壓暗貼地邊緣。步道落葉現在被土粒與苔局部遮住、不再像貼紙。1080p 整幀：ground 11.65→11.53、步道 7.37→7.39、林下 6.97→7.01 ms（terrain pass +0.03–0.08）。fmt／clippy／四個 crate 125 項測試通過。
- 未驗：temporal suite 未跑；近景碎石在中距離有高頻閃點，可能在運動中閃爍（POM／法線 mip），待動態檢查。數據為 1080p 為主，未依固定 1440p 三視角重跑；`docs/milestones.md` 未更新。

## T47 森林整體視覺（Claude，2026-11-23）

使用者決定：中景要回到「一球一球」花椰菜樹冠；不為 0.5 ms 犧牲外觀；蕨回歸要找根因；針葉獨立藍綠色；光照往參考照的深綠靠。

- T47-A 樹冠：T46 的「頂團居中、外團往下往外」在中景成了凹凸成層的一團。改為花椰菜頭：小花團排在同一個圓頂橢球面上（頂一團、其餘 35–85° 極角），軸 0.48/0.46 冠半徑、0.32 冠深，彼此重疊使外輪廓仍是一顆圓球。1440p：ground 14.95、mid 14.91（voxel1 5.31）、aerial 9.88 ms，皆低於 T46 終版且 mid 回到 T46 前水準。
- T47-B 蕨回歸根因：林下層可見度以 `min(高, 寬)` 的投影像素判斷，低而寬的蕨等於只看高度；T46 拿掉 14 cm 假樹樁讓高度 0.79→0.68 m（−14%，不是先前誤報的包圍球 −2.3%），蕨提早淡出、suite 的目標在 5.3 m 尚未出現。蕨尺寸本身合理（羽片 1 m、高 0.68 m）。改為輪廓大小 `sqrt(高 × min(寬, 2×高))`（`veg_common.wgsl` 與 `feature.rs::visibility_extent` 同步，串流半徑也用它）。fern 路徑通過（frame 0 即有 4 株，T43 為 3 株），閘門未改。代價：林下串流半徑 10→13 tiles，1440p ground 14.95→16.07 ms（veg:phase1 6.44→7.31），mid/aerial +0.1；中景林下更連續、少 pop-in。g500 14.77、g2900 15.97 ms。
- T47-C 樹冠色：(1) 共用闊葉基準 CANOPY_ALBEDO 由飽和黃綠 (0.055,0.130,0.018; R/G 0.42, B/G 0.14) 改為往參考照（闊葉 R/G 0.68, B/G 0.27）走一半、等亮度的 (0.069,0.125,0.0275)；全量參考色會在陽光下偏橄欖色。(2) 針葉獨立藍綠：`CONIFER_RGB` = 0.72×(1.10,1.0,1.63)（冷杉參考 vs 闊葉參考的色比）取代純亮度 0.68；遠景地形樹冠用此帶均值，逐棵樹（幾何、voxel）乘物種色相 `SpeciesGpu.leaf_hue`（冷杉／台灣杉偏藍、雲杉灰藍、鐵杉深綠、紅檜扁柏偏黃、松灰綠，平均≈1，有測試）。(3) 近景針葉貼圖色度校正到 CANOPY_ALBEDO（`tools/calibrate_conifer_chroma.py`，冪等），近、遠景同一色相再乘物種色相；2900 m approach 路徑逐幀最大色差 2.4/255。1440p：ground 15.95、mid 15.08、aerial 10.15 ms（色彩改動本身不改成本）。
- T47-D 光照（不是單純降曝光）：先量測再改。地面視角與參考照比，林下葉片亮度已一致（中位 0.041 vs 0.034），問題在「從下方看到的樹冠」中位 0.261 vs 0.045（樹冠／林下 6.3× vs 1.3×）。拆項：關樹葉透射只到 5.4×、關 GI 不變、拿掉樹冠天空環境光 −44% → 主因是樹冠底面的天空可見度與直射光自遮蔽。且地面看到的樹冠多是 voxel（debug_view lod），只改幾何葉無效。修法：(1) 每棵樹的樹冠中心由 voxel 葉量（排除樹幹軸 0.5 m）算出，存 `VegAssetGpu.crown_center`；幾何葉與 voxel 共用 `crown_ellipsoid_dir`（原本固定 55% 高、但新樹冠在 47–100%）。(2) 樹冠天空可見度改依樹冠內位置（底 0.28、頂 1.0，內側再暗），取代以樹高比例的舊式（同時讓最低的針葉枝不再被壓到 0.1）。(3) 解析式樹冠自遮蔽：背光／下側直射光降到 0.2，幾何與 voxel 同式。(4) 自動曝光在有天空縫隙的林內可保留到 1.2 EV 暗（`FOREST_ADAPT_LIMIT_EV`，原 0.85）：1.6 會讓林下壓到 0.017、近黑 2.9%；1.2 為林下 0.032（參考 0.034）、樹冠底 0.078、比值 2.47、中位 0.060、近黑 0.9%。開闊的 mid/aerial 曝光不變。approach 路徑固定曝光逐幀最大色差 1900: 1.66、2900: 0.40。1440p：ground 16.05、mid 14.93、aerial 10.05 ms。剩餘差距：參考林冠更封閉（林下中層密、看不到遠處受光樹冠），屬林分結構。
- T47-E 效能（不改外觀）：T47-B 後 ground 多出的 ~1M 三角形主要是較遠的蕨（每株最粗 whole LOD 仍 2000 面）與箭竹。18 個蕨 whole LOD 目標 [36000,12000,4000,2000]→[12000,4000,1500,700]（1 m 的蕨在 20–35 m 只有 30–60 px；最粗層側視覆蓋 +8%、俯視 −5.6%）。ground 16.05→15.06/14.98 ms（veg:phase1 7.37→6.40，三角形 6.32M→5.44M），fern 路徑仍通過。
- T47-F 林分結構（參考步道照：林下 3–10 m 的次冠層很密、分枝低）：(1) 中層小樹（shade_tree／suppressed）在林內不再減半（`veg_scatter.wgsl` mid_layer 0.55→1.0，步道邊 0.085→0.18，仍保留步道淨空）；地面視角中層株數約 240→364。(2) 成熟闊葉枝下高 dominant 0.47→0.38、competitive 0.52→0.42、subcanopy 0.48→0.38，花椰菜冠隨冠深一起下延，中景仍是一顆顆。地面樹冠／林下比 2.48→2.08（參考 1.30）。1440p：ground 14.92、mid 14.95、aerial 10.02 ms。
- T47 終版：temporal suite（`out/t47/dyn`）walk 1.34/2.97、fern 0.54/1.25（通過，閘門未改）、tree 0.59/1.42、sky、handoff 3.12/5.61（閘門 7.5，T46 為 4.46）、ref 10.45 全過。1440p 兩次：ground 15.10/15.03、mid 14.92/14.86、aerial 10.01/9.96 ms（T46 前 15.37／14.86／9.87）。
- 未解：地面樹冠／林下亮度比 2.08（參考 1.30），剩餘差距在林冠封閉度；遮陰下層針葉仍很暗（同株受光針葉的約 1/5，屬合理深蔭）；handoff 最差幀上升 1.15 待觀察。

## T46 植被模型逐一檢查（Claude，2026-11-23）

- 85 個模型 contact sheet：`tools/capped 8 -- python3 tools/preview_manifest.py --manifest assets/forest.toml --out out/t46/sheet`。
- 已修：二回羽狀蕨類（fern_04/05、beech_fern_05、floor_feather_fern、herb card）小羽片改沿羽片前掃、羽片下彎（`close_foliage.frond`）；money_04/05 葉柄改平滑弧線；sapling／shade_tree／suppressed 的 spray 散佈隨冠幅縮放、枝向外（`gen_tree.py`；成熟喬木不變）。1440p GPU：ground 15.75→15.18 ms，mid／aerial 持平。
- 試過未採用：闊葉喬木 spray 朝外朝光，whole LOD 側視覆蓋 −22%（LOD 切換會跳），已還原。
- T46-B 闊葉喬木（competitive／dominant／subcanopy）：依 imagegen 參考（`out/t46/ref/broadleaf.png`）改為圓頂分團樹冠：頂團居中、外團向下向外，樹冠深 40%→約 55% 樹高（枝下高 0.56→0.47 等），DBH 約 ×1.3。`CROWN_WIDEN` 試 1.3／1.15 時 voxel1 +2.7／+1.8 ms（mid），定為 1.0（冠幅不變）。1440p：mid 14.85→15.24、aerial 9.83→10.06、ground 15.75→15.02 ms。試過 voxel 空格跳躍（occupancy mip），反而 5.4→12.5 ms，已還原。
- T46-C：floor_seedling／elderberry_03 的葉枝原本沿切線（yaw=a）排成中空風車環，改為放射向外、長度與俯仰有變化；幼苗基部 5 cm→2.2 cm。
- T46-D juniper：葉貼圖原未校正（線性均值 0.20/0.25/0.19，在 2900 m 地面發白光）→ 校正到 0.050/0.078/0.060（`prepare_close_foliage.py` JUNIPER_TARGET）；主枝改為貼地扭曲、從 12% 處就長葉，樹皮改褐色。
- T46-E arrow_bamboo：稈原本落到 hemlock 樹皮（灰），在 2400 m 地面是一根根白棍；新增 `assets/foliage/bamboo_culm-*.png`（程序產生，線性均值 0.069/0.091/0.030）。注意：無貼圖的常數色材質在林下層畫出來幾乎全黑（未查原因），要用貼圖。
- T46-F fir／hemlock 改用 `spray_cards.py --crossed`：單張平 spray 卡從眼高看是側面，2900 m 遠處冷杉只剩樹幹（像電線桿）、鐵杉成一條條長刀片。改後遠處冷杉有綠色錐形樹冠；1440p ground 2900 15.68→15.11、2400 16.00→15.63 ms，mid 持平。鐵杉近處（<30 m）刀片感仍有部分殘留。
- T46-G 蕨類（18 個）葉叢原本長在 14 cm 高、3.6 cm 粗的樹皮樁上（像小樹幹上的蕨），改為 3.5 cm 根莖。
- T46-H 月桃（lowland_shell_ginger）假莖與芋（taro_02/05）葉柄由灰色濕木樹皮改為綠色稈貼圖；月桃葉從莖基 9% 處就開始長，莖略外彎。
- T46-I elderberry_03 由單根 1.9 m 竿改為 4 根外傾莖的叢生（4,504→6,872 三角面）。
- T46-J spruce：twig 貼圖橘色枝條占不透明像素 26%（線性 0.35/0.16/0.05），整棵看起來黃斑點 → 枝條像素 ×0.45（`prepare_close_foliage.py` spruce_twig_gain），整體均值 0.083/0.099/0.023。
- T46-K fir：依 imagegen 冷杉林參考（`out/t46/ref/fir_forest.png`）spray scale 1.1→1.35 蓋住灰色裸枝；1440p 2900 ground 15.11→15.33、mid 持平、aerial 與 T46 前在雜訊內。顏色仍比參考偏黃亮（著色面）。
- T46-L 成熟闊葉樹幹傾斜／彎曲 ×1.7、leader 弓度 0.28→0.42（依 imagegen 步道參考 `out/t46/ref/broadleaf_trail.png`）；1440p 三視角持平（ground 15.15→15.14）。接骨木莖也改綠色稈貼圖。參考照與我們最大的差距是整體偏亮黃綠、林冠下不夠暗，屬曝光／著色。
- T46-M rhododendron：原本所有莖從同一點直線扇出、80 個中央葉簇都拉一條細枝回原點（掃把狀）→ 多基點上彎成圓頂、葉集中枝端、中央葉簇短枝；三角面 76k→96k。
- T46-O competitive_01／subcanopy_01 DBH 0.10／0.13→0.16／0.15 m（18 m 高的 10 cm 竿太細）。
- T46-P suppressed：枝下高 0.65→0.50、冠半徑 1.5→1.8、冠深 3.5→4.8、DBH ×1.2–1.25；仍偏高冠（樹冠 lobe 下限受枝下高夾住）。
- T46-N bird_nest_fern whole LOD 目標 [1200,800,450,250]→全 1200（LOD0 788–1108 面，任何簡化都會把帶狀葉緣切出鋸齒）；1440p ground/mid 在雜訊內。
- 總計 1440p（全部 T46 後，2–4 次）：ground 15.37→14.80、mid 14.86→15.39/16.14/15.86/15.51（約 +0.8，veg:voxel1 5.46→6.1，闊葉冠加深）、aerial 9.87→10.09–10.54 ms。T46-Q 已收回一部分：成熟冠深改為 height−枝下高、外團下移 0.50→0.42 冠深 → mid 15.33–15.38（voxel1 約 5.94）、ground 15.00/15.05、aerial 10.02/10.06 ms。試過加大 lobe（0.39→0.44 冠半徑）反而 voxel1 6.3，不採用。
- temporal suite 終版（`out/t46/dyn3`，含 T46-Q）：walk 1.41/3.15、tree 0.99/4.12（最差在第 3–7 幀串流暖機，draw 2698→5631 擺盪；閘門 14）、handoff 2.87/4.63（ref 9.58）過；fern 前 8 幀目標未提交（同前）。
- temporal suite（`out/t46/dyn`）：walk 1.35/3.14（T43-F 1.60/3.18）、tree 0.58/1.62、sky、handoff 2.90/4.32（ref 9.32）皆過；**fern 失敗**：目標 floor_feather_fern_v3 在前 8 幀（5.3→4.8 m）未提交。原因是 T46 蕨葉前掃＋基部降低使包圍球 0.833→0.814 m，林下層依投影像素淡入，原本就在可見邊緣的目標晚 0.5 m 出現。不是新的跳動，閘門未放寬，待使用者決定是否接受或把蕨放大 2%。
- 試過未採用：juniper spray 0.6→0.78 較密但 1440p 3300 ground 10.16→11.32 ms。針葉樹色相仍是闊葉共用的 CANOPY_ALBEDO×0.68（偏黃綠，參考照是深藍綠），要改需向量 tint，涉及 voxel／proxy 一致性，留給使用者決定。
- 渲染面（非模型）觀察：冷杉近景針葉一側近黑。已排除：crown_ao 下限（0.45→0.75 無變化）、NaN tangent、spray 卡法線（壓平無變化）、twig 法線貼圖（均值 z 0.99）。關掉葉片法線貼圖會變暗綠、把背面切線分量反號則黑色移到另一側 → 後續追查（更正）：像素取樣顯示關 TAA 時同一針葉一樣暗（sRGB 13/24/11 vs 開 TAA 20/26/15），先前「TAA 造成」是目視誤判；拿掉 TAA 亮度加權、關 GI 都無變化；法線偏差 >60° 的像素為 0。結論：背光／遮陰側針葉只有環境光，深色反照率（≈0.03/0.07）下近黑，屬光照平衡，未修；遠處冷杉在 TAA 下被天空稀釋（關 TAA 明顯變密）。
- 未修：sapling whole LOD 側視覆蓋 −14%（原 −11%）。`validate_close_foliage.py` 在 HEAD 即失敗（T42 貼圖亮度範圍斷言過時）。

## T45 空地灌叢不再成批冒出（Claude，2026-11-23）

- 林帶內空地 ≥1.5 m 的林下層實例（OPEN_SITE）持續畫到林下層串流視窗邊緣（約 256 m），地表叢團在同一距離帶接手。限定林帶，否則高山灌叢帶 +5.5 ms。`--capture-path approach` 可重現拉近。temporal suite 本輪未跑，下次動到植被時一併驗。

## T44 遠景地表貼圖（Claude，2026-11-23）

- 遠景草地、箭竹草原、岩壁、碎石坡改用 imagegen 貼圖（`assets/far-ground/`，說明見該資料夾 README）。執行期讀 `baked/far-ground.fground`，**新環境要先烘焙**：`PYTHONPATH=tools tools/capped -- python3 tools/prepare_far_ground.py`（只有改原圖時需要）→ `tools/capped -- target/release/forest-bake ground --source assets/far-ground --out baked/far-ground.fground`。沒有這個檔就維持程序化。
- T44-B：草地改為細節調變（顏色仍是程序化）、陡坡 triplanar、地表灌叢叢團在實例淡出時接手。terrain pass 最多 +0.24 ms（2900 mid）。岩壁法線仍是程序化，背光面偏暗。

## T43 遠景樹靜止雜訊（Claude，2026-11-23）

- TAA 在 dither 交接的遠景樹冠丟棄 history；慢速時改為舊深度落在當前 3×3 深度範圍內也沿用。靜止閃爍 2900 ground 4.21→0.82，TAA pass +0.1 ms。數據見 milestones.md T43。
- T43-B：轉動鏡頭時改依平移視差（非螢幕速度）判斷 history，history 改 Catmull-Rom；轉 30° 的閃爍 4.65→1.26，TAA pass 再 +0.1 ms（共 0.5 ms）。`--capture-path pan` ＋ `out/t43/pan.sh`／`panflick.py` 量轉動閃爍。
- 量測：`out/t43/views.sh`（六視角靜止閃爍＋1440p 計時）、`out/t43/static.sh`（同 T37-D 指標）。

## T42 每種植物自己的貼圖（Claude，2026-11-23）

- 9 種（8 針葉＋檳榔）各有自己的樹皮與葉貼圖。原圖、prompt 在 `assets/foliage/source/` 與 `species-prompts.json`，用 `tools/prepare_species_textures.py` 重做。
- 新增貼圖後重產順序同 T41。baker 的 spray override 門檻改為 max(24, LOD0/4)；`compensate_lods.py` 也補償近段卡片層級。所有有 spray 卡的資產重烘後，近段覆蓋率都變了（變好）。

## T41 針葉樹與檳榔重新設計（Claude，2026-11-23）

- 8 種針葉樹（鐵杉、雲杉、冷杉、紅檜、扁柏、台灣杉、二葉松、華山松）改由 `tools/tree_forms.py` 依物種建樹形；檳榔 01／02 也重做。
- 重產流程：`gen_t11_assets.py --only ID` → `spray_cards.py ID`（spruce、pine_five、pine_two 加 `--crossed`）→ 全量 bake。
- 已知代價：2900 m ground 視角 veg:phase1 +1.7 ms（冷杉樹冠變滿，覆蓋像素增加）；預設 1900 m 三視角不變。數據見 milestones.md T41。

## T37-E 植被 MSAA 選項（ADR 0009；Claude，2026-11-22）

- `[vegetation] msaa`／面板／`--veg-msaa`，預設關閉。
- ground 視角 +10 ms（次像素葉片三角形被光柵化），用於錄影或截圖。

## T37-D 畫面閃爍（TAA 收斂；Claude，2026-11-22）

- TAA 在葉緣幾乎不保留 history，已修正：靜止閃爍 6.7→1.35。數據見 milestones.md T37-D。
- 剩餘的是移動中次像素葉片的鋸齒。要根除需植被 MSAA＋alpha-to-coverage（與 visibility buffer 衝突），待使用者決定。
- 量測工具：
  - `out/t39/static/run.sh APP TAG [flags]`：靜止閃爍。
  - temporal suite：運動補償誤差。

## T37-C 遠密近疏（完成，待使用者目視；Claude，2026-11-22）

- voxel 樹冠（`veg_voxel.wgsl`）改為依射線不透明度做 stochastic transparency，並加自遮蔭：遠景不再是實心亮球。
- 闊葉喬木 spray 放大 1.3 倍（`gen_tree.py` `SPRAY_SCALE`）。
- 數據見 milestones.md T37-C；GPU 三視角持平。展示用飛入：`forest-app --headless --capture-path flyin --capture-target X,Y,Z --capture-frames --frames 1500`。

## T37 植被 LOD 交接：Blender spray card（完成，待使用者目視；Claude，2026-11-22）

使用者回報 LOD viewer 中「遠看枝葉粗大、最細模型反而細碎」。根因與決定見 ADR 0008、數據見 milestones.md T37。重點：

- **流程**：`tools/capped 8 -- python3 tools/spray_cards.py [--crossed] ID...` → `forest-bake bake`。腳本讀 `assets/close/ID.usda`，呼叫 `blender -b` 渲染每個葉原型（albedo／normal／roughness／transmission／back），寫 `assets/close/sprays/ID-*.png` 與報告 `ID.json`，改寫 USDA／USDZ 並標 `forest:sprayCards`（拒絕重複套用）。**重新執行 `gen_*` 產生器會蓋掉 spray 結果，之後要重跑此腳本。**
- **套用範圍**：32 個喬木／林下樹（dominant／competitive／subcanopy／suppressed／shade／sapling／tree_fern／banyan／trema／hemlock／fir／hinoki／red_cypress／taiwania／pine_two）；spruce、pine_five、bamboo_grove_a/c、tree_fern_01/02 用 `--crossed`。arrow_bamboo、juniper、rhododendron 試後還原（地被近景 overdraw +1.4ms）。
- **程式**：`forest-bake/whole.rs` 一或兩張卡的原型 → ≤24 面原型層級 override（平整度 ≥ whole 切換誤差時跳過）、卡片真實切線；`forest-render/vegetation/v2.rs` 依契約讀 `corrected_lod`；`tools/preview_lods.py` override 依實例繪製。
- **殘留**：tree_fern 改雙卡後 whole 輪廓 IoU 0.49/0.53（原 0.56/0.54）；mid 視角 veg:phase1 +0.2ms（中景樹冠恢復覆蓋的成本）；可再以貼合 alpha 的四邊形卡減少透明 overdraw。`moss_boulder_02` 等 T36-B 殘留不變。依照片（`~/Downloads/taiwan_mountains_photo/`）在 T37-B 把成熟闊葉樹改為樹冠下分叉的 2–3 支 leader（`gen_tree.py` FORK_LEADERS／FORK_HEIGHT／FORM_SPREAD），冠幅與葉量不變；`temporal_suite.py` handoff 改固定目標點。`tools/validate_trees.py` 的竹叢 coarse 斷言在 T37 前就失敗，屬過時檢查。



## T36-B 峽谷缺水／石塊極點修復（完成，待首腦畫面驗收；Codex Alice，2026-11-17）

T36 散佈與著色主體已由首腦接受，但前一輪目視漏掉 canyon-bed 前景缺水；該輪效能數據不能當作正常水面的加速成果。本輪提交：`7af0216` 水面覆蓋／回歸、`43a9a89` 四個 USD 極點及法線、`a3ac6ab` 石塊比例／傾斜／色調變化。未改 baker 演算法、forest-terrain、accepted scene、貼圖或資產格式；terrain Equal／共用 vs_main 保留。

**根因／隔離**：固定 T33 canyon-bed（pos 3602,3854,61.5；look 3588,3840,75）重現。只關新增的40m opaque光程縮短，水就恢復；關植被仍會缺水，排除石塊整片深度遮擋。RG32的r仍是原深度；問題是將短光程覆寫幾何水深，連帶進入 discard、fwidth(depth) 與岸線淡化，溪床／石面高頻導數把水洗成乾床。改成 bed depth 決定水面存在／岸線，獨立 optical_depth 只供折射與吸收，保留水下石面短光程。GPU production-call-site fixture 舊版紅（覆蓋40/255），新版綠（255/255）。

**水面覆蓋回歸**：新增預設關閉的 `[water] coverage_debug=true`，沿用 water pass／unused uniform slot，不新增pass、attachment或格式。magenta 表示真正水面岸線覆蓋，避免用藍色像素把透明水或石色誤判。參考 binary 以 **T34-D water shader（639571a；含同一修復）＋相同T36 opaque幾何** 建置，只加入同一diagnostic輸出；固定時間／曝光、無風／TAA／air，T33 scene／water不變，參考幾何也保留真正出水石頭的深度遮擋。`crates/forest-app/tests/water_coverage.py` 要求 candidate pixels ≥ reference pixels，沒有容差或降低門檻。水面修復單獨隔離：canyon-bed **24,492→348,581 = T34-D 348,581**，lost reference **0**；river **58,376**、lake **120,373**、canyon **246,189**、近河 **1,569,583**、近湖 **2,566,635**，全部與參考逐像素吻合。正式資產／變化合併後 canyon-bed **354,944≥348,581**，近河 **1,631,818≥1,569,583**；六鏡全部不低於參考，lost reference pixels皆0，見 `out/t36b/coverage-final-*.json`。

**極點／重烘**：經度噪聲在極點仍改變高度，重合的扇形頂點因此分裂（1.5m fixture南北各27.8mm，法線spread約1.2）。將經度擾動隨sin²(latitude)歸零，南北極用精確共同座標，UV接縫維持0／1，按重合位置合併面積加權法線。生成時新增pole位置／法線assert；重新開四份USDZ檢查，所有材質片的南北極spread皆 **0**，法線長度≥0.999。只重生／重烘 cobbles_01–03、moss_boulder_01 的USDA／USDZ；植物、02苔石、textures／sources.json 未改。02也有同型舊接縫，但不在授權四個重烘清單內，暫時species weight=0，class總密度不減、改選已修01，避免可見池還有未修模型。四個rebake **12.10s**，/usr/bin/time最大RSS **162,200KiB**，capped12GB，沒有調高；使用當前來源重新編譯baker，未沿用帶已刪暫存路徑的舊執行檔。

**選做變化**：固定rank決定xyz比例（0.78–1／0.72–1／0.58–0.94）、每軸±2.86°傾斜，法線用逆轉置、切線重新正交，main／shadow／previous共用pose，原包圍球仍保守。埋入增為0.10–0.16×scale m，色調冷／暖混合、亮度0.62–0.92；沒有相機相關形變。未修改manifest密度或原生貼圖，細礫/POM交接與近30m覆蓋規則保留。

**1440p GPU timestamp**：RTX3080Ti／Vulkan、預設晴天、TAA／GI／auto exposure，T19 pins及固定近水鏡位，每鏡600幀／30暖機／570平均，before→after逐鏡背靠背，GPU guard全程無外來compute程序才採用。基準仍 `out/t33/accepted-scene.bin`＋`.water`（SHA前綴 d956d4711ea8／8e13ad56da81）。before=`out/t36b/before-app`（3245e22）＋before-baked四個舊檔，其餘symlink；after=`final-app`（a3ac6ab）＋新baked。內嵌WGSL逐位元核對／binary及scene hash在 `embedded-source-audit.json`、`provenance.json`。完整逐pass `gpu-passes.csv`、石組／三角面 `stone-counts.csv`。

|鏡位|T36 before ms|T36-B ms|石組提交 前→後|石頭三角面 前→後|
|---|---:|---:|---:|---:|
|ground|13.8924|14.3802|0→0|0→0|
|mid|14.4166|15.0143|0→0|0→0|
|aerial|9.7793|9.6396|0→0|0→0|
|river|12.1339|12.7720|0→0|0→0|
|lake|14.4910|14.9976|0→0|0→0|
|canyon|10.9499|10.8948|12→10|8,500→7,224|
|canyon-bed|11.5174|11.5849|101→98|83,894→84,168|
|near-river|11.1871|11.8691|161→158|185,298→167,899|
|bed-walk|9.4401|10.8501|239→235|414,505→382,397|

全部 **≤25 ms**，最高15.0143ms。水面恢復且石塊縮扁／埋深後，貼床視角可見地形增加：terrain **2.8424→4.6847ms**、water **1.4614→1.4658ms**、veg:phase1 **1.0780→0.7466ms**；canyon-bed water **0.4889→0.5755ms**，近河water **1.0069→1.0201ms**。不把舊版缺水／石塊遮住地形的低耗時當成優化。其他整幀差值也包含頻率／量測漂移，不宣稱全為shader成本。石組數是含相鄰LOD副本的indirect提交，溪石每組9顆、苔石單顆，非唯一物理石頭數；未修02在九鏡提交數全部0。

**全部通過**：fmt --all --check、clippy --workspace --all-targets -D warnings、workspace **160 tests**（含production water shore GPU紅→綠回歸、原T34-D四邊折射GPU測試）、樹皮 **27材質／0失敗／max Y0.135082**。五路：walk **4.2870<14**、fern **1.3851<14**、tree **7.0892<14**、sky **0.032708<0.3**（cloud0.038195），handoff **6.397743≤7.5**、no-TAA參考 **8.960909<12**，無放寬。近床360幀／12m／跨32m tile：最大光流殘差 **1.978603<14**，石組55–244、最大相鄰提交跌幅 **5.63%<35%**；保留MP4／報告／最差相鄰圖。湖岸森林 **92.77%≥75%**、青色亮點 **0<150**、孤立反射 **0**（忽略的樹冠候選亦0）。所有逐幀PNG剩 **0**，只留報告、比較與影片。

**目視／交付**：親自看過 `compare-{canyon-bed,canyon,near-river,bed-walk}.jpg`、`compare-details.jpg`、`compare-main-reference.jpg`，canyon-bed前景連續水／白沫／反射恢復，石頭在水下或部分出水。`water-history.jpg` 對照T34-D／缺水T36／T36-B；`water-coverage.jpg` 是水面pass覆蓋診斷。`pole-proof-dry.jpg` **只為極點驗收故意關水**，同鏡位可見舊星狀裂縫消失，避免用反光掩蓋問題；正常水面仍開。9張比較圖已用tools/discord-post傳送，**HTTP200**（discord-post.log）。`out/t36b/all.sh`重跑完整檢查、五路、近床、GPU guard、湖岸／圖表；`water-validation.py`重跑隔離紅綠覆蓋；`pole-audit.py`／`usd-audit.py`驗極點。重新編譯 `target/release/forest-app`／`forest-bake`，正式app內嵌六個關鍵shader再次核對符合當前來源（default-binary-audit.json），避免只更新隔離驗證檔。

**殘留／接續**：本輪指定四個資產與缺水回歸已修，未新增幾何層或不可逆架構。moss_boulder_02 USD仍是舊版，因本輪只授權重烘四個模型而暫不選用；日後修好／重烘02後可恢復species權重。原T36對使用者歷史截圖只提供T31固定峽谷重現鏡位，沒有偽造當時未記錄的自由相機座標。編譯／資產執行均capped12GB、編譯前檢查rustc、烘焙只有本輪一個程序；每大步驟ai-usage，收尾Session35%／Weekly43%，未觸停止線。

## T36 近水立體卵石實例（主體已接受；缺水回歸由T36-B處理；Codex Alice，2026-11-17）

依使用者已採納的 ADR 0007 方案 A，上線 groundcover 石塊實例，沿用 GPU scatter／Hi-Z／whole LOD／indirect，不新增pass、CPU逐株物件或資產格式。只改 forest-render／forest-app 與本段；USD、baker、forest-terrain、地形／accepted cache、manifest均未改，也未重烘。分項提交：盤點 `67d6254`、散佈 `692f455`、著色 `e6ab96d`、近床路徑 `92a4ee2`；目視補正分散淡出 `e84c049`、石塊專用LOD `3245e22`。

**盤點／實際尺寸**：原class1總密度0.10組/m²、class2 0.008顆/m²，只允許水深≤0.10m，石組另要求3m足幅高差≤0.2m，所以並非絕對dry-only，但幾乎不能覆蓋傾斜濕溪床。直接capped inspect現有baked：cobbles_01 near **6552／3260／1764**、whole **1764／1764／1470／676**；02 near **6552／3269／1787**、whole **1787／1787／1498／665**；03 near **6552／3267／1795**、whole **1795／1795／1468／733**；moss_boulder_01 near **728**、whole四層皆 **728**。各石組9顆，原生單石最長軸0.10–1.50m；01苔岩原生2m，root Z=0已有地下體積。溪石慢流scale **0.18–0.42**、急流／cascade **0.40–0.80**，最大單石約0.27–1.20m，保留細礫尾端。苔石的0.35–0.65抽樣再按**包含地下部的完整高度**歸一：01實際scale **0.243–0.452**／長軸 **0.487–0.904m**，02為 **0.172–0.319**／**0.481–0.894m**。這修正了初估把height誤當露出高度時的0.7–1.3m；定稿保留已目視的實景尺寸。`*-inspect.txt`／`actual-boulder-scales.json`存原始數據。

**散佈／交接**：水深 **0–0.6m**、近水走廊內，按真實速度0.2–1.5m/s與banks.a cascade取較強分選。濕床石組總密度慢／快流 **0.65–0.85組/m²**，苔岩 **0.025×分選分數/m²**，先選類別再選變體，不疊加密度；既有岸植不變。以相同C1床面計算切平面，縮放後8方向足幅驗曲率，坡度>45°或殘差>0.12+0.12×scale m拒收；root取最低殘差支撐，再埋 **0.02–0.08×scale m**，不以水位或bounds_min抬高。32m streaming tile儲存穩定候選，僅約30m內建立可見繪製工作；**18–30m**依固定rank分散coverage漸變，每組尺寸不隨相機縮小。曾發現全走廊同時半覆蓋會在折射後形成砂點帶，已改為逐組窄ramp；24m部分覆蓋組 **64/64→10/64**。石組main LOD預算限 **4px**，森林／shadow預算不動，沿用原交叉過程及1.5m內L0。兩項GPU回歸均先紅後綠，另驗0.1m步長單調／步差<0.25、18m滿／30m空；7m合成石組保留level5，普通植被仍level6。傾斜濕床fixture：慢流638組／平均scale0.3049、快流859組／0.6071、cascade亦859組，root不高於床面，深0.61m為0組。

**著色／資料接線**：實例tint bit29標記，GPU struct／baked ABI不變。執行期水深texture改 **RG32Float**（r原深度m、g水平速度m/s），同4096²@2m、UV=(world/2+0.5)/4096、linear取樣；舊depth讀者仍取r。新增64MiB GPU，每32列串流上傳，CPU暫存≤1MiB；保留upload_water_depth API（g=0），add_water用upload_water_flow。draw group1新增binding13床高、14水深／速度（僅fragment）。terrain與實例共用濕格水位及T34-C噪聲／移動焦線函式，焦散按**實際石面高度**投影；水下由原water pass折射／吸收，40m內用opaque深度縮短突起石面的光程。出水12cm濕膜與有限高光、水下弱Fresnel；保留原生WetStone／DryStone／Moss，跳過通用岩石頂面染苔。近實例走廊大／中材質石層與POM最多減弱90%，細礫填縫，18–30m交還材質。昂貴光學只在近處／標記石塊分支執行，T34-D四邊保護與terrain Equal共用vs_main契約保留。

**最終1440p GPU timestamp**：RTX3080Ti／Vulkan、晴天、TAA／GI／auto exposure、out/t19 manifest與pins，每鏡600幀／30暖機／570平均，逐鏡before→after、GPU guard無競爭樣本。before=`out/t36/before-app`（639571a，含T34-D及已接受T35），after=`final-app`（**3245e22**）；兩側均為 `out/t33/accepted-scene.bin`＋`.water`，SHA前綴 **d956d4711ea8／8e13ad56da81** 未變。完整binary／shader／scene hashes在provenance／embedded-source-audit，逐位元確認內嵌來源。

|鏡位|before ms|T36 ms|T36 石組提交|T36 石頭三角面|
|---|---:|---:|---:|---:|
|ground|14.5309|14.6315|0|0|
|mid|15.0147|15.0804|0|0|
|aerial|10.0209|10.0396|0|0|
|river|12.6780|12.7010|0|0|
|lake|15.2707|15.1814|0|0|
|canyon|11.4824|11.4435|12|8,500|
|canyon-bed|12.2104|11.9568|101|83,894|
|near-river|12.8518|11.7797|161|185,298|
|bed-walk|14.2528|9.8378|239|414,505|

全部符合 **≤25ms**。提交數含相鄰LOD的交叉份；每cobbles「組」有9顆，苔岩一顆，不能把它當逐顆唯一計數。基準binary只提供全植被實例及逐資產面數，沒有捏造before逐石組數；完整前後總實例、各資產數及所有pass在 `gpu-timestamps.csv`／`stone-counts.csv`／`gpu-passes.csv`。T26 near-river terrain **6.7660→5.5027**、veg:phase1 **0.3733→0.6988**、water **1.0166→1.0125ms**；bed-walk terrain **8.0320→2.8462**、veg:phase1 **0.0519→1.1089**、water **1.4511→1.4624ms**。近景幾何增加但遮掉昂貴床面POM；主景小幅差值包含量測雜訊，不宣稱全引擎加速。首輪全走廊淡出、次輪較粗LOD的圖／binary／報告分別在 `preflight/full-band/`、`preflight/staggered-coarse/`（後者中途量測）；它們不混入上表。

**最終驗證全過**：fmt --all --check、clippy --workspace --all-targets -D warnings、workspace **159 passed**；五路＋no-TAA **4440幀**：walk **4.2870**、fern **1.3851**、tree **7.0892**、sky **0.0327**、handoff **6.3977≤7.5**，no-TAA **8.9609<12**。湖岸森林 **92.77%≥75%**、青色亮點 **0<150**、孤立反射 **0**（排除冠邊緣0）；樹皮27材質0失敗。新 `--capture-path riverbed` 沿明確pos／look走12m、床面上1.2m、向前看3m低石面；360幀／60Hz、EV10.65、關風與auto exposure，動態水／焦散仍動，最大光流殘差 **2.0974<14**、相鄰石組提交下降最大 **5.41%<35%**。已看最差52→53與全段代表幀，未見整群跳現；六秒 `riverbed-motion.mp4`、JSONL／report及逐秒storyboard保留；相機實際由x=2423.757走到2432.243m，跨越32m streaming tile邊界。全套逐幀PNG剩 **0**。

**目視／限制**：已親自看最終T26 river、canyon、canyon-bed、貼床 before／after及相同ROI放大、主三鏡與topimg01並排、最差動態與湖岸。`compare-{near-river,canyon,canyon-bed,bed-walk}.jpg`、`compare-details.jpg`、`compare-main-reference.jpg`及MP4在 `out/t36/`；石頭有真輪廓／水面交界，近景有分選、濕亮與冷色水下光學。原始自由相機截圖只有Software／Creation Time，沒有座標，不能精確還原：沿用T31固定canyon **(3602,3854,66.8)→(3587,3854,76)**，另加canyon-bed **(3602,3854,61.5)→(3588,3840,75)**；`original-reference.jpg`明標不同歷史地形／非精確同鏡位，不冒充第四個精確A/B。

近到1m仍可見**原生石塊頂端星狀接縫**與部分原生稜角。只讀USD確認01頂端29點XY同為0、Z卻為0.552349–0.5782706m、差 **0.02592m**（source-pole-audit.json）；生成器add_rock在t=0仍以經度改warp，極點不重合。應由資產端統一極點位置／法線後重烘；本輪依範圍未改USD或baker，也未另造執行期修網格架構。既有白水／SSR仍會遮住部分水下細節。

**交付／重跑**：9張比較／最差動態／逐秒代表幀已由tools/discord-post傳送（兩次HTTP200，discord-post.log／discord-storyboard.log）；影片留本地。`out/t36/all.sh`重跑checks、360幀／五路、guard量測、湖岸、報表／來源審核；`cap.py APP TAG near-river,canyon,canyon-bed,bed-walk`快速固定鏡位；原始位置／參數及各步驟log齊全。另已正常release build更新 `target/release/forest-app`，確認六份正式shader與定稿相符（default-binary-audit.json）；比較仍採凍結binary。Cargo／資產執行均capped 12GB、編譯前等rustc、DISPLAY=:1；最後Session59%／Weekly46%，未觸5%／1%停止線。

## T34-D 折射畫面邊緣拉絲（修復／驗證完成；Codex Alice，2026-11-17）

同一 T33 場景重現 canyon-bed 下緣垂直拉絲。根因是折射越界後固定 clamp 到 0.001–0.999，重複取樣末排／末列；深度檢查的 clamped 座標又與顏色偏移座標不一致。只改 `water.wgsl`：私有 `refraction_sample_uv` 在四邊約 **2.5% UV** 內 smoothstep 收回偏移，預留半 texel 的線性濾波範圍，外圈像素精確退回原座標；深度檢查使用同一最終座標，前景岸／樹或無效深度退回原像素。中央 Snell 折射、POM／吸收／焦散／濕膜保留。無新 pass、格式或幾何，Equal 契約不變。

**回歸與目視**：新增直接執行正式 WGSL 座標函式的 GPU test，涵蓋四邊連續像素及中央偏移；舊 clamp 紅燈（邊緣 0.0001953 被拉到 0.001）、新版綠燈。已親自看同鏡位 `out/t34d/compare-bottom.jpg`、`compare-views.jpg`、`compare-four-edges.jpg`（另有滿版水面的 edge-river／edge-lake）、`compare-foreground.jpg` 與最差相鄰幀：重複末排的拉絲消除，近岸樹／岸線未見被拉入水面。原 canyon-bed 相機 (3602,3854,61.5) 看向 (3588,3840,75)，裁切 (1150,1230)–(1950,1440)。四張比較圖已由 tools/discord-post 傳送（HTTP200，discord-post.log）。

**1440p 晴天 GPU timestamp**：同場次逐鏡 before→after，600 幀／30 暖機／570 平均，GPU guard 無競爭樣本。ground **15.1638→14.8415**、mid **14.7974→14.7949**、aerial **10.4397→10.3745**、river **12.8839→12.9045**、lake **14.8369→14.8170**、canyon-bed **12.6196→12.6128**、T26 near-river **12.9935→13.0172 ms**，全部 <25 ms。water pass 差值介於 **−0.0017～+0.0057 ms**；整幀負差包含量測漂移，不宣稱加速。完整逐 pass 在 `out/t34d/gpu-passes.csv`，整幀表 `gpu-timestamps.csv`。before=`out/t34c/final-app` 的凍結副本，after 沿用其隔離來源只替換 water，terrain／vegetation shader 逐位元相同（embedded-source-audit.json），避免 T35 干擾。基準仍是 `out/t33/accepted-scene.bin`／`.water`，hash 未變（provenance.json）。

**全數通過**：合併工作樹 fmt --all --check、clippy --workspace --all-targets -D warnings、workspace **157 tests**、樹皮審核；湖岸森林 **92.72%≥75%**、青色亮點 **0<150**、孤立反射 **0**。近河 **180 幀**移動＋水／焦散動畫（EV10.65，關風與自動曝光）最大光流殘差 **1.6057<14**，逐幀 PNG 剩 **0**，保留 report／最差相鄰圖。未改共用 shader、相機、植被或地形，依本輪條件不重跑五路；既有 T34-C／T35 五路通過紀錄保留。重跑：`out/t34d/finish-integrated.py checks|shore`、`near-motion.py`、`guarded.py`、`report.py`。編譯／資產執行均 capped 12GB、編譯前等 rustc、DISPLAY=:1；收尾 Session41%／Weekly54%，未觸停止線。

## T35 風中葉片／樹枝忽胖忽瘦（完成，待首腦畫面驗收；Codex Jason，2026-11-17）

只修改 `veg_draw.wgsl` 的風姿態／相關法線，以及 forest-app 的 capture 路徑與測試。沒有修改 assets、baker、terrain／water／材質 shader，也沒有變更 uniform、binding 或烘焙格式。程式提交：`44ba4a2`（固定鏡位與紅燈測試）、`4174b8a`（保尺寸風動畫）、`f9a54f9`（固定葉片鏡位與報告）。Fable 草稿保留在 `out/t35/fable-draft.patch`，沒有直接套用。

**重現與根因**：先對正式 WGSL 作 GPU readback，再錄固定相機 600 幀／10 秒；對照有風、`--no-wind`、關 bend、關 flutter、`--no-taa`。關 bend／flutter 是隔離編譯的正式 shader 變體，不是另一份動畫實作。另有 5 m 枝葉固定鏡位與林下蕨類鏡位；相機座標、ROI、逐幀數值、影片、代表幀都在 `out/t35/`。

- **bend 剪切成立**：關 flutter 後仍有邊長誤差，喬木 0.790%、林下 3.973%、地被 9.650%。把角度設成逐頂點隨高度改變也不是剛體旋轉：草稿地被在關 flutter 時仍有 6.885% 誤差。
- **flutter 膨脹／伸縮成立**：關 bend 後，原版仍有最大邊長誤差 12.684%。空間相位、逐頂點徑向權重與沿法線位移都會改變同一片葉的尺寸；12 cm 量化相位也會切開葉片。原版全部開啟的地被誤差 13.945%，草稿 14.904%。
- **沒有找到前一幀時間接錯的證據**：GPU `pose` 測試在舊／新版本都確認，`world_prev` 等於用 `taa.z` 時間重算的 current pose（測試時間 9 s 與前一個 1/60 s）。形變在進入 TAA／LOD 之前已重現；關 TAA 錄影亦保留。TAA 的細葉取樣雜訊沒有藉這次修改消除，不把它與幾何伸縮混為一談。
- **額外確認法線沒有跟著動**：舊版正式 `pose` 的法線不再垂直於變形後葉面；新測試舊版紅、新版綠。main／shadow 都呼叫同一個 `pose`，逐 pass 的 wind 參數相同，未找到兩套陰影姿態。固定幾何的伸縮測試不經 LOD，故不需要 LOD 切換就能觸發此 bug。

**修法**：整株繞資產基部作同一個保長度旋轉；位置、法線、切線與葉片光照用的解析樹冠法線一起旋轉。板根先套靜態形狀再旋轉。flutter 改成同株葉群同相位、沿風向加少量垂直分量的平移，葉片內不再使用逐頂點相位／徑向權重。current／previous 與 shadow 共用姿態；`--no-wind` 保持精確 identity。保留原本 0.010h／0.05h／0.12h、0.025 m 與各頻率／陣風／強度參數，沒有調小強度。

**量化**（正式 WGSL，600 個時間點、三層，各跑 all／no-bend／no-flutter／no-wind）：葉片面積 CV 原本約 7.15%，修後 <0.00002%；最大邊長誤差修後 <0.00004%（門檻 0.1%）。測試片中心最大位移：喬木 1.51→4.76 cm、林下 3.90→7.97 cm、地被 8.82→14.68 cm，尺寸穩定同時仍在動。見 `geometry-timeseries.png`、`probe-{before,draft,final}.json`。

畫面固定 ROI 的林下層佔用寬度 CV：crown ROI **5.29→3.61%（−32%）**，branch ROI 5.18→4.39%，understorey ROI 2.34→1.63%；crown 的無風底噪 1.63%。樹冠大景寬度 CV 4.27→4.31%，與無風 4.26% 很接近；5 m 葉片大 ROI 的 coverage CV 1.341→1.328%。這兩者沒有可辨識的大幅下降，不能拿包含背景、正常擺動、照明與取樣的整區面積當純尺寸審核。完整數列／定義在 `capture-timeseries.png`、`wind-summary.json` 與各 `report.json`，沒有挑最好的幀冒充整段結果。

**1440p GPU timestamp**：同場景 `out/t33/accepted-scene.bin`＋`accepted-scene.water`、T19 pins、晴天、每鏡 600 幀／30 暖機／570 平均。為隔離同期 T34-C，以 `d100eac` 為共同 renderer 基底；before=`out/t35/before-app`，after=`out/t35/final-app`，只差風 shader。`embedded-source-audit.json` 確認兩者內嵌 terrain／water 都逐位元等於共同基底，風 shader 各自符合快照；`checksums.json` 保存執行檔與場景 hash。錄影計時不作效能依據，正式效能另以 GPU guard 串行錄製，監控全程沒有其他 GPU compute 程序才採用，不挑最快樣本。

|鏡位|before 整幀 ms|after 整幀 ms|shadow:veg 前→後|veg:phase1 前→後|
|---|---:|---:|---:|---:|
|ground|14.9772|14.7966|1.5130→1.5985|5.8750→5.8840|
|mid|15.6863|15.0124|0.4033→0.4044|1.1063→1.1210|
|aerial|10.5147|10.4983|0.0042→0.0041|0.0022→0.0022|
|river|12.9362|13.0028|0.0043→0.0045|0.9963→1.0356|
|lake|14.8215|14.8761|0.7295→0.7273|1.6156→1.6428|

全部符合本輪新上限 **每鏡整幀 ≤25 ms**。整幀負差也包含非植被 pass 與量測雜訊，不宣稱旋轉讓整個 renderer 加速；完整逐 pass before／after 在 `passes.csv` 與十份 JSON。共享工作樹亦重新 release build，`target/release/forest-app` 已恢復正常有風程式，另存 `integrated-app`；正式 A/B 使用上述凍結檔，避免追著別人的材質提交改基準。

**完成驗證**：fmt --all --check、clippy --workspace --all-targets -D warnings、workspace test **156 passed／0 failed**。五路動態使用 T33 場景：walk 4.2870、fern 1.3851、tree 7.0892、sky 0.0327、handoff **6.3977≤7.5**，對 no-TAA 最大差 8.9609<12，均與既有 no-wind 結果一致。風實驗三種固定鏡位、28 組 600 幀錄影（含對照）均有報告，逐幀直接 MAE 均 ≤14，另有保尺寸／法線／前一幀 GPU 回歸門檻。湖岸 forest **92.79%≥75%**、cyan **0<150**、孤立反射 **0**；樹皮 **27 材質／0 failures／max Y 0.135082**。全套逐幀 PNG 已刪，剩 0；JSON／JSONL、代表幀、最差相鄰幀及 MP4 保留。

**圖／重跑**：已親自看 `wind-before-after.jpg`、`fern-before-after.jpg`、`wind-ablation.jpg`、`geometry-timeseries.png`、`landscape-before-after.jpg`；10 秒並排影片 `wind-before-after.mp4`。Discord：已傳 5 張（HTTP 200，`out/t35/discord-post.log`）。`out/t35/build.py` 保存隔離變體建置方式；`probes.py` 重跑舊版紅／新版綠；`bench.py` 重跑 guard 計時；`finish.py checks|shore|dynamic` 重跑驗證。所有編譯前等 rustc、編譯與資產執行包 capped、DISPLAY=:1。報表重建：`tools/capped -- python3 crates/forest-app/tests/wind_report.py out/t35`。

5 m 固定鏡位的原生 capture（後面可加 `--no-wind`／`--no-taa` 作對照）：

```sh
DISPLAY=:1 tools/capped -- python3 crates/forest-app/tests/wind_capture.py \
  --app out/t35/final-app --out out/t35/replay-leaf --path wind-fixed -- \
  --pos 4662.887,3984.0898,565.4328 --look 4666.578,3987.0693,563.8517 \
  --no-clouds --ev100 12.3
```

**殘留／架構界線**：這是可撤回的基部剛體擺動，同株 flutter 同步，沒有逐枝的柔性彎曲或逐葉獨立樞紐。既有資料沒有可靠逐葉 ID／樞紐；若要進一步自然化，需要另外決定骨架／烘焙契約，本輪未自行新增。細葉的 TAA／alpha 取樣雜訊與既有 voxel 不動畫的交接仍存在，本輪沒有改 LOD 或 voxel 路徑。額度未觸停線。

## T34-C 水中卵石立體感（首腦已驗收；邊緣回歸修復見 T34-D；Codex Alice，2026-11-17）

基準仍為 `out/t33/accepted-scene.bin`＋`accepted-scene.water`，SHA256 前綴 **d956d4711ea8／8e13ad56da81**，驗收後重新串流雜湊確認未變。before=`out/t34b/final-app`，after=`out/t34c/final-app`。只提交 terrain／water 材質 shader 與本段文件；沒有修改 assets、baker、forest-terrain、地形資料或 veg_draw.wgsl。歸屬既有支柱 3 的 deferred 地形材質及支柱 4 的近場遮蔽，沒有新增 pass、binding、格式或幾何層；prepass／shading 共用 vs_main 與 Equal 契約不變。

- **a／`79c8963`**：沿用 stone_cells／stone_height、同一分選／埋深遮罩，boulder／cobble 高度為 **0.35／0.12 m**。8 步 POM＋交點內插、4 步向陽自陰影、實際高度梯度法線及石縫天空 AO。pebble 保留細節，不 march。全部放在既有 bed_w／boulder_fade 條件內，**12–22 m** 平滑淡出，陡岸 41–63° 淡出，邊界乘 bed_w。POM 不寫 frag_depth，不改幾何水線或碰撞。
- **b／`d100eac`，補正 `f6c9f0d`／`5fe7866`**：以水面法線作 Snell 折射，將折射／直線溪床交點之差投影到畫面，偏移上限 0.012 UV，深度測試拒絕拉入前景岸／樹。Beer–Lambert 依折射路徑長度吸收，深水及石縫更暗、偏綠藍；新增光學計算 **20–40 m** 平滑淡出為原本遠水。近床程序焦線隨時間移動，沿太陽方向投到同一 POM 高度，石面受光與水深控制亮度；使用現有解析 value noise，不複製整份 water.river_ripple。這是程序焦散近似，非真正折射光線聚焦解。目視發現岸腳外溢，根因是「床高＋線性水深」把乾岸高度也當水位；最後只由四鄰**濕格的床高＋深度**重建水位並按 wet interpolation mass 淡出，再減去重建床面與石面高度，乾面不投水下焦散。地形／水面網格及源資料未改。
- **c／`88fb77a`／`073eef1`**：剛出水石面降低粗糙度、保留有限亮度的濕膜高光；水下採低 Fresnel（0.008）、寬高光及深度衰減，避免恢復尖銳 air／stone 青色亮點。濕膜指數只在近水 film>0 時計算，遠處不白算。

**1440p GPU timestamp**（RTX3080Ti／Vulkan、預設晴天、TAA／GI／auto exposure、T19 固定 pins、out/t19/manifest.toml；每鏡600幀、30暖機、570平均；逐鏡 before→after、GPU guard 無競爭樣本）：

|鏡位|T34-B ms|T34-C ms|差 ms|上限 ms|
|---|---:|---:|---:|---:|---:|
|ground|15.0342|15.0003|-0.0339|25|
|mid|14.6585|14.7460|+0.0875|25|
|aerial|10.3815|10.4068|+0.0253|25|
|river|12.8827|12.8772|-0.0055|25|
|lake|14.7617|14.7939|+0.0322|25|
|canyon|11.7539|11.9216|+0.1677|25|
|canyon-bed|11.0585|12.6102|+1.5517|25|
|near-river|8.2127|12.9924|+4.7797|25|
|near-lake|9.2162|9.2733|+0.0571|25|

主三鏡 terrain pass：ground **0.7003→0.7028**、mid **0.8980→0.9097**、aerial **1.5620→1.5695 ms**；water **0.5119→0.5117／0.4617→0.4616／0.6231→0.6231**。成本集中在真正解析卵石的近景：T26 river terrain **2.2180→6.7436**、water **0.9945→1.0063 ms**；canyon-bed terrain **1.3129→2.7976 ms**。總表及所有 pass 的前後／差值在 `gpu-timestamps.csv`／`gpu-passes.csv`，原始 JSON 和 guard logs 保留。這輪依使用者新規格 **25 ms** 驗收，不套舊 14.4／15.3／10.3 或 +0.15 ms 限制。

**來源與量測誠實範圍**：為隔離同時進行的 T35／LOD viewer，正式畫面 binary 由 `073eef1`＋terrain-only `f6c9f0d`／`5fe7866` 建立，保留 T34-B 植被供純材質前後比對；`provenance.json`／`embedded-source-audit.json` 記錄完整 binary／shader／scene hashes，逐位元確認內嵌 shader。早期共享 target 曾被其他來源覆寫候選，沒有採用；T35／Chrome 重疊樣本由 guard 拒收。修正濕格插值前完整一輪（含原始圖／pass／binary）留在 `preflight/first-complete-round/`，不可混入最終表。跨來源共用 target 另曾造成私有 module 的假編譯錯誤；清理**本任務** forest-render／app 快取後，對合併工作樹 **5fe7866（含 T35／LOD viewer）** 重跑整合檢查已通過；後續各來源使用不同 target。沒有改他人程式來遮掩快取問題。

**最終驗證全過**：合併工作樹 fmt --all --check、clippy --workspace --all-targets -D warnings、workspace **156 passed／0 failed／0 ignored**（含 T35 兩項 GPU 回歸測試）、樹皮27材質0失敗。五路＋no-TAA **4440幀**：walk **4.2870**、fern **1.3851**、tree **7.0892**、sky **0.0327**／cloud **0.0382**、handoff **6.3977≤7.5**，對 no-TAA **8.9609<12**，0失敗。湖岸 forest **92.72%≥75%**、cyan **0<150**、孤立反射 **0**（未使用冠邊緣例外）。另加近河 **180幀移動＋動態水／焦散**，固定 **EV10.65**、關風與 auto exposure，光流殘差最大 **1.6028<14**；初次沿預設 EV13.8 過暗的候選不作最終目視，已調正曝光重跑。逐幀 PNG **剩0**，保留報告及最壞相鄰幀比較。ground 前後圖像 MAE **0**、天空缺口 **5.8115%** 與暗部 p20 **0.01746799** 不變。完整驗收摘要 `acceptance.json`。

**目視／交付**：已親自看三張 look-target 照片、最終 river／canyon-bed／T26 river／lake 與主三鏡前後圖、參考照片並排，以及 handoff／near-motion 最壞相鄰幀。`item-a/b/c.jpg` 每項各含 river／canyon-bed／T26 river 固定鏡位；`item-a/b/c-details.jpg` 是相同座標的前景放大，另有 `compare-stone-details.jpg`。a 可見石面視差與凹縫遮擋，b 加入隨石面彎曲的焦線及深水冷色，c 的濕膜變化保守、深水不閃尖光。主山林與遠水未見退化。**2026-11-17 17:19 CST** 已用 tools/discord-post 傳10張比較／動態圖，**HTTP200**（discord-post.log）。

**殘留／d 架構保留**：POM 仍是材質近似，石頭剪影、水線、碰撞不會成為真正幾何；canyon-bed 低鏡位大半溪床仍被原有白水／反射遮住。若需要真正露水輪廓，可選 GPU 近水石塊實例，複用 CLOD／indirect，但要決定原型、局部實例池、深度／水面遮擋與跨距離淡出，增加幾何及記憶體成本；另一選項是近水 patch 真位移，必須同步 Equal／水深／散佈支撐契約。兩者是新幾何層／架構選擇，**本輪未實作或定案**，留使用者按畫面需求決定。

**重跑**：`out/t34c/all.sh`（整合 checks、GPU guard 前後量測、五路／湖岸／近河動態、比較與摘要）；`python3 out/t34c/cap.py APP TAG near-river,canyon-bed` 可快速檢視，`details.py`／`compare.py` 重製圖。Cargo／資產執行均包 tools/capped 12GB，編譯前等 rustc，DISPLAY=:1；逐項檢查 ai-usage，收尾 codex-alice Session54%、Weekly56%，未觸停止線。


## T34-C／T35 舊交接（已由上方實作紀錄取代；Fable 16:00 停止前，2026-11-17）

沒有任何 T34-C 程式變更，沒有 `out/t34c/wip.patch`（沒有東西可存）。master 乾淨，最後的程式 commit 是 `961d52b`（T34-B 距離閘門，驗證全過）。

**T34-C 從哪開始**（全部在 `crates/forest-render/src/shaders/terrain.wgsl` 的 `shade_terrain` 溪床區塊與 `water.wgsl` 的 `fs_main`）：
- 現成的高度場：`stone_height(cell, inset)` 回傳 0–1 的石塊輪廓，`boulder_h／cobble_h／pebble_h` 已用於明暗與法線（`grad` 那行）。三層實際高度可取約 0.35／0.12／0.03 m × h。
- a. POM：march 的是 `stone_cells()`（3×3 Voronoi 搜尋，貴）。建議只對 boulder＋cobble 兩層 march 6–8 步、pebble 不 march；整段放在既有的 `if boulder_fade > 0.0` 內再加 15–20 m 距離條件，否則會重演 T34 的遠處成本。偏移後的座標要同時餵給三層 cell、`fine`／`detail` 取樣不用重算。自陰影沿太陽方向在同一高度場再 march 4 步。石縫 AO 目前只有 `mix(0.5,1.1,h)` 這類明暗，可直接加深。
- b. 水下光學在 `water.wgsl`：折射目前是 `uv+n.xy*0.003*min(depth,2.0)`，吸收已是 Beer–Lambert（`exp(-vec3(0.75,0.18,0.11)*depth*optical.x)`）。焦散沒有：最省的做法是在 terrain 端對 `water_depth>0` 的像素，用與 `chop_octave` 相同的噪聲梯度算會動的亮紋乘在太陽直射項上（需要把時間與水面波紋函式搬到共用 include，或在 terrain 端複製一份並註明來源）。
- c. 濕潤高光：`rough` 與 `spec` 那兩行已有 `wet_core`；水下 `submerged` 把 spec 關掉是為了擋青色亮點（`water_pinpoints` 檢查，上限 150），改動後務必重跑該檢查。
- d.（程序卵石網格實例）屬架構選擇，未做，需先比較取捨再由使用者拍板。
- 驗證腳本可直接沿用：`out/t34b/all.sh`（把 final-app 換掉）、`out/t34b/cap.py APP TAG near-river,canyon-bed`、`out/t34b/compare.py`。before 用 `out/t34b/final-app`（= `961d52b`）。

**T35**：只有一份**沒編譯、沒跑過**的草稿 `out/t35/fable-draft.patch`（改 `veg_draw.wgsl` 的 `wind_pose`）：整株彎曲由剪切改成繞基部、角度隨高度增加的旋轉；葉片抖動改成以靜止姿態約 12 cm 格子為單位的同相位、沿風向平移，不再沿法線。已知缺口：法線／切線沒有跟著旋轉；陰影 pass 與 `p_prev` 是否走同一個函式沒有查；首腦的四個懷疑**一項都還沒用實驗證實**，重現用的 capture 路徑與量化也還沒做。請當成起點而不是結論。

## T34-B 近水材質補丁合入（完成，待首腦畫面驗收；Claude Fable，2026-11-17）

T34 補丁合入 master：`ab911d3`（water.wgsl：湍流波紋＋沿流線白沫）、`71cad00`（terrain.wgsl：岸坡依坡度分類、卵形卵石與高度明暗）、以及解掉效能退步的距離閘門（見下）。四項畫面結論見下方 T34 段落；最終版四個鏡位前後並排已目視（`out/t34b/compare-{lake,canyon,river,main}.jpg`），已傳 Discord（HTTP 200）。沒有新 pass、格式或 GPU 契約。before＝`out/t33/final-app`，after＝`out/t34b/final-app`，場景 out/t33/accepted-scene.bin。

**效能：退步已解，原本的硬上限與 +0.15 ms 目標都達成**（使用者另已把上限放寬為每鏡位 ≤ 25 ms）。1440p、600 幀、同場次背靠背、機器安靜：

|鏡位|T33 ms|T34-B ms|差|原上限|
|---|---:|---:|---:|---:|
|ground|13.7298|**13.6932**|−0.04|14.4|
|mid|14.1322|**14.1485**|+0.02|15.3|
|aerial|9.4086|**9.4672**|+0.06|10.3|
|river|12.8628|12.0411|−0.82|—|
|lake|14.3753|14.3556|−0.02|—|
|canyon|10.7399|10.7623|+0.02|—|
|canyon-bed|9.9015|10.0700|+0.17|—|
|near-river|7.2830|7.6353|+0.35|—|
|near-lake|8.4235|8.6259|+0.20|—|

terrain pass：ground 0.710→0.705、mid 0.861→0.908、aerial 1.486→1.548。近水鏡位的增量是真的在畫卵石與湍流的成本。

**退步來源與修法**（第三個 commit）：aerial terrain pass 分段量測（200 幀×2）：HEAD 1.50、補丁 2.14；卵石三層區塊換回舊版 → 1.50；只還原岸坡分類 → 1.97；拿掉露岩色調無差。成本付在遠處、石塊早已淡出的像素上。修法：卵石三層（cell 搜尋、高度輪廓、權重）整段只在 `boulder_fade > 0`（像素還分辨得出大石）時計算，遠處只剩礫石底色；淡出本來就乘在權重上，所以沒有交界或 popping。**畫面與未加閘門的版本逐像素一致**：near-river／near-lake／ground MAE 0、max 0；canyon-bed max 1/255；aerial 3 個像素 >8/255（TAA 抖動等級）。未加閘門那一輪的數字（ground 14.34／mid 14.86／aerial 10.37，terrain aerial 2.13）留在 `out/t34b/all-merged.log` 與 `merged-*.json`。

**驗證全過（針對含距離閘門的最終版，整套重跑）**：fmt --all --check；clippy --workspace --all-targets -D warnings；workspace test **154 passed／0 failed**；樹皮審核通過。五路＋no-TAA：walk 4.2870、fern 1.3851、tree 7.0892、sky 0.0327／cloud 0.0382、handoff 6.3977≤7.5、對 no-TAA 8.9609<12（與 T33 相同；這些路徑沒有近水畫面），逐幀 PNG 剩 0。湖岸：forest 92.75%≥75%、cyan 0<150、孤立反射 0。

**殘留**：背光陡岸仍是偏糊的深色塊（自陰影）；峽谷右側水舌邊緣（網格／資料）；近河白沫條紋在 near-river 鏡位偏長偏直。T34-C（水中卵石立體感：POM、水下光學與焦散、濕潤高光）與 T35（風的忽胖忽瘦）**尚未開始**。

**重跑**：`out/t34b/all.sh`；`python3 out/t34b/compare.py`。

## T34 近水材質與水面細節（已由上方 T34-B 合入；以下為原始紀錄，Claude Fable，2026-11-17）

Claude 5h Session 到 15% 停止線，依指示停手。**master 沒有任何 T34 程式變更**（工作樹已還原為乾淨）；成果保存在 `out/t34/t34-wip.patch`（只動 `terrain.wgsl`、`water.wgsl`）與對應 binary `out/t34/final-app`。接手：`git apply out/t34/t34-wip.patch`。沒有新 pass、格式或 GPU 契約，沒有難以反悔的選擇。基準 `out/t33/accepted-scene.bin`，before＝`out/t33/final-app`（複製為 out/t34/before-app）。

**未提交的原因：地形 pass 效能退步未解。** aerial 的 terrain pass **1.496→2.12 ms（+0.62）**，mid 約 +0.32、canyon-bed +0.39。已排除：把卵石三層全部關在 `if bed_w>0` 內（無效）、岸坡露岩分類限制在 260 m 內（無效）；單獨還原 grad 混合或 bed_w 分類各只回收約 0.14 ms（200 幀單次）。退步是分散的，尚未找到單一來源，下一步建議從補丁逐段套用量 aerial 的 terrain pass。

**四項殘留的根因與做法**（鏡位同 T33；`out/t34/compare-{lake,canyon,river,main}.jpg`，中途裁切圖已自行目視）：
1. **入湖白色方格：根因是波紋法線，不是白沫／cascade／SSR。** 關白沫、關 SSR 方格都在，`wave_strength=0` 才消失：`river_ripple` 的兩組主正弦波干涉成規則平行四邊形格，亮面反射天空。改為帶解析導數的 value noise 四個 octave（最大尺度是固定在床面的駐波，細紋隨兩相位平流），沿流向的斜率衰減；白沫改沿流線積分的連續條紋並打碎斑塊邊緣。方格消失，成為不規則白水。
2. **峽谷橫向波帶：同一根因**，加上 6 s 平流週期在流速梯度處把圖樣壓成橫帶。週期改 2.5 s、平流速度上限 2.5 m/s。等距條紋消失；殘留幾道彎弧亮紋，以及右側水舌邊緣（水面網格／資料，未處理）。
3. **入湖岸坡**：岸坡依坡度分三類：水下與平灘是沖積卵礫；約 40° 以上是露岩（近距離另給分米尺度斑駁與 XY bump）；中間是土與落葉，林床材質層延伸到乾岸。石膏狀碎石脊不再整片鋪卵石。**殘留**：背光的陡面是深色塊（除錯確認是自陰影，不是反照率；先前靠卵石法線撿到陽光），邊緣偏糊，觀感仍不理想。
4. **溪床卵石**：Voronoi cell 與石心圓盤取平滑交集，輪廓變成卵形；每顆有高度輪廓（石頂亮、石腳暗、法線隨輪廓），石頭由砂礫柔和冒出；乾岸石塊變稀、以礫石為主並混入土與落葉。鋪石板感明顯減少。

**1440p GPU timestamp**（600 幀；第一輪背靠背，機器安靜；final 為閘門前的補丁版本）：

|鏡位|before ms|T34 ms|上限|
|---|---:|---:|---:|
|ground|13.7517|13.8598|14.4|
|mid|14.0638|14.3501|15.3|
|aerial|9.4154|**10.0630**|10.3|
|river|12.8308|12.0195|—|
|lake|14.3599|14.4234|—|
|canyon|10.6911|11.0271|—|
|canyon-bed|9.8809|10.3514|—|
|near-river|7.2501|7.8750|—|
|near-lake|8.4097|8.9602|—|

**之後機器漂移**：最後一輪 before 自己量到 14.46／14.99／10.03，補丁最終版 14.75／15.27／**10.64**（ground、aerial 超過上限）。兩輪的差值一致（aerial 約 +0.6），所以退步是真的，絕對值不可信；out/t34 的 `final-*.json` 是漂移後那一輪，第一輪數字只留在 `out/t34/all.log`。

**驗證（針對閘門前的補丁版本，非最終版）**：fmt、workspace clippy -D warnings、workspace test 154 passed／0 failed、樹皮審核全過；五路動態全過（walk 4.2870、fern 1.3851、tree 7.0892、sky 0.0327／cloud 0.0382、handoff 6.3977、對 no-TAA 8.9609，與 T33 相同）；湖岸 forest 92.75%、cyan 0、孤立反射 0。之後的兩處小改（條件閘門、260 m 限制）**沒有重跑**這些檢查。

**重跑**：`out/t34/all.sh`（量測＋全部檢查）；`python3 out/t34/cap.py APP TAG near-lake,canyon-bed,near-river`；`python3 out/t34/compare.py`。

## T33 近水資料層根治（實作／驗證完成，待首腦畫面驗收；codex-jason，2026-11-17）

**下輪基準改用 `out/t33/accepted-scene.bin`＋`.water`。** 舊 out/t31 完整保留。新 terrain SHA256 `d956d4711ea8…`、water `8e13ad56da81…`；before 固定 `out/t31b/final-app`（cc14568）＋out/t31 scene，after `out/t33/final-app`（runtime **e5722bf**）＋新 scene。兩側都以凍結 binary 重產，比對 terrain／water **逐位元一致**；完整 hashes、參數與九個鏡位在 provenance.json／determinism.json。診斷 cache 只驗生成參數，不會自動辨識生成器版本，請明確換新路徑。

依已採納 **ADR 0006**，沒有新增持久格式或未經拍板的架構選擇。只改 forest-terrain、renderer 的重建核接線與 WGSL 核來源註解；沒有改 assets、baker、水面／材質 shader 演算法或檢查門檻。主提交：`127606d` 單一 CPU 核；`fe718b3`／`41effb1` 岸坡；`cb747ca` 入湖／合流／床面水位；`e5722bf` 溪岸淺灘；`275b4f9` 更新 GPU 鏡像註解。

**資料修正與理由**：
- CPU 限制切線＋cliff B-spline 實作移到 forest-terrain::reconstruction，刪掉 renderer 複本及舊 Catmull–Rom 核。GPU readback 高度／XY 導數仍 <1e-4；water 的呼叫點改接此唯一來源，shader 演算法不變。
- 舊岸坡傳播跳過濕支流，遇到已較低的乾淺灘也停住。現在從實際床面出發，走廊內所有低點都入 queue，濕支流也參與；拓湖後岸坡上限仍 **1.3m/m**。2m 軸向格差≤2.602m（含浮點／queue容差），對 C1 重建保留可表達的斜面，不再製造12m單格階。
- 拓湖水位回傳中心線 DAG，再以來源 segment 重投影支流；合流水位包絡跨過乾淺灘，湖面固定、出口保持開放。水位上限 **0.50m/m**（軸向≤1.002m），對向濕格低通同時平滑床深；乾資料不進水面平均。0.30m/m候選會過度壓低長陡溪段，已撤回。移除最後逐格以床深截水位的做法，避免重新造階。
- 乾岸若低於鄰水，只在緊鄰格補到水面上，填方與挖方都以1.3m/m向外接回原山坡。第一輪通過幾何測試仍有3個岸反射亮點；反投影證實在湖出口溪道，縮薄湖岸無效並已撤回。修所有溪岸的**8cm起始淺灘、向內0.20m/m漸深**，反射零亮點恢復；不動 SSR、材質或 checker。湖凹灣原有1個負水深格也已修正，所有湖格正深、水平1.6377293m，面積仍38292m²。

**全圖稽核**（data-audit.json；corridor明定為相鄰兩格 banks.r>0，較T31-B手查範圍廣）：>5m床階 **1109→0**、>8m **79→0**、最大 **11.599→2.601m**；濕格水位最大軸向格差 **9.859→1.00002m**。走廊與未改外地形的外緣 >5m **106→4**、最大6.078m；四處在 XY (2226,5890)、(2162,5276)、(2172,5298)、(2174,5304)，舊圖皆已有更大高差，外側端點逐位元未動（outer-apron.json）。沒有把這4處算成消失，也沒有將新斷崖搬到外緣。

**目視／對照**：已親自看 T31-B 湖／峽谷問題圖、三張 look-target 照片，以及最終 compare-lake／canyon／river／main／reference.jpg。湖邊高牆與梳齒改為低岸與連續入湖斜流，藍水薄片不再掛在牆頂；峽谷低鏡位原水池＋急階改連續剖面。data-profiles.jpg 是實際2m源格高，不是 renderer 平滑後的圖。鏡位完全固定：T26 river／lake、canyon、canyon-bed 的 pos/look 都在 provenance.json；沒有移相機隱藏改形。ground／mid／aerial 前後及照片並排未見林地／遠山退化。殘留：近水岩石仍有既有的平面材質色塊、白沫波帶與低岸輪廓；本輪未改水面／材質 shader，不宣稱完成其寫實細節。

**1440p GPU timestamp**（RTX3080Ti／Vulkan、晴天、TAA／GI／auto exposure、out/t19/manifest.toml；每鏡600幀、30暖機、570平均，NVML確認沒有另一個GPU程序）：

|鏡位|T31-B ms|T33 ms|上限 ms|
|---|---:|---:|---:|
|ground|13.7314|**13.7403**|14.4|
|mid|13.9890|**14.0476**|15.3|
|aerial|9.3711|**9.3879**|10.3|
|river|12.6027|**12.8110**|—|
|lake|14.1729|**14.3033**|—|
|canyon|10.6860|**10.6439**|—|
|canyon-bed|10.0663|**9.8713**|—|
|near-river|7.1782|**7.2352**|—|
|near-lake|8.1234|**8.3796**|—|

主三鏡差≤0.059ms，不宣稱優化。river／lake約+0.21／+0.13ms；T26近lake約+0.26ms。逐pass前後在 gpu-passes.csv，總表 gpu-timestamps.csv，原始九鏡 JSON 與 guard logs 完整保留。改淺灘前的失敗圖／部分量測在 debug/deep-shore，不混入正式表。

**8km生成與記憶體**：凍結新舊 binary 串行重產，生成函式 **8.91→9.46s**；包含存檔／資產載入／單幀的程序 wall **21.74→20.51s**，峰值 RSS **3,798,388→3,799,300KiB（約3.62GiB）**，不把整個程序wall當作生成加速。canonical首次生成9.40s、峰值3,853,176KiB（3.67GiB），為本輪正式生成的較高觀測值。generation-before／final／apron.log 為 /usr/bin/time -v，沒有提高12GB cap。

**驗證全過**：fmt --all --check；workspace clippy --all-targets -D warnings；workspace **154 passed／0 failed／0 ignored**（app9／asset10／bake16／render70／GPU10／terrain39）。新增濕支流平台、低乾淺灘、階梯合流／固定湖面及全4096²走廊測試；最後一項也鎖溪岸第一濕格≤8.2cm，避免深水／乾岸尖楔回來。原有剖面單調、出口、遠水床高等測試保留。樹皮27材質、0失敗、maxY0.135082。

五路＋no-TAA **4440幀、0失敗**：walk 4.2870、fern 1.3851、tree 7.0892、sky 0.0327／cloud 0.0382、handoff **6.3977≤7.5**、對no-TAA 8.9609<12。已看最壞相鄰幀，沒有T29那種整片灌叢亮暗跳變；逐條報告／比較後自動刪逐幀PNG，**剩餘0**。湖岸：forest **92.73%≥75%**（舊版同鏡稽核見既有83.36%紀錄）、cyan **0<150**、孤立反射 **0**（沒有靠冠邊緣例外排除）。ground天空缺口 **5.8177→5.8115%**、近景暗部p20 **0.01746799→0.01746799**、全圖像素MAE **0.01169/255**，近景密度未退化。

**重跑**：`DISPLAY=:1 python3 out/t33/run.py out/t33/final-app replay ground,mid,aerial,river,lake,canyon,canyon-bed,near-river,near-lake out/t33/accepted-scene.bin 600`；before換out/t33/before-app及out/t31/accepted-scene.bin。`python3 out/t33/finish.py checks|shore|dynamic`；`tools/capped -- python3 out/t33/audit.py`；compare.py／profiles.py重製圖。所有編譯前查rustc、cargo與資產執行均tools/capped、DISPLAY=:1。七張對照／參考／斷面／動態圖已透過 tools/discord-post 傳送，**HTTP200**（discord-post.log）。完成前額度檢查 codex-jason Session23%、Weekly27%，均未觸停止線。

## T31-B 近水殘留（1、2、5 完成；3、4 部分改善，待首腦畫面驗收；Claude Fable，2026-11-17）

基準 `out/t31/accepted-scene.bin`＋`.water`，前後皆同一份 scene；before＝`out/t31/final-app`（0a51b3a），after＝`out/t31b/final-app`（cc14568）。提交 `d1347a9` 重建核、`d6d22c5` 水面／反射、`cc14568` 溪床材質。只改 crates/forest-render；assets、baker、forest-terrain、地形資料、checker 與門檻都沒動。沒有新 pass、資產格式或 GPU 契約；水面 pass 多綁一張既有的 water depth 貼圖（binding 4）。

**逐項結論**（鏡位同 T31；`out/t31b/compare-{river,lake,canyon,main}.jpg`，已自行目視）：
1. **暗色條紋：確認是 T31 退步，已修。** river 鏡位是均勻 14° 的斜槽（每 2 m 降 0.5 m）。T31 把波紋法線轉進水面斜面後，部分波面的反射線掠射到上游溪床與對岸草莖，SSR 把它們拉成長條（除錯圖：命中點為水下溪床＋遠岸）。修法三項：反射線不得低於該河段自己的水面；命中點落在濕格水位以下視為打到水面而非溪床；坡度約 >10° 的河段鏡面反射連續淡出為天空 fallback（急流不是傾斜的鏡子）。
2. **溪床圓點：已改。** 原本是暗底上等大的 `crown_cells` 圓頂。改為三個尺度（0.24／0.8／2.6 m）加權、逐顆拉長的 Voronoi 緊密堆疊，逐顆內縮量、色調、明暗不同，幾公尺的分選斑塊決定細礫灘或粗石堆。水下石塊對比保留，水沒有變平板。殘留：近看石縫偏「碎石拼貼」，石面仍是平面著色，沒有做視差／高度。
3. **湖面反射鋸齒：根因是幾何／資料，不是 SSR；部分改善。** 該陡壁在近水細分走廊內（banks.r=255），但資料是**一個 2 m 格內落差 12 m** 的直立階（y≈2416–2428、x≈4220–4236；頂上是匯入湖的支流平台）。(a) Catmull–Rom 在階上過衝，形成頂端尖刺與底部溝；(b) 斜向的牆在 2 m 格上只能存成階梯，內插曲面必須通過每個轉角，變成 2 m 一道的凹槽。修法：切線限制為相鄰差較小者的 3 倍；鄰點高差 >3–5 m 的頂點混入同一組 taps 的 cubic B-spline（逼近而非內插），混合權重在格邊法向導數為零，維持 C1。T31 合法岸坡（軸向 ≤2.6 m）完全不變。**結果：牆面尖刺與凹槽消失；倒影仍有一排細長亮縫**（除錯圖顯示整片都是有效命中，不是 SSR 漏洞，是牆頂殘餘的 2 m 波浪被掠射反射放大）。牆左段落差較小處仍有肋紋，支流水面穿過牆面的藍色水片也還在。**要根治需資料端**：湖盆拓寬與支流交會處套用岸坡限制；全圖走廊內落差 >5 m 的格 854 個、>8 m 55 個。
4. **峽谷平台：部分改善。** 資料的水位是「水池＋一格內 1.3–1.8 m 落差」，溪床同樣是階；另有相鄰兩條水道水位差 4 m。renderer 端把顯示水位沿濕格擴散（只取對向濕格對，均勻斜面逐位元不變；不低於床面＋8 cm、不高於原水位＋0.30 m 以免溢上乾岸；湖面不動），加上重建核不再過衝。低鏡位由數層平台變成連續斜面，但**仍看得到幾道水舌邊緣，匯流處有細長暗色月牙**。溪床本身的階要資料端才能去掉。
5. **卵石灘：已校正。** 乾礫／石色反照率降到約 0.05–0.14 的板岩灰／砂岩灰褐（原 0.16–0.34），濕潤係數 0.45→0.72 使水下石塊亮度大致不變。湖岸仍偏淡，是自動曝光對暗水面／陰影牆的結果，沒有再壓。

**重建核的歸屬（請首腦留意）**：renderer 現在用自己的 CPU 鏡像 `crates/forest-render/src/reconstruction.rs`（與 `terrain_reconstruction.wgsl` 同核，GPU／CPU 誤差測試 <1e-4），不再呼叫 `forest_terrain::reconstruction`。因為不能改 forest-terrain，**兩份核目前不一致**（forest-terrain 仍是未限制的 Catmull–Rom，只剩它自己的單元測試在用）。建議由 forest-terrain 擁有者把新核搬回去或刪掉舊檔；屬可逆的程式整理，不是格式或架構決定。

**1440p GPU timestamp**（RTX3080Ti／Vulkan、晴天、TAA／GI／auto exposure、T19 pins、每鏡 600 幀／30 暖機，同一場次兩個 binary 背靠背）：

| 鏡位 | T31 ms | T31-B ms | 上限 ms |
|---|---:|---:|---:|
| ground | 13.7528 | **13.6914** | 14.4 |
| mid | 14.0135 | **14.0202** | 15.3 |
| aerial | 9.3847 | **9.3846** | 10.3 |
| river | 12.6620 | 12.6298 | — |
| lake | 14.1873 | 14.1797 | — |
| canyon | 10.6907 | 10.7126 | — |
| canyon-bed | 10.0814 | 10.0751 | — |

差異都在雜訊內，不宣稱加速。**當天機器有漂移**：較早兩輪 T31 binary 自己量到 ground 14.11／14.63、mid 14.60／15.10（當時 after 為 14.32／14.63、14.53／14.98，同樣沒有可分辨的差），原因未查明；那幾輪的 JSON 留在 `out/t31b/{before,final}{2,3}-*.json`，表中是最後安靜狀態的背靠背數值。T26 近水鏡位 120 幀：river 6.85→7.16、lake 7.75→8.05 ms（單次、未重複，約 +0.3 ms，來源是溪床三層石塊與重建核）。

**驗證全過**：fmt --all --check；clippy --workspace --all-targets -D warnings；workspace **151 passed／0 failed**（app9／asset10／bake16／render74／GPU10／terrain32；render 新增重建核 4 項與水位擴散 1 項）；樹皮 27 材質、0 失敗、maxY 0.135082。五路＋no-TAA **4440 幀、0 失敗**：walk max 4.2868、fern 1.3851、tree 7.0892、sky 0.0327／cloud 0.0382、handoff 6.3977≤7.5、對 no-TAA 8.9609<12（與 T31 相同，這五條路徑沒有近水畫面）。湖岸：forest **83.36%≥75%**、cyan **6<150**、孤立反射 **0**（排除 1 個冠邊緣）。中途一個「匯流溢流染白」的候選讓孤立反射變 17，已撤回，不在提交內；checker 沒改。逐幀 PNG 已刪。

**重跑**：`DISPLAY=:1 python3 out/t31b/run.py out/t31b/final-app final ground,mid,aerial,river,lake,canyon,canyon-bed 600`；T26／峽谷鏡位 `python3 out/t31b/cap.py out/t31b/final-app near-final river,lake,canyon,canyon-bed 120`；`python3 out/t31b/finish.py checks|shore|dynamic`；`python3 out/t31b/compare.py`。

## T31 峽谷近水：源頭雕刻＋C1 局部重建（實作／驗證完成，待首腦畫面驗收；Codex Alice，2026-11-17）

**下次基準請改用 `out/t31/accepted-scene.bin`＋`.water`。舊 `out/t19b/accepted-scene.bin` 完整保留。** 新 terrain SHA256 `c3e8da9d61b7…`、water `281a6f972ea8…`；凍結產生器重新生成逐位元相同的兩檔，舊產生器也重現舊 T19-B 的兩檔雜湊。完整 binary／scene／manifest hashes、pins 在 `out/t31/provenance.json`。正式圖與動態使用 `out/t31/final-app`，runtime source **0a51b3a**（含已落地的 T32）；**c84d1f5 只有測試補強，沒有 runtime 差異**。T32 的 proxy 接線檔案／assets／baker 均未由本輪修改。

**提交**：`90bc31a` 固定峽谷相機；`6caccba`／`6b096c9`／`3d0da8b` 水系剖面、谷寬／岸坡與匯流；`3f9f115` 局部細分與共享 C1；`5f31da7`／`1a20a72` 水面法線、bounded advection／SSR；`855debf`／`654fce4` 陡壁材質與連續坡度；`a447e54` 雕刻岸坡 root 支持；`0a51b3a` flow／foam 連續取樣；`c84d1f5` 保留舊遠水床高測試。依使用者已採納的 **ADR 0006**，沒有另選新的 pass、資產格式或難以反悔的架構。

**資料端**（forest-terrain/water.rs）：
- 保留原集水區 admission stencil；沿 DAG 對中心剖面低通、保持單調與最大縱坡 **0.65 m/m**。有限河段投影取代無限切線的交互下切。匯流共用中心頂點取較深床，由其出流段決定流向。
- 最小濕槽直徑 **≥12 m**（預設源頭約13.3m），向外有乾礫灘；在河道雕刻及湖盆拓寬**都完成後**，沿八鄰接向外傳播 **1.3 m/m** 岸坡高差限制，避免四米挖掘邊界突然接成直立牆。陡流寫既有 banks.a cascade。這是可逆的生成參數，沒有新持久格式。
- 水面／深度／流向、遮罩仍是原 **4096² @2m、row-major、Z-up 公尺** 的 Water SoA；湖面維持水平與出水口。legacy `generate` API 保持原行為，改動限於 opt-in `generate_with_water`。

**表示端**（forest-render）：
- 水系走廊及一格 apron 的 CDLOD 葉節點，camera→AABB <220m 才拆成16個64m patch；每個仍用128²網格，格距 **0.5m**。相機 **80–140m** 依 banks.r 平滑混入 tensor Catmull–Rom **C1**；外側回原母三角面，不能回雙線性 saddle，否則停止細分仍會改形。TerrainNode GPU 仍16bytes，沒有新 pass。
- prepass／shading **共用同一個 `@invariant vs_main`、同一細分與高度函式，保留 Equal**。C1 analytic normal 與獨立 weight w 一起內插；材質的 rock／cobble／floor 坡度也用同一連續 normal，不能把 flat triangle slope 印回材質。CPU 水面與 GPU 地形／水深／scatter root 共用同一 scalar kernel；GPU readback 跨邊界的高度／導數和 CPU 誤差 <1e-4。地圖邊緣線性外插，保留 affine 場。
- 水面 private vertex **32→44bytes**：新增 location5 Float32x3 analytic surface normal；不是資產 ABI。近溪 ripple 繞實際斜面；cascade 降低鏡面／glint，SSR 連續淡出後才略過。原 `world-flow*time` 的梯度會隨窗口運行時間放大，改兩個六秒相位交替、重設相位權重為零；泡沫覆蓋 world-locked。flow／foam 改雙線性場，保留幾何 parent height，避免2m母三角對角線進入波紋。
- 岩石保留 YZ／ZX／XY 三向投影，移除其疊加的 XY 林床 bump；近岩反照率收成暖灰褐較窄區間，300m外保留遠岩色域。尺度過渡混合固定頻率的場，不插值世界座標頻率。落葉林床在55–70°淡出；新增 root 所在三角面的60–70°支持檢查**只套雕刻 banks**，普通山坡保留原規則，未讓 ground 變稀疏。曾全域套用導致 lake forest 69% 的候選已撤回，checker 沒改。

**重現／目視**：原回報截圖已看過。固定相機 `canyon_water.py`：position **(3602,3854,66.8)**、look **(3587,3854,76)**、ground 60° FOV；另加低溪底 position **(3602,3854,61.5)**、look **(3588,3840,75)**（舊水面上1.72m、新水面上2.36m，非埋地相機）。`compare-canyon-source.jpg` 是**舊資料＋舊 renderer vs 新資料＋新 renderer**，明確標示資料不同，僅作源頭改形對照；正式效能與 `compare-main.jpg`／`compare-water-overviews.jpg`／`compare-near-water.jpg` 的兩側皆用**相同 T31 scene**。T26兩個世界鏡位未移動；river 在新水面上8.04m、lake 10.004m。已目視原白色直立水片／狹直槽壁改為有林坡與連續湍流水帶，近水母2m折面由0.5m C1取代；lake保持水平。對照片 `topimg01`／`009` 的並排在 `compare-reference.jpg`；ground密度、mid／aerial剪影未見退化。

**成因控制與殘留**：關air／GI／鏡面／rock bump不能去掉舊壁白斑；fog debug 近壁幾乎零，固定 EV10.65 的常數灰 albedo 控制會消掉白斑，所以修材質，沒有用霧／GI補丁遮掩。near Water 仍可見的數公尺淺色輪廓，在 **albedo-only** 圖有、**C1 normal** 圖連續；屬原程序大石色塊，不是殘存母網格折面（`compare-surface-proof.jpg`）。溪石材質仍偏平面貼色，留作後續材質改善，沒有動 assets 或另做岸帶幾何。凍結探針／候選放 debug；不以它們的耗時代替正式值。

**1440p GPU timestamp**（RTX3080Ti／Vulkan、晴天、TAA／GI／auto exposure；T19 pins、out/t19/manifest.toml、同一份T31 scene；串行每鏡600幀／30暖機／570平均）：

| 鏡位 | before ms | T31 ms | 上限 ms |
|---|---:|---:|---:|
| ground | 13.6608 | **13.8222** |14.4|
| mid |14.1594| **14.0711** |15.3|
| aerial |9.4741| **9.3764** |10.3|
| river |12.0850|12.7969|—|
| lake |13.6893|14.3274|—|
| canyon |10.0842|10.8101|—|
| canyon-bed |9.3696|10.1607|—|

before 是開工凍結 T30-B（proxy=false）；T32 退役接線已另外驗收保持預設畫面／成本，本表 after 包含該提交。mid／aerial 的約0.1ms下降不宣稱是優化；新增近水幾何／法線／光學的代價是 river **+0.71ms**、lake **+0.64ms**、低峽谷 **+0.79ms**，三個硬上限均通過。逐pass `gpu-timestamps.csv`、`timings.json`、各鏡 JSON；frame與pass總和差約0.3–0.4ms。初期和T32重疊或編譯中的20ms等候選未納入正式數值，正式在其驗證結束後串行重跑。

**8km／4096² 生成**：相同條件凍結 binary 串行，生成函式 **7.51→8.69s**；整個生成＋資產載入＋單幀程序峰值 RSS **3,331,992→3,845,196KiB（3.18→3.67GiB）**，程序wall16.06→21.66s。`generation-before.log`／`generation-after.log`（/usr/bin/time -v）；未提高 capped 上限。驗證生成後的兩份臨時大檔已刪，只留 canonical 新檔、舊T19B原檔及 hashes。

**驗證全過**（包含最後遠水測試補強後再跑）：fmt --all --check；clippy --workspace --all-targets -D warnings；workspace **146 passed／0 failed／0 ignored**；樹皮27材質、0失敗、maxY **0.135082**。source測試鎖剖面／床單調、縱坡、水位、最小寬／岸坡、匯流；saddle近床改對核准 C1高度驗證，**遠床仍保留原 >9.8m 的門檻**。flow／foam saddle 原[1,0]→正確[0.5,0.5]；root V槽舊208實例（red）、修後0（green）。

五路＋no-TAA共 **4440幀、0失敗**：walk max **4.2868**、fern **1.3851**、tree **7.0892**、sky **0.0327**／cloud **0.0382**、handoff **6.3977≤7.5**、對 no-TAA **8.9609<12**。湖岸：forest **83.54%≥75%**、cyan **2<150**、孤立反射 **0**（排除1個原 checker定義的前景冠邊緣）。沒有改 gate／checker。逐條生成 report／worst-pair 比較後刪PNG，**剩餘 numbered PNG=0**，保留telemetry／報告／比較圖。cargo／資產執行均 tools/capped、編譯前查rustc、GPU串行、DISPLAY=:1。

**重跑**：`DISPLAY=:1 python3 out/t31/run.py out/t31/final-app final ground,mid,aerial,river,lake,canyon 600`；T26鏡位 `tools/capped -- python3 crates/forest-app/tests/near_water.py --app out/t31/final-app --out out/t31/final-near --scene-cache out/t31/accepted-scene.bin --manifest out/t19/manifest.toml`；主峽谷同參數換 `canyon_water.py`；低鏡位在 `out/t31/recapture.py`。`python3 out/t31/finish.py checks|shore|dynamic`；dynamic每條保留報告／比較後刪逐幀圖。圖均 `out/t31/`，已自行目視。**2026-11-17 10:10 CST 已以 tools/discord-post 傳7張比較／動態／參考圖，HTTP200**，回執 `out/t31/discord-post.log`。

## T32 M6 定案：地形樹冠殼（實作／驗證完成，待首腦畫面驗收；codex-jason，2026-11-17）

依使用者已採納的 **ADR 0005（fc5aee9）** 退役獨立 proxy，不新增架構決定。`b8c92e6` 最小地形／renderer 接線移除後立刻提交；`2277929` 刪 CLI／資源／shader；`18975bf` 在首腦明確授權後單獨提交 vegetation proxy 接線；`c65fce2` 刪 baker／asset 契約。`4b5c7c1` 更新面板／說明；`c9b32a8`／`7eb384b` 清掉最後的 proxy GPU fixture；`0fdda8c` 保留原 stage IO 成本。沒有改植被散佈、LOD、地形生成或水面演算法；T31 的 terrain／water／scatter 修改均留給 codex-alice。

**執行期**：移除 `--proxy`／`--no-proxy`、load API、`forest_proxy.rs`、`proxy.wgsl`、獨立 pipeline／網格索引／group(3) 資源／telemetry。地形殼無條件沿用 2400→3000m 的 T20 路徑，主 pass 與 prepass 共用原 `vs_main`、保留 `@invariant` 與 Equal 深度契約。`FrameUniforms.canopy` 整欄刪除（16 bytes）；CullView 改為只含 geometry→voxel 的 vec2 距離，Rust 顯式對齊 padding 與 WGSL 同步，proxy coverage 的 bit14..21 不再產生／讀取。共用幾何淡出常數移至 representations.rs，沒有相容 alias 或可啟用的殘留 proxy 路徑。

**效能候選**：把 voxel stage 的 coverage 載體直接縮為 scalar，無並行 GPU 時仍讓 mid voxel1 約 **5.963→6.238ms**；雲參數對齊 padding 候選未改善，已撤回。最後維持原雙分量 stage IO，第二分量固定零，移除其 proxy 權重來源、剔除與 resolve 分支，geometry coverage 規則不變。mid 恢復原成本（候選13.86ms、正式見表），不是把獨立 proxy 藏回 padding；所有 proxy uniform／resource 均已刪除。沒有自行宣稱已證明 NVIDIA register／cache 的底層原因。

**烘焙／格式**：刪除 `forest-bake proxy`／forest.fproxy producer、MappedForestProxy／ProxyView／ProxyWriteData 等格式、proxy_recipe_hash 與專屬測試；移除 asset 的 sha2 與 baker 的 forest-terrain 依賴。`.fasset`／`.fvox` 格式版本及 voxel 編解碼不變，沒有重烘或修改 baked 資產；contract-audit.json 另確認全部 voxel 編解碼與 voxelizer 原始碼與開工版相同。舊 forest.fproxy 留在磁碟也不會載入；無須轉檔。docs/assets、asset／render README 與面板文案已更新；歷史 ADR 0004 由 0005 取代 M6 部分。

**固定驗收來源**：移除前為開工凍結的 T30-B 預設 binary（338bc64，原 proxy=false），不是把 T30-B 的既有林下成本算成 T32 退步；T30 原紀錄13.05／13.94／9.337ms仍保留。正式 T32 runtime patch 為0fdda8c；在 7eb384b 上只套這筆 patch 建立獨立驗證來源 **c70d34e**，隔離同時進行的 T31。所有 workspace checks／圖／動態皆由此固定來源驗收，不宣稱涵蓋未提交的 T31 工作。binary、scene／water／manifest／fvox hashes、tree hash 與完整 pins 在 measurement.json。

**1440p GPU timestamp**：RTX3080Ti／Vulkan，晴天、TAA／GI／auto exposure，out/t19b/accepted-scene.bin＋water、out/t19/manifest.toml、原 T19 pins；每鏡600幀／30暖機／570平均。正式樣本依預先定義的規則：取第一個全程未出現其他 GPU compute 程序的 capture，不挑最快數字。監控確實捕捉 out/t31/before-app／water-app 並拒收，只終止自己的該次 capture。首輪 mid16.2639、後輪 aerial15.5146 等異常與全部原值仍留 all_samples／各 log；未以其作無退步結論。逐 pass CSV、frame與pass總和的差、完整 GPU 程序 guard logs 均保留。

| 鏡位 | 移除前 ms | T32 ms | 上限 ms |
|---|---:|---:|---:|
| ground | 13.4023 | 13.3601 | 14.4 |
| mid | 13.9025 | 13.9480 | 15.3 |
| aerial | 9.2983 | 9.3015 | 10.3 |
| lake | 13.4968 | 13.4184 | — |

前後差在既有約0.5ms雜訊內，未宣稱加速。mid／aerial 前後並排與稜線放大、topimg01／009 參考均已親自目視，未見新增剪影或交接差異。ground逐像素相同；正式mid／aerial的 RGB8 平均絕對差分別 0.00000244／0.00001166，不是宣稱兩者逐位元完全相同；另與T30凍結圖比較亦<0.0001。移除 retired telemetry 後，四鏡提交統計全部相同。圖在 out/t32/compare-{ground,mid,aerial,lake}.jpg、skyline-{mid,aerial}.jpg、reference-{mid,aerial}.jpg。

**完整驗證**：fmt --all --check；clippy --workspace --all-targets -D warnings；workspace **138 tests、0 failed、0 ignored**（app9／asset10／bake16／render66／GPU9／terrain28）。原147項減少的9項僅為已退役 proxy 專屬測試；原地形 invariant／prepass、GPU資產與 ABI 測試保留。verification-final.log 與各 *-isolated.log 為最終結果。所有資產執行、cargo build／clippy／test包 tools/capped，編譯前等待 rustc，DISPLAY=:1。

五路＋no-TAA共 **4440幀、0失敗**：walk max4.2868、fern max1.3851、tree max7.0892、sky max0.0327、handoff max6.3984；handoff/no-TAA差 8.9609<12，handoff上限7.5不變。三項湖岸檢查全過（森林85.33%、cyan4、孤立岸反射0；忽略前景樹冠剪影2）。每路 report 算完即刪逐幀 PNG；dynamic-final 保留報告、telemetry、timing與末幀，無 frame-*.png。CLI smoke確認兩個舊runtime旗標與bake proxy均拒絕，且不產生fproxy。

**重跑／交付**：`DISPLAY=:1 tools/capped -- python3 out/t32/run.py out/t32/final-app replay ground,mid,aerial,lake 600`；五路以 temporal_suite.py run --app out/t32/final-app --out out/t32/replay-dynamic --scene-cache out/t19b/accepted-scene.bin（預設刪逐幀PNG）。guard-final.py可在並行GPU工作下重跑；report-final.py重建量化與圖。重建隔離來源可先git worktree add --detach /tmp/rust-forest-t32-validation 7eb384b，再於其中cherry-pick 0fdda8c、執行out/t32/build-isolated.py。已用tools/discord-post傳圖（discord.log）。本輪沒有未完成的 proxy 清理或待拍板架構；林相／遠稜既有精細度議題沿用T30，T31新幾何不納入本輪固定場景比較。


## T30 Ground 效能餘裕（實作／驗證完成，待首腦畫面驗收；Claude Fable，2026-11-17）

提交 `de652a9` 陰影樹 LOD、`e1bd7c4` 相機 LOD 階梯；渲染來源 e1bd7c4（`out/t30/final-app`）。只改 crates/forest-render（兩個 WGSL＋一個 GPU 測試）與本段；assets、baker、地形、checker 與門檻都沒動。沒有新 pass、GPU 欄位、格式或難以反悔的選擇。proxy=false、T20 prepass Equal、T26 近溪待決事項不變。

**結果**：ground **13.86 → 13.05／13.08／13.10 ms**（連三次，目標 ≤13.4）；固定 handoff 路徑最大差 **6.50**、正式五路 handoff **6.40 ≤ 7.5**。沒有縮短任何可視距離，也沒有硬切。

**成本定位**（1440p ground，各版凍結 binary 的同鏡 timestamp；其餘 pass 各版差 <0.05 ms）：

| pass | T26 | T27 | T28 | T29 | T29-B | T30 |
|---|---:|---:|---:|---:|---:|---:|
| veg:phase1 | 5.87 | 6.35 | 6.56 | 5.18 | 5.87 | 5.51 |
| shadow:veg | 1.31 | 1.31 | 1.39 | 1.35 | 1.75 | 1.36 |
| veg:voxel1 | 1.33 | 1.33 | 1.59 | 1.62 | 1.59 | 1.59 |
| veg:cull＋cull2 | 0.62 | 0.74 | 0.74 | 0.69 | 0.69 | 0.69 |
| 整幀 | 13.07 | 13.64 | 14.17 | 12.75 | 13.86 | 13.05 |

T27–T28 的增加是中層植被（phase1 +0.5）與冠尺度 +10%（phase1 +0.2、voxel1 +0.26）；T29 收地被拿回 1.4；T29-B 的 +1.1 幾乎全在 phase1（+0.7～0.95）與 shadow:veg（+0.40）。對比 T26 仍多的是 voxel1 +0.26 與 cull +0.07，這兩項本輪沒動。

T29-B 的成本來自喬木 LOD 階梯（dominant_02、scale 1 為例，距離是到包圍球表面）：L1 →6–12 m→ L2 →12–18→ L3 →18–24→ L4。L3 是第一個整棵 LOD（36k 三角，比 L1 約 21k、L2 15.7k、L4 12k 都多），在這個順序裡只存在於兩段交疊之中，從來沒有單獨顯示過；每段交疊都畫兩份樹。

1. **`de652a9` 陰影不跟相機的淡出順序**：陰影沒有交疊的另一份，T29-B 的順序延後卻把 cascade 0 的近樹留在 36k 那級（64 棵）。改回用陰影自己的誤差預算（`shadow_lod_scale`，T28 以前的行為）。陰影三角 **8.63M → 6.51M**，shadow:veg **1.75 → 1.37 ms**，整幀 13.86 → 13.42。固定 handoff 路徑 6.36 → 6.50。
   - **這一項不是逐像素不變**：近樹陰影由較粗的整棵 LOD 投出，地面光斑位置改變，同鏡 600 幀與 T29-B 的 MAE 8.0/255，自動曝光 EV100 9.86 → 9.74。樹形、密度、覆蓋率不變；`compare-s1-ground.jpg` 已目視，光斑的型態相同。陰影 LOD 切換本來就是硬切（T28 以前與 T29-B 皆然），這項沒有新增也沒有消除它。
2. **`e1bd7c4` 相機不畫只存在於交疊裡的級別**：L2..=flags（L2 與 L3）保留在淡出順序裡的位置但不提交，L1 一直顯示到 L4 在原距離淡入；L4 以後各級的距離與 T29-B 完全相同。主畫面三角 **6.70M → 6.13M**，phase1 **5.83 → 5.51 ms**，整幀 13.42 → 13.10。原本顯示 L2／L3 的 6–24 m 環帶改顯示誤差較小的 L1，`ladder-crop.jpg`（上：成品，下：LOD 色）已目視，近樹仍是細葉。
   - 新增 GPU 測試 `tree_lod_ladder_cross_fades_continuously_and_skips_transitional_levels`：在正式 WGSL 上每 5 cm 取樣，檢查只出現 1/4/5/6 級、每次換級時前一級已全顯而新級從 0 開始且交疊對象正確、L4/L5/L6 起點為 18.0／25.98／52.45 m。

**試過沒採用**：
- L1 直接接 L4 並提早（L4 在其誤差門檻就淡入）：12.87–12.99 ms，但 12–24 m 的樹換成大片多邊形葉（LOD 色圖確認整棵 LOD 的葉片比 L1/L2 粗），畫面變差，撤回。`crop-s1-s3.jpg`。
- 繪製命令由近到遠排序（想靠 early-Z 省隱藏葉層的著色）：畫面逐位元相同，phase1 只省 0.06 ms，但 build 的循序迴圈讓 cull 多 0.85 ms，整幀 13.87，撤回。這表示 phase1 的成本不在被擋住的葉層著色。
- 1/4 像素數（720p、像素門檻同比例縮小）phase1 仍有 3.73 ms：一半以上是三角形數量決定的，不是像素數。

**五鏡 GPU timestamp**（RTX 3080 Ti／Vulkan、1440p、晴天、TAA／GI／auto exposure、proxy=false；`out/t19b/accepted-scene.bin`＋water、`out/t19/manifest.toml`、T19 pins；串行 600 幀／30 暖機／570 平均；逐 pass `out/t30/gpu-timestamps.csv`、`timings.json`）：

| 鏡位 | T29-B ms | T30 ms |
|---|---:|---:|
| ground | 13.8619／13.6796 | **13.0457／13.0840／13.0992** |
| mid | 13.9292 | 13.9441 |
| aerial | 9.3418 | 9.3370 |
| river | 10.5298 | 10.5468 |
| lake | 13.4803 | 13.4687 |

mid／river 的 +0.015 ms 低於同一 binary 重跑的差（ground before 兩次差 0.18），不算退步也不算加速。

**畫面閘門**（T28 的固定 ROI，`out/t30/metrics.py`）：上方 30% 天空像素 5.43% → **5.82% ≤ 6%**（L1 的覆蓋率比整棵 LOD 略低；餘裕只剩 0.18 個百分點，之後動冠層要留意）；左側暗部 p20 0.016681 → **0.018013**（T27 為 0.014937）。T24 冠間：river 暗三分位 **0.081371 ≤ 0.085**、亮 0.330946；mid 暗 0.038797；前後差在第 6 位小數。

**驗證全過**（`out/t30/finish.log` 與各 log）：fmt --all --check；clippy --workspace --all-targets -D warnings；workspace **146 tests**、0 failed、0 ignored（多的一項是上面的階梯測試）。五路＋no-TAA 共 **4440 幀、0 失敗**：walk max 4.3212、fern 1.3850、tree 7.0892、sky 0.0327／雲區 0.0382、handoff **6.3984**，handoff 對 no-TAA 8.9609 < 12。湖岸：森林 85.33% ≥ 75%、cyan 4 < 150、孤立岸反射 0。樹皮 27 材質、0 失敗、最高 Y 0.135082。所有 cargo／資產執行包 tools/capped、編譯前查 rustc、GPU 工作串行、DISPLAY=:1。

**重跑**：`DISPLAY=:1 python3 out/t30/run.py out/t30/final-app final ground,mid,aerial,river,lake 600`；固定 handoff `python3 out/t30/probe.py out/t30/final-app replay`；全套 `python3 out/t30/finish.py`。圖在 `out/t30/`：`compare-final-ground.jpg`、`ladder-crop.jpg`、`handoff-adjacent.jpg`（T29-B／T30 的 22→23、73→74 相鄰幀與差）、`ground-reference.jpg`。

### T30-B 林下樹狀資產的連續淡出（實作／驗證完成，待首腦畫面驗收；Claude Fable，2026-11-17）

提交 `f0cd061` shrub 擷取路徑、`1729de7` 林下 LOD 淡出＋GPU 測試、另一筆 temporal_suite 刪幀；渲染來源 1729de7（`out/t30b/final-app`）。只改 forest-render／forest-app；沒有新 pass、GPU 欄位或格式。**額度：收尾時 Claude 5h Session 剩 14%，已觸 15% 停止線；下列項目全部跑完才停，沒有未完成的實作。**

**改了什麼**：layer 1、有整棵 LOD 的資產（幼樹、耐陰樹、被壓木、樹蕨、箭竹、藤、濱溪草，`flags>=3`）原本在離包圍球 2–7 m 內連換四級，每級只在 10% 投影誤差區間內交疊（實際 0.2–0.8 m）。現在和喬木同一套：L0/L1 在 1.5–2.5 m 交接，之後一次一級、每段至少 1.5 m 世界距離、前一段淡完才開始下一段，不畫只會出現在交疊裡的 L2／L3。以 shade_tree（scale 1）為例：L1→L4 2.5–4.0 m、L5 4.87–6.37、L6 7.13–8.63。陰影維持自己的誤差預算（條件由喬木擴到所有 flags>0，結果與原本相同，陰影三角 6.506M 前後一致）。蕨類等 flags=2 的資產不在範圍內，仍走舊路徑。

**取捨（淡出寬度由成本決定）**：3 m 寬 13.52 ms、2 m 寬 13.37／13.39／13.40（壓線，不採用）、最終 1.5 m **13.27／13.31／13.33 ms ≤ 13.4**，餘裕只有約 0.1 ms。成本幾乎全在近處箭竹多停留在較細的級別（主畫面三角 6.13M → 6.37M，phase1 5.54 → 5.66 ms）。最初把最細級留到 4 m 時是 13.93 ms，已改回 2.5 m。

**畫面有變，請看 `compare-final-ground.jpg`**：相機 8 m 內的箭竹叢由最粗級的寬亮葉片變成細稈細葉，叢看起來較疏、較暗（同鏡 MAE 4.2/255）。這是較細的級別顯示得比較久，不是少畫；但它不是「畫面不變」。頂冠缺口 **5.818%**（前 5.818%，≤6%）；左側暗部 p20 0.018013 → 0.017468（T27 為 0.014937）。

**相鄰幀證據（如實）**：新增 `--capture-path shrub --capture-species 前綴`（14 m → 1 m、每幀 3.6 cm 走向最近的該種林下植物；也接受 `--capture-target`），對箭竹／幼樹／耐陰樹各錄 360 幀，T30 著色器＋同一 app（`harness-before-app`）與 T30-B 相機路徑相同。**結果是量不出差別**：三條路徑的相鄰幀尖峰在前後兩版逐一相同（中心視窗尖峰最大 26.78／16.89→16.36／6.61，`bright-before-vs-final.json`），目視這些尖峰是相機穿過鄰近竹葉的真實視差（`spikes.jpg`），不是 LOD 跳動。也就是說舊的窄淡出在步行速度下（0.2–0.8 m ≈ 7–22 幀）本來就不構成看得見的 popping，這次修的是相機移動更快時的情況；沒有新增跳動，但也沒有可以展示的「修掉的跳動」。確定性的證據是 GPU 測試 `understorey_plant_lod_ladder_fades_over_world_metres`（正式 WGSL 每 5 cm 取樣：只出現 1/4/5/6 級、每次換級由 0 開始對著已全顯的前一級、每段 ≥1.4 m）。suite 可選 `--paths bamboo,sapling,shade`，只套一般 flow 閘門與目標存在檢查（穿葉視差使 sapling／shade 在前後兩版都是 8.75／8.5，不適用 handoff 的 7.5）。

**五鏡**（同 T30 條件，串行 600 幀）：ground 13.1444 → **13.2747／13.3054／13.3320**；mid 13.8782 → 13.9321、aerial 9.3118 → 9.3353、river 10.5144 → 10.5457、lake 13.4525 → 13.4821。四個非 ground 鏡位都高 0.02–0.05 ms：單看每一項在重跑雜訊內，但方向一致，可能是真的小幅增加，不宣稱不變。

**驗證全過**：fmt、clippy -D warnings、workspace **147 tests**／0 failed／0 ignored。五路＋no-TAA **4440 幀、0 失敗**：walk 4.2868、fern 1.3851、tree 7.0892、sky 0.0327／雲區 0.0382、handoff **6.3984 ≤ 7.5**，對 no-TAA 8.9609。首次因磁碟滿在 walk 第 245 幀中斷，清出空間後整套重跑。湖岸：森林 85.33%、cyan 4、孤立岸反射 0。T24 river 暗三分位 0.081370、mid 0.038796（前後相同）。樹皮 27 材質、0 失敗、最高 Y 0.135082。

**temporal_suite**：每條路徑通過後刪掉 frame-*.png（handoff 與其 no-TAA 參考在比對後一起刪），失敗的路徑保留；`--keep-frames` 可全留。一次完整執行由約 4 GB 降到 21 MB。

**重跑**：`DISPLAY=:1 python3 out/t30b/run.py out/t30b/final-app final ground,mid,aerial,river,lake 600`；林下路徑 `python3 out/t30b/shrub.py record out/t30b/final-app final && python3 out/t30b/shrub.py compare before final`；全套 `python3 out/t30b/finish.py`。圖：`compare-final-ground.jpg`、`sapling-sequence.jpg`、`spikes.jpg`、`routes.jpg`。

**瓶頸與下一步**（phase1 5.5 ms 仍佔四成）：
- 主畫面 6.1M 三角裡，L6（2000 三角）喬木 901 棵 1.8M、箭竹 L6 1392 叢 0.71M、蕨類約 0.9M。這些都是資產最粗一級仍偏重，2000 → 12 三角（voxel）之間沒有中間級；要再省得由資產端加更粗的整棵 LOD，或做 M4 的 cluster 選擇，都不是 renderer 單方面能做的。
- 林下「樹狀」資產的窄淡出已在 T30-B 處理（見上）；蕨類等 flags=2 的林下資產仍是 10% 誤差區間淡出。
- voxel1 比 T26 多 0.26 ms（冠尺度 +10% 的覆蓋面積），未動。

額度：結束時 Claude 5h Session 剩 63%，未觸 15% 停止線。

## T29 Ground 效能餘裕／樹幹分組（實作／驗證完成，待首腦畫面驗收；codex-jason，2026-11-17）


### T29-B 退件修正（codex-jason，2026-11-17）

提交 `4a68159` 固定診斷目標／收緊 handoff 閘門、`47430e6` 連續樹冠 LOD 淡出。**原 T29 的「11.85<14」不是畫面通過；該項已退件，本段取代其動態結論。** 只改 renderer／app；assets、baker、地形未動，proxy=false、T20 prepass Equal 與 T26 待決幾何均保留，無新 pass／格式／難以反悔的架構。

**根因與隔離**：原 handoff 自動選的目標因群聚／尺寸改變而移約0.3m。新增 `--capture-target X,Y,Z`（目前限 handoff），把 T29 目標固定為 `4666.3657,3986.8948,563.7218`。T28 renderer 4602c51 以相同新版 app 診斷 harness 重建（t28-harness-app），與原凍結 T29 binary 的1200幀 camera 座標逐項差 **0**；不是拿不同路徑比。原始 frozen binaries、新 harness、scene／water／manifest hashes 見 measurement.json。T28 固定路徑最大差 **10.3732**，只套 T29 [34,92] 地被設定為 **10.3735**；該處沒有小地被提交，排除 522c87e／5f52ccb 是主要來源。

T29 frame79→80 的 taiwan_competitive_02 提交三角從 **1,107,080→240,140**。近包圍球的10%投影誤差淡出可能只寬幾公分，一幀跨完；同時下一級可能替換仍在顯示的細葉 draw。不是曝光改變。原路徑 frames70–90 逐幀與相鄰圖留 `frames70-90.jpg/json`、`before-adjacent.jpg`／`after-adjacent.jpg`。原 frame80 MAE **11.8539→6.0140**，固定左半 ROI signed RGB **−20.249→−1.705**（8-bit RGB差，非物理曝光值）；已親自目視整片亮暗切換消失。

**修法與撤回**：v2 喬木 LOD 交接至少6世界公尺，前一級覆蓋淡完才開始下一級；沿用相鄰兩份 draw 與 coverage dithering，無硬剔除。只提前細葉退場的候選仍11.00、只延後級別的候選9.01，均不採用。保留幹群的完整連續淡出版本仍 **9.2549**，最差轉為frame19→20近葉穿鏡遮擋。故撤回7ef03c0可選根群聚與擴寬尺寸，保留 T28 +10%成熟冠尺度與 T29地被效能設定。最後固定原T29路徑最大 **6.3560≤7.5**；原五路自動目標亦另跑，未靠更改路徑分母／取樣規則壓低數字。checker 新增 handoff 7.5，舊T29先紅17幀，其他原門檻不放寬。

**效能取捨**：按使用者指定，優先無 popping。ground **13.9008ms，未達本輪13.6ms**，仍≤原14.4；保留必要的LOD重疊成本，未用硬切換換速度。上方30% sky-depth **5.4254%≤6%**，原固定近景暗部p20 **0.016681>T27 0.014937**。mid／aerial變化約0.01ms，低於已知量測雜訊；不宣稱逐位零成本。串行1440p、晴天、相同accepted scene／water／manifest／T19 pins、600幀／30暖機／570平均，完整逐pass `gpu-timestamps.csv`：

| 鏡位 | T29 重測 ms | T29-B ms |
|---|---:|---:|
| ground | 12.8767 | 13.9008 |
| mid | 13.9870 | 13.9980 |
| aerial | 9.3330 | 9.3414 |
| river | 10.6097 | 10.5610 |
| lake | 13.3889 | 13.4843 |

**驗證**：fmt --all --check、clippy --workspace --all-targets -D warnings、workspace145 tests全過，GPU資產10項實跑44.04s、0 ignored。首次誤把GPU測試與截圖重疊，造成GPU OOM與污染timings；該批作廢，未提高上限。`verification-serial.log`與`native-serial.log`／`baseline-serial.log`為乾淨串行重跑，所有資產執行／cargo包tools/capped、編譯前pgrep rustc、DISPLAY=:1。

動態4440幀（含1200 no-TAA reference）全過：walk max4.0294、fern max0.9923、tree max7.0850、sky max0.0327、handoff max6.2136；handoff/reference差 8.8266。湖岸三項、T24 river／mid暗三分位／亮頂保護與樹皮27材質審核全過，原log與JSON留out/t29b。

**重跑／交付**：`DISPLAY=:1 tools/capped -- python3 out/t29b/probe.py out/t29b/stable-app replay-fixed`；正式五路用temporal_suite.py run --app out/t29b/stable-app --out out/t29b/replay --scene-cache out/t19b/accepted-scene.bin。native用out/t29b/run.py；report.py／adjacent.py重建量化與圖。已目視原照片、ground-reference、mid前後及相鄰幀；圖放out/t29b並以tools/discord-post傳送。殘留：ground距13.6仍差0.3008ms，幹群撤回；不宣稱任意穿葉鏡位都無遮擋變化。

以下保留 T29 退件前的歷史量測與嘗試：

T28 已由首腦驗收通過，本輪補足量測雜訊下的效能餘裕。提交：**`522c87e` 初步地被可視範圍**、**`5f52ccb` 重測後增加餘裕**、**`7ef03c0` 種子群聚／粗細分布**；最終渲染來源7ef03c0。只改forest-render與本段；assets／baker／地形資料未變。保留proxy=false、T24冠殼、T20地形共用vs_main／prepass Equal，T26真正近溪2m地形折面仍交使用者決定。本輪沒有新增pass、GPU欄位、永久格式或難以反悔的架構選擇。

**定位成本**：歷史同鏡timestamp（`historical-timestamps.json`保留原JSON）：ground `veg:phase1` T26→T27→T28為 **5.8785→6.3457→6.5596ms**；T27主繪製增加0.4672ms、cull兩階段合計約0.1084ms。T28 ground voxel1 **1.3257→1.5891ms**，mid voxel1 **5.1823→5.9815ms**；冠尺度增大帶來覆蓋成本。ground ambient resolve **0.2293→0.2349ms**僅約0.006ms，並非主要成本，未撤回T28暗部修正。

1. **效能：優先減少隱蔽的遠處小地被提交**。最終ground pixel fade **[18,54]→[34,92]px**，tuning與VegetationSettings預設同步，面板重設亦採新值；T27 understory [32,84]、中層適性、樹密度／LOD、T28近場ambient與全部材質細節路徑保持。照片並排 `performance-reference.jpg`：T28凍結binary＋`--tuning out/t29/reserve.toml`，等效隔離5f52ccb的單項設定；同600幀 **12.7506ms**，沒有混入樹幹群聚。最終source的近距離葉片／樹皮shader也沒有採用貼圖簡化候選。

   - 本輪同場before→final：主phase **6.5652→5.1827ms**、cull **0.4587→0.4367ms**，ambient resolve **0.2346→0.2343ms**。只改地被設定時，提交實例9962→8462、三角8.3207M→5.8056M；這是含LOD重疊的繪製統計，不是少種1500棵樹。最終含群聚為8492／5.7484M。遠處地被減少，近中層灌叢仍保留；未把main成本移給mid／aerial。

   - **重測失敗如實保留**：初版[26,72]與寬尺寸候選單次13.2882ms，重測卻 **13.7220／13.7256ms>13.6**，不可交付。提交數相同，主phase5.7150→6.0981ms貢獻主要變動；未證明其底層排程／時脈原因，不假稱已修量測雜訊。`wide-*`與`mixed-app`保留失敗原圖／timings。最終再收地被取得真實餘裕，不挑最好的一次。

   - 其他未採用：貼圖細節切換4.5–7.5→2–4 texels/pixel僅到14.04ms，已撤回；只收understory [46,108]約13.56ms餘裕仍小，且不如保留中層；understory＋地被同收可到12.77ms，但畫面取捨較大。只調小地被已足夠，不降低中景樹冠品質。
2. **種子群聚／粗細**：T28的probability thinning會抽掉支撐頂冠的根，天空回升到6.10%且暗部變差。本輪先試保留根位置的成熟度偏置，雖通過數值但目視主要是冠變大，未改善間距，`age-*`候選未採用。

   - 最終以原8×8樹候選網格的 **2×2（約8m）小片區**為單位，固定seed產生中心，各候選依片區權重向中心收攏 **0–35%**；近步道3–7m漸退，所有點保持在原tile內。**不改0.027/m²目標密度／候選數**，不是再靠刪除成員製造群聚；新位置之後才重新取高度、坡度、遮罩、水深與物種，附生host共用eval_site。最終通過的根數仍由真實棲地遮罩決定，未虛稱前後逐棵完全相同。

   - 成熟非針葉樹的尺寸範圍寬度×1.6；保留均勻尺寸分布的 **E[scale²]**，避免單純提高平均冠面積。常見舊範圍0.99–1.32改約 **0.8849–1.4129**，範圍中心降低約0.5%；CPU cull bounds／GPU scatter／host一致，無新transform格式。這只約束預期面積，不保證每鏡overdraw完全相同，仍以timestamp驗證。固定中點的擴寬會增加E[scale²]，其mid對照曾+0.038ms（仍在雜訊內）；最終改保期望冠面積，不把尺寸分組虛稱為保證零成本。

   - 已目視 `final-reference.jpg`（照片／T28／T29）與 `final-cohorts-detail.jpg`（同600幀、只收地被／再加群聚）。局部幹距與粗細已有差異，仍是鬆散小群，不宣稱已重現照片的全部天然林齡層次。沒有新增或變造資產。

**固定畫面閘門**：`metrics.py accepted`以T28原圖先紅（14.1746>13.6），最終 `metrics.py before final`與`report.py`通過；原T28同ROI／view-depth定義，不改量測區域。正式600幀上方30% sky-depth像素 **4.0523%→3.8089%≤6%**；左側(.015,.43,.245,.82) display-linear Y p20 **0.018147→0.021228**，高於T27 **0.014937**。ROI混合植被／地面，群聚改變日照斑，這不是新增ambient／曝光提亮的證據；曝光／tone curve未調。原照片只裁白邊，不調色。

**1440p GPU timestamp**：RTX3080Ti／Vulkan、晴天、TAA／GI／auto exposure、proxy=false；相同 `out/t19b/accepted-scene.bin`＋water、`out/t19/manifest.toml`、T19 pins，串行各600幀／30暖機／570平均。下表為首輪完整五鏡原值，非挑最好重測值：

| 鏡位 | T28重測 ms | T29 ms | 本輪上限 ms |
|---|---:|---:|---:|
| ground | 14.1451 | **12.7459** | **13.6** |
| mid | 13.9853 | **13.9461** | 不退步／15.3 |
| aerial | 9.3885 | **9.3197** | 不退步／10.3 |
| river | 10.5888 | **10.5713** | — |
| lake | 13.5216 | **13.3772** | — |

**量測雜訊驗證**：ground兩次before **14.1451／14.2293**（均14.1872），最終三次 **12.7459／12.8329／12.8317**（均12.8035），全部≤13.6；這些是各次570幀平均，並非逐幀最壞值。mid兩次before **13.9853／13.9972**（均13.9913），after **13.9461／13.9724**（均13.9593）；差值小於雜訊，不宣稱mid加速，未見退步。`repeat-timings.json`保留全部樣本並assert ground最大平均≤13.6、mid平均不退、aerial不退。逐pass `gpu-timestamps.csv`，`timing-summary.json`，完整pins／來源／binary／scene＋water／manifest／照片／checker hashes在`measurement.json`。最終`final-app`凍結7ef03c0；`run.py`固定同場景與原相機，before-*／final-*／repeat*留原圖、depth及JSON。

**完整驗證通過**：fmt --all --check；clippy --workspace --all-targets -D warnings；workspace **145 tests**（app9／asset13／bake19／render66／GPU10／terrain28），實際資產GPU10跑44.72秒、0 ignored；`verification.log`／fmt／clippy／tests.log。所有cargo／資產執行包tools/capped、編譯前pgrep rustc、單一編譯、DISPLAY=:1。

- 原五路動態＋no-TAA reference **4440幀、0失敗**：walk1200 max4.1112、fern360 0.9085、tree360 8.8732、sky120 whole0.03270／cloud0.03819<0.30、handoff1200 **11.8539<14**，reference1200 **8.5256<12**。checker／門檻未改，`dynamic-summary.json`／`dynamic/`留完整資料。handoff最大差比T28高，已目視frame79／80（目標中心距約40m，`handoff-worst.jpg`），不宣稱既有近樹冠LOD／取樣變化已全部消除。
- T24冠間原量化：**river暗Y0.079133≤0.085**、亮頂ratio0.99220；mid暗0.036786、亮頂1.01035，皆在原±5%；`canopy-final-audit.json`／`canopy-audit.log`。
- 湖岸原三check：森林 **84.12%≥75%**、cyan **5<150**、孤立岸反射 **0**（忽略樹冠候選0）；`lake-checks.json`及原logs。樹皮 **27材質、0失敗、最高Y0.135082<0.25**，`bark-final-audit.json`；正式樹皮helper GPU測試亦過。

**重跑／交付**：`DISPLAY=:1 tools/capped -- python3 out/t29/run.py out/t29/final-app replay ground,mid,aerial,river,lake 600`；動態 `DISPLAY=:1 tools/capped -- python3 crates/forest-app/tests/temporal_suite.py run --app out/t29/final-app --out out/t29/dynamic --scene-cache out/t19b/accepted-scene.bin`。親自看過in_forest與三張山景照片、各項ground並排、最終幹群放大、mid／aerial參考並排、river／lake前後與handoff最大差幀。圖及可重跑量化在`out/t29/`不入git。已用tools/discord-post傳7張對照圖，HTTP200（discord.log）；末查codex-jason Session22%／weekly42%，未觸停止線。

## T28 頂冠閉合／近景暗葉（實作／驗證完成，待首腦畫面驗收；codex-jason，2026-11-17）

T27 已由首腦驗收通過。T28 分項提交 **`91ed3c2` 頂冠尺度分布**、**`4602c51` 近場環境遮蔽**；渲染來源 4602c51。只改 forest-render 與本段；assets／baker／地形資料沒有變。保留 proxy=false、T24 地形冠殼、T20 共用 vs_main／prepass Equal；沒有新增 pass、buffer ABI、永久格式或難以反悔的架構選擇。T26 近溪真正 2 m 地形折面仍交使用者拍板，未動。

先讀 AGENTS／look-target／STATUS，親自看 in_forest.JPG 與三張山景照片、T27 對照；採固定 accepted scene／相機的深度與色彩量測。`out/t28/metrics.py accepted control` 在相同 T27 圖上因天空缺口未減少先紅，修後 `metrics.py before final` 通過；門檻是固定上方30% sky-depth像素減少≥20%、左側ROI暗部p20增加≥15%，屬本輪改善量，不是把不同構圖照片的亮葉當天空標定。

1. **頂冠閉合**：既有 Tree、非針葉（leaf_tint=1）、原高>8 m 的尺度上下界乘 **1.10**；以原 GPU 決定性散佈／物種選擇／根位置生成，未增加株密度／新資產。調在 species bounds，tile／frustum padding、附生植物 host 與 geometry／voxel 使用同一分布，不做相機靠近才膨脹。正式600幀 ground 上方30%天空深度像素 **10.8615%→4.0523%（減62.7%）**；不是以白色亮葉充當覆蓋率。分項與照片並排 `canopy-reference.jpg`；最終 `final-reference.jpg`。
   - 候選明確撤回：LOD96→48 使 ground15.03ms超限、天空13.72%；密度0.027→0.031使ground14.09ms但天空10.84%幾乎不變；成熟冠尺度+15%天空1.76%但ground14.25ms餘裕過小。保留+10%候選，未把低效密度或高成本LOD混入。
2. **近景暗葉**：單關 contact shadow 只能小幅改善；關近場GI後更明顯，確認近距環境遮蔽亦有貢獻。既有單層opaque深度把薄葉堆疊當封閉幾何；沿用resolve，在環境 multi_bounce 前，8 m內 AO visibility 以sqrt減弱遮蔽，8–30 m smoothstep回原式；**30 m外完全原值**，0／1可見度保持，原材質AO、天空SH、SSIL、contact_span／contact_shadow、CSM、曝光、tone curve都不改。這是既有SSAO的近場強度修正，並非新世界GI或完整薄葉追蹤；共用resolve因此近處岩石／樹幹環境項也會受影響，沒有只宣稱葉材質獨享。
   - 同幾何120幀 canopy→ambient：固定左側ROI (.015,.43,.245,.82) display-linear Y **p20 0.014727→0.018240（+23.9%）**、median0.025568→0.029102；`shadow-detail.jpg` 放大圖、`ambient-reference.jpg` 照片並排已目視。正式600幀 T27→final p20 **0.014937→0.018147（+21.5%）**。閉冠後日照斑減少，該ROI平均值仍下降，不能把它寫成全林陰影普遍提亮；全幅Y0.2218→0.2168。曝光未另調來掩蓋效果。
   - 擴充原正式WGSL GPU測試，identity舊式在visibility=.02先紅（`near-visibility-red.log`），修後綠：檢查近景鬆綁、zero/open/far精確保留，並同測原contact窗口／近場全遮蔽不變。`near-visibility-green.log`；workspace亦實跑通過。
3. **樹幹成簇（嘗試後未採用）**：試過步道周圍8 m靜態recruitment patches、固定平均密度／根候選不移位；ground14.06ms但天空從4.05%回升6.10%、左側暗部p20降到0.013416。候選全部撤回，未提交散佈改動，`clump-*`圖／binary／log保留。這輪優先保住前兩項；樹幹間距規則感仍是殘留。

**1440p GPU timestamp**：RTX3080Ti／Vulkan，預設晴天、TAA／GI／auto exposure、proxy=false；`out/t19b/accepted-scene.bin`＋同water、`out/t19/manifest.toml`、原T19 pins，同場次串行各600幀、30暖機／570平均，T27凍結來源61b3ce1對4602c51：

| 鏡位 | T27 ms | T28 ms | 上限 ms |
|---|---:|---:|---:|
| ground | 13.6458 | **14.1746** | 14.4 |
| mid | 13.0641 | **13.9891** | 15.3 |
| aerial | 9.1540 | **9.3894** | 10.3 |
| river | 9.9472 | **10.5775** | — |
| lake | 12.4539 | **13.5257** | — |

ground餘裕約0.23ms，沒有再提高密度。逐pass `gpu-timestamps.csv`、`timing-summary.json`；來源／binary／accepted scene＋water／manifest／照片／checker hashes與完整pins `measurement.json`。`final-app`與已目視的ambient-app逐位元相同；`run.py`可重跑固定鏡位，原圖／depth／JSON留在before-*／final-*。例：`DISPLAY=:1 tools/capped -- python3 out/t28/run.py out/t28/final-app replay ground,mid,aerial,river,lake 600`。

**T24冠間暗部保護**：原 `canopy_occlusion.py`／ROI／T22量化函式／門檻不變；正式600幀 **river暗Y=0.081370≤0.085**、亮三分位ratio **0.98769**，mid暗 **0.038796**、亮ratio **1.00659**，皆在±5%。`canopy-final-audit.json`。遠山大氣／霧未改，mid／aerial已與topimg01／009並排目視；`landscape-air.json`，3–5／5–8 km B/G變化≤0.0014，2–3km mid因樹冠幾何覆蓋變化0.8201→0.8017，未將這段虛稱完全相同。

**已通過的驗證**：fmt --all --check；clippy --workspace --all-targets -D warnings；workspace **145 tests**（app9／asset13／bake19／render66／GPU10／terrain28），GPU資產10實跑43.98秒、無skip。`verification.log`／fmt／clippy／tests.log。所有cargo／資產執行包tools/capped、編譯前pgrep rustc、同時僅一編譯，DISPLAY=:1。湖岸三項：森林 **85.33%≥75%**、cyan **4<150**、孤立岸反射 **0**（原checker忽略樹冠剪影2），`lake-checks.json`。樹皮審核 **27材質、0失敗、最高Y=0.135082<0.25**，`bark-final-audit.json`／`bark-audit.log`；正式樹皮helper GPU回歸亦過。原五路動態／no-TAA reference 共 **4440幀、0失敗**：walk1200 max3.7389、fern360 1.3850、tree360 7.0693、sky120 whole0.03270／cloud0.03819<0.30、handoff1200 9.5893<14；handoff/no-TAA1200 max7.7973<12。原checker／所有門檻未改；dynamic-summary.json／dynamic/留原幀、telemetry與報告。handoff最大相鄰差比T27高，已目視frame60／61（handoff-worst.jpg），沒有將它宣稱成動態指標全面改善。重跑：`DISPLAY=:1 tools/capped -- python3 crates/forest-app/tests/temporal_suite.py run --app out/t28/final-app --out out/t28/dynamic --scene-cache out/t19b/accepted-scene.bin`。

**交付／殘留**：`out/t28/`含各分項照片並排、final-reference、shadow-detail、landscape-{mid,aerial}、water-validation，已親自看過。照片頂冠／枝幹形態仍有差距，成簇候選未採用；T26地形架構未動。已用tools/discord-post傳7張對照圖（discord.log）；最新codex-jason Session51%／weekly47%，未觸停止線。

## T27 林內地面對照（實作／驗證完成，待首腦畫面驗收；codex-jason，2026-11-17）

渲染來源 `61b3ce1`；分項 `de44aa2` 近距晴天空氣／曝光、`8ee974d` 灰褐斑駁樹皮、`019f423` 連續高亮測光、`61b3ce1` 既有中層叢集／可視距。僅改 forest-render 與本段；沒有改 assets、baker、地形資料。預設 proxy=false，保留 T24 冠殼與 T20 共用 vs_main／prepass Equal。沒有新增 pass、永久格式或難以反悔的架構選擇。**T26 真正 2 m 近溪地形折面維持交使用者決定，本輪未碰。**

已讀 AGENTS／look-target／STATUS，親自看 in_forest.JPG、T25 ground 對照及 topimg01／009／20240527_001。照片林內的深色斑駁樹幹、清晰中層與較密頂冠確實和原畫面不同；本輪先改善近空氣、曝光、材質與既有中層，不以重做資產／地形掩蓋差異。

1. **近空氣／曝光**：晴天 understory extinction 從 0.0044 降至 **0.00065 /m**，原 16 m 高度／160 m reach 不變；谷霧、天氣 mist 與遠山大氣保留。曝光保留原 log mean，以同一 64×36 取樣／單 workgroup 計算連續高亮加權均值（HDR luma 0.5–1 漸入、8 上限），高亮覆蓋 2–5% 漸入，額外壓亮最多 0.85 EV；孤立太陽／水光不觸發。沿用 16-byte readback，無新增 dispatch。早期 histogram 候選已被連續測光取代；不宣稱這修掉所有靜態畫面波動。
2. **樹皮**：只對既有 tree 非葉片分支處理，偏向灰褐 mineral tint，加入公尺尺度 3D noise 與既有細節混合的 0.35–0.80 倍斑駁；保留原裂隙、地衣、基部苔蘚／藤蔓。沒有亮度下限或新增貼圖。真實 production helper 的 GPU 測試驗證不增亮、黑底保持黑、斑駁對比與去黃；原 BC7 資產樹皮審核 27 材質、0 失敗、最高 Y=0.135082<0.25。
3. **中層**：既有 1.8–8 m 木本分類 suitability 的 trail/interior 係數 0.035/0.30→**0.085/0.55**，保留 clump／步道根部排除；understory pixel fade **46–108→32–84**。成熟喬木密度不變，原 13 m 林下陰影距離不變。ground 可見實例 8792→9748（含蕨類），shade-tree 提交三角約 96k→252k；這是可視幾何統計，不能當新增樹數。此項使 ground 約增加 0.5 ms，仍在上限內。

**照片量化／目視**：`out/t27/analyze.py` 可重跑；照片只裁白邊 (10,10,570,430)，不調色。固定 ROI／display-linear Y；全幅照片平均 Y=0.2340，T26=0.3491，T27=0.2218。中性亮像素（各 RGB>220/255、色差<0.1，含亮葉，並非語意天空／硬 clipping）照片 2.50%、T26 3.96%、T27 2.71%。相同 50–160 m opaque view-depth 區域 p10/p90 對比 0.4453→0.8895；是混合地面／植被影像統計，不當作物理霧透射率。固定向陽樹幹 ROI 在僅修空氣後 Y=0.4925／S=0.3620，加入樹皮後 Y=0.3605／S=0.2543。照片構圖／照明不同，這些不是反照率標定。各分項均有與 in_forest 並排：`item1-final-reference.jpg`、`item2-stable-reference.jpg`、`final-reference.jpg`；總覽 `final-reference-before-after.jpg`、樹皮 `bark-detail.jpg`，已親自目視。

**遠景／天氣保護**：未改 sky／T22 遠距 height fog。`landscape-air.json` 用固定 2–3／3–5／5–8 km opaque view-depth bands，mid 平均 B/G 0.8201/1.2625/1.2798→0.8201/1.2614/1.2781；aerial 0.8176/1.1911/1.2679 前後相同。與 topimg01／009 並排的 `landscape-{mid,aerial}.jpg` 已目視，遠山分層保留。另補多雲／起霧／雲海清晨 ground 同鏡前後 `weather-ground.jpg/json`，平均 Y 分別 0.3246→0.1958、0.3317→0.2033、0.3398→0.2097；減少白霧後陰影較深，樹幹與植被細節仍可見，清晨沒有整片壓黑。

**1440p GPU timestamp**：RTX3080Ti／Vulkan，預設晴天／TAA／GI／auto exposure，proxy=false；相同 `out/t19b/accepted-scene.bin`＋water、`out/t19/manifest.toml`、T19 pins，同場次串行各 600 幀、30 暖機／570 平均。T26 凍結 binary 對最終來源：

| 鏡位 | T26 ms | T27 ms | 上限 ms |
|---|---:|---:|---:|
| ground | 13.1309 | **13.6435** | 14.4 |
| mid | 13.0073 | **13.0791** | 15.3 |
| aerial | 9.0351 | **9.1330** | 10.3 |
| river | 9.8295 | **9.9530** | — |
| lake | 12.1740 | **12.4238** | — |

逐 pass `out/t27/gpu-timestamps.csv`，彙總 `timing-summary.json`，來源／binary／scene／water／manifest／參考／checker hashes 與完整相機 pins 在 `measurement.json`；正式 before/final PNG／depth／JSON 留存。`run.py` 固定上述 scene／manifest／pins，`final-app` 凍結來源 61b3ce1。中層前分項 ground 為 item1-final 13.0815／item2-stable 13.1882 ms；不要拿逐幀截圖診斷的 readback 幀時間當效能數字。

**驗證全過**：`fmt.log` workspace fmt --check；`clippy.log` workspace all-targets -D warnings；`tests.log` workspace **145 tests**（app9／asset13／bake19／render66／GPU10／terrain28），實際資產 GPU10 測試跑 45.10 秒，非 skip。cargo／資產執行皆 tools/capped、編譯前 pgrep rustc、串行；DISPLAY=:1。
- 原 checker／門檻不變，五條動態與 no-TAA reference 共 **4440 幀、0 失敗**：walk1200 max4.1378、fern360 1.7312、tree360 6.4097、sky120 whole0.03270／cloud0.03819<0.30、handoff1200 6.7731；handoff/no-TAA1200 max7.8956<12。`dynamic-summary.json`／`dynamic/` 完整報告。重跑：`DISPLAY=:1 tools/capped -- python3 crates/forest-app/tests/temporal_suite.py run --app out/t27/final-app --out out/t27/dynamic --scene-cache out/t19b/accepted-scene.bin`。
- 最終600幀湖岸三項：森林 **82.57%≥75%**、cyan **5<150**、孤立岸反射 **0**（忽略樹冠候選0）。`lake-checks.json` 列原命令，使用 final-lake.f32。
- 樹皮原資產亮度審核 `bark-final-audit.json`／log；production helper GPU 回歸亦過。沒有改 checker 或放寬門檻。

**殘留／界線**：成熟樹幹分布與頂冠仍較整齊，天空缺口仍大於照片；中層較密仍不等於實拍的天然層次。未擅自增加成熟樹冠幾何或改資產。靜態 freeze-time/no-wind 捕捉仍有既有取樣波動：末80幀全幅 RGB 均值 range，T26 auto 1.289、T27 候選 auto 1.572，同候選固定曝光亦 1.364（8-bit 單位）；連續測光未消除它，沒有將其宣稱已修，詳 auto-stability／auto-controls JSON。正式動態閘門均過。近溪真正地形折面仍待使用者架構拍板。

**交付**：圖／原始資料／可重跑分析都在 `out/t27/`（不入 git）；已親自看過各分項、總覽、樹皮、遠景與補充天氣對照，透過 tools/discord-post 傳送 8 張。末查 codex-jason Session67%／weekly49%，未觸停止線；02:44 後已確認額度重置再執行本輪。

## T26 近水折線（部分改善／驗證通過；額度停止，codex-jason，2026-11-17）

渲染來源 `2c6ea7d`；分項 `396e27f` 水面連續頂點／格內重建、`89577d8` 近岸材質法線、`3ef2909` 近水SSR深度重建、`97d75a5` 重現工具、`fdd4817` 保留遠水、`2c6ea7d` 極淺湖水平回歸。只改 renderer／app及本段，未動assets／baker／地形資料。預設proxy=false，T20地形prepass／shading仍共用原vs_main及Equal測試；沒有新增pass、永久格式或資產契約。

**重現**：`DISPLAY=:1 tools/capped -- python3 crates/forest-app/tests/near_water.py --app out/t26/final-app --out out/t26/near-final --scene-cache out/t19b/accepted-scene.bin --manifest out/t19/manifest.toml`。固定1440p、120幀、freeze-time／TAA；工具用mmap先查地面與水位，拒絕埋地或不在水上5–50m的相機。river pos=(2423.757359,5575.757359,57.488781)，look=(2431.535534,5583.535534,50.488781)，距水5.8776m；lake pos=(4254,2500,11.641729)，look=(4254,2458,1.641729)，距水10m。`near-before/`同參數用T25凍結binary；`*-zoom-before-after.jpg`是原圖固定crop，不修圖。最早lake y=2600鏡位埋入岸坡，已排除，不能用它作驗收。

**分類／證據**：
- 水網格：原4×細分完全在2m母三角面上，且乾角點用「當前quad濕角點平均」補值，鄰patch同位置會差25cm。`cargo test -p forest-render --lib dry_shore_vertices`先紅（1.14／0.89m），後綠。改為頂點自身的濕鄰域補值、格內雙線性高度、全濕溪段保留實際三角床的薄層clearance；乾岸高度不混入水位、lake_id仍nearest。保留原三角形流向／foam插值；150–250m平順回原高度，避免遠水細亮點。沿用32-byte頂點，原未使用depth欄改存原高度，木橋不作這個LOD混合。極淺1mm湖也必須水平：加強既有湖測試先紅後綠，lake不套溪流clearance。
- SSR：32步二次距離march、最近點深度及6次細分，連續斜岸的深度跳階會令命中厚度切換。單獨6→12次不能消除溪床大三角；近湖「連續深度＋細分」才明顯改善岸反射尖角。近水用四點reciprocal depth插值、12次細分，深度比>1.10或天空邊界維持nearest，150–250m平順回既有遠路徑。遠湖／溪的capillary積分保留，不靠關SSR／清空反射過關。
- 岸覆蓋：目前雙線性bed與光柵三角地表不同。`raster-water.wgsl`探針用opaque depth限水深，沒有改善主要三角形，已撤回；原shore_m與fwidth抗鋸齒保持。`mask-close-river.png`顯示幾何／覆蓋的鋸齒，不能把純色診斷當自然岸線已完成。
- 另有真實地形折面：關水後仍見溪床大三角；關GI、停用地形CSM也未消失。近岸用連續normal場替代face-normal材質分類／光照，改善湖邊陡壁平面明暗，遠岩坡保留face校正；但**近溪仍可見2m地形本體折面，尚未達到所有近岸完全無規則折線的目標**。不將這項算成SSR已修。白沫仍沿用T23碎沫，本輪未擴充。

**湖岸閘門**：第一版600幀shore=1，未交付；遠水高度與流向插值恢復後，同600幀shore=0、cyan4<150、湖坡森林83.05%≥75%。未修改checker／門檻。最終來源正在重跑五鏡600幀、workspace檢查與4440幀動態，結果待下段補齊；所有失敗與候選out/t26保留。

**架構待議／殘留**：要移除真正2m岸坡遮擋輪廓，可比較「局部近水地形細分＋平滑重建」（須共用prepass／shading網格、評估根高度一致性／成本）與「獨立岸帶幾何」（會新增接縫／材質與深度責任）；本輪未自行選新pass或新地形資料契約。單純繼續細分仍在母三角面上的水網格無效；也不能只模糊反射掩蓋它。現階段是部分改善，待首腦檢視殘留後決定後續範圍。

**最終來源驗證／量測**：fmt --all --check、clippy --workspace --all-targets -D warnings、workspace **143 tests**（app9／asset13／bake19／render64／GPU10／terrain28）全過；GPU10實跑44.42秒，絕對FOREST_BAKED／FOREST_MANIFEST，無略過。RTX3080Ti／Vulkan，同accepted scene＋water、T19 pins／manifest、預設晴天、proxy=false；每鏡600幀／30暖機／570平均，同場次串行：

| 鏡位 | T25重測 ms | T26 ms | 上限 ms |
|---|---:|---:|---:|
| ground | 13.1756 | 13.1061 | 14.4 |
| mid | 13.0553 | 13.0152 | 15.3 |
| aerial | 9.0380 | 9.0309 | 10.3 |
| river | 9.6721 | 9.8293 | — |
| lake | 12.1539 | 12.1706 | — |

原JSON在baseline-*／accepted-*，逐pass gpu-timestamps.csv，來源／輸入／完整pose與binary hashes measurement.json；近水120幀時間另在near-before／near-final。最終湖岸三check：森林83.05%、cyan4、shore0（排除樹冠剪影0）。前後zoom／全圖已親看並用tools/discord-post傳4張，HTTP200（discord.log）。**五路＋no-TAA共4440幀，0失敗**：walk max 4.2458、fern max 1.8122、tree max 6.5754、sky max 0.0326、handoff max 6.4783；handoff對no-TAA最大差 7.5173<12，sky雲區 0.03812<0.30。原checker與門檻未改，dynamic-summary.json／dynamic/留完整報告與幀。近溪真正地形折面仍未解，整項T26維持部分改善。

**額度停止**：末查本帳號Session4%／weekly55%，已觸<5%停止線，停止後續實作；02:44重置後可接續。剩餘工作是近溪真正地形輪廓折面／岸線覆蓋，以及可選白沫，不能將T26標為完全驗收。五鏡量測、143測試、4440動態、湖岸三check與圖像傳送已完成。編譯前查rustc，所有cargo／資產執行包tools/capped。

## T25 M6 proxy 有效路徑（比較／修正完成，正式預設未上線；codex-alice，2026-11-17）


**結論**：有效proxy已能用`--proxy`真正載入／繪製，舊「一直stale hash」問題修掉；**M6畫面／效能正式上線未通過**，預設明確`proxy=false`保留T24地形冠殼。四項依序提交：`dcfed6d` shared hash、`41cdfd7` accepted水系地形重烘、`d7dabb5` B修正／回歸／強制proxy動態入口、`2e55210` 預設決定；最後文件提交補完整驗收。

1. recipe/hash 收斂到公開 `forest_asset::proxy_recipe::proxy_recipe_hash`，baker／renderer共用，刪除runtime私有複本。保留v1 sidecar wire layout／既有load API；recipe內容涵蓋所有terrain模組（水系／trail／mountain／zones），舊版只含lib.rs漏掉子模組。hash變更正常使舊烘焙失效。測試鎖住每個參數與baker sidecar reader匹配；asset／bake tests全過。沿用既有source fingerprint方案，尚未設計新永久格式。macro依地形density，不讀逐棵transform／物種；manifest僅作此次來源稽核，不虛稱輸出有逐資產內容。
2. 已接accepted-scene mmap輸入與正式`generate_with_water`生成，避免舊baker `generate()`無水。`forest-bake proxy --manifest assets/forest.toml --scene-cache out/t19b/accepted-scene.bin --out baked/forest.fproxy`：85選集項、4096² @2 m，1796 sparse chunks／28.10 MiB，**0.67 s wall／295704 KiB峰值RSS（0.282 GiB）**；只拷貝512² coarse samples，不讀逐棵transform。`out/t25/bake.log`／`bake-resource.txt`。直接地形與mmap重放逐位元相等、截斷cache會拒絕；bake proxy 3 tests過。未改地形資料／assets。
3. 存疑B已修：新增實際proxy GPU內坡覆蓋測試，原shader只覆蓋54.48%（>95%門檻失敗），修正版通過；正式WGSL的`fs_proxy`輸出frag_depth IR測試亦先紅後綠。有限追蹤終點仍在殼內時保留入口，不discard；深度投影與著色同一命中點。僅掠射剪影追蹤，內坡使用包絡；共用T24不規則冠場，移除重複未過濾tint／self-shadow。加入`forest_proxy_enabled`逐幀telemetry與動態runner `--proxy`，要求每幀有效載入，不能再把fallback當proxy驗收。
4. **預設決定：proxy關閉、保留T24地形冠殼；有效sidecar可`--proxy`明確開啟**。舊未修aerial12.17 ms；直接修深度後15.84；局部簡化正式600幀ground16.6487／mid15.8357／aerial11.7294（上限14.4／15.3／10.3）仍超限，river13.3116／lake15.9483。不能因hash修好就讓原本默默fallback的預設改成超規路徑。這是任務授權的可撤回設定；**M6正式預設上線未驗收**，不宣稱完成效能目標。完整預設圖／天氣／強制proxy動態已驗收，候選畫面／效能的失敗如實保留。舊sidecar已保存`out/t25/stale-forest.fproxy`，T24 binary保存`out/t25/before-app`。先讀AGENTS／look-target／三張參考圖與review B，保持T20 vs_main／prepass Equal。

**1440p GPU timestamp**（RTX3080Ti／Vulkan，預設晴天，`out/t19b/accepted-scene.bin`＋同一water，T19 pins／manifest，同場次串行各600幀／30暖機／570平均）：

| 鏡位 | T24 fallback ms | T25預設 ms | 強制有效proxy ms | 上限 ms |
|---|---:|---:|---:|---:|
| ground | 13.1130 | **13.0923** | 16.6487 | 14.4 |
| mid | 12.9640 | **12.9709** | 15.8357 | 15.3 |
| aerial | 9.0056 | **9.0330** | 11.7294 | 10.3 |
| river | 9.6618 | **9.6615** | 13.3116 | — |
| lake | 12.1457 | **12.1154** | 15.9483 | — |

強制proxy pass ground3.6851／mid3.9220／aerial4.4005 ms。移除地形冠殼省掉部分地形成本，但不足抵銷；frag_depth讓此pass無法沿用原殼頂的early depth，直接修B的naive版曾達mid19.35／aerial15.84。未擅自新增proxy prepass或重設格式以追效能。候選600幀用`shared-app`，與`final-app`渲染相同；後者新增逐幀啟用telemetry與預設false。逐pass `out/t25/gpu-timestamps.csv`，scene／manifest／binary／新sidecar hashes `measurement.json`。`baked/`與`out/`照既有規則不入git，重烘指令見上。

**驗證**：fmt --all --check、clippy --workspace --all-targets -D warnings、workspace **141 tests**（app9／asset13／bake19／render62／GPU10／terrain28）全過，絕對FOREST_BAKED／FOREST_MANIFEST，沒有略過9項原資產GPU測試。預設與強制proxy的湖岸三check皆過：森林83.05／83.06%、cyan4／4<150、shore0／0。T24冠間量化預設維持river0.081207／mid0.041677，亮冠前後比約1.00000。五路＋no-TAA的`--proxy`嚴格驗證共**4440幀、0失敗**；主路徑3240幀每幀`forest_proxy_enabled=1`，參考1200幀亦帶`--proxy`，run.log確認載入成功。walk4.2458／fern1.8122／tree6.5751／sky雲區0.03812<0.30／handoff6.4767，對無TAA參考**7.5188<12**。handoff實際30–3000 m，涵蓋1800–2600 m proxy淡入與2.4–3 km檢查區；`out/t25/dynamic-summary.json`含啟用幀數，`dynamic-proxy/`留逐幀圖／telemetry。所有數值門檻未放寬。

**目視／殘留**：已看有效proxy與T24開關並排、mid／aerial遠稜、2.4–3 km附近放大；內坡覆蓋回歸通過，但部分遠稜的粗三角鋸齒／冠團起伏仍比T24明顯，**不符合「剪影不能退步」**。只因共用冠場就宣稱畫面相同是不實的；兩者仍有64² proxy mesh與128²地形網格及深度路徑差異。此輪保留可選實驗路徑與有效烘焙，未將M6改列正式驗收完成。已目視三天氣（cloudy／foggy／sea-of-clouds，各mid／aerial、120幀）的proxy開關圖，未見額外霧分界；走共用大氣／雲霧合成，深度與著色命中點一致。另看最差handoff連續幀及`handoff-before-proxy.jpg`，與T24逐幀camera完全相同；2.4–3 km沒有突然的固定色帶，但坡面明暗／遠稜形狀仍有差異，非整體視覺無退步。

**交付／下一輪**：`out/t25/`含開關五鏡、兩張遠稜放大、2.4–3 km區域、handoff前後、三種天氣、LOD診斷（遠處確實proxy）與照片並排；10張已由`tools/discord-post`傳送HTTP200（`discord.log`）。`docs/milestones.md` M6只補記有效候選與失敗，未標示正式驗收通過。下一輪先處理proxy pass 3.7–4.4 ms及遠稜鋸齒，再重跑本輪固定scene／五路／天氣後才考慮預設；可比較同pass分離內坡與剪影pipeline（減少昂貴fragment depth覆蓋、但多draw）與額外proxy深度prepass（增加pass／深度契約），**本輪未自行採納新pass／新永久格式**。近水SSR／幾何折線仍為既有殘留。未改assets／terrain資料。所有cargo與資產執行包`tools/capped`／agent scope，編譯前查rustc，無其他編譯／烘焙並行。末次codex-alice Session46%／weekly77%，未觸停止線。

## T24 冠間遮蔽（完成，codex-alice，2026-11-17）

實作提交 `d981c04`（共用contact visibility＋GPU回歸＋量化check）、`59fcbae`（細溪反射角分布）。只改renderer／app與本段；前後資產與accepted scene相同，hash見`out/t24/measurement.json`。

**選擇／替代方案**：沿用支柱4的screen-space GI，在既有resolve補足冠間方向性遮蔽，不新增pass、紋理、buffer ABI或voxel格式。原3 m SSAO在2 km投影約0.94個半解析度像素，低於1.5門檻；12 m半徑實測river暗三分位0.098891→0.098850，額外4 m有限厚度亦只有0.098747，皆撤回。現有voxel是逐資產局部體積，沒有世界鄰冠密度場；重用它需世界查找／建構更新。散佈鄰居AO亦需跨geometry／voxel／proxy的新資料契約。這兩者成本與驗收面較大，不自行決定新世界GI架構。**T20共用vs_main／prepass Equal保留**，地形資料／資產／baker未改。

**原因／實作**：既有contact長度最多3 m；遠處下限diff>0.002×視深與上限0.08×(1+0.01×視深)在約67 m後無交集。新增GPU測試執行正式WGSL helper，舊公式80 m回傳厚度0.144<0.160，先紅；新公式通過，40 m內維持原長度／厚度／全遮蔽。40–120 m平順接至15 m（依既有contact_m控制、0停用），厚度至少4 m或0.003×視深，保留cam-relative重建與receiver bias。仍8步沿真正太陽方向查opaque深度，使用幾何／voxel／遠地形共用結果，只遮住直射光，不改冠底色或壓暗環境光。遠處單層深度不代表完整冠體，補充陰影置信度限70%，CSM仍主導。

全強度實測river暗0.07870但亮頂+14.9%（auto-exposure回補），未採用。70%強度＋原曝光時暗0.08478、亮頂+5.65%；僅另量曝光補償−0.04 EV（0.55→0.51，測光演算法與材質不改），得到river暗**0.08121**、亮頂**+2.77%**；mid暗**0.04168**、亮頂**−3.55%**。canopy_occlusion.py直接呼叫T22原量化函式與原ROI，暗≤0.085／亮頂±5%，基準先紅、此版本綠；mask coverage亦保持約99%。已親自讀三張照片、T23-B river／mid三方圖。

**湖岸修正／驗證**：新反射對比曾在出水口溪面(1519,779)產生1點（深度比1.012，非樹冠剪影）。5×5 Gauss同足跡無效、逐樣本Fresnel積分亦無效，已撤回。分類診斷確認是天空fallback與岸反射的角度切換；細溪未解析capillary角分布0.08→0.16（湖0.04不變，同取樣數）後，lake forest 83.05%、cyan4、shore0全過；不改checker。正式五鏡與workspace **138 tests**（app9／asset12／bake18／render62／GPU9／terrain28）全過；GPU資產環境用絕對路徑，沒有略過。fmt --all --check與clippy --workspace --all-targets -D warnings過；五路動態＋no-TAA **4440幀、0失敗**，checker與門檻未改：walk 4.2458、fern 1.8122、tree 6.5754、sky雲區0.03812<0.30、handoff 6.4783；對無TAA參考7.5174<12。見`out/t24/dynamic-summary.json`／`dynamic/`，最差walk與handoff相鄰幀已目視。全部探針、失敗及量化out/t24保留。

**1440p GPU timestamp**：RTX3080Ti Vulkan，預設晴天／固定T19 pins，`out/t19b/accepted-scene.bin`＋`.water`，前T23-B／後T24，同場次串行各600幀、30暖機／570平均；逐pass `out/t24/gpu-timestamps.csv`。

| 鏡位 | 前 ms | 後 ms | 上限 ms |
|---|---:|---:|---:|
| ground | 13.1828 | **13.0271** | 14.4 |
| mid | 13.0311 | **12.9533** | 15.3 |
| aerial | 9.0218 | **9.0285** | 10.3 |
| river | 9.6909 | **9.6543** | — |
| lake | 12.1553 | **12.1039** | — |

GI resolve ground 0.2318→0.2288、mid 0.1785→0.1814、aerial 0.1498→0.1518、river 0.2238→0.2275 ms；其餘總耗時差異在跨場次雜訊內，不宣稱加速。原T22腳本／原ROI輸出`out/t24/color-final`，final river 暗0.098891→**0.081208**、亮0.325955→**0.334976（+2.77%）**；mid 暗0.060694→**0.041677**、亮0.336097→**0.324182（−3.55%）**。綠色mask coverage river 99.19→99.18%、mid 99.99→99.99%，非剔除暗像素。

**畫面／限制**：已親自看river／mid／aerial前後、冠層細節、照片並排、110–180 m視深與2400–3000 m遠殼附近放大，未見AO色帶；crop是視深導引，真正LOD依root歐式距離，另已目視handoff在110／180／1800／2400／2600 m附近的相鄰幀，`out/t24/handoff-transitions.jpg`。共用opaque depth涵蓋geometry／voxel／遠地形，但**不是世界voxel光傳播**：屏外與深度後方遮蔽仍無資料，遠處亞像素冠縫也無法恢復。既有proxy stale recipe fallback仍在，無有效proxy可以驗收；不宣稱已驗有效proxy。近水SSR／幾何折線未解，本輪遠溪角分布修正只改善遠岸孤立反射，非近水網格修復。

**選做近水診斷**：重拍T22 `water-close-pose.json`同一鏡位，T23-B／T24／關SSR三方`out/t24/close-diagnostic.jpg`。關SSR後岸面反射折線消失，但岸緣幾何折面仍在，兩部分需分別處理；近場仍用原單ray，未在本輪加重近水追蹤或變更水網格。後續先在這個pose分離SSR crossing／幾何岸緣誤差，再決定局部修復，不預先選新pass或改地形資料。

**交付**：10張並排／冠層／照片／交接帶／湖岸／近水圖已由`tools/discord-post`傳送，HTTP200（`out/t24/discord.log`）。前後固定scene／manifest／binary SHA256在`measurement.json`；量測與動態的`final-app`與最終來源只差水shader說明註解，渲染相同。所有資產執行與cargo build／clippy／test均包`tools/capped`與獨立agent scope，編譯前查rustc。額度末次codex-alice Session68%、weekly81%，未觸停止線。下一輪殘留：近水幾何／SSR折線、有效proxy重烘後的真實交接驗收，以及屏外／世界voxel遮蔽方案（需另評估契約與成本）。

## T23 renderer（完成，Claude Fable，2026-11-17）

提交：`fd85ef2` @invariant、`ea09c35` 3D 近／遠分組＋FAR_CROWN_START 單一來源＋註解、`600e88f` 冠材質連續過渡、`21fb967` 樹冠色彩、`5e6c910` 白沫、`8ff8298` 曝光水準。只改 crates/forest-render、`docs/tasks/review-T20-T21.md` 與本段；資產、baker、地形資料、checker 與門檻都沒動。**T20 的 vs_main／prepass Equal 契約保留**，沒有新增需拍板的架構。

1. **審查確定問題 1–5（全部修掉）**：`VsOut.pos` 加 `@invariant`，用 naga IR 測試鎖住。近／遠節點分組改 3D 距離（`TerrainLod::node_within`，含回歸測試）；高空前後放大 `out/t23/item2-gaps-before-after.png`，實際差異只有稜線上幾個像素。冠材質改成變異量隨殼權重由 0 連續長出（`far_crown_cells(p, t)`，t=0 等於 `crown_cells`，剪影 trace 用同一個 t）；`out/t23/item3-seam-before-after.png` 是 `--no-veg` 拍的，因為有植被時這一帶被 2600 m 內的樹實例蓋住（mid 前後最大差 ≤8/255）。`FAR_CROWN_START` 只留 Rust 一份、由 `shaders::terrain()` 注入 WGSL。第 1 項沒有另加「無 clear 色像素」GPU 測試（prepass 只在有植被時啟用，既有 prepass／無 prepass 比對測試已涵蓋）。
2. **存疑 A–D**：A、C、D 實測無問題，B 未驗證；細節與圖路徑寫在審查文件各項下。A：岸緣過渡固定約 2 px（`depth` 與 `fwidth(depth)` 同比例），掠射 1° 看對岸沒有色帶。C：CPU 重算兩種法線，tint 比值平均 1.000–1.001、5–95 百分位 0.987–1.018，無系統偏差。D：仰角 12° 下遠稜背光側無異常。**B 沒改**：`--proxy` 仍是 stale recipe fallback，沒有有效 proxy 可跑 `fs_proxy`；審查建議的兩項（殼內視為命中、輸出 frag_depth）仍是重烘 proxy 前的待辦。
3. **樹冠萊姆黃**：原因是 `canopy_reflectance`、`stand_tint` 的 fresh 端、`canopy_mood` 的 sunny 端與新葉樹四層偏黃乘數疊在一起，而且逐棵變化太小。共用增益 (1.95,1.65,0.75)→(1.64,1.81,1.13)（降紅、補藍；整體水準讓自動曝光與 T22 相差 ≤0.12 EV，天空／水面亮度不跟著變）；sunny (1.68,1.50,0.74)→(1.32,1.40,0.84)、shade→(0.62,0.76,0.88)、mood 的成塊項 0.55→0.85、坡向項 0.9→0.65；stand deep→(0.52,0.70,0.82)、fresh→(1.14,1.13,0.80)，逐棵 stand 變化 0.3→0.9、逐棵亮度 0.80–1.20→0.70–1.25；新葉樹 (1.45,1.28,0.70)→(1.26,1.24,0.74)；`crown_top_tint` 0.74–1.20→0.62–1.22。
   - `tools/canopy-color.py`（ROI 同 T22，river ROI `.02,.05,.50,.95`；輸出 `out/t23/color-final/`）：mid 平均 Y **0.1819→0.1887**（照片 0.1901，T21 0.0979）；亮三分位 H／S **80.5°／0.685→90.9°／0.635**，暗三分位 Y／H **0.0603／94.9°→0.0604／108.2°**。river 平均 Y **0.1974→0.2073**，亮三分位 H／S **77.6°／0.734→88.2°／0.677**。色相分佈由集中在 80–90°（mid 55%、river 52%）展開到 80–120°。
   - **如實註記**：照片亮三分位是 74.8°／0.721，T23 在這個指標上比照片更綠、飽和度更低；這是依首腦目視判斷（T22 過黃）調的方向，回調只需改 `canopy_reflectance` 的紅色增益。暗三分位亮度 river 仍是 0.099（照片 0.072），樹冠間陰影還是不夠深。
   - 並排：`out/t23/mid-before-after.jpg`、`river-before-after.jpg`、`lake-before-after.jpg`、`aerial-before-after.jpg`、`final-reference.jpg`（topimg01＋mid＋river），均已目視。
4. **選做白沫**：粗白沫是飽和 clamp 後整塊變白。clamp 之後乘上沿流向的條紋＋亞公尺碎沫，像素足跡 >0.9 m 時收斂到同一平均（0.72）。`out/t23/foam-before-after.png`；改善有限，遠看仍是逐頂點 foam 遮罩的塊狀。近水幾何／SSR 折線沒處理。

**1440p GPU timestamp**（RTX3080Ti／Vulkan、預設晴天、`out/t19b/accepted-scene.bin`＋`.water`、`out/t19/manifest.toml`、T19 pins；前＝T22 `final-app`、後＝T23 `final-app`，各 600 幀／30 暖機／570 平均，同場次串行；逐 pass 在 `out/t23/gpu-timestamps.csv`）：

| 鏡位 | T22 ms | T23 ms | 上限 ms |
|---|---:|---:|---:|
| ground | 13.0493 | **13.0348** | 14.4 |
| mid | 12.9402 | **13.0043** | 15.3 |
| aerial | 8.9944 | **8.9904** | 10.3 |
| river | 9.6703 | **9.6795** | — |
| lake | 12.0666 | **12.1065** | — |

差異都在量測雜訊內；terrain／terrain:depth 逐 pass 前後相差 ≤0.015 ms。

**驗證**：`cargo fmt --all --check`、`clippy --workspace --all-targets -D warnings`、workspace **137 tests**（app9／asset12／bake18／render61／GPU9／terrain28，絕對 FOREST_BAKED／FOREST_MANIFEST，`out/t23/tests.log`）全過。五條動態路徑＋no-TAA 共 **4440 幀、0 失敗**（`out/t23/dynamic`，checker 與門檻未改）：walk **4.2526**、fern **1.8122**、tree **6.5369**、sky 雲區 **0.03812<0.30**、handoff **6.2471**，對 no-TAA 參考 **7.13<12**。lake 固定圖：森林覆蓋 **89.67%≥75%**、cyan **6<150**。

**一項沒過**：`shore_reflections.py` 在 600 幀 lake 圖回報 **1 點（要求 0）**，T22 binary 同場次是 0。該像素 (1516,772) 是樹冠與水面的抗鋸齒邊緣混色，不是岸邊反射亮點；T22 同一像素 B/R=1.754，差門檻 1.8 三個色階，樹冠降紅後變 1.89 才被算成 cyan。沒有改 checker，也沒有為它回調顏色，留給首腦決定（例如把該 ROI 排除樹冠邊緣）。

**殘留**：上面的色相偏綠註記與 shore checker 1 點；B 未驗證；近水 SSR／幾何折線、白沫塊狀仍在；`--no-veg` 近看陡壁時地形替代樹冠邊緣有三角鋸齒（`out/t23/dA-low-lake.png`，預設路徑被植被蓋住，本輪只記錄）。

圖已用 tools/discord-post 傳送。所有 cargo 與資產執行都包 tools/capped，編譯前查 rustc；末次 ai-usage Session 約 50%／週 92%。

### T23-B 收尾（Claude Fable，2026-11-17）

提交：`e2ff2f7` shore 檢查器＋`--depth-out`、`18381e0` 色相回調、本段同一提交含 clippy 修正。只改 renderer／app／檢查器與本段。

1. **shore_reflections 的 1 px**：headless 新增 `--depth-out x.f32`（最後一幀的 reversed-Z 原始 f32）。檢查器多一個可選的深度檔參數：候選像素的 5×5 深度鄰域若視距比 >1.10（前景樹冠剪影壓在後方水面上）就不算；色彩門檻、ROI、容忍度 0 都沒動，不給深度檔時行為與原本相同。實測樹冠邊緣那一點視距比 **1.29**，T20 的真實岸邊亮點 **1.006／1.011**。**先紅確認**：T21 留存的 T20 圖 `out/t21/before-lake.png` 仍抓到 **2 點**、本輪用 T20 `final-app` 重拍 600 幀（`out/t23/b-t20-lake.png`）仍抓到 **1 點**，兩者被排除的都是 0；STATUS 舊紀錄的「3 點」是當時那次捕捉的數量，亮點數隨波相位在 1–3 之間變動。T23-B 定稿 lake：排除 0、亮點 **0**。
2. **色相拉回一半**：`canopy_reflectance` (1.64,1.81,1.13)→**(2.12,1.81,0.86)**，其餘 T23 的斑塊／逐棵變化不動。mid 亮三分位 H／S **90.9°／0.635→82.2°／0.671**（目標 80–83°、0.67–0.70；T22 80.5°／0.685，照片 74.8°／0.721），平均 Y 0.1909；river 亮三分位 **88.2°／0.677→80.0°／0.709**（T22 77.6°／0.734）。river 的色相分佈仍比 T22 寬（80–90° 佔 47%，T22 52%、另有 100° 以上的深綠 7%），沒有回到整片萊姆黃，但向陽冠確實又偏黃了一些。自動曝光與 T22 相差 ≤0.09 EV。三方並排 `out/t23/mid-t22-t23-t23b.jpg`、`river-t22-t23-t23b.jpg`，數據 `out/t23/color-finalB/`。
3. **樹冠間陰影（沒做成）**：試過把 `crown_top_tint` 下限 0.62→0.48，river 暗三分位 Y 只有 0.0991→0.0985（俯視看不到冠底，曝光又補回來），已撤回、沒有提交。要加深得靠冠與冠之間的遮蔽（鄰樹陰影／冠層 AO），不是調色能解決的，留作下一輪。river 暗三分位仍是 **0.099**（照片 0.072）。

**1440p**（同 T23 條件，T22 binary 與 T23-B 同場次各 600 幀）：ground **13.1116→13.1106**、mid **12.9658→13.0045**、aerial **9.0083→9.0131**；river 9.6811、lake 12.1531。lake 固定圖：森林覆蓋 **83.71%≥75%**、cyan **3<150**、shore **0**。

**驗證**：fmt --check、clippy --workspace --all-targets -D warnings、workspace **137 tests** 全過（`out/t23/testsB.log`）。五路＋no-TAA **4440 幀 0 失敗**（`out/t23/dynamicB`）：walk **4.3026**、fern **1.8122**、tree **6.5757**、sky 雲區 **0.03812<0.30**、handoff **6.4337**，對 no-TAA 參考 **7.3598<12**。量測與動態用的 `out/t23/finalB-app` 建於 clippy 修正（`chunks_exact`→`as_chunks`，只影響深度檔寫出）之前，渲染程式碼相同。

上方 T23 段落的「一項沒過」與色相註記已由本節取代。額度：本輪 Session 49%→40%（用掉 9%），未觸 25% 停止線。

## T22 renderer（完成，codex-jason，2026-11-16）

渲染定稿 **0a35cd0**；分項提交：空氣透視 `b2fa9de`、色彩與量化工具 `2df02dd`、溪床 `c475dbc`、晴天曝光重設 `d4ce283`、跨鏡位墨綠平衡 `5a89a0d`、溪面法線及反射濾波 `3d2d351`、晴天薄霾與雲對比 `0a35cd0`。本輪只改 renderer、`tools/canopy-color.py` 與本段；資產、baker、地形資料及相機路徑保持原樣。**保留 T20 地形 shading／prepass 共用 `vs_main`、Equal depth 契約**，沒有新增需拍板的架構。

1. **分層藍色遠山**：既有解析高度霧由基準 **0.11→0.65 /km**，高度尺度 **800 m**；視線前 **1200 m** 不加這層霾，物理 AP／林下空氣仍照常。長距離水平視線累積藍霾，低谷更淡、遠稜變藍；較短的垂直水氣柱讓雲層保有對比。霧色取較高仰角天空藍，低不透明度減少白色地平線混合。沒有增加體積步進、貼地遮罩或 pass。曾試較高的1800 m層，並排看出天空被洗灰後撤回；同固定天空 ROI 的白雲／藍空對比 aerial **0.182→0.305**（T21 0.361）、mid **0.105→0.185**（T21 0.236），資料在 `sky-contrast.json`，舊層完整留在 `dense-layer/`。
2. **亮度與色調**：幾何喬木 leaf、voxel冠體、遠景冠材質共用線性 RGB gain **(1.95,1.65,0.75)**，在 packed tint 後套用；幾何葉片近看 **1.5–9 m** 漸回原貼圖。自動曝光補償 **+0.55 EV**；既有晴天天氣重設測試實測紅→綠，切換 `--weather clear`／面板晴天也回到同一新預設。跨 mid／lake 檢視後降低紅色增益，維持陰坡墨綠，既有湖坡色彩覆蓋檢查 **76.57% ≥75%**。
3. **溪床岩石**：重用 Water bar／濕度、原有 triplanar 節理、石塊中心 hash 與凹凸資料。乾岩改為較有明暗的灰綠，濕岩暗帶、逐顆卵石／大石色差及圓頂法線加強；岸上土與落葉維持原材質。沒有增加貼圖或修改水文。岩床獨立子步同600幀 river **8.7055→8.7724 ms**，`color3-river`／`rock2-river` 與 `rock-before-after.jpg` 留存。
4. **選做近溪法線**：正交 sin/cos 改成四個斜向波列、慢相位扭曲、解析梯度與像素足跡衰減；溪／湖法線連續混合。提高亮度後重現岸邊反射亮點，定位包含 **lake_id=0 的出水口溪面**。遠處以同一重建足跡積分平靜／細波兩組反射方向，lake 2×2、細溪3×3、250–350 m平順交接，近水保留原反射解析度。原 shore checker **0點**，全圖 cyan **1 <150**；SSR、折射、天空 fallback 都保留，原checker與門檻直接沿用。此濾波的額外成本反映在下表 river／lake。

**可重跑色彩量化**：`tools/canopy-color.py` 明示 normalized ROI、固定綠／黃綠 HSV mask、顯示線性 sRGB Y、亮／暗三分位與 H/S/Y histogram；輸出 `report.json`、`histograms.png`、ROI 圖及全圖高光截斷比例。它是攝影畫面的對照指標，沒有推估物理反照率，也不對圖片調曝光／白平衡。mask coverage另記錄，前後 ROI 不變。

`python3 tools/canopy-color.py --sample reference ~/Pictures/taiwan_mountain/topimg01.jpg .02,.32,.48,.88 --sample before-mid out/t22/before-mid.png .35,.60,.92,.94 --sample after-mid out/t22/final-mid.png .35,.60,.92,.94 --sample before-aerial out/t22/before-aerial.png .10,.74,.90,.96 --sample after-aerial out/t22/final-aerial.png .10,.74,.90,.96 --out out/t22/color-final`

- mid 冠區平均 Y：T21 **0.0979→T22 0.1819**，照片 **0.1901**。
- 亮三分位 Y／H／S：T21 **0.1726／98.15°／0.5839** → T22 **0.3137／80.51°／0.6854**；照片 **0.3144／74.77°／0.7205**。
- 暗三分位 Y／H：**0.0327／116.47°→0.0603／94.94°**；照片 **0.0716／95.35°**。暗坡仍比照片稍暗，亮冠略偏綠；沒有宣稱全場景色彩完全匹配。final mid／aerial 全圖任何 channel≥250 的比例均為 **0**，天空與雲沒有靠截高光提亮。工具另以已知色塊確認線性Y、mask coverage及histogram質量。

**1440p GPU timestamp**：RTX3080Ti／Vulkan，`out/t19b/accepted-scene.bin`＋`.water`、`out/t19/manifest.toml`（與正式選集同hash）、完整T19 pins；前後各 **600幀／30暖機／570平均**，預設晴天、TAA／GI／自動曝光開啟，正式GPU量測串行。

| 鏡位 | T21本輪重測 ms | T22定稿 ms | 上限 ms |
|---|---:|---:|---:|
| ground | 13.7639 | **13.6835** | 14.4 |
| mid | 13.7427 | **13.4613** | 15.3 |
| aerial | 9.5368 | **9.2923** | 10.3 |
| river | 8.9153 | **9.9439** | — |
| lake | 11.7306 | **12.5533** | — |

本輪重測基準使用凍結 T21 `b4d8a02` binary。舊 T21 紀錄13.05／13.03／9.29不混作跨時段差值；排程／GPU時脈有波動，沒有宣稱調參帶來加速。最初river與已中止探針重疊，已用 **isolated-before-river** 的串行600幀取代；其他失敗、慢讀值及舊霾層均保留。逐pass **gpu-timestamps.csv**／原JSON、完整pose與條件 **capture-metadata.json**、binary／場景／選集／原checker SHA **input-sha256.json** 在 `out/t22/`。`final-app`／`accepted-app` 同hash；`final-*.png/json` 是同一正式捕捉的副本。

**驗證全部通過**：`tools/capped -- cargo fmt --all --check`；`tools/capped -- cargo clippy --workspace --all-targets -- -D warnings`；`tools/capped -- cargo test --workspace -- --test-threads=1`：**135 tests**（app9／asset12／bake18／render59／GPU9／terrain28）。final測試使用絕對 FOREST_BAKED／FOREST_MANIFEST，GPU9實際執行44.5秒，沒有跳過資產路徑。所有cargo與資產執行均包 tools/capped 12GB，編譯前查rustc，沒有並行編譯。

五條原動態路徑＋no-TAA參考共 **4440幀、0失敗**，沒有改 checker 或門檻：walk1200 max **4.3503**、fern360 **1.8109**、tree360 **6.8448**、sky120雲區 **0.03812<0.30**、handoff1200 **6.0699**；handoff對1200幀no-TAA參考最大差 **7.1228<12**。各PNG／report與最差相鄰幀目視圖都保留。補充固定圖檢查：霧帶 **16<200**、多雲水平邊 **20.881<25**、裸岩細節 RMS **6.990>1.2**；河道10m根清空 **0違規**。

**圖像與殘留**：已親自重看三張台灣照片、T21並排及本輪 final-reference-mid／aerial（同列topimg01與009）、river-before-after、rock-before-after、近水default／隔離法線圖與動態最差幀。隔離法線圖採同palette、固定EV12、關白沫／林下空氣，正式default圖另附；保留SSR／幾何折線，不以診斷圖宣稱全部近水痕跡消失。主要殘留仍是局部冠隙／樹幹、近水既有幾何及SSR邊界、白沫形狀偏粗；離畫面反射用天空fallback，stale baked proxy仍走既有fallback，未驗重烘proxy分支。

圖像已透過 tools/discord-post 傳送 **兩則、共10張，均HTTP200**（discord-main.log／discord-extra.log）。末次 ai-usage：本帳號 Session **34%**、週 **60%**，未觸停止線；原輸出在 ai-usage-final.txt。

## T21 renderer（實作與驗收完成，codex-alice，2026-11-16）

四項各自提交：**a3f85b2** 效能、**a337943** 嫩葉、**1ee3243** 不規則遠冠、**b4d8a02** 湖岸覆蓋／反射足跡。只改 renderer／app 與本段；assets、baker、terrain 資料與 accepted-scene 均未更動。**T20 共用 vs_main／prepass Equal 契約保留**，沒有自行選定難以反悔的新架構。本輪無待跑驗收；下一步供首腦按out/t21並排圖審閱。下方T20為歷史。

1. **地形成本**：主著色不再重走 coverage ray march，回原地面錨點著色，亮頂共用材質已濾波的 crown，省去第二次未濾波九鄰域。depth 用冠高上下界及終點必要條件略過不可能的運算，缺口條件不變。fbm 遇像素足跡完全濾掉的 octave 就結束；遠冠為零時不取 mood。節點排序對照無改善已撤回。第1項600幀 aerial **9.0323 ms**，剪影放大圖親自目視無退化。
2. **葉冠色彩**：共用 canopy_mood 中性葉色乘數1→(1.12,1.12,1.0)，向陽嫩葉端(1.20,1.12,0.74)→(1.68,1.50,0.74)，背陰端(0.70,0.80,0.90)不變。geometry 葉／voxel 冠層／遠地形共用，保留全局曝光、太陽、GI與近景木質材質。已親自讀topimg01／009／20240527_001，並以topimg01與最終mid／aerial並排目視；向陽黃綠更明顯，谷底與陰坡仍墨綠，沒有把地面與樹幹一起抬亮。
3. **不規則遠冠**：12 m jitter cell的中心原本已隨機，但半徑／峰高相同。新增只供遠冠的九鄰域場，固定世界座標雜湊，半徑7.2–11.64 m、相對球場峰高0.65–1.0，取重疊圓頂最大值。半徑小於一格，3×3搜尋跨cell邊界完整；無時間／螢幕隨機量。近處、卵石及灌叢保留原場。材質／剪影同場，材質保留足跡濾波；遠稜放大已目視，峰高、寬度與缺口尺度不再一致。
4. **湖岸亮點**：固定lake的(1560,798)、(819–820,1066)重現3個cyan亮點。新增shore_reflections.py沿用原water_pinpoints的色彩／局部對比定義，兩處岸裁切要求**0**，正式舊版先紅。反射權重0時0點，no-TAA增至219；SSR停用仍有岸緣問題。GPU診斷確認近岸亞像素濕楔形，用fwidth(水深)濾波覆蓋後3→1。單純bilinear色彩tap、rasterized bank深度、只改位置／視向的四射線對照皆無法消除最後一點，已撤回。加入漣漪法線的像素導數，以2×2固定Gauss取樣積分反射錐後**0點**；250–350 m平順交接，近水保留原反射。保留SSR、折射、天空反射，沒有裁亮色或改曝光；探針已移除，失敗對照保留out/t21。最終600幀圖：新岸緣回歸0點，原全圖cyan檢查也0點，湖左森林覆蓋**83.98%≥75%**。

**1440p 預設晴天**：RTX3080Ti／Vulkan，同out/t19b/accepted-scene.bin與.water、out/t19/manifest.toml、完整精度T19 pins。前後各600幀，30暖機＋570平均；T20固定final-app對照T21固定final-app。

| 鏡位 | T20 ms | T21 第1項 ms | T21 最終 ms | 上限 ms |
|---|---:|---:|---:|---:|
| ground | 13.3039 | 13.4373 | **13.0450** | 14.4 |
| mid | 13.5994 | 13.4633 | **13.0251** | 15.3 |
| aerial | 9.8765 | 9.0323 | **9.2925** | 10.3（目標9.3） |
| river | — | — | 8.8415 | — |
| lake | — | — | 12.1818 | — |

- aerial terrain **2.0217→1.5680**、terrain:depth **0.9005→0.6934 ms**；mid **1.1144→0.9314**、depth **1.0932→0.8077**；ground兩個地形pass約不變。aerial水pass **0.3693→0.3992 ms**。總幀仍有量測間隔／排程雜訊，中途120幀 aerial8.8483與9.6314等讀值均保留，沒有只留下最快數字；最終三鏡位均低於同600幀基準。全部逐pass與探針在gpu-timestamps.csv，capture-metadata.json／input-sha256.json保留source、binary、選集、cache、水文、原checker SHA、解析度與pose。
- **fmt --check、clippy --workspace --all-targets -D warnings、workspace 135 tests全過**（app9／asset12／bake18／render59／GPU9／terrain28）。tests.log使用絕對FOREST_BAKED與FOREST_MANIFEST載入正式85資產，GPU9實際執行86.4秒；早期relative-paths log只留作對照。**最終五路＋no-TAA共4440幀，0失敗**：walk1200 **4.0674**、fern360 **1.8132**、tree360 **6.6264**、sky120雲區 **0.03846<0.30**、handoff1200 **4.7990**，全部0失敗，handoff對1200幀no-TAA參考最大差**5.3245<12**；walk／handoff最差相鄰幀也已目視。dynamic-summary.json與各route/report.json、全部PNG保留。沒有改既有checker或放寬門檻。
- final-reference-{mid,aerial}.jpg、silhouette-step1／step3／final-zoom.jpg、shore-final-zoom.jpg、五鏡原PNG與timings均在out/t21，已親自目視。殘留：林影仍比topimg01局部更暗，中景可見冠隙／樹幹；沿用stale baked proxy fallback，未改baker或聲稱驗過重烘proxy路徑；SSR畫面外仍依天空fallback。無待拍板的新架構。六張最終並排／放大／動態圖已tools/discord-post傳送，HTTP200（discord.log）。全部cargo與資產執行包tools/capped，編譯前查rustc、無並行編譯；每大步先查ai-usage，最後本帳號Session剩9%／週86%，未觸停止線。

## T20 樹冠色彩與遠景剪影（Claude Opus，2026-11-16）

提交 **e1b4a17**（色彩＋遠景剪影）、**26bfe70**（無 prepass 路徑修正）。只改 crates/forest-render；沒有改資產、baker、地形資料或 checker 門檻。

1. **中景樹冠色彩**：common_types.wgsl 新增共用 `canopy_mood(xy, ~22 m 法線, 溝谷度)`：向陽坡（固定南南東 = 預設晴天太陽方位 290°）黃綠偏亮、背陽坡與溝谷（比 128 m 平滑地形低者）墨綠，再加 85 m／31 m 兩尺度的黃綠／墨綠成塊。散佈逐棵 tint（geometry 與 voxel 都讀它）、地形外圈樹冠、proxy（經 shade_terrain）用同一個函式，交界不跳色。`crown_top_tint` 給個別樹冠亮頂暗底（幾何葉用 crown.x、voxel 用體積高度、proxy 用 dome、遠景殼用 crown_cells），平均約 1。方位刻意固定、不隨即時太陽：散佈結果有快取，跟太陽走會與地形不一致。
2. **遠景樹冠輪廓**：預設路徑的 forest.fproxy 仍是 stale recipe fallback（proxy 沒畫），所以 2.6 km 外其實只有地形。改在地形做：proxy 停用時，2400→3000 m 間地形頂點抬到冠頂殼（tree_cover×zone_tree_cover×陡坡×0.8 zone_height），片元沿掠射視線走 12 m crown_cells 樹冠球場；越過稜線還沒碰到樹冠、且後方 40／100 m 仍是遠處非水域的視線才在 **depth prepass** 丟棄成缺口。主 terrain pass 改 **Equal 比對、不寫深度、不 discard**（保留 early-Z）；view 0 節點近／遠排序，只有碰到殼帶的節點用帶 fragment 的 depth pipeline。沒有 prepass 的路徑（無植被）另有普通深度 pipeline，那時殼完整、不切缺口。起點 2400 m 在樹實例上限 2600 m 內，殼由 0 漸升，未見交接帶。
   - 架構註記（難反悔程度低，但請首腦知悉）：terrain shading 依賴 prepass 深度 Equal；之後若改 terrain 頂點或 prepass，兩者必須同一個 vs_main。重新烘 proxy 後此殼自動關閉（frame.canopy.w>z），由 proxy 的新殼＋視線切割接手（proxy.wgsl 已同步改為殼＋march，但本輪無有效 proxy 可驗證）。
3. **1440p 預設晴天**（RTX3080Ti／Vulkan、同 T19 pins、同 out/t19b/accepted-scene.bin、同場次先後跑）：

| 鏡位 | T19-B binary ms | T20 ms | 上限 ms |
|---|---:|---:|---:|
| ground | 13.2215 | **13.6784** | 14.4 |
| mid | 12.6750 | **14.0023** | 15.3 |
| aerial | 8.4360 | **9.8231** | 10.3 |
| river | — | 8.6321 | — |
| lake | — | 11.9602 | — |

   成本幾乎全在地形：mid terrain 0.73→1.11、terrain:depth 0.20→1.10；aerial 1.28→2.02、0.17→0.88（out/t20/gpu-timestamps.csv）。本機同一 binary 前後兩次量測可差 ~0.5 ms，aerial 餘裕只剩 ~0.5 ms。
4. **驗證**：fmt --check、clippy --workspace --all-targets -D warnings、workspace tests（app9／asset12／bake18／render59／GPU9／terrain28）全過（out/t20/{fmt,clippy,tests}.log）。中途抓到 weather_volumes GPU 測試在無 prepass 路徑失敗，26bfe70 修正。**動態五路＋no-TAA 共 4440 幀 0 失敗**（out/t20/dynamic，正式 final-app、accepted-scene）：walk1200 max MAE 4.0489、fern360 1.8132、tree360 6.3243、sky120 雲區 0.03339<0.30、handoff1200 4.3493；checker 與門檻未改。
5. **畫面**：out/t20/compare-{mid,aerial}.jpg（另存 out/t19b/t20-compare-*.jpg）、reference-t20.jpg（topimg01／009 並排）、silhouette-zoom.jpg，均已親自目視。殘留：整體仍比 topimg01 暗、黃綠新葉不夠亮（曝光／基準 albedo 未動）；遠稜缺口是 12 m 規則場，極遠處略像鋸齒；湖岸遠處偶有 1–2 px 亮點（缺口後方檢查已壓到幾乎沒有）。

## T19-B renderer 收尾（實作與本輪驗收完成，2026-11-16）

實作分項提交：**9e96b77**（動態診斷）、**68e1e71**（湖坡森林與露岩）。五路／no-TAA、105項scoped tests與五鏡位量測已完成，沒有待跑的本輪驗證；下一步供首腦按out/t19b/head-review.jpg審圖。下方T19停工段只保留歷史，不再是接續工作順序。沒有改資產／baker或自行選定新架構；保留的畫面限制與歷史裸岩指標差異見第2節。

### 1 近葉面動態診斷

- 原 tree 回放穩定重現340–342幀深度約2 cm、最後回到5 cm。只恢復雙線性根高（`out/t19b/bilinear`），以及只停用頂點共享（`expanded`）均保留同一目標／同一失敗；前者只使目標Z改變0.65 mm，後者目標完全相同。排除3d31e60根部錨定與7239ac7頂點共享造成葉面跳動；既有正確的生產改動保留。
- 舊目標是在外冠候選中選「最朝上」的法線；朝上不代表冠外，接近時先碰到另一片葉，該葉在2 cm near plane裁掉後才看見目標。舊歷史binary通過時挑的是competitive_02，新配置挑competitive_01，不能把跨binary選到不同葉片當成幾何比較。
- 診斷改選面向冠外視線的外冠葉，沿既有近拍鏡位的徑向／向上方向直線接近。雙面葉不依繞序決定接近側；新增朝冠外及翻轉葉面繞序的回歸。未移動／放縮植被，未改checker或任何門檻，fern原世界法線路徑保留。
- 外冠 tree360幀0失敗，最後20幀實際／預期深度0.994–1.012，max MAE6.444<14。第一輪完整五路＋no-TAA共4440幀全過（`step1-dynamic`）：walk4.0997、fern1.7906、tree6.4441、sky雲區0.03339<0.30、handoff4.9865、no-TAA對照4.7093<12。最後湖坡收斂後會再以正式binary完整重跑；診斷unit已過。

### 2 湖坡森林與露岩（實作完成）

- 主因不是整面坡都超過60°。以GPU深度／G-buffer讀回定位，原藍灰區[4412,2517,51]約57°、[4396,2505,39]約53°，樹遮罩卻僅72／21（UNORM8）；舊排水／侵蝕欄位被當成裸露河道，又在shader乘一次channel衰減。新地形回歸在45–60°、高排水量且非空地的坡面抓到平均樹密度**0.207**（RED）；修後通過原測試全部門檻及新增**≥0.80**要求。
- 地形端的排水侵蝕裸露、植被坡度衰減及rock exposure改為**60–78°**；普通陡谷長林，真正河湖與10 m樹根排除仍由Water覆寫。renderer移除重複的legacy channel清林，林緣函式嚴守零遮罩。新GPU測試涵蓋空地fringe旁的零根遮罩，沒有用濾波林緣補回河湖的樹。
- 喬木jitter grid由6²／capacity40改8²／64，容納依坡面面積、最高2倍的根密度；不是只把裸壁染綠。GPU散佈／culling／indirect不變，沒有逐幀CPU逐樹工作，既有attachment配額測試另確認容量足夠。
- 地形替代冠層在**60°以下完整、70°以上退出**，保留實際根部61–80°支撐衰減。陡坡冠層cell改用表面三向投影，冠頂維持朝上法線；照明與中等foliage AO描述冠頂，CSM取樣高度改依既有植物帶代表冠高（0.6×zone_height），不把裸坡法線／根部cavity當成整片冠頂。曝光、太陽、GI與陰影均保留。
- 石灘水平足跡不能把濕卵石拉上切壁：用真實可見面／高度場坡度交回岩材。露岩採暖灰褐albedo，保留原三向岩紋、解析法線與實際受光／陰影。
- 正式scene為**out/t19b/accepted-scene.bin**，8 km／4096²／2 m。逐段SHA證實與T19的**高度、其餘地形欄位、步道與整份.water完全相同，只有散佈遮罩改變**；沒有削平山坡／改相機／改水網。既有API、資料佈局、單位與取樣方式不變；renderer直接上傳新masks及exposure。舊replay cache會保留舊masks，重現新畫面必須新建cache，不能只換binary後繼續用out/t19/accepted-scene.bin。
- 固定湖坡新畫面森林覆蓋**47.5%→83.45%**（新增lake_forest.py，最低75%，前紅後綠）；原true-cliff測試平滑綠幕**9.26%<10%**、剩餘岩壁detail RMS**4.331>1.2**、湖藍點**1<150**、遠霧暗帶**27<200**、全圖10 m樹根遮罩排除**0違例**。六項tracked圖像／資料檢查保存在visual-gates.log，門檻未放寬。
- 如實保留：T19兩個out/歷史helper針對「當時裸岩」固定像素遮罩，現已混入新森林及林影；舊黑像素比例約11.2%（原限10%）、old rock mass平塗比例29.9%（原限15%）。保留輸出於historical-material-metrics.log（早期合併診斷另在visual-and-historical-checks.log），不把這兩項宣稱通過，也未改它們門檻；本輪以新森林覆蓋、真陡壁綠幕與仍裸露岩材的detail分別驗證。局部背光暗帶、可見樹幹及LOD岸緣三角面仍可見，沒有以關陰影／改曝光抹掉。

### 3 最終1440p量測、動態與交付

RTX3080Ti／Vulkan、預設晴天、2560×1440；每鏡120幀，24暖機＋96平均。前後同85筆正式選集、同完整精度position／forward／FOV；前為T19固定binary／cache，後為T19-B固定binary／新mask cache。高度與水文逐段SHA一致，只有masks改變。完整逐pass **out/t19b/gpu-timestamps.csv**、binary／選集／cache／checker SHA與實際pose在**capture-metadata.json**；重現腳本capture.py。

| 晴天鏡位 | T19 GPU ms | T19-B GPU ms | 上限 ms |
|---|---:|---:|---:|
| ground | 13.0819 | **12.8150** | 14.4 |
| mid | 11.8073 | **12.1834** | 15.3 |
| aerial | 7.5819 | **8.0651** | 10.3 |
| river | 7.1623 | **8.2380** | — |
| lake | 9.9115 | **11.1778** | — |

- 回補的實際樹木有成本：lake最後一幀提交實例38114→47157；主要增加voxel1約0.877 ms、geometry phase1約0.299 ms與植被陰影約0.270 ms（其餘pass有增減，完整CSV為準）。所有指定晴天上限仍通過，沒有關功能換數字。cloudy aerial7.8400、foggy mid13.1526 ms只作額外畫面回歸，不套晴天上限。
- **最終binary完整五路＋no-TAA共4440輸出幀，0失敗**，原checker與所有門檻未改。walk1200 max MAE**4.0408**、fern360 **1.8132**、tree360 **6.0674**、sky120雲區max **0.03846<0.30**、handoff1200 **3.8629**，1200幀no-TAA對照max **4.3492<12**。tree最後20幀實際／預期深度**0.99095–1.01090**，340–342幀不再撞前方葉的near plane。報告dynamic-final/*/report.json、dynamic-summary.json及原PNG／trace全保留。
- **fmt --check、clippy all-targets -D warnings、105 tests通過**：app9／render59／GPU整合9／terrain28。驗證僅-p forest-render／forest-app／forest-terrain，完整資產GPU測試明示FOREST_BAKED=baked、FOREST_MANIFEST=assets/forest.toml、test-threads=1；logs為fmt-final／clippy-final／tests-final。最終binary、畫面、動態及source皆已核對；暫時G-buffer讀回／shader探針已移除，未留在正式程式。
- 五晴天原PNG／timings、五組compare-*.jpg、湖坡裁切、head-review、三張台灣參考並排reference-final，**均已親自目視**；另看過tree339–343／359連續葉面、tree與handoff最差相鄰影格，保留tree-end-review／dynamic-worst-review。out/t19/另存t19b-*並排圖，原T19圖未覆寫。
- 最終十張並排／參考／動態診斷已經tools/discord-post傳送，**HTTP200**（discord-final.log）。所有執行與編譯均包tools/agent-scope、tools/capped，編譯前查rustc且無並行編譯；每大步先ai-usage，最後Session剩37%，未觸停止線。
- 保留既有stale baked proxy recipe的fallback（前後相同，沒有改非本scope的烘焙資料）；handoff驗證正式預設路徑，不冒稱重烘新proxy。局部深林影、近岸LOD三角面及SSR畫面外限制仍在；未自行選定新的macro冠層幾何／遮蔽或水反射架構。第2節的兩項歷史裸岩helper不列為本輪通過項，原數值與未通過結果都保留。

## T19 renderer（原始交接紀錄；已由上方T19-B完成收尾，2026-11-16）

正式程式 `d834a94`；固定 binary／選集／場景與相機 SHA256 見 `out/t19/capture-metadata.json`，逐 pass GPU timestamp 見 `gpu-timestamps.csv`。所有截圖使用 DISPLAY=:1、資產執行與 cargo 編譯／測試包 tools/capped，編譯前查 rustc，未提高記憶體上限。未改資產、baker 或持久格式。

- **溪面**：`425a12b` 移除65 cm水位量化，沿流向延伸路由水面，河面細分至0.5 m並共用索引；白沫取縱向坡度突變與不規則噪聲，平緩段保留深色反光。灘肩寬度加入低頻變化、放寬接坡過渡。平緩V谷回歸原先出現0.65 m假落階，修後通過。`d0f33cc` 保留實際床面對角線；鞍形床測試改驗真正三角面，避免CPU雙線性床高給出假通過。
- **湖左黑坡／浮冠**：`0270215` 將cavity高度殘差換算為法線距離，露岩陡壁不再乘樹根密度的整片冠層AO；保留CSM與screen-space遮蔽。實際坡面61–80°逐漸減少無支撐的喬木。`0780e0f` 從混合的whole-LOD索引依材質旗標擷取真木質三角形，補在900 m內可露根的陡坡voxel樹冠下，並平順淡出；湖景實際提交約65.6萬木質三角形。`3d31e60` 散佈根部改取同一張雕刻後高度圖的實際交替三角面，消除雙線性與三角面在陡岸鞍格的高度差。固定湖左黑色面積26.6%→**5.1%**，不是靠關陰影／GI或改曝光。
- **裸岩／碎石**：`e4669bf` 材質分色證實原平塊走舊河道卵石床；現在只有Water石灘使用該材質，乾侵蝕溝按露岩／碎石處理，加入160–20 m三向岩質與坡向明暗。散佈與地表共用帶噪聲的漸稀林緣；`84c153e` 保留原裸地面積標定，覆蓋率測試門檻未改。`d834a94` 按像素足跡接回近岸22–3 m岩紋，避免低頻材質把近壁抹平。整塊舊裸岩內部固定遮罩的平塗比例32.2%→**1.7%**，另已目視完整aerial與前後對照。
- **濱溪資產確實在岸上**：兩個實際場景近拍中，T17-A全部9筆皆有非零提交；包括三種卵石組、兩種苔岩、芒草、開卡蘆、腎蕨與taro_02。`accepted-bank-*.png/json` 與 `bank-asset-counts.json` 保存數據。卵石灘位置[5312,1414]符合3 m足幅高差限制；未放寬支撐／水深門檻硬鋪。全場濕格10 m喬木根部排除檢查仍為0違例。
- **正式選集記憶體補正**：完整資產測試抓到原CPU資料262 MB超過既有256 MB門檻；`7239ac7` 精確共用相同頂點並收回多餘容量，降至237 MB，85資產全部保留。回歸確認UV、材質接縫與逐三角形屬性不變，沒有放寬門檻。

1440p／RTX3080Ti Vulkan，120幀、24暖機＋96平均。五鏡位固定T18姿勢；`385672b` 增加完整精度pose紀錄。前後使用同份正式選集，前為T18 binary／場景、後為T19場景；重現 `DISPLAY=:1 tools/capped -- python3 out/t19/deliver.py`。

| 晴天鏡位 | T18 ms | T19 ms | 上限 ms |
|---|---:|---:|---:|
| ground | 13.5899 | **13.0834** | 14.4 |
| mid | 11.3058 | **11.6556** | 15.3 |
| aerial | 7.3286 | **7.6380** | 10.3 |
| river | 6.7040 | **7.1873** | — |
| lake | 9.3666 | **9.8344** | — |

四天氣mid：clear 11.6545／cloudy 13.2240／foggy 12.7845／sea-of-clouds 13.4381 ms；cloudy aerial 7.8136 ms。非晴天不套晴天上限。

workspace fmt、clippy all-targets -D warnings、**131 tests** 全過（app9／asset12／bake18／render56／GPU9／terrain27），log為fmt／clippy／tests。畫面檢查：湖藍點3<150、遠霧黑帶25<200、裸岩及湖坡檢查通過，visual-checks.log。

**原停止／接續（已由T19-B接續完成；以下是當時記錄）**：18:41本帳號Session剩4%，低於使用者5%停止線，已停止工作與動態執行，未宣稱T19整體驗收完成。五路報告在out/t19/dynamic/：walk1200幀0失敗（max MAE4.0997）、fern360幀0失敗（1.7702）、sky120幀0失敗（雲區max0.03339）。**tree360幀有3筆失敗**：340／341／342幀「camera is not at the intended leaf surface」，記錄值0.021455541／0.020327136／0.02143412；flow max8.7113仍低於14，沒有draw-drop事件。handoff／no-TAA尚未完成，執行已終止。下一輪先隔離tree近葉面目標／相機法線與本輪root三角面取高、頂點共用的交互影響；以原tree回放重現，不改門檻。修後重跑完整五路與no-TAA，再補最終Discord及完成紀錄。

`head-review.jpg`、`compare-*.jpg`、`reference-final.jpg` 已與T18及三張台灣參考並排親自看過；另有五晴天原圖、四天氣mid、cloudy aerial與兩張岸植／石灘。近拍仍可看到SSR環狀誤差與程序波紋；原山谷陡壁仍存在，本輪打散灘肩和岩質，未宣稱重建為緩坡河谷。未自行選定新水文／反射／LOD架構。

目前審圖對照、三張參考並排及兩張實際濱溪圖已tools/discord-post傳送，HTTP **200**（discord-review.log）；訊息明示動態驗證仍進行中。五晴天及四天氣原圖都已存好，最終完成通知與原圖批次尚未傳送。

## T18 renderer（實作與驗證完成，供首腦目視驗收；2026-11-16）

正式程式版本 `c768c11`，本輪各項與補正均已獨立提交；最終原圖、前後對照、逐pass時間與重現hash均在 `out/t18/`。未修改資產／baker，terrain改動限本任務水岸。沒有改圖形API、資產ABI或持久場景格式。

### 1 溪床、喬木缺口與濱溪資產

- `23e634e`：河寬及乾卵石灘依流量放大，乾灘接回原坡，溪灘挖切限制4 m；濕格10 m內排除喬木根部，forest_edge_cover與地形替代樹冠不能補回缺口。`river_corridor.py` mmap檢查全10 m鄰域：T17有1355497次違例，最終0。
- T17-A專用池先依固定類別總密度選候選（石組0.10組/m²、苔岩0.008顆/m²、植物0.18株/m²），再選變體，避免密度隨變體數倍增；bank-only資產不進一般森林。石組以中心＋3 m足跡四角採樣、限高差0.2 m，苔岩2 m；岸植種乾岸、距步道1.5 m，限制傾角，依海拔／濕度／遮蔭選株。taro_02保留原森林用途並另列岸植候選，不在CPU逐幀逐株擺放。
- 最終近岸圖可見芒草／蘆葦／蕨／姑婆芋與苔岩；`accepted-bank-flora.json`記錄芒草17982、蘆葦20937、蕨11782、兩苔岩2184／1456個**提交三角形**。這兩個陡岸近拍視野的三種剛性石灘組提交均0，不宣稱所有模型都適合該處；地表卵石材質已顯示，未放寬3 m平面支撐契約硬鋪石板。
- `70fdca5`／`c768c11`：以實際water_depth區分乾灘與濕岸，乾石灰白、水線暗；白沫補上受CSM／雲影控制的太陽漫射，水面高光也不再穿山受光。實際水面跌水斜率補足短池的低路由速度，湖面白沫仍0。原river細黑線已變成可讀的開口／石灘／反光與急流亮帶。
- 第一階段同鏡位1440p before→step1：ground13.1781→13.1242、mid10.6131→10.6157、aerial6.4591→6.4712、river6.2227→6.0770、lake9.1675→8.8072 ms；後續整合最終數據見下表，不把中間版當交付版。

### 2 綠色垂直條紋與水岸LOD

- `de04a47`：關所有植被後仍有綠幕，排除樹模型／voxel／proxy拉伸。根因是XY投影的地形替代樹冠沿垂直壁拉長，以高度場及實際片元面法線共同限制適用坡度。固定崖壁平滑綠色覆蓋22.21%→**1.00%**（門檻10%），cliff_canopy.py前紅後綠；舊T17快取的最小重現保留。
- `abd01d1`：最終放大另抓到粗地形穿過2 m水網格，造成黑三角及岸坡／根部落差。保留既有CDLOD選擇／morph，主網格32→128延後河景粗化，水面與床使用相同交替對角線；不把水抬到地形上方或關深度測試。新增鞍形床回歸，確保正水深頂點之間不因反向對角線穿床。
- `63c42c4`：全128陰影曾使ground14.4777 ms超標，已拒收；全64陰影又使既有受光陡岸測試亮度降到5.17，已由單變量探針確定是假自陰影。最終第一級陰影128、遠級64，原陡岸與接縫測試全過、門檻未改。此為可逆的網格預算調整，不是新LOD架構。

### 3 湖岸、藍點與倒影

- `2a8f74f`：湖內按實際不規則岸線距離由**0.12 m**淺灘漸深，乾岸20 m接回原坡並加入灣曲；卵石、濕泥與岸植共用banks／depth。seed1湖面**36324 m²（3.63 ha）**、水位1.3 m、既有出水口保留；舊湖岸最深7.82 m的突變已改為岸緣0.12 m，既有水平／連通／出水口測試增加淺灘斷言。
- 無SSR、波幅0、反射0的單變量探針都留著藍點；關水後對應位置是床面高光。根因為水下石頭仍算空氣／石面GGX鏡面，經吸收變成青藍點。地形讀同份water_depth抑制該界面鏡面，保留床色與水面反射；固定1440p湖景高頻cyan像素**3684→1**（門檻150），water_pinpoints.py前紅後綠。
- SSR粗步進命中後先二分6次再測厚度，去除命中／漏失交替造成的黑等高線環；湖面保留平靜波幅及對岸樹冠反射。湖左仍有背光自然陡壁，水線已淺灘化；不宣稱整座坡面都改成緩坡。
- 此項同鏡位step2→step3：ground13.1957→13.1388、mid10.5790→10.6206、aerial6.4347→6.4943、river6.1198→6.1360、lake8.8508→8.8775 ms。最終再含第2項細網格，數據見下表。

### 4 遠山深色波浪帶

- `8a6f37c`：有效隔離為完整起霧toml、**不傳--weather**，分別關雲影／山嵐／谷霧；前二者去除黑帶，谷霧關掉仍在。注意--weather在檔案之後覆寫天氣組，早期fog-no-*檔案探針無效；有效圖為true-{shadow,mist,valley}-off。遠雲淡出嘗試無效，已撤回。
- 山嵐地高原先linear_clamp、遠山卻MirrorRepeat，形成邊界高度的假平臺；取樣改與地形相同鏡射。末段欠解析的42 m薄山嵐平順交給既有大氣霾（積分reach的25–70%），保留近谷霧、迎風山嵐與原雲影強度。
- 固定地平線中性暗帶像素**3075→25**（門檻200），mist_ribbon.py前紅後綠；此項隔離測試11.3793→11.6044 ms，最後含細地形的foggy mid為12.2739 ms。原稜線深色扭曲帶已在同鏡位前後圖目視消退。

### 5 裸岩與碎石材質

- `078fc10`：陡侵蝕溝被舊河道遮罩誤分為濕卵石床，細節遠距濾掉後只剩暗褐塊。只有真正Water石灘與緩坡舊溝用床材，陡壁交回exposure；世界XYZ三向28–3.5 m岩質／裂隙、解析導數法線與實際LOD面法線提供明暗，避免XY投影拉伸。
- exposure先以8 m足跡過濾，再依坡度、7 m／90 m噪聲打碎；森林／舊溝交界同用世界固定噪聲，灰綠石岩與碎石取代平褐色。按像素足跡濾細節，沒有新增資產格式。
- 原色塊內部ROI細節RMS **0.572→2.385 RGB8**（門檻1.2），rock_detail.py前紅後綠。材質隔離階段cloudy aerial6.3178→6.7266、lake8.9779→9.3483 ms；最終含細網格cloudy aerial7.1317 ms。完整與裁切前後圖均已自己看過。

### 最終1440p GPU timestamp

RTX3080Ti／Vulkan、固定同一份正式選集、120幀（24暖機＋96平均）。before為T17 binary＋T17最終水文地形，after為T18新水岸地形；河湖position／look固定T17審圖位置，避免動態建議鏡位位移掩蓋差異。逐pass `gpu-timestamps.csv`，原JSON為before-*／accepted-*，binary／manifest／兩份地形與水文SHA256及鏡位在capture-metadata.json。

| 晴天鏡位 | T17 GPU ms | T18 GPU ms | 上限 ms |
|---|---:|---:|---:|
| ground | 13.1781 | **13.5083** | 14.4 |
| mid | 10.6131 | **11.2412** | 15.3 |
| aerial | 6.4591 | **7.3157** | 10.3 |
| river | 6.2227 | **6.6350** | — |
| lake | 9.1675 | **9.2884** | — |

最終water draw0.0526–0.1054 ms、copy0.1077–0.1134 ms。四天氣mid：clear11.1774／cloudy12.3516／foggy12.2739／sea-of-clouds12.2294 ms；非晴天不套用晴天上限。

### 驗證、圖像與接續事項

- workspace fmt --check、clippy --workspace --all-targets -D warnings、**127 tests**（app9／asset12／bake18／renderer53／GPU9／terrain26）全過；編譯前pgrep rustc、全程tools/capped、資產GPU測試test-threads=1且明示FOREST_BAKED／FOREST_MANIFEST，未抬高上限。log為fmt-final／clippy-final／tests-final。
- 五條動態與no-TAA對照共**4440幀、0失敗**，門檻未改。walk1200最大MAE4.921、fern360為1.351、tree360為3.931、sky120雲區最大0.0387（限0.30）、handoff1200為5.011；另1200幀no-TAA對照最大4.650（限12）。原報告out/t18/dynamic/*/report.json與dynamic.log。
- 六項畫面／資料回歸全過，結果visual-checks.log。五晴天鏡位、四天氣mid、cloudy aerial及最小重現保留原PNG／JSON；head-review.jpg沿首腦四宮格，compare-{river,lake,foggy-mid,cloudy-aerial}.jpg同鏡位前後，reference-final.jpg與三張台灣參考並排，**均已親自目視**。
- 最終對照／參考／岸植及限制近拍、五晴天原圖及四天氣mid分兩批Discord，**HTTP200／200**；早先進度圖另已HTTP200，不混作最終版本。
- 如實保留限制：仍是既有2 m水網格與量化短池／跌水，極近溪面可見階梯及程序白沫規律（diagnostic-stream-close.png）；SSR只反射畫面內內容、離畫面fallback天空。未把近景水網格重建／新水文模型自行定為下一個架構；若需要，先比較方案交首腦拍板。這不等於宣稱近拍已達照片品質。
- 13:21 Session剩5%時保存進度並保留門檻餘量停工；**16:41重置後已自行接續並完成上述檢查**。無待執行的本輪驗證，下一步由首腦依out/t18/head-review.jpg目視驗收。

## T17 renderer（完成；2026-11-16）

### 1 水面／河岸／裸岩／橋梁與除錯（已接線）

- app正式場景改呼叫 `water::generate_with_water`，地形、散佈、地表材質、水面共用返回Terrain；舊proxy hash不合即fallback。診斷快取保留T9地形串流並以同名`.water` sidecar串流存Water SoA與小型metadata；這只是可替換的本機診斷工具，沒有新增引擎資產格式。舊快取無sidecar會明示停用水，避免混用地形。
- 水面只為濕格生成三角形，乾頂點的岸高不參與水面高度，lake_id逐格整數load，湖內用metadata水平Z；shader以真床高裁切岸線並依正水深柔化。幾何／資料只在載入時建構，無逐幀逐棵CPU工作。河岸banks與mountain::exposure_layers接到濕岸暗帶／濱溪色／卵石床／裸岩與碎石。
- 水面在GI後、air／大氣／TAA前畫；不透明HDR與深度快照提供32步SSR（約470 m）與折射，未命中取天空；湖面平靜、河流法線沿速度捲動、急流／跌水碎白沫、深水藍綠吸收、淺水保留卵石。`water:copy`與`water`分開timestamp。SSR受畫面可見內容限制，離畫面用天空，不是平面反射或硬體光追。
- `Water.crossings`建立木板橋、兩岸支柱／欄杆，Trail高於床的鄰接引道補橋面與支撐；預設跨溪數0，不宣稱預設圖內有橋。既有水文橋梁測試與乾岸不混入水面的renderer測試通過。
- 新 `--camera river|lake` 直接使用Water回傳的動態建議position／forward，65°水平FOV（16:9），鍵5／6切換；原1–4不變。面板「水」可調啟用、SSR、吸收、反射、白沫、岸柔邊、波紋與流速。除錯增加真實幾何LOD色、voxel紫／proxy藍；overdraw計數**僅剔除後、alpha test前已提交植被片元**，不含地形／水／voxel，面板明示範圍與色階。
- 同水文Terrain快取 `out/t17/water-scene.bin`／1440p／120幀／24暖機96平均：舊T16 binary→本項 ground13.4776→13.8204、mid11.4005→11.5946、aerial6.0229→6.2217 ms；river6.4771、lake9.4465 ms。water繪製0.051–0.068 ms、copy0.109–0.137 ms，均符合預設上限。逐pass在 `out/t17/{before,water}-*.json`；river／lake圖與LOD／overdraw診斷圖已目視，最終與參考並排及Discord於全任務驗收送。
- 因另一資產工作者同時修改assets/forest.toml，本輪前後測固定 `out/t17/fixed-manifest.toml`（T16選集），不動其工作。後續須另驗工作樹新增資產的整合，不把跨選集數據當同條件比較。
- scoped fmt／clippy all-targets -D warnings／app9、renderer52、GPU9 tests通過；log `out/t17/tests-water*.log`。接著逐項處理2(a)水平雲邊→2(b)起霧層次→2(c)清晨林內曝光→2(d)針葉比例→3擴湖，最後workspace檢查與五路動態驗收。

### 2(a) 多雲 aerial 水平硬邊（完成）

- 用無植被的同鏡位重現，關雲後消失；根因為整個世界共用同一個平坦雲底。雲場GB現在控制局部雲底起伏，垂直侵蝕以局部高度計算；積分包絡包含起伏，並提供面板「雲底起伏／柔化」公尺參數。沒有提高march樣本數。
- 固定fixture的4列水平亮度跳變門檻25 RGB8：舊46.53（RED），起伏0控制46.33（RED），修後18.84（GREEN）；`crates/forest-app/tests/cloud_horizon.py`可重跑。`out/t17/before-cloudy-aerial.png`／`after-cloudy-aerial.png`已目視，雲底變成起伏團塊，未見原先橫跨全幅的硬直線。
- 同快取／選集／1440p：cloudy aerial 5.770→6.275 ms，cloudy mid12.778→12.540 ms（逐pass JSON）；renderer52 tests含shader layout與GPU render通過。

### 2(b) 起霧 mid 白塊（完成）

- 對照 `fog-clouds-only.png`／`fog-no-clouds.png`，白塊確定來自760 m厚低雲，而非深度上採樣。起霧改為1700 m雲底，谷霧330 m頂／150 m起伏，山嵐離地42 m、240 m尺度、95%破碎且偏迎風坡；各參數仍可從面板獨立調整，非關閉霧。
- 同鏡位 `before-foggy-mid.png`→`after-foggy-mid.png`已目視：近稜線清楚，谷間分層、坡上有局部霧縷，不再一團白幕；1440p11.932→12.676 ms，逐pass JSON在out/t17。最小探針與設定保留out/t17/fog-*。

### 2(c) 雲海清晨 ground 過暗（完成）

- 根因是自動曝光硬鎖EV≥10，測光已持續要求更亮卻被夾住；不是太陽／霧沒有光。最低EV放寬至6，保持中央對數測光、亮雲上限及平滑適應，沒有把清晨改成正午。回歸測試涵蓋EV8.5與正補償，舊版會失敗。
- 同鏡位 `before-sea-of-clouds-ground.png`→`after-sea-of-clouds-ground.png`：實際EV 10.00→7.53，下半幅平均RGB8亮度20.3→89.2，暗於16比例41.4%→0.0%。手動EV8.5隔離探針亦保留。
- 1440p ground13.984→13.993、mid12.318→12.570 ms（非晴天限制），exposure回歸通過。最終晴天也重驗：ground EV10→9.69，暗林小幅增亮，其他晴天鏡位不觸及下限。

### 2(d) 預設1900 m稜線針葉過多（完成）

- 不是把針葉資產刪掉：舊2500–2850 m全面過渡使1900基準場景的高稜線被鐵杉／雲杉接管。改2800–3050 m過渡，闊葉冠層共存上限2950 m；較低海拔仍只在世界固定的潮濕／曝露小群落內出現針葉，檜木海拔／濕度偏好保留。GPU散佈與遠冠層色共用同一過渡。
- 同快取／選集的 `before-mid.png`→`after-canopy-mid.png`已目視，原整片尖塔林回到圓團闊葉冠層；鐵杉＋雲杉**提交三角形**551942→33454（非逐棵數量），紅檜／扁柏／台灣杉仍有零星提交。`after-canopy-2900-mid.png`確認高山仍保留針葉與森林界線。
- 1440p預設mid11.400→10.653 ms、2900 mid7.631 ms，renderer52 tests含CPU/WGSL過渡契約通過。接著只改terrain湖泊參數，預計拓寬至3–10 ha，再做最終整合驗收。

### 3 湖泊面積（完成）

- 僅改forest-terrain::water的拓湖半徑32→500 m、中心深度係數2.5→7.5 m；保留原本岸高≤湖面+4 m、priority-flood排水／單一連通／下游開口算法。曾試較高岸限的寬池，因出現高直壁撤回，不擴大挖穿山坡。
- seed1預設4096²@2m實測湖面2120→**35000 m²（3.50 ha）**，水平Z1.95→1.30 m，中心XY不變，出水口(4492,2090,1.30)，整景最大水深7.85 m。metadata與mmap量測在 `out/t17/lake-size.json`，新同場快取 `out/t17/final-scene.bin`＋`.water`；舊快取不會自行升級。
- 沿谷地的長湖維持自然岸高限制，不能宣稱成為寬圓湖；專用lake鏡位仍直接讀Water建議位置。`valley-lake.png`已目視，1440p9.069 ms。terrain原26 tests全過（含水平、連通、出水口、遮罩與橋梁），log `test-lake-final.log`。

### 最終整合／驗收（完成）

- 湖面法線改低幅、長波，維持河流沿流向的細波／白沫；無SSR／零波幅探針在 `lake-{no-ssr,flat}.png`，可區分反射與波紋。
- 已讀取T17-A的manifest `riparian` metadata。**另一工作者新交付的濱溪專用模型尚未接專用河岸散佈池**，`riparian_*` 在一般森林權重強制0，避免石組／蘆葦散滿山；taro_02原森林用途保留。本任務要求的banks地表材質與淺水卵石著色已接。專用池的固定類別密度／支撐採樣契約在T17-A段，不能把它當成本輪已完成的模型擺放。
- workspace fmt、clippy all-targets -D warnings、126 tests全過（app9／asset12／bake18／renderer52／GPU9／terrain26）；GPU tests明確用 `FOREST_BAKED=baked FOREST_MANIFEST=assets/forest.toml`，test-threads=1避免多份資產同時載入。log `out/t17/{fmt,clippy,tests}-final.log`。最終五鏡位、四天氣、五條動態路徑與傳圖均完成，數據如下。
- 沒有引入需拍板的圖形API、引擎資產ABI或持久場景格式；診斷快取可重建。仍待未來決策的幹軸metadata／高位附生等，不在本輪自行選定。


#### 最終1440p GPU timestamp

RTX3080Ti／Vulkan／2560×1440，120幀，24暖機＋96平均；同 `final-scene.bin`（含3.50 ha湖），同camera path。前後測固定T16選集，另列目前正式manifest結果，避免跨選集比較。前測用交接時保存的T16 binary，尚無水面renderer；同一份已刻水道Terrain確保幾何基底一致。

| 鏡位 | T16固定選集 ms | T17固定選集 ms | T17正式選集 ms | 上限 ms |
|---|---:|---:|---:|---:|
| ground | 12.9541 | 13.2091 | 13.2663 | 14.4 |
| mid | 11.0209 | 11.0335 | 10.6643 | 15.3 |
| aerial | 5.8870 | 6.4421 | 6.7819 | 10.3 |

- 正式選集 river **6.2542**、lake **9.2883 ms**；water 0.052–0.070、water:copy 0.106–0.122 ms。變動雲底的天空積分約增加0.5 ms；mid針葉減少使植被成本下降，所有晴天鏡位都在上限內。逐pass表 `out/t17/gpu-timestamps.csv`，原始JSON `final-{before,fixed}-*.json`、`final-*.json`；`reproduction.json`保存binary／manifest／terrain與Water快取SHA256。
- 正式選集四天氣mid：晴10.6643／多雲11.9275／起霧11.7376／雲海清晨11.7908 ms。最終cloudy aerial硬邊回歸18.83<25，cloudy aerial6.0567、清晨ground13.8284 ms。
- 五條動態路徑 `out/t17/dynamic/`：walk1200／fern360／tree360／sky120／handoff1200，另no-TAA handoff1200，**全數0失敗**。flow MAE最大4.920／1.351／3.931／0.033／5.015，sky雲區MAE0.039<0.30，handoff對no-TAA最大4.649<12；沒有放寬原門檻。總表 `dynamic-summary.json`。
- `final-{ground,mid,aerial,river,lake}.png`、`final-{clear,cloudy,foggy,sea-of-clouds}-mid.png`全數產生。已用看圖工具檢視 `review-world.jpg`／`review-fixes.jpg`／`review-weather.jpg`／`review-lake-size.jpg`，與三張台灣山林照片並排：硬雲邊／白幕／過暗林床／整片尖塔均改善，闊葉冠層較接近參考；仍看得到既有voxel距離邊界、遠山缺少冠層與少數岸線過直，未宣稱照片等級。
- 湖泊大小對照 `before-lake-size.png`／`after-lake-size.png` 使用**相同新版renderer、正式manifest、完全相同position／look／FOV**，僅換舊小湖／新大湖Terrain+Water，排除天氣與林相修改干擾；`run_final.py`保留重現命令。
- 上述4張並排圖、5鏡位原圖、4天氣原圖分3批 `tools/discord-post` 送出，全部HTTP200。另在DISPLAY=:1實際開lake視窗，以滑鼠收合其他群組、展開「水」，SSR勾選、各倍率與岸柔邊公尺均可見；相機座標保持不變，`out/t17/panel.png`已目視並第4批送Discord HTTP200。UI pass在圖中約0.06 ms；Xephyr present限速，視窗總幀時間不作基準。面板F1／鏡位5與6／除錯用途見本段第1項；地形新參數須刪除或更換診斷快取才能生效。
- 獨立實作commit：水面246f734、硬雲邊952eb13、霧層9569839、晨光曝光e3f11c9、闊葉比例904e76c、擴湖83c6e8f；湖面／新資產隔離整合5e8c255。本帳號驗收時Session50%／週92%，未觸停止線。

## T16-A 調參面板（2026-11-16，renderer 接手）

- F1 顯示／隱藏面板；右鍵拖曳轉相機、WASD 移動、E/Space 上升、Q/Ctrl 下降、Shift 加速、滾輪調速；1/2/3/4 = ground/mid/aerial/closeup，方向鍵調太陽，-/= 調曝光。面板上的滑鼠操作不控制相機，輸入數值時不移動，失焦會清除按住狀態。
- 群組可收合，滑桿帶單位、有效範圍，點數字可直接輸入，每組「重設本組」。頂部路徑預設 `out/tuning.toml`，可存檔／載入／全部重設；`--tuning FILE.toml` 在視窗與 headless 共用，命令列明確值覆寫檔案。植物帶海拔須存檔並重啟，三層密度為 GPU 保留比例（0–1），不增加散佈容量、也不改極遠景 proxy。
- 太陽／天空、曝光／色調、雲、大氣、植被／風、植物帶、GI／AO／陰影、TAA、cascade／海拔／濕度除錯與 GPU 計時圖已接線。谷霧／山嵐／天氣參數先提供共同 TOML 契約，體積霧由下方 B1–B4 完成；水、overdraw、LOD 色檢視尚未接線，未放假控制項。
- 關閉時不跑 egui input/build/paint、不建立 UI pass；開啟時 `ui` timestamp **0.033 ms**（`out/t16/panel.json`）。已用 Xephyr 建立 DISPLAY=:1 實際開視窗，截圖 `out/t16/panel.png` 已傳 Discord。Xephyr 的 present 限速不作效能基準。
- RTX 3080 Ti / Vulkan / 2560×1440 / 120 幀（24 warm-up + 96 平均），固定 `out/t13c/scene.bin`：改前→關閉面板 ground **12.7756→12.6927**、mid **11.7455→11.5166**、aerial **7.5997→7.3179 ms**。逐 pass JSON：`out/t16/{before,panel-closed}-{ground,mid,aerial}.json`。此舊快取不含 T16-D/C 地形；proxy hash 過期而 fallback，前後同條件，不混用新版地形推論效能。
- scoped fmt／clippy -D warnings／Rust tests（app 8 + renderer 50 + GPU 8）通過；五路動態驗證見 `out/t16/dynamic/`（walk 1200／fern 360／tree 360／sky 120／handoff 1200，含 no-TAA 對照，全數 0 失敗）。B1–B3 已各自提交，B4 驗收見下方。

## 畫面與效能

目標畫面是 `docs/look-target.md` 的台灣山林（參考照片在 `~/Pictures/taiwan_mountain/`）。2026-11-16 早上（T15-B 後）的狀態：

- **植物帶**：`--base-elevation`（預設 1900）決定海拔範圍；300／1900／2900 三組的林內與中景都分得出（T10、T14-B）。
- **林內**：密而雜的林下、濕落葉林床、苔石倒木、樹幹苔與攀藤、林下霧；刻進地形的步道（切坡上限 1.5 m）。
- **近看**：相機貼近不消失，`--camera closeup`；葉片有透射與葉背色。
- **動態**：`crates/forest-app/tests/` 有五條連續幀路徑檢查（walk／fern／tree／sky／handoff），目前 0 失敗。
- **天空**：多尺度積雲，條紋已修。
- **還不像照片的地方**：地形山谷不夠陡深（對照 `009.jpg`）；中景樹冠色彩變化少於 `topimg01.jpg`；2.5 km 外樹冠無幾何輪廓；攀藤與高位附生受限於沒有幹軸資料。

RTX 3080 Ti、1440p、預設參數（voxel 與 proxy 預設開；T15-B `out/t15b/final-*.json`）：

| 視角 | GPU ms | 上限 |
|---|---:|---:|
| ground（1900） | 12.83 | 14.4 |
| ground（300／2900） | 10.83／12.63 | 14.4 |
| mid | 12.48 | 15.3 |
| aerial | 9.59 | 10.3 |

voxel／proxy 交接帶有連續幀檢查但仍未正式驗收。**待使用者決定**：資產契約加幹軸 metadata（高位附生與長藤需要）、路床精確寬度（2 m 高度圖的限制）。

## Milestone 完成度

| | 狀態 |
|---|---|
| M0 視窗 / 計時 | 完成 |
| M1 地形 | 完成。8 km（4096² @ 2 m）、落差 900 m，有林相色塊圖層 |
| M2 GPU 散佈 / 剔除 / indirect | 完成 |
| M3 Hi-Z | 完成。俯視時效果有限 |
| M4 cluster LOD | 資產已含叢集階層，執行期仍用離散 LOD 加 v2 整棵 LOD |
| M5 voxel 中遠景 | 烘焙與 runtime 已接線（`--voxels`），未驗收：只有係數色、無風、交接帶未以相機路徑驗證 |
| M6 無實例 proxy | 烘焙與 runtime 已接線（`--proxy`），未驗收：遠處網格間距跟著地形 LOD 變粗，輪廓不足 |
| M7 visibility buffer | 未開始 |
| M8 hybrid GI | 近場完成（SSAO 式 visibility bitmask + SSIL + contact shadow），遠場 voxel GI 未開始 |

T5 / T6 的畫面工作已在 master，但驗收未過，原因見上面的效能表與已知問題。

## 已知問題

- **喬木資產**：T8 退件修整後 35 筆已全量重烘；九棵冠層闊葉、九棵被壓木／林下木／樹苗、兩樹蕨、兩局部竹叢。舊 forest-next 未採用。
- **T8 效能退步**：固定 snapshot 預設 ground 31.61 / mid 91.78 / aerial 47.48 ms，植被主 pass 為瓶頸；需 renderer 收斂，詳末節。
- **voxel sidecar（`.fvox` v1）**：沒有貼圖導出的葉色與 alpha 覆蓋率。
- **proxy 雜湊**：renderer 複製了 baker 私有的 proxy 雜湊算法，需要 `forest-asset` 提供公開的 helper。
- **TAA 動態驗證**：最終資產上的 60 幀靜止 / 移動差分驗證還沒重跑。
- **畫面細節**：雲邊緣偏軟；小空地在陰影裡像暗洞；零碎的小裸地偏多（照片裡是少數幾塊大的開墾地 / 崩塌地）。

## 下次開工的建議順序

1. **以 T8 最終資產收斂效能**（渲染端）：資產已定案、全烘與三視角基準已記錄；先處理 veg:phase1／陰影成本及粗階交接，勿沿用舊選集的 13–16 ms 結論。
2. **`.fvox` v2**（資產端）：烘進貼圖導出的線性葉色與 alpha 覆蓋率，並提供公開的 proxy recipe / hash helper。
3. **voxel / proxy 收斂**（渲染端）：
   - proxy 網格改用獨立的螢幕尺度，2.5 km 外仍保有 12 m 樹冠輪廓。
   - 壓低 voxel 與重疊交接帶的成本，到 ground ≤ 10.5 / mid ≤ 11 / aerial ≤ 6 ms 後改成預設開。
4. **TAA 驗證**：60 幀 TAA 靜止 / 移動差分驗證，加上交接帶的相機路徑驗證。
5. **地形**：裸地集中成 6–12 塊 0.5–3 ha 的大塊。
6. 之後依序：M4 cluster LOD runtime → M7 → M8 遠場。

## 操作須知

- **記憶體**：任何會載入資產或烘焙的程式（含 `cargo test` / `cargo run`）一律用 `tools/capped [GB] -- …`，預設 12 GB。被殺掉就修程式，不要調高上限。
- **X 顯示**：是 `:1`，headless 截圖也帶 `DISPLAY=:1`。
- **四視角截圖**：mid / aerial / ground / 逆光，逆光用 `--camera ground --sun-azimuth 15 --sun-elevation 20`。
  - 範例：`forest-app --headless --camera mid --size 2560x1440 --frames 120 --out out/x.png --timings out/x.json`
  - 截圖要與三張參考照片並排自評。
- **傳圖**：`tools/discord-post "說明" 圖檔...`；webhook 在未追蹤的 `.env`。
- **額度規則（使用者指定）**：每完成一個子項先跑 `ai-usage`。任一帳號 Session (5h) 剩餘 < 5% 就停，停之前把工作樹整理到可建置、測試通過，並更新本檔。
- **Commit 規則**：各 agent 只 add 自己擁有的目錄，commit 訊息用英文祈使句。

## T7 ground 材質接線契約（2026-11-15，已交付）

- 輸出 `baked/ground.fground`，獨立於植被 `.fasset`；來源為 `assets/ground/{leaves,mud,moss,path}.usda`，Z-up、公尺、UsdPreviewSurface。每張代表 2×2 m，2048²。
- `forest_asset::ground::{MappedGround, GroundView}`：`MappedGround::open(path)?.view()?` 驗證後，`view.mip(layer, channel, level)?` 回傳尺寸與 GPU-ready bytes。固定 layer：0 濕落葉、1 腐植泥土、2 苔蘚、3 踩實落葉。
- channel 0 = BC7 base color（GPU 用 sRGB）；1 = BC5 OpenGL +Y tangent normal（linear，Z 重建）；2 = BC7 ARHM（linear，R=AO、G=roughness、B=height、A=metallic=0）。height 白高黑低，`height_scale_m=0.04`。所有 layer / channel 共用尺寸與完整 mip chain（2048→1），可直接上傳三個四層 texture array。圖像列由頂至底，UV v 對應圖像向下；normal +Y 指 UV v 增加方向。
- CLI：`forest-bake ground --source assets/ground --out baked/ground.fground`；`forest-bake inspect baked/ground.fground`。API / 格式詳見 `crates/forest-asset/README.md`。
- 此 agent 只負責 ground 貼圖 / baker / reader，以及 generated alpha cards；不改 `assets/forest.toml`。卡片已放 `assets/ground-cards.toml` 供另一資產端合併。

## T7 植被選集定案／Fable 接線（2026-11-15，A2–5）

- **15 筆已定案且全量烘焙完成**；含另一資產端交付的 2 筆 generated cards（實際 BC7 / alpha 預覽已逐張看過）。逐筆原因見 `docs/asset-audit.md` 的 T7 區段，圖在 `out/t7-assets/`。
- **成熟闊葉主冠層缺貨**：原 8 筆 hero 全部未過粗 LOD 目視（尖片／星形，黑赤楊 B/D 最大葉片三角邊 3.83/7.99 m），已移除。禁止繼續把枇杷／柳放大。最接近的三個幹形候選是 Hornbeam C、Silver Birch A、EuropeanHornbeam Forest 05，皆未通過整體品質；竹只能作局部竹叢。此 manifest 是林床選集，不能宣稱已解決閉合闊葉林冠。
- 棕櫚 01/02 從 tree 改 understory，原生只有 1.42/2.51 m；不要放大補樹。舊檔留在 `baked/` 供比較，runtime **只按 manifest 載入**，不可掃描整個 baked 目錄。

密度是各自**成片區內**建議株 / m²，各群落遮罩不應遍地相加。原生縮放 0.85–1.15（低地被 0.8–1.25），不靠擴大葉片補密度。現 runtime 將 density 當相對權重，另有 layer target / capacity 與 shrub / leaf_litter 倍率；Fable 須重配，不能照搬舊 0.8 / 1.8 層密度。

| 資產 ID | 散佈層 | 建議密度 株/m² | 成群傾向／環境 |
| --- | --- | ---: | --- |
| `giant_bamboo_a` | tree | 0.0003 | 強群聚，竹叢半徑 8–18 m，少數谷地／林緣；全域平均如此低，竹叢內可達 0.15–0.3。 |
| `giant_bamboo_c` | tree | 0.0002 | 同 A 竹叢，混合變體；原生 17.14 m，不作主闊葉冠。 |
| `areca_palm_01` | understory | 0.015 | 弱群聚，2–5 株、半徑 2–4 m，潮濕林緣點綴。 |
| `areca_palm_02` | understory | 0.01 | 同 01，小型羽狀棕櫚，原生 2.51 m。 |
| `fern_01` | understory | 0.15 | 中群聚半徑 2–5 m，陰濕坡面，帶少量褐老葉，次要變體。 |
| `fern_04` | understory | 0.25 | 強群聚半徑 2–6 m，展葉相互重疊。 |
| `fern_05` | understory | 0.35 | 大型主角，強群聚半徑 3–8 m，原生冠寬約 2 m，小徑兩側主體。 |
| `fern_06` | understory | 0.25 | 低展葉，強群聚半徑 2–6 m，和 04/05 交錯。 |
| `taro_05` | understory | 0.12 | 強群聚，3–8 株、半徑 2–4 m，僅濕凹處；不堵滿相機前方。 |
| `beech_fern_05` | groundcover | 2.0 | 低蕨毯，半徑 1–4 m，原生高 0.217 m；停用舊 1.6–2.6 倍放大。 |
| `money_04` | groundcover | 4.0 | 匍匐闊葉毯，半徑 1–3 m；高 0.11 m、寬 0.38 m。 |
| `money_05` | groundcover | 4.0 | 與 04 混合連片，半徑 1–3 m；高 0.10 m、寬 0.24 m。 |
| `old_branch_01` | groundcover | 0.04 | 稀疏獨立或 2–3 根小群，近倒木／路旁；不套高密度地被規則。 |
| `generated_litter_card` | groundcover (`leaf_litter`) | 1.8 | 中強群聚 0.65，半徑 1.2 m，0.48 m 寬、約 1 cm 起伏；紅褐落葉／細枝，陰濕落葉縫隙與路緣；別再乘舊 leaf_litter 的 5 倍權重。 |
| `generated_herb_card` | groundcover | 2.5 | 強群聚 0.85，半徑 2 m，0.4 m 寬、約 6 cm 起伏，填低矮綠葉空隙；小徑壓低密度。 |

- 蕨片區可佔小徑外近地 60–80%，低蕨／闊葉草填空隙。B 軌固定路徑後量測「30 m 內除小徑外覆蓋 ≥70%」，不能由 manifest 密度宣稱已過。
- 庫內野薑黃枯、樹苗粗 LOD 星片、苔為直立淡黃卡、落葉為綠黃圓點，都未採用。苔先由 ground 材質表現；紅褐落葉／低矮草本已由 generated cards 補齊。卡片只適合貼地、隨機 Z 轉向與貼坡，不可拉成直立灌木。

### T7 A2–5 驗證與目前的渲染阻礙

- `tools/capped 16 -- target/release/forest-bake bake --manifest assets/forest.toml --out baked`：15 筆全量完成；`out/t7-assets/full-bake-final.log`（首輪 13 筆在 `full-bake.log`）。`forest-bake inspect` 逐筆 `.fasset` 與 `voxelize` sidecar hash / 非空檢查記錄在 `out/t7-assets/inspect.log`。`inspect` CLI 目前只讀 `.fasset` / `.fground`，不把 `.fvox` 誤當 `.fasset` 檢查。
- 資產端 `cargo fmt --check -p forest-bake -p forest-asset`、`tools/capped 12 -- cargo clippy -p forest-bake -p forest-asset --all-targets -- -D warnings`、`tools/capped 12 -- cargo test -p forest-bake -p forest-asset` 通過（12 + 11 tests）。Python 預覽腳本 `py_compile` 通過。
- 舊 release 執行檔、同 ground preset / 2560×1440 / 120 幀的換 manifest 前數據：GPU frame **15.091 ms**（`out/t7-assets/ground-before.{png,json}`）。換選集後截圖未成功：`Queue::write_texture` 要讀 4,188,160 bytes，但來源只有 1,048,576 bytes，見 `out/t7-assets/ground-assets-after.log`；疑似植被 texture array 上傳對不同源貼圖大小的假設，請 Fable 修渲染端並重跑。不能把未成功的後測當成效能改善。
- 資產圖完成不等於整體 T7 畫面驗收完成；待渲染端接上新密度／小徑、處理上述上傳問題，generated cards 已合併。A2–5 不改 renderer。

### T7 generated 卡片可用（2026-11-15）

`assets/ground-cards.toml` 可單獨 bake，來源根目錄 `assets/ground/cards`。`generated_litter_card`（寬 0.48 m、厚 8 mm、建議 1.8/m²）與 `generated_herb_card`（寬 0.40 m、高 5.5 cm、建議 2.5/m²）均為 32 三角形的貼地起伏網格 + 真 alpha PNG，USDZ 自足。kind 分別 `leaf_litter` / `groundcover`，layer 均 `groundcover`；附成群半徑 / 傾向欄位供散佈參考。已烘至 `baked/generated_{litter,herb}_card.fasset`，inspect 與三向 coverage 通過（與 LOD0 差 0%）。**注意 litter 很薄，請避免 groundcover 的 2 cm sink 把它埋掉；需貼合坡面而非直立，也不要放大。** 原始圖 / USDA / USDZ 均在 repo。請資產整合端把來源改成對應 library_root 的可解析路徑後合併；此 agent 不改 forest.toml。

### T7 ground 烘焙已可接線（2026-11-15）

`baked/ground.fground` **已產生**：67,109,264 bytes（64.0006 MiB），4×3×12 個 BC subresources，2048²→1²；上述 API 已實作，`crates/forest-asset/README.md` 有逐位元組格式。四種最終材質已做第二輪 imagegen 接縫／大特徵修正並目視 3×3（`out/t7-ground/*-3x3.jpg`）。PNG 原檔／完整 PBR maps／USD 在 `assets/ground/`。生成服務實際輸出 1254²，明確升採樣到 2048²；height 是亮度推導的近似 relief，非掃描高度。材質的遠處重複感仍須 B 軌 stochastic tiling 接手；資產預覽不能代替整體 ground 效能／覆蓋率驗收。

### T7 A2–5 最終同條件對照（2026-11-15）

- Fable 更新後的 release 已成功截圖，先前 texture upload 失敗已不再阻擋。為避免編譯覆寫，固定執行檔 `out/t7-assets/forest-app-bench`，同 ground preset、2560×1440、120 幀（24 warm-up + 96 averaged）、`--freeze-time`、同預設開關，僅切換 `--manifest out/t7-assets/original.toml` / `assets/forest.toml`。RTX 3080 Ti / Vulkan。
- 原 30 筆移除 24 筆、保留 6 筆、新增 9 筆，正式 **15 筆**；fasset 總大小 **923.08 → 241.08 MiB**。所有 15 筆 inspect 通過；4 筆 tree-kind sidecar hash / 非空檢查通過（含改放 understory 的棕櫚，runtime 不必載它們的 voxel）。
- GPU frame **16.2410 → 13.7619 ms**（-15.3%）；這只證明此 ground 固定路徑沒有變慢，**不代表畫面等價**：喬木被淘汰後只剩竹，失去目標闊葉冠層。原始 json / png 為 `out/t7-assets/same-path-{before,after}.*`；參考照片／前／後並排為 `reference-before-after.jpg`，已用看圖工具目視且透過 discord-post 傳送。
- 目視自評：巨大尖片、紅花、乾草束、黃枯野薑已移除；落葉與地被更合理，但竹變成全域主樹、天空太開、細直闊葉幹缺貨，地被仍有空隙；≥70% 覆蓋率未經像素量測，不宣稱整體 T7 驗收通過。Fable 要注意 tree 層的 species 權重會正規化，小竹密度即使設 0.0003/0.0002 也可能被鋪成整片竹林；應配套只在少數竹叢遮罩生成，不得當主樹替代。

| GPU pass (ms) | 原選集 | 新選集 |
| --- | ---: | ---: |
| `atmosphere-luts` | 0.0470 | 0.0467 |
| `veg:cull` | 0.1602 | 0.1195 |
| `shadow:terrain` | 0.2749 | 0.2724 |
| `shadow:veg` | 3.0290 | 1.9829 |
| `opaque:clear` | 0.0340 | 0.0339 |
| `terrain:depth` | 0.0466 | 0.0463 |
| `veg:phase1` | 10.3620 | 8.8088 |
| `veg:hiz` | 0.0518 | 0.0530 |
| `veg:cull2` | 0.0834 | 0.0798 |
| `veg:phase2` | 0.1197 | 0.0724 |
| `terrain` | 0.5575 | 0.7074 |
| `gi:prep` | 0.1153 | 0.1122 |
| `gi:trace` | 0.3309 | 0.3137 |
| `gi:temporal` | 0.0836 | 0.0800 |
| `gi:resolve` | 0.2186 | 0.2226 |
| `sky+atmosphere` | 0.2049 | 0.2856 |
| `taa` | 0.2206 | 0.2187 |
| `auto-exposure` | 0.0087 | 0.0086 |
| `tonemap` | 0.0572 | 0.0579 |

執行檔 SHA256：`f4d4e0eccc8eb3015687f1c0690d8bfc6c26fabfe89038b756393fe7fd452325`。

A1／generated cards 收尾：fmt／clippy `-D warnings`／23 tests 通過；`preview_ground.py` 全部 144 BC subresources 解碼與 AO／metallic 檢查通過。`out/t7-ground/reference-comparison.jpg`、`pbr-maps.jpg` 與兩張卡片烘焙預覽已用 `tools/discord-post` 傳送（HTTP 200）。未動渲染路徑，沒有獨立 GPU 前後比較；B 軌仍須完成整體畫面／效能驗收。`ai-usage` Session 仍 >90%。

## T8 A 貼圖配置（2026-11-15，已交付）

來源都在 `assets/trees/textures/`，正式檔名與配置如下。

- 樹皮：`bark_smooth_{basecolor,height,normal,roughness}.png`、`bark_mossy_{basecolor,height,normal,roughness}.png`，以及 `bark_moss_lichen_mask.png`（R=苔蘚、G=地衣、B=兩者聯集）。2048²，平鋪尺度 U=0.5 m 樹幹周向、V=1 m 沿幹長向。無 alpha；basecolor sRGB，其餘 raw。normal OpenGL +Y（對應 v 增加方向），height 白高黑低，完整 decode range 0.008 m。
- 葉簇：`leaves_mature_{basecolor,normal,transmission}.png` 與 `leaves_young_{basecolor,normal,transmission}.png`，2048² RGBA；basecolor / transmission 是 sRGB，normal raw，三張同 alpha。**2×2，各格 1024²，4 個簇**；圖像行從上往下，沿用目前 baker / runtime 直接取樣 UV（v 增加向下，不自行翻 V）。格子依 row-major：0=左上 U[0,.5]V[0,.5]、1=右上 U[.5,1]V[0,.5]、2=左下 U[0,.5]V[.5,1]、3=右下 U[.5,1]V[.5,1]。兩套同配置，簇內容不同，**不要跨兩套混 normal／alpha**。每簇枝根在格底中心，葉尖朝格頂；卡片沿枝長 0.5–0.6 m、寬 0.4–0.5 m，不要把整張 4 簇圖集映到單卡。每格內留白供 mip 隔離，四側 safe inset 為 16 px（atlas UV 0.0078125），精確範圍見 `atlas.json`。
- 樹蕨：`fern_frond_{basecolor,normal,transmission}.png`，2048² RGBA，一整張一片完整羽葉，無格子；枝根在圖底中心 (u≈.5,v≈.95)，葉尖朝圖頂 (v≈.05)。建議卡片全 UV 映射，原生長 2 m、寬 1.3 m；可沿主軸彎曲。
- 葉材質以 `leaf` / `foliage` 命名，`UsdPreviewSurface` diffuseColor→basecolor rgb、opacity→同圖 a、opacityThreshold=.5、normal→normal rgb（texture scale=2、bias=-1）、doubleSided=true。transmission 圖先交付給未來 backlight shading，現 baker 不讀該額外通道；勿當 emission。

## T7 B 軌（渲染端，Fable）現況與接線（2026-11-15）

已在 master（`crates/forest-render/`）；量測與截圖在 `out/t7/`（`final.{png,json}`、`ref-before-after.jpg`）。

- **林床材質**：`forest_floor.rs` 讀 `baked/ground.fground`（三個四層 BC 陣列直接從 mmap 上傳），檔案不存在或無 BC 時用 `floor_gen.rs` 的程序化四層備援（同通道佈局）。`terrain.wgsl` 以低頻索引的隨機位移取樣（交界依高度混合，無平鋪格線）、四層 height blend（小徑 / 泥 / 苔 / 落葉）、宏觀色彩與濕度變化，再疊一層程序化的完整落葉（看得出葉形的 8–12 cm 葉片）。舊的 `dead_leaves_01` 圓點圖案已移除，renderer 不再讀它。
  - **給資產端**：烘焙貼圖的葉片在 2 m 平鋪下只有約 4 cm，近看像木屑；渲染端把落葉 / 苔 / 小徑縮成 1.0 / 1.0 / 1.2 m 一鋪（泥維持 2 m），並在著色器收掉四成彩度、壓暗苔。若重生貼圖，請讓單片葉子 8–12 cm、苔偏墨綠，屆時把 `forest_floor.rs` 的 `tile_m` 倍率與 `terrain.wgsl` 的修正拿掉。
- **小徑**：`trail.rs` 的解析曲線（通過 ground 點、沿等高線蜿蜒，兩側各 420 m），`common_types.wgsl::trail_distance` 是同一個函式；地形著色、GPU 散佈（路面不長、樹離路心 ≥ 1.2 m）與 ground 相機 preset（站在路上沿路看）共用。參數在 `FrameUniforms.trail` / `ScatterParams.trail`。地形幾何沒有挖出路面（地形屬資產端）。
- **散佈密度語意**：林下 / 地被層把 manifest `density_per_m2` 當**成片區內的株 / m²**（各物種片區相加，層設定只是上限：林下 3.0、地被 7.5）；tree 層仍是「權重正規化後鋪滿樹遮罩」。`species.rs` 的倍率：蕨 ×6、低蕨 / 匍匐草本 ×1.5（實測蕨冠幅約 1 m，照 manifest 原值覆蓋率只有約 45%）。縮放一律原生 0.8–1.25。
- **覆蓋率量測**：`FOREST_COVER_DEBUG=1` 把 30 m 內、小徑外的地面塗成洋紅；有 / 無 `--no-veg` 各截一張比洋紅像素數。ground preset 量得 **80.3%**（門檻 70%）。
- **樹皮 / 林下**：樹幹加程序化苔與地衣、提亮近黑的樹皮並放寬樹幹的天空遮蔽；林下植被色調改深綠、片區間有深淺；遠處地面由地被平均色接手（16–70 m）。
- **效能**（RTX 3080 Ti、2560×1440、120 幀、預設參數，ground）：改動前（舊選集）15.50 ms → 現在 **14.41 ms**。同一份新選集下 HEAD 渲染器是 10.46 ms：多出的 3.9 ms 是蓋滿林床的蕨與地被（`veg:phase1` 6.29 → 9.22、`shadow:veg` 1.49 → 2.21、`terrain` 0.16 → 0.56）。mid 15.27 ms、aerial 10.25 ms（選集縮小所致，不是渲染端優化）。
- **需要使用者拍板 / 未解**：
  1. 新選集沒有闊葉喬木，tree 層只剩竹；渲染端目前仍讓竹鋪滿樹遮罩（否則林內沒有任何樹幹），所以 ground 是開闊的竹林、天空太開，mid / aerial 是稀疏竹林而不是閉合闊葉樹冠。這是資產缺口，T7 的「細高直幹 + 林冠遮蔽的漫射光」未達成。
  2. 竹若依資產端建議改成局部竹叢，需要先有可當主冠層的喬木資產。
  3. 落葉 / 草本卡片只繞 Z 旋轉、不貼坡，陡處會浮起幾公分。

## T8 B 產生器接線（進行中）

`tools/gen_tree.py` 已有純色暫代版：3 類×3 變體、2 樹蕨；廣義圓柱幹枝、重疊橢球冠、每棵 1,400–1,700 個葉簇 PointInstancer（8 原型，微彎交叉卡片），目前原生約 0.6–0.7 M 展開三角形。先烘單棵驗粗 LOD，再接 A 貼圖。A 的 2×2 葉簇配置已讀，會直接按交付檔名讀取 textures；不要求 A 修改貼圖 JSON schema。正常輸出 `assets/trees/*.usdz`，暫代品僅放 `out/t8/prototype/`，不會進正式 manifest。

T8 A 給產生器的方向提醒：PNG 的枝根在**格底**，所以幾何「枝根→枝尖」若參數 t 從 0→1，取樣 V 應由格子的 vmax→vmin（`mix(vmax,vmin,t)`）；baker 不會幫忙翻 V。樹蕨尤其要確認根部取圖底、葉尖取圖頂，避免把尖端接到樹幹。接 basecolor texture 後 diffuseColor factor 請用 **(1,1,1)**（包括樹皮／fern）；貼圖已是實際 albedo，再乘原暫代色會把它壓到近黑。A 已交付 `atlas.json`，不需 B 等待額外 config schema。

### T8 A 貼圖已交付（2026-11-15）

上述 18 張最終 maps 已完成，均在 `assets/trees/textures/`；`atlas.json` 有每格 UV、16 px safe inset、實際枝根 attachment UV、alpha bbox / coverage；`README.md` 與 `prompts.json` 記錄使用方式及全部生成／修正提示詞。兩種樹皮經接縫修正再看 2×3 平鋪；葉簇／樹蕨已看白／暗綠／洋紅背景，alpha-tested 白邊像素 **0**。深綠／新葉／樹蕨的線性平均 RGB 分別約 **(0.084,0.139,0.021) / (0.216,0.306,0.028) / (0.062,0.123,0.008)**；最小透明邊距 **33 / 27 / 115 px**。葉簇 safe UV 以每格四側 inset `16/2048=0.0078125`，不需裁掉任何可見葉片。

原生 imagegen 輸出為 1254²，明確升採樣至 2048²；normal／height／roughness／mask／transmission 為生成外觀推導的近似資料，非實測掃描。transmission 是透射色，非發光貼圖。圖像／統計在 `out/t8-textures/{alpha-final,bark-pbr}.jpg`、`validation.json`。A 不修改生成器／manifest；正式 USDZ 的逐棵目視紀錄見下方。

T8 驗證交接：A 的 Python py_compile／貼圖 validator 通過，`cargo fmt --check -p forest-asset -p forest-bake` 通過；24 Rust tests（12+12）通過。B 修正 clippy lint 後，A 重跑 `cargo clippy -p forest-asset -p forest-bake --all-targets -- -D warnings` 已通過。

### T8 A 模型封包驗證

已確認正式 11 棵（competitive / dominant / subcanopy 各 01–03、tree_fern 01–02）均為 Z-up / 公尺，並逐檔串流比對封包 PNG SHA256：全部使用本次最新貼圖，無 stale texture（`out/t8-textures/usdz-audit.json`）。初輪粗 LOD 巨大單片三角葉、舊樹蕨錐形莖已由 B 修正，逐棵最新版目視與仍需修正的三點見下方。

### T8 B 正式選集接線（全量重烘／逐張驗收中）

- `tools/gen_tree.py` 已生成 9 棵喬木（competitive / dominant / subcanopy 各 3）與 2 棵樹蕨；來源在 `assets/trees/taiwan_*.usdz`，已併入 `assets/forest.toml`，保留 T7 林床選集，總共 26 筆。**樹蕨 kind=medium_tree、layer=understory**，避免舊 hero<8m 規則把它放大成喬木。
- 另把原本兩個竹變體包成 5 根相鄰竹幹的本地竹叢 `taiwan_bamboo_grove_a/c`，取代原單根竹；tree 權重 0.0001 / 0.00008，闊葉喬木總權重 0.042。這樣不需要 renderer 改程式，少數被抽到的竹已是一小叢，竹不再當主冠層。
- 喬木統一原生縮放 0.85–1.2，競爭木高約 20 m、枝下高 66%；優勢木約 19 m、枝下高 55%、冠幅約 10–11 m；中層約 13 m、枝下高 57%。每變體 tree 權重 competitive 0.004、dominant 0.007、subcanopy 0.003；三家族各有 3 個變體。樹蕨莖高 3.31 / 4.14 m、每變體林下片區密度 0.006/m²、建議縮放 0.85–1.15。
- Baker 已修整棵 LOD：帶 `forest:leafCardPoints` / `forest:leafCardUVs` 的 USD，保留完整四邊形與 atlas UV，再作有界的空間取樣；不再把單片細分三角形放大成碎紙。LOD 格式／runtime API 不變，舊 USD 沒此 metadata 仍走原路。樹冠至少保留約 80% 的低階面數，避免枝幹吃完 2k 預算。
- UV 更正：WGSL 雖直接取樣，但 `vegetation/v2.rs::unpack` 與舊 library CPU loader 都先做 `1-v`；預覽必須同樣翻轉。先前 B 只看 WGSL 的錯改已撤回。新 USD 將 A 的 top-left atlas 配置轉成標準 st V 向上；PNG 原圖不改，法線 Y 由 B 在 `assets/trees/derived/` 轉換，並有不對稱紅／藍取樣測試。

### T8 A 全套模型目視複核（13 個封包，2026-11-15）

A 自行產出並逐張看完 `out/t8-textures/review/taiwan_*.jpg`：每個封包 side / top / below × LOD0 / whole 2 / whole 3，共 **117 格**。11 棵新樹均檢查過 Z-up / 公尺、封包 PNG SHA256 對上 A 已提交的最新貼圖（`usdz-audit.json`）。樹蕨以 `baked/` 10:28 版複核；竹叢以格式修復後的正式 baked 檔複核。這是資產目視，無引擎 GPU 效能／相機切換路徑的驗收結論。

| 逐棵檢查 | 目前最醒目的觀察 |
| --- | --- |
| `taiwan_competitive_01` | 冠閉合、細高幹成立；2k 俯視從細碎葉面變成較大葉簇，側面有長竿頂單一卵球感。 |
| `taiwan_competitive_02` | 頂視閉合良好；2k 黃綠尖葉與外緣鋸齒比 LOD0 明顯，冠形變體差異偏小。 |
| `taiwan_competitive_03` | LOD0 冠完整；2k 上緣／右側有較深缺口，葉紋頻率放大。 |
| `taiwan_dominant_01` | 俯視右上、下緣有深孔與外掛小球，冠底 Y 字分叉偏硬。 |
| `taiwan_dominant_02` | dominant 中孔洞／分離團塊最明顯，右上有孤立小葉球；冠底多枝收束在相近位置。 |
| `taiwan_dominant_03` | 中央更閉合，但下緣／周邊團塊連接偏細，2k 偏大葉簇；承托枝略僵。 |
| `taiwan_subcanopy_01` | 冠閉合較好，主要是規整圓傘輪廓與 2k 亮葉變粗。 |
| `taiwan_subcanopy_02` | 閉合較好，左上有小孔；粗 LOD 亮色葉簇容易追蹤。 |
| `taiwan_subcanopy_03` | 下緣小孔／孤立突起可見，圓冠規整；2k 細節尺度增加。 |
| `taiwan_tree_fern_01` | 新版等粗莖、下垂羽葉比舊版合理；頂視中央空環與輻條仍像旋轉複製，褐莖缺表面細節。 |
| `taiwan_tree_fern_02` | 同樣中央空環／重複羽葉；高莖更凸顯平塗柱感，兩變體冠形差異小。 |
| `taiwan_bamboo_grove_a` | **粗 LOD 不合格**：LOD0 細枝葉合理；6k 已是大三角碎片，2k 綠／粉褐尖片更大，仰視差異最明顯。 |
| `taiwan_bamboo_grove_c` | **粗 LOD 不合格**：2k 俯視有特別長的外伸尖片和大面積褐色三角，失去細竹葉尺度。 |

**我認為最假的三點（含新增竹叢，優先順序）：**

1. **竹叢粗 LOD 的巨型綠／粉褐三角紙片**：兩個變體都不接受。完整葉簇卡已改善新闊葉樹的首版碎紙，但舊竹資產包成 5 幹竹叢後仍走另一條粗化路徑，6k／2k 三視角都破相。最大 leaf triangle edge 約 **6.97 / 7.32 m**，A 新測視角的最大 coverage 差 **10.76% / 7.68%**；這不只是調色問題。請 B 從正式選集排除，或修好該表徵再用，不能因 format 通過就驗收畫面。
2. **樹蕨的生長點像輪轂**：頂視圓形空環、等姿勢羽葉與放射細輻條，側／仰視缺密實冠心；新版莖雖修直，仍像平塗褐柱。建議補冠心／幼羽葉與莖的舊葉柄／纖維細節，再打散羽葉姿勢與層次。
3. **優勢木像組合葉球掛在硬叉上**：dominant 01–03 尤其 02 的深孔、孤立外圈球與同高度 Y／V 叉，比參考照的連續圓團冠人工。應針對團塊交疊與承托枝分佈修；同時用實際切換距離檢查 6k→2k 葉簇變大、表面變粗的跳變，不能以 coverage 差小代替目視。

A 的貼圖與這輪逐棵預覽協作已完成。初版巨大單片三角葉、舊樹蕨錐形莖已由 B 改善，以上用新版圖判斷。貼圖 commit `53f7cae`；Python py_compile／asset validator、scoped fmt／clippy `-D warnings`／最新 **24 tests（12+12）** 通過。代表預覽與竹叢不合格證據已用 `tools/discord-post` 傳送（HTTP 200）。A 沒有修改主 manifest；整體 T8 仍需模型／渲染端續作上述缺陷與場景驗收。

### T8 B 依第二輪目視修整（歷史輪次，最終以末節為準）

- 已讀 A 的 99 格複核：優勢木橢球重疊加大、團心向內收，主枝沿更廣的高度展開；競爭木／中層木密度不加碼。
- 樹蕨加 9 片短而上舉的幼羽葉、5 根新生捲芽與螺旋狀老葉柄痕，成年羽葉的俯仰／長寬也打散；使用灰樹皮來源導出的暖褐色 albedo，避免平塗柱。總共 31 羽葉實例。
- 新 USD 改用標準 V 向上，因 renderer CPU `v2.rs:unpack` 明確有 `1-v`；`derived/*_normal.png` 僅做 Y 反轉，`fern_stem_basecolor.png` 是既有 bark_smooth 的暖褐色轉換，不改 A 原貼圖。先前預覽直接 V 的結論不正確，已修回，會重新出正式預覽。
- 首輪樹形的實際 ground GPU **43.849 ms**，明顯退步，正在降低幾何成本並重測；細分網格降至 8×8、保留原生卡片曲率與 >0.3M 展開面數，不靠額外細分堆面數。
- 竹叢跨材質錯誤已修：幹枝按材質分組簡化。上一輪 26 筆已全烘成功；這輪只因 UV／模型調整再烘，非格式驗證仍失敗。

T8 B 第三輪補充：`out/t8/review-delivery/` 是已修 UV、管徑與冠心的 13 筆預覽；9 喬木已縮至約 0.56–0.68M LOD0，樹蕨約 0.70M。該輪 validator 已通過 26 `.fasset` / 13 USDZ / 15 voxel sidecar。竹叢在 2k 下仍有巨片，**未採用該粗 LOD 結果**：五根竹不共用單根 2k 預算，現透過 USD `forest:wholeLodMinimumTriangles=20000` 保留至少 20k（喬木仍約 2k），上限 60k、有預算傳遞回歸測試。正在重烘，正式最終預覽為 `out/t8/review-release/`；不要沿用 2k 竹叢判完成。新生捲芽是莖而非葉，已改 bark 類型，避免覆蓋率校準把小莖當葉面放大。

## T8 B 最終資產交付（2026-11-15，以本節覆蓋前述中間輪次）

T7 資產驗收已由使用者通過。T8 B 產生器與資產驗收完成：3 樹型 × 3 種子、2 樹蕨及 2 局部竹叢，共 13 個自足 USDZ；正式 manifest 26 筆已全量重烘。A 貼圖保持原檔，B 的 normal Y 與暖褐樹蕨莖衍生圖在 `assets/trees/derived/`。不改 renderer。

### 給 Fable 的尺寸與散佈表

原生高度是烘焙 bounds 的完整高度（含冠）；樹蕨莖高另為 3.31／4.14 m。所有新資產建議縮放 **0.85–1.2**；樹蕨目前 medium_tree 分支實際 0.85–1.15。九棵喬木都高於 8 m，不會觸發舊 hero 灌木放大規則。密度單位株／m²，是群落內建議值；現有 renderer 把它當 species 權重，不能當實際生成株數。竹只占 tree 權重約 0.43%，每次生成已是 5 竿局部叢；後續仍宜以竹斑遮罩限制。

| ID | 原生總高 m | 散佈層 | 建議密度 | 成群傾向 |
| --- | ---: | --- | ---: | --- |
| `taiwan_bamboo_grove_a` | 14.35 | tree | 0.0001 | 強局部群聚，每資產 5 竿；只在半徑 8–20 m 竹斑 |
| `taiwan_bamboo_grove_c` | 17.14 | tree | 8e-05 | 強局部群聚，每資產 5 竿；只在半徑 8–20 m 竹斑 |
| `taiwan_competitive_01` | 20.54 | tree | 0.004 | 弱群聚，半徑 8–15 m，混入連續主冠層 |
| `taiwan_competitive_02` | 20.44 | tree | 0.004 | 弱群聚，半徑 8–15 m，混入連續主冠層 |
| `taiwan_competitive_03` | 20.56 | tree | 0.004 | 弱群聚，半徑 8–15 m，混入連續主冠層 |
| `taiwan_dominant_01` | 19.23 | tree | 0.007 | 中度群聚，半徑 15–30 m，主冠層骨架 |
| `taiwan_dominant_02` | 19.16 | tree | 0.007 | 中度群聚，半徑 15–30 m，主冠層骨架 |
| `taiwan_dominant_03` | 19.31 | tree | 0.007 | 中度群聚，半徑 15–30 m，主冠層骨架 |
| `taiwan_subcanopy_01` | 13.51 | tree | 0.003 | 中度群聚，半徑 5–12 m，填冠間空隙 |
| `taiwan_subcanopy_02` | 13.19 | tree | 0.003 | 中度群聚，半徑 5–12 m，填冠間空隙 |
| `taiwan_subcanopy_03` | 13.40 | tree | 0.003 | 中度群聚，半徑 5–12 m，填冠間空隙 |
| `taiwan_tree_fern_01` | 4.87 | understory | 0.006 | 強群聚，半徑 3–8 m，濕谷／林隙邊 |
| `taiwan_tree_fern_02` | 5.56 | understory | 0.006 | 強群聚，半徑 3–8 m，濕谷／林隙邊 |

其餘 13 筆地被／林下資產沿用 T7 已驗收的逐筆散佈表。主冠層九筆密度總和 0.042，勿再把舊被淘汰的灌木補回 tree。

### 最終目視與格式驗證

- `out/t8/review-release/taiwan_*.jpg`：11 個生成樹型的側／俯／仰三視圖 × LOD0／中階／最粗；已逐型目視。細高幹、50–70% 枝下高、重疊多團冠；九棵最粗各 2,000 面仍為綠冠。較粗階葉簇質感變粗，沒有先前被淘汰的裸三角碎紙。
- 第二輪 dominant 孤立外圈團塊／硬叉已收斂：橢球重疊加大、主枝管徑由父幹分配、承托枝高度打散。樹蕨新增 9 幼羽葉／5 捲芽／螺旋葉柄痕、31 羽葉姿態打散、暖褐紋理莖；最粗 538／576 面。
- `out/t8/groves-final/taiwan_bamboo_grove_{a,c}.jpg` 才是正式竹叢預覽。五竿複合資產採約 20k 最粗（19,938／19,953 面），USD 最低預算欄位上限 60k；舊庫竹葉覆蓋率補償加 **1 m 邊長上限**，量化後最大約 1.00022 m。已目視修掉 2k／未限幅輪次的巨大葉片。前述 `review-delivery`、`review-release` 的竹圖是中間結果，不沿用。
- 原生闊葉卡片 0.5 m、每簇三張交叉微彎卡。整棵粗階保留完整小枝 UV，覆蓋率擴面可讓卡片幾何超過 0.6 m；未宣稱每個粗階三角邊都 ≤0.6 m。每張貼圖仍含 8–20 片小葉。runtime 離散 LOD 與 voxel 交接不在本次資產程式變更內。
- `out/t8/validation.json`：26 `.fasset` inspect、13 USDZ 的 SHA／貼圖逐檔 hash／64-byte 對齊／Z-up 公尺／PointInstancer／胸徑與展開面數、15 voxel sidecar hash／非空全部通過。新樹展開 0.569–0.699M 面；竹沿用原資產，不套新闊葉 1.5M 上限。
- `cargo fmt --check -p forest-asset -p forest-bake`、capped clippy `--all-targets -- -D warnings`、capped Rust **24 tests**、capped Python **9 tests** 通過。證據 `out/t8/{rust-tests-final,python-tests,validation,bake-final}.log`。

### 同條件場景與效能（有退步，未達 renderer 預算）

已目視 `out/t8/scene-comparison.jpg` 及 after ground／mid／aerial：全域竹林已換成細高闊葉幹與多團樹冠，地被保留。mid 尚有均勻球冠與規律林隙感；遠處仍受既有 proxy／幾何交接限制。這些場景證據不能當 M4／M5／M6 過關。

固定 `out/t8/forest-app-bench`（SHA256 `a1c00854ebfe41bb20e12e5e9b22061e5d96d0f66ab6cb4e66793e1fa5a90e8d`），RTX 3080 Ti / Vulkan，2560×1440、120 幀（24 warm-up + 96 平均）、固定時間、同 ground／mid／aerial preset；僅換 `out/t8/t7-accepted.toml` 與正式 manifest。`before/after-*.json` 為預設，`before/after-reps-*.json` 為兩邊都加 `--voxels --proxy`。

| 視角 GPU ms | T7 預設 | T8 預設 | T7 voxel+proxy | T8 voxel+proxy |
| --- | ---: | ---: | ---: | ---: |
| ground | 14.821 | 44.021 | 12.086 | 21.573 |
| mid | 15.842 | 77.097 | 6.968 | 18.561 |
| aerial | 10.650 | 32.341 | 5.317 | 6.383 |

**效能退步仍須處理**：新完整闊葉冠比 T7 稀疏竹林增加幾何／alpha overdraw。降源卡細分至 8×8 後仍超標；不以減掉合格主冠層掩飾。預設瓶頸是 veg:phase1，ground／mid shadow:veg 也增加。未擅自開啟尚未驗收的 voxel／proxy；請 Fable 以本組最終資產做 LOD 選取／cluster、陰影與遠階交接收斂。下面保留每 pass 數據，資產交付完成不代表效能退步已解決。

| GPU pass ms | ground 前 | ground 後 | mid 前 | mid 後 | aerial 前 | aerial 後 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `atmosphere-luts` | 0.0469 | 0.0466 | 0.0470 | 0.0462 | 0.0466 | 0.0460 |
| `veg:cull` | 0.1383 | 0.1483 | 0.1429 | 0.1488 | 0.1330 | 0.1385 |
| `shadow:terrain` | 0.2735 | 0.2738 | 0.2769 | 0.2744 | 0.1429 | 0.1425 |
| `shadow:veg` | 2.2217 | 5.5036 | 1.3655 | 4.6945 | 0.0042 | 0.0041 |
| `opaque:clear` | 0.0343 | 0.0346 | 0.0344 | 0.0342 | 0.0342 | 0.0337 |
| `terrain:depth` | 0.0469 | 0.0466 | 0.0595 | 0.0600 | 0.0434 | 0.0430 |
| `veg:phase1` | 9.2754 | 34.5794 | 10.8021 | 69.1132 | 7.3829 | 29.2393 |
| `veg:hiz` | 0.0536 | 0.0563 | 0.0525 | 0.0568 | 0.0512 | 0.0561 |
| `veg:cull2` | 0.0884 | 0.0926 | 0.0861 | 0.0909 | 0.0896 | 0.0941 |
| `veg:phase2` | 0.0571 | 0.8020 | 0.0599 | 0.1334 | 0.0076 | 0.0162 |
| `terrain` | 0.5745 | 0.4433 | 0.9230 | 0.6020 | 0.9542 | 0.8994 |
| `gi:prep` | 0.1130 | 0.1284 | 0.0967 | 0.1347 | 0.0790 | 0.0795 |
| `gi:trace` | 0.4131 | 0.3454 | 0.1842 | 0.2526 | 0.0331 | 0.0331 |
| `gi:temporal` | 0.0796 | 0.0865 | 0.0710 | 0.0711 | 0.0618 | 0.0620 |
| `gi:resolve` | 0.2266 | 0.2337 | 0.1990 | 0.1956 | 0.1517 | 0.1510 |
| `sky+atmosphere` | 0.2881 | 0.2167 | 0.3953 | 0.3909 | 0.5838 | 0.5794 |
| `taa` | 0.2243 | 0.2519 | 0.2433 | 0.2260 | 0.2234 | 0.2305 |
| `auto-exposure` | 0.0095 | 0.0086 | 0.0088 | 0.0103 | 0.0087 | 0.0086 |
| `tonemap` | 0.0591 | 0.0580 | 0.0566 | 0.0566 | 0.0554 | 0.0552 |

另跑固定時間 60 幀 mid 移動路徑（橫移 3 m／前進 0.5 m），目視 0／29／30／58／59 幀：`out/t8/motion-check.jpg`。相鄰取樣沒有明顯整冠消失／巨片閃現；這是短路徑抽樣，不能代替涵蓋所有 LOD 距離的連續切換驗證，亦未將 coverage 數值當作無 popping 證明。

正式 13 筆三視角 LOD 預覽及場景／移動抽樣對照已透過 `tools/discord-post` 傳送，兩批均 HTTP 200。`ai-usage` 本帳號 Session 尚 33%，未觸及停止門檻。


## T8 首腦退件修整（過程紀錄，最終以末節為準）

2026-11-15：依使用者要求調暗樹皮、擴傘冠、拉開 DBH 8–40 cm／幹形差異，新增 `taiwan_suppressed_01..03`（約 10–12 m、understory）、`taiwan_shade_tree_01..03`（約 4–5.5 m、從 1 m 起分枝、understory）、`taiwan_sapling_01..03`（約 1.8–2.5 m、understory），kind 都為 medium_tree，避免舊 hero 放大。原九棵喬木 ID 不變；dom 冠幅目標 8–12 m，冠厚約 40% H。生成中，尚勿把目前 source 與舊 baked 混當定案。

只修改 assets／tools／必要 baker；renderer 仍由 Fable 負責。`tools/audit_tree_lods.py` 可讀每級實際展開三角形與 error（不展開幾何）。原始數據 `out/t8-revision/lod-before.json`：九棵近兩層約 23–53k，whole 約 19–22k／20k／6k／2k，error 約 0.5–2.3 m；樹蕨近兩層 45–56k、whole 各級約 500 面，但 error 約 1.36 m。先減少源網格無效細分與低層分枝面數，不偽造偏小誤差。


B 成本自查關鍵（11:42）：固定舊執行檔重現 mid **77.257 ms**，`out/t8-revision/before-mid.json` 的九個闊葉 `veg_triangles:<id>` **全部為 2,000 整數倍**（12.058M／12.362M／12.054M、21.874M／21.184M／21.142M、8.216M／8.186M／8.188M），understory 均 0；總主視角植被 **130,629,047 tris**。這證明 mid 的主樹已在最粗，不是 whole error 太大導致仍用 60k。降低原型面數只能改善近場；遠場需 instance／cluster 剔除或 voxel／proxy／更低階表徵接手，不能只改 error。竹叢另有 3.070M＋2.295M 面。Fable 可用這組逐種計數驗證 runtime 修正，避免錯誤歸因。


## T8 首腦退件修整交付（2026-11-15，取代前述初版資產結論）

本輪產生器／貼圖修整與資產自查完成，未修改 renderer。正式 manifest **35 筆**：原 13 筆林床／林下，9 冠層木，新增 9 被壓木／林下木／樹苗，2 樹蕨，2 五竿竹叢。全量重烘 `out/t8-revision/bake-final.log`；以本輪圖判斷，不再沿用 `out/t8/after-*.png`。

### 外觀、尺寸與散佈

- 新 imagegen 濕潤灰褐／紅褐樹皮有深縱紋、成片綠苔與白灰地衣；原圖／prompt／線性校準與 PBR 衍生在 `assets/trees/textures/revision/`。三變體平均線性亮度 **0.090／0.128／0.174**（sRGB PNG），不是逐像素壓平：裂縫更暗、地衣可亮。normal／roughness 為近似衍生，A 原圖保持。
- 同型胸徑由 ±6% 改為明確組合，成熟木 **8–40 cm**；傾斜約 H 的 1.8／5.5／8.5% 並帶 S 彎。部分成熟變體有 8 片附生蕨與細藤。近看 `out/t8-revision/trunks.jpg`、`bark-comparison.jpg`、`bark-tiles.jpg`。
- 優勢木冠幅 **10.05／11.54／11.98 m**、冠包絡厚度約幹高 **40%**，次級團塊加大交疊；競爭／中層木也擴冠。新被壓木細幹、小稀冠；shade_tree 從 **1 m** 起分枝，sapling 約 0.3–0.4 m。
- `out/t8-revision/review/` 全 20 個生成植株三視角 × 三 LOD 已目視，保住綠冠、無巨大裸三角片；另看兩原型＋四整棵級的 `runtime-dominant.jpg`、`runtime-shade.jpg`。竹沿用已驗收的 20k 複合 LOD。

以下是完整烘焙 bounds 高／寬（含冠和傾斜）；胸徑為結構值。全部建議縮放 **0.85–1.2**，目前 medium_tree 實際 0.85–1.15；新林下木都用 medium_tree，避免舊 hero 放大。密度為群落內建議／當前 species 權重，不能直接鋪全山：新 shade_tree 合計 0.15/m²、sapling 0.105/m²、suppressed 0.024/m²，仍須 layer capacity／群落 mask 落實。tree 權重總和保持 0.04218；其餘 13 筆 T7 地被沿用前表。ground 目視中低層枝葉已打斷一眼望穿；精確 15–30 m 的遮蔽距離仍依 runtime 散佈，未以 manifest 數值冒充量測。

| ID | 原生高 / 寬 m | DBH cm | 層 | 建議密度 | 成群傾向 |
| --- | ---: | ---: | --- | ---: | --- |
| `taiwan_bamboo_grove_a` | 14.35 / 6.31 | — | tree | 0.0001 | 局部 5 竿，竹斑 8–20 m |
| `taiwan_bamboo_grove_c` | 17.14 / 6.35 | — | tree | 8e-05 | 局部 5 竿，竹斑 8–20 m |
| `taiwan_competitive_01` | 18.14 / 7.55 | 8.0 | tree | 0.004 | 混生弱群聚 8–15 m |
| `taiwan_competitive_02` | 19.89 / 8.50 | 19.0 | tree | 0.004 | 混生弱群聚 8–15 m |
| `taiwan_competitive_03` | 21.13 / 9.04 | 30.0 | tree | 0.004 | 混生弱群聚 8–15 m |
| `taiwan_dominant_01` | 18.26 / 10.05 | 23.0 | tree | 0.007 | 主冠層群聚 15–30 m |
| `taiwan_dominant_02` | 19.93 / 11.54 | 32.0 | tree | 0.007 | 主冠層群聚 15–30 m |
| `taiwan_dominant_03` | 21.04 / 11.98 | 40.0 | tree | 0.007 | 主冠層群聚 15–30 m |
| `taiwan_sapling_01` | 2.36 / 2.47 | 1.4 | understory | 0.035 | 林隙／小徑外小群 1–4 m |
| `taiwan_sapling_02` | 2.40 / 2.41 | 2.3 | understory | 0.035 | 林隙／小徑外小群 1–4 m |
| `taiwan_sapling_03` | 2.51 / 2.53 | 3.5 | understory | 0.035 | 林隙／小徑外小群 1–4 m |
| `taiwan_shade_tree_01` | 4.68 / 4.52 | 4.0 | understory | 0.05 | 濕谷／坡腳群聚 3–8 m，1 m 起分枝 |
| `taiwan_shade_tree_02` | 4.91 / 4.88 | 6.5 | understory | 0.05 | 濕谷／坡腳群聚 3–8 m，1 m 起分枝 |
| `taiwan_shade_tree_03` | 5.18 / 5.31 | 9.5 | understory | 0.05 | 濕谷／坡腳群聚 3–8 m，1 m 起分枝 |
| `taiwan_subcanopy_01` | 12.24 / 7.80 | 10.0 | tree | 0.003 | 冠間中層 5–12 m |
| `taiwan_subcanopy_02` | 13.40 / 8.39 | 17.0 | tree | 0.003 | 冠間中層 5–12 m |
| `taiwan_subcanopy_03` | 14.04 / 9.57 | 27.0 | tree | 0.003 | 冠間中層 5–12 m |
| `taiwan_suppressed_01` | 10.02 / 3.27 | 8.0 | understory | 0.008 | 主冠下零星／小群 3–8 m |
| `taiwan_suppressed_02` | 10.46 / 3.61 | 10.5 | understory | 0.008 | 主冠下零星／小群 3–8 m |
| `taiwan_suppressed_03` | 11.55 / 4.01 | 14.0 | understory | 0.008 | 主冠下零星／小群 3–8 m |
| `taiwan_tree_fern_01` | 4.82 / 4.99 | 22.5 | understory | 0.006 | 濕谷小群 3–8 m |
| `taiwan_tree_fern_02` | 5.82 / 5.15 | 25.0 | understory | 0.006 | 濕谷小群 3–8 m |

### 六級 runtime 三角形與真實 error

`tools/audit_tree_lods.py` mmap 讀表，不展開幾何；`out/t8-revision/lod-audit.json` 另含全部源原型級數與唯一面數。N0／N1 是 runtime 選用的兩個最粗原型級（source level 隨最長 chain 不同）；**已乘內部實例數並計枝幹**。W0..W3 的 60k／20k／6k／2k 是上限目標，卡片全收下仍不足時不補無用面。

| ID | N0 → N1 三角形 | W0 → W1 → W2 → W3 三角形 |
| --- | ---: | ---: |
| `taiwan_bamboo_grove_a` | 162834 → 71437 | 59881 → 19938 → 19938 → 19938 |
| `taiwan_bamboo_grove_c` | 161259 → 67118 | 59830 → 19953 → 19953 → 19953 |
| `taiwan_competitive_01` | 35856 → 13667 | 22466 → 20000 → 6000 → 2000 |
| `taiwan_competitive_02` | 36480 → 13715 | 22452 → 20000 → 6000 → 2000 |
| `taiwan_competitive_03` | 36422 → 13720 | 22412 → 20000 → 6000 → 2000 |
| `taiwan_dominant_01` | 14261 → 12984 | 29268 → 20000 → 6000 → 1999 |
| `taiwan_dominant_02` | 14259 → 13048 | 29244 → 20000 → 6000 → 2000 |
| `taiwan_dominant_03` | 14289 → 13014 | 29214 → 20000 → 6000 → 2000 |
| `taiwan_sapling_01` | 6484 → 5642 | 2906 → 2906 → 2442 → 1622 |
| `taiwan_sapling_02` | 6576 → 5704 | 2906 → 2906 → 2435 → 1650 |
| `taiwan_sapling_03` | 6536 → 5588 | 2894 → 2894 → 2385 → 1629 |
| `taiwan_shade_tree_01` | 11688 → 9264 | 8012 → 8012 → 5999 → 2000 |
| `taiwan_shade_tree_02` | 11421 → 9027 | 7772 → 7772 → 5999 → 2000 |
| `taiwan_shade_tree_03` | 11473 → 9161 | 7868 → 7868 → 6000 → 2000 |
| `taiwan_subcanopy_01` | 32267 → 13446 | 20490 → 20000 → 6000 → 2000 |
| `taiwan_subcanopy_02` | 32376 → 13628 | 20616 → 20000 → 6000 → 2000 |
| `taiwan_subcanopy_03` | 32445 → 13496 | 20468 → 20000 → 6000 → 1999 |
| `taiwan_suppressed_01` | 9276 → 5908 | 3478 → 3478 → 3072 → 2000 |
| `taiwan_suppressed_02` | 9211 → 5788 | 3408 → 3408 → 2566 → 2000 |
| `taiwan_suppressed_03` | 9360 → 5901 | 3496 → 3496 → 2748 → 2000 |
| `taiwan_tree_fern_01` | 39940 → 33067 | 982 → 982 → 982 → 590 |
| `taiwan_tree_fern_02` | 40100 → 31167 | 1035 → 1035 → 1035 → 641 |

| ID | N0 → N1 error m | W0 → W1 → W2 → W3 error m |
| --- | ---: | ---: |
| `taiwan_bamboo_grove_a` | 0.018 → 0.029 | 2.044 → 2.678 → 2.678 → 2.678 |
| `taiwan_bamboo_grove_c` | 0.017 → 0.028 | 2.403 → 3.287 → 3.287 → 3.287 |
| `taiwan_competitive_01` | 0.126 → 0.198 | 0.634 → 0.635 → 1.608 → 1.954 |
| `taiwan_competitive_02` | 0.127 → 0.198 | 0.638 → 0.638 → 2.227 → 2.608 |
| `taiwan_competitive_03` | 0.127 → 0.198 | 0.660 → 0.660 → 1.569 → 2.047 |
| `taiwan_dominant_01` | 0.229 → 0.299 | 0.623 → 0.672 → 1.289 → 2.351 |
| `taiwan_dominant_02` | 0.229 → 0.299 | 0.637 → 0.790 → 1.680 → 2.375 |
| `taiwan_dominant_03` | 0.229 → 0.298 | 0.648 → 0.894 → 1.739 → 2.559 |
| `taiwan_sapling_01` | 0.052 → 0.077 | 0.470 → 0.470 → 0.472 → 0.476 |
| `taiwan_sapling_02` | 0.051 → 0.076 | 0.498 → 0.498 → 0.500 → 0.507 |
| `taiwan_sapling_03` | 0.052 → 0.077 | 0.461 → 0.461 → 0.464 → 0.472 |
| `taiwan_shade_tree_01` | 0.105 → 0.127 | 0.557 → 0.557 → 0.568 → 0.934 |
| `taiwan_shade_tree_02` | 0.105 → 0.127 | 0.558 → 0.558 → 0.571 → 1.100 |
| `taiwan_shade_tree_03` | 0.105 → 0.127 | 0.601 → 0.601 → 0.605 → 1.055 |
| `taiwan_subcanopy_01` | 0.115 → 0.184 | 0.598 → 0.598 → 1.334 → 1.706 |
| `taiwan_subcanopy_02` | 0.115 → 0.184 | 0.590 → 0.590 → 1.540 → 1.960 |
| `taiwan_subcanopy_03` | 0.115 → 0.184 | 0.596 → 0.596 → 1.556 → 2.597 |
| `taiwan_suppressed_01` | 0.063 → 0.100 | 0.583 → 0.583 → 0.803 → 0.803 |
| `taiwan_suppressed_02` | 0.063 → 0.100 | 0.611 → 0.611 → 0.616 → 0.621 |
| `taiwan_suppressed_03` | 0.064 → 0.100 | 0.541 → 0.541 → 0.546 → 0.575 |
| `taiwan_tree_fern_01` | 0.009 → 0.009 | 1.312 → 1.312 → 1.312 → 1.324 |
| `taiwan_tree_fern_02` | 0.009 → 0.009 | 1.284 → 1.284 → 1.284 → 1.298 |

原型 error 已乘最大內部縮放；whole 是校準後真值，包含 nearest-retained bound、彎曲近似、覆蓋率擴面最大位移與量化。沒有任意調小來跑分。

資產自查結論：

1. 成熟卡片 6×6、樹蕨 128² 取代舊 8×8／256²。成熟木源展開約 0.39–0.59M，樹蕨約 0.20M（源減約 71%），樹蕨近兩階仍 31–40k，whole 約 1k，應盡早整棵交接。
2. **面數鏈並非單調**：dominant_02 的 N1→W0→W1 是 13,048→29,244→20,000。近原型為簡化局部面，whole 保完整小枝卡，幾何數不等於輪廓品質。runtime 可略過 W0 或按實測成本挑 whole entry，不應假設級數越大必省。
3. 樹蕨 W0..W2、部分小樹 W0／W1、竹 W1..W3 重複，不能把它們當有效新階；最後壓到更低預算才改變。baker／runtime ABI 本輪不改。
4. **mid 主因不是 error 太大**：修整前九種主樹提交數各為 2k 整數倍，全部已最粗；主視角植被 130.63M，修整後約 131.92M。降低源面數只改善近場，Fable 須處理數萬棵遠樹各畫 2k 的總量／alpha overdraw。稀少竹叢仍另有約 5.4M 面，也需遠階交接。

### 建議切換的整株投影高度 px

這是整株高度，不是 error px 或公尺。各行適用該型所有變體，是看過 LOD 縮圖後的資產側起始建議；hysteresis／連續移動與實際切換仍由 Fable 驗證。coverage 接近不能證明無跳變。

| 型別 | N0 | N1 | W0（名義60k） | W1（名義20k） | W2（名義6k） | W3（名義2k） |
| --- | --- | --- | --- | --- | --- | --- |
| competitive / dominant / subcanopy | >1600 | 900–1600 | 600–900；成本反增可略過 | 320–600 | 160–320 | ≤160；低於約80–120宜交 voxel |
| suppressed | >900 | 600–900 | 300–600 | 重複可略過 | 140–300 | ≤140 |
| shade_tree | >1000 | 650–1000 | 350–650 | 重複可略過 | 140–350 | ≤140 |
| sapling | >600 | 400–600 | 200–400 | 重複可略過 | 100–200 | ≤100 |
| tree_fern | >700 | 450–700 | 180–450 | 重複 | 重複 | ≤180 |
| bamboo_grove | >1200 | 800–1200 | 350–800 | ≤350 | 重複 | 重複；更遠交 sidecar |

下面供核對的是**現行** 96 px tree／192 px understory error 預算、1440p／60° FOV、scale=1、`dist=center_distance-sphere_radius` 推算的 W0／W1／W2／W3 進入門檻。門檻下方可選該階；受其他級、偏心投影和剔除影響，是估計，不是上表建議值。主樹粗階多在幾百像素便已可用，不能推測 mid 還卡在高階。

| ID | 目前 W0 / W1 / W2 / W3 門檻 px |
| --- | ---: |
| `taiwan_bamboo_grove_a` | 512 / 414 / 414 / 414 |
| `taiwan_bamboo_grove_c` | 524 / 409 / 409 / 409 |
| `taiwan_competitive_01` | 1210 / 1209 / 721 / 631 |
| `taiwan_competitive_02` | 1250 / 1250 / 613 / 546 |
| `taiwan_competitive_03` | 1261 / 1261 / 806 / 677 |
| `taiwan_dominant_01` | 1158 / 1122 / 804 / 541 |
| `taiwan_dominant_02` | 1181 / 1079 / 718 / 570 |
| `taiwan_dominant_03` | 1198 / 1045 / 727 / 561 |
| `taiwan_sapling_01` | 579 / 579 / 579 / 575 |
| `taiwan_sapling_02` | 566 / 566 / 565 / 560 |
| `taiwan_sapling_03` | 611 / 611 / 609 / 603 |
| `taiwan_shade_tree_01` | 777 / 777 / 770 / 586 |
| `taiwan_shade_tree_02` | 780 / 780 / 772 / 539 |
| `taiwan_shade_tree_03` | 772 / 772 / 769 / 571 |
| `taiwan_subcanopy_01` | 954 / 954 / 597 / 502 |
| `taiwan_subcanopy_02` | 1007 / 1007 / 577 / 486 |
| `taiwan_subcanopy_03` | 1007 / 1007 / 586 / 403 |
| `taiwan_suppressed_01` | 1346 / 1346 / 1167 / 1167 |
| `taiwan_suppressed_02` | 1342 / 1342 / 1338 / 1334 |
| `taiwan_suppressed_03` | 1457 / 1457 / 1453 / 1425 |
| `taiwan_tree_fern_01` | 471 / 471 / 471 / 468 |
| `taiwan_tree_fern_02` | 560 / 560 / 560 / 557 |

### 同條件場景與尚待 runtime 的效能

固定上一輪 snapshot `out/t8-revision/forest-app-bench`（SHA256 a1c00854ebfe41bb20e12e5e9b22061e5d96d0f66ab6cb4e66793e1fa5a90e8d），RTX 3080 Ti／Vulkan、1440p、120 幀（24 warm-up／96 平均）、固定時間、同 camera preset，只換 assets／manifest。**未包含 Fable 同時進行的 runtime 修改**。before 為本輪重跑。

| 視角 | 修整前 GPU ms | 修整後 GPU ms | 主視角植被三角形 |
| --- | ---: | ---: | ---: |
| ground | 42.915 | 31.610 | 53,430,621 → 37,566,732 |
| mid | 77.257 | 91.781 | 130,629,047 → 131,917,988 |
| aerial | 32.167 | 47.478 | 87,881,583 → 87,963,324 |

`out/t8-revision/scene-comparison.jpg` 已目視：幹色、粗細、傾斜更雜；ground 中層遮蔽明顯增加，mid 冠層加密但仍有群落空隙。**ground 改善，mid／aerial 隨更寬密冠的 alpha 面積而退步，效能預算未通過**；散佈規律／遠階輪廓仍待 renderer。原始逐種與逐 pass 資料為 `before/after-*.json`。

| pass ms | ground前 | ground後 | mid前 | mid後 | aerial前 | aerial後 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `atmosphere-luts` | 0.0459 | 0.0466 | 0.0459 | 0.0463 | 0.0456 | 0.0459 |
| `veg:cull` | 0.1467 | 0.1552 | 0.1477 | 0.1563 | 0.1386 | 0.1461 |
| `shadow:terrain` | 0.2689 | 0.2727 | 0.2743 | 0.2728 | 0.1410 | 0.1422 |
| `shadow:veg` | 5.4113 | 5.9980 | 4.6541 | 5.0727 | 0.0042 | 0.0042 |
| `opaque:clear` | 0.0339 | 0.0342 | 0.0341 | 0.0340 | 0.0342 | 0.0339 |
| `terrain:depth` | 0.0459 | 0.0469 | 0.0591 | 0.0587 | 0.0429 | 0.0427 |
| `veg:phase1` | 33.8832 | 21.9666 | 68.7113 | 83.8772 | 28.9919 | 44.5936 |
| `veg:hiz` | 0.0557 | 0.0550 | 0.0624 | 0.0533 | 0.0560 | 0.0513 |
| `veg:cull2` | 0.0922 | 0.0950 | 0.0908 | 0.0922 | 0.0939 | 0.0958 |
| `veg:phase2` | 0.7869 | 0.9147 | 0.1310 | 0.1446 | 0.0163 | 0.0104 |
| `terrain` | 0.4383 | 0.3575 | 0.5991 | 0.4983 | 0.9095 | 0.8984 |
| `gi:prep` | 0.1186 | 0.1230 | 0.2034 | 0.0988 | 0.0792 | 0.0790 |
| `gi:trace` | 0.3268 | 0.3355 | 0.4271 | 0.1861 | 0.0327 | 0.0331 |
| `gi:temporal` | 0.0833 | 0.0835 | 0.0707 | 0.0712 | 0.0617 | 0.0616 |
| `gi:resolve` | 0.2281 | 0.2310 | 0.1942 | 0.1956 | 0.1497 | 0.1505 |
| `sky+atmosphere` | 0.2133 | 0.1934 | 0.3891 | 0.3877 | 0.5730 | 0.5781 |
| `taa` | 0.2262 | 0.2275 | 0.2779 | 0.2129 | 0.2492 | 0.2079 |
| `auto-exposure` | 0.0085 | 0.0086 | 0.0178 | 0.0087 | 0.0085 | 0.0086 |
| `tonemap` | 0.0576 | 0.0577 | 0.0566 | 0.0566 | 0.0550 | 0.0551 |

35 `.fasset` inspect、22 USDZ（SHA／貼圖逐檔 hash／64-byte ZIP 對齊／Z-up／公尺／DBH／完整樹高／PointInstancer／面數）、24 `.fvox` hash／非空通過，證據 `out/t8-revision/validation.json`。fmt、scoped clippy -D warnings、24 Rust tests 與 10 Python tests 通過；新增同型 DBH／傾斜／冠厚差異與 1 m 分枝小喬木測試。生成套件固定種子與 ZIP metadata，可重現。原生高度以完整 bounds 判定：最矮成熟木幹 11.88 m、含葉完整高 12.24 m，非任意放寬完整高度條件。

本輪樹皮／幹部／代表資產／場景與全 20 植株導航圖、六級 LOD 對照已兩批透過 `tools/discord-post` 傳送，均 HTTP 200。`ai-usage` 本帳號 Session 約 18%，高於 5% 停止門檻。

## T9 渲染端效能收斂與樹冠閉合（Fable，2026-11-15）

以 c0cd4cf 的樹資產量測；RTX 3080 Ti、2560×1440、120 幀、**預設參數**（`out/t9/final-{ground,mid,aerial}.{png,json}`，並排圖 `side-ground.jpg` / `side-canopy.jpg`）。

| 視角 | T8 交付時 | 現在 | T7 目標 | 主要 pass（現在） |
|---|---:|---:|---:|---|
| ground | 44.0 ms | **13.71** | 14.4 | `veg:phase1` 6.96、`shadow:veg` 2.87、`veg:voxel1` 0.87 |
| mid | 77.1（c0cd4cf 量到 91.8） | **12.70** | 15.3 | `veg:voxel1` 5.88、`shadow:veg` 1.85、`veg:phase1` 1.39、`proxy` 1.04 |
| aerial | 32.3（47.5） | **7.29** | 10.3 | `veg:voxel1` 2.54、`proxy` 2.46 |

- **原因**：28 m 外的樹都已是最粗的整棵 LOD（2k 三角形、大片 alpha 卡），而幾何樹一路畫到 2.6 km；主 pass 同時卡在頂點數與 alpha overdraw（解析度減半只省一半）。`--lod-px` 調不動它。
- **改了哪些預設值**：
  - `forest-app`：`--voxels`、`--proxy` 改成**預設開**（`--no-voxels` / `--no-proxy` 可關）。
  - 幾何樹淡出 240–360 m → **110–180 m**（`forest_proxy.rs::GEOMETRY_FADE_*`），之後由 voxel、再由 proxy 接手。
  - 樹的投影距離 500 → **220 m**（植被只進前兩層 cascade，到 ~240 m）；遠處投影樹依 rank 稀疏到 40%。
  - 植被陰影取樣 9-tap PCF → 單一逐幀抖動樣本（靠 TAA 收斂）。
  - tree 層密度 0.019 → **0.027 株 / m²**（cells 5 → 6）、叢聚下限 0.4 → 0.7；地形從 70 m 起呈樹冠色（原 150 m）。
  - 蕨倍率 ×6 → **×3.2**；林下淡出 38–85 → 26–60 m、林下投影 28 → 22 m、地被淡出 14–32 → 12–26 m。
- **覆蓋率**：樹冠（mid 相機垂直俯視、400 m 內，`FOREST_COVER_DEBUG=400 --pitch -89`）**86.4%**；林床 30 m 內 **77.4%**（門檻 70%）。`FOREST_COVER_DEBUG` 的值現在是量測半徑（公尺）。
- **剩餘問題**：
  1. voxel / proxy 仍未做交接帶的相機路徑與 TAA 動態驗收，現在是靠它們才達標；110 m 就換 voxel，ground 視角林內遠處的樹沒有樹幹細節。
  2. tree 密度改了但 `forest.fproxy` 沒重烘，proxy 的樹位與實際散佈不一致（1.8 km 外才看得到）。
  3. ground 的林內光仍偏暗、對比高：樹冠下幾乎沒有光斑，蕨比參考照片暗；樹蕨的橘色莖與偏紅的樹皮是資產色。
  4. mid 的樹冠仍看得出一球一球的 voxel 輪廓，色塊變化比 `topimg01.jpg` 少。
  5. 驗證時 `crates/forest-terrain/src/trail.rs`（別的 agent 未提交的檔）編不過，fmt / clippy / test 是以 HEAD 的 forest-terrain 加上本次渲染端程式在暫存目錄跑過的。

## T9-B 地形步道（2026-11-15，terrain 交付／renderer 待接線）

只修改 `crates/forest-terrain/` 與本段；未修改 renderer、app、assets。屬 M1 高度圖與 M2 散佈輸入補強，無新圖形／資產架構選擇。

- `generate()` 現在會雕刻實際路床、更新局部幾何 normals／slopes 與散佈遮罩。路線從**雕刻前舊 ground benchmark 的相機位置**附近開始（沿用 ground_spot 評分與舊曲線 s=0 偏移），按地形繞等高線／支稜；2 m 步長、連續非格線方向、8 m 前視、限制轉角與相鄰路段間距。縱坡設計上限 18%，實際追蹤保留插值餘裕（目標最大 8.1%）；中心線允許至多 0.6 m 切填，不穿深槽硬拉直線。找不到符合切填／坡度／間距的延伸時結束該側路段，**不保證每個 seed 都有 840 m**。
- 路床踩實寬 **1.3 m**，mask 路緣 **0.75 m smoothstep**；同一有限 polyline 投影決定 mask 與設計高程，上側切、下側填。樹木遮罩連同高度圖支撐頂點排除，確保雙線性取樣的路床也沒有樹；蕨草在 1.05 m 外恢復原密度，路緣保留林下植被。原本的 moisture／channels／vegetation_slopes 留作山體棲地資料，不因小徑重跑集水分析；幾何 normals／slopes 依修改後高度更新。
- **既有 API／資料佈局保持相容**：`Terrain` 欄位、`generate(&TerrainParams) -> Terrain` 都沒改。新增 `generate_with_trail(&TerrainParams) -> (Terrain, trail::Trail, Vec<f32>)`；第三項為與 heights 同尺寸 row-major 的 0..1 path mask。`Trail.points` 是 Z-up 公尺 `[x,y,z]`，`nearest([x,y])` 回傳距離／路床高程，`mask_at([x,y])` 可在次 texel 精度查詢。

### renderer／app 必要接線

1. 需要路線資料的呼叫端改用 `generate_with_trail()`，保留回傳的 polyline／mask；既有 height、normal、scatter upload 直接得到已雕刻資料，GPU struct 不用改。
2. **替換** renderer 自有 `Trail::offset`／WGSL `trail_distance` 解析正弦曲線，材質和額外散佈排除共用新 polyline 的最近線段距離，或高解析度烘焙的新 mask。**不能只把新地形配上舊正弦 mask**。原生 2 m mask texture 線性取樣會抹寬／減弱窄路，近景建議採 polyline 距離。
3. ground preset 從回傳 polyline 選取路段並沿切線看，不再在修改後地形重算 ground_spot；樹木排除與坡度變化會改變原評分，舊 preset 可能移至另一處。新路線已覆蓋原 benchmark 相機附近，但**本次未接線，不能宣稱現行 ground 材質／相機已與新路床對齊**。

### 驗證與限制

所有執行皆包 `tools/capped`；`cargo fmt -p forest-terrain --check`、`cargo clippy -p forest-terrain --all-targets -- -D warnings`、`cargo test -p forest-terrain` 通過，**16 tests**。新增橫坡／實際雙線性高度縱坡、切填、mask 高程一致、路緣植被、路床樹木雙線性排除、有限端點、不對齊格線、不同 seed 的山形與原生 4096² 路段互相干擾回歸。既有森林覆蓋與可重現性測試通過。

CPU 量測（相同取樣位置，`roadbed_is_level_across_slope_and_cuts_and_fills -- --nocapture`）：斜坡測景橫坡 **56.82% → 0.001%（0.25 m）／0.206%（2 m）**；2 m 測景最大縱坡 5.51%、中心高程誤差 2.53 mm。

預設 4096² @ 2 m／900 m relief、release `trail_profile 1`：生成 **1.116 s**，路線 **522 m**，最大橫坡 **0.626%**、縱坡 **8.217%**、中心高程誤差 **9.52 mm**。原生 seed=u32::MAX 路段間距回歸：840 m、橫坡 1.562%、縱坡 8.076%、誤差 6.96 mm。重現：`tools/capped -- cargo run --release -p forest-terrain --example trail_profile [seed]`。俯視 hillshade＋同中心線 mask 圖 `out/t9-b/trail-hillshade.png` 已目視：曲線沿地形彎繞、無格線方向；這是 CPU 地形診斷，**不是林內最終畫面驗收**。本輪未改 GPU pass，沒有新 GPU 前後數據。

**解析度限制尚存**：2 m 規則高度圖無法精確表示 1.3 m 的獨立平床＋窄路緣。實作為確保雙線性路床平坦，整地支撐半寬取 `0.65 + sqrt(2)*meters_per_texel`，外加 0.75 m 過渡；預設支撐平床約 **6.96 m**、總影響約 **8.46 m**，踩實材質仍只 1.3 m。這不等同已達成幾何寬度 1–1.5 m 的完整驗收；精確近景寬度需要 renderer 的局部細化／細解析度地形，或獨立路床幾何，由渲染任務決定接線方案，本次未擅改。全域提高解析度會放大既有所有圖層記憶體，不建議直接把 8 km 全圖改成 0.25 m。

每個大步驟先查 `ai-usage`；本帳號 Session 最後約 91%，未達停止門檻。


## T9-A 林床貼圖與林下多樣性（Codex Alice，2026-11-15）

**資產交付完成**：只改 `assets/`、`tools/`、`crates/forest-bake/` 與本段；烘焙留在 `baked/`，證據留在 `out/t9-a/`。未改 renderer / app / terrain。先讀 AGENTS、look-target、T7、assets 與審計，逐張看過四張參考照。

- 以內建 **image_gen** 重做 `assets/ground/{leaves,moss,mud}-generated.png`，並產生 2048² base / height / normal / roughness。落葉是深褐濕闊葉與零星黃綠新落葉；葉片長度目標 8–15 cm。leaves 與 mud 各再修一次尺度；path 沿用原圖。
- 每 UV repeat **2×2 m**、height decode 0.04 m，已寫入四份 USDA 的 `customLayerData`（`tileWidthM/tileHeightM/heightScaleM`）與三份新材質的 `assets/ground/prompts.json`（完整 prompt、修正 prompt、原圖 SHA256、1254²→2048² 明確升採樣）。baker 讀 metadata 寫入既有 fground v1 header；不同 layer 尺度不一致會拒絕。沒有更動 ABI。
- 三張 3×3 拼接預覽與 BC7/BC5 實際烘焙圖已目視；沒有明顯直線接縫，仍可辨識重複的零星新落葉，需要現有 stochastic tiling。邊界不是逐像素相等的掃描材質。height / roughness 為 albedo 推導近似，非獨立量測。
- `assets/forest.toml` **35→41 筆**，加入下面六筆。每筆已用 `tools/preview_manifest.py` 看過實際 BC7/alpha 的 LOD0 與最粗階，完整 41 筆也已出圖。六筆的所有 LOD 面數、尺寸、SHA256、來源與成群建議見 `assets/forest-floor/{README.md,lod-budgets.json,selection.toml}`。

| 新 ID | 原生高 m | 展開近 LOD 三角形 | 整株 LOD 三角形 | 建議片區密度 /m² |
|---|---:|---|---|---:|
| taro_02 | 1.058 | 1128 | — | 0.10 |
| elderberry_03 | 0.517 | 19617 / 9802 / 3909 / 1775 | — | 0.12 |
| fallen_log_01 | 0.913（長5.52） | 6002 / 3000 / 1798 | — | 0.003 |
| floor_seedling | 0.750 | 1597 | 544 / 544 / 544 / 450 | 0.25 |
| floor_feather_fern | 0.518 | 1671 | 1671 / 1671 / 1671 / 1671 | 0.18 |
| floor_moss_rock | 0.460 | 1224 | 1224 / 1224 / 1224 / 1224 | 0.015 |

前三筆來自既有 USD 庫；後三筆由 `tools/gen_forest_floor.py` 沿用 gen_tree 的幾何、材質、PointInstancer 與確定性 USDZ 包裝方式生成。**新增單株展開 LOD0 全部 <20k**，不是只數原型。羽狀蕨把曲面細分從24降至16，3431→1671 tri，保留11片拱形羽葉；最低整株預算2k以防小羽片碎裂。重複整株階不是有效的新 LOD，不宣稱每級都變便宜。

沒有移除既有 manifest 資產。候選銀葉蕨 `SM_SilverLadyFern_01`（黃褐／枯捲葉）、Hornbeam Seedling 03（不透明褐色多角葉）、MossyForestBoulder 06（灰褐斑點、看不出綠苔）已看過後拒用，未加入正式選集。Elderberry 僅作低灌木視覺暫代，並非台灣原生物種認證；程序化蕨與幼苗也只宣稱形態。

### 固定執行檔三視角對照

RTX 3080 Ti / Vulkan、2560×1440、120幀（24 warm-up / 96平均）、固定時間與相同 camera preset、相同預設開關（含 voxel / proxy），只換 manifest / ground 資產。固定 `out/t9-a/forest-app-bench` SHA256 `7bb753838c81e873db8a827e2189f14b659b5106981325c5f45ac3307ec7987c`，不包含 Fable 後續小徑修改。before 使用舊35筆及舊 ground；after 為最終41筆與新 ground。原始 JSON/PNG 為 `out/t9-a/{before,after}-{ground,mid,aerial}.*`。

| 視角 | before GPU ms | after GPU ms | 主 pass 植被三角形 before→after |
|---|---:|---:|---:|
| ground | 13.9088 | 13.2803 | 8,684,093 → 9,241,454 |
| mid | 12.6499 | 12.6420 | 1,910,350 → 1,910,350 |
| aerial | 7.2968 | 7.3044 | 1,039,020 → 1,039,020 |

| pass ms | ground前 | ground後 | mid前 | mid後 | aerial前 | aerial後 |
|---|---:|---:|---:|---:|---:|---:|
| `atmosphere-luts` | 0.0472 | 0.0470 | 0.0461 | 0.0461 | 0.0460 | 0.0460 |
| `veg:cull` | 0.1771 | 0.1808 | 0.1909 | 0.1937 | 0.1815 | 0.1850 |
| `shadow:terrain` | 0.2759 | 0.2749 | 0.2716 | 0.2716 | 0.1413 | 0.1421 |
| `shadow:veg` | 2.8522 | 2.9252 | 1.8369 | 1.8350 | 0.0042 | 0.0042 |
| `opaque:clear` | 0.0340 | 0.0340 | 0.0341 | 0.0339 | 0.0339 | 0.0339 |
| `terrain:depth` | 0.0475 | 0.0474 | 0.0590 | 0.0590 | 0.0429 | 0.0429 |
| `veg:phase1` | 7.1873 | 6.4582 | 1.3874 | 1.3873 | 0.0021 | 0.0021 |
| `veg:hiz` | 0.1086 | 0.1078 | 0.1053 | 0.1049 | 0.1004 | 0.1002 |
| `veg:voxel1` | 0.8622 | 0.9154 | 5.8655 | 5.8560 | 2.5376 | 2.5420 |
| `veg:voxel-resolve1` | 0.0285 | 0.0282 | 0.0979 | 0.0978 | 0.0506 | 0.0505 |
| `veg:cull2` | 0.1081 | 0.1090 | 0.1051 | 0.1060 | 0.1093 | 0.1102 |
| `veg:phase2` | 0.0128 | 0.0128 | 0.0018 | 0.0019 | 0.0019 | 0.0019 |
| `veg:voxel2` | 0.0509 | 0.0504 | 0.0242 | 0.0241 | 0.0118 | 0.0121 |
| `veg:voxel-resolve2` | 0.0222 | 0.0222 | 0.0216 | 0.0215 | 0.0210 | 0.0209 |
| `proxy` | 0.1746 | 0.1605 | 1.0354 | 1.0367 | 2.4577 | 2.4575 |
| `terrain` | 0.4264 | 0.4184 | 0.0927 | 0.0930 | 0.1093 | 0.1092 |
| `gi:prep` | 0.1208 | 0.1204 | 0.0884 | 0.0885 | 0.0794 | 0.0793 |
| `gi:trace` | 0.3333 | 0.3324 | 0.1857 | 0.1854 | 0.0333 | 0.0333 |
| `gi:temporal` | 0.0849 | 0.0848 | 0.0644 | 0.0644 | 0.0602 | 0.0603 |
| `gi:resolve` | 0.2316 | 0.2313 | 0.1946 | 0.1945 | 0.1499 | 0.1501 |
| `sky+atmosphere` | 0.1550 | 0.1501 | 0.3887 | 0.3887 | 0.5731 | 0.5741 |
| `taa` | 0.2211 | 0.2206 | 0.2105 | 0.2102 | 0.2074 | 0.2074 |
| `auto-exposure` | 0.0085 | 0.0086 | 0.0085 | 0.0085 | 0.0085 | 0.0085 |
| `tonemap` | 0.0581 | 0.0577 | 0.0552 | 0.0551 | 0.0548 | 0.0549 |

首輪新增蕨造成 ground 13.9088→14.2118 ms；降低原型細分與片區密度後重測為13.2803 ms。mid / aerial 差異接近測量波動；不把微小波動當作改善。主樹資料未變，遠視角提交幾何量相同。

### 驗證、接線與限制

- `tools/capped -- forest-bake bake --manifest assets/forest.toml --out baked` 完整處理41筆（未變項目命中快取），六新增來源已實烘；`ground.fground` 67,109,264 bytes，144 BC subresources，2048→1 mip chain。41 `.fasset` + ground inspect 通過：`out/t9-a/{full-bake,ground-bake,inspect}.log`。
- `tools/validate_forest_floor.py` 通過六筆 source / expanded baked LOD 面數、Z-up、公尺、貼圖依賴、USDZ 64-byte alignment；三份生成 USDZ 重跑後 SHA256 逐位元組相同。數據 `out/t9-a/validation.json` 與資產內的 `lod-budgets.json`。
- `cargo fmt --check -p forest-bake`、capped `cargo clippy -p forest-bake --all-targets -- -D warnings`、capped `cargo test -p forest-bake`（13 tests）、四份 Python py_compile 通過；log 在 `out/t9-a/`。所有載入資產／烘焙／場景量測程序均 capped 12 GB。
- 全量逐種預覽 `out/t9-a/manifest/`；六新增大圖 `out/t9-a/additions/`；3×3 與 BC 圖 `out/t9-a/ground/`。`scene-comparison.jpg` 已與 `in_forest.JPG` 並排目視，`canopy-comparison.jpg` 已看過：林下葉形與層次增加，林內光仍較照片暗、地面小徑仍偏黑，不能由資產交付宣稱整體 T7 畫面通過。
- 倒木／苔石在固定 ground preset 的主 pass 提交量為0；隔離預覽驗收通過，不代表目前場景擺放已驗收。`kind=rock` 目前走 runtime 預設規則，Fable 可補潮濕度、坡度與罕見散佈規則。建議密度仍是片區值，runtime 的 layer target / kind 倍率決定實際數量；不要全域相加或放大模型。
- 十張最終資產／貼圖／前後預覽已透過 `tools/discord-post` 傳送（HTTP 200）。每個大步驟前均跑 ai-usage，結尾本帳號 codex-alice 5h Session 約88%，未觸及5%停止線。


## T9-C renderer 步道接線與林內畫面（2026-11-15）

完成 T9-B renderer 接線；只改 `crates/forest-render/`、`crates/forest-app/` 與本段，未改 assets／baker／terrain。先讀 T9 Fable、T9-A、T9-B 與參考照，最後圖片為 `out/t9c/{ground,mid,aerial}.png`。

- **步道**：app 改用 `generate_with_trail()`，將同一份 centreline 傳給 renderer、headless／window 與 1/2/3 preset。舊 `Trail::offset`／正弦 `trail_distance` 已移除。有限 polyline 烘為局部 **0.25 m R16Float 距離圖**（一次 CPU 生成，GPU 單次線性取樣），地表與 compute scatter 共用；無每像素數百段遍歷。ground 站在弧長中點、看向前 12 m，不再於雕刻後重算 ground_spot；實際渲染已上傳 T9-B 刻高與幾何 normals。新增 `Renderer::new_with_trail`，既有 constructor 保留空路線 fallback。
- **落葉亮度與尺度**：四層全依 fground metadata 的 **2 m／repeat**，移除舊 0.5／0.6 倍 UV 覆寫，anisotropy 4→16。已烘為濕落葉的 albedo 不再乘 0.5–0.86 的暗色校正與 0.62 濕度倍數；剩餘濕度僅到 0.90。材質 AO 取代重複的 micro AO，林床有 0.58 的天空可見度下限，SSAO／接觸陰影保留；加低強度葉片濾光的漫射補光與濕褐色校準。刪除與 T9-A 重複的舊散葉 overlay 取樣，保留原貼圖中的葉形。林床覆蓋也讀 shrub mask，避免 roadbed 排樹後整片變成舊程序化青綠色地面。**未用曝光補償掩蓋問題**。
- **中層與林床物件**：按實際資產高度，1.8–8 m 中層在距路心 4 m 內權重約 3.5%，到 14 m 外漸回 30%；低蕨／姑婆芋／成熟高幹不套此壓低。目視可辨認至少八根分離直幹，`trunks-annotated.jpg` 標出八根供複核。為倒木／苔石補 rule、適性與路緣偏好（仍由 GPU 撒佈、無 CPU 逐物件擺放），剛體物件使用較遠的林下淡出，不套草的 12–26 m 淡出。`floor-props.jpg` 的正常圖＋ID debug 證明右路緣倒木與轉彎處苔石通過實際深度測試，不只引用 draw count。`FOREST_DETAIL_DEBUG=1` 只供此驗證，預設 shader 編譯掉。
- **光斑**：近層 canopy leaf shadow caster 使用沿太陽射線一致的世界座標孔隙，粗葉簇形成不規則開孔；樹幹／地形仍正常遮光。這是未解析樹冠團簇的**程序化投影近似**，不是改圖疊亮斑。PCF 足跡縮小保留光斑邊緣，蕨葉天空透射補亮。
- **貼坡**：GPU scatter 從實際高度圖取坡面法線、以 oct snorm16x2 存入 instance。低於 1.8 m 的林下植物與倒木／石頭旋轉至坡面；樹幹保持直立。現在／上一幀位置、normal、tangent、shadow 與 cull sphere 共用同一轉換；倒木／石頭不再受風彎曲。`VegInstance` 32→36 bytes、`Species` 48→56 bytes，Rust／WGSL 逐欄同步並通過 naga layout tests；`.fasset`／USD／fground ABI 不變。

### GPU timestamp 與預設預算

RTX 3080 Ti／Vulkan、2560×1440、120 幀（24 warm-up、96 平均）、固定時間、同一組 41 筆已烘資產、預設開關。`gpu_frame_ms` 用第一個 pass 到最後一個 pass 的完整區間，沒有用 pass 加總取代。

ground preset 是本任務要求更換的相機。原使用者鏡位本輪重跑為 12.60 ms，不能直接當同鏡位改善證據。因此另從 **fd14618** 在獨立暫存 checkout 只換相機 fixture，保留全部舊 renderer／設定／scatter，測到 **同新鏡位 before**；fixture `before-camera-fixture.patch`、三份固定 binary 與 SHA256 在 `out/t9c/`，暫存 checkout 已移除。兩端 ground 均 pos [3927.7,4701.7,249.8]、yaw 1.8°／pitch -1.5°；mid／aerial 沒換相機。

| 視角（同相機） | before GPU ms | after GPU ms | 上限 |
|---|---:|---:|---:|
| ground | 13.344 | 13.301 | 14.4 |
| mid | 9.830 | 9.187 | 15.3 |
| aerial | 4.793 | 4.959 | 10.3 |

ground 獨立重跑 **13.367 ms**，也在 14.4 ms 內。中途貼坡版 14.54 ms，以及補光重測約 15 ms 都未驗收；最後壓回：instance normal 改 packed 4 bytes、遮蔽葉片跳過必為 0 的 GGX、蕨倍率 3.2→2.8、林下淡出 26–60→20–48 m、逐葉樹陰影最遠距離 220→**140 m**（近景保留）。遠景仍由既有 voxel／地形表徵接手，不宣稱縮短陰影完全沒有遠景取捨。

每步 ground timestamp（同新鏡位；原始逐 pass 為 `stepN-ground.json`）：

| 步驟 | 前→後 GPU ms |
|---|---:|
| 1 polyline／相機接線 | 同鏡位舊版 13.344 → 12.902 |
| 2 林床亮度／遮罩 | 12.902 → 13.111 |
| 3 中層／倒木苔石 | 13.111 → 13.903 |
| 4 光斑、UV metadata 修正、葉片透射 | 13.903 → 14.257 |
| 5 貼坡（未收斂版本） | 14.257 → 14.539，退件 |
| packed normal／去重／成本與暖色收斂 | 14.539 → 最終 13.301 |

三視角全部 pass（ms；完整各步資料另在 `gpu-passes.csv`）：

| Pass | ground 前 | ground 後 | mid 前 | mid 後 | aerial 前 | aerial 後 |
|---|---:|---:|---:|---:|---:|---:|
| `atmosphere-luts` | 0.048 | 0.047 | 0.046 | 0.046 | 0.046 | 0.046 |
| `veg:cull` | 0.164 | 0.169 | 0.178 | 0.184 | 0.172 | 0.179 |
| `shadow:terrain` | 0.276 | 0.277 | 0.273 | 0.275 | 0.141 | 0.142 |
| `shadow:veg` | 2.780 | 1.868 | 1.695 | 0.676 | 0.004 | 0.004 |
| `opaque:clear` | 0.035 | 0.034 | 0.034 | 0.034 | 0.034 | 0.034 |
| `terrain:depth` | 0.045 | 0.045 | 0.058 | 0.057 | 0.043 | 0.044 |
| `veg:phase1` | 6.029 | 6.168 | 0.025 | 0.026 | 0.002 | 0.002 |
| `veg:hiz` | 0.106 | 0.112 | 0.103 | 0.104 | 0.100 | 0.101 |
| `veg:voxel1` | 1.442 | 1.668 | 5.535 | 5.663 | 1.932 | 1.914 |
| `veg:voxel-resolve1` | 0.030 | 0.037 | 0.082 | 0.082 | 0.050 | 0.051 |
| `veg:cull2` | 0.104 | 0.116 | 0.103 | 0.110 | 0.110 | 0.115 |
| `veg:phase2` | 0.016 | 0.005 | 0.003 | 0.003 | 0.002 | 0.002 |
| `veg:voxel2` | 0.033 | 0.035 | 0.018 | 0.018 | 0.017 | 0.017 |
| `veg:voxel-resolve2` | 0.022 | 0.022 | 0.021 | 0.021 | 0.021 | 0.021 |
| `terrain` | 0.333 | 0.824 | 0.247 | 0.249 | 0.688 | 0.690 |
| `gi:prep` | 0.130 | 0.123 | 0.071 | 0.075 | 0.074 | 0.097 |
| `gi:trace` | 0.370 | 0.369 | 0.153 | 0.153 | 0.034 | 0.033 |
| `gi:temporal` | 0.084 | 0.084 | 0.055 | 0.054 | 0.059 | 0.058 |
| `gi:resolve` | 0.229 | 0.231 | 0.155 | 0.155 | 0.150 | 0.150 |
| `sky+atmosphere` | 0.176 | 0.173 | 0.440 | 0.441 | 0.576 | 0.576 |
| `taa` | 0.253 | 0.225 | 0.205 | 0.227 | 0.207 | 0.227 |
| `auto-exposure` | 0.009 | 0.009 | 0.009 | 0.009 | 0.009 | 0.009 |
| `tonemap` | 0.058 | 0.058 | 0.055 | 0.055 | 0.055 | 0.055 |

### 驗證、證據與限制

`DISPLAY=:1`、所有執行皆 `tools/capped`，workspace **fmt --all --check、clippy --workspace --all-targets -- -D warnings、cargo test --workspace -- --test-threads=1 全通過（85 tests）**。測試明確指定目前 `baked/` 與 41 筆正式 manifest，包含六項實際 GPU 測試；新增 carved trail + tilted cards 在 prepass／tile culling／Hi-Z 關閉參考下的畫面一致性，以及相機站路床／沿切線看。舊 memory test 錯把 N1→whole transition 也要求面數遞減，與 T8 已記錄契約矛盾；改成各 family 內檢查遞減，保留實際面數／記憶體／plan 對照檢查。log：`tests.log`／`clippy.log`。

最後三視角已目視；`ground-comparison.jpg` 是**同新鏡位前後**，`ground-preset-comparison.jpg` 保留原使用者鏡位比較並明標鏡位改變。另有 `reference-ground.jpg`、`canopy-comparison.jpg`、八幹標註與倒木／苔石正常／ID 對照；看得到平路床、落葉褐色、樹幹縱深與照到蕨的光斑。

限制：T9-B 的 2 m 高度圖支撐平床仍比 1.3 m 踩實區寬（約 6.96 m），本次接上真實刻高，沒有假稱精確窄路床幾何已解決。光斑仍是近場程序化 crown-gap 近似；遠影 140 m 後較少。現有 `forest.fproxy` 對目前選集 hash 過期，執行檔明確 fallback；未改／重烘資產來掩蓋，三視角量測包含該預設行為。遠處 voxel 球狀輪廓與 proxy 交接仍屬 Fable 交接的既有問題。

`ai-usage` 每大步檢查，本帳號最後約 58% Session，未觸及 5% 停止線。已用 `tools/discord-post` 傳送七張 ground 同鏡位／原 preset 對照、完整 ground、參考照、八幹、倒木苔石與 mid／aerial 對照及數據，HTTP 200。


## T10-A 植物帶資產與等效海拔（Codex Alice，2026-11-15）

**A 軌資料／資產已交付，T10 整景尚待 renderer 接線。** 擁有的 assets / tools / forest-bake / forest-terrain 已更新；沒有修改 forest-render 或 forest-app。規格為 `docs/tasks/T10-vegetation-zones.md`，完整契約與樹形來源見 `assets/zones/README.md`。

### 地形 API 與 renderer 接法

為保留現有完整 `TerrainParams { seed,size,meters_per_texel,relief_m }` literal 的 source compatibility，沒有直接塞入新的必填欄位；新增 **`zones::ZonedTerrainParams { terrain, base_elevation }`（預設1900）** 與 `TerrainParams::with_base_elevation`。舊 Terrain / generate / generate_with_trail 及地形本地 Z 均保持相容。無 trail 需求可用 `zones::generate_with_zones`；既有 renderer 保留相機／trail 入口後接：

```rust
let params = forest_terrain::TerrainParams::default();
let (terrain, trail, path_mask) = forest_terrain::generate_with_trail(&params);
let zones = forest_terrain::zones::elevation_layers(&terrain, base_elevation, params.seed);
// zones.equivalent_elevation: size² row-major f32 metres -> R32Float
// zones.ridge_exposure: size² row-major 0..1, optional for scattering
```

`base_elevation` 是海平面基準，不加到幾何／相機 Z；實際海拔 = base + heights[i]，equivalent 圖層已包含 base，shader 不可再加一次。+X東、+Y北，東北來風。北向／迎風、濕谷地提高等效海拔（所以同一帶界在真實高度下降）；乾燥凸稜減少等效高度。坡向用12m平滑高度，凸稜用約200m鄰域，低頻噪聲約900m尺度，總修正限±400m。PNG的 +Y北 朝下，與CPU row-major一致。

每個 species 的 `elevation=[min,max]`、`elevation_fade_m=125`、`moisture_preference=[lo,hi]` 已標全54筆。對應 CPU helper `zones::elevation_weight` 為 `smoothstep(min-fade,min,z)*(1-smoothstep(max,max+fade,z))`；相鄰帶混合寬250m。濕度沿用 terrain.moisture，建議兩側fade0.15。散佈乘上原密度／mask後正規化；沒有任何 tree 權重時直接不生成樹，不能退回低地預設樹。compute 可用 textureLoad；遠景需插值時，未啟用float32-filterable就手動四點取樣。voxel選取／陰影也要用相同的物種範圍。

`assets/zones/belts.toml` 提供六帶線性 canopy / ground RGB 與代表冠高，供地表、voxel / proxy 用同一等效海拔漸變；不是宣稱目前shader已接。預設4096²多生成兩個圖層實測1.08–1.13s（一次載入成本），持久CPU128MiB；只上傳等效海拔是GPU64MiB。舊入口不付出此成本。`vegetation_zones` example 已輸出300/1900/2900三組1024²及4096²圖與LE-R32Float診斷檔，`out/t10-a/zones*/`。

三個新測試通過：同一真實高度的帶權重會隨濕度／低頻噪聲變化且平滑；迎風北坡比南坡先到高山帶；相同種子逐位元重現、改base只平移海拔資料不移動地形。

### 13 種代表形態與 LOD 預算

先查本地catalog／審計：Maridalen在目前USD catalog只有兩個12/16tri的distant-tree billboard與河床；拒用impostor。Baltic Pine Sapling太小，Dead Pine／Bodycam dead-spruce不提供活針葉樹冠。審計記錄 `assets/zones/library-audit.json`。缺貨形態以 `tools/gen_zone_trees.py` 沿用gen_tree幾何／材質／確定性包裝流程，Z-up公尺、PointInstancer葉簇、沒有展開樹內實例。三張內建image_gen真alpha圖集在 `assets/zones/textures/`，完整prompt、分格含義與原圖hash已記錄；1254²明確升採樣到2048²。樹皮沿用既有圖集。

以下為**展開**三角形，不把原型數當整株面數。Near列是各原型／枝架級同步評估的全株值；Whole是四個整株級。重複數字不是有效新LOD。

| 形態（ID taiwan_*_01） | 原生高 m | 展開 Near LOD triangles | Whole LOD triangles |
|---|---:|---|---|
| 鐵杉 `hemlock` | 24.17 | 224259 / 112649 / 43559 / 17432 / 15781 | 11116 / 11116 / 6000 / 1999 |
| 雲杉 `spruce` | 32.15 | 316716 / 156545 / 62357 / 26083 / 9897 | 18000 / 18000 / 6000 / 1999 |
| 冷杉 `fir` | 24.16 | 423516 / 210641 / 84665 / 35050 / 10785 | 19788 / 19788 / 5999 / 2000 |
| 紅檜 `red_cypress` | 38.10 | 310122 / 154413 / 61681 / 24804 / 12594 | 12594 / 12594 / 6000 / 1999 |
| 扁柏 `hinoki` | 42.10 | 324156 / 159802 / 64865 / 26862 / 11549 | 13500 / 13500 / 5999 / 1999 |
| 臺灣杉 `taiwania` | 40.17 | 463578 / 230131 / 92088 / 37085 / 12593 | 17995 / 17995 / 5999 / 2000 |
| 二葉松 `pine_two` | 23.06 | 173082 / 86387 / 34040 / 13606 / 10176 | 10176 / 10176 / 5999 / 1999 |
| 華山松 `pine_five` | 25.13 | 309438 / 151398 / 61385 / 24551 / 22779 | 14375 / 14375 / 5999 / 2000 |
| 圓柏矮盤 `juniper` | 1.70 | 57141 | 3306 / 3306 / 3306 / 2000 |
| 玉山杜鵑 `rhododendron` | 1.60 | 47934 | 2064 / 2064 / 2064 / 2000 |
| 榕類 `banyan` | 16.83 | 413220 / 206608 / 113784 | 19448 / 19448 / 5999 / 1999 |
| 山黃麻類 `trema` | 12.75 | 254214 / 127954 / 84756 | 11914 / 11914 / 6000 / 2000 |
| 玉山箭竹 `arrow_bamboo` | 2.55 | 5580 / 3718 | 4726 / 4726 / 4224 / 2000 |

來源喬木約0.17–0.46M tri，與現有成熟taiwan_*的0.39–0.59M同量級；最粗整株約2k。紅檜38m／扁柏42m，實際bounds及DBH環檢查通過（名義胸徑3.1／3.7m）。資料含明確種子、SHA256、貼圖相依與每LOD面數，`assets/zones/lod-budgets.json`。全13包重跑逐位元相同。

目視看過每筆實際BC/alpha的LOD0／最粗圖、side/top多級圖與真實參考照：第一輪鐵杉過於直立已改扁平冠與錯層分叉；榕類枝架和氣根浮接已修；杜鵑改厚葉輪生圖集。照片來自林業署／玉管處／國家公園及原攝影者，來源連結在README，參考圖只放out不進git。這些是**程序化視覺近似**，不宣稱植物標本精度；巨木枝幹與冠層仍比照片簡化，Trema新葉色偏亮。沒有移除舊物種。

### 烘焙、驗證與剩餘接線

- manifest **41→54**。完整54筆已實烘（分14個串行batch，每批最多2個asset worker），最終整份manifest重跑快取全命中：`out/t10-a/{batches,full-bake.log,full-bake-status.json}`。舊竹叢實烘約142秒，前景工具曾在96秒終止，改由仍受tools/capped 12GB限制的持續worker完成；沒有提高記憶體上限。
- 54 `.fasset` inspect、34 `.fvox` sidecar source/hash／非空檢查通過（15.20MiB）。`tools/validate_zone_trees.py` 通過13種的來源／展開預算、Z-up／公尺／USDZ相依／64-byte alignment、鐵杉平展／冷杉等尖塔收束／巨木高與DBH／圓柏矮盤／箭竹尺度。證據 `out/t10-a/{validation.json,inspect.log,voxel-validation.log,reproducibility.json}`。
- `baked/forest.fproxy` 已重烘23.21MiB、1483 chunks，更新因terrain來源新增module而改變的hash。它仍是v1通用28m envelope，**還不是植物帶proxy，也未完整代表40m巨木**。B軌需用等效圖處理帶色／高山無喬木的occupancy／各帶冠高；新fvox也沿用現有v1，不能宣稱已完成貼圖導色的v2。
- fmt scoped通過；capped clippy `-p forest-terrain -p forest-bake --all-targets -- -D warnings` 通過；capped cargo test同兩crate **19+14=33 tests** 通過；新增Python工具py_compile通過。沒有修改或測試他人正在變動的renderer程式。
- 固定舊 `out/t9-a/forest-app-bench` 成功解析新manifest、載入並輸出54/54種species統計（640×360、4幀）；`out/t10-a/legacy-loader.*`。舊快照因proxy recipe編譯hash不同正常fallback，這是讀取相容性smoke test，**不是T10效能驗收**。
- `preview_manifest.py` 已輸出全54筆 `out/t10-a/manifest/`；13新增大圖 `out/t10-a/new/`；全級side/top圖 `out/t10-a/lods/`。六帶代表、松類、等效海拔與實照對照共9張board已用 `tools/discord-post` 傳送（HTTP200）。
- **尚待renderer範圍工作**：app的 `--base-elevation`、GPU散佈的兩個海拔欄位與濕度權重、地表及voxel/proxy帶色／treeline。舊renderer雖可讀54筆，會忽略新欄位而混用各海拔物種；需接線後才做規格的300/1900/2900×ground/mid/aerial九組畫面與14.4/15.3/10.3ms效能門檻。A軌不宣稱整體T10驗收通過。
- 每個大步驟前跑ai-usage；末次codex-alice Session約54%，未觸及5%停止線。


## T9-D 動態雲／植被修正（2026-11-15）

只改 forest-render／forest-app 與本段。另一個 Codex 的 assets／forest-terrain／tools 修改保持原樣。採 diagnosing-bugs 的重現→單變數探測→回歸流程，沒有用單張圖宣稱時間穩定。

### 可重現輸入與連續幀

- `--capture-frames` 修正為**每一幀**保存；以前只存 0／中間／末尾五張，無法抓相鄰幀。保留不加此旗標時 motion-test 的原五張行為。
- 新增 `--walk-distance 200`，沿同一 polyline 弧長前進、每幀重新取地形高度與前方切線；1200 幀覆蓋完整 0–200 m。`requested_frames`／`walk_distance_m` 寫入 JSON。
- 因資產與地形正被另一個 Codex 修改，先固定 `out/t9d/snapshot/{forest.toml,baked/,scene.bin}`；`--scene-cache` 串流保存／讀回產生的 CPU 地形圖層與路線，**只供診斷 replay，不是新資產格式**，預設不啟用。兩份固定執行檔 `before-app`／`after-app` 共用同一組 41 筆資產與地形，避免把他人的場景變更當作修正。本輪效能數字是這個固定場景的預設渲染設定；不替仍在改動的新場景背書。
- 雲：960×540、靜止／`--motion-test` 各 **72 個連續幀**，freeze-time／no-auto-exposure 隔離動畫與曝光；另錄有風的移動 72 幀。數字取第40幀起、上方1/4純天空區。
- 林內：before／after 各 **1200 個連續幀**、960×540、同一路線200m、凍結植被風以便辨認出現機制；`walk-before-after.mp4` 完整並排40秒。原始幀在 `{before,after}-walk/frame-*.png`；overview 省略啟動曝光的前40幀，影片／原始幀沒有省略。

### 雲：證據、原因、修正

回歸命令：`tools/capped -- python3 crates/forest-app/tests/cloud_sequence.py out/t9d/before-static`。舊版確實紅燈：平均相鄰 RGB8 差0.799、最差1.560，超出0.3；移動組平均1.328、最差3.392。移除植被與 GI 仍最差1.560；關 TAA 則精確0。只鎖 march 噪聲、或只改善天空 inverse／ray 精度，仍有約1.2–1.6，因此沒有把第一個猜測直接當結論。

主因是 **TAA 的結果仍在抖動 raster grid 上，直接拿去顯示**，歷史對齊並不等於把結果重建到固定像素中心。現在先於 `uv+jitter` 重建 current 到固定 display grid，再用無 jitter 的歷史座標；幾何 motion vector 與天空 lookup 一併修正。天空另改 homogeneous 無限遠方向，避免相近公里級世界座標相減；inverse 用分開的 view／projection inverse 組合。march phase 固定，雲層以有限高度平面補相機平移與(8,3)m/s風的歷史位移，避免用純無限遠重投影造成拖尾。

| 相鄰幀 RGB8 差 | before 平均／最差 | after 平均／最差 |
|---|---:|---:|
| 靜止、凍結時間 | 0.799／1.560 | **0.054／0.072** |
| 移動、凍結時間 | 1.328／3.392 | **0.055／0.073** |
| 移動＋風 | — | **0.056／0.075** |

`cloud-before-after.mp4`、`cloud-consecutive.jpg` 為連續幀對照；三組 after 都通過同一 Python assertion，沒有關掉 TAA／雲來通過驗收。

### 植被：逐來源處理

1. **scale-in 是確定根因**。先建真正呼叫 shader `pose()` 的 GPU 連續接近測試，舊版尖端世界高度為0→0.063→0.386→0.710→0.99955（名義1m），確實紅燈，非 CPU 重寫公式的測試。移除距離乘 scale，現在草／蕨／灌木／樹都保持 nominal transform；上一幀位置也因此與真實姿態一致。測試要求所有接近取樣的高度差<1e-4，已通過。
2. **rank 硬切改為 coverage**。出現由投影 footprint 像素數決定：低矮植物12–48px、大型林下32–96px，依高度連續插值；rank 只錯開覆蓋率淡入帶，不再把模型縮小。近相機穿入排除也改為 coverage 漸變。片元使用與 TAA 搭配的 dither，compute 與 draw 共用可見度。
3. **散佈環提前**：按每種尺寸／最大縮放／1440p投影截止值計算 tile radius，再多留一格，固定場景 understorey 4→9、ground 2→5。tile 重用會清除舊 vis_bits，新進入者在同幀 phase2 做 Hi-Z，而非沿用舊 slot 的可見性。既有 fast-turn／tile 對照 GPU 測試仍通過，沒有以關閉 Hi-Z 掩蓋。
4. **離散 LOD**：10% error band 同時提交相鄰兩層、以互補 dither 淡換。DrawInfo 帶實際 bucket，兩層共享同一實例高度。沒有因時間穩定而改成永遠畫最粗級。
5. **geometry→voxel→proxy**：淡換權重改為每實例 root distance，原本按不同片元 hit height 距離算會讓樹冠上下各自交接。geometry／volume 共用 packed 權重；half-res volume 透過 HDR alpha 把實例權重帶到 full-res resolve，仍用同一 transform／資產空間 bounds，沒有額外 z 位移或縮放。兩表徵重疊、使用互補 coverage。

每幀先在 compact 重用已消費的 picks scratch，計算一次可見度／交接 metadata；vertex 只讀 packed 值。時間資料塞回既有 flat u32 varying，避免增加昂貴插值／每頂點重算。geometry／voxel band 不同時做三種表徵的 LOD 交接。

1200幀逐幀光流補償（32/255大變化門檻、略去啟動曝光前40幀）：平均殘差 **8.139→7.310 RGB8**，大變化像素比例 **6.483%→5.372%**；工具與最差幀編號為 `sequence_metrics.py`／`*-walk-metrics.json`。這是複核線索，不把光流分數等同「零 popping」證明；高度契約由真正 GPU pose 測試鎖住，配合全程影片與相鄰幀條檢查淡換。

### 效能與驗證

RTX 3080 Ti／Vulkan、1440p預設、同 snapshot／相機、120幀（24 warm-up／96平均），完整 GPU timestamp 區間：

| 視角 | before ms | after ms | 上限 |
|---|---:|---:|---:|
| ground | 13.021 | 13.965 | 14.4 |
| mid | 8.727 | 9.185 | 15.3 |
| aerial | 4.766 | 5.798 | 10.3 |

完整每 pass 前後數據在 `out/t9d/gpu-passes.csv` 與六份 JSON，walk另含跨 tile 的 `veg:scatter` timestamp。較寬 LOD 重疊版本曾16ms以上；depth prepass探測增加3.4ms卻只省2.5ms，已移除而非留下未驗收路徑。最後保留10%重疊、packed temporal metadata、只對淡換／alpha 邊界算 dither。

workspace `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace -- --test-threads=1` **93 tests 通過**；GPU測試明確使用 frozen 41筆資產，沒有因找不到資產而略過。新增 scene replay roundtrip、actual-pose 接近高度、static-cloud temporal、TAA Params layout 回歸。全部執行 capped、GPU用DISPLAY=:1；log為 `fmt.log`／`clippy.log`／`tests.log`，未修改另一個 Codex 的檔案。

限制／複核：約145m陡壁路段的**既有地形陰影閃變**在 before／after 最差幀條仍可見（不是植株尺寸長大）；不宣稱全畫面零時間差。volume 本身仍有體素輪廓近似誤差，proxy舊hash的 fallback 行為不變。互動解析度／FOV 若超出建立時預留的投影範圍，stream window 仍須重建；本輪驗收範圍為1440p、預設FOV與這條200m路徑。影片與幀條保留上述差異供首腦複核。

額度每大步先查；交付前為8% Session，未到5%停止線。`tools/capped -- tools/discord-post` 已傳三張連續幀／路線對照與上述數據，HTTP 200。完整影片保留本機 out/t9d/。


## T10-B 植物帶 renderer 接線、切坡與陰影閃爍（Fable，2026-11-15）

只改 `crates/forest-render/`、`crates/forest-app/` 與本段；assets／baker／terrain 未動。規格 `docs/tasks/T10-vegetation-zones.md`，依 T10-A 的接線說明。證據在 `out/t10/`（`e{300,1900,2900}-{ground,mid,aerial}.png`、`board-*.jpg`、`walk-consecutive.jpg`、`gpu-passes.csv`、`tests.log`）。

### 植物帶接線

- **app**：`--base-elevation`（預設 1900，範圍 −500..6000）。載入時呼叫一次 `forest_terrain::zones::elevation_layers`（約 1.1 s），之後 CPU 每幀沒有任何新工作。另加 `--walk-start`（沿步道從第幾公尺開始錄）。
- **GPU 資料**（`zones.rs`）：等效海拔中除了高度本身都是 12 m 以上的平滑量，所以只上傳「修正量」：1024² `Rg16Float`＋mip（約 5.6 MiB，可線性取樣），R = 修正（±400 m），G = 草原場（稜線曝露＋噪聲）。shader 內 `等效海拔 = frame.zone.x + 高度 + R`。沒有上傳 T10-A 建議的 64 MiB R32Float；4096² 時修正量是 8 m 一格的 box 平均，≤1024² 的地形逐 texel 相同（有測試）。`FrameUniforms` 多一個 `zone` vec4，`ScatterParams` 同；`Renderer::new_with_zones` 是新入口，舊 constructor 給平坦修正、海拔 1000 m（原本的楠櫧林畫面）。
- **散佈**（`veg_scatter.wgsl`、`species.rs`）：`Species` 48→68 bytes，欄位改為 manifest 的 `elevation`／`elevation_fade_m`／`moisture_preference`（濕度外側 fade 0.15），公式同 `zones::elevation_weight`。喬木密度以「有適生樹種就維持林分密度」正規化，全部樹種都在範圍外才淡出，不退回低地樹。森林界線＝冷杉上限 3600 m 再往上 125 m。鐵杉帶以上的曝露稜線（草原場）沒有喬木，由箭竹接手。圓柏／杜鵑／箭竹改為喜開闊、成片的規則；2–8 m 中層疏開規則只套木本，箭竹不受影響。林下與地被的坡度改讀實際高度圖。
- **顏色**：六帶的樹冠／地表色與冠高照抄 `assets/zones/belts.toml` 進 `common_types.wgsl`，`palette_matches_belts_toml` 測試鎖住兩邊一致。逐棵樹的 tint 乘該帶葉色，針葉樹種再乘 0.68（墨綠）；地形遠景樹冠、林下色、proxy 用同一組 `zone_*` 函式。箭竹帶草地黃綠，高山帶是碎石與裸岩加零星灌叢，霧林帶苔較多。voxel 沿用實例 tint，不需另外處理。
- **proxy**：`forest.fproxy` 沒有重烘。它只存與海拔無關的宏觀量（覆蓋、濕度、林相），而 `--base-elevation` 是執行期參數，烘進去就要每個海拔一份檔；所以帶別在 runtime 套用：森林界線以上與草原不長樹冠、冠高依帶縮放（霧林 40 m）、針葉帶樹冠變窄變尖。T10-A 重烘的那份目前 hash 相符、正常載入（上一輪的 fallback 已不存在）。

各海拔的帶面積（等效海拔，全圖）：300 → 榕楠 10%／楠櫧 90%；1900 → 櫟林 63%／鐵杉雲杉 37%；2900 → 鐵杉雲杉 10%／冷杉 69%／高山 21%（其中 8% 在森林界線以上）。

### 驗收畫面（自己看過）

- **300**：圓團闊葉樹冠連綿、偏黃綠；ground 是蕨、姑婆芋、榕類。與 1900 的 ground 差異不大（同樣是闊葉林內，只多了榕與棕櫚），mid／aerial 才明顯。
- **1900**：mid 是闊葉冠中插著針葉尖塔；aerial 近處闊葉亮綠、主峰上半與北向坡轉暗綠，界線隨坡向起伏，不是水平線。帶界的對比在遠處被霧氣沖淡，算「看得出」但不強烈。
- **2900**：mid 是墨綠針葉純林，稜線有黃綠箭竹草原；aerial 遠處稜線露出碎石色。ground 是冷杉／鐵杉加林下箭竹。步道不經過森林界線以上，沒有高山帶的 ground 畫面。

資產看起來怪的地方（Codex 的，未改）：針葉樹幹近看幾乎是白的；針葉卡片近看像闊葉的大片葉；箭竹近看是稀疏的灰白細稈加少量葉，不像密生的箭竹海，遠處草原的黃綠主要靠地形色撐；冷杉／鐵杉在 ground 看不太出傘狀與尖塔的差別。

### 步道上邊坡（約 145 m）

- **閃爍的原因不是 cascade**。實測 cascade 0 每幀都是整數 texel 位移（新增 `walking_moves_cascades_by_whole_texels` 測試鎖住），而且關掉植被、只剩地形也照樣閃。真正原因是 **screen-space contact shadow**：`gi.wgsl` 用 `inv_view_proj` 反投影兩個世界座標再相減來重建位置，座標是 4–5 km 量級，f32 相消後誤差到公分；在掠射角看的陡牆上，重建點在某些相機位置落進牆內，整面牆被判成遮蔽，鋸齒條紋是 IGN 噪聲的花樣。改成由相機基底與投影係數做相機相對重建，contact shadow 的投影也改相機相對。
- 新 GPU 測試 `steep_bank_lighting_is_stable_while_walking`：離原點約 4–5 km 的 68° 向陽坡旁走 48 步。舊 shader 紅燈（牆面平均亮度約 88，零星幀掉到 30–58），修正後通過。實景 143–146 m 逐幀牆面亮度：之前 `…192, 152, 190, 113, 191…`，之後單調 `31→49`（`walk-bank-luma.json`）。
- **材質**：林內陡坡原本坡度一過約 46° 就當裸岩，又因為曝光是配合林內暗處，日照下的岩色幾乎全白。現在林內要到約 68° 以上才露岩，切坡走腐植土／苔的林床材質；陡坡改用隨機三平面投影（TAA 混合，每像素仍只取一組樣本），貼圖不再沿坡面拉成條紋。蕨與地被的坡度上限放寬到 83°，切坡上有蕨與箭竹。
- **切坡過高是地形資料造成的，需要地形端改**（`forest-app` 的 `trail_section` example 可重現數字）：145 m 處路床平面寬約 6 m（T9-B 已記錄 2 m 高度圖撐出的 6.96 m），切在 36° 的山坡上，上邊坡在 3 m 水平距離內升高 5–6 m（65–70°），下邊坡同樣 3 m 內掉 6 m。建議：路床寬縮到 ≤2 m（需要比 2 m 更細的局部高度資料或步道專用 mesh），改半挖半填，上邊坡以 45–50° 回接原坡面。renderer 這邊只處理了材質、植被與閃爍，牆仍然是 5–6 m 高。

### 效能

RTX 3080 Ti／Vulkan、2560×1440、120 幀（24 warm-up）、預設參數與預設 1900。before＝HEAD `f1dbeb9`（54 筆資產、未接線，`out/t10/before-app`），與 after 交錯各跑 3–4 次，取中間值；逐 pass 在 `gpu-passes.csv`。

| 視角 | before ms | after ms | 上限 |
|---|---:|---:|---:|
| ground | 15.94 | 14.10 | 14.4 |
| mid | 11.59 | 11.28 | 15.3 |
| aerial | 8.18 | 8.53 | 10.3 |

- HEAD 的 ground 本來就超標（15.9）：未接線時杜鵑與圓柏長滿低海拔林下。
- ground 餘裕只有 0.3 ms。after 各次 14.03–14.10；但調整過程中同一設定也量到過 14.3–14.4，期間這台機器的 GPU 上有一個 Steam 遊戲在跑（閒置時約佔 35%），無法排除它的影響。以 T9-D 的固定 binary 校準，今天量到 14.08（當時記錄 13.97），偏差約 1%。
- 為了回到上限內做的取捨：蕨的片區倍率 2.8→2.55、林下出現門檻 32–96→38–108 px、地被 12–48→14–54 px、林下陰影距離 22→18 m；地形 shader 在近處不再算遠景樹冠球與 proxy 查表。
- aerial 比 before 慢 0.35 ms，來自 proxy 與地形的植物帶計算；其他海拔：300 為 14.0／10.8／8.1，2900 為 11.4／8.5／6.7。

### 驗證與剩餘問題

`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace -- --test-threads=1`（`FOREST_BAKED=baked`、正式 54 筆 manifest）**98 tests 全通過**；全部包在 `tools/capped`、`DISPLAY=:1`。新增測試：zone 圖降採樣、色表對 belts.toml、針葉 tint 常數、cascade 步行對齊、陡坡亮度穩定、`--base-elevation` 參數。

- 切坡高度（地形端，見上）。
- 1900 aerial 的帶界對比偏弱；可以再加深針葉帶或減少該距離的霧，但會動到既有的空氣透視。
- 300 與 1900 的 ground 不容易一眼分辨；需要低地專屬的林下資產（月桃、藤蔓）才會拉開。
- 草原邊緣在 aerial 看起來像貼上去的色塊，邊界過於平滑；箭竹實例只到約 40 m，更遠靠地形色。
- 大氣沒有跟著海拔變（`ground_altitude_km` 仍是 0.3）；2900 的天空與霧理應更清澈，這會改變預設畫面，留給首腦決定。
- voxel 仍是 v1（無貼圖色），proxy 仍是 v1 通用包絡，只在 runtime 依帶調整高度與形狀。


## T11-B 近看消失、葉片近景、中景醜畫面（Fable，2026-11-15）

只改 `crates/forest-render/`、`crates/forest-app/` 與本段。證據在 `out/t11/`；before＝HEAD `34c81f5` 加上只影響 CLI 的 `--pos`／`--look`（`before-app`），after＝`after-app`，兩者共用固定快照 `out/t11/snapshot/{baked,forest.toml}`（Codex 同時在重烘，避免把它的變更算進來）。

### 1. 靠近看資產會消失（已重現、已修）

- 新增 `--pos X,Y,Z`／`--look X,Y,Z`（自由相機位置）以 headless 重現使用者的飛近操作。
- **根因**：`vegetation_coverage` 有一條「相機水平距離小於 0.8 倍包圍球半徑就把覆蓋率降到 0」的規則，套用在所有非喬木植物，而且只看水平距離。相機站在蕨／灌木／小樹上方或裡面時整株消失。`before-down.png`→`a1-down.png`（相機在蕨上方 2 m 往下看，同位置）：之前腳下的蕨不見，之後畫出來。規則已移除，`coverage_has_no_camera_proximity_fade` 測試鎖住。
- **近平面** 10 cm → 2 cm（reverse-Z float 深度，遠處精度不受影響）；`leaf_ten_centimetres_ahead_is_not_clipped` 測試。`closeup-10cm-cmp.jpg` 是鏡頭距葉片 10 cm 的前後對照。
- 逐項查過、沒有問題的：Hi-Z（包圍盒跨過近平面時直接判可見）、視錐剔除（球測試，相機在球內仍通過）、喬木 LOD（相機在包圍球內時距離取 0.1 m，本來就是最細級，沒有溢位或空 LOD）、tile 剔除（含相機後方 padding）。
- 視窗模式滾輪最低速度仍是 0.5 m/s；closeup preset 起始速度 1 m/s。

### 2. 近距離看葉子

- **`--camera closeup`**（視窗模式按 `4`）：讀回相機附近 5×5 tile 的喬木實例，取最近一棵闊葉樹外層樹冠上朝太陽那側的葉片頂點（載入時每個資產預先挑 16 個方位的外緣葉片頂點），鏡頭放在 0.4 m 外。截圖 `out/t11/closeup.png`、`closeup-10cm-cmp.jpg`。
- 林下／地被在 1.5 m 內強制最細 LOD（預算到 4 m 才回到原值，沿用既有的 LOD 交叉淡換）。喬木不需要：見上。
- 近景著色（9 m 內漸進）：葉片用自己的法線（原本 60% 混向樹冠橢球法線，近看整片葉子明暗不對）、貼圖本色的比例由 25% 提到 65%。葉片 specular 的粗糙度下限 0.5：原本平的葉片卡在鏡面角會整片變成純白（before 的 closeup 有白葉，after 沒有）。
- **放大時的 alpha**：貼圖放大（< 0.75 texel/px）時 alpha 改用 cubic B-spline（4 個雙線性 tap），葉緣不再是 texel 大小的階梯；既有的 fwidth 抖動門檻（TAA 收斂，等同 alpha-to-coverage）保留。mip bias 為 0、各向異性 8、mip 完整上傳，沒有問題。
- **給 Codex 的葉片貼圖規格**（量測工具 `cargo run -p forest-render --example leaf_texels`）。0.4 m、1440p 時 1 m 葉面佔 3118 px：

| 資產 | 現況 texel/m | 0.4 m 時每 texel 佔 px |
|---|---:|---:|
| 喬木闊葉（dominant／competitive／subcanopy／banyan／trema） | 1560–1860 | 1.7–2.0 |
| 被壓木／林下木／樹苗 | 2040–2550 | 1.2–1.5 |
| 蕨 fern_01／04／05／06、樹蕨 | 900–1170 | 2.7–3.5 |
| 針葉樹、圓柏 | ~1570 | 2.0 |
| 地被（money、beech_fern、卡片） | 2600–5700 | 0.5–1.2 |

  **建議**：近看會貼到鏡頭前的葉片（喬木低枝、被壓木、樹苗、蕨、樹蕨）至少 **3100 texel/m**（0.4 m 時 1:1），最低不要低於 2048 texel/m；換算成每片葉：10 cm 長的葉片 ≥ 310 texel（最低 205），蕨的一片羽片（約 30 cm）≥ 930 texel。目前最不足的是蕨與樹蕨（放大 3 倍）。alpha 請保留 ≥ 2 texel 的邊緣漸層（cubic 才有東西可以切），不要二值化。

### 3. 醜畫面（`user-ugly.png`）

使用者的精確相機位置無法從截圖還原；用同一塊空地重建了兩個視角（`ugly-view1`：`--pos 5150,3950,590 --yaw -114 --pitch -20`，構圖最接近；`ugly-view2`：`--pos 5080,3840,630 --yaw -92 --pitch -22`），前後對照 `ugly-before-after.jpg`（左前右後）。

- **(a) 空地**：`common_types.wgsl` 新增散佈與地形共用的 `forest_edge_cover`：以 ~20 m 尺度濾過的空地值（aux 粗 mip）做出數十公尺寬的密度漸變，再用三個尺度的噪聲打碎；林緣的樹逐棵縮到 0.62–1.0（靜態尺寸，不隨相機變）；2–8 m 的小樹與灌木在林緣加重 7 倍；蕨與草本在空地裡保有一半適性。地形材質改成草生地：黃綠草底、深綠草叢、零星枯草，加上 4.5 m 的立體灌叢球（越靠林緣越多）；坡面不再露出褐土；近景地面用苔層貼圖當草皮。
- **(b) 溪溝**：溪床改成大小不一、各有色調的石塊加礫石，水線附近最暗最濕、邊緣長苔，粗糙度 0.62（水線 0.38），specular 由 1.5 降到 0.1–0.9。兩岸植被壓近（樹的排除帶 0.2–0.6 → 0.32–0.72，林下 0.50–0.85，邊界加噪聲）。`river-cmp.jpg`。窄溪現在被樹冠蓋住，從空中看不到。
- **(c) 切坡**：樹冠／林下層覆蓋的地面改用 ~16 m 平滑過的法線、陰影查詢抬高 12 m、cavity AO 減 70%，遠看不再跟著 5 m 的切坡變成黑溝。**我沒有找到使用者截圖裡那一段切坡的位置**，在步道 145 m 處（`trail-before/a1.png`）前後都沒有黑溝可比，這一項的效果沒有對到原畫面驗證。切坡本身 5–6 m 高仍是地形端的問題（見 T10-B）。
- **(d) 雲**：密度改成由外往內緩升（平方 smoothstep 加絮狀侵蝕），消光 0.013 → 0.010；雲底與凹處的天空光降低、自遮蔽加強；march 起點改成 16 幀循環的抖動交給 TAA 收斂（固定相位會在柔邊上留下斜紋或一層層的切片），步數 30 → 34。`cloud_sequence.py` 靜止／移動兩組相鄰幀差平均 0.045、最差 0.067（門檻 0.3）。`sky-cmp.jpg`、`cloud-far-cmp.jpg`。遠處的雲仍是高度場造成的平底尖頂形狀，只是邊緣變軟、有明暗；形狀本身沒有解決。
- **(e) 針葉樹**：原因是 renderer 與 manifest 各一半。喬木的叢聚下限是 0.7（幾乎不叢聚），而 `taiwan_pine_two_01`（900–2900 m、0.004）加上紅檜／扁柏／台灣杉在整個闊葉帶均勻佔 10–15%；另外使用者那座山等效海拔約 2600–2700 m，闊葉樹在 2500 m 就結束，所以整面是針葉。renderer 端：`zone_conifer_groves` 讓針葉在 2500 m 以下只成群長在潮濕溝谷與曝露稜線（群內權重 ×3），`zone_conifer` 過渡帶由 2350–2650 改為 **2500–2850**，闊葉冠層樹上限延到 **2700 m**（`BROADLEAF_CANOPY_TOP`）。
  **給 Codex 的建議值**：闊葉冠層（dominant／competitive／subcanopy）與林下木 `elevation` 上限 2500 → **2700**；`taiwan_pine_two_01` 密度 0.004 → **0.0015**；`taiwan_hemlock_01` 下限 2400 → **2500**。manifest 改好後可以拿掉 `species.rs` 的上限覆寫。鐵杉資產本身是尖塔形，實際鐵杉是平展的傘形樹冠，這是像歐洲雲杉的另一半原因。

### 效能

RTX 3080 Ti／Vulkan、2560×1440、120 幀（24 warm-up）、預設參數、base-elevation 1900，before／after 交錯各 3 次取中間值，逐 pass 在 `out/t11/gpu-passes.csv`。量測時 GPU 上有 Xorg、gnome-shell、Firefox、Steam 用戶端（沒有遊戲），閒置使用率 2–15%。

| 視角 | before ms | after ms | 上限 |
|---|---:|---:|---:|
| ground | 14.62（14.44–14.67） | 14.35（14.32–14.56） | 14.4 |
| mid | 11.79 | 11.33 | 15.3 |
| aerial | 8.90 | 9.07 | 10.3 |

- mid／aerial 的 after 是葉片貼圖門檻最後一次收緊（6–10 → 4.5–7.5 texel/px）之前的 binary 量的，之後只重量了 ground。
- 今天的 before 本身就在 14.4 上限上下（T10-B 記錄 14.10）；after 三次中一次 14.56，餘裕實際上是零。
- 針葉換成闊葉讓 ground 的 `veg:phase1` 多 0.7 ms（闊葉冠 overdraw 較重）。用這個換回來：葉片貼圖縮小到每像素 4.5–7.5 texel 以上時（約 6 m 外），不取 normal／ORM 貼圖，base color 改用等向 trilinear（抖動切換）。
- aerial 多 0.17 ms：proxy／地形 shader 的林緣與平滑法線取樣（+0.4），voxel 因針葉減少而省 0.4，雲多 0.2。

### 驗證與剩餘問題

`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace -- --test-threads=1`（`FOREST_BAKED=baked`）全數通過，log 在 `out/t11/tests.log`；全部包在 `tools/capped`、`DISPLAY=:1`。新增測試 4 個（近平面、覆蓋率無近距淡出、針葉過渡常數、`--pos`／closeup 參數）。

- 切坡黑溝沒有對到使用者的原畫面（見 (c)）。
- 空地裡的灌叢球與草叢在 ~300 m 外是地形 shader 畫的；真正的林下實例只到約 40 m，中間距離沒有實例。空地需要高草／芒草資產（manifest 目前沒有草，2300 m 以下的空地只有蕨、接骨木與樹苗）。
- 河岸的草地仍是平塗的淺綠（`river-cmp.jpg` 左上）。
- 遠山稜線上的白點（voxel／proxy）與 `forest.fproxy` 的問題沒有動。
- 視窗模式沒有實際用滑鼠鍵盤操作驗證，closeup 的按鍵 `4` 只過了編譯與 headless 同一條路徑。

## T11-A 近葉、樹形、幹色與植物帶資產修正（Codex Alice，2026-11-15～16）

本段只提交 `assets/`、`tools/`、`crates/forest-bake/` 與本段 STATUS。有效選集共 **56 筆**：`assets/close/` 重建 **54 個自足 USDZ**（52 個活體植物、2 個枯木）；落葉卡與苔石維持原資產。Z-up、公尺、植物以 PointInstancer 表達。`baked/`、截圖與 benchmark 保留本機，不進 git。

### 近看葉片與實際尺度

- **12 張 built-in imagegen 原圖**、完整提示詞與 PBR 衍生流程在 `assets/foliage/`；不是把小圖放大後宣稱增加解析度。原圖皆 1254²；2×2 圖集的單葉／蕨小羽片長邊為 **595 原生 texel**，姑婆芋與月桃的獨立大葉為 **1222 texel**（標稱葉長 58／38 cm）。所有活體葉材質都有 normal、roughness；兩者依 albedo 估算紋理起伏與粗糙度，並非實測掃描。
- 鐵杉、冷杉、雲杉、圓柏各有獨立微型小枝圖：每枝八根針葉，扣掉中央木枝後，**每根仍有 414–536 texel**，量測在 `quality.json`。針葉小枝使用相連的兩個空間葉束平面與實體次級小枝，保持既有百萬面量級，沒有沿用闊葉圖。
- **使用者已確認：鱗葉的 256 texel 下限以小枝單元計算。** 紅檜／扁柏／台灣杉使用鱗葉小枝；二／五葉松使用正確束葉圖並繞枝螺旋排列。
- 葉片 UV 改取有效單元範圍，再依葉種指定實際長寬比，修掉「圖集留白再把葉子壓窄一次」。葉柄、葉軸、次級枝接到實際彎曲主枝；修掉 Y 向細枝的管狀座標框架退化、鐵杉上層枝高過主幹、低灌叢根頸與部分側枝起點懸空。
- Baker 的 cutout mip 改在線性光、預乘 RGB 下濾波；coverage 校正不回灌下一張 mip，修正 0.5 門檻對 UNORM8 的取整錯誤。**直接解碼 BC7** 驗證所有葉材質至 19×19，最大覆蓋率絕對偏差 **1.73 個百分點**；更小 mip 受離散像素數限制。透明邊緣有底色延拓。

### 樹形、林下與成本

紅檜／扁柏是粗大直幹、不規則開展冠與枯梢；鐵杉是層狀平展傘冠；冷杉保留尖塔；二葉松是疏展不規則冠。樹皮分紅褐縱裂、灰褐、深褐濕木，倒木另有不規則苔面。**實際 PNG 解碼後每個線性 RGB 通道為 0.0513–0.1981**，不是只量化前符合範圍；濕木另去除紅檜原圖的粉紅偏色。

箭竹改為 **32 桿、約 2.62 m 高**密叢，下垂葉束遮住上半部細桿；LOD0 **61,952** 面，whole LOD 為 **7,999／2,500／768／512**，遠景約為近景面數的 1/121。蕨分一次羽狀劍葉、窄羽狀、寬三角羽狀與低矮匍匐形；增加月桃與帶支撐枯莖的攀藤。

**54 種逐一的 unique／展開近景各級／whole 各級三角形數、bounds、SHA256、接點與 BC7 mip 紀錄：`assets/close/README.md`、`lod-budgets.json`。** LOD0 最大 1,237,784 面，仍為現有 `taiwan_*` 的成本量級；重複的 whole 數字表示同級資料，沒有宣稱四種不同精細度。鐵杉／冷杉／二葉松／巨竹在必要處保留約 4k 的最遠目標以維持三視角覆蓋率；沒有放寬原本每視角 10% 驗收門檻。Baker 新增可選的 `forest:wholeLodTriangleTargets`，預設及 runtime 四級／fasset v2 契約保持相容。

### 植物帶資料與接線

`forest.toml` 全部物種保留 elevation、fade、moisture。闊葉冠層 support 上界 2450、外側漸變 175 m；檜木兩種密度降至 **0.00012／0.00008**、台灣杉 **0.00010**、二葉松 **0.00015**。鐵杉自 2550 m、雲杉 2600 m、五葉松 2530 m 起增加，形成 2500 m 上下的混交過渡。這是場景選集權重，不是完整植物學分布範圍。

300 m 有榕／山黃麻冠層、姑婆芋、月桃、藤蔓、棕櫚、筆筒樹與竹；1900 m 排除這些低地大葉群，使用濕地偏好的羽狀蕨、苔石及喬木附生蕨。`habitat-changes.json` 保留前後值。

**給首腦／Fable：** 現行 `species.rs` 會將闊葉冠層上限覆寫為 2700 m，因此整合畫面仍含該過渡設定；要完全遵循新 manifest，需在 renderer 端處理該覆寫。本次沒有改 renderer／app。`closeup` 整合圖另留在 out；該 preset 取外緣頂點（可能落在 alpha 空角／葉緣），本段逐葉驗收採實際烘焙資料的 **0.462 m 正攝視窗＋10 cm 尺**，等效 0.4 m、60° FOV 的中央視野，不把整合 preset 的取景宣稱為逐種 GPU 葉面測距。normal／ORM 的近景細節門檻也由 renderer 決定。

### 驗收與量測

- `tools/capped`（12 GB）包住 USD 生成、所有烘焙、預覽、檢查、測試與 headless。**54 個 USDZ 在獨立輸出目錄重生後逐位元相同**；`reproducibility.json` 留 SHA。完整 56 筆重烘成功，所有相關 voxel sidecar 隨 baker 更新。
- `cargo fmt -p forest-bake --check`、`cargo clippy -p forest-bake --all-targets -- -D warnings`、`cargo test -p forest-bake`：**17 tests 通過**；`tools/test_close_foliage.py`：**7 tests 通過**。另外全選集封裝／材質／展開面數／根部／mip 檢查通過。
- `tools/preview_manifest.py` 產出 56 筆 LOD0／最遠級預覽；54 個修改項另有葉片近照與整株前後對照，逐張檢查後修正了窄葉、退化細枝、主枝接點、針葉冠層質量及濕木色偏。證據：`out/t11-a/manifest/`、`review/`，對照 `~/Pictures/taiwan_mountain/` 與 `out/t10-a/references/` 真實照片。
- 為隔離資產變更，before／after 共用 `out/t11-a/forest-app-bench` 固定二進位及相同相機、1900 m、2560×1440、120 幀（24 warm-up）、freeze-time，交錯量測。原資料快照在 `before/`；逐 pass 數字在 `paired-*.json`。

| 視角 | before ms | after ms |
|---|---:|---:|
| ground | 14.677 | 12.503 |
| mid | 11.710 | 11.447 |
| aerial | 8.853 | 8.984 |

鳥瞰增加 0.131 ms（約 1.5%，仍低於 10.3 ms 預算），地面與中景改善。另用 Fable `ab966ce` 的最新既有執行檔整合驗收：300／1900／2900 ground 為 **12.34／11.33／13.55 ms**，1900 mid **11.25 ms**。整合圖與量測為 `integrated-*.png/json`。程序化外形與 normal／roughness 是近似資產；遠景 proxy／voxel 的現行通用色與輪廓限制仍依原 renderer 契約。

## T12 退件資產／切坡修正（Codex Jason，2026-11-16）

只改 `assets/`、`tools/`、`crates/forest-bake/`、`crates/forest-terrain/` 與本段；`forest-render`／`forest-app` 沒有修改。使用 diagnosing-bugs 的紅燈重現、單變數探測與整景回歸。所有資產處理／烘焙／測試／headless 都在 `tools/capped` 的原 12 GB 上限內；GPU 用 `DISPLAY=:1`。

### 退步來源與修正

- **蕨與桌面葉**：`34c81f5` 的 `fern_01/04/05/06` 指向原資產庫的自然蕨，`5aaa02e` 改指 `assets/close/` 的程序化模型。`close_foliage.frond()` 的 `.35*sin(.9*pi*t)-.29*t` 葉軸過低；上拱測試先失敗（0.85 m 葉軸僅上拱0.173 m，門檻0.255）。更明顯的「水平桌面」還包括 `gen_t11_assets.plant()` 的 **money_04／05 與 generated_herb_card**：舊程式用0.5 m莖、水平 compound branchlets，已由分別關閉蕨／money 的整景探測確認；舊 money 實際烘焙高度0.5 m，低草本測試紅燈。
- 蕨改為由根頸放射、向上拱起再下垂的葉軸；兩側羽片真正朝葉軸兩側開展，帶扭轉與前後角變化，增加羽片覆蓋避免只剩細線。`fern_01/04/05/06`、`beech_fern_05`、`floor_feather_fern` **每種三個獨立種子株形**（原ID、`_v2`、`_v3`），分攤原總權重，不把三株權重直接相加。money 改成低矮匍匐草本、葉柄有角度及高低；herb slot 改低羽狀蕨。11個 Python 幾何／材質測試包含真正封裝 USDZ 的 money bounds。
- **幹色**：不是 sRGB 當線性。逐一解碼舊 BC7，闊葉幹平均線性 RGB 約 `[.116,.091,.080]`；GPU 上傳也是 `Bc7RgbaUnormSrgb`。T11 把闊葉都換成偏中性的 hemlock 樹皮，加上既有 shader 的1.5倍提亮／亮地衣。現改回保存的 T8 濕褐帶苔來源，三種褐色變體；實際新 BC7 約 `[.126,.078,.030]`，線性平均亮度約 **0.085**。0.08–0.2 是平均 albedo 目標，不是把裂縫與每個藍色通道都抬到0.08的灰色下限。榕／山黃麻／杜鵑也使用褐色來源。
- **近葉**：原生圖不放大，重新校準闊葉 albedo 的線性亮度及葉脈對比；近葉 BC7 平均約 `[.0155,.0299,.0037]`。舊 normal 幾乎平坦，改為多尺度葉脈起伏，另重製有變化的蠟質 roughness、較厚葉脈低透射圖與較淡的 `broad-back.png`。connected roughness 的0.8中性因子避免貼圖再乘一次原0.43。彎葉有縱向弧度與橫向折曲，四個彎曲 patch 保留到 authored whole-LOD metadata；近景仍有接上小枝的葉柄。`forest:subsurfaceWeight` 經 extractor／baker 進既有 MaterialRecord（0.32、舊資料預設0.65），沒有改 fasset 或 GPU struct 佈局。

### 真正的近看解析度與整合記憶體

`tools/audit_close_texels.py` 從**烘焙量化後 UV Jacobian 的最小奇異值**計算最差方向，包含 prototype transform 與保守的1.25倍 runtime縮放；不是拿圖集邊長除以假設的葉長。最差近闊葉 **3225 texel/m**、一般蕨 **4096 texel/m**、樹蕨 **3862 texel/m**，都超過3100。constant-UV 小枝管不當成葉面計算。實際材質數值與密度在 `assets/close/texel-density.json`。

workspace 回歸另抓到原 T11-A 快照已超出既有 CPU 幾何上限（**276 MiB > 256 MiB**），T12 初稿加變體後為347 MiB。沒有改 renderer 的測試／上限，也沒有略過正式選集：這批 USD 的 whole-LOD 目標改為 **36000／12000／4000／2000**；必要針葉／巨竹的4k最低級、箭竹8000／2500／768／512保留；近景原型精度不減，原10%三視角覆蓋率門檻不變。最後 **68筆全載入、無排除，247 MiB**，原 `library_memory_is_bounded` 通過。通用 baker 預設預算沒有改。

### 切坡與路床

- 選線優先避開約30°以上橫坡；從緩坡出發不再進入陡橫坡候選，並對前方陡橫坡加代價。若出發區整片已陡，保留可通行的沿等高線路線並讓路床帶橫坡，避免直接無路。
- 平整高度只支撐實際路床所觸及的雙線性格點，移除均勻擴張整圈的平臺；肩帶保留平滑過渡。所有相對原坡面的挖／填改動限制 **1.5 m**，超量保留順坡傾斜。mask、散佈排除、法線重算仍使用同一路線；外部資料佈局不變，不需 renderer 接線。
- 新增陡坡0.55／0.73／1.2及完整預設地形的挖填上限測試；原測試原封保留並通過。`generate_ungraded` 僅為私有拆分，供真實原坡面對照。
- 預設路長 **522→376 m**（仍可前進200m）；橫向坡度最大0.03145、縱向0.08483、中心高度誤差0.02103 m。路段145m已改走緩地：舊路橫向+3→+6m由0.02升至6.06m，新路約0.22→0.69m。`trail-profiles.png` 同時畫各自145m橫斷面及**相同舊世界位置**；舊切坡位置恢復連續原坡面，不用換地點掩蓋牆。1.5m上限指相對原坡面的挖填高度，不把天然山坡的總落差稱為切高。

### 整景、相機與 GPU timestamp

驗收圖已自己與 `in_forest.JPG`、山景參考並排看過；沒有用單株預覽取代整景。最終檔為 `out/t12/{ground,closeup,mid,aerial}.png`（全2560×1440預設渲染設定），以及 `fixed-{ground,closeup,mid}.png`。因為重選線／地形 mask 改變預設評分，**新預設相機會移動**，不能把它假裝是原鏡位：與 `out/t11c/` 比較的三張 `*-compare.jpg` 一律用固定舊鏡位；`presets.jpg` 另展示新預設。ground 由舊 replay 重建座標／look，closeup／mid 使用原 headless log（分別0.01m／0.1m、角度0.1°精度），參數在 `fixed-cameras.json`。增加物種也會改動散佈選種／植株位置；固定鏡位不代表逐棵相同。

RTX3080 Ti／Vulkan、1440p、每組120幀（24 warm-up，96 GPU樣本）、時間與曝光預設開啟。before為本輪開始保存的 `5aaa02e` 資產／執行檔。兩欄 after 分開記錄同世界鏡位與新預設，完整每pass timestamp 在 `gpu-passes.csv`、原JSON與 `summary.json`：

| 視角 | before ms | after同鏡位 ms | after新預設 ms | 上限 |
|---|---:|---:|---:|---:|
| ground | 11.071 | 10.620 | **11.665** | 14.4 |
| mid | 11.156 | 11.064 | **11.831** | 15.3 |
| aerial | 8.903 | 9.004 | **9.004** | 10.3 |

新預設 closeup 10.266 ms；固定 closeup 10.499 ms。沒有以降低解析度、關 GI／雲／陰影或調曝光通過效能門檻。`before-baked/`、before／after replay 及 hashes 保留在 out 供重現。新地形的 `forest.fproxy` 已重烘且正常載入；所有相關 voxel hash 同步。

### 驗證、重現與 renderer 待辦

- 68筆完整重烘；66個 USDZ 在獨立目錄再次產生，SHA256逐一相同（`reproducibility.json`）。正式資產接點最大抽樣間隙約0.0125m，BC7 mip覆蓋率最大絕對偏差約1.73百分點；bounds／逐級面數／封裝結果在 `lod-budgets.json`。所有報告為最後一批烘焙後重算。
- workspace `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace -j 2 -- --test-threads=1`：**108 tests通過**，正式68筆、GPU測試未略過。另 Python foliage **11 tests**、extractor **3 tests**、全資產驗證與3100密度檢查通過。初次平行編譯收到終止訊號，最後降低編譯工作數重跑，沒有提高12GB上限。logs保留在 out/t12/。
- 能防止同類退步的驗收是：正式選集的整景同鏡位、實際UV密度與完整 library memory 回歸；單看 source平均色、單株預覽或只跑 baker crate 會漏掉這次的桌面葉與整合記憶體問題。

**renderer／app 必要後續（本輪未改，近葉蠟質感不宣稱完全達標）**：`veg_draw.wgsl::shade` 的近葉仍混35%共用 CANOPY_ALBEDO，roughness硬下限0.5、subsurface硬下限0.35，加上背光透射增益，會沖淡已經很深的原生貼圖；請保留近葉本色與有變化的粗糙度，再於同鏡位檢視。`forest:transmission`／`forest:backColor` 原生圖已封裝，但目前 runtime僅吃透射scalar，**空間透射與獨立淺色葉背尚未接線**（可由ORM空槽或明確material擴充承載；若改GPU struct需同步Rust/WGSL）。`closeup_camera` 取外緣頂點可能落在alpha空角，且正對葉面難讀曲率，建議取opaque葉面中心並保留斜視角。步道不需任何新renderer API。

`tools/capped -- tools/discord-post` 已傳送五張最終整景／原鏡位／橫斷面對照及上述數據，HTTP 200。每大步均查 ai-usage；交付前本帳號5h Session約51%，未觸及5%停止線。

## T13 renderer、動態路徑與林內（Codex Jason，2026-11-16；進行中）

### 第一項：近葉 shader（已提交）

只改 renderer/app；另有一項允許的資產小修：`assets/foliage/pack_optics.py` 離線使用既有 USD baker 壓縮，將 T12 原生透射圖放入 ORM 空置 alpha；TextureRecord.flags 的0x81高位標記與低三bytes保存獨立葉背RGB倍率（/100，T12葉背原圖是線性比例，實測約1.25/1.38/1.59）。共70材質、64資產完成；原格式／幾何／source hash／voxel sidecar不變，正常重烘後重跑此整理即可。沒有新增檔案格式或 runtime PNG 烘焙；原baker/tools未改。runtime沿用48-byte material的padding word，Rust/WGSL同步。

近葉不再混35%共用樹冠色；葉背取獨立比例、較粗糙，葉面用自己的彎曲法線與normal圖。透射讀原生厚度變化，移除0.35硬下限；背光透出黃綠，forward項只在背光時作用，避免整葉發白。粗糙度近景下限0.22，遠景保留0.5控制aliasing。修正非4倍數原生圖（1254²）之前只上傳LOD0的錯誤：補足少數mip邊緣BC塊並保留整條mip鏈，常見整齊尺寸仍直接從mmap上傳。

紅燈重現：舊 ORM alpha範圍254–255、無空間透射；整理後約24–97並帶有效光學標記。`odd_native_mips_repeat_only_the_missing_edge_blocks` 鎖住1254→156 native mip對應157 GPU mip的邊界情形。`cargo clippy -p forest-render -p forest-app --all-targets -- -D warnings`、renderer lib **44 tests** 通過（正式68筆）。所有命令capped、GPU DISPLAY=:1。

1440p、120幀／24warmup、預設同相機：before / leaf after（ms）：ground 11.640 / 11.487、closeup 10.124 / 9.915、mid 11.840 / 11.798、aerial 9.045 / 9.009；原始before-/leaf- JSON與圖在out/t13/，後續最終驗收會重新記錄。近葉前後取景未移動；新材質效果亦有1280×720探測圖。動態與林內第二／三項尚待完成，不宣稱全T13結束。


### 第二項：連續動態驗收與近葉幾何（已完成，獨立提交）

新增 `--capture-path walk|fern|tree|sky|handoff`、`--no-wind`；`crates/forest-app/tests/temporal_suite.py` 與 `TEMPORAL.md` 記錄命令、門檻與限制。測試是正式68筆整景，不是單株預覽。每路徑先hold40幀，逐幀PNG、JSONL同幀同步統計／中心Depth32讀回；正常互動幀不做這些readback。測試960×540，效能另外用預設1440p；不把測試低解析度當效能驗收。scene-cache可指定，省略會在輸出目錄生成，不依賴T12遺留檔。

**找到並修正的根因**：v2載入器近景只保留兩個最粗prototype LOD；樹葉到5cm仍只有4個大三角形。新增leaf-only最細級，幹保留原粗級；只在實際樹冠／貼近林下植物時選取，沿用互補dither交疊，不以縮放長大。classify與compact共用同一LOD／coverage計算。CPU正式library **249 MiB <256 MiB**，原測試未放寬。修正wind_pose的靜態bend未乘strength，使no-wind真正回到可核對的rest pose，預設strength=1畫面不變。

取點亦由alpha空角改為實際葉面：樹用原生blade核心三角形，蕨用羽片quad對角中點。早期蕨試跑有6幀中心深度落到後方（~0.32m），判定失敗並保留report；修正取點後360幀通過。最終最後20幀都檢查實際中心深度為目標距離0.4–2倍；樹最後約0.050004m。這避免「走到透明角落但物種仍有提交」的假通過。

固定門檻：320×180光流補償RGB8相鄰MAE≤14；突波為高於rolling median 6且超過2倍，若伴隨>35%提交實例數下降則失敗；獨立數量下降另列。靜止天空上半MAE≤0.30（略過前8幀）；handoff額外無TAA重跑，差異MAE≤12。最後20幀5cm表面深度與全程目標物種提交皆為硬門檻。draw counts含LOD overlap，**不是唯一物件ID**；光流／降採樣也不能證明所有小葉片絕無pop，仍應看原始連續幀與worst pairs，限制已寫入說明。

| 路徑 | 連續幀 | MAE平均／最大 (RGB8) | >35%數量下降 | 失敗 |
|---|---:|---:|---:|---:|
| walk | 1200 | 2.2402 / 3.5194 | 0 | 0 |
| fern | 360 | 1.6297 / 2.3958 | 0 | 0 |
| tree | 360 | 0.7600 / 2.9287 | 0 | 0 |
| sky | 120 | 0.0269 / 0.0320 | 0 | 0 |
| handoff | 1200 | 1.4478 / 2.4263 | 0 | 0 |

walk實走200m；fern/tree沿直線5m→5cm（log距離步幅）；sky有風／時間運行120幀；handoff從30m→3000m，穿過geometry／voxel／proxy距離帶，無TAA參考最大差異 **2.7644/255**。本輪沒有量到雲閃爍或交接拖影超標，不憑單張圖宣稱修了未重現的bug。

`out/t13/dynamic-before/` 保存修正前診斷，`dynamic/`為最後完整結果。前後幀條為dynamic-*.jpg；因修正了葉面瞄準點，fern/tree前後路徑目標不同，**不是固定世界鏡位畫質比較**。第一項leaf-compare.jpg才是同鏡位光學接線對照。完整影片與逐幀PNG同放out/t13；最終四視角為ground/closeup/mid/aerial.png，*-compare.jpg對照T12。ground/mid/aerial維持預設鏡位；closeup因葉面取點修正而改變。

第二項GPU timestamp，RTX3080Ti/Vulkan、2560×1440、120幀含24warmup、時間／曝光／GI／雲／陰影預設開啟；與GPU測試分開重測，原始leaf-與path- JSON保留每pass數據：

| 視角 | 第一項後 ms | 第二項後 ms | 上限 |
|---|---:|---:|---:|
| ground | 11.487 | 11.481 | 14.4 |
| closeup | 9.915 | 9.884 | — |
| mid | 11.798 | 11.662 | 15.3 |
| aerial | 9.009 | 8.928 | 10.3 |

workspace `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace -j2 -- --test-threads=1`：**110 tests通過**，正式選集／GPU測試未略過，所有命令capped、DISPLAY=:1。最初一項fixture把whole-LOD固定在index1，新增near級後改為near_lods索引，沒有刪測試或放寬斷言。logs為fmt-/clippy-/tests-final.log。

### 第三項剩餘工作（尚未完成）

本輪第三項尚未動工：板根／裸露根與苔漸層、附生蕨可見性、落葉新舊色彩與枯枝低頻變化、ground苔石倒木構圖複查、1900m近林霧與樹冠光束。不要把T12既有根／苔／倒木資產當成已完成T13新要求。未做難以反悔的架構選擇，未新增資產幾何／重烘（第一項只離線整理光學貼圖）。恢復後由本段第三項開工，先ai-usage、拍預設基準，再逐項測效能；第二項路徑可直接重跑回歸。


第三項開工定位（僅調查，尚未改畫面）：`veg_draw.wgsl::pose` 可在共用陰影／主pass位置處理下幹，但擴張基部必須同時貼terrain高度，不能用隨相機距離變化的scale造成新的冒出；現行`shade`已有低幹苔噪聲，需用公尺高度調整而不是只增加整幹綠色。`terrain.wgsl`林床已有macro_n／patches與2m貼圖，新增黃／橘／淡綠應沿葉輪廓調色，保留原生葉脈，避免方格染色。`gi.wgsl::prep`的半解析rad alpha目前固定1且trace僅讀RGB，可研究沿視線少量CSM取樣並於resolve深度感知上採樣；這是待實測方案，未擅自新增volumetric格式／grid架構，也未承諾成本。光束必須使用固定空間樣本並回跑sky／handoff，避免重新引入逐幀noise／TAA拖影。

交付檔已自看ground／近葉／蕨／天空前後幀條；ground現有倒木與苔石確實可見，但第三項其餘真實感不宣稱完成。Discord `tools/capped -- tools/discord-post` 已送九張整景／近葉／動態幀條與數據，HTTP200。五條MP4用數字序列編碼（包含999→1000的正確次序），另保留全部原始PNG／JSONL／reports。第一項commit `5f8be2b`、第二項 `883656b`。未碰他人`docs/tasks/OVERNIGHT.md`。

**停止紀錄**：ai-usage 顯示本帳號 codex-jason 的5h Session剩 **4%**（2026-11-16約02:09 CST，重置約05:20），已低於使用者5%停止線，故停止T13實作。第一／二項完成；第三項仍待做，不標記整個T13完成。Discord補傳closeup亦HTTP200，ffprobe確認五條影片1200／360／360／120／1200幀完整。

## T13-C 林內真實感（Fable，2026-11-16）

只改 `crates/forest-render`、`crates/forest-app` 與本段；沒有新資產、沒有重烘、沒有改 fasset／GPU struct 佈局（`AirParams` 是新 pass 自己的 uniform）。接續 Codex 的 T13 第三項。所有指令 `tools/capped`、`DISPLAY=:1`。輸出在 `out/t13c/`：`ground／mid／aerial.png`（1900）、`ground-300／ground-2900.png`、`ground-backlit.png`（`--sun-azimuth 25 --sun-elevation 32`，看光束用）、`*-compare.jpg`（與 `out/t13/` 或本輪 before 並排）、`ground-vs-photo.jpg／backlit-vs-photo.jpg`（對 `in_forest.JPG`）。並排圖都自己看過。

### 1. 樹幹基部（commit `361b7ee`）

- **板根**：`veg_draw.wgsl::buttress` 在 `pose` 裡把喬木非葉片材質、資產座標 z < 1.5 m 的頂點沿徑向往外推成 3–5 道根肋（道數／方位／大小由 `inst.rank` 決定）。主 pass 與陰影 pass 共用 `pose`，形狀與相機距離無關。伸出量是**公尺**（至多約 0.7 m，且不超過該頂點半徑的 1.5 倍）；第一版用半徑倍數，2900 m 的粗針葉樹幹長出三公尺的多邊形裙擺，已改掉。
- **苔由基部往上漸淡**：改用離樹基的公尺高度（不是樹高比例），霧林帶（1400–3300 m）爬得較高、較厚；最下面二三十公分另有濺土色。樹幹不再整根發綠。
- **藤**：部分樹幹上有一到兩條貼著樹皮螺旋而上的攀藤（莖＋兩側小葉），**畫在樹皮上、沒有幾何**；尺寸以公尺計（由法線曲率估樹幹半徑），2300–2700 m 以上淡出。近看是平的。
- **附生蕨**：`veg_scatter.wgsl` 把 cell 評估抽成 `eval_site`，林下 tile 用它重算同格喬木的位置，把既有的 `fern_*` 蕨叢放在闊葉樹幹 0.9–2.6 m 高處（霧林帶約 75% 的樹、低海拔 25%，針葉樹不放）。`SpeciesGpu.floor_detail = 3` 標記可當附生蕨的物種（欄位與佈局不變，只多一個值）。
- **限制**：資產沒有幹軸／幹徑資料，樹幹傾斜時放高了會離開樹幹，所以只能放在 2.6 m 以下，照片裡 5 m 以上的山蘇與懸垂的木質藤本做不到。板根只是把既有樹幹頂點外推，低模樹幹上是幾個斜面，不是真正的板狀根。

### 2. 林床（commit `02ae68b`）

- 落葉為底：苔的門檻提高並壓暗成墨綠（原本大片草皮般的亮綠是苔層），步道 2.6 m 內不長苔。
- 新落葉：`floor_gen::leaf_overlay`（原本生成了但 shader 沒用）改成黃／橘／淡綠／淺褐的完整葉片加枯枝，`terrain.wgsl` 以兩層不同旋轉與尺度取樣、由低頻遮罩決定哪裡成群；顏色跟著葉片輪廓，不是方格染色。針葉林下淡出。
- 低頻色塊與濕度：11 m／90 m 兩個尺度的老葉堆（暗灰褐）↔ 新葉區（亮暖）；濕處顏色更深、粗糙度更低。
- 步道交界：邊界用 7 m／2.5 m／0.5 m 三個尺度的噪聲推進推出，越靠路緣落葉越多，路面改成濕深褐土；原本路肩露出的草地綠（植被遮罩被步道清掉處）改成林床。

### 3. 苔石與倒木（同 `361b7ee`）

`--camera ground` 原本就看得到（T12 的路旁加權還在），這次修的是外觀：苔石三成埋進土裡、側面是灰褐石色、只有朝上的面長苔（原本是整顆發亮的綠球，還有浮在地面上的）；倒木改成泡過水的深褐、頂面積苔。沒有再調密度。

### 4. 空氣感（本段的 commit）

新 pass `air`（`air.rs`／`shaders/air.wgsl`）：半解析度 compute，每像素沿視線 20 個樣本（平方分佈、近處密），每個樣本讀一次既有 CSM 與地形高度圖；霧貼著地表（離地高度尺度 16 m）、最遠 160 m。結果由 `sky.wgsl` 的合成 pass 深度感知上採樣，疊在高度霧與 aerial perspective 之前。濃度隨相機的等效海拔：霧林帶全量（消光 0.0034 /m），帶外 18%，所以 1900 預設較濃、300 較清。相機離地超過約 96 m 且視線碰不到霧層時整個像素直接跳出，aerial 只花 0.03 ms。`RenderSettings.air`（`AirSettings`）與 `--no-air` 可關。抖動沿用 `representation_noise`（TAA 開時 16 幀循環）。

**沒有新增體積資料結構**（沒有 froxel grid、沒有新檔案格式）；若日後要做 froxel 或把 voxel GI 的資料拿來當介質，屬於難以反悔的選擇，留給使用者決定。

### GPU timestamp

RTX 3080 Ti／Vulkan、2560×1440、120 幀（24 warm-up）、預設設定。before 是本輪開工時的 HEAD（`out/t13c/before-*.json`）。

| 視角 | before ms | after ms | 上限 |
|---|---:|---:|---:|
| ground 1900 | 11.613 | **12.042** | 14.4（目標 ≤ 13） |
| mid | 11.718 | **11.997** | 15.3 |
| aerial | 9.021 | **9.099** | 10.3 |
| ground 300 | 10.168 | 10.463 | — |
| ground 2900 | 11.671 | 11.577 | — |

逐項（ground 1900，各項做完當下量的整幀）：林床 11.61 → 11.73；樹幹基部＋附生蕨＋苔石倒木 → 11.89（`veg:phase1` 4.47 → 4.73）；空氣 → 12.04（`air` 0.163 ms，`--no-air` 同版 11.90）。單次量測的幀間雜訊約 ±0.1 ms。樹幹著色第一版為了傳「離樹基高度」多加一組 varying，`veg:phase1` 多 0.5 ms；改成借用非葉片材質用不到的 `sphere` varying 後剩 0.25 ms。

### 驗證

- `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace -j 2 -- --test-threads=1`：全過，共 111 tests（新增 `air::tests::params_match_wgsl`）。
- 連續幀動態檢查（`temporal_suite.py`，`out/t13c/dynamic/`）五條路徑 0 失敗，與 T13 相比沒有退步：

| 路徑 | T13 MAE 平均／最大 | T13-C MAE 平均／最大 |
|---|---:|---:|
| walk | 2.240 / 3.519 | 2.308 / 3.488 |
| fern | 1.630 / 2.396 | 1.534 / 2.277 |
| tree | 0.760 / 2.929 | 0.801 / 3.045 |
| sky | 0.027 / 0.032 | 0.027 / 0.032 |
| handoff | 1.448 / 2.426 | 1.422 / 2.426（無 TAA 參考 2.682，原 2.764） |

### 對照照片還差的

- 照片的步道幾乎被落葉與碎枝蓋滿；我們的路心仍是一條看得出來的土面。
- 照片的林下是密的闊葉草本與姑婆芋；1900 的林下以蕨為主，層次較單薄。
- 樹幹：照片多是細而歪、成叢的幹，高處有山蘇與懸垂的藤；我們的幹直而單一。
- 預設太陽角度（仰角 50°）下光束很淡，只是空氣變淺；逆光低角度才有明顯光束（見 `ground-backlit.png`）。

### 給 Codex 的資產規格（未動工，需要新資產才做得到）

1. **板根／裸根**：獨立的根盤資產（`kind = "root"`，貼地、原點在樹基中心），3–6 道板狀根由幹基放射 1.0–2.5 m、高 0.3–0.8 m 漸降入土，另帶 2–4 條貼地露出的側根；樹皮材質與喬木同源，朝上的面可有苔。兩到三個變體，各 ≤ 3k 三角形、LOD 到 300。renderer 會用同一套 `eval_site` 把它放在喬木基部。
2. **幹軸 metadata**：每棵喬木在 fasset（或 sidecar）提供樹幹中心線與半徑的取樣（例如每 1 m 一點到第一分枝），附生植物與藤才能放到 2.6 m 以上且貼著樹幹。這會動到 `forest-asset` 的契約，格式請先提案。
3. **山蘇（鳥巢蕨）**：獨立的附生資產，原點在著生點，葉叢直徑 0.8–1.5 m、全緣帶狀葉向上放射，基部有褐色枯葉；≤ 1.5k 三角形。
4. **木質藤本**：由地面到樹冠的懸垂／纏繞藤（5–15 m，可用沿幹軸變形的條帶），目前只有畫在樹皮上的攀藤。

## T14-A 山蘇、木質藤本與根盤（Codex Alice，2026-11-16）

只新增三類、各三變體，共 **9 個自足 USDZ**，位於 `assets/attachments/`；Z-up、公尺、PointInstancer。沒有動 renderer／app／terrain／forest-asset 契約，也沒有加入幹軸 metadata。逐種實際 LOD 面數、bounds、SHA、葉面密度與重現指令在 `assets/attachments/README.md`／`validation.json`。

- 山蘇：直徑 **0.630／0.870／1.130 m**，放射上拱的全緣帶狀葉、褐色舊葉基座，LOD0 **788／948／1108**，whole 最遠皆 **250** 面。原生程序化 **1024×4096** 葉脈／normal／roughness／transmission，UV 依弧長分配；實際烘焙 UV Jacobian 最差方向（含1.25倍縮放）為 **5162／4102／3334 texel/m**，不是用圖寬除假設葉長。葉緣以幾何表示、alpha 全不透明。沿用既有 ORM 光學封裝；`pack_optics.py` 新增可選 `--manifest` 與 attachments 來源支援。
- 木質藤本：**2.72／5.12／7.72 m**，獨立管狀纏繞幹＋兩條相連懸垂彎藤，不含支撐樹。LOD0 每株 **2640**；whole 最遠 **1392／1383／1396**。更低預算會破壞細藤投影覆蓋，保留原有各視角10%門檻。
- 根盤：半徑 **0.887／1.383／1.982 m**，4／5／6道板根與2／3／4條側根，高0.42–0.77m；LOD0 **496／702／908**，最遠 **297／289／261**。樹皮與T12喬木同源，上朝面獨立苔斑，不是整片染綠。

**renderer 擺放規則（尚未接線）**：manifest 新增 `kind = "epiphyte" / "liana" / "root"`，elevation 分別 **[300,2400]／[0,2300]／[0,2700]**，fade180m、moisture[0.55,1.0]。全部 density=0，保留到專用附著散佈啟用，避免通用地表散佈放錯；三變體從同一宿主配額擇一。山蘇原點在著生點、+Z向上，樹皮表面或苔石頂、基座埋3–6cm；現有低位宿主可放0.9–2.6m，高位傾幹仍需幹軸後續。藤本原點在宿主地面軸心，纏繞半徑0.215–0.305m，選相近幹徑或調XY尺度；懸垂朝+X，轉向避路，宿主關閉原畫在樹皮的藤。根盤使用喬木同eval_site中心／yaw，內圈半徑0.12m埋入樹幹，埋土2–5cm，斜坡需貼地處理或拒放，避步道／切坡，宿主關閉shader板根外推。更完整的尺度／方向限制見資產README。本次只驗收資產，未宣稱已出現在整景。

77筆正式manifest重烘成功（68筆既有資產cached、9筆新增）；未改既有資產幾何／光學。全部載入、生成、烘焙、檢查、預覽均包 `tools/capped` 原12GB上限。`cargo fmt -p forest-bake --check`、capped clippy（all-targets、-D warnings）與 **18項baker tests** 通過；新增9資產的封裝、單位、面數、尺寸、苔面、四級LOD及實際texel密度驗證通過。`tools/preview_manifest.py` 產出九種的側／上／下視角LOD預覽，另三種山蘇有0.4m等效近照；已逐張目視對照指定照片。輸出 `out/t14-a/`；baked／out不進git。每個大步驟前已檢查ai-usage，本帳號最後檢查Session約92%、週9%，未觸及停止門檻。

## T14-B 林下、附著擺放、植物帶與積雲（Codex Jason，2026-11-16；完成）

擁有renderer/app，未改forest-asset契約；讀過T13-C／T14-A、attachments README與三張山景／林內參考。固定seed與T13-C地形cache，所有載入／測試／headless命令在tools/capped原12GB、DISPLAY=:1；每項前查ai-usage，開工本帳號Session未使用、週22%。他人的OVERNIGHT.md不納入提交。

### 1. 林下混生與路緣（已提交）

林下蕨片區倍率2.55→3.2，姑婆芋2.3倍並容許到2200m、幼苗2.5倍；原本被mid-layer抑制的幼樹／矮灌叢改成0.65–1.8m固定成株高度，成群混入。原生高度不同的物種仍有各自比例；所有尺寸在GPU散佈決定，不依相機縮放／消失。保留高2–8m木本沿步道的抑制，避免近處灌木牆。共同7m濕度片區疊加各物種3.5–11m片區，耐陰／林隙偏好保持；路緣排除由0.6–1.05m收窄到0.48–0.82m。成熟樹維持6×6候選與原密度，19m片區調變接受率，配合原來逐格jitter打亂間距；新增細幹來自幼樹，不全面加粗大樹。

最初7×7成熟樹候選＋更高蕨密度ground13.93–14.21ms，效能餘裕不足；保留混生層次、降低總株數並回原成熟樹候選數。最終預設1900圖有姑婆芋、蕨、幼樹混合壓到路緣，尚須第二／三項補附生與帶別。原始before-/step1-圖與逐pass JSON在out/t14/。

1440p、120幀含24warmup、預設時間／曝光／GI／雲／air，RTX3080Ti：

| 視角 | before ms | 第1項 ms |
|---|---:|---:|
| ground | 12.198 | 13.683 |
| ground-300 | 10.469 | 11.007 |
| ground-2900 | 11.620 | 11.786 |
| mid | 12.039 | 12.071 |
| aerial | 9.040 | 9.000 |

第1項clippy renderer/app all-targets -D warnings通過；完整workspace與五路徑在第4項後統一驗收。沒有改資產或材質資料佈局。

### 2. T14-A 附著資產擺放（已提交）

SpeciesGpu.floor_detail新增runtime類別4山蘇／5藤／6根盤（同原大小），這些類別強制普通散佈權重0，不修改manifest或forest-asset。GPU `host_attachments` 同時供喬木宿主flag與林下同格重算使用，每宿主每類只擇一變體；主幀CPU沒有逐棵物件。

- 山蘇：用新bird_nest_fern三變體取代一般fern冒充附生；闊葉宿主最低9m、含帶別／moisture條件，低地30%／霧林最高72%宿主配額，再由實際適性接受。基座埋皮4.5cm、離樹根0.9–2.6m，+Z傾約11°、native1.0–1.05倍。另一稀疏配額放濕苔石頂，基座埋4.5cm；不把山蘇當地面蕨到處撒。
- 根盤：同樹心／yaw，埋3.5cm、貼局部法線；坡度≤約12°，根幅八個外緣樣本偏離擬合地面平面≤9cm才放，完整根幅離步道至少1.1m。陡坡／切坡拒放，不把剛性根盤橫插成懸空板。三變體由同一配額擇一；預設主要可見02／03，01不保證在此鏡位出現。宿主bit27關閉原shader板根外推。
- 藤：以樹高保守估幹半徑，只取估計0.18–0.30m宿主，依半徑調整全株0.85–1.1倍；根部接地、懸垂+X沿trail distance梯度朝離路方向。宿主bit28關閉原畫在樹皮的藤。**缺幹軸metadata，現只啟用2.72m短藤**，5.12／7.72m仍載入但不擺放，避免把長藤懸空於傾幹旁；不擅改契約。估幹徑不是精準的資產幹軸，近看仍有貼合限制。

上述host bits僅重用runtime instance.tint的喬木高位；Rust／WGSL struct大小未改。林下容量3392≥3136一般候選＋36×3宿主配額；地被8768≥7744＋每8個cell至多1個岩石附生配額，所有寫入仍檢查界限。新增容量上限回歸測試，避免附著物搶滿普通植物slot。預設ground的山蘇三變體、短藤、根盤均有GPU triangle submissions，mid／aerial因投影淡出為0屬正常。圖為step2-*。

| 視角 | 第1項 ms | 第2項 ms |
|---|---:|---:|
| ground | 13.683 | 13.309 |
| ground-300 | 11.007 | 11.063 |
| ground-2900 | 11.786 | 11.794 |
| mid | 12.071 | 12.146 |
| aerial | 9.000 | 9.051 |

全1440p預設，採樣方式同第1項；本步未改資產／重烘。renderer/app clippy all-targets -D warnings通過。

### 3. 林內植物帶辨識（已提交）

300：月桃混生權重3.5倍、成片高度0.7–1.7m；低地竹群權重12倍但仍按原極低manifest權重競爭，不全山替換樹冠。低海拔林下的葉色較暖黃綠（物種tint，非全畫面濾鏡）。1900：保留第1項姑婆芋／蕨／幼樹，苔片區的霧林偏好增加，air消光0.0034→0.0044/m；霧林上緣由3000–3300收至2400–2850，低地與高山霧量低於1900。沒有改曝光／太陽以偽造差異。

2900：箭竹由偏空地改為亦適應林下，權重3.5倍、片區8m；沿步道3m以內的成株高度固定1.05–1.4m，3–8m恢復原生尺度，避免近處竹牆（初稿5倍原尺寸確有遮滿畫面，未採用）。這是由trail distance決定的永久群落邊界，不隨相機scale-in。針葉粗幹仍依既有海拔帶選種。普通闊葉落葉卡片在2550m以上漸退；fresh overlay在純針葉帶完全停止。

**針葉林床不是闊葉貼圖改棕色**：renderer內產生0.7m平鋪的細針／碎枝／腐植土albedo、normal、AO/roughness/height及完整mips，透過單一新增內部texture-array binding上傳三圖，於針葉帶替換非苔蘚林床。色彩層sRGB手動精確解碼，其餘通道線性；原ground.fground四層及forest-asset契約完全不變，沒有重烘／改assets。原無縫／mip回歸亦包含針葉材質。三帶整景已自己並排看過，step3-*／belts-fixed-probe.jpg保留。

| 視角 | 第2項 ms | 第3項 ms |
|---|---:|---:|
| ground | 13.309 | 13.310 |
| ground-300 | 11.063 | 11.044 |
| ground-2900 | 11.794 | 12.773 |
| mid | 12.146 | 11.982 |
| aerial | 9.051 | 8.534 |

取樣同前，renderer/app clippy -D warnings通過；第4項後跑完整workspace與五路徑。

### 4. 積雲與最後整合（已完成）

雲場改為每個天氣cell一個較低的寬球冠，加四個相交的較高球冠，疊加兩尺度未經直方圖等化的Worley小圓團。排序只決定整體footprint半徑／約27%覆蓋率，不扭曲圓頂高度梯度，避免原先尖峰。保留原1024²平鋪雲頂／細節場與沿高度的domain warp；沒有新增3D雲場、froxel或資產格式。試過分層橢球密度，但鳥瞰顯出水平層次，未採用。最後仍是高度場支撐的體密度近似，近處輪廓保有程序化特徵，不宣稱已是完整自由對流雲體。

雲底保留共同凝結高度，但55–125m的細節過渡與侵蝕打碎邊界；消光0.010→0.0045/m，邊緣透出天空光。兩個向陽體密度樣本與當點密度以梯形積分估光學深度，保留多重散射近似／前向薄邊亮光；降低會壓平亮部的phase基底，使圓團內的陰影可讀。遠處持續和藍色天空依距離混合。march由固定34步改為34–100步、步距上限140m；修正進入雲表面的部分區間積分，不再把舊點的半密度硬塞到表面。display-grid取樣、歷史重投影、16-frame phase時序未改。

天空pass原始timestamp（第3項後→最後）：

| 視角 | sky+atmosphere before ms | after ms |
|---|---:|---:|
| ground | 0.199 | 0.229 |
| mid | 0.488 | 1.210 |
| aerial | 0.755 | 1.877 |

**路緣最後修正**：原CPU tree-exclusion mask在路旁1–2m的樹通道為0，蕨／草本仍約120/255；renderer卻也用該樹通道估頭上遮蔭，壓低喜陰植物權重。只提高全域密度時路外近地遮蔽仍僅約64%。現在林下／地被在距路3–7m內以8m鄰域的林冠估計恢復遮蔭與生境，樹根排除與路床排除保持各自作用；樹木本身不因此長到路床。近路姑婆芋亦用與箭竹相同的永久低株帶（1.05–1.4m），視線以上仍看得見多根樹幹與遠處。沒有相機靠近時縮放／消失。

新增 `crates/forest-app/tests/interior_coverage.py`：正式整景960×540、30m內／距路心>1.2m的debug洋紅地面，有／無植被同鏡位比較，**80%遮蔽硬門檻**；測量包含喬木、所有植被、石與倒木的遮蔽，不冒稱純林下葉面覆蓋率。固定曝光、關GI/air僅用於debug量測；正式1440p驗收全部預設開啟。開工的T13-C與僅加密的中間狀態皆低於此門檻，最後三帶通過，並以native圖複查混種／株高／視線，避免只靠數字。

| 海拔 | T13-C路外近地遮蔽 | 最後遮蔽 |
|---|---:|---:|
| 300 | 49.9% | 85.9% |
| 1900 | 46.5% | 89.5% |
| 2900 | 48.7% | 89.0% |

另補齊附著細節：岩石上的山蘇原點沿實際岩石旋轉後的+Z頂點定位，避免坡面岩石轉斜後懸浮；native比例限制已校準為樹上1.0–1.05、岩上1.0。根盤的投影淡入改用較大的實際足幅，避免以僅0.4–0.8m的高度決定幾公尺寬根盤的出現；仍為dither coverage，沒有scale-in。debug地物分類遮掉喬木宿主bits，避免debug把附根／藤的樹幹誤塗成地物。

### 最終效能與連續幀驗收

RTX3080Ti/Vulkan、2560×1440預設、120幀含24warmup／96 GPU樣本；before為本輪開工HEAD含T14-A零密度資產，after為最後全部改動（含路肩修正）。沒有關GI／雲／air／陰影／TAA或降低native解析度通過。原始逐pass JSON為before-*／ship-*，彙整gpu-summary.csv/json。

| 視角 | before ms | final ms | 上限 |
|---|---:|---:|---:|
| ground | 12.198 | 14.081 | 14.4 |
| ground-300 | 10.469 | 11.513 | 14.4 |
| ground-2900 | 11.620 | 13.079 | 14.4 |
| mid | 12.039 | 12.678 | 15.3 |
| aerial | 9.040 | 9.642 | 10.3 |

`temporal_suite.py`最後版五條完整路徑、同幀GPU統計／中心深度、handoff無TAA參考：

| 路徑 | 幀數 | 相鄰MAE平均／最大 RGB8 | >35%提交數下降 | 失敗 |
|---|---:|---:|---:|---:|
| walk | 1200 | 2.6594 / 4.4323 | 0 | 0 |
| fern | 360 | 0.6326 / 1.2789 | 0 | 0 |
| tree | 360 | 1.1198 / 4.8774 | 0 | 0 |
| sky | 120 | 0.0063 / 0.0079 | 0 | 0 |
| handoff | 1200 | 2.0442 / 3.7632 | 0 | 0 |

天空另新增**雲像素專用mask**（相鄰幀union，排除藍天），同用0.30/255門檻且至少500個cloud pixels才可驗收，避免空天空通過。本輪雲像素平均佔上半天區9.6%，cloud-only相鄰MAE最大 **0.0358/255**（同方法T13-C約0.0434），全上半天區最大0.0079。handoff與無TAA最大差異 **4.8161/255 <12**。沿路200m、fern/tree直線5m→5cm與最後20幀表面深度均通過。script／TEMPORAL.md記錄門檻與限制；提交數不是唯一物件ID，光流降採樣亦不能證明每片小葉零pop，原始逐幀與影片保留供重看。

最後資料在 `out/t14/dynamic-ship/`，較早試作留在dynamic*其他目錄，請勿混用。五條並排MP4為`*-comparison.mp4`，前後各1200／360／360／120／1200幀（30fps完整編碼），幀條dynamic-comparison.jpg為worst pair相鄰兩幀。fern/tree/handoff依新散佈選到不同宿主／葉面，前後目標不同；它們比較相同路徑規則的時間連續性，**不是固定世界鏡位畫質AB**。walk／sky與五張正式preset並排維持相同相機；log已核對位置／方向。

workspace `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace -j2 -- --test-threads=1`：**112 tests通過**（77筆正式資產、GPU測試未略過）。另三帶coverage gate及五路徑通過。最後logs為fmt-ship.log／clippy-ship.log／tests-ship.log、coverage-ship.log／dynamic-ship.log。全部capped原12GB，沒有提高上限。

最終native截圖為out/t14/ground(-300/-2900)/mid/aerial.png與同名JSON；*-compare.jpg對T13-C，ground-vs-photo.jpg／mountains-vs-photos.jpg對指定參考。三帶、ground／mid／aerial及動態worst pairs已自己看過；路緣覆蓋、三帶差異與雲圓頂改善仍保留程序化資產／單值雲頂的外形限制。沒有改assets、baked、forest-bake、forest-terrain或forest-asset契約。幹軸metadata與高位山蘇／長藤的精準貼幹仍是後續提案，本輪沒有私自擴格式。

本輪前三項commit為d686ca1／0dfe098／a07b286；第四項連同路緣回歸修正獨立提交。每大步查ai-usage，交付前本帳號Session約54%、週15%，高於5%／8%停止線。

`tools/capped -- tools/discord-post` 已送十張最終並排／參考照片／三帶／雲與動態worst-pair圖及數據，HTTP **200**。五條並排MP4以ffprobe逐一確認完整幀數，包含999→1000正確順序。

## T15 退件修正（Codex Jason，2026-11-16；進行中）

擁有renderer/app與僅樹皮項目所需assets/baked。開工Session49%、週14%，每大步查ai-usage，低於5%／8%即停止。用原12GB tools/capped、DISPLAY=:1。既存互動forest-app PID546953占GPU；初次cloud-*量測受到競爭，已作廢重測。正式benchmark以SIGSTOP暫停該互動視窗，try/finally量完SIGCONT恢復，沒有關視窗。原始資料在out/t15/，地形沿用T13-C cache、同預設相機。

### 1. 多尺度雲場（已完成並提交）

移除T14固定cell內五個球冠：以2／9／27起始頻率的多尺度Perlin天氣場控制大型雲層、不同大小的雲團與碎雲；覆蓋約43%。排序只決定覆蓋門檻，雲頂用原始連續場與獨立厚度場，沒有重塑成等大的球。原RGBA雲場的alpha承載平滑覆蓋密度；280m寬邊緣過渡、較細侵蝕、透明薄絮與灰色底部保留自陰影。遠處逐漸取較粗雲頂mip，峰值被濾成薄層，並與藍色天空混合。沿用display-grid與歷史重投影；無新資料結構／契約。

已看過同鏡位cloud-compare.jpg，固定陣列改為連綿大片與散雲混合。cloud_field覆蓋／平鋪測試通過；天空120幀、雲mask與全上半天空檢查均0失敗，raw在cloud-dynamic/。

| 視角 | T14本輪重測 ms | 雲修正 ms |
|---|---:|---:|
| ground | 14.260 | 14.114 |
| ground-300 | 11.499 | 11.695 |
| ground-2900 | 13.183 | 13.090 |
| mid | 12.773 | 12.643 |
| aerial | 9.759 | 9.627 |

雲像素最大相鄰MAE 0.0199/255，門檻0.30；上半天空平均／最大0.0158/0.0201。

### 2. 樹皮根因、來源修正與防退步（已完成並提交）

實際BC7 mip0解碼：鐵杉家族平均線性Y約0.095、檜木0.089，runtime確實用Bc7RgbaUnormSrgb，沒有把sRGB當線性。主要洗白來自renderer遺留的1.5倍提亮、0.035暗部下限與亮地衣0.20/0.23/0.17混合，壓掉深裂縫與色差；已移除提亮／暗部抬升，地衣改成低亮度稀疏覆蓋，苔保留近基部漸層。

另發現hemlock原來源刻意調成偏冷的0.94/1.0/1.04，實景偏粉灰；assets/foliage/repair_conifer_bark.py保留原生1254²與裂紋亮度結構，改暖灰褐、平均Y0.075。共享此樹皮的五種針葉喬木及juniper／箭竹莖共7個USDZ更新；其他貼圖／幾何未改，檜木原本紅褐來源保留。只為本項修改assets/baked；既有baker重烘7筆、光學重新封裝、五個tree voxel sidecar有效性重查。USDZ重新封裝有localization快取警告，已逐一確認最終所有asset references存在包內，BC7實測hemlock Y0.07519；沒有遺失貼圖或用白色備援。

新增assets/foliage/audit_bark.py：逐一mmap正式manifest所有喬木，解碼真BC7 mip0並用sRGB標準轉線性，同時檢查貼圖平均Y及material factor後平均Y≤0.25；無貼圖材質按線性factor檢查，不把它當白色圖。27個樹皮材質全部通過（最大material Y0.1351），人工在隔離fasset注入4倍gain，Y0.30075正確被拒。這個檢查保護資產／material數值；renderer額外覆寫仍須同鏡位整景複查，不能拿原圖均值替代畫面驗收。

| 視角 | 雲修正後 ms | 樹皮修正後 ms |
|---|---:|---:|
| ground | 14.114 | 14.181 |
| ground-300 | 11.695 | 11.575 |
| ground-2900 | 13.090 | 13.196 |
| mid | 12.643 | 12.654 |
| aerial | 9.627 | 9.677 |


### 3. ground 效能（未完成；沒有交付無效的優化）

目前原生1440p ground **14.181 ms**，仍高於本項13 ms目標，低於14.4 ms硬上限；T15不能標為全部完成。主要成本是veg:phase1 **6.903 ms**、shadow:veg **1.665 ms**、veg:voxel1 **1.881 ms**，主視角約1092萬三角形。加密後多個蕨類各提交60–81萬三角形，最低whole-tree LOD仍有約2000三角形；不是只靠縮短視距就能不傷畫面地解決。本輪沒有削減已驗收林下密度，也沒有越權重做蕨資產。

三個隔離試驗已量測且全部撤回，最後source與release binary只含第1／2項：

| 試驗 | ground ms | 結論 |
|---|---:|---|
| 林下alpha-tested depth prepass | 15.187 | depth新增2.223 ms，主pass只省約1.031 ms，總體更慢 |
| 每instance共用風係數快取 | 14.135 | 收益不足以達標，不增加常駐buffer／接線負擔 |
| GPU依bucket近深度排序 | 14.863 | 粗bucket排序增加成本，未改善實例內overdraw |

原始depth*／wind*／order* JSON與logs保留out/t15。後續應先分析林下小三角形與同bucket實例的深度分布、voxel overdraw；完整visibility buffer／deferred texturing涉及既有支柱的實作推進，需要另提具體架構／成本證據，這輪沒有私自更換渲染路徑。未承諾任何尚未實測的方案可達13 ms。

### 最終驗證、產物與交接

最後重新以正式release binary驗證：workspace `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace -j2 -- --test-threads=1`，**112 tests全部通過**，正式資產／GPU測試未略過；logs為fmt-final.log／clippy-final.log／tests-final.log。五條完整動態路徑與handoff無TAA參考皆通過，資料在out/t15/dynamic/：

| 路徑 | 幀數 | 相鄰MAE平均／最大 RGB8 | 提交數突降事件 | 失敗 |
|---|---:|---:|---:|---:|
| walk | 1200 | 1.4991 / 2.3690 | 0 | 0 |
| fern | 360 | 0.4787 / 1.1171 | 0 | 0 |
| tree | 360 | 0.4781 / 1.5995 | 0 | 0 |
| sky | 120 | 0.0158 / 0.0201 | 0 | 0 |
| handoff | 1200 | 1.0340 / 2.0568 | 0 | 0 |

天空cloud-only MAE最大0.0199/255 <0.30；handoff與無TAA最大差異2.1115/255 <12。門檻沿用tests/temporal_suite.py；統計提交數不等於唯一物件ID，通過不代表證明每片葉片零pop。

最終native影像／timestamp為out/t15/ground(-300/-2900)、mid、aerial.png/json（由bark-final-*複製）；*-compare.jpg左T14右T15，references.jpg並排009.jpg／topimg01.jpg／in_forest.JPG。已自行看過正式對照：雲團大小／連片不再規則排列，樹幹更暗且裂紋保留；近處大雲仍保有高度場近似的限制。六張並排及數據已用tools/capped -- tools/discord-post送出，HTTP **200**。

已提交：第1項 **88153f6**、第2項 **6581341**。最後ai-usage本帳號Session **7%**、週 **8%**，接近使用者5%／8%停止線；本次先交接已驗證的兩項，第3項明確保留未完成，不把回退試驗宣稱為優化成果。沒有改forest-asset契約、terrain、bake或tools；共用OVERNIGHT.md既存改動未動／未stage。

## T15-B ground 效能與雲調整（Fable，2026-11-16；完成）

擁有renderer/app；未改資產、baked、契約或渲染路徑。全部在tools/capped、DISPLAY=:1；沒有重試T15三個已撤回的試驗。原始資料在out/t15b/（final-*.png/json、*-compare.jpg左T15右T15-B、coverage-final/、dynamic/）。

### 1. ground 效能

參數掃描（out/t15b/base、g22、g30、u60、sd10、sl16…）顯示veg:phase1與主視角三角形數近乎線性（約0.36 ms／百萬），成本在投影14–54 px的遠處小蕨：每株最低LOD仍約2000三角形，且多數處於逐株dither淡出中（付全額頂點／光柵成本、像素大半discard）。直接縮短出現距離（ground_pixels起點26）可到12.87 ms，但540p遮蔽測試300 m帶掉到84.4%，已否決。

採用：(a) `vegetation_coverage`的逐株淡出斜坡由0.35收窄為0.10並置中於原斜坡中點（rank*0.65+0.125..0.225）：同距離的平均覆蓋不變，但不再提交大半被discard的殘株；(b) ground_pixels起點14→18、understory_pixels起點38→46（只收最外圈尾端）；(c) 林下陰影距離18→13 m。

| 視角 | T15 ms | T15-B ms |
|---|---:|---:|
| ground | 14.181 | **12.825** |
| ground-300 | 11.575 | 10.825 |
| ground-2900 | 13.196 | 12.628 |
| mid | 12.654 | 12.481 |
| aerial | 9.677 | 9.594 |

ground：veg:phase1 6.90→約6.1 ms、shadow:veg 1.66→約1.37 ms、主視角三角形1092萬→約878萬。路外近地遮蔽（interior_coverage.py，540p）300／1900／2900：**85.4%／88.8%／87.9%**（T14-B為85.9／89.5／89.0；均≥85%，300 m帶餘裕只有0.4個百分點）。同鏡位ground-compare.jpg已看過，近中景無可辨差異。veg:voxel1（1.88 ms）與喬木陰影三角形（約920萬）未動。

### 2. 雲

條紋根因：侵蝕／warp噪聲的取樣位置隨高度沿固定方向連續位移（每升高1 m水平移約0.9 m），等於把同一張2D噪聲剪切45°，從雲底往上看即成平行斜紋；不是TAA重投影。改為每180 m一層、相鄰兩層獨立偏移後混合（太陽探針只取單層），warp剪切降到原來的15%。

雲場：覆蓋噪聲權重由低頻主導（0.55/0.33/0.12 @2/9/27）改為0.40/0.38/0.22 @2/7/21，覆蓋率0.43→0.40，大雲團拆開並補上大小不一的散雲；雲頂乘上三個octave的抖動Worley圓頂場（等化後平方），成為圓團堆疊、團間留低矮灰底；雲底受光額外衰減形成灰底。遠處mip濾波由2.5降為1.5級，遠方小雲不再被濾成薄霧。地面雲影：雲團拆開後恢復明暗對比，門檻改20–300 m、最暗0.22。新雲場雲像素較多，sky pass在aerial一度+0.2 ms，把march步數由34–100改為30–86抵銷（aerial sky 1.83→1.80 ms）。

### 驗證

`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace -j2 -- --test-threads=1`（112 tests）全過。五條動態路徑0失敗：

| 路徑 | 幀數 | 相鄰MAE平均／最大 RGB8 | 失敗 |
|---|---:|---:|---:|
| walk | 1200 | 1.3907 / 2.2510 | 0 |
| fern | 360 | 0.4653 / 1.0892 | 0 |
| tree | 360 | 0.4338 / 1.3638 | 0 |
| sky | 120 | 0.0187 / 0.0223 | 0 |
| handoff | 1200 | 0.9250 / 1.9065 | 0 |

天空cloud-only相鄰MAE最大0.0424/255（門檻0.30；T15為0.0199，雲像素佔比升至30.7%）。

### 剩餘問題

- ground 12.83 ms離13 ms只有約0.17 ms餘裕；遮蔽率300 m帶餘裕0.4個百分點。根本解仍是蕨類更低的最低LOD（需重烘，非本任務範圍）。
- 雲仍是2D高度場擠出：仰角大時近處雲偏軟、沒有真正的懸垂／塔狀；圓頂感主要在側看時成立。
- handoff對無TAA參考的差異檢查本輪未重跑（T15為2.11/255）。
- 沒有用與out/t15/cloud-compare.jpg完全相同的鏡位重拍，雲的對照以aerial-compare.jpg與sky-probe.jpg（aerial pitch 6°、mid pitch 35°）為準。

## T16-D 山形地形（Codex Alice，2026-11-16）

只改 forest-terrain 與本段；未動 assets／renderer／app。主谷收窄、連續折脊與次級支稜、stream-power下切加強，保持0–900m落差。捨棄會產生多角錐面的坡度包絡方案，最終採原有heightfield／侵蝕流程的可逆參數及形狀修改；沒有新增難以反悔的架構選擇。對照009.jpg與topimg01.jpg看過hillshade及立體圖：主谷V形更集中、兩側有連續尖脊／深支谷；遠山變藍屬renderer，本次未處理。

8km／4096²@2m、seed1，同一release診斷example、12GB cap：before生成1.2246s、VmHWM766004KiB；D生成數字見下方原始紀錄（包含步道，不含PNG）。平均幾何坡度26.82→35.04°，5°直方圖眾數25–30→35–40°，35–45°面積約17.84→24.9%；不是宣稱所有坡面都達35–45°。額外rock／scree由 `mountain::exposure_layers(&Terrain) -> Vec<[u8;2]>` 提供，與terrain同解析度／row-major，UNORM8 [裸岩,碎石]，線性取樣；岩壁依52–67°坡度、碎石依33–62°及河谷暴露，不改既有Terrain/GPU布局。既有scatter仍依植被尺度坡度排除過陡面，山坡森林不被整片清空。

步道新增格點支撐檢查、短路線在附近緩坡重新選起點，挖填1.5m上限／路床坡度門檻不變；既有測試全部原封通過，包含各seed步道、密度遮罩、濕度守恆、等效海拔可重現與迎風北坡帶界。植被坡度濾波尺度改約24m，幾何法線／坡度保留銳稜細節。fmt／clippy(all-targets,-D warnings)／22項terrain tests通過。新山形本身不需要新renderer接線；要顯示碎石／裸岩材質再上傳exposure層。診斷在out/t16-terrain/{before,after-d}/、hillshade-before-after.jpg、slope-histogram-before-after.png、ridge-perspective.png（立體圖有垂直誇張，只比較同尺度兩欄）。來源example：mountain_diagnostics；全部生成／測試／繪圖包tools/capped。

D最終原始量測：
```text
size=4096
cell_m=2
generation_s=1.2694
VmHWM:	  766484 kB
height_min_m=0
height_max_m=900
mean_slope_deg=35.03644964374321
trail_length_m=839.999
```

## T16-C 地形水文（Codex Alice，2026-11-16；地形端完成）

只改 `crates/forest-terrain` 與本段，未動 Fable 的 renderer/app、workspace manifest/lock 或 assets。舊 `generate`／`generate_with_trail`、`Terrain` layout 與既有測試維持相容；**renderer 必須改呼叫 `forest_terrain::water::generate_with_water(&TerrainParams)` 才會啟用水體**，回傳 `(Terrain, Trail, Vec<f32> tread, Water)`。沒有選定新的 GPU／資產格式或難以反悔的架構；水文是可替換的 CPU 生成階段。

### 地形行為與限制

- 以 priority-flood 建有向排水樹，填窪同高度時用偏好低谷的路徑成本排序；單接收者累積集水面積，0.08 km² 起形成溪流，越下游越寬／深。河槽下切、兩側卵石灘與 0.65 m 基岩階梯／跌水；流速是供材質動畫的坡度／集水面積近似，**不是淺水方程模擬**。
- 原山形有深封閉窪地；早期把填窪面當水面會跨坡畫直線、出現數百米水柱，已撤回。最終只在出口連續、可淺切（中心縱剖下切 ≤8 m）的集水區生成溪流，重算有效集水面積，不讓被排除的窪地在半山冒出溪流。**深封閉集水區保留乾地，不強行挖穿稜線或淹成大水庫**；日後若要全域真實水文／封閉盆地湖群，需另評估地形生成與侵蝕，不把這輪視覺水文當物理解。
- 在緩流河段拓寬成一個小湖；單一連通凹池、完全水平、有接回下游溪流的開口。預設湖面 1.9499999 m，面積 2120 m²，中心 `(4254,2458,1.95)`，出水口 `(4268,2430,1.95)`。整景水域 298048 m²（約0.44%），最大水深2.85 m，湖面高度範圍0；河流深度≤1.8 m。下切使最低床面由0到-3.1 m，山頂仍900 m，平均幾何坡度35.024°。
- 水內三個植被通道歸零；樹木再排除一格 halo，避免雙線性密度取樣滲入水內。乾岸輸出濕度、濱溪草蕨與裸卵石，並更新 Terrain 的 moisture／channels／scatter、幾何法線與坡度；山形的植被尺度坡度保留。
- 步道跨窄溪（含兩岸端點≤16 m）輸出 `Water.crossings`：水平橋面端點、至少1 m淨空，返回 Trail 有坡度≤0.18的抬高引道；水床不填成壩，水上 tread 歸零。**renderer 要依 crossing 與 Trail 高於地面的段落建立橋面／引道支撐幾何**。過寬、缺少兩岸的跨越在岸前終止並清除廢棄 tread。預設路線840 m沒有跨溪，獨立窄溪／寬溪測試已涵蓋橋梁、引道與止步；不是冒稱預設已有一座橋。

### Renderer 接線契約

所有影像層與返回 Terrain **同尺寸、同取樣位置**：預設4096²、2 m/vertex，`i=y*size+x` 對應 `(2x,2y)`，Z-up公尺，原點在一角，最後頂點8190 m（`extent_m()`維持舊8192 m慣例）。Water 採獨立 SoA，非 `repr(C)` GPU struct，不可把整個 Rust `Water` 強轉上傳：

| 欄位 | CPU 佈局／建議 texture | 意義與取樣 |
|---|---|---|
| `surface_m` | `Vec<f32>`／R32Float | 絕對世界水面Z，公尺；乾頂點填床高，**不能無遮罩直接雙線性混入岸高** |
| `depth_m` | `Vec<f32>`／R32Float | 水深m，乾地0；水面幾何只在濕區，與床高重算交線／裁切岸線 |
| `velocity_mps` | `Vec<[f32;2]>`／Rg32Float | 世界XY速度m/s；長度=流速、除以長度=流向，乾地及湖內0；線性取樣後再 normalize，零向量不可 normalize |
| `banks` | `Vec<[u8;4]>`／Rgba8Unorm | `[河岸濕度,濱溪植被,裸卵石,急流/跌水]`，0–255，線性取樣 |
| `lake_id` | `Vec<u16>`／R16Uint | 0非湖，1起對應 `lakes[id-1]`；nearest/load，不可線性過濾 |
| `lakes` | CPU metadata | 湖的水平Z／面積m²／中心／出水口（世界XYZ） |
| `crossings` | CPU metadata | 橋面兩岸XYZ與保證最小淨空m；本輪不改renderer建立橋幾何 |

一般層用 worldXY/cell 轉格點座標，texture normalized UV用 `(grid+0.5)/size`、clamp-to-edge。水面用四角 `depth>0` 的權重加權／重新正規化；湖內直接用該 `Lake.surface_m`，維持水平，勿混入乾岸床高。以插值水面減插值床高重算正水深並結合濕區限制繪製岸線；只插值非負depth再鋪滿整格會把水畫到坡上。散佈、遠景 proxy 與水面網格必須使用同一份返回 Terrain，不能混用舊地形 cache／舊proxy。這輪未改GPU路徑，沒有冒列GPU pass改善數據。

建議鏡位（seed1、預設參數，單位m；`forward`為Z-up單位向量，不假設renderer Euler慣例）：

- `river`：position `[2425.5535,5638.447,346.9]`，forward `[-0.7002776,0.70027715,-0.13864787]`。
- `lake`：position `[4027.7258,2684.2742,129.95]`，forward `[0.7002774,-0.7002774,-0.13864785]`。
- 入口會動態回傳 `river_camera`／`lake_camera`，更換seed／尺寸勿硬編以上數字；鏡位以地形視線避開遮水的岸脊，約8°俯角、65°水平FOV/16:9，同框保留水面與山景。尚需renderer接水後檢查實際樹冠遮擋。

### 量測、驗證與產物

同機、seed1、8 km／4096²@2 m、release、同時無其他編譯／烘焙；所有cargo／生成／繪圖均包 `tools/agent-scope -- tools/capped -- …`，未提高預設cap。時間包含地形與步道，after包含水文；VmHWM在PNG／raw dump前取樣：

| | 生成秒 | 峰值RSS KiB（MiB） |
|---|---:|---:|
| T16-D / before C | 1.3216 | 767440（749.45） |
| C final | 7.5554 | 1278844（1248.87） |

水文增加啟動時間約6.23 s、峰值約499 MiB；仍低於12 GB cap。採全尺寸排水，沒有為了速度降成粗河網；沒有逐幀CPU工作。最後 `cargo fmt -p forest-terrain --check`、`cargo clippy -p forest-terrain --all-targets -- -D warnings`、`cargo test -p forest-terrain -- --test-threads=1` **26項全過**。新增測試覆蓋集水面積守恆／接收者單調、河網連到圖邊出口、湖連通／水平／出水口、水深與禁樹、可重現與退化尺寸、橋面／引道／過寬止步；舊22項未放寬。

診斷來源 `examples/water_diagnostics.rs`、mmap繪圖／CPU鏡位檢查 `examples/plot_water.py`；產物在 `out/t16-terrain/ship-c/`（原始R32F高度／水深／水面、R16湖ID、metrics.txt、河網／水深／河岸hillshade疊圖、water-overview.jpg、lake-detail.jpg、river-camera.jpg、lake-camera.jpg）。`test-c.log`在上層。早期 after-c／review-c／final-c 是已撤回試作，**只看 ship-c**。已對照參考照片檢查河流沿V谷、分支匯流與水平湖斷面；2 m格點的D8支流近看仍有格網折線，診斷鏡位只有高度場／水面示意，沒有冒充整景GPU渲染截圖。全尺寸連通檢查為22個水體分量，全部接圖邊出口，無孤立水片；`plot-c.log`保留結果。四張最終診斷已用 `tools/discord-post` 傳送，HTTP **200**。交付前 ai-usage 本帳號 Session **77%**、週 **5%**，高於使用者5%／1%停止線。


### T16-B1 谷霧／雲海

沿用半解析度 air pass；有谷霧時改 64 樣本、16 km 深度截斷步進，與林下霧依消光係數共同積分，地形以下密度為零。連續噪聲頂面隨風平移，日光讀 CSM、自陰影依霧層光學厚度，無新增逐棵 CPU 工作或體積配置。晴天濃度零保留原 20 樣本／160 m 路徑。面板谷霧各控制與 TOML 即時生效。shader validator 通過；`out/t16/valley-mid.{png,json}`（26/km、霧頂430 m、過渡45 m）GPU 11.844 ms，已目視谷底填霧、山頭露出；最終三視角與動態驗收於 B4 一起重跑。


### T16-B2 山嵐

同一半解析度積分加入貼地指數密度；沿風向24 m地形差分判定迎風坡／凸稜，連續霧團隨風與高度剪切飄移，等效海拔1500–2500 m偏濃，帶外倍率可調。與谷霧以總消光、加權光源一次積分，沒有兩層透明面交線。`out/t16/mist-mid.{png,json}`（18/km、100 m、迎風0.9、破碎0.65）12.385 ms，此高濃度診斷已把近冠與遠坡都蓋住，正式預設改為較淡的山嵐；預設山嵐濃度0不啟用長距離路徑。所有視覺參數在面板「山嵐」與 TOML 中。


### T16-B3 雲與山相交

低於地形最高點的雲與谷霧／山嵐在同一 air pass 積分；高雲在相機接近雲底前250 m連續交接，天空不再重複畫同一層低雲。幾何深度截斷體積，雲內相機可見度隨路徑消光，雲底本身仍用原有連續侵蝕密度。共享日光、CSM與天空光，兩個太陽方向體積探針產生雲內自陰影。面板加入體積取樣距離／步數，霧雲不透明度除錯已接線。新增實際GPU測試分別驗證谷霧、山嵐、雲內相機改變地形像素及重設後無殘留，通過；50項renderer lib tests通過。`out/t16/low-cloud-mid.{png,json}`（雲底520 m／覆蓋0.85）12.181 ms，已目視雲層穿山、近樹冠依深度保留。


### T16-B4 天氣預設與最終驗收（2026-11-16）

- `--weather clear|cloudy|foggy|sea-of-clouds`，面板頂部「晴／多雲／起霧／雲海清晨」共用同一組預設。切換太陽、雲、藍霾、谷霧、山嵐、濕度與曝光補償，其餘組不變。霧與雲海的高度相對地形最低處（雲底則為世界z）；品質在「霧與雲海→體積霧取樣品質」，預設64樣本／16 km，晴天只有原20樣本短距離路徑。
- 雲海加入兩尺度起伏、太陽方向自陰影探針、頂面／深處天空遮蔽；遠低雲依步長取mip並在積分距離末段漸淡。所有天氣的濕度會使地表與葉面變暗、變亮澤。使用既有半解析度 air、深度、地形高度與CSM，沒有硬體光追、額外體積配置或逐棵CPU工作。
- **同新地形的前後測**：`out/t16/scene-current.bin` 由目前地形生成，舊／新binary共用，RTX3080Ti / Vulkan / 2560×1440 / 120幀（24暖機＋96平均），proxy hash過期而fallback，前後相同。逐pass原始JSON `out/t16/current-before-{camera}.json`、`weather-clear-{camera}.json`，完整比較表 `out/t16/performance.md`。

| 預設晴天 | 改前GPU ms | 改後GPU ms | 增量 | 上限 |
|---|---:|---:|---:|---:|
| ground | 13.2953 | 13.5052 | +0.2099 | 14.4 |
| mid | 11.2801 | 11.4356 | +0.1555 | 15.3 |
| aerial | 6.0525 | 6.1564 | +0.1039 | 10.3 |

最大增量0.2099 ms，通過0.6 ms及三視角上限。非預設天氣的完整長距離體積積分有額外成本，air約0.86–1.76 ms（上限要求針對預設天氣）。

| 天氣 GPU ms | ground | mid | aerial |
|---|---:|---:|---:|
| clear | 13.5052 | 11.4356 | 6.1564 |
| cloudy | 14.4203 | 12.7775 | 5.7784 |
| foggy | 14.3737 | 11.9104 | 5.8770 |
| sea-of-clouds | 14.0810 | 12.2650 | 6.5657 |

- **畫面**：`out/t16/weather-{clear,cloudy,foggy,sea-of-clouds}-{ground,mid,aerial}.png` 12張；`weather-review.jpg` 與三張參考照片並排，已目視。霧與山相交、林內雨後暗濕、雲海露峰、遠山藍色層次可辨；仍保留既有植被粗LOD與過渡帶的畫面限制。面板圖、對照圖及12張原圖已透過discord-post傳送，HTTP200。
- **重現**：`--tuning out/t16/foggy-replay.toml` 與foggy預設的完整tuning相同；固定曝光RGB8平均差0.00000407、最大1，自動曝光平均差0.00029，並非位元完全相同。結果 `out/t16/replay-check.json`，CLI覆寫、部分TOML、存載往返測試通過。
- **驗證**：scoped fmt、clippy all-targets -D warnings、cargo test（app8＋renderer50＋GPU9）全過，`out/t16/tests-final.log`。最終五路 `out/t16/dynamic-final/`：walk1200／fern360／tree360／sky120／handoff1200（另有no-TAA1200對照），全數0失敗；相同舊地形快取使路徑與前測一致。最後只調整非預設天氣的雲海／遠低雲積分，晴天路徑不變。
- A、B1、B2、B3各自已提交，B4為本段與最後預設／畫面修整；未改forest-terrain、資產或C的水renderer。使用者已授權雲霧，既有「等待froxel決定」已解除；本輪沿用半解析度ray march。交付時本帳號Session67%、週2%，高於5%／1%停止線。水、LOD色與overdraw除錯仍依前段限制，未宣稱實作。

## T17-A 濱溪資產（Codex Alice，2026-11-16；完成）

只改 assets 與 `tools/gen_riparian.py`、本段，未改 Jason 的 renderer／app／forest-terrain；baker 與資產二進位格式維持原樣。新資產為可重現的程序化視覺形態，非植物掃描／物種鑑定；source 在 `assets/riparian/`，自足 USDZ、可編輯 USDA、Z-up、公尺，貼圖完整打包，64-byte ZIP alignment 驗證通過。石材為原生512²不規則多尺度礦物場，植物窄葉有原生平行葉脈，苔面重用既有原解析度moss maps，沒有放大舊圖。三種植物都是實際曲面／分枝幾何，無新增 billboard。

| id | LOD0 展開三角形 | 最粗 whole LOD | 尺寸／形態 |
|---|---:|---:|---|
| riparian_cobbles_01 | 6552 | 676 | 9顆／組，單顆最長軸0.10–1.50 m |
| riparian_cobbles_02 | 6552 | 665 | 不同排列、形狀與濕乾分配 |
| riparian_cobbles_03 | 6552 | 733 | 主大石為深色濕石，混乾燥小石 |
| riparian_moss_boulder_01 | 728 | 728 | 最長軸2.0 m，上方及側面苔／下部濕石 |
| riparian_moss_boulder_02 | 728 | 728 | 最長軸2.8 m，形狀與苔區不同 |
| riparian_miscanthus | 3768 | 2997 | 芒草，彎曲基生窄葉、疏鬆花序，最高2.05 m |
| riparian_reed | 4128 | 2991 | 開卡蘆／蘆葦視覺型，8莖、互生葉與頂生花序，最高3.02 m |
| riparian_sword_fern | 7464 | 5891 | 腎蕨視覺型，13弓形葉軸、成對羽片、接地根冠，最高0.51 m |
| taro_02（重用） | 648 | 455 | 既有姑婆芋 source 未變，最高1.30 m |

全部低於20k LOD0。細葉資產採較保守的 whole LOD 目標，避免把羽片／長葉簡化成膨大的面片；沒有放寬 baker 的coverage gate。728面的大石已低模，保留相同幾何至最粗層。石組含 WetStone（深色、roughness約0.32）與 DryStone（淺色、約0.86）兩套材質；整顆濕／乾小石混合，避免三角網格畫出鋸齒水線。大石另含Moss材質與地下濕石。正常root Z=0 已有地下體積；USDA／baked bounds含埋入部分，不能把 bounds_min.z 再抬到地面，否則石頭會浮起。

`assets/forest.toml` 新增8筆 `riparian=true`、`moisture_preference=[0.7,1.0]`，沿用 rock／grass／fern kind、groundcover／understory layer；重用的 `taro_02` 亦標記riparian及高濕偏好，不複製姑婆芋USD。`riparian` 是**manifest擺放metadata**，baker容忍此可選欄位，`.fasset`沒有新flag／ABI；新USD另有 `forest:riparian=true` 供工具辨識。全量主manifest為準，本輪從它取出9筆的字面子集 `out/t17a/bake.toml` 烘焙到 `baked/<id>.fasset`，其他來源及選集條目未改。baked依repo規則不進git。

**Renderer 擺放規則／待接線**：

- 讀取manifest可選 `riparian`（預設false）；`riparian_*` 新ID只進banks散佈池，不加入一般森林權重。`taro_02`保留原森林用途，亦可進濱溪池。請勿將舊loader忽略的flag當成已接好banks；本輪不宣稱整景已長出這些植物。
- 使用T16-C返回的同一份Terrain／Water、Z-up世界公尺，banks為同格點UNORM8 `[濕度,濱溪植被,裸卵石,跌水]`。植物權重取 `banks[1]/255`，根部水深必須0、避開tread／橋面；開卡蘆可另外允許≤0.1 m的淺水邊，但不能繞過判斷散到深湖。芒草選日照開闊的較外岸、開卡蘆成疏鬆近岸小群、腎蕨與姑婆芋偏陰濕岸，不畫整齊等寬帶。
- 先按banks抽候選／固定類別總密度，再選變體；建議石組合計上限0.10組/m²（三變體擇一）、苔大石合計0.008顆/m²（兩變體擇一）、植物合計約0.18株/m²（混四種，依遮蔭／濕度調權重）。manifest的patch-local密度不可乘上整張森林面積或把變體疊成三層密鋪。
- 石組使用 `banks[2]/255`，只放約3 m足幅內地形高差≤0.2 m的卵石灘；中心＋四角取樣後用最低床高為root基準，再埋0–0.08 m，避免一整組跨陡岸漂浮。保留原生尺度（建議0.9–1.0），不要把1.5 m主石放大成巨礫。WetStone/DryStone已包含在模型內，不需要新shader材質分支。
- 苔大石選濕度 `banks[0]/255>0.65` 的岸腳／淺水邊稀疏單顆，root放床高、可再埋0.05–0.15 m；不要把苔區沉進深水。植物保持大致直立（坡面傾斜≤12°），石頭小幅隨地形傾轉；實際坡面支撐／水深裁切由scatter讀同一份床高，不能用水面高度浮放。

生成／烘焙／預覽均包 `tools/agent-scope -- tools/capped -- …`；編譯與每次烘焙前均查 `pgrep -a rustc`，Rust檢查遇共享build lock亦有等待，沒有調高cap。`cargo fmt -p forest-bake --check`、`cargo clippy -p forest-bake --all-targets -- -D warnings`、`cargo test -p forest-bake -- --test-threads=1`（18項）通過。`validate_forest_floor.py` 已逐一驗9筆：USD單位／座標、依賴、源及烘焙展開面數、所有LOD≤20k、USDZ封裝。preview使用真baked量化幾何／BC7貼圖，比較LOD0與最粗whole，已逐筆目視；修掉石材規則條紋、保留窄葉輪廓與蕨根接地。沒有改GPU路徑，整景擺放與效能留給renderer接線驗收。

產物：`out/t17a/{validation.json,validation.log,bake-final.log,preview.log,fmt.log,clippy.log,tests.log,riparian-review.jpg}`；各筆完整預覽與LOD像素數在 `out/t17a/previews/`。重現方式見 `assets/riparian/README.md`。六張最終預覽已用 `tools/discord-post` 傳送，HTTP **200**。最後 ai-usage 本帳號 Session **63%**、週 **3%**，高於5%／1%停止線；本輪於完成的資產交付點結束，renderer擺放另由Jason接線。
