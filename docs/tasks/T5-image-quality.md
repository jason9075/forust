# T5 畫面寫實度：TAA、近場 GI、林床、色調

你擁有：`crates/forest-render/`、`crates/forest-app/`。其他目錄唯讀。T4 的延續。

## 目標

T4 的森林已經能跑，但還不像照片。這輪把 ground 視角做到「第一眼像實拍森林」，同時守住效能。對照現在的 `out/m2/ground.png`：整體發灰泛白像起霧、地面是平塗的灰色水泥、草與地被太稀、樹冠沒有體積感、葉片邊緣鋸齒。

## 交付

1. **TAA**（葉片是 alpha-test 的高頻內容，沒有它不可能寫實）：jitter、motion vector（含風動畫的頂點位移）、history 重投影 + 鄰域 clamp（variance clipping），樹葉不可鬼影、不可糊掉。TAA 後加輕量銳化。hashed alpha / alpha-to-coverage 與 TAA 配合，讓遠處樹冠穩定。
2. **近場 screen-space GI（M8 的前半）**：GTAO 或 visibility-bitmask 式的 AO + 一次間接光（SSIL，多重彈跳近似），半解析度 + 時間累積 + 深度感知上採樣。加 screen-space contact shadow 補 CSM 解析不到的葉片微陰影。環境光要被 AO 正確遮蔽——林下應該暗而飽和，不是灰。
3. **林床與地被**：地面要被蓋滿。草 / 蕨 / 地被 / 落葉 / 枯枝在林間空地與林緣密集成片（近處每平方公尺數十株，隨距離平滑稀疏並由地形材質的顏色接手，交界看不出來）。地形林床材質改用資產庫的真實貼圖（`dead_leaves`、苔蘚、地被資產裡的 base color / normal；需要新的烘焙資產就自己用 `forest-bake` 烘到 `out/t5-baked/`，manifest 放 `out/t5/`），加上微起伏與濕度造成的深淺變化。
4. **色調與大氣**：近處不該有霧（空氣透視從幾百公尺外才明顯）；修掉泛白。檢查自動曝光、tonemap 對比與飽和度、天空環境光強度、葉片 albedo 與透光量是否合理（葉片 albedo 約 0.05–0.15 線性綠，不是粉白）。陽光光斑與陰影的亮度比要像真實林下（約 10:1 以上）。可加薄的體積光（god rays，低解析 froxel 或螢幕空間）若成本 ≤ 0.5 ms。
5. Hero 樹：T2 的格式 v2（整棵合併 LOD）完成後首腦會通知你；屆時接上，用帶葉的溫帶樹種取代尤加利。通知來之前先做上面四項。

## 完成條件

- fmt / clippy / 測試通過（`-p forest-render -p forest-app`，執行一律 `tools/capped`）。
- ground、mid、aerial、逆光四張截圖親眼看過並反覆迭代。自問：把 ground 截圖混在森林照片裡，會不會一眼被認出是 CG？會的話找出最假的一項修掉，再看一次。至少迭代到上面列的五個毛病（發灰、水泥地、稀疏、無體積感、鋸齒）都不存在。
- TAA 穩定性：相機沿固定路徑連續移動 60 幀存首尾與中間幀，確認無鬼影、無閃爍（另存一張相鄰兩幀的差異圖檢查）。
- 效能（3080 Ti、1440p、headless）：ground ≤ 11 ms、mid ≤ 11 ms、aerial ≤ 6 ms；各新 pass 的毫秒列表。超標就優化到達標。
- 數據與截圖寫進 `docs/milestones.md`「T5」段落；完成時用 `tools/discord-post "說明與數據" 圖檔...` 把四張圖傳給使用者。

## 約束

- 不要 `git commit`；別人的目錄不要動，需求列在最後報告。
- 完成後最後一則訊息：做了什麼、量測數據、已知缺陷。
