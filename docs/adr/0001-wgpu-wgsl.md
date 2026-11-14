# 0001 圖形後端用 wgpu，shader 用 WGSL

狀態：已採納（2026-11-14，使用者拍板）

## 決策

執行期用 `wgpu`（Vulkan 後端、原生桌面），shader 用 WGSL。

## 理由

- 內建驗證與 naga：shader 與 API 誤用在建置或啟動時就有明確錯誤，本機沒有 Vulkan validation layers / glslc 也能開發，agent 可自行除錯。
- compute、`multi_draw_indirect_count`、GPU timestamp query 都可用，足以支撐 GPU-driven 散佈與剔除。

## 取捨

- mesh shader 在 wgpu 仍屬實驗性。cluster LOD（M4）先以「compute 剔除叢集 + indirect draw」實作，不依賴 mesh shader。
- 替代方案 `ash` + GLSL/Slang：功能完整、效能上限較高，但程式碼量與除錯成本高。若 M4 之後量測證明 wgpu 是瓶頸再重議。
