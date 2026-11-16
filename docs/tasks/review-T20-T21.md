# T20／T21 renderer 唯讀審查

範圍：`git diff 3537dc4 de20260 -- crates/forest-render crates/forest-app`（e1b4a17、26bfe70、a3f85b2、a337943、1ee3243、b4d8a02）。
方法：只讀程式碼，沒有編譯、執行或量測（T22 正在同一工作樹）。行號以 **de20260** 為準。
審查者：Claude Opus，2026-11-16；限時 20 分鐘，以下不是窮盡清單。

## 確定的問題

### 1. Equal 深度契約缺 `@invariant`（中）
- **位置**：`shaders/terrain.wgsl:78`（`VsOut.pos`）；`terrain.rs` 的 `terrain`（Equal）、`terrain:depth`（無 fragment）、`terrain:depth-far`（`fs_depth`）三條 pipeline。
- **問題**：三條 pipeline 都用 `vs_main`，原始碼相同，但 WGSL／SPIR-V 沒有規定不同 pipeline 對同一個 vertex shader 算出的 position 要逐位元相同。depth-only pipeline 會把 `world`、`lift`、`lod` 輸出刪掉，驅動可以因此換掉 FMA 合併或運算順序，`pos.z` 就可能差 1 ulp。原本的主 pass 用 `GreaterEqual`，對 1 ulp 的差異有容忍；改成 `Equal` 以後沒有。
- **觸發**：換驅動或 GPU（Mesa RADV／ANV、未來的 NVIDIA 驅動、naga 輸出改變）。這次只在 3080 Ti 上驗證過。症狀是地形出現一個個像素的破洞（看到 clear 色或後方植被），而且會隨相機閃爍。
- **建議**：`@builtin(position) @invariant pos`（WGSL 原生支援，naga 會輸出 SPIR-V `Invariant`）。不能退回 `GreaterEqual`：那樣冠殼片元在缺口像素會贏過後方較遠的深度，缺口就消失了。最好再加一個 GPU 測試：關掉植被、開 prepass，確認沒有 clear 色像素。
- **T23 處理（fd85ef2）**：`VsOut.pos` 加 `@invariant`；`shaders::tests::terrain_prepass_position_is_invariant` 以 naga IR 鎖住。沒有另加「無 clear 色像素」GPU 測試：prepass 只在有植被時啟用，且缺口本來就會露出後方表面，既有 `terrain_prepass_preserves_visible_shading` 已比對 prepass／無 prepass。

### 2. 「近節點」用水平距離、殼權重用 3D 距離：高空時缺口被跳過（中低，只影響畫面）
- **位置**：`terrain.rs:1225`（`c.distance(cam.truncate())`）對照 `terrain.wgsl:91`（`distance(frame.camera_pos.xyz, world)`）。
- **問題**：3D 距離 ≥ 水平距離，所以被判成「完全在 2400 m 內」的節點，頂點在 shader 裡仍然可能 `lift>0`（已經抬成殼）。這些節點卻走 `depth_pipeline`，沒有 `fs_depth`，殼完整、不切缺口。不會破洞（兩邊仍用同一個 vs_main），只會少掉剪影缺口。
- **觸發**：相機離地愈高愈明顯。aerial 鏡位如果相機比節點高約 1.5 km，水平 1.9 km 的節點 3D 距離已超過 2400 m。同樣的距離帶，地面視角有缺口、鳥瞰沒有。
- **建議**：判斷改用 3D，保守取節點最低點的 z：`sqrt(d_xy_max² + (cam.z - n.min_z)²) < reach`。沒有 min_z 時直接用 `cam.z - 地形最低高度`。
- **T23 處理（ea09c35）**：`TerrainLod::node_within` 用節點最遠角與該節點 min／max 高度的 3D 距離；測試 `near_nodes_stay_inside_the_3d_crown_distance`。高空鏡位前後放大：`out/t23/item2-gaps-before-after.png`（實際差異只有稜線上幾個像素的缺口）。

### 3. 冠材質依插值後的 `in.lift >= 0.5` 硬切換：距離帶上一條會跟著相機走的接縫（低）
- **位置**：`terrain.wgsl` shade_terrain 的 `material_crown(..., in.lift >= 0.5)`（三處，約 641–647 行）與亮頂 tint（約 659 行）。
- **問題**：`lift` 在 2400 m 由 smoothstep 從 0 起升。只要權重約 0.03，森林區的 lift 就超過 0.5，也就是大約 2400–2460 m 一帶。這條等值線兩側，crown 圖樣在 `crown_cells`（規則半徑）和 `far_crown_cells`（新的不規則場）之間直接跳換，中間沒有混合。這是一條距離環，相機移動時會掃過地形。
- **觸發**：mid／ground 鏡位看 2.4 km 外、坡面朝向相機的森林。時域上會在環的位置看到圖樣一格一格跳。
- **建議**：用 `far_crown_weight` 在兩種場之間 mix，或讓兩者在權重 0 附近收斂到同一個場（例如半徑／峰高的變異量乘上權重）。
- **T23 處理（600e88f）**：`far_crown_cells(p, t)` 的半徑／峰高變異量隨殼權重由 0 長到 1（t=0 等於 `crown_cells`），材質與 `far_crown_trace` 用同一個 t；亮頂 tint 也改成連續。前後放大 `out/t23/item3-seam-before-after.png`（`--no-veg`；有植被時這一帶被 2600 m 內的樹實例蓋住，mid 鏡位前後最大差 ≤8/255、2 個像素）。

### 4. 文件註解錯位（低，外觀）
- **位置**：`terrain.rs:25-29`。
- **問題**：`/// T20: ...` 和 `FAR_CROWN_START` 插在 `MORPH_START` 原本的 doc 註解（「morph 從選擇半徑的這個比例開始…」）和它的宣告中間。結果那段 morph 說明變成 `FAR_CROWN_START` 的文件，`MORPH_START` 反而沒有文件。
- **建議**：把 `FAR_CROWN_START` 移到 `MORPH_START` 宣告之後。
- **T23 處理（ea09c35）**：已移到 `MORPH_START` 宣告之後。

### 5. `FAR_CROWN_START` 在 Rust 和 WGSL 各寫一份，沒有測試鎖住（低，維護）
- **位置**：`terrain.rs:28`、`terrain.wgsl:84`。
- **問題**：其中一邊改了，近／遠分組就和 shader 的殼範圍對不上。Rust 改得比較大只會漏缺口（同第 2 項）；Rust 改得比較小只會多跑 `fs_depth`。不會破洞，但沒有任何東西會報錯。
- **建議**：比照 `palette_matches_belts_toml`，加一個解析 WGSL 常數的測試，或改用 uniform 傳下去。
- **T23 處理（ea09c35）**：WGSL 不再自己宣告，`shaders::terrain()` 由 `terrain::FAR_CROWN_START` 注入；`FAR_CROWN_END = START + 600`。

## 存疑（需要實測確認）

### A. 湖岸 `fwidth(depth)` 會讓遠處淺水整片失去水面外觀
- **位置**：`water.wgsl:78, 134`。
- **疑點**：`shore_width = max(optical.w, 2·fwidth(depth))` 沒有距離限制（反射錐積分有 >250 m 門檻，這裡沒有）。低角度看遠處湖面時，一個像素可能跨好幾公尺，緩坡湖床的 `fwidth(depth)` 會到公尺級，於是水深幾公尺內的淺水區都被 mix 回 `scene_color`（湖床的不透明顏色），沒有反射和吸收。遠岸可能出現一條隨距離變寬的棕色帶。T21 的檢查只看兩個岸邊裁切區域的 cyan 點數，抓不到這種情況。
- **建議**：用 lake 鏡位和低空掠射看遠岸。必要時把放大倍數限制在 `min(2·fwidth, 某個上限)`，或比照反射只在 >250 m 啟用。
- **T23 實測無問題**：`depth` 與 `fwidth(depth)` 同樣正比於湖床坡度，`smoothstep(0, 2·fwidth, depth)` 的過渡固定約 2 個像素寬，不會隨距離變成公尺級色帶。離水面 2 m、掠射約 1° 看 120 m 外對岸：`out/t23/dA-graze-lake.png`、`dA-graze-noveg-lake.png`、`dA-low-lake.png`，放大 `out/t23/doubtA-far-shore-zoom.png`；反射一路到岸線，只有 1–3 px 高的淺灘亮條。

### B. 重烘 proxy 後的路徑（`proxy.wgsl:94-109`）可能在內部坡面打洞
- **疑點**：`fs_proxy` 從殼頂只往前走 6×3.5 m（水平），沒碰到冠就 `discard`，也沒有地形 `far_crown_trace` 那種「後方仍有表面／不是水」和「仍在殼內就算命中」的保護。殼高是 6 m + 8–10 m×belt.z + 坡度×4，比冠頂高。掠射視線在平緩或背向的坡上 21 m 內不一定降到冠高，就會被丟掉，露出底下 lift=0 的裸地形。另外深度寫的是殼頂（vertex 位置），著色卻在命中點 `p`，兩者最多可差十幾公尺。對 SSAO、GI、TAA 重投影的影響未知。
- STATUS 已註明這條路徑沒驗證。**重烘 proxy 之前**應先處理：最後一步若仍在殼內就當作命中（和地形的規則一致），並考慮輸出 `frag_depth`。
- **T23 未驗證、未修改**：`--proxy` 仍回報 `forest proxy fallback: stale terrain recipe/source hash`（`out/t23/dB-proxy-aerial.log`），沒有有效 proxy 可以跑 `fs_proxy`；重烘屬 baker 範圍。上述兩項建議仍是重烘前的待辦。

### C. 散佈 tint 和地形外圈的 `canopy_mood` 輸入不同源
- **位置**：`veg_scatter.wgsl:473-479` 對照 `terrain.wgsl` shade_terrain 的 `mood_n`／`hollow`。
- **疑點**：散佈用 height_tex mip 3.5 的有限差分當法線，地形用 normal_tex mip 3.5。兩者的濾波核不同，坡向分量可能有系統差異，「交界不跳色」就不一定精確。在 2.4–2.6 km 幾何樹和外圈樹冠的交接帶，可能看到一點色差。
- **建議**：交接帶並排截圖。真的有色差的話，散佈改讀 normal_tex。
- **T23 實測無問題**：用 accepted-scene 高度圖在 CPU 重算兩種法線（`out/t23/doubtC-mood-normals.py`／`.txt`）：坡向項差值平均 0.0000、標準差 0.053；換成 tint 比值平均 1.000–1.001，5–95 百分位 0.987–1.018。沒有系統偏差，逐點 ±2% 遠小於逐棵亮度變異；交接帶畫面見 `out/t23/aerial-before-after.jpg` 與 handoff 動態路徑。

### D. 冠殼不投影、受光點在地面錨點
- `vs_shadow` 沒有 lift，所以冠殼不投影。`fs_main` 在地面錨點算陰影和光照，但可見表面在殼頂，也就是高出地面最多約 0.8×zone_height。2.4 km 外影響很小，但稜線背光側可能比 proxy 路徑亮。這應該是刻意的取捨，只記錄下來。
- **T23 實測無可見問題**：太陽仰角 12° 的 mid／aerial（`out/t23/dD-lowsun-mid.png`、`dD-lowsun-aerial-aerial.png`），2.4 km 外稜線背光側沒有異常偏亮；維持原取捨。

## 已檢查、沒有發現問題

- **主 pass 和 prepass 的頂點來源**：三條地形 pipeline 都是 `vs_main`、同一個 module，同一組節點（view 0 slot），index range 也相同（`depth()` 只把 range 切成近／遠兩段，沒有重複也沒有遺漏，`near_counts` 有 `.min(fc/qc)`）。唯一風險是第 1 項。
- **無 prepass 路徑**：`prepass_done` 在 `depth()` 設定，由 `opaque()` 用 `mem::take` 取走。renderer.rs 裡 `depth()` 後面同一幀一定接 `opaque()`，沒有遺留到下一幀。無 prepass 時用一般深度、殼完整，`fs_main` 不 discard。
- **proxy 切換**：shader 的 `canopy.w>canopy.z` 來自 `shared.proxy_enabled`，Rust 端排序用 `self.proxy.enabled`。就算兩者短暫不一致，結果也只是「多跑 fs_depth（lift=0 立即 return）」或「少切缺口」，不會破洞。
- **T21 略過運算**：`far_crown_trace` 的界限正確，因為 `far_crown_cells().x ∈ [0,1]`，冠高確實落在 [0.55,1]·lift。`fs_depth` 的終點預檢和 trace 迴圈的累加完全相同（同樣的 `ray*step`），條件等價。fbm 的 `break` 也正確：freq 每輪 ×2.03 單調遞增，所以 fade 單調不增；fbm 回傳的 sum 沒有正規化；footprint=0 時 fade=1，不會 break；NaN 比較結果為 false，行為和原本相同。
- **相機在殼內**：殼只在 ≥2400 m 的地方，相機不可能在裡面。極遠處的 `normalize(in.world - cam)` 不會是零向量。
- **除以零**：proxy march 的分母 `prev_gap-gap > 0`；`/max(weight,1e-3)` 和 `max(length(ray.xy),0.25)` 都有保護。
- **水面導數**：`dpdx/dpdy/fwidth` 都移到分支之前（uniform control flow），`discard` 在後面。
- **hash 精度**：世界座標在 ±4 km 內，f32 ulp 約 0.5 mm；cell 用 `floor` 轉 i32 再 bitcast，跨 pipeline 一致。
- **Rust／WGSL struct**：這次沒有改 uniform 或 storage struct（`VsOut` 只在 shader 內），不需要對齊。
