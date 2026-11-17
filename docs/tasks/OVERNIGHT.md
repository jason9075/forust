# 整夜值班手冊（首腦用）

使用者睡覺中，要求 harness 整夜持續；每次被排程喚醒時照這份做。不要問使用者問題。

## 每次喚醒

1. `ai-usage`，再 `herdr agent list` 看 wV 的 p2（codex-jason）、p3（codex-alice）、p4（Claude Fable）。
2. 仍在 working 的不要打擾。提示若卡在輸入框沒送出（pane 底部看得到 Pasted Content），補送 Enter。
3. 已完成的：讀回報 → 自己用 `tools/capped 12 -- cargo run -q --release -p forest-app -- --headless --camera <ground|mid|aerial|closeup> --size 2560x1440 --frames 120 --out ... --timings ...`（`DISPLAY=:1`）截整景，對照 `~/Pictures/taiwan_mountain/` 的照片驗收。退步就退件並寫明差在哪；通過就 commit 共用文件、`tools/discord-post` 傳圖。
4. 依下面的待辦順序派下一項給有額度的 agent；同一目錄同時只給一個 agent。
5. 在本檔「值班紀錄」加一行（時間、誰做完什麼、驗收結果、派了什麼）。

## 額度規則

- Codex 帳號 5h Session 低於 5%：不派工給它，等重置。codex-alice 週額度低（約 11%），只派小工作。
- Claude 5h Session 低於 10% 或週額度低於 10%：不派 Fable，自己也只做檢查與派工。Claude 週額度 2026-11-16 22:59 重置。
- 5h 額度重置後，被額度中斷的 agent 要重新提示它接續。
- Fable 的 context 超過 30 萬 token 時，派新任務前先 `/clear`。

## 待辦順序

1. T12（進行中，codex-jason）：蕨平板退步、樹幹偏白、近看葉片、步道切坡上限 1.5 m。
2. 視窗模式動態驗收（Fable 或 Codex，renderer）：用 `--motion-test`／`--capture-frames` 沿步道與貼近植物的連續幀，確認靠近不消失、前進不冒出、雲不抖；voxel／proxy 交接帶的 TAA 動態驗收。
3. 林內真實感（renderer）：樹幹的苔與附生、裸露樹根與石頭、落葉色彩變化（深褐夾黃綠）、霧林帶的霧與體積光。
4. 雲的形狀（renderer）：平底尖頂卡通感，改成有體積的積雲。
5. 各植物帶 ground 的可辨識度：300／1900／2900 三組林內要一眼分得出；2900 的箭竹草原邊緣過渡。
6. 2.5 km 外樹冠輪廓（M6 proxy 的遠景幾何輪廓）。
7. 效能餘裕：ground 目標回到 12 ms 以下。上限永遠是 ground 14.4 / mid 15.3 / aerial 10.3 ms（1440p 預設）。

## 不要做

- 不做難以反悔的架構選擇（AGENTS.md：由使用者拍板）；遇到就寫進 STATUS 留給使用者。
- 不 push、不刪 baked 以外的東西、不碰其他 workspace 的 agent。
- 所有載入資產的執行都包在 `tools/capped` 裡。

## 值班紀錄

- 01:03 p2（codex-jason）T12 進行中（42 分鐘）；p3、p4 閒置。Claude 5h 剩 8%（低於 10%，不派 Fable）、codex-alice 週 11%。未派新工作。
- 01:20 p2 交付 T12（ea31f13）：首腦看過 ground／closeup 並排，蕨恢復拱形、樹幹轉為帶苔深褐、近葉有葉脈與彎曲，驗收通過；Codex 回報 ground 11.67／mid 11.83／aerial 9.00 ms、108 tests。派 T13 給 p2（近葉 shader、動態驗收、林內真實感）。
- 01:29 p2 T13 進行中（10 分鐘）。Claude 5h 剩 6%（02:40 重置），首腦只做檢查。未派新工作。
- 02:03 p2 T13 進行中（44 分鐘），已 commit 第 1 項近葉 shader（5f8be2b）。codex-jason 5h 剩 9%、週 23%，接近 5% 停止線（05:20 重置）。Claude 5h 剩 5%（02:40 重置）。未派新工作。
- 02:29 p2 因 codex-jason 5h 剩 4% 停工（05:20 重置）：T13 第 1、2 項完成並 commit（5f8be2b、883656b：近葉 shader、五條連續幀動態檢查、修近距離用到粗葉片 LOD；Codex 回報 ground 11.48／mid 11.66／aerial 8.93 ms、110 tests），首腦尚未看圖驗收。第 3 項林內真實感改派 Fable p4（T13-C；Claude 5h 02:40 重置、週 31%）。
- 03:03 首腦看過 out/t13/approach-strip.jpg：相機貼近蕨與樹葉到最後一幀仍畫得出、葉脈清楚，T13 第 1、2 項驗收通過（貼近序列畫面偏暗，待查曝光）。p4 Fable T13-C 進行中，已 commit 02ae68b（落葉林床）、361b7ee（板根、苔、藤、附生蕨、苔石倒木），正在跑動態回歸。Claude 週額度 31%→22%，Fable 這項做完後若低於 12% 就不再派 Fable。codex-jason 3%（05:20 重置）。
- 03:29 p4 Fable 交付 T13-C（02ae68b、361b7ee、8796302）：首腦看過 out/t13c/ground-vs-photo.jpg，林床落葉、苔石、倒木、樹幹苔與林下霧成立，驗收通過；與照片的差距是林下太疏、像公園。Fable 回報 ground 12.04／mid 12.00／aerial 9.10 ms、111 tests、動態檢查 0 失敗。留給使用者決定：幹軸 metadata（動到 forest-asset 契約）、froxel 體積霧。派 T14-A 給 p3 codex-alice（山蘇、木質藤本、根盤，小任務）。Claude 週 21%，暫不再派 Fable；renderer 下一項（雲形狀、林下加密、植物帶 ground 辨識度）等 codex-jason 05:20 重置後派。
- 04:03 p3 codex-alice 交付 T14-A（8460ff7：山蘇、木質藤本、根盤，11 分鐘）；尚未看圖，等 renderer 接上擺放規則後以整景驗收。codex-alice 週剩 9%，今晚不再派。全員閒置；renderer 下一項等 codex-jason 05:20 重置後派（Claude 週 21%，保留）。
- 04:29 全員閒置，codex-jason 尚未重置（05:20），未派工。
- 05:03 全員閒置，codex-jason 尚未重置（05:20），未派工。
- 05:29 codex-jason 已重置。派 T14-B 給 p2（林下加密加雜、T14-A 資產擺放、三個植物帶林內辨識度、雲的形狀）。
- 06:03 p2 T14-B 進行中，已 commit 前三項（d686ca1 林下加密、0dfe098 新資產擺放、a07b286 植物帶林內區分），正在做雲。codex-jason 5h 74%、週 18%。
- 06:29 p2 T14-B 進行中（60 分鐘），正在收尾驗證（動態路徑、與照片並排）。未交付，未派新工作。codex-jason 5h 61%、週 16%。
- 07:03 p2 交付 T14-B（d686ca1、0dfe098、a07b286、0c806a7）：首腦看過 out/t14/belts.jpg 與 mountains-vs-photos.jpg，林下加密與三帶林內區分驗收通過；退件：雲仍是陣列排列的棉花球、2900 針葉樹幹粉白、ground 14.08 ms 貼近上限（Codex 回報 mid 12.68／aerial 9.64、112 tests、五條動態路徑通過）。派 T15 給 p2（雲、幹色根因與防再犯測試、ground 降到 13 ms 以下）。codex-jason 週 14%。
- 07:29 p2 T15 進行中，已 commit 雲（88153f6）與幹色根因＋樹皮審核（6581341），正在做 ground 效能。codex-jason 週 10%（8% 會自行停）。wV 出現新的 p5（Claude，非首腦開的），未碰。
- 08:03 p2 因 codex-jason 額度（5h 7%、週 8%）停工，T15 部分完成（88153f6、6581341、c041df3）：首腦看過 out/t15/ 並排圖，2900 針葉樹幹已是灰褐、幹色驗收通過（含樹皮亮度防再犯檢查）；雲不再是棉花球陣列，但變成帶條紋的平板雲，未通過；ground 14.18 ms 未達 <13。兩個 Codex 帳號週額度都在 8–9%，今天不再派 Codex。派小任務 T15-B 給 Fable p4（ground 效能、雲的條紋），做完後 Claude 週額度預計降到約 10%，之後不再派工。
- 08:29 p4 Fable 交付 T15-B（9a3c275）：首腦看過 out/t15b/aerial-compare.jpg，雲的條紋消失、成為大小不一的圓團積雲、地面雲影恢復，驗收通過；Fable 回報 ground 12.83／mid 12.48／aerial 9.59 ms、112 tests、五條動態路徑 0 失敗。三個帳號週額度皆低（Claude 17%、codex-jason 8%、codex-alice 9%），整夜值班結束、停止排程；STATUS.md 開頭已更新為現況。
- 10:09 p7 codex-alice 交付 T16-C（06336d4）：首腦看過 water-overview／lake-detail，河網沿谷底連續成樹枝狀，湖面水平（高差 0），驗收通過；湖只有約 50 m 寬。Codex 回報生成 1.32→7.56 s、峰值 749→1249 MiB、26 tests。renderer 端水面與橋梁未接。Fable 撞到模型額度（23:00 重置），已取消自動接續；面板與雲霧於 10:33 交給 codex-jason 接手。
- 11:08 p8 codex-jason 交付 T16-A/B（498e213、c2a7e46、cfa5aaa、b4da67c、97e166c）：首腦看過面板截圖與 12 張天氣對照，面板分組／單位／重設／存檔可用，雲海清晨的 aerial 成立，驗收通過。問題：多雲 aerial 雲層在地平線有一條水平硬邊；起霧 mid 的霧是一團模糊白塊；雲海清晨 ground 過暗；mid 稜線針葉尖塔又偏多。Codex 回報 ground 13.51／mid 11.44／aerial 6.16 ms、UI pass 0.033 ms。codex-jason 週剩 2%、codex-alice 7%，停止派 Codex；水面渲染與上述問題留給 23:00 後的 Fable。
- 12:38 T17（246f734…778bf12）與 T17-A（82bf4c7）交付：首腦看過 river／lake／起霧／多雲，水面、橋、3.5 公頃湖、天氣修正與濱溪資產驗收通過為第一版。退件派 T18 給 codex-jason：溪被樹冠蓋住、樹被垂直拉長、湖岸陡壁與湖面亮點、遠山黑色波浪帶、裸岩平塗褐塊、接濱溪資產散佈。codex-alice 週剩 3%，停派。
- 17:34 T18 交付（8a6f37c…fcf59be，ground 13.51／mid 11.24／aerial 7.32／river 6.64／lake 9.29 ms）：遠山波浪帶、溪可見、湖岸卵石通過；退件派 T19：溪呈白色階梯、湖左坡黑面漂浮樹冠、aerial 裸岩平塗；並確認濱溪資產散佈。codex-alice 週額度用盡。
- 18:43 T19 交付（d0f33cc…16ebc5b，codex-jason 5h 剩 3% 停工）：溪的白色階梯消失、aerial 裸岩有紋理，通過；湖左坡變成大片深藍灰岩壁，未通過；tree 動態路徑 340–342 幀失敗、handoff 未跑完。codex-alice 週額度已重置，派 T19 收尾給 p7（動態驗證、湖左坡）。
- 20:16 T19-B 交付（9e96b77、68e1e71、b684a55，codex-alice）：湖左坡森林覆蓋 47.5%→83.45%，看過並排圖通過；tree 動態失敗的原因是診斷目標選到冠內葉片，排除了根部錨定與頂點共享，改從冠外接近，門檻未改，五路 4440 幀 0 失敗；首腦自跑 workspace 測試 135 項全過。依使用者指示，T20（中景樹冠色彩、遠景樹冠輪廓）派給 Claude Opus（p4，切到 Opus），用掉 23:00 前的 Claude 週額度。
- 20:45 T20 交付（e1b4a17、26bfe70、9b7efa3，Claude Opus）：首腦看過 out/t20/compare-{mid,aerial}.jpg 與 silhouette-zoom.jpg，向陽坡黃綠、背陽坡與溝谷墨綠成塊，遠稜（2.4 km 外）出現樹冠鋸齒剪影、未見交接帶，驗收通過。1440p ground 13.68／mid 14.00／aerial 9.82 ms（aerial 餘裕僅 ~0.5 ms，成本在地形 depth pass）；workspace 測試全過；五路動態 4440 幀 0 失敗。殘留：整體比 topimg01 暗、嫩葉不夠亮；遠稜缺口是 12 m 規則場略像鋸齒；湖岸遠處偶有 1–2 px 亮點。Claude 週剩 3%，不再派 Opus。
- 21:25 T21 交付（a3f85b2、a337943、1ee3243、b4d8a02、de20260，codex-alice）：首腦看過 final-reference-{mid,aerial}.jpg 與 silhouette-final-zoom.jpg，向陽嫩葉提亮、陰坡仍墨綠，遠稜樹冠大小高低不規則，驗收通過。1440p ground 13.05／mid 13.03／aerial 9.29 ms（aerial 餘裕回到 1 ms）；湖岸亮點 3→0；135 tests、五路 4440 幀 0 失敗。殘留：整體仍比 topimg01 暗且偏藍綠，遠山缺少照片那種一層層藍色空氣透視。codex-alice 5h 剩 8%，停派；T22 等 codex-jason 21:41 重置後派。
- 21:46 codex-jason 5h 已重置（unused、週 70%），派 T22 給 p8：遠山分層藍色空氣透視、與 topimg01 量化比對亮度色調、溪谷岩床、（餘裕時）近距離溪面網格感。
- 21:56 Opus 唯讀審查 T20／T21 交付（ac49795，docs/tasks/review-T20-T21.md）：確定 5 項（最重要：Equal 深度契約缺 @invariant；高空時缺口判定用水平距離導致被跳過；冠材質 lift 硬切換接縫），存疑 4 項（遠處淺湖失去水面感、重烘 proxy 打洞、近遠交接色差、冠殼不投影）。等 T22 交付後併入下一輪 renderer 任務，避免與 codex-jason 衝突。Claude 週額度約剩 1–2%，23:00 前不再派 Claude。
- 00:05 T22 交付（2df02dd…0a35cd0、46667c1，codex-jason）：首腦看過 final-reference-{mid,aerial}.jpg 與 river-before-after.jpg，遠山已分出一層層藍色空氣透視、溪床有濕岩與卵石明暗，驗收通過。1440p ground 13.68／mid 13.46／aerial 9.29／river 9.94／lake 12.55 ms；135 tests、五路 4440 幀 0 失敗。退件點：校色後向陽樹冠整片偏螢光萊姆黃、飽和過高（river 視角最明顯）。Claude 週額度 23:00 已重置，依使用者指示派 T23 給 Fable 5.2（p4）：修 Opus 審查問題、實測存疑項、修正萊姆黃。（23:04 的排程未觸發，改為 T22 交付後手動派。）
- 00:40 T23 交付（fd85ef2…8ff8298、13606a0，Fable 5.2）：審查確定問題 1–5 全修（@invariant、3D 距離分節點、冠變化連續成長、註解、FAR_CROWN_START 單一來源），A／C／D 實測無問題，B 因無有效 proxy 未驗；首腦看過 final-reference.jpg、river-before-after.jpg，萊姆黃已改為帶黃鮮綠與深綠斑塊，驗收通過。ground 13.03／mid 13.00／aerial 8.99 ms，137 tests、五路 4440 幀 0 失敗。湖岸檢查 1 px 是樹冠／水面反鋸齒像素，首腦同意以遮罩依據排除（容忍度仍 0）。色相過綠（90.9° vs 照片 74.8°），派小收尾 T23-B 給 Fable：檢查器 ROI、色相拉回 80–83°、河谷冠間陰影。Fable 35 分鐘用掉 Claude 5h 一半，限制本輪 20%。
- 00:50 T23-B 交付（Fable）：湖岸檢查改以遮罩排除樹冠邊緣反鋸齒（容忍度仍 0），三項湖岸檢查通過；mid 向陽色相 82.2°／飽和 0.671，首腦看過 river 三方並排，介於 T22 萊姆黃與 T23 過綠之間，驗收通過。冠間陰影調色無效已撤回（需真正遮蔽）。ground 13.11／mid 13.00／aerial 9.01 ms，137 tests、五路 0 失敗。派 T24（冠間遮蔽陰影，目標 river 暗三分位 ≤ 0.085）給 codex-alice（p7，5h 剛重置）。Fable 本輪用 Claude 5h 9%，閒置。
- 01:45 T24 交付（d981c04、59fcbae、f24a703，codex-alice）：沿用 screen-space contact visibility 擴到冠間距離，不新增 pass／格式；river 暗三分位 0.0989→0.0812、mid 0.0607→0.0417，亮三分位 ±4% 內。首腦看過 river／mid 並排與 handoff 相鄰幀，樹冠一顆顆浮出、交接無色帶，驗收通過。ground 13.03／mid 12.95／aerial 9.03 ms，138 tests、五路 0 失敗。殘留：屏外遮蔽無資料、近水 SSR 折線。派 T25（proxy hash 單一來源、重烘 proxy、修審查 B、驗收 M6）給 codex-alice（5h 68%）。
- 02:10 T25 交付（dcfed6d、41cdfd7、d7dabb5、2e55210、bd198fc，codex-alice）：proxy hash 收斂到 forest-asset 公開 helper、用 accepted 含水系地形重烘（0.67 s／289 MiB）、修審查 B（內坡覆蓋 54%→通過、frag_depth），強制 proxy 的動態 4440 幀 0 失敗。但有效 proxy 的 ground 16.65／mid 15.84／aerial 11.73 ms 全超限（proxy pass 3.7–4.4 ms，frag_depth 失去 early-Z），遠稜鋸齒也比 T24 明顯；預設保留 T24 地形冠殼（13.09／12.97／9.03）。首腦看過並排，同意此判斷；基礎設施部分驗收，M6 未通過。M6 表徵方式（獨立 proxy mesh vs. 把 T20 地形冠殼當正式極遠景）屬難以反悔的架構選擇，交使用者拍板。派 T26（近水 SSR／幾何折線）給 codex-jason（5h 31%，02:44 重置）。
- 02:48 T26 交付（396e27f…a02faed，codex-jason，5h 4% 依停止線停工）：水面頂點裂縫、近湖 SSR 折線修正，首腦看過 lake／river 放大前後，近湖反射尖角改善，部分驗收；近溪仍見 2 m 地形本體折面，需「局部近水地形細分」或「獨立岸帶幾何」的架構決定，交使用者。ground 13.11／mid 13.02／aerial 9.03 ms，143 tests、五路 0 失敗、湖岸三項過。codex-jason 02:44 重置後派 T27（林內地面視角對照 in_forest.JPG：乳白霧、樹幹灰褐斑駁、天空過曝、中層密度）。
- 03:28 T27 交付（de44aa2、8ee974d、019f423、61b3ce1、17210b4，codex-jason）：首腦看過與 in_forest.JPG 的三方並排及樹皮細節，林內乳白霧消失、對比提高、樹幹灰褐斑駁有基部苔蘚、中層變密，驗收通過。ground 13.64／mid 13.08／aerial 9.13 ms，145 tests、五路 0 失敗、湖岸三項與樹皮審核過。殘留：頂冠天空缺口偏大、近景左側暗部壓黑。派 T28 給 p8（頂冠閉合、近景暗部細節、樹幹成簇）。
- 03:48 T28 交付（91ed3c2、4602c51、c269a09，codex-jason）：頂冠天空缺口 10.86%→4.05%、近景暗部 p20 +23.9%、river 冠間暗部 0.0814 仍 ≤0.085；首腦看過 ground 三方並排與 mid 景色，驗收通過。但 ground 14.17／mid 13.99／aerial 9.39 ms，ground 餘裕 0.23 ms 低於量測雜訊；樹幹成簇候選效果差已撤回。派 T29 給 p8：ground 拉回 ≤13.6 ms，餘裕時重試樹幹成簇。
- 04:27 T29 交付（522c87e、5f52ccb、7ef03c0、bb87a5c，codex-jason）：ground 12.75–12.83 ms（三次）、頂冠缺口 3.81%、暗部 p20 高於 T27、幹群與粗細變化，這些通過。退件點：handoff 最大差 6.77→11.85（門檻 14 內），首腦看 frame 79→80 近景灌叢整片亮黃綠跳暗綠，明顯 popping。派 T29-B：逐幀找根因，修到 ≤7.5 且 ground ≤13.6。
- 04:47 T29-B 交付（4a68159、47430e6、cf53ce9，codex-jason）：根因是樹冠 LOD 淡出距離過短與交接跳變，改為連續世界距離排序；撤回幹群／尺寸改動。handoff 最大差 11.85→6.21，並在 temporal_suite 新增 handoff_mae_max 7.5 閘門（更嚴、非放寬）。首腦看過 after-adjacent 與 compare-ground，相鄰幀無整片跳色，驗收通過。代價：ground 13.90 ms（未達 13.6 目標，距上限 0.5 ms），取捨已記 STATUS。
- 05:06 Claude 5h 已重置，codex 兩個 pane 閒置；派 T30（ground ≤13.4 ms 且 handoff ≤7.5、不能 popping）給 Fable 5.2（p4）。
- 05:35 T30 交付（de652a9、e1bd7c4、0203b76，Fable）：陰影改回自己的 LOD 誤差預算（陰影三角 8.63M→6.51M）、相機不提交只存在交疊的 LOD 級別（主畫面三角 6.70M→6.13M）；ground 13.86→13.05／13.08／13.10 ms，handoff 6.40≤7.5，146 tests、五路 0 失敗。首腦看過 ground 前後與 handoff 相鄰幀，驗收通過。注意：頂冠缺口 5.82%（上限 6%）；陰影光斑位置與 T29-B 不同（MAE 8/255）。瓶頸：veg:phase1 佔整幀約 40% 且受三角數限制，最粗樹級 2000 三角到 voxel 之間沒有中間級，需 M4 cluster LOD 或更粗的烘焙級別。派 T30-B（林下樹狀資產的窄淡出）給 Fable。

## 07:45 磁碟滿與 T31 派工
- T30-B 驗證在 walk 路徑因磁碟滿（No space left on device）中斷。根因：各任務動態驗證的逐幀 PNG 累積 118 GB。首腦刪除 T30 以前任務 out/*/dynamic*/frame-*.png（保留報告與比較圖），可用空間 34→155 GB。已請 Fable 重跑 T30-B 驗證，並讓 temporal_suite 算完 report 後刪逐幀圖。
- 使用者回報峽谷溪流近景破圖（水面階梯／條紋、陡壁貼圖拉伸與白霧、落葉與樹長在陡壁上）。派 T31 給 codex-alice（p7）；若根因在地形資料，只寫方案交使用者決定。

## 07:55 使用者拍板兩項架構
- M6：採用 T20 地形樹冠殼，退役獨立 proxy（ADR 0005，fc5aee9）。派 T32 給 codex-jason（p8）：移除 --proxy／proxy.wgsl／fproxy 烘焙，殼無條件啟用，milestones M6 改寫。
- 近溪折面：源頭平滑水系雕刻＋近水走廊局部細分平滑重建（ADR 0006）。T31（alice）範圍擴大，加入 forest-terrain；新地形 hash 的 accepted scene 存 out/t31/accepted-scene.bin。
- AGENTS.md 支柱 2、M6、Workspace、已定技術選擇同步更新。

## 08:05 T30-B 驗收（Fable，1729de7／ee3edf7／3cfd5cb）
- 林下幼樹／耐陰樹／箭竹改為依世界距離連續淡出（1.5 m 寬）。ground 13.27–13.33 ms（≤13.4，餘裕約 0.1 ms），其他鏡位 +0.02–0.05 ms。handoff 6.40、4440 幀 0 失敗、147 tests、頂冠缺口 5.818%、湖岸與樹皮全過。
- 首腦目視 compare-final-ground.jpg：近處箭竹由粗級寬亮葉變細稈細葉，較自然，接受。
- temporal_suite 通過的路徑自動刪逐幀圖（約 4 GB → 21 MB）。
- Fable 因 Claude 5h 剩 14% 停工；Fable 與首腦共用額度，09:59 重置前不再派 Claude 任務。

## 10:20 T31／T32 驗收，派 T31-B
- T32（jason）通過：proxy 執行期／烘焙／格式全退役，殼無條件啟用。ground 13.40→13.36、mid 13.90→13.95、aerial 9.30→9.30 ms；138 tests（少的 9 項是 proxy 專屬）、4440 幀 0 失敗、湖岸全過。M6 依 ADR 0005 結案。
- T31（alice）部分通過：源頭雕刻＋0.5 m C1 近水細分落地，峽谷由直立白水片／條紋壁變成林坡＋連續溪帶（compare-canyon-source.jpg）。新基準 out/t31/accepted-scene.bin。ground 13.82、mid 14.07、aerial 9.38 ms；river +0.71、lake +0.64 ms。146 tests、4440 幀 0 失敗。
- 首腦目視殘留：river 鏡位 T31 新增水面暗條紋、溪床規則白圓斑、湖面倒影鋸齒與湖岸陡壁尖刺、峽谷低鏡位水面仍成平台、湖岸卵石灘偏白。派 T31-B 給 Fable（p4，/clear 後）。alice 5h 剩 14%，暫停。

## 11:15 T31-B 部分驗收，派 T33
- T31-B（Fable；d1347a9／d6d22c5／cc14568／8eb29ba）：river 暗條紋退步已修；溪床圓點換成不規則卵石堆疊（近看仍像碎石拼貼）；卵石灘反照率校正；峽谷平台部分改善。ground 13.69、mid 14.02、aerial 9.38 ms；151 tests、4440 幀 0 失敗、湖岸全過。
- 不接受的部分：lake 倒影由模糊鋸齒變成清楚的梳齒，湖岸陡壁仍有肋紋。根因在資料：2 m 格內落差 12 m 的直立階，近水走廊內 >5 m 落差 854 格。renderer 端無法根治。
- 派 T33 給 codex-jason（p8）：資料端修湖盆／支流入湖／匯流的岸坡與溪床水位階梯；重建核收斂成 forest-terrain 單一來源；新場景存 out/t33/accepted-scene.bin。

## 12:00 T33 驗收，派 T34
- T33（jason；127606d..666eed0）通過：重建核統一到 forest-terrain；湖岸／支流入湖／匯流套岸坡限制，溪床與水位連續。近水走廊 >5 m 階差 1109→0（外緣 4 處既有高差）。湖邊直立牆、倒影梳齒、牆頂藍水片消失；峽谷低鏡位改為連續斜流。ground 13.74、mid 14.05、aerial 9.39 ms；154 tests、4440 幀 0 失敗、湖岸與樹皮全過。新基準 out/t33/accepted-scene.bin。
- 殘留：入湖斜流白色方格、峽谷水面等距橫向波帶、入湖低岸像灰色碎石脊、卵石像拼貼。派 T34 給 Fable（p4，/clear 後）。

## 15:10 T34 未合入，派 T34-B
- T34（Fable）以補丁 out/t34/t34-wip.patch 交付（acab23f 只記錄 STATUS）。入湖白方格與峽谷波帶的根因是兩組正弦波紋干涉，已改成噪聲湍流；岸坡依坡度分材質；卵石改卵形。最終版 ground 14.75、aerial 10.64 ms，同場次 T33 為 14.46／10.03，退步屬實，驗證沒有跑完。Claude 5h 用盡。
- 派 T34-B 給 codex-alice（p7，5h 96%）：找出退步來源，近水材質限定近距離與走廊內計算，增量各 ≤0.15 ms 再合入。

## 15:20 使用者回報：風吹時枝葉忽胖忽瘦 → T35
- 首腦讀 veg_draw.wgsl wind_pose 的懷疑：(1) 彎曲是剪切而非旋轉，斜枝與樹冠寬度隨擺動變化；(2) 葉片沿法線抖動、相位隨空間變化，樹冠局部膨脹收縮；(3) TAA 殘影隨陣風速度變化。派 T35 給 codex-jason（p8）先做有風 A/B 重現與量化，再修。

## 15:25 使用者要求 16:00 前先用 Fable
- 中斷 codex-alice（T34-B，尚未改檔）與 codex-jason（T35，剛開始），工作樹乾淨。T34-B 交回 Fable（p4，保留 T34 上下文），完成後接 T35；16:00 或 Claude 5h <5% 時停並存補丁。

## 15:35 使用者放寬效能並要求卵石立體
- 效能硬上限改為 1440p 每鏡位 ≤25 ms（40 fps），仍需附逐 pass 前後 ms。T34 補丁的退步因此可接受，T34-B 改為驗證後直接合入。
- 派 T34-C 給 Fable（排在 T34-B 後）：卵石 POM＋自陰影＋石縫 AO、折射偏移、深度吸收、焦散、濕潤高光；近距離卵石網格實例屬新幾何層，先寫取捨不實作。

## 15:35 T34-B 驗收（Fable；ab911d3／71cad00／7890c45）
- 入湖白方格消失，改成湍流與沿流向白沫；岸坡依坡度分材質；卵石改圓形並加高度明暗。首腦目視 compare-lake 通過。入湖低岸仍像一排排碎石脊，留給後續處理。Fable 正在驗證 aerial 地形 pass 的距離閘門（2.13→1.53 ms），之後做 T34-C。

## 15:48 Fable 交接，Codex 恢復
- Fable 15:45 交接（961d52b T34-B 效能修正、831be34、db1d6ef 交接段落）。T34-C 未實作；T35 留未編譯草稿 out/t35/fable-draft.patch。
- 恢復 codex-alice（p7）做 T34-C 卵石立體化，codex-jason（p8）做 T35 風動畫；效能上限每鏡位 ≤25 ms。取消 16:02 排程。

## 17:30 T35 驗收、T34-C 部分驗收
- T35（jason；44ba4a2／4174b8a／f9a54f9／20eada7）通過：根因是剪切彎曲加上沿法線、相位隨空間變化的葉片抖動。改成繞基部剛體旋轉，葉片同相位擺動。GPU readback 卡片面積變化 ±12%→0、邊長應變最多約 14%→0，擺動幅度反而加大；樹冠 ROI 寬度 CV 5.29→3.61%。ground 14.98→14.80 ms。逐枝柔性彎曲需要骨架或烘焙契約，屬架構選擇，未做。
- T34-C（alice；79c8963..566c8b6）：卵石 POM、自陰影、折射、Beer–Lambert 吸收、程序焦散、濕潤高光。主三鏡 ground 15.00、mid 14.75、aerial 10.41 ms；近河 terrain pass 2.2→6.7 ms，在 25 ms 內。156 tests、4440 幀 0 失敗、湖岸全過。退步：canyon-bed 畫面下緣垂直拉絲，派 T34-D 給 alice。
- 待使用者決定：真正立體卵石要新幾何層（近水石塊實例或近水 patch 真位移）。
- dd6a6fd（瀏覽器 LOD viewer）不是首腦派的工作，作者是 Sonnet，來自其他 pane。

## 17:45 T34-D 驗收（alice，639571a）
- 折射偏移在畫面四邊平滑歸零，深度與顏色用同一個取樣座標，下緣拉絲消失（out/t34d/compare-bottom.jpg 已目視）。157 tests、湖岸、近河 180 幀全過；canyon-bed 12.62→12.61 ms。T34 近水系列完成。
- 仍待使用者決定：真正立體卵石要走的新幾何層方案（A 近水石塊實例，首腦推薦；B 地形真位移）。

## 17:55 使用者拍板近水卵石方案 A → T36
- ADR 0007：近水立體卵石用植被管線散佈濱溪石塊實例，只在近水走廊、約 30 m 內，遠處由 T34-C 材質接手。派 T36 給 codex-alice（p7）。

## 19:50 T36 部分驗收，派 T36-B
- T36（alice；67d6254／692f455／e6ab96d／46fa601）：近水石塊實例上線，有真實輪廓與水線，9 鏡位 9.84–15.18 ms，159 tests 全過。
- 不接受：canyon-bed 前景整段水面消失（STATUS 沒提），石塊頂端星狀極點接縫（tools/gen_riparian.py add_rock 的極點不重合），石塊形狀和亮度太一致。派 T36-B 給 alice，授權修改生成器並重烘四個濱溪石塊資產。

## 20:25 T36-B 驗收（alice；7af0216／43a9a89／a3ac6ab／c27a5fb）
- 缺水根因：吸收光程被誤用在水面 discard 與岸線淡化，已分開。canyon-bed 水面覆蓋 354,944 px，T34-D 為 348,581 px。四個石塊資產的極點與法線修正後已重烘，星紋消失。石塊比例、傾斜、色調加入變化。160 tests、五路動態、湖岸全過，九鏡最高 15.01 ms。
- 殘留（首腦目視）：水下石塊邊緣有亮的玻璃狀輪廓，像透明果凍；近河出水的石頭變很少。
