# 0004 以 sidecar 儲存樹木 voxel 與山景 proxy

狀態：已採納（2026-11-14，M5/M6 烘焙端；執行期接線另行完成）

## 問題與替代方案

M5 需要逐資產樹冠體積資料；M6 需要不讀逐棵 transform 的區塊化山景表徵。
目前 `.fasset` v2 以 312-byte header、既有表格與固定 64-byte 幾何 footer
描述原型、實例、CLOD 及整棵樹 LOD。把兩種資料直接塞入既有區段會改變
既有 reader 的範圍假設；提高 `.fasset` 主版本則會迫使所有近景資產同步重烘。

替代方案包括：增加 `.fasset` 主版本、在主檔加入可選 extension table，或
以獨立 sidecar 發布。此階段選 sidecar：近景 reader 保持 v1/v2 相容，沒有
voxel/proxy 的資產仍可載入，遠景資料可獨立重建與 mmap。sidecar 以資產輸入
hash 或地形生成 hash 綁定來源；檔案個別以暫存檔加 rename 發布。兩個檔案
不是跨檔原子交易，載入端應驗證 hash，缺檔或 hash 不符時退回上一層 LOD。

## `.fvox`：每棵樹的體積表徵

一個 `<asset-id>.fvox` 對應一個 `.fasset`，由 M5 baker 選用最細的整棵樹
LOD；無整棵 LOD 時使用來源最低 level 的網格並依原型實例展開，套用與整棵
LOD 相同的四百萬面工作上限。所有點位於資產本地 Z-up 公尺座標。

檔案由固定 128-byte little-endian header 和緊接其後的 RGBA8 dense volume 組成。
header 欄位順序為：`magic[8] = FVOX1`、`version:u32`、`header_bytes:u32`、
`file_bytes:u64`、`asset_hash[32]`、`bounds_min:[f32;3]`、
`bounds_max:[f32;3]`、`dimensions:[u32;3]`、`cell_size:[f32;3]`、
`data_offset:u64`、`data_bytes:u64`、`channel_layout:u32`、
`generator_version:u32`。
體素順序為 x 最快、再 y、最後 z。每軸最多 96 cells，單一 cell 4 bytes。

RGBA 的 RGB 是幾何取樣所得的材質 base-color factor 平均值；A 是葉片卡與
枝幹表面的近似光學密度。此首版不解碼 BC7 貼圖像素，因此不保留貼圖的精確
色彩或 cutout alpha；渲染端應把它當作中遠景體積資料，而非貼圖替代品。
零密度 cell 的 RGB 為零。格式與通道改變提高 sidecar 版本；體素取樣或密度
演算法改變提高 `generator_version`，舊快取由 reader 判為無效並重新烘焙。

## `.fproxy`：無實例資料的區塊山景

`forest.fproxy` 代表一次地形生成結果；其 128-byte header 記錄生成 hash、
世界原點、體素尺寸、每區塊維度、全域網格維度、區塊數與區塊表／資料偏移。
header 後是按 `(z,y,x)` 排序的 24-byte chunk records，每筆含
`data_offset:u64`、`data_bytes:u32`、`coord:[u32;3]`，再後面是非空區塊的
RGBA8 dense cells。v1 固定每區塊 `16×16×16` cells，cell 寬 16 m，x 最快；
只輸出至少有一個非零 A 的區塊。空區塊由未列入表格表示。

每個 proxy cell 由 terrain 的高度、樹木散佈遮罩、moisture 與 `forest_character`
產生，不使用樹木實例或資產 transform。RGBA 為 `R=forest_character`、
`G=moisture`、`B=tree density`、`A=冠層佔據率`。冠層相對地面約落在 3–26 m，
以垂直剖面調整 A；proxy 是供極遠景著色與遮擋的低頻森林包絡，不表達單棵
樹形、精確地表遮蔽或季節材質。首版目標地形為 4096²、2 m/texel、900 m
落差，網格尺寸以向上取整覆蓋整個高度範圍。

## 驗證、取捨與後續

讀取 API 必須檢查 magic、版本、固定 header 大小、檔案總長、hash、維度上限、
乘加溢位、偏移對齊／範圍、區塊排序與每區塊資料長度；不依磁碟 count 配置
未受限的陣列。writer 先驗證輸出，再以同目錄暫存檔原子 rename。

sidecar 會多出檔案管理與 hash 驗證工作，但避免改寫近景契約，也讓 M5/M6
可獨立烘焙。16 m proxy 與 base-color factor voxel 都是首版近似；renderer
接線時必須確認距離切換、色彩解碼與透明度表現，再用畫面量測決定解析度或
密度模型是否需要升版。
