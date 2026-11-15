# 現況交接（2026-11-14 收工）

所有工作都在 `master`，沒有其他分支或工作樹。逐輪的歷史紀錄見 `docs/milestones.md` 與 git log；本檔只寫現況。

## 畫面與效能

目標畫面是 `docs/look-target.md` 的台灣山林（參考照片在 `~/Pictures/taiwan_mountain/`）。目前的狀態：

- **樹冠**：mid / aerial 已是飽和的黃綠到墨綠，樹冠閉合，有成片的林相色塊。
- **天空與遠景**：積雲與雲影已有，遠山呈藍色層次。
- **還不像照片的地方**：
  - 2.5 km 外的樹冠沒有幾何輪廓。
  - 近中景喬木是放大的灌木型資產，葉片卡呈尖刺狀。

RTX 3080 Ti、1440p、120 幀（`out/wrap/`）：

| 視角 | 預設參數 | `--voxels --proxy` | 預算 |
|---|---:|---:|---:|
| ground | 15.15 ms | 10.98 ms | 10.5 |
| mid | 23.94 ms | 11.84 ms | 11 |
| aerial | 15.05 ms | 6.27 ms | 6 |

預設參數下，瓶頸是植被主 pass（mid 1 億個三角形）。voxel / proxy 是解法，但兩者尚未驗收，所以預設關閉。開啟後三個視角都還超出預算 0.3–0.8 ms。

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

- **喬木資產**：沒有符合條件的 10–20 m 帶葉圓冠闊葉喬木。
  - 現行 manifest 把枇杷 / 柳等 2–7 m 的植株放大 3–5 倍充當喬木。
  - `assets/forest-next.toml`（黑赤楊 / 鵝耳櫪原生尺度）是實驗候選，不是預設：粗 LOD 的葉片卡邊長約 3–5 m，未通過 0.6 m 的上限。
- **voxel sidecar（`.fvox` v1）**：沒有貼圖導出的葉色與 alpha 覆蓋率。
- **proxy 雜湊**：renderer 複製了 baker 私有的 proxy 雜湊算法，需要 `forest-asset` 提供公開的 helper。
- **TAA 動態驗證**：最終資產上的 60 幀靜止 / 移動差分驗證還沒重跑。
- **畫面細節**：雲邊緣偏軟；小空地在陰影裡像暗洞；零碎的小裸地偏多（照片裡是少數幾塊大的開墾地 / 崩塌地）。

## 下次開工的建議順序

1. **定案喬木資產**（資產端）：選出原生尺度的成熟樹冠，換掉放大 3–5 倍的灌木。要先解決葉片卡過大的問題：改覆蓋率補償策略，或讓原型直接交接給 voxel。之後再重建效能基準。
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

T8 A 給產生器的方向提醒：PNG 的枝根在**格底**，所以幾何「枝根→枝尖」若參數 t 從 0→1，取樣 V 應由格子的 vmax→vmin（`mix(vmax,vmin,t)`）；baker 不會幫忙翻 V。樹蕨尤其要確認根部取圖底、葉尖取圖頂，避免把尖端接到樹幹。接 basecolor texture 後 diffuseColor factor 請用 **(1,1,1)**（包括樹皮／fern）；貼圖已是實際 albedo，再乘原暫代色會把它壓到近黑。A 已交付 `atlas.json`，不需 B 等待額外 config schema。

### T8 A 貼圖已交付（2026-11-15）

上述 18 張最終 maps 已完成，均在 `assets/trees/textures/`；`atlas.json` 有每格 UV、16 px safe inset、實際枝根 attachment UV、alpha bbox / coverage；`README.md` 與 `prompts.json` 記錄使用方式及全部生成／修正提示詞。兩種樹皮經接縫修正再看 2×3 平鋪；葉簇／樹蕨已看白／暗綠／洋紅背景，alpha-tested 白邊像素 **0**。深綠／新葉／樹蕨的線性平均 RGB 分別約 **(0.084,0.139,0.021) / (0.216,0.306,0.028) / (0.062,0.123,0.008)**；最小透明邊距 **33 / 27 / 115 px**。葉簇 safe UV 以每格四側 inset `16/2048=0.0078125`，不需裁掉任何可見葉片。

原生 imagegen 輸出為 1254²，明確升採樣至 2048²；normal／height／roughness／mask／transmission 為生成外觀推導的近似資料，非實測掃描。transmission 是透射色，非發光貼圖。圖像／統計在 `out/t8-textures/{alpha-final,bark-pbr}.jpg`、`validation.json`。A 不修改生成器／manifest；正式 USDZ 的逐棵目視紀錄見下方。

T8 驗證交接：A 的 Python py_compile／貼圖 validator 通過，`cargo fmt --check -p forest-asset -p forest-bake` 通過；24 Rust tests（12+12）通過。B 修正 clippy lint 後，A 重跑 `cargo clippy -p forest-asset -p forest-bake --all-targets -- -D warnings` 已通過。

### T8 A 模型封包驗證

已確認正式 11 棵（competitive / dominant / subcanopy 各 01–03、tree_fern 01–02）均為 Z-up / 公尺，並逐檔串流比對封包 PNG SHA256：全部使用本次最新貼圖，無 stale texture（`out/t8-textures/usdz-audit.json`）。初輪粗 LOD 巨大單片三角葉、舊樹蕨錐形莖已由 B 修正，逐棵最新版目視與仍需修正的三點見下方。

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

### T8 B 依第二輪目視修整（進行中，以本段為準）

- 已讀 A 的 99 格複核：優勢木橢球重疊加大、團心向內收，主枝沿更廣的高度展開；競爭木／中層木密度不加碼。
- 樹蕨加 9 片短而上舉的幼羽葉、5 根新生捲芽與螺旋狀老葉柄痕，成年羽葉的俯仰／長寬也打散；使用灰樹皮來源導出的暖褐色 albedo，避免平塗柱。總共 31 羽葉實例。
- 新 USD 改用標準 V 向上，因 renderer CPU `v2.rs:unpack` 明確有 `1-v`；`derived/*_normal.png` 僅做 Y 反轉，`fern_stem_basecolor.png` 是既有 bark_smooth 的暖褐色轉換，不改 A 原貼圖。先前預覽直接 V 的結論不正確，已修回，會重新出正式預覽。
- 首輪樹形的實際 ground GPU **43.849 ms**，明顯退步，正在降低幾何成本並重測；細分網格降至 8×8、保留原生卡片曲率與 >0.3M 展開面數，不靠額外細分堆面數。
- 竹叢跨材質錯誤已修：幹枝按材質分組簡化。上一輪 26 筆已全烘成功；這輪只因 UV／模型調整再烘，非格式驗證仍失敗。
