# 0008 植被遠中景用 Blender 烘焙的整枝 spray card

日期：2026-11-22；狀態：實作中（T37），待使用者目視驗收。

## 背景

使用者在 LOD viewer 看到：遠看一棵樹時枝葉很粗大，最細緻的模型反而過於細小，靠近時植被劇變。量測後是兩個疊加的問題：

1. **whole-tree LOD 把單片葉放大**：authored-card 路徑（ADR 0003、`whole.rs::build_authored_cards`）每片葉一張卡。`taiwan_dominant_01` 有 4608 枝 × 14 葉 ≈ 6.4 萬張；whole0–3 的 36k/12k/4k/2k 三角形預算只能留 1/4–1/30，`compensate_lods.py` 為保住覆蓋率把每張卡放大。邊長放大倍率 whole0 **×4.1**、whole3 **×17**（spruce 到 ×20），11 cm 的葉在遠景變成 0.4–1.9 m。
2. **中景原型 LOD 被 meshopt 削空**：執行期 near chain 是「fine（葉 L0）→ 原型 L4 → 原型 L5 → whole」。單枝 244 面簡化到 6／3 面後葉子幾乎刪光；樹冠覆蓋率 LOD0 0.055 → L4 0.023 → L5 0.016 → whole0 0.054。也就是「近：細碎稀疏 → 中：更稀 → 遠：突然變滿且葉子巨大」。

## 決定

一個原型（一枝帶葉小枝）在遠中景用**一張平面 spray card**表示，貼圖是該原型本身的離線渲染：

- `tools/spray_cards.py`（pxr）：對每個帶 `forest:leafCardPoints` 的葉原型做 PCA 平面擬合，把 authored cards 換成單一矩形；每個資產有自己的葉 atlas（左半原葉 atlas，UV 的 u 等比縮放；右半 spray）。執行後根 prim 標 `forest:sprayCards`。
- `tools/blender_spray_render.py`（Blender headless，Cycles 正交）：以 emission 輸出原始貼圖值（base／roughness／transmission／back 位元編碼不變），normal pass 輸出卡片切線空間法線（含原生 normal map 與雙面翻轉）。
- `--crossed`：水平攤平的枝（spruce、pine_five）與竹叢在側視時單卡幾乎消失（覆蓋率校正 0.84–0.89 失敗），改為兩張沿枝軸正交的卡，各自渲染。
- 卡片平面：預設點 PCA（深度最小）；若面積加權法線張量平面看得到的葉面積 >1.1 倍則改用它（拱形蕨葉否則會被側拍成一條線）。
- `forest-bake`：只有一或兩張卡的原型視為 spray card（逐葉原型都是數十張）。平整度 ≥ whole 切換誤差時不 override（拱形蕨葉）。原型 LOD 中 ≤24 面的層級以該卡（2 三角形）作 `corrected_lod` override，誤差取 max(原誤差, 卡片平整度)，維持單調。卡片頂點帶真正的 +U 切線（原本固定 world-X，會誤讀卡片法線貼圖）。
- `forest-render` v2 原型路徑依資產契約讀取 override（先前只有非實例路徑讀，v2 繪製直接用原始 LOD）。

範圍：`assets/forest.toml` 中 whole3 放大 >3.5 的 32 個喬木／林下樹資產（`out/t37/scales.txt` 有逐資產前後）。地被層的 arrow_bamboo、juniper、rhododendron 試過後還原：散佈密度高（箭竹 1.2 株/m²）且貼近相機，大面積 alpha-test 卡的 overdraw 讓 ground 視角 veg:phase1 +1.4 ms；它們不是這次的問題主體，維持逐葉卡。

結果（dominant_01）：whole0–3 放大 ×1.05／1.05／1.7／2.4，輪廓 IoU 0.75→0.87；原型 L3–L5 覆蓋率回到 0.052–0.053，L4 面數 30.7k→12.2k；whole0 實際面數 36k→11k。

## 替代方案

- **只調 baker 預算／放大上限**：上限放大倍率會讓遠景樹冠變透明（覆蓋率不足），提高預算則失去 LOD 的意義。問題根源是「一張卡＝一片葉」的粒度，不是參數。
- **impostor／billboard**：與「不使用 impostor」的支柱衝突；spray card 仍是 3D 擺放的實際幾何，只是降低了枝內細節。
- **在 runtime 用 voxel 提早接手**：M5 voxel 是更遠的層級，不能解決 10–80 m 的交接。
- **每種 atlas 共用 spray 貼圖**：卡片必須與原葉同材質，而 branchlet 參數因資產而異；每資產一份 atlas 與既有「每個 .fasset 自帶貼圖」一致，貼圖從 1254² 變 1536–2048×1024，記憶體同量級。

## 代價／限制

- spray card 平面化：枝內葉片的前後深度（約 ±5 cm）被壓平，誤差已計入 LOD error。
- override 卡片沒有 per-vertex 風權重（與 whole LOD 相同）：中景枝不再個別擺動。
- 重新產生原始 USD（`gen_*`）會覆蓋 spray 結果，之後必須重跑 `spray_cards.py`；腳本拒絕重複套用。
- mid 視角 veg:phase1 +0.2 ms 來自 alpha-test 透明像素（spray 只佔矩形約 35%）。試過以貼合 alpha 的最小凸四邊形取代矩形：橢圓形的枝在矩形內的最小外接四邊形就是矩形本身（任何外接四邊形面積 ≥ 外接矩形），沒有收益；要削角需八邊形卡，超出目前成對三角形卡片格式，暫不做。

- T37-C 補充：spray card 讓各 LOD 的樹冠填滿率一致後，剩下的「遠密近疏」來自 M5 voxel 樹冠（密度 ×2.5、不透明度 0.25 即實心）。已改為 stochastic transparency 加自遮蔭，見 milestones.md T37-C。
- T42 補充：override 門檻改為 ≤ max(24, LOD0 面數/4)，因為 660 面的針葉小枝在 ~140 面時就已削空。近段卡片層級也做覆蓋率補償：卡片是 3D V 形小枝的正面投影，多角度平均少 25–32%。
