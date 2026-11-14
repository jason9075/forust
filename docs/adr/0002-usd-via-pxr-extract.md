# 0002 以 Python pxr 抽取 USD，Rust baker 處理幾何

狀態：已採納（2026-11-14，使用者拍板）

## 決策

`tools/` 下的 Python 腳本用 `pxr`（OpenUSD 參考實作）把 USD 的網格、材質、貼圖、`PointInstancer` 抽成簡單的中間檔；Rust 的 `forest-bake` 讀中間檔，產生執行期格式（`forest-asset`）。執行期不碰 USD，也不依賴 Python。

## 理由

Rust 原生 USD crate 對 usdz、PointInstancer、UsdPreviewSurface 支援不完整；pxr 相容性最穩且本機已安裝。

## 取捨

烘焙流程多一個 Python 依賴與一層中間格式。
