# 0005 M6 極遠景採用地形樹冠殼，退役獨立 proxy 網格

狀態：已採納（2026-11-17，使用者拍板）。取代 0004 中 `forest.fproxy` 作為 M6 執行期表徵的部分；`.fvox` 部分不受影響。

## 問題

M6 要求極遠景（約 2.4 km 外）不讀逐棵 transform。曾有兩條路並存：

- **獨立 proxy 網格**（0004 的 `forest.fproxy`，`proxy.wgsl` 殼＋march）：T25 重烘後首次真正繪製，但 1440p 強制開啟時 ground 16.65／mid 15.84／aerial 11.73 ms，三項都超過上限（14.4／15.3／10.3），遠稜鋸齒也比 fallback 明顯。
- **地形樹冠殼**（T20）：proxy 停用時，2400→3000 m 間地形頂點抬到冠頂殼，片元沿視線走 12 m `crown_cells` 樹冠場，稜線缺口在 depth prepass 丟棄；主 terrain pass 以 Equal 比對 prepass 深度。T20–T30 一直是預設路徑，五路動態驗證與效能閘門都在這條路徑上通過（T30：ground 13.05／mid 13.94 ms）。

## 決定

M6 的正式表徵是**地形樹冠殼**：它是區塊化、無實例資料的宏觀表徵（資料來源是地形林相／樹密度圖層與 `canopy_mood`），符合支柱 2 的極遠景要求，只是不以獨立網格承載。

- 執行期 proxy 路徑（`--proxy`、`forest_proxy.rs`、`proxy.wgsl`）與 baker 的 `forest.fproxy` 輸出退役移除；`proxy_recipe_hash` 等只為它存在的 helper 一併移除。
- 地形殼不再以「proxy 未載入」為條件，而是無條件啟用。
- 架構契約（沿用 T20／T23）：terrain prepass 與主 shading pass 共用同一個 `vs_main`，主 pass 以 Equal 比對 prepass 深度；改任一邊必須同步改另一邊。

## 取捨

- 放棄獨立 proxy 的優點：可單獨烘焙更精細的遠景樹冠形狀、可脫離地形網格解析度。若之後遠稜剪影需要更精細，先在殼的 march／`crown_cells` 上改進；要重新引入獨立網格，需新 ADR 並證明效能不超上限。
- 好處：少一條要維護的渲染路徑與一份會因地形／recipe 變動而失效的烘焙檔；與地形同源，不會有 proxy／地形交接色差或過期 hash fallback。
