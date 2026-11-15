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

## 2026-11-16 複核：維持 wgpu

使用者複核後決定維持 wgpu。依據：目前瓶頸是植被主 pass 的葉片 alpha 測試與 overdraw（像素著色成本），與圖形 API 無關；GPU-driven 架構下 wgpu 的 CPU 端成本可忽略。

已知上限：mesh shader 仍屬實驗性、沒有 64-bit atomic 貼圖寫入（做不出標準的 compute 軟體光柵化）、沒有 sparse／virtual texture、bindless 只有部分支援。架構以「近景 cluster LOD、中遠景 voxel」處理小三角形，繞開了軟體光柵化的需求。

重新評估的條件：M4 cluster LOD 執行期實測出小三角形光柵化是瓶頸時，只對該 pass 透過 `wgpu-hal` 使用原生 Vulkan，其餘維持 wgpu；不整體改寫成 `ash`。
