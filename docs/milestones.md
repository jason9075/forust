# Milestones

各 milestone 的截圖路徑與量測數據。每個 agent 只編輯自己的段落。

M6 最新定案為地形樹冠殼（ADR 0005、T32，見下方 M6 段落）。早期 T5／T6 的 `--proxy` 與 `forest.fproxy` 數據僅保留為歷史，該獨立路徑已移除。

## 2026-12-13 M1 湖泊東北側匯流、岸線與碎浪（ADR 0006）

預設種子 1，4096² @ 2 m。由 (4724, 2854) 沿連續下坡接到 (4674, 2854)，重算下游集水面積。以 Y = 2540 至 2848 m 每 2 m 橫切一次，X ∈ [Y + 1780, Y + 1890)，有兩條水道的斷面由 155/155 降至 0/155，全部保有一條。全圖水域面積 590,956 → 569,680 m²，水面三角形 5,133,932 → 4,958,498。湖泊出口 XY 不變，水位 1.63773 → 1.63667 m。新版 `water_diagnostics` 在 512²、1024²、2048²、4096² 的流向乾地、逆流、內部堵塞均為 0。另測種子 2、3、7、42、123、2026 的 512² 地形，均無內部堵塞。新增跨山脊拒絕匯流、斜向河段與預設入口斷面測試，乾岸共頂點測試涵蓋遠景高度。

固定相機重建使用者截圖，`high` 位置 (4018, 2155, 742) 朝 (4500, 2610, 90)，`close` 位置 (4526, 2700, 116) 朝 (4504, 2677, 98)。停用泡沫時白色拖痕消失，保留反射。近景另錄 768×480、60 Hz、關風的 165 幀，捨棄前 24 幀。溪面中央區域 [270, 490) × [230, 410) 的 8 bit 灰階 >205 占比 44.3% → 7.2%。各像素扣除時間平均後，間隔 75 幀的平均乘積除以總變異為 0.95 → −0.12，舊版 1.25 秒重複圖案已打散。這是畫面量測，會同時受地形、光照與泡沫改動影響。

RTX 3080 Ti、Vulkan、2560×1440、基準海拔 1,900 m，兩版分別重新生成場景，300 幀捨棄前 30 幀，GPU timestamp 單位 ms。對照圖和影片在 `out/river-fix/{high.jpg,close.jpg,flow.mp4}`，逐 pass JSON 在 `out/river-fix/{before,final}-shots/*-bench.json`。

| 相機 | GPU 幀 | water | water:copy | terrain | pass 合計 |
| --- | ---: | ---: | ---: | ---: | ---: |
| ground | 13.8110 → 13.8626 | 0.5720 → 0.5551 | 0.1385 → 0.1402 | 0.9406 → 0.9396 | 12.2616 → 12.2972 |
| mid | 12.6016 → 12.5390 | 0.4639 → 0.4468 | 0.1197 → 0.1279 | 1.1700 → 1.1787 | 10.6193 → 10.6443 |
| aerial | 9.2665 → 9.1375 | 0.6177 → 0.6023 | 0.1081 → 0.1080 | 1.9620 → 1.9639 | 7.8216 → 7.8117 |
| high | 12.7460 → 12.2530 | 5.0958 → 4.6752 | 0.1450 → 0.1500 | 1.0846 → 1.0550 | 11.3135 → 10.8372 |
| close | 18.4246 → 17.6527 | 1.7030 → 1.2469 | 0.1126 → 0.1126 | 7.6908 → 7.3922 | 15.8806 → 15.2879 |

第一次新版 ground 與 GPU 測試重疊，總幀 14.0319 ms，表列獨立複測。ground 整幀比原版增加 0.052 ms，水面 pass 減少 0.017 ms。單次取樣不足以把整幀小幅波動歸因於特定 pass。

## 2026-12-13 M4 台灣紅檜樹冠與根部重製

`taiwan_red_cypress_01` 保留 38 m 高、3.1 m 名義胸徑、原紅檜樹皮與鱗葉貼圖。十支主枝向外伸展再上揚，各自形成高低不同的次冠。2,136 束扇形枝片沿側枝交錯下垂，取代懸空的矩形葉束。主幹以不規則縱溝接到根脊，固定樹皮的環向 UV。樹基保護高度 1.30 → 1.32 m，涵蓋量化後的胸高環。L1 與 L2 有不同的簡化拓撲，L2 的 124 面保護區到 L3–L6 全數保留，頂點差 ≤0.37 mm。

獨立三角形 8,816 → 16,896，USD 展開 1,299,656 → 1,054,506。Viewer L0–L6 繪製面數由 1,295,554 / 649,824 / 5,834 / 5,834 / 5,834 / 4,000 / 2,000 變為 1,041,372 / 7,548 / 6,012 / 6,012 / 6,012 / 3,996 / 2,000。960² 正交側視每 45° 取樣，整株平均投影 120.79 → 220.33 m²，W3 對原型平均 IoU 0.689 → 0.762，W1 則由 0.926 降至 0.841，簡化時枝片內部空隙仍有差異。烘焙三向各級覆蓋偏差最大 1.47%。

重建順序為 `tools/capped -- python3 tools/gen_t11_assets.py --only taiwan_red_cypress_01`、`tools/capped -- python3 tools/spray_cards.py taiwan_red_cypress_01`，以產生的單株 JSON 更新 generation.json 同名條目，再用 forest-bake 依 manifest 重烘 .fasset 和 .fvox。對照與數據在 `out/redesign-cypress/` 的 `cypress.png`、`crown-comparison.jpg`、`lod-comparison.jpg`、`base-comparison.jpg`、`base.json` 與 `metrics.log`。

RTX 3080 Ti、Vulkan、2560×1440，基準海拔 1,900 m。初測中景與鳥瞰遇其他 GPU 工作，以下以固定執行檔、同場景快取交替重測。各組均扣除前 30 幀暖機，GPU timestamp 單位 ms，逐 pass JSON 與截圖在 `out/redesign-cypress/{old,new}/`。前三個固定相機各跑 300 幀，ground 未提交紅檜，中景與鳥瞰僅見 voxel。另選散佈位置 (4564.48, 3755.22) 的紅檜，以兩個冠層近景 portrait、detail 各跑 180 幀，再以 portrait 複測 600 幀。引擎對照圖為 `forest.jpg` 與 `forest-detail.jpg`。

| 相機 | GPU 幀 | veg:phase1 | shadow:veg | veg:voxel1 | pass 合計 |
| --- | ---: | ---: | ---: | ---: | ---: |
| ground | 13.3575 → 13.3627 | 4.2084 → 4.2071 | 1.5825 → 1.5511 | 0.8007 → 0.8032 | 12.0895 → 12.0612 |
| mid | 12.2412 → 12.2140 | 0.8383 → 0.8391 | 0.4864 → 0.4918 | 2.7035 → 2.7027 | 10.6130 → 10.6263 |
| aerial | 8.8916 → 8.8822 | 0.0001 → 0.0001 | 0.0042 → 0.0040 | 0.9275 → 0.9223 | 7.7825 → 7.7772 |
| portrait | 14.0926 → 14.7687 | 4.0958 → 4.1763 | 1.3053 → 1.3185 | 1.9836 → 1.9754 | 12.8600 → 13.0992 |
| detail | 12.9846 → 12.9093 | 3.8415 → 3.7737 | 1.3694 → 1.3803 | 0.8469 → 0.8195 | 11.5913 → 11.4659 |
| portrait600 | 14.4056 → 14.6620 | 4.2375 → 4.1668 | 1.3141 → 1.3145 | 1.9977 → 1.9846 | 12.9959 → 13.0860 |

三個固定視角整幀差距皆小於 0.03 ms。portrait 複測整幀仍多 0.26 ms，逐 pass 加總多 0.09 ms，其中植被主繪製少 0.07 ms。detail 整幀少 0.08 ms。forest-asset、forest-bake 的 fmt、Clippy、27 項 Rust 測試及 tools 的 30 項 Python 測試通過。新增測試逐束檢查枝片起點與枝軸距離、胸徑、樹冠高度分布與面數。

## 2026-12-13 M1 溪流排水與流向（ADR 0006）

`forest-terrain` 在整平水面後修正局部低點，再由實際水面重算流向、速度、碎浪。無逐幀 CPU 迴圈或新增渲染 pass。診斷命令為 `tools/capped -- cargo run --release -p forest-terrain --example water_diagnostics -- out/hydro/verify-4096 4096`，流速以 XY 交錯、公尺每秒寫入 `velocity-xy.f32`。

預設種子、8,192 m 見方。非湖泊、非邊界的溪流點取流向最近的八鄰格，停流、指向乾岸或未嚴格下降都算失敗。逐點沿八鄰格追蹤至湖面或邊界，會在同一張圖上交叉驗證。新舊水域遮罩逐格相同。

| 解析度 | 內陸溪流點 | 單步失敗 | 可達湖或邊界的內陸溪流點 |
| --- | ---: | ---: | ---: |
| 512² | 4,601 | 389 → 0 | 3,741 → 4,601 |
| 1024² | 10,176 | 795 → 0 | 8,275 → 10,176 |
| 2048² | 34,020 | 1,036 → 0 | 31,372 → 34,020 |
| 4096² | 138,004 | 3,821 → 0 | 120,852 → 138,004 |

4096² 全圖直接指向乾岸 942 → 0、逆坡超過 1 mm 2,661 → 0。147,739 個濕格中 680 個水位上調，最大 1.247 m。102 個非湖泊靜止點全在邊界。局部流向圖 `out/hydro/flow.png` 取衝突集中的 (4768, 1824) m。相同解析度重跑，水位、水深、流速輸出逐位元相同。另以第三個參數指定種子 2、3、7、42、123、2026，512² 的 blocked_interior 都為 0。未驗證任意孤立濕區或流量守恆。

RTX 3080 Ti，2560×1440，基準海拔 1,900 m，300 幀去除前 30 幀，GPU timestamp 單位 ms。截圖及各 pass JSON 在 `out/hydro/{oldbench,drainbench}/`。

| 相機 | 總幀 | water | water:copy | terrain | pass 合計 |
| --- | ---: | ---: | ---: | ---: | ---: |
| river | 12.8010 → 13.1484 | 2.0705 → 2.0405 | 0.1664 → 0.1936 | 0.6512 → 0.6583 | 11.2084 → 11.2386 |
| ground | 13.4139 → 13.9838 | 0.5761 → 0.5731 | 0.1307 → 0.1280 | 0.9576 → 0.9438 | 12.0424 → 12.4082 |
| mid | 12.2309 → 12.8312 | 0.4613 → 0.4624 | 0.1176 → 0.1322 | 1.1714 → 1.1770 | 10.6346 → 10.6367 |
| aerial | 9.2926 → 9.3783 | 0.6198 → 0.6166 | 0.1079 → 0.1081 | 1.9670 → 1.9556 | 7.8265 → 7.8166 |

第一輪水面繪製差異 −0.0300 至 +0.0011 ms。總幀時間上升 0.9–4.9%，其中 mid 的 pass 合計只增加 0.0021 ms，ground 的 veg:phase1 和 shadow:veg 分別增加 0.1990 和 0.1502 ms。地形診斷一次生成 10.31 → 11.13 s，峰值記憶體 1,446,384 → 1,453,128 KiB，背景編譯與測試負載不同，無法把總差異歸因於水文。

複測時紅檜資產已更新，ground 兩版皆 84,630 clusters（首輪兩版皆 84,400）。river 的第一組複測因新舊資產相差一個 cluster 而排除，另凍結同一份資產快照重測。新版水文先跑，表格仍列舊 → 新。ground 見 `out/hydro/{old-repeat,drain-repeat}/`，river 見 `out/hydro/{old-fixed,drain-fixed}/`。ground 的 veg:phase1 增加 0.1967 ms，terrain:depth 增加 0.0577 ms。距地面相機最近的床面高度變化約 855 m，兩輪 ground 截圖同組逐通道絕對差平均皆低於 0.00001（8 bit）。水面繪製未見對應增幅，總幀時間差的來源未能確定。

| 相機 | 總幀 | water | water:copy | terrain | pass 合計 |
| --- | ---: | ---: | ---: | ---: | ---: |
| ground | 14.0126 → 14.3156 | 0.5757 → 0.5739 | 0.1416 → 0.1268 | 0.9476 → 0.9433 | 12.3707 → 12.5941 |
| river | 21.9492 → 19.6707 | 2.0656 → 2.0440 | 0.1656 → 0.1263 | 0.8124 → 0.7646 | 12.8680 → 12.3210 |

固定資產的河景複測兩版皆 84,631 clusters。GPU 總幀時間和 pass 合計差距升至 7–9 ms，這一輪無法據以宣稱整體加速。兩輪河景 water pass 的變動均小於 0.04 ms。格式、Clippy 與 forest-terrain 41 項測試通過。

## 2026-12-13 M2 林下分佈檢查與箭竹修正

修正箭竹喜光與群落尺度被覆寫（ADR 0011）。基準海拔 1,900 m，8,192 m 見方，`--species-census` 每格 16 × 16 m。前後 262,144 格的環境資料及每種喬木株數逐格相同，喬木共 1,873,472 株。林下層總數由 149,010,778 降為 127,126,505（−14.7%）。普查計算散佈候選通過後的數量，未套用串流容量和執行期密度。下列分組以格心環境和格內樹數近似，單位為每 100 m² 箭竹叢數。

| 區域 | 格數 | 改前 | 改後 |
| --- | ---: | ---: | ---: |
| 2,400–2,800 m，喬木 ≥5 株 | 91,906 | 109.33 | 38.45 |
| 同帶無喬木，草坡值 <0.1 | 3,343 | 73.81 | 43.83 |
| 芒草坡值 >0.8 | 4,726 | 41.54 | 8.28 |
| 高於 2,750 m，喬木帶覆蓋值 <0.2 | 592 | 80.40 | 73.70 |

第一組名稱含 fern 的實例由 108.99 增至 123.53，第三組芒草由 154.61 增至 161.09。按 lod-viewer 80 m 方窗、各物種除以所屬層密度上限的排名，箭竹第一的格數佔比由 58.80% 降至 6.75%，此指標不代表地表覆蓋率。資料與圖在 `out/dist/{old1900.*,new1900.*,map.png,ground.png}`。

RTX 3080 Ti、2560×1440、同基準海拔、各 300 幀去掉前 30 幀。完整逐 pass 與截圖見 `out/dist/{oldbench,newbench}/`。GPU timestamp 單位 ms。

| 相機 | 總幀 | veg:phase1 | shadow:veg | veg:voxel1 | pass 合計 |
| --- | ---: | ---: | ---: | ---: | ---: |
| ground | 13.8418 → 13.7067 | 4.4283 → 4.2107 | 1.6335 → 1.6385 | 0.7874 → 0.7985 | 12.4068 → 12.2421 |
| mid | 12.4649 → 12.3903 | 0.8342 → 0.8354 | 0.4879 → 0.4851 | 2.6988 → 2.6876 | 10.6369 → 10.5938 |
| aerial | 9.1983 → 9.1366 | 0.0001 → 0.0001 | 0.0042 → 0.0042 | 0.9293 → 0.9270 | 7.8362 → 7.8180 |

## 2026-12-13 M4 台灣雲杉樹形重製

`taiwan_spruce_01` 保留 32 m 高、0.75 m 胸徑、原樹皮與針葉貼圖。27 層主枝沿樹幹錯開，老枝下彎、枝端回升，側枝帶下垂的小枝，保留頂芽與枝端。原型共 1,724 個枝梢，種子 10084 的所有候選都在預算內。展開三角形 1,299,616 → 1,168,976，唯一幾何 87,196 → 31,796。重用既有 T37 兩視角圖集，抽取時僅取正面扇形，避免遠距抽樣只抽到細長側面。W1 9,052 → 5,190 面，W3 維持 1,999 面。重新生成 .fasset 與 .fvox。

以 960² 正交投影，每 45° 取一個方位（方向向量 z=0.06），依每版相機的像素比例換算。原型平均投影面積 72.63 → 115.76 m²，包含幹、枝與葉。W1 對各自原型的平均 IoU 0.640 → 0.749，W3 0.505 → 0.698。W3 八向最大面積誤差 9.80% → 2.31%。四欄對照在 `out/lod15/spruce.png`。重製後枝梢較大，側面透空較少，遠景仍可見局部平面葉簇。

重建順序為 `tools/capped -- python3 tools/gen_t11_assets.py --only taiwan_spruce_01`、`tools/capped -- python3 tools/spray_cards.py --crossed taiwan_spruce_01` 與 forest-bake。這次直接沿用相同枝梢的既有 T37 圖集與 UV。forest-bake fmt、Clippy、17 項 Rust 測試與 17 項 Python 測試通過。另檢查 USD 單位、Z-up、SHA256 與實例數。

RTX 3080 Ti，Vulkan，2560×1440，基準海拔 2350 m，同固定相機跑 300 幀，GPU timestamp 取 270 幀平均（ms）。初測沿用上一輪的新版作基準，地面 13.3318 → 14.2221，中景 10.9546 → 11.5986，鳥瞰 8.5067 → 8.9175。以下重新執行新舊兩版。截圖與逐 pass JSON 在 `out/lod15/{before,after,repeat-old,repeat-new}/`。

| 視角 | GPU 幀 | veg:phase1 | shadow:veg | veg:voxel1 | 各 pass 加總 |
| --- | ---: | ---: | ---: | ---: | ---: |
| ground | 14.0350 → 13.9674 | 4.2722 → 4.2797 | 1.6536 → 1.6983 | 0.7093 → 0.6204 | 12.2266 → 12.1557 |
| mid | 11.4973 → 11.5887 | 0.6521 → 0.6648 | 0.2740 → 0.2838 | 2.3914 → 2.4119 | 9.9618 → 10.0809 |
| aerial | 8.9050 → 8.9696 | 0.0001 → 0.0001 | 0.0042 → 0.0041 | 0.8401 → 0.8505 | 7.6859 → 7.7237 |

複測地面快 0.068 ms，中景和鳥瞰分別慢 0.091、0.065 ms。兩輪幀時間有波動，未能確認所有視角都維持原有效能。

## 2026-12-13 M4 高山灌木、松杉與竹叢 LOD

- 圓柏依同側小枝分組，杜鵑依輪生葉與葉柄分組。整株 W0–W3 每段皆保留全部枝梢實例。共用蕨類的四段投影資料，空白段沿用舊流程。離線新增的局部投影使用原型表面與 alpha，近景仍採完整原型材質。
- 松杉只擴張 T37 交叉枝梢貼圖內的細針葉 alpha 兩個 texel，再重做覆蓋校正。竹叢的補償沿每個投影的局部 U 軸加寬，維持枝梢長度與兩端中點。沒有新增渲染 pass 或改變執行期格式。
- 七款合計 `.fasset` 120.91 → 119.77 MiB。下表採量化後 BC7 alpha 與原型 L0 比較，720²，固定三個方向 `tools/preview_lods.py::DIRECTIONS` 的平均輪廓 IoU。四個整株層級皆有提高。

| 資產 | W1 IoU | W3 IoU | W3 三角形 |
| --- | ---: | ---: | ---: |
| 圓柏 | 0.626 → 0.711 | 0.523 → 0.640 | 1999 → 1323 |
| 杜鵑 | 0.708 → 0.840 | 0.574 → 0.734 | 2000 → 1796 |
| 竹叢 A | 0.469 → 0.526 | 0.453 → 0.500 | 3838 |
| 竹叢 C | 0.470 → 0.525 | 0.450 → 0.499 | 3767 |
| 五葉松 | 0.521 → 0.575 | 0.418 → 0.462 | 2000 |
| 二葉松 | 0.658 → 0.681 | 0.595 → 0.615 | 4000 |
| 雲杉 | 0.583 → 0.666 | 0.516 → 0.532 | 1999 |

另測 (1,.2,.05)、(.01,.01,1)、(-.2,1,.1)，各款 W3 在這三個角度的平均 IoU 也有提高。六個角度的最大面積誤差仍達 16.0%（竹叢 C）、15.2%（二葉松），偏斜視角仍有改善空間。烘焙器校正方向的整株覆蓋檢查全部通過。

RTX 3080 Ti，Vulkan，2560×1440，同執行檔、同相機，300 幀取 270 幀 GPU timestamp 平均（ms）。high-ground 的地形基準海拔 3250 m，其他三個視角為 2350 m。high-ground 圓柏及杜鵑主視圖共 4,392,981 → 4,138,567 面。

| 視角 | GPU 幀 | veg:phase1 | shadow:veg | veg:voxel1 | 各 pass 加總 |
| --- | ---: | ---: | ---: | ---: | ---: |
| high-ground | 9.7619 → 9.6397 | 2.3452 → 2.1808 | 0.1435 → 0.1004 | 0.2146 → 0.2306 | 8.7437 → 8.5165 |
| ground | 13.6397 → 13.3318 | 4.4871 → 4.2736 | 1.7432 → 1.6437 | 0.8069 → 0.7112 | 12.4994 → 12.1437 |
| mid | 11.2982 → 10.9546 | 0.6455 → 0.6092 | 0.2901 → 0.2756 | 2.4018 → 2.3958 | 10.0584 → 9.9069 |
| aerial | 8.5517 → 8.5067 | 0.0001 → 0.0001 | 0.0043 → 0.0042 | 0.8416 → 0.8357 | 7.6664 → 7.6309 |

對照圖為 `out/lod14/alpine.png`、`out/lod14/canopy.png`，截圖與逐 pass JSON 見 `out/lod14/{before,after,high-before,high-after}/`。本機清單為 `shrubs.toml` 與 `pines.toml`，位於同一輸出目錄。forest-bake fmt、Clippy、17 項 Rust 測試與 24 項 Python 測試通過。

## 2026-12-13 M4 林下複葉蕨類 LOD

`fern_04`、`fern_05`、`beech_fern_05`、`floor_feather_fern` 各三款。近景原型與整株 W0 維持原幾何。W1–W3 從 USD 的 `forest:frondForm` 辨識 `close_foliage.frond` 的三種複葉拓撲，依每片羽葉的局部平面投影來源紋理與透明度，沿原 18 圈葉軸重建曲線。W1、W2 為交叉帶，W3 改成單帶，側看仍可能看不見很細的葉軸。羽片固定在模型空間，補面積時兩個三角形共用中心，葉軸不放大。沿用既有材質、烘焙格式與渲染路徑。12 份 `.fasset` 合計 162.95 → 175.81 MiB。

以量化後位置與 BC7 alpha 在 640² 對照原型 L0。三個校正角度的平均輪廓 IoU 如下，單位為每株的三角形數取 12 款平均。

| 整株層級 | 原 IoU | 新 IoU | 原面數 | 新面數 |
| --- | ---: | ---: | ---: | ---: |
| W0 | 0.930 | 0.930 | 12000 | 12000 |
| W1 | 0.625 | 0.674 | 4000 | 1297 |
| W2 | 0.540 | 0.668 | 1500 | 982 |
| W3 | 0.494 | 0.628 | 700 | 645 |

另測側面 (1, .2, .05) 與俯視 (.01, .01, 1)，W3 平均 IoU 0.482 → 0.633。合計 60 組中 57 組改善。三個校正角度最大面積誤差 6.11% → 6.67%，仍在 10% 內。以相同位置焊接後統計，W1–W3 共 73,680 個單三角形葉片連通元件降為 0。這只量測碎片，不代表每片羽葉均與葉軸相接。

RTX 3080 Ti、Vulkan、2560×1440、`--base-elevation 1200`、相同固定相機與執行檔。120 幀初測取 96 幀，ground 11.7708 → 11.5782、mid 11.0276 → 12.4880、aerial 8.3317 → 9.0077 ms。後兩視角本批蕨類均送出 0 面。反轉 A/B 執行順序改跑 300 幀，取 270 幀 GPU timestamp 平均（ms）。

| 視角 | GPU 幀 | veg:phase1 | shadow:veg | veg:voxel1 | 各 pass 加總 |
| --- | ---: | ---: | ---: | ---: | ---: |
| ground | 13.3622 → 13.3636 | 3.6684 → 3.5705 | 1.6168 → 1.6225 | 0.8340 → 0.8507 | 11.9897 → 11.9372 |
| mid | 12.4932 → 12.5489 | 0.9195 → 0.9150 | 0.4649 → 0.4634 | 2.6818 → 2.6859 | 10.5840 → 10.5835 |
| aerial | 9.3326 → 9.2930 | 0.0001 → 0.0001 | 0.0041 → 0.0043 | 0.9068 → 0.9109 | 7.7356 → 7.7454 |

120 幀地面場景中這 12 款主視圖三角形合計 662,112 → 532,944（−19.5%）。各 pass 加總未含 pass 之間的時間。原始截圖與逐 pass JSON 位於 `out/lod13/{before,after}/`，300 幀檔名帶 `-300`。原型、舊版與新版對照為 `out/lod13/compare.png`。烘焙清單為 `out/lod13/ferns.toml`。驗證通過 forest-bake fmt、Clippy、17 項 Rust 測試及 21 項 Python 測試。

## M0 / M1

### T1 — 2026-11-14

環境：NVIDIA GeForce RTX 3080 Ti（Vulkan，wgpu 30），2560×1440，headless，release，300 幀（前 30 幀 warm-up 不計），地形為當日 T3 版本（seed 1，2048² @ 1 m）。指令：

```
forest-app --headless --camera <ground|mid|aerial> --size 2560x1440 --frames 300 \
           --out out/m1/<cam>.png --timings out/m1/<cam>.json
```

| pass（GPU ms） | ground | mid | aerial |
|---|---:|---:|---:|
| atmosphere-luts（sky-view / AP LUT、SH） | 0.037 | 0.037 | 0.039 |
| shadow:terrain（4 cascade 合計） | 0.309 | 0.308 | 0.124 |
| terrain | 0.554 | 0.693 | 0.682 |
| sky+atmosphere（天空、AP、高度霧） | 0.079 | 0.084 | 0.082 |
| tonemap | 0.044 | 0.044 | 0.045 |
| **GPU 幀（首 pass 開始到末 pass 結束）** | **1.074** | **1.223** | **1.020** |
| 地形節點（主視角 / 陰影） | 139 / 1026 | 132 / 928 | 95 / 293 |
| 地形三角形（主視角） | 225 k | 227 k | 142 k |

- 截圖：`out/m1/ground.png`、`out/m1/mid.png`、`out/m1/aerial.png`；計時 JSON 同名 `.json`。鳥瞰下地形（含陰影）0.81 ms，符合「≤ ~1 ms」。
- 已親眼檢查三張圖：地平線由 sky-view LUT 與以地平線天空色為霧色的高度霧銜接，地形外鏡像延伸 4 圈（約 10 km 見方）不露邊；額外以低太陽（仰角 10–12°，相機左側）渲染確認山脊陰影投向背光側、無 acne 與漏光；ACES 色調不過曝、不發灰。
- 天空環境光量級（端到端測試）：中景相機處天空輻照度 E(up) ≈ 8.5 k lux（偏藍）、地面日光 ≈ 89 k lux（偏暖），EV100 13.8。
- 視窗模式（`DISPLAY=:0`）實際啟動 8 秒：448 幀、無 panic；標題列顯示 CPU 幀時間與各 pass GPU 毫秒（Fifo 垂直同步 60 fps；低負載下 GPU 降頻，視窗模式的 GPU 毫秒高於 headless，benchmark 以 headless 為準）。
- 已知缺陷：terrain pass 的程序化材質（4 組 fbm）是主要成本，可改烘焙細節貼圖；陰影尚未做 SDSM（鳥瞰時近 cascade 覆蓋空中）；鏡像延伸的外圈地形會重複；尚無 TAA，細節法線在遠處靠 footprint 淡出抑制閃爍。

## M2 / M3

### T4 — 2026-11-14

環境：RTX 3080 Ti（Vulkan，wgpu 30），2560×1440，headless，release，300 幀（前 30 幀暖機），自動曝光已收斂。資產：`out/t4-baked/` + 開發 manifest `out/t4/forest-dev.toml`（見下方「選材」）。指令：

```
tools/capped 10 -- forest-app --headless --camera <cam> --size 2560x1440 --frames 300 \
  --baked out/t4-baked --manifest out/t4/forest-dev.toml --out out/m2/<cam>.png --timings out/m2/<cam>.json [--no-hiz]
```

| GPU ms | ground | ground（Hi-Z 關） | mid | mid（Hi-Z 關） | aerial | aerial（Hi-Z 關） |
|---|---:|---:|---:|---:|---:|---:|
| veg:cull（陰影 + phase 1） | 0.14 | 0.13 | 0.15 | 0.13 | 0.14 | 0.12 |
| shadow:terrain | 0.31 | 0.31 | 0.28 | 0.28 | 0.12 | 0.12 |
| shadow:veg（cascade 0–2） | 2.02 | 2.01 | 1.31 | 1.31 | 0.32 | 0.32 |
| terrain | 0.58 | 0.58 | 0.82 | 0.81 | 0.70 | 0.70 |
| veg:phase1 | 3.90 | — | 5.72 | — | 1.77 | — |
| veg:hiz + veg:cull2 | 0.08 | 0.03 | 0.09 | 0.03 | 0.08 | 0.03 |
| veg:phase2 | 0.01 | 4.79 | 0.00 | 5.61 | 0.00 | 1.77 |
| 其他（大氣、曝光、tonemap） | 0.20 | 0.20 | 0.20 | 0.20 | 0.20 | 0.20 |
| **GPU 幀** | **7.35** | **8.15** | **8.68** | **8.49** | **3.45** | **3.36** |
| 目標 | ≤ 12.5 | | ≤ 10 | | ≤ 10 | |
| 主視角可見實例 | 6,173 | 11,400 | 22,394 | 24,605 | 28,503 | 28,504 |
| 主視角植被三角形 | 12.7 M | 19.8 M | 19.1 M | 19.2 M | 3.7 M | 3.7 M |
| 陰影實例 / 三角形 | 40.3 k / 7.4 M | 同左 | 36.5 k / 4.2 M | 同左 | 20.1 k / 1.0 M | 同左 |

- 截圖：`out/m2/ground.png`、`out/m2/mid.png`、`out/m2/aerial.png`、逆光 `out/m2/ground-backlit.png`（太陽方位 135°、仰角 18°，相機 yaw 160° pitch 22°；7.78 ms）、四合一 `out/m2/overview.png`。Hi-Z 關閉的對照圖為 `*-nohiz.png`。
- 實例 slot 共 262,416 個（樹 64×64 tile × 32、林下 81 × 1024、地被 25 × 1936）；地形全域的樹在啟動時一次生成，林下 / 地被只在相機跨 tile 時重算。CPU 每幀工作量與實例數無關。
- Hi-Z：ground（樹幹與灌叢互相遮擋）主視角三角形 19.8 M → 12.7 M、8.15 → 7.35 ms；mid / aerial 從上方看樹冠，alpha-test 樹冠的深度到處是孔洞，Hi-Z 幾乎剔不掉東西，開 / 關差異在量測誤差內（+0.1–0.2 ms 的 Hi-Z 建構成本）。急轉 150° 的端到端測試（`tests/vegetation_gpu.rs`）與不做遮擋剔除的參考畫面逐像素一致（差異 0 像素）。
- 已親眼看過：ground 有樹幹、樹冠、灌叢、蕨類、草、落葉與穿過樹冠的光斑；mid 俯視空地與林緣；aerial 為連綿樹冠；逆光時樹冠在太陽附近透光發亮。順帶修掉 T1 的鳥瞰天空色帶（sRGB 空間抖動 + sky-view LUT 288×180）與河道白色岩石條紋（改為深色濕泥 / 礫石）。
- 選材：`assets/forest.toml` 的 `EuropeanHornbeam_Forest_*` / 樹苗全是**冬季無葉**版本（貼圖 `TwoSided_Winter_Albedo`，JPG 無 alpha），畫出來是褐色多邊形；megaplant hero 樹與 huckleberry 灌木展開後 0.08–4 億頂點，載入時在配置前排除（等 T2 的 v2 整棵合併 LOD）。因此開發 manifest 暫以 RuralAustralia `SM_Tree_M_01–04 / S_01 / L_01`（帶 alpha 的綠葉、單一 mesh）代替喬木、加 `SM_Elderberry_09` 灌木；尤加利不是溫帶樹種，這是暫代，需要使用者 / T2 決定正式選材。預設路徑（`baked/` + `assets/forest.toml`）同樣可執行（mid 1.5 ms，冬季樹）。
- 已知缺陷：遠景葉片用「卡片重排取前綴 + 放大」的稀疏化等級（只重排已烘焙三角形，不做簡化），應改由 baker 離線產生；地形外圈以樹密度上色代表樹冠，與真實樹冠亮度仍不完全一致（M6 範疇）；尚無 TAA，遠處 alpha-test 葉片靠 baker 的覆蓋率保持 mip 與 Golus 銳化抑制閃爍，只以靜態截圖驗證過。

### T5 / T6 — 2026-11-14 收工狀態（未驗收）

T5（TAA、近場 GI、林床）與 T6（樹冠觀感、積雲、藍色空氣透視）的程式都已在 master；畫面以 `docs/look-target.md` 的參考照片驗收，**尚未通過**：效能預算在預設參數下不達標，遠景輪廓仍不足。

**已啟用（預設開）**：
- G-buffer MRT + motion vector（含風）、TAA（Halton jitter、variance clipping、天空重投影、CAS 銳化、邊緣 stochastic alpha）。
- 近場 GI：visibility-bitmask AO + SSIL（半解析度、時間累積、深度感知上採樣）+ contact shadow；`--no-gi` 對照。
- 林床：`dead_leaves_01.fasset` 的 BC 貼圖兩層旋轉疊加。
- 樹冠：共用 `CANOPY_ALBEDO` / `tree_cover()` / `stand_tint()`（林相色塊）、橢球樹冠法線、遠景地形 Worley 樹冠球、樹下暗綠。
- 積雲：啟動時烘的平鋪雲場，天空逐像素 ray march + 同源雲影（`--no-clouds` 關）。
- 藍色高霧、曝光測光限制高光。

**預設關閉（未驗收）**：`--voxels`（M5 runtime）、`--proxy`（M6 無實例樹冠 proxy 幾何）。

量測（RTX 3080 Ti、2560×1440、120 幀、目前 `assets/forest.toml` + `baked/`，commit 見 STATUS.md）：

| 視角 | 預設 | `--voxels --proxy` | 目標 |
|---|---:|---:|---:|
| ground | 15.15 ms（主 pass 植被 51.6M tri） | 10.98 ms（20.2M） | ≤ 10.5 |
| mid | 23.94 ms（105.8M） | 11.84 ms（4.6M） | ≤ 11 |
| aerial | 15.05 ms（79.0M） | 6.27 ms（0.7M） | ≤ 6 |
| 逆光 | 15.44 ms | — | — |

`--voxels --proxy` 的主要 pass：mid `veg:voxel1` 4.30、`shadow:veg` 2.36、`veg:phase1` 1.78、`proxy` 0.88；aerial `veg:voxel1` 2.15、`proxy` 1.91；ground `veg:phase1` 4.46、`shadow:veg` 2.66。雲含在 `sky+atmosphere`（0.2–0.6 ms）。TAA 0.22、GI 合計 ~0.7 ms。

截圖：`out/wrap/{ground,mid,aerial,backlight}.png`（預設）、`out/wrap/*-vp.png`（開 voxel/proxy）、`out/wrap/sheet.jpg`；T6 分支最終版與基準在 `out/t6/{final,base}/`，與參考照片並排 `out/t6/compare.jpg`；合併 checkpoint `out/final/`。

**已知缺陷**：遠景（2.5 km 外）樹冠缺幾何輪廓、局部看得出規律紋理；近中景的喬木是 2–7 m 灌木型資產放大 3–5 倍，葉片卡呈尖刺狀；voxel 色彩只有係數（執行期用共用綠頂替）、voxel 無風；雲邊緣偏軟；小空地在陰影裡像暗洞；60 幀 TAA 動態驗證未在最終資產上重跑。

## 資產管線

### T2 v1 — 2026-11-14（歷史基線；驗收以以下 v2 為準）

- 交付 `tools/usd_extract.py`、`forest-asset` 的 v1 mmap 契約、`forest-bake bake/inspect`、`assets/forest.toml` 與 `crates/forest-asset/README.md`。選集共 18 筆：兩種 hero 各兩變體、三棵 Hornbeam Forest、苗木、灌木、蕨、草、地被、枯木與樹樁；每筆附散佈層與密度。
- USD 抽取維持 Z-up／公尺，按材質三角化、保留原型與 PointInstancer transform。修正 face-varying normal/UV 使用不同索引卻同值時未焊接的問題；真實 UV 接縫仍保留。烘焙包含 20-byte 頂點、切線符號／風權重、離散 LOD、meshopt CLOD DAG、BC7 base color／ORM、BC5 normal 與保 alpha coverage 的完整 mip 鏈。
- 最低離散 LOD 採整份儲存幾何約 1,800 面的共同預算（按來源面數分攤、每個 mesh 至少一面），使用 UV 權重、permissive collapse 與 prune。`inspect` 依各 mesh 的鏈長 clamp 到最後一級再加總，避免漏掉短鏈的樹葉。CLOD 的共享群組邊界鎖定與離散 LOD 簡化分開。
- 重啟後重新編譯、檢查 Python 語法、重新烘焙全部資產；所有 `.fasset` 逐檔 mmap／驗證／inspect 成功，無 `.fasset.tmp` 殘留。未修改資產庫或 T2 以外的 crate，也未提交 git。

實測指令（release；baker 固定兩個 asset 工作槽，最多同時兩棵 hero；所有子程序繼承整個 scope 的上限）：

```sh
tools/capped 12 -- cargo build --release -p forest-bake
tools/capped 16 -- /usr/bin/time -v target/release/forest-bake bake --manifest assets/forest.toml --out baked/
tools/capped 12 -- target/release/forest-bake inspect baked/tree_black_poplar_a.fasset
tools/capped 12 -- python3 tools/preview_lods.py baked/tree_black_poplar_a.fasset --out out/t2/hero-lods.png
tools/capped 12 -- python3 tools/preview_lods.py baked/hornbeam_forest_01.fasset --out out/t2/hornbeam-lods.png
```

- 全量 **299.95 秒**，產物 **610.23 MiB**。cgroup `memory.peak` **1,304,432,640 bytes（1.215 GiB，含 extractor 子程序與被計帳的檔案快取）**；確認 `memory.max = 17,179,869,184`、`memory.swap.max = 0`。`time -v` 的單程序最大 RSS 為 **595,240 KiB**，與整個 scope 峰值是不同量測。中間 geometry 改用 mmap；runtime reader 也以 mmap slices 提供資料，不從 header count 配置 Vec。
- 增量重跑 **18/18 cached，0.16 秒**。來源 USDZ、manifest entry、extractor／baker／格式原始碼參與 SHA-256；最終資產以暫存檔寫入、sync 後 rename。數據：`out/t2/bake.log`、`bake-memory.json`、`incremental.log`、`inspect-all.txt`、`summary.json`。

下表原始面數取自 catalog；LOD0 是實際抽取的有效三角形（原型只計一次，抽取會略過重複點的退化三角形），兩種口徑可能不同。LOD 欄為從 LOD0 到最末級的完整序列；面數加總包含短鏈 mesh 的最後一級。烘焙秒數包含 pxr 抽取，不包含 Rust 編譯。

| 資產 | 原始 catalog 面數 | LOD 面數（L0 起，原型各計一次） | 叢集 | 貼圖 | MiB | bake 秒 |
|---|---:|---|---:|---:|---:|---:|
| tree_black_poplar_a | 881996 | 863679 → 431837 → 172721 → 68700 → 21293 → 4190 → 1691 | 49405 | 7 | 86.92 | 101.94 |
| tree_black_poplar_b | 1161152 | 1126987 → 563489 → 225388 → 90143 → 27991 → 5523 → 1693 | 45616 | 7 | 89.15 | 96.37 |
| black_alder_a | 1030036 | 1006530 → 503265 → 201261 → 79491 → 24658 → 4799 → 1856 | 24627 | 7 | 65.86 | 52.20 |
| black_alder_b | 941838 | 925004 → 462501 → 184959 → 73969 → 22920 → 4396 → 1869 | 22100 | 7 | 62.03 | 49.38 |
| hornbeam_forest_01 | 12649 | 12649 → 6259 → 2489 → 1773 | 1190 | 7 | 33.13 | 7.14 |
| hornbeam_forest_02 | 29852 | 29852 → 14851 → 5875 → 2359 → 1781 | 2020 | 7 | 34.44 | 7.87 |
| hornbeam_forest_05 | 13871 | 13871 → 6897 → 2736 → 1793 | 1107 | 9 | 43.84 | 9.49 |
| hornbeam_seedling_03 | 1565 | 1565 | 60 | 5 | 21.40 | 4.63 |
| hornbeam_sapling_07 | 23082 | 23082 → 11477 → 4551 → 1813 → 1798 | 934 | 5 | 22.49 | 5.23 |
| huckleberry_oak_shrub_a | 193211 | 189604 → 94801 → 37918 → 15154 → 4667 → 1764 | 5165 | 4 | 24.98 | 26.97 |
| beech_fern_05 | 3757 | 3757 → 1879 → 1799 | 196 | 3 | 16.25 | 5.98 |
| silver_lady_fern_01 | 1758 | 1758 | 43 | 3 | 16.06 | 5.91 |
| grass_00a | 1920 | 1920 → 1800 | 66 | 3 | 16.10 | 4.45 |
| grass_tall_00a | 1904 | 1904 → 1797 | 51 | 3 | 16.10 | 5.74 |
| dead_leaves_01 | 4922 | 4922 → 2461 → 1800 | 245 | 3 | 16.29 | 5.98 |
| wood_anemone_a | 18098 | 17873 → 8934 → 3560 → 1699 | 453 | 4 | 16.83 | 18.04 |
| log_medium | 20415 | 20415 → 10199 → 4069 → 1781 | 551 | 3 | 11.62 | 3.03 |
| rotten_stump_01 | 15891 | 15891 → 7946 → 3177 → 1797 | 422 | 3 | 16.74 | 4.85 |

- 已親眼檢查 `out/t2/hero-lods.png`（黑楊 A，LOD0／3／6）及 `out/t2/hornbeam-lods.png`（Hornbeam Forest 01，LOD0／1／3）。CPU 預覽直接讀烘焙檔的量化 position／UV 與 BC7 mip0，逐像素 UV 取樣、alpha test、深度測試，渲染全部 PointInstancer 實例，不抽樣幾何、不在記憶體展開整棵樹。三張 panel 都保留樹形與葉片，未見 UV 錯位。PNG 是無光照材質檢查，未更動 GPU 渲染路徑。
- 黑楊 A 展開面數：**113,651,199 → 9,090,721 → 230,159**；640² panel 覆蓋 **28,456 → 28,312 → 24,114 pixels**。Hornbeam：**12,649 → 6,259 → 1,773** 面；覆蓋 **27,858 → 23,110 → 12,858 pixels**。同尺寸放大看最低級會有明顯葉片稀疏，尤其 Hornbeam；應依幾何誤差在遠距離選用。幾何刪減的覆蓋損失不同於 mip alpha coverage，後者不能補回已刪的葉片。
- `tools/capped 12 -- cargo fmt -p forest-asset -p forest-bake --check`、`cargo clippy -p forest-asset -p forest-bake --all-targets -- -D warnings`、`cargo test -p forest-asset -p forest-bake`（後兩者同樣由 capped 執行）全過：**7 Rust tests**，包含 mmap／貼圖 round-trip、全部 13 個 header table 的 hostile count/offset、逐 byte 截斷、惡意 mip 範圍、meshopt 連續網格 fixture 的所有群組誤差 cut 無內部裂邊且投影面積守恆、屬性接縫下仍達最低 LOD 預算。
- `tools/capped 12 -- python3 tools/test_usd_extract.py`：**2 tests 通過**，涵蓋 face-varying 同值焊接／真實 UV 接縫，以及原型局部 transform 與 PointInstancer transform 合成。預覽 C helper 亦通過 `-Wall -Wextra -Werror -fsyntax-only`。
- 整個 workspace 的 `tools/capped 12 -- cargo fmt --check` 仍回傳 1：差異位於其他任務的 `forest-app`／`forest-render`（詳 `out/t2/workspace-fmt.log`）；遵守 T2 目錄範圍，未替他人修改。T2 所有擁有的 Rust 檔案 fmt 均通過。
- 已知限制：1–2k 目標指儲存的網格／原型面數，並非所有實例展開後的整棵 hero；runtime 應維持兩層資料，不能把 hero LOD0 全部複製成 CPU 頂點陣列。最低 LOD 葉片會變稀，後續 voxel／proxy 可承接遠景。葉片／樹皮旗標來自材質命名啟發式；未為「position/normal/UV 同值但切線 handedness 不同」的 corner 額外拆點。CLOD 無裂縫測試覆蓋 fixture 的群組誤差 cuts；camera-dependent 選擇須依 README 的共享 group sphere/error 決策，不能各 cluster 獨立投影自己的 culling sphere。

### T2 v2 — 2026-11-14（整棵 LOD 與投影覆蓋驗收）

本段取代上方 v1 的最低面數／覆蓋驗收結論；上方保留作為修正前基線。

- 格式升至 **v2**，保留 312-byte header 與全部 v1 表格／欄位語意；reader 同時讀 v1/v2。檔尾新增 64-byte footer、24-byte 含材質 ID 頂點、88-byte 幾何 LOD。近景原型／實例／CLOD 不變，遠景用整棵單一 indexed draw；一般網格透過獨立 corrected LOD 取代稀疏幾何。決策與 ABI：`docs/adr/0003-whole-tree-lod-v2.md`、`crates/forest-asset/README.md`。
- 每個內部實例只展開原型最低 LOD，串流寫按材質分開的 scratch，再 mmap 排序；展開前作 checked count／四百萬面上限檢查。靜態樹幹低模完整保留在每一級，先預留面數再分配枝葉；葉片用三維空間群組代表卡片與面積補償，樹皮用 meshopt sloppy，會被 sloppy 抹掉的細枝改用分散來源面。從未把 1.14 億／7.55 億面的 LOD0 配置成完整 CPU 陣列。
- 未改動的完整 LOD0 作投影參考，實際 BC7 mip0、逐像素 alpha／depth、全部樹內實例；方向固定 `(0.7,-0.7,0.6)`、`(-0.8,-0.2,0.3)`、`(0.3,0.2,1.0)`，每向 640²、相同相機與 AABB。每級擴張保留葉片、重建 normal／tangent／風權重後重新量化，再檢查最終資料：整棵 LOD 覆蓋像素數差 **<10%**，一般網格各級 **<15%**。失敗不 rename 發布。無語意的 `UnrealMaterial` 以位置連通性辨識多個小葉片組件，因此 Hornbeam 的 JPEG／實體幾何葉片也有補償。
- 全量重新烘焙 **18/18 成功**，仍是 `tools/capped 16 --`、固定兩個 asset 工作槽，最多兩棵 hero 同時。**538.21 秒、649.59 MiB**；整個 scope `memory.peak` **1,579,909,120 bytes（1.471 GiB）**，`memory.max=17,179,869,184`、`memory.swap.max=0`，`time -v` 單程序最大 RSS **538,200 KiB**。相對 v1 增加離線覆蓋校準時間及 39.36 MiB 幾何；不涉及 GPU 渲染路徑改動。赤楊 A 的 LOD0 參考實際渲染 **755,258,442** 面，未抽樣。
- 逐檔 `forest-bake inspect`／mmap／v2 reference validation 成功，無 `.fasset.tmp` 殘留；增量重跑 **18/18 cached**。數據與逐檔完整輸出：`out/t2-v2/bake.log`、`bake-memory.json`、`incremental.log`、`summary.json`、`inspect-all.txt`；各資產覆蓋原始數據為 `baked/<id>.coverage.json`。下表最大覆蓋差取該資產全部驗收 LOD、三個方向的最大絕對百分比；近景儲存面數仍按原型各計一次，整棵欄才是一次 draw 的實際面數。

| 資產 | catalog 面數 | 近景儲存 LOD 面數（L0 起） | 整棵 LOD 面數 | 叢集 | 貼圖 | MiB | 秒 | 最大覆蓋差 |
|---|---:|---|---|---:|---:|---:|---:|---:|
| tree_black_poplar_a | 881996 | 863679 → 431837 → 172721 → 68700 → 21293 → 4190 → 1691 | 59005 → 19455 → 5689 → 1939 | 49405 | 7 | 93.82 | 127.55 | 5.44% |
| tree_black_poplar_b | 1161152 | 1126987 → 563489 → 225388 → 90143 → 27991 → 5523 → 1693 | 59536 → 19780 → 5906 → 1957 | 45616 | 7 | 96.13 | 122.79 | 3.23% |
| black_alder_a | 1030036 | 1006530 → 503265 → 201261 → 79491 → 24658 → 4799 → 1856 | 56209 → 18641 → 5436 → 1806 | 24627 | 7 | 72.44 | 202.63 | 3.87% |
| black_alder_b | 941838 | 925004 → 462501 → 184959 → 73969 → 22920 → 4396 → 1869 | 57302 → 18419 → 5469 → 1784 | 22100 | 7 | 68.68 | 85.21 | 4.55% |
| hornbeam_forest_01 | 12649 | 12649 → 6259 → 2489 → 1773 | — | 1190 | 7 | 33.97 | 8.88 | 3.08% |
| hornbeam_forest_02 | 29852 | 29852 → 14851 → 5875 → 2359 → 1781 | — | 2020 | 7 | 36.44 | 12.33 | 3.36% |
| hornbeam_forest_05 | 13871 | 13871 → 6897 → 2736 → 1793 | — | 1107 | 9 | 44.74 | 11.30 | 1.12% |
| hornbeam_seedling_03 | 1565 | 1565 | — | 60 | 5 | 21.40 | 4.90 | 0.00% |
| hornbeam_sapling_07 | 23082 | 23082 → 11477 → 4551 → 1813 → 1798 | — | 934 | 5 | 23.01 | 7.59 | 1.99% |
| huckleberry_oak_shrub_a | 193211 | 189604 → 94801 → 37918 → 15154 → 4667 → 1764 | 56993 → 17793 → 5092 → 1583 | 5165 | 4 | 31.51 | 38.92 | 7.05% |
| beech_fern_05 | 3757 | 3757 → 1879 → 1799 | — | 196 | 3 | 16.54 | 7.06 | 1.18% |
| silver_lady_fern_01 | 1758 | 1758 | — | 43 | 3 | 16.06 | 6.26 | 0.00% |
| grass_00a | 1920 | 1920 → 1800 | — | 66 | 3 | 16.25 | 5.23 | 0.02% |
| grass_tall_00a | 1904 | 1904 → 1797 | — | 51 | 3 | 16.24 | 6.83 | 0.03% |
| dead_leaves_01 | 4922 | 4922 → 2461 → 1800 | — | 245 | 3 | 16.63 | 6.93 | 0.25% |
| wood_anemone_a | 18098 | 17873 → 8934 → 3560 → 1699 | 1699 → 1699 → 1699 → 1699 | 453 | 4 | 17.37 | 19.74 | 0.32% |
| log_medium | 20415 | 20415 → 10199 → 4069 → 1781 | — | 551 | 3 | 11.62 | 4.00 | 2.84% |
| rotten_stump_01 | 15891 | 15891 → 7946 → 3177 → 1797 | — | 422 | 3 | 16.74 | 5.43 | 1.61% |

黑楊 A 的正式 `out/t2/hero-lods.png` 已加入四級整棵 LOD；以下為主預覽方向，所有方向的最壞差異為 **5.44%**。

| 表徵 | 實際三角形 | 覆蓋像素 | 相對 LOD0 | 幾何誤差 m |
|---|---:|---:|---:|---:|
| 原始 LOD0 | 113651199 | 28456 | 0% | 0 |
| whole 0 | 59005 | 28378 | -0.27% | 0.7620 |
| whole 1 | 19455 | 28076 | -1.34% | 1.6007 |
| whole 2 | 5689 | 27901 | -1.95% | 6.8086 |
| whole 3 | 1939 | 27475 | -3.45% | 21.2230 |

Hornbeam Forest 01（一般網格、原始 LOD0 **27,858 pixels**）的正式 `out/t2/hornbeam-lods.png`：

| 級別 | 三角形 | 主方向覆蓋像素 | 相對 LOD0 |
|---|---:|---:|---:|
| LOD0 | 12649 | 27858 | +0.00% |
| near mid | 6259 | 27902 | +0.16% |
| near lowest | 1773 | 28580 | +2.59% |

- Hornbeam 最低級由 v1 的 12,858 pixels（−54%）修正為 **28,580 pixels（+2.59%）**，三方向所有級別最大差 **3.08%**。已親眼看過上述兩張最終 PNG：四級整棵 LOD 均保留樹幹，樹冠不再因減面而變空；UV 無錯位。2k 放大仍能看見較大的葉簇卡片，應按誤差在遠處使用。PNG 為無光照離線檢查，不是 GPU benchmark。
- `tools/capped 12 -- cargo fmt --check`、`tools/capped 12 -- cargo clippy -p forest-asset -p forest-bake --all-targets -- -D warnings`、`tools/capped 12 -- cargo test -p forest-asset -p forest-bake` 全過：**12 Rust tests**，新增 v1 相容／v2 round-trip、切換邊界、NaN budget、惡意 footer count/offset、串流合併四級預算與每級樹幹保留、跨空間排序分段的幾何誤差、匿名材質的實體葉片辨識。原本 CLOD cut 無裂縫與讀檔防巨大配置測試仍通過。Python **3 tests**（USD 抽取兩項、覆蓋補償保留 UV／中心且不擴張樹皮一項）亦通過。
- 執行期接法：新增 `whole_tree_lods()`／`select_tree_geometry(world_error)`／`geometry_vertices()`／`geometry_indices()`；幾何使用獨立 quantizer 與每頂點 material id，整棵畫出後不要再提交靜態樹幹或樹內實例。一般網格查 `corrected_lod(global_lod_index)` 並以其 error 選級、替代原範圍。`coverage_scale` 僅供診斷，位置已補償，不可再乘一次。T4 的載入預算須按原型／整棵 buffer 評估，不可按 LOD0 的 CPU 展開量排除所有 hero 或配置巨大陣列；詳 README。
- 限制：覆蓋面積的三向驗收不是任意視角／解析度的形式保證；細葉分布與遮孔仍會改變。原型近景的舊離散鏈原樣保留，其最低級仍可能較稀，執行期必須依門檻改走新整棵鏈；舊 v1 路徑不會自動受益。新增整棵與一般補償幾何的 normal/tangent 已重建；近景舊切線 seam 限制仍同 v1。未修改 forest-render，也未 commit。

## 地形

### T3 — 2026-11-14（驗收修正版）

- 前版 257² D8 放大方案已移除：其平行水系、方塊空地與邊界處理不符合驗收，前版 0.459 秒不是本版品質的效能基準。
- 預設 seed=1、2048²、1 m/texel：水系在 **1024² 核心 + 四周各 16 格 halo（1056²）** 計算；priority-flood 填窪（含平地微小排水梯度）、MFD（坡降權重指數 1.25）流量累積，四輪 implicit stream-power 下切與守恆 talus 熱侵蝕，最後重算流量。高度與水系同座標重建，不再於解算後扭曲網格。halo 隔離侵蝕出口邊界，法線與曲率使用範圍外真實高度作中央差分。
- 多層旋轉梯度噪聲、domain warp、主谷與支脊構形；最終高度確實為 **0.00–220.00 m**。空地在輸出解析度直接算 domain-warped quintic gradient fbm，使用隨位置變化的過渡寬度；分位數校準後 `clearing_openness > 0.5` 面積 **14.97%**（不含陡坡與河道額外排除植被的面積）。新增 `clearing_openness` 圖層，原 API 簽名與取樣語意保留。
- `cargo run --release -p forest-terrain --example dump`：本機單執行緒 CPU 生成連續三次 **2.800 / 2.806 / 2.802 秒**，平均 **2.803 秒**；包含全部輸出圖層，不含 PNG 編碼、overview 縮圖與編譯，低於 3 秒目標。未更動 GPU 渲染路徑。
- dump 固定輸出 `out/terrain/height-hillshade.png`、`trees.png`、`shrubs.png`、`grass.png`、`bare.png`、`moisture.png`，以及 **`out/terrain/overview.png`**。overview 為 1536×1024、4×4 面積平均縮圖；由左到右、由上到下依序為高度 hillshade、樹、灌木、草、裸地、濕度。
- 已親眼重看最終 overview 六張圖：有清楚主谷與支脊、彎曲樹枝狀匯流；未見前版水平平行水系、方塊／十字空地、硬林緣、周邊黑框、底部矩形或 shrubs 斜向接縫。測試另外捕捉並修正封閉盆地不排水與邊界植被異常。
- `cargo fmt -p forest-terrain --check`、`cargo clippy -p forest-terrain --all-targets -- -D warnings`、`cargo test -p forest-terrain` 全數通過；**8 tests** 覆蓋封閉盆地、負高度與平邊界填窪、斜向 MFD 降雨守恆、跨噪聲格點連續性、多 seed 空地佔比與平滑度、邊界遮罩、逐位元重現／高度／單位法線／陡坡低樹密度、單 texel。
- 限制：仍為 heightfield 上的離線地貌近似，不是完整水流／輸沙模擬；濕度為相對集水面積指標。1024² 水文解算對應約 2 m 網格，未解出 1 m 以下細溝。確定性為同平台／建置逐位元可重現，未承諾跨架構浮點一致。

#### 植被密度與濕度修正（2048² 前版預設，歷史記錄）

- 保留已驗收的高度與水系解算；植被新增獨立 `vegetation_slopes`（弧度）：在原水文高度上作三輪 separable box filter，預設每輪半徑約 6 m、有效平滑尺度約 12–14 m，再求坡度。幾何法線與 `slopes` 保持原始細節。遮罩不再直接乘逐 texel 曲率或逐步衰減的微地形坡度；坡度超過 40° 才開始明顯排除，57° 完全排除。河道排除也先以公尺尺度平滑。
- trees 一般森林基準 0.66，低海拔谷地／濕潤緩坡提升至約 0.98；只有陡坡、河道、空地與最高山脊顯著降低。shrubs 在林緣提高；grass 在空地與林緣高，密林下約 0.4。預設輸出實測（以 u8 遮罩 / 255 統計，f64 累加）：**trees 平均 0.6392，83.80% 面積 > 0.5；shrubs 平均 0.4701；grass 平均 0.4669**。空地指標仍為 14.97%，高度仍為 0–220 m。
- 填窪高於真實床面 0.002–0.04 m 的區域，逐漸將人工流量導出的濕度上限降至 0.48，再作約 10 m 濕度濾波，去除原本亮白扇形／三角形。只改派生濕度，不改已驗收的流向、流量與侵蝕高度。
- 重新 dump 並親眼檢視 `out/terrain/overview.png`：樹密度呈平滑大片森林、谷地高密度，林緣與空地保留；遮罩微地形細絲大幅降低，濕度不再出現亮白扇形塊。六張原圖路徑同上；dump 現在直接印出各遮罩平均密度與 >0.5 面積比例。
- 最新 release 生成 **2.890 秒**（全部圖層，不含 PNG 與縮圖編碼；同機、同預設參數）。避免每 texel 重複計算四次粗尺度高度取樣，改為先求平滑坡度圖再插值。
- **11 tests 通過**：新增預設 2048² trees 平均 0.55–0.70、覆蓋至少 60%、shrubs 平均 0.40–0.50；植被坡度相鄰變化低於幾何坡度的 25%；填窪濕度不飽和成扇；空間濾波保常數／抑制微細紋理。原有生態坡度測試改查植被尺度坡度。
- 本輪驗證時，共用工作樹的 `crates/forest-asset/src/lib.rs` 被其他工作移除，原 workspace 的 Cargo 在 manifest 載入階段失敗。未修改他人目錄；以 `/tmp/forest-terrain-validation/Cargo.toml` 建立同名獨立 workspace、相同 edition／依賴／profile，`[lib]` 與 `[[example]]` 直接指向本 repo 的實際檔案。其 `cargo test -p forest-terrain`、`cargo clippy -p forest-terrain --all-targets -- -D warnings` 與 `cargo fmt -p forest-terrain --check` 通過；上述最新 dump 亦由這份暫存 manifest 執行。整合時需先恢復 asset crate target 才能從原 workspace 重跑。

#### 台灣亞熱帶山林目標（最新）— 2026-11-14

- `TerrainParams::default` 已改為 **seed=1、4096² @ 2 m、relief=900 m**；`extent_m()` 回報 **8192 m** 見方。主谷收窄成蜿蜒 V 形，兩側以 ridged noise／domain warp 形成層疊支稜，保留 priority-flood、MFD、四輪 stream-power 與 talus 解算。高度輸出為 **0.00–900.00 m**。
- 新增公開 `Terrain::forest_character`，每 texel 為 0..=1 的大尺度林相選擇值，斑塊尺度約數百公尺，可供 renderer 改變樹種或葉色。清空地與林相色塊先在 32 m 左右的自然圖層尺度計算，再插值到輸出網格；所有大網格獨立 texel pass 以 Rayon 並行，維持固定 seed 的逐位元結果。
- 預設 release dump 的生成段 **1.114 秒**（不含 PNG 編碼與 overview 縮圖）；全程由 `tools/capped 8 -- cargo run --release -p forest-terrain --example dump` 執行。結果：trees 平均 **0.8796**、93.16% texel >0.5；`clearing_openness >0.5` **3.69%**；裸地／溪溝遮罩 >0.5 **5.64%**；30–45° 植被坡度占 **26.01%**、>55° 占 **0.05%**；開口坡地中 40–55° 的樹密度平均 **0.9562**。shrubs 平均 0.4328、grass 0.2556。
- 預設值調整會改變 renderer 所見的地形世界界限：相較前版，尺寸由 2048 m 見方增至 8192 m，垂直落差由 220 m 增至 900 m；使用 default 的 camera preset、地形 bounds／culling、距離與高度相關霧效需依新範圍校準。本輪保留 `TerrainParams`、`Terrain` 既有方法與取樣語意，僅加 `forest_character` 圖層；未改 renderer。
- dump 輸出 `out/terrain/height-hillshade.png`、`trees.png`、`shrubs.png`、`grass.png`、`bare.png`、`moisture.png`、`forest-character.png`，以及 2048×1024 `overview.png`（4 欄×2 列，末格留白）。已檢視 hillshade、bare、forest-character 與 overview 縮圖：中央主谷清楚、支稜分層，溪溝呈細線匯流，開口呈稀疏斑塊，林相值為平滑的數百公尺色塊。
- `cargo fmt -p forest-terrain --check`、`cargo clippy -p forest-terrain --all-targets -- -D warnings`、`cargo test -p forest-terrain` 均通過；**11 tests**。測試涵蓋預設參數與 900 m 高差、trees 平均 ≥0.85、開口與 bare 3–6%、40–55°坡樹密度、林相值範圍／確定性、水文守恆與邊界。
- 限制：4096² 是輸出網格，水文／主地形解算仍以 1024² 核心加 halo 執行（本預設約 8 m 解算間距），再插值到 2 m；1–8 m 以下地形細節與細溝沒有被模擬。這是滿足 8 秒生成目標的精度取捨，後續可在不變更輸出 API 下追加高頻細節層。

### M5 — voxel sidecars（2026-11-14 首版，T32 不變）

M5 仍以每資產 `.fvox` 表達樹冠體積；dense RGBA8 的 v1 header、hash、mmap view、編解碼與 voxelizer 均保留。首版13個sidecar合計7.00MiB、0.53秒／84,512KiB峰值的歷史量測不變；RGB材質factor／A近似光學密度的限制仍在。這次不重烘或改動`.fvox`。

### M6 — 地形樹冠殼，ADR 0005（T32，2026-11-17）

使用者已定案：[ADR 0005](adr/0005-m6-terrain-crown-shell.md)。正式M6是地形樹冠殼：地形mask／林相／植物帶與canopy_mood驅動無實例的宏觀冠場，2400→3000m漸入；prepass切稜線缺口，主terrain pass共用同一個vs_main並以Equal比對深度。地形殼無條件啟用，不再存在獨立proxy pass、`--proxy`或`forest.fproxy` producer／reader／recipe hash。M5不變。

獨立proxy的舊T25有效路徑曾為16.6487／15.8357／11.7294ms，三鏡超限且遠稜較差，現已退役；那些數字不是正式M6成本。歷史格式決定見ADR0004／STATUS T25，M6部分由ADR0005取代。

本輪固定scene／water／manifest／T19 pins、1440p晴天、600幀／30暖機／570平均；移除前為T30-B的proxy=false預設。排除同時進行的T31，固定驗證來源c70d34e（7eb384b＋0fdda8c）；完整hash、GPU程序互斥監控、逐pass與所有原始重測在out/t32。

| 鏡位 | 移除前 ms | T32 ms | 上限 ms |
|---|---:|---:|---:|
| ground | 13.4023 | 13.3601 | 14.4 |
| mid | 13.9025 | 13.9480 | 15.3 |
| aerial | 9.2983 | 9.3015 | 10.3 |
| lake | 13.4968 | 13.4184 | — |

mid／aerial的前後與稜線放大已親自目視；ground逐像素相同，mid／aerial RGB8 MAE<0.0001，四鏡提交統計一致（僅刪retired telemetry）。圖：`out/t32/compare-mid.jpg`、`compare-aerial.jpg`、`skyline-mid.jpg`、`skyline-aerial.jpg`；參考照片並排在reference-{mid,aerial}.jpg。直接縮小voxel stage IO的候選會增加約0.27ms，已改保留雙分量載體（第二量固定0），沒有proxy權重或控制留下。

fmt／workspace clippy all-targets -D warnings／138 tests（含9項實際GPU資產測試）全過；五路＋no-TAA4440幀與湖岸三項全過，handoff max6.3984≤7.5。逐幀PNG在report完成後刪除。已用tools/discord-post傳前後圖。額度／重跑細節／範圍見STATUS T32。

## 2026-11-15 — T7 A1 與 generated 貼地卡片交付

- 範圍：林床 imagegen／USD／baker／reader，以及貼地落葉／小草本卡片；未變更 renderer 或 `assets/forest.toml`。其他 A 軌選集審查及 B 軌畫面／效能分別進行，不將本次資產交付當成整體 T7 過關。
- 先看 `in_forest.JPG`、`out/wrap/ground.jpg` 與三張山景參考。四種 ground（濕落葉、腐植泥土、苔蘚、踩實落葉）各經生成與一次接縫／重複特徵修正；目視 3×3、height / normal / roughness 及 BC 解碼板。原圖／2048² PBR maps／USD 與 prompts 進 git，預覽位於 `out/t7-ground/`。
- 新增 `ground.fground` v1：獨立 80-byte header，四層三通道 BC7 sRGB / BC5 normal / BC7 ARHM，2048²→1² 共 **144 subresources、67,109,264 bytes**。mmap reader 驗證尺寸、完整 mip chain、檔案長度及 index；runtime 無 USD／圖像解碼。逐位元組契約在 `crates/forest-asset/README.md`，Fable 接線在 STATUS。
- 實際烘焙／`inspect` 通過；`tools/preview_ground.py` 解碼全部 144 subresources 並檢查 ARHM AO／metallic 通道；`out/t7-ground/baked-pbr.{jpg,json}`。
- 卡片：0.48 m 落葉簇、0.40 m 小草本，各 **32 tris／約 2.01 MiB**，真 alpha cutout，起伏貼地網格；來源 `assets/ground/cards/`，選集 `assets/ground-cards.toml`。bake／inspect／三向 coverage 通過（LOD0 差 **0%**），預覽 `*-card-lods.png` 已逐張看。未移除既有資產（淘汰由另一 A 軌負責）。
- 驗證：`cargo fmt --check -p forest-asset -p forest-bake`、capped clippy `--all-targets -- -D warnings`、capped test **12+11 通過**。沒有變更渲染 pass，所以無獨立的 GPU 前後比較；整體 ground 截圖／覆蓋率／效能由 B 軌以接線後畫面驗收。
- 已知限制：imagegen 原生 1254²，明確升採樣 2048²；height／roughness 是近似推導，AO 中性。3×3 未見明顯直線接縫，但不宣稱像素級週期掃描；遠距重複仍需 stochastic tiling。薄落葉卡須處理 sink，貼地卡不能代替及膝立體草本。

## 2026-11-15 — T8 A 樹木貼圖與目視協作

- 交付 `assets/trees/textures/`：兩種平滑灰褐／苔斑樹皮（basecolor／height／normal／roughness）與 moss／lichen mask；深綠、新葉各 2×2 四簇 RGBA atlas（color／normal／transmission）；完整樹蕨羽葉三張 maps，共 18 張最終 2048² maps。原始 imagegen 輸出 1254²，明確升採樣；生成／修正提示詞、推導腳本與驗證腳本均進 git（`53f7cae`）。
- 兩種樹皮修接縫後目視 2×3；葉片在白／暗綠／洋紅背景目視。相同 alpha、alpha-tested 白邊像素 0、最低透明邊距 33／27／115 px；線性 RGB 與單位法線驗證通過。UV 格子、16 px inset、實際 attachment UV、色彩空間與 normal 方向在 `atlas.json`／README／STATUS。
- A 自行產生並逐一查看 11 棵正式樹與 2 個新增竹叢的 side／top／below × 三級 LOD，共 117 格（`out/t8-textures/review/`），並比對 USDZ 內貼圖 hash。逐棵觀察與最假的三點在 STATUS：竹叢粗 LOD 巨型綠／粉褐紙片（不合格）、樹蕨輪轂式冠心、優勢木外圈葉球／硬叉與粗化質感。首輪巨大單片三角葉與舊樹蕨錐形莖已由 B 改善；回饋以最新版圖為準。
- 預覽與回饋已用 `tools/discord-post` 傳送（HTTP 200）。A 不改生成器、baker、renderer 或主 manifest；GPU 效能與整體林冠驗收由相應工作軌記錄。height／normal／roughness／mask／transmission 是生成外觀的近似推導，非實測材質。


## 2026-11-15 — T8 B 程序化喬木與資產驗收

- `tools/gen_tree.py`：固定種子遞迴 pipe 分枝／曲線掃掠、重疊橢球圓團冠、三張微彎交叉葉簇 PointInstancer；3 樹型 × 3 變體、2 樹蕨、2 五竿局部竹叢。自足可重現 USDZ、Z-up 公尺、幹基原點；不改 A 原貼圖。九喬木 13.19–20.56 m、15–32 cm 胸徑、55–66% 枝下高，樹蕨莖 3.31／4.14 m。
- 離線整棵 LOD 保留完整四邊形 UV／成對覆蓋校準，枝幹按材質簡化且預留葉冠預算。複合竹叢有界最低預算與 1 m 舊葉補償上限。runtime ABI 與 renderer 未改；baker 必要修改已各自立即 commit。
- 11 個生成樹型全部三視角 × 三 LOD 目視；九喬木最粗各 2k 仍為連續綠冠。樹蕨最粗 538／576 面，竹叢約 20k。最終樹圖 `out/t8/review-release/`、竹圖 `out/t8/groves-final/`、場景對照 `out/t8/scene-comparison.jpg`。粗卡可擴面，未聲稱每個粗階三角邊 ≤0.6 m 或 runtime 連續 LOD 已完成。
- 正式 manifest 26 筆全量 bake／inspect 通過；13 套 USDZ 的原生尺寸、DBH、實例、展開面數、貼圖 hash、ZIP 對齊與 deterministic 測試通過，15 voxel sidecar 通過。fmt／clippy -D warnings／24 Rust tests／9 Python tests 通過。逐筆高度／散佈層／密度／群聚及 0.85–1.2 縮放交接 STATUS。
- 相同 snapshot 執行檔、RTX 3080 Ti／Vulkan、1440p／120 幀／固定時間：T7→T8 預設 ground 14.821→44.021、mid 15.842→77.097、aerial 10.650→32.341 ms；雙方 voxel+proxy 為 12.086→21.573／6.968→18.561／5.317→6.383 ms。新闊葉冠的幾何／alpha overdraw 顯著退步，植被與陰影 pass 待 Fable 收斂；未更動尚未驗收的遠階預設開關，未將資產通過當整體效能通過。每 pass 原始 json 與可重跑條件在 STATUS。


## 2026-11-15 — T8 首腦退件後的資產修整與成本自查

- 新 imagegen 濕潤灰褐／紅褐樹皮、縱紋／苔／地衣，線性平均亮度 0.090／0.128／0.174，原圖與 prompt 在 `assets/trees/textures/revision/`；PBR 近似推導與校準可重現。原 A 貼圖保留。
- 同樹型變體胸徑成熟木 8–40 cm、傾斜與 S 彎、部分附生蕨與細藤。優勢木冠幅約 10–12 m、厚度 40% 幹高、團塊交疊；另加 3 被壓木／3 林下低分枝木／3 樹苗，填 1–6 m 視線空層。正式 manifest 35 筆。
- 全 20 生成植株三視角三級 LOD 與代表兩原型／四 whole 級已目視。35 bake／inspect、22 USDZ contracts／SHA／貼圖 hash、24 voxel sidecar 通過；fmt／scoped clippy -D warnings／24 Rust＋10 Python tests 通過。證據 `out/t8-revision/`。
- `audit_tree_lods.py` 記錄每資產六個 runtime 級三角形／真實 error／投影切換估計，STATUS 有逐筆表與建議像素高度。發現原 mid 九種主樹均已 2k，主視角 130.63M 面；不是誤差太大卡在近原型。部分 W0 成本高於 N1、小樹與竹有重複階，已明列給 Fable。
- 固定同一舊 snapshot（不含 Fable 並行 runtime 改動），1440p／120 幀／freeze-time：ground 42.915→31.610 ms、mid 77.257→91.781、aerial 32.167→47.478。近場遮蔽改善並降成本；寬密冠層提高遠場 alpha 成本，mid／aerial 仍退步，未宣稱效能預算過關。新資產全部尺度／密度／群聚、六級面數／error／像素建議與逐 pass 表交接 STATUS；runtime 遠階／剔除仍由 Fable 收斂。


## 2026-11-16 — T16-A 調參面板

- 接手 Fable 未提交的 RenderTuning／egui 接線，補完 GPU 測試 API、輸入隔離、有限範圍數值編輯、每組重設、TOML 與三層 GPU 密度保留比例。F1 開關，存載與按鍵詳 STATUS；headless 計時 JSON 附完整 tuning。
- DISPLAY=:1 實際視窗截圖 `out/t16/panel.png` 已傳 Discord；`ui` timestamp 0.032768 ms，關閉後完全不送 UI pass。
- 同 `out/t13c/scene.bin`／RTX 3080 Ti／1440p／120 幀：改前→面板關閉 ground 12.7756→12.6927、mid 11.7455→11.5166、aerial 7.5997→7.3179 ms，逐 pass JSON 在 `out/t16/`。舊快取 proxy hash fallback 前後一致，非 T16 新地形驗收。
- scoped fmt、clippy all-targets -D warnings、app 8／renderer 50／GPU 8 Rust tests、五條動態路徑（含 handoff no-TAA 對照）全過。雲霧參數契約已建立，體積霧渲染與天氣畫面由接續 B 完成。


## 2026-11-16 — T16-B 雲霧與天氣

- 谷霧／雲海、迎風坡／霧林帶山嵐、低雲穿山及雲內相機，以既有半解析度air讀深度／地形／CSM共同積分；頂面雙尺度起伏、風平移、自陰影與天空遮蔽。高雲在相機接近前連續交接，遠低雲用步長mip與末端淡出。四種天氣、濕表面、體積品質與不透明度除錯進RenderTuning／面板／TOML。
- 新地形同快取、1440p、120幀：改前→預設晴天 ground13.2953→13.5052、mid11.2801→11.4356、aerial6.0525→6.1564 ms，最大增量0.2099 ms，低於0.6ms及三視角上限。各pass在 `out/t16/performance.md` 與原始JSON；proxy fallback前後相同。非預設體積天氣成本另列STATUS。
- 面板與四天氣×三視角、參考對照圖均在 `out/t16/`，已目視／Discord傳送。固定曝光TOML重現RGB8平均差0.00000407；scoped fmt／clippy／67 Rust tests、五路動態與handoff no-TAA對照全過。分別提交B1／B2／B3／B4，未更動terrain與水renderer。


## 2026-11-16 — T17-1 水面接線

- 同一水文Terrain接河湖mesh、深度吸收／折射、SSR與天空fallback、沿流速法線／急流白沫、banks與exposure地表材質；crossings與抬高引道生成木橋。river／lake鏡位與面板水群組、真LOD色／明示範圍的植被overdraw完成。
- 1440p同水文快取與T16選集：ground13.4776→13.8204、mid11.4005→11.5946、aerial6.0229→6.2217 ms；river6.4771／lake9.4465。water draw0.051–0.068、copy0.109–0.137 ms。原始圖／JSON與限制見STATUS和out/t17。
- scoped fmt／clippy／app9+renderer52+GPU9 tests過；全任務workspace／動態驗收接續執行。未動其他工作者的assets。


## 2026-11-16 — T17 天氣修正、擴湖與最終驗收

- 多雲的全球平坦雲底改局部起伏／柔邊；固定aerial回歸RGB8水平跳變46.53→18.83（門檻25）。起霧分開高積雲、谷間霧與貼坡山嵐；晨光自動曝光解除EV10下限；預設1900山脊保留闊葉共存，針葉只成局部群，2900對照仍為針葉林帶。每項獨立提交與同鏡位前後圖見STATUS。
- 只調terrain湖半徑／深度參數，保留原岸高限制與開口算法，湖2120→35000 m²（3.50 ha）、最深7.85 m，terrain26既有測試全過。新交付riparian專用模型仍待獨立河岸池接線，未讓它們進一般森林；本任務banks地表材質已完成。
- 同新水文快取、T16固定選集、1440p、120幀（24暖機）：T16→T17 ground12.9541→13.2091、mid11.0209→11.0335、aerial5.8870→6.4421 ms。正式選集ground13.2663／mid10.6643／aerial6.7819／river6.2542／lake9.2883 ms，全數在晴天上限；逐pass `out/t17/gpu-timestamps.csv`，原始JSON與hash可重現。
- workspace fmt／clippy all-targets -D warnings／126 tests（含正式資產GPU9）全過；五路動態walk1200／fern360／tree360／sky120／handoff1200及no-TAA1200對照全部0失敗，未放寬門檻。out/t17含五鏡位、四天氣mid、四項修正與湖大小同鏡位對照；四張參考並排圖已目視，連原圖與實際視窗水面板分四批Discord HTTP200。既有遠山冠層／voxel距離邊界限制如實保留於STATUS。


## 2026-11-16 — T18 溪谷、湖岸、陡坡與天氣驗收

- 溪道／卵石灘隨流量放大、濕格10 m內排除喬木，T17-A濱溪專用散佈先選固定密度類別再選變體；支撐／水深／坡面限制保留。乾灘與濕水線分色，跌水白沫補受陰影控制的日光。XY替代樹冠退出垂直壁；主地形grid128／近陰影128、遠陰影64與水面交替對角線消除穿水三角，原陡岸回歸通過。
- 湖岸0.12 m淺灘漸深、20 m乾岸過渡與不規則岸線，湖3.63 ha；水下石頭不再計空氣界面鏡面，湖面cyan點3684→1，SSR二分交點保留對岸倒影。霧地高與鏡射遠山對齊，欠解析遠山嵐交給大氣霾，暗帶3075→25。陡侵蝕溝退出濕床誤分類，三向岩質／碎石與噪聲森林邊緣，固定岩塊細節RMS0.572→2.385 RGB8。
- 同T17鏡位／選集、1440p、120幀（24暖機）：ground13.1781→13.5083、mid10.6131→11.2412、aerial6.4591→7.3157、river6.2227→6.6350、lake9.1675→9.2884 ms，三晴天上限全通過。逐pass前後CSV、原始JSON與binary／場景hash在out/t18。
- workspace fmt／clippy all-targets -D warnings／127 tests全過，五路動態及no-TAA共4440幀0失敗、六畫面／資料回歸全過；未放寬既有門檻。五晴天視角、四天氣mid、同鏡位對照與三張台灣參考並排已目視，兩批Discord HTTP200。極近2 m溪面與程序白沫的限制、剛性石灘平面支撐限制如實記STATUS，沒有自行新增不可逆水文架構。


## T19 renderer 進度（2026-11-16；未完成驗收）

水面連續化、陡岸AO／根部三角面取高與真木質補畫、乾侵蝕溝岩質／漸稀林緣均已提交，正式程式d834a94。1440p晴天ground13.0834／mid11.6556／aerial7.6380／river7.1873／lake9.8344 ms；前後逐pass、固定相機與hash在out/t19/。workspace fmt／clippy／131 tests通過；tree動態路徑第340–342幀葉面距離檢查失敗，handoff未完成。Session4%依停止線停工，接續與圖像限制詳見docs/tasks/STATUS.md的T19段。

## 2026-11-22 — T37 植被 LOD 交接：Blender spray card（ADR 0008）

- 問題：使用者在 LOD viewer 看到「遠看枝葉粗大、最細模型反而細碎，靠近劇變」。量測：whole LOD 一葉一卡，預算只留 1/4–1/30 葉卡，覆蓋率校正把葉放大 ×4（whole0）到 ×17–20（whole3）；中景原型 L4/L5 被 meshopt 削到每枝 3–6 面，樹冠覆蓋率 0.055→0.023→0.016，接 whole0 又回 0.054。
- 修法：`tools/spray_cards.py` + `tools/blender_spray_render.py`（Blender 5.2 headless Cycles）把每個葉原型渲染成整枝 spray card（每資產自帶葉 atlas）；baker 以卡片 override ≤24 面的原型層級並給卡片真實 +U 切線；runtime v2 原型路徑讀取 override。32 個喬木資產套用（spruce／pine_five／兩個竹叢用正交雙卡），地被 arrow_bamboo／juniper／rhododendron 因 overdraw 還原。
- whole0–3 放大倍率：dominant_01 4.1/7.1/12.1/17.1 → 1.05/1.05/1.70/2.39；全部 32 資產 ≤×2.8（原最高 ×20）；逐資產前後在 `out/t37/scales.txt`。dominant_01 原型 L4 30.7k→12.2k 面、覆蓋率 0.023→0.052。
- 1440p RTX3080Ti、300 幀／30 暖機、前後交錯兩輪：ground 14.302→14.420（+0.12）、mid 14.511→14.721（+0.21；veg:phase1 1.117→1.320，中景樹冠恢復完整覆蓋的像素成本，舊值來自被掏空的 L4/L5）、aerial 9.744→9.771 ms；main 植被三角形 ground 6.38M→5.48M。原始 JSON／截圖 `out/t37/bench/`，摘要 `gpu-timings.txt`。
- 驗證：fmt／clippy --workspace --all-targets -D warnings／workspace 161 tests（新增 baker spray override、runtime v2 override 回歸）；五路動態全 0 失敗：walk 3.659、fern 0.773、tree 6.988、sky 0.0327、handoff 6.379≤7.5。比較圖 `out/t37/dominant01-chain-light.png`、`cmp-{ground,mid,aerial}.jpg` 已傳 Discord。

## 2026-11-22 — T37-B 樹形：分叉主幹（依使用者登山照片）

- 照片（`~/Downloads/taiwan_mountains_photo/`，次生闊葉林林內）：細長主幹在樹冠下分成 2–3 支上揚的共同主幹，非一根直桿頂一顆球。`tools/gen_tree.py`：dominant／competitive／subcanopy 與 suppressed（變體 01、03）在 clear bole ×0.88 處分叉成 2–3 支微弓 leader（面積守恆半徑），冠團 scaffold 改由 leader 長出；冠團中心、冠幅、葉量不變以保持鳥瞰「花椰菜」閉合樹冠（look-target）。葉 spray 沿小枝外 30% 分布。suppressed_02（單 leader）輸出逐位元不變，證明未分叉樹不受影響。
- 12 個資產重新產生→spray card→重烘；whole 放大 ×1.03–2.45、IoU 0.63–0.77。1440p 同場次交錯：before／spray-only／spray+fork ground 14.521／14.419／14.609、mid 14.531／14.721／14.518、aerial 9.772／9.771／9.677 ms（`out/t37/gpu-timings-form.txt`）。
- 動態：walk 3.839、fern 1.042、tree 2.878、sky 0.0327 全過。handoff 自動選葉目標因樹形改變移動約 2 m，30 m→3 km 視線改穿過鄰樹冠，前 40 幀鏡頭前掠葉（MAE 23，非 LOD 跳變）；以 T37 前同一目標點重放：6.215≤7.5、no-TAA 參考 8.640<12。`temporal_suite.py` 從此固定 handoff 目標點（HANDOFF_TARGET）。
- 既有問題（未改）：`tools/validate_trees.py` 的 bamboo_grove coarse 19k–60k 斷言在 T37 前的 baked 也失敗（coarse 4000），是過時的 T8 檢查。
- 樹蕨改用 `--crossed`：whole 輪廓 IoU 0.42/0.46（單卡）→ 0.49/0.53（原逐葉 0.56/0.54），放大 ≤×1.01（原 ×4.4），whole0–3 面數 29k/12k/4k/2k → 1.6k/1.6k/0.9k/0.5k，遠景保持拱形葉輪廓（`out/t37/treefern-chain.png`）。

## 2026-11-22 — T37-C 遠密近疏：voxel 樹冠不透明度與近景葉量

- 使用者看 2.5 km→4 m 飛入影片（`forest-app --capture-path flyin`，新增的展示路徑）仍覺得「遠景樹密、拉近變疏」。
- 量測：同一棵樹在 LOD0 到 whole3 各層的側面樹冠填滿率一致（dominant_01 皆約 0.70），所以不是 LOD 跳變。固定鏡位切換 `--voxels`／`--no-voxels` 後，300–700 m 的 voxel 樹冠是實心亮綠球，網格樹冠則較暗、有縫隙（`out/t38/vox/grid.jpg`）。
- 根因：`veg_voxel.wgsl` 把 cell 密度 ×2.5，射線不透明度達 0.25 就輸出不透明像素，也沒有樹冠內部自遮蔭。
- 修正（shader）：
  - 每步不透明度改為 `1-(1-a)^step_cells`（不再乘增益）。
  - 每像素以 representation noise 抽一個門檻，射線累積不透明度越過門檻即保留並停止，否則 discard（stochastic transparency，TAA 平均）。這樣保留機率等於射線不透明度，dense 樹冠只要幾步。
  - 步距 0.85→1.2 cell。
  - 命中點往太陽方向取 3 個濾波樣本做自遮蔭。
  - 結果：voxel 與網格畫面平均亮度差 ≤3%（原約 +11% G），見 `out/t38/vox/a3-grid.jpg`。
- 近景：`gen_tree.py` `SPRAY_SCALE` 讓 dominant／competitive／subcanopy／suppressed 的枝葉 spray 實例放大 1.3 倍。12 棵重新產生並重新套用 spray card；dominant_01 側面填滿率 0.70→0.77，whole LOD 補償倍率 ≤2.84。
- GPU（RTX 3080、2560×1440，before/after 交錯 2 輪平均，`out/t38/bench/`），before→after，單位 ms：

  | 視角 | 整幀 | veg:voxel1 | veg:phase1 | shadow:veg |
  |---|---|---|---|---|
  | ground | 14.667→14.764 | 1.546→1.390 | 6.454→6.577 | 1.410→1.592 |
  | mid | 14.441→14.294 | 5.830→5.350 | 1.362→1.603 | — |
  | aerial | 9.554→9.398 | 2.413→2.200 | — | — |

  - phase1／shadow 增加來自 spray 變大。
  - 第一版沒有提前終止、自遮蔭用 16 步，mid 整幀為 17.91 ms，已捨棄。
- 動態五路 0 失敗：walk 3.42、fern 0.74、tree 2.21、sky 0.033、handoff 6.24（≤7.5）。
- 前後飛入對照 `out/t38/flyin-compare.mp4` 已傳 Discord。

## 2026-11-22 — T37-D 畫面閃爍：TAA 收斂

- **靜止閃爍指標**：`out/t39/static/run.sh`。固定鏡位、`--no-wind --freeze-time`，取最後 40 幀，算逐幀亮度平均變化。
- **舊 TAA**：6.7（47% 像素 >4）。葉緣全在閃（`out/t39/static-flicker.jpg` 左）。
- **根因**（`taa.wgsl`）：
  - 上一幀深度取自不同 jitter 位置，單像素深度比對（1.5%）幾乎拒絕所有葉緣 history。
  - 剩下的被 1.25σ variance clip 拉回當前幀。
  - 靜止也只混 0.90。
- **修正**：
  - 速度 <1.5 px 時，3×3 鄰域任一舊深度符合即沿用 history（移動時維持嚴格判定，第一版沒分速度，handoff TAA 對照誤差 12.7 > 12、有拖影）。
  - 靜止時 clip 2.5σ，移動漸收到 1.25σ。
  - 靜止混合 0.97。
- **結果**：
  - 靜止閃爍 6.7→1.35（9% 像素）。
  - 五路 0 失敗，誤差平均：walk 1.93→1.78、tree 1.13→0.80、fern 0.49→0.45、handoff 3.79→2.82（max 6.24→5.02）。
  - TAA 對照誤差 9.54→10.09（≤12）。
- **GPU**（1440p，交錯 2 輪，ms）：
  - TAA pass 0.23→0.33。
  - 整幀 ground 15.34→15.65、mid 14.95→15.04、aerial 9.80→9.82。
  - 本輪機器整體比 T37-C 慢約 0.5 ms，兩邊同條件。
- **其他量測**：
  - 關 TAA 時靜止仍閃（1.66），全部來自 GI 接觸陰影每幀換雜訊（`contact_m = 0` 後 0.02）；開 TAA 時已平均掉。
  - 屏幕空間 dither 不是移動閃爍來源：固定 dither 或完全移除，400 幀飛入的二階時間差都不變（32.4／31.9／32.3），因此不做物體空間 hashed dither。
  - 該指標在飛入時被放射狀運動主導，不適合當閃爍指標；以 temporal suite 的運動補償誤差為準。
- **剩餘**：移動中次像素葉片的幾何鋸齒。根本解法是更多取樣（植被 MSAA＋alpha-to-coverage 或超取樣），與 visibility buffer 支柱衝突，需使用者決定。

## 2026-11-22 — T37-E 植被 MSAA 4× + alpha-to-coverage（選項，ADR 0009）

- 使用者要求加入此選項：面板「植被」群組、`[vegetation] msaa`、`--veg-msaa`，預設關閉。
- 數據見 ADR 0009：
  - ground 15.07 → 25.28 ms、mid 14.46 → 16.02 ms、aerial 9.49 → 10.24 ms。
  - 靜止閃爍 1.35 → 0.89。
  - 五路 0 失敗，誤差全降。
- 對照影片 `out/t39/msaa-compare.mp4` 已傳 Discord。

## 2026-11-23 — T41 針葉樹與檳榔擬真化

- 使用者要求重新設計 8 種針葉樹與 areca_palm（有 variant 要在形狀上有區別）。舊版是同一套「主幹＋規則層枝＋枝端小葉團」，各種只差參數，樹冠稀疏。
- `tools/tree_forms.py`：每個物種有自己的枝序模型（冠形輪廓、分枝角、重力下垂、側枝、葉 spray 朝向），只產生 spray 候選點，再均勻抽稀到 1.3M 展開三角形預算，讓樹冠均勻填滿。
  - 鐵杉：分叉多頭、平頂分層的傘形；葉片成水平板。
  - 雲杉：高聳細尖塔，枝下垂掛小枝簾。
  - 冷杉：短而密的輪生枝，鈍頂圓錐（高度 ×0.85）。
  - 紅檜：板根巨幹、斷梢枯頂、少數粗大彎曲枝端的雲團狀葉塊。
  - 扁柏：通直主幹、緻密圓錐冠。
  - 台灣杉：柱狀長幹、高位圓頂冠、下垂鞭狀小枝。
  - 二葉松：彎幹、不規則平頂冠、上翹枝端的刷狀針叢。
  - 華山松：分層輪生、寬圓錐、長針下垂。
  - 檳榔 01：10.5 m 成株，環紋單幹、綠色冠莖、9 片拱形羽葉（含下垂老葉）與果穗。
  - 檳榔 02：5.2 m 幼株，斜幹、7 片較短且上舉的羽葉。
  - 針葉 spray 加 ±roll（V 形持葉），近看不再像水平梯子。紅檜改用扇形 scale_fern 小枝（與扁柏同），台灣杉保留下垂型。
- 流程：`gen_t11_assets.py --only` → `spray_cards.py`（spruce／pine_five／pine_two 用 `--crossed`；pine_two 單卡頂視覆蓋率 0.86 校正失敗）→ 全量 bake 85 筆通過。whole LOD 放大 ≤×2.7（ADR 0008 目標 ≤2.8），各 LOD 側視像素與 LOD0 差 ≤13%。
- 1440p RTX3080Ti，300 幀 freeze-time：

| 視角 | 改前 total | 改後 total | veg:phase1 改前→改後 |
|---|---|---|---|
| 2900 m ground（兩輪平均） | 14.72 | 17.08 | 6.03→7.72 |
| 2900 m mid | 11.16 | 10.89 | 0.40→0.44 |
| 2900 m aerial | 8.95 | 8.79 | 0.00→0.00 |
| 1900 m ground | 15.93 | 16.01 | 6.65→6.74 |
| 1900 m mid | 14.83 | 14.87 | 1.60→1.60 |
| 1900 m aerial | 10.20 | 10.24 | 0.00→0.00 |

  - 2900 ground 的主植被三角形幾乎不變（5.75M→5.81M），增加的是冷杉樹冠變滿後 alpha-test 覆蓋的像素。待使用者決定是否以較稀的冷杉換回時間。
- 證據：`out/t41/`（compare-0/1.jpg 改前後 LOD，scenes.jpg 四個場景，g2900-cmp.jpg 加 roll 前後，bench/gpu-timings.txt）。

## 2026-11-23 — T42 每種植物自己的貼圖；修正遠近密度與 LOD 色差

- 使用者要求每種植物用各自的貼圖（允許用 codex-alice 的 imagegen），並回報 taiwan_spruce_01 由遠到近葉量不自然、不同 LOD 葉色不同。
- 貼圖：codex-alice（gpt-6.1-sol）的 built-in image_gen 產生 15 張 1254² 原圖，prompt 在 `assets/foliage/species-prompts.json`，原圖在 `assets/foliage/source/`。
  - 樹皮 9 種：鐵杉、雲杉、冷杉、紅檜、扁柏、台灣杉、二葉松、華山松、檳榔（環紋）。
  - 葉 6 種：紅檜、扁柏、台灣杉、二葉松單束、華山松單束、檳榔小葉。鐵杉、雲杉、冷杉原本就有各自的針葉小枝貼圖。
  - `tools/prepare_species_textures.py` 處理，不放大：葉長邊 1214–1222 texel；葉亮度校準到被取代的共用圖格的平均線性亮度，樹皮各自設定平均反照率並淡化接縫。
- 遠近密度（spruce 側視 near mid 覆蓋率 -47%）有兩個原因：
  1. baker 只在原型層級 ≤24 面時換成 spray 卡。660 面的針葉小枝在約 140 面時針葉已被削光，卻沒有被換掉。改為 ≤ max(24, LOD0 面數/4) 就換卡（`whole.rs` `SPRAY_OVERRIDE_FRACTION`）。
  2. spray 卡是 3D 小枝（針葉成 ±50° V 形）的正面投影，從各角度看平均少 25–32% 覆蓋。`compensate_lods.py` 以前只在有 whole LOD 時補償 whole，現在也補償近段被換成卡的原型層級。
  - 結果：10 個資產加 dominant_01 的每一層側視／斜視覆蓋率都在 LOD0 的 ±13% 內（spruce near mid -47% → +6%）。
- LOD 色差：小枝木質莖取的是樹枝根部的橘褐 texel，又比針葉粗。LOD0 時莖是次像素看不到，但 Blender 渲染 spray 卡時被完整解析，遠景全偏橘。側枝改取針葉綠 texel、莖變細（主軸 2.5→1.6 mm，側枝 0.9→0.6 mm）。spruce 各層平均色 LOD0 (89,88,48) → whole3 (85,88,40)。
- 1440p freeze-time，T41 → T42：

| 視角 | total（ms） | veg:phase1（ms） |
|---|---|---|
| 2900 ground | 17.08 → 16.52 | 7.72 → 8.04 |
| 2900 mid | 10.89 → 10.42 | 0.44 → 0.44 |
| 2900 aerial | 8.79 → 8.40 | — |
| 1900 ground | 16.01 → 15.26 | 6.74 → 6.63 |
| 1900 mid | 14.87 → 15.45 | 1.60 → 1.68 |
| 1900 aerial | 10.24 → 9.81 | — |

  - 單輪數據，±0.6 ms 在機器噪音內。
- 已知（T41 已存在，未修）：2900 ground 近鏡頭低枝有部分針葉卡片呈黑色。
- 證據：`out/t42/`（src-sheet.jpg 原圖，chain-colour.jpg 各 LOD 色與覆蓋率，scenes.jpg，bench/gpu-timings.txt）。


## 2026-11-23 — T43 遠景樹的靜止雜訊（TAA 深度判定）

- 使用者回報：風力設為 0 後，遠景樹仍有雜訊。
- 根因（`taa.wgsl`）：遠景樹冠的 LOD／voxel 交接與 voxel 樹冠都用螢幕空間 dither，由 TAA 平均。dither 讓同一像素這幀是樹冠、下幀是後方山坡，重投影深度在兩個面之間跳。T37-D 的 3×3 舊深度比對在密林中找不到相符的面，就丟棄 history，每幀直接顯示 dither。
- 修正：速度 <1.5 px 時，舊深度落在**當前** 3×3 深度範圍內（±1.5%）也沿用 history。兩個面現在都在畫面上，所以不是遮擋揭露；顏色 clip 照舊限制混合。
- 靜止閃爍（1280×720，`--no-wind --freeze-time`，最後 30 幀逐幀平均差 /255，括號為 >4 的像素比例），改前 → 改後：

| 視角 | 改前 | 改後 |
|---|---|---|
| 2900 ground | 4.21（25.9%） | 0.82（1.3%） |
| 2900 mid | 0.74（5.2%） | 0.30（0.9%） |
| 2900 aerial | 0.14（0.27%） | 0.12（0.13%） |
| 1900 ground | 1.87（12.0%） | 0.50（0.5%） |
| 1900 mid | 1.19（7.9%） | 0.51（1.0%） |
| 1900 aerial | 0.22（0.52%） | 0.18（0.15%） |
| T37-D closeup（`static.sh`） | 1.34（9.1%） | 0.48（0.28%） |

- temporal suite 五路 0 失敗，運動誤差平均：walk 1.77→1.70、tree 0.80→0.66、fern 0.45→0.44、handoff 2.81→2.56（max 5.00→4.59）；no-TAA 對照 10.09→10.29（≤12）。
- GPU（1440p，freeze-time，交錯 2 輪，ms）：TAA pass 約 0.31→0.41（+0.1，多讀 9 個深度）。

| 視角 | 改前 total | 改後 total |
|---|---|---|
| 2900 ground | 15.99 | 16.01 |
| 2900 mid | 10.24 | 10.12 |
| 2900 aerial | 8.38 | 8.11 |
| 1900 ground | 15.32 | 15.42 |
| 1900 mid | 14.80 | 14.93 |
| 1900 aerial | 9.70 | 10.36 |

  - 除 TAA pass 以外的差異是機器噪音（1900 aerial 的 TAA 只 +0.12）。
- 證據：`out/t43/`（compare.jpg 改前後閃爍熱圖，views.log，dyn-old／dyn-new，static-old／static-new）。

### T43-B 轉動鏡頭時的遠景雜訊

- 使用者回報：轉動鏡頭時遠景樹仍有雜訊。
- 根因：遠景樹冠的 dither 要靠 TAA 累積約 30 幀才平滑。舊 TAA 以**螢幕速度**判斷是否在動；一轉鏡頭（0.25°/幀 ≈ 3.5 px）就改用單像素嚴格深度比對、1.25σ clip、較低混合權重，dither 像素的 history 幾乎全被丟掉。但只有**平移視差**會揭露被遮住的面，純轉動不會。
- 修正（`taa.wgsl`）：
  - 算每像素的平移視差（實際重投影位置 − 純旋轉重投影位置，像素）。深度判定範圍、variance clip、混合權重都改依視差，不依螢幕速度。
  - history 改用 Catmull-Rom 4×4 取樣（原為 bilinear）。只改視差判定時，轉動中每幀 bilinear 重取樣讓樹冠明顯糊掉；cubic 的 overshoot 由後面的 clip 去除。
- 新增 `--capture-path pan`：固定位置，yaw 在整段轉 30°。量測 `out/t43/pan.sh`（2900 mid 位姿）＋ `out/t43/panflick.py`：以已知 yaw 精確反投影前一幀，算轉動補償後的逐幀差（/255，下方 2/3 畫面）。

| 120 幀轉 30° | 轉動補償閃爍 |
|---|---|
| 改前（T43） | 4.65 |
| 只放寬深度判定 | 1.80 |
| 視差決定判定／clip／權重（bilinear） | 1.10，但明顯糊 |
| 再加 Catmull-Rom（採用） | 1.26，接近靜止收斂畫面 |

  - 40 幀轉 30°（約 10 px/幀）同樣 1.1 左右。
- 靜止六視角與 closeup 閃爍與 T43 相同（純靜止時視差 = 0，行為不變）。
- temporal suite 五路 0 失敗：walk 1.70→1.60、fern 0.44→0.51、tree 0.66→0.73、handoff 2.56→2.91（max 4.59→4.97，門檻 7.5）；no-TAA 對照 10.29→10.05（≤12）。
- GPU（1440p，交錯 2 輪）：TAA pass 0.40→0.50 ms（16 個 history 讀取）；整幀 +0.06～0.10 ms。
- 證據：`out/t43/pan-compare.jpg`（上：改前／改後轉動閃爍熱圖；下：轉動中畫面 改前／bilinear／Catmull-Rom／靜止收斂），`out/t43/suiteF.log`、`dyn-F/`。

## 2026-11-23 — T44 遠景地表貼圖（草地、箭竹草原、岩壁、碎石坡）

- 使用者回報：中景俯視時，山上的草地與岩壁有模糊、不真實的感覺，希望用 imagegen 生成較真實的遠景貼圖。
- 原因：遠景地表完全是程序化噪聲。草地是平滑色塊加圓形「灌叢」cell（遠看是一塊塊深色斑），岩壁的 160 m strata fbm 在遠處呈等高線狀色帶。近距離的林床貼圖是 2 m 平鋪，只用在近處。
- 新增 `assets/far-ground/`：codex-alice（gpt-6.1-sol）built-in image_gen 產生 4 張俯視、平光、可平鋪的原圖：草地（芒草叢）、玉山箭竹草原、板岩／片岩岩壁、碎石坡。prompt 與原圖都在該資料夾。
  - `tools/prepare_far_ground.py`：去除大尺度光照漸層、offset cross-fade 讓邊界可平鋪（接縫差 7.5–12.6，與內部相鄰差 7–9 同級）、各通道校準到原程序化地表的平均反照率（只換細節、不改整體色調），以亮度推導溫和的高度、法線與粗糙度。
  - 沿用 ground 容器格式與 baker：`tools/extract_ground.py` 改讀資料夾內 `layers.json` 的四層名稱（林床仍是 leaves／mud／moss／path）；`forest-bake ground --source assets/far-ground --out baked/far-ground.fground`。
- 渲染（`terrain.wgsl`、`forest_floor.rs`）：
  - floor bind group 加 binding 7／8（遠景 base、normal 陣列），`controls.z` = 平鋪公尺數。沒有 `far-ground.fground` 時用 1×1 佔位，維持程序化。
  - 距離 25→90 m 漸入：草地／箭竹（兩個尺度、第二個旋轉，以低頻噪聲混合，避免看出重複）、碎石坡與 talus、林線以上的箭竹覆蓋；岩壁以 triplanar 單一尺度取樣（保留劈理方向與銳利度）。草地的程序化斑塊法線隨之淡出，改用貼圖法線。
  - 遠景樹冠代表色蓋住 92% 的地方不取樣（地面最多透出 8%），每層每像素最多取樣一次。
- GPU（1440p，freeze-time，交錯 2 輪，ms，T43-B → T44）：

| 視角 | total | terrain pass |
|---|---|---|
| 2900 ground | 15.71 → 15.79 | 0.651 → 0.663 |
| 2900 mid | 10.10 → 10.30 | 1.415 → 1.605 |
| 2900 aerial | 8.28 → 8.42 | 1.761 → 1.869 |
| 1900 ground | 15.23 → 15.35 | 0.711 → 0.729 |
| 1900 mid | 14.46 → 14.49 | 0.922 → 0.970 |
| 1900 aerial | 9.57 → 9.61 | 1.601 → 1.639 |

  - 第一版（樹冠下也取樣、碎石與箭竹重複取樣）terrain 最多 +0.47 ms；最佳化後最多 +0.19 ms（2900 mid，大片高山開闊地）。
- 已知：岩壁的貼圖在背光面仍偏暗、偏藍且細節不多（只換了顏色，法線仍是程序化 relief）。近距離（<25 m）維持原本的林床貼圖與程序化地表。
- 證據：`out/t44/`（src-sheet.jpg 原圖，compare.jpg、compare-zoom.jpg 改前後，bench2.log）。

### T44-B 遠景地表融入與灌叢接手

- 使用者回報：遠景草地仍像貼上去、無法融入；往前飛時矮灌叢才一棵棵冒出來，遠看以為全是草。
- 原因：
  1. 第一版直接以照片顏色取代草地。照片比近處的程序化黃綠草灰暗，近遠色調斷開；陡坡上垂直投影把貼圖拉成條紋。
  2. 空地裡的灌叢是實例，依螢幕大小在約 30–80 m（1440p，32→84 px）淡出；林下層的散佈視窗半徑也由這個門檻決定，單獨放寬空地灌叢會讓林下層實例數變成 4 倍以上，所以不從實例端解。第一版又連帶蓋掉了地表原本代表灌叢的程序化叢團。
- 修正（`terrain.wgsl`）：
  - 草地／箭竹改為「細節調變」：程序化顏色 × 貼圖 ÷ 貼圖校準平均（`FAR_MEADOW_MEAN`／`FAR_BAMBOO_MEAN`），近遠同一個色調，只多了草叢細節；碎石與岩壁仍直接取代。
  - 草地依法線做 triplanar（平地只取一個面），陡坡不再拉成條紋。
  - 地表灌叢叢團當作實例的接手：以同一個投影大小門檻在實例淡出時才出現（近處不重疊），改為 3 m cell、深綠自遮蔽色調（原本與草同亮度，看起來像草丘）。
- GPU（1440p，交錯 2 輪，T43-B → T44-B）：terrain pass 最多 +0.24 ms（2900 mid 1.428→1.664）；總幀時間差在噪音內。
- 仍在：2900 mid 遠處草坡上的淡色圓丘是 T44 前就有的程序化草丘法線。
- 證據：`out/t44/cmp-v3.jpg`（中景：原始／T44／T44-B 色調），`out/t44/cmp-v4.jpg`（上：空地上方近看、下：中景，左改前右改後），`bench3.log`。

## 2026-11-23 — T45 空地灌叢由遠拉近時成批冒出

- 使用者回報：從遠方拉近，會突然看到很多矮樹冒出來。
- 量測工具：新增 `--capture-path approach`（沿 `--pos`→`--look` 視線直飛 280 m）。重現位姿 `--pos $(cat out/t44/campos) --look 5860,3564,351`，取空地中央亮度逐幀變化。
- 根因：空地裡 ≥1.5 m 的灌叢／小樹實際很密（100–250 m 處約佔空地一半），但它們和林下層一樣依投影大小在 ~30–80 m 淡出。遠處只有地表畫的稀疏叢團，位置也和實例不同；拉近時實例成批出現，空地亮度在 30 幀內由 119 掉到 95。
- 修正：
  - `veg_scatter.wgsl`：林帶內空地（canopy < 0.15、open_core > 0.3、zone_tree_cover > 0.5）中 ≥1.5 m 的林下層實例標記 `OPEN_SITE`（tint bit 30）。
  - `vegetation_coverage`：OPEN_SITE 實例不依投影大小淡出，改為持續繪製到林下層串流視窗內必定常駐的距離（`(radius-1)×32 m`，1440p 約 256 m），在 0.65–0.95 倍之間依 rank 錯開淡出。不增加任何散佈，只多畫空地裡少數灌叢。
  - 地表畫的灌叢叢團改在同一距離帶接手（`floor_params.controls.w`），覆蓋率與暗度提高到和實例相當。
  - 第一版沒限林帶：林線以上整片高山灌叢都被當成空地，2900 mid veg:phase1 0.44→4.55 ms（+5.5 ms）；加上林帶條件後回到 0.44。
- 結果：同一條拉近路徑，空地亮度變化 119→95（24）降為 108→96（11），且是漸進的（見 compare.jpg）。
- GPU（1440p，單輪）：ground／aerial 兩高度與 1900 mid 差異在噪音內，veg:phase1 不變；本空地視角 9.48→9.40 ms。
- 未跑 temporal suite（本輪只改林下層遠距離的覆蓋率；配額接近 5% 上限）。
- 證據：`out/t45/compare.jpg`（上 T44-B、下 T45，同一條拉近路徑第 0／60／90／120／150／199 幀）。

## T46 植被模型逐一檢查（2026-11-23）

- 問題：二回羽狀蕨類小羽片與羽軸成直角（俯視梳子、側面亂刺）；money 葉柄套用樹級分枝抖動成鋸齒；林下小樹 spray ±28 cm 散佈在 0.85 m 冠幅上脫離枝條。
- 修法：`close_foliage.frond` 小羽片沿羽片前掃 62°、羽片二次曲線下彎、三角形羽片末端保留最小寬度；money 葉柄二次弧；`gen_tree.py` 散佈 ×min(1, 冠幅/3.6)、林下層 spray yaw 朝外 ±50°。
- 三角面：fern_04 10,660→12,100、beech_fern 10,732→12,136、feather 13,484→15,332。
- 1440p GPU（RTX 3080 Ti）：ground 15.75→15.18 ms、mid 14.85→14.78、aerial 9.83→9.78。
- 未採用：闊葉喬木 spray 朝光，whole LOD 側視覆蓋 −22%。
- T46-B 闊葉喬木樹冠：依 imagegen 參考照片改圓頂分團（`gen_tree.py` MATURE 分支：lobe 0 居中頂部、其餘 dist 0.40–0.82 冠半徑、z 隨序下降 0.5 冠深；lobe 軸 0.39/0.37 冠半徑、0.26 冠深）；冠深=樹高−0.92×枝下高；DBH dominant 0.30/0.42/0.52。1440p GPU：mid 14.85→15.24（voxel1 5.45→5.97）、aerial 9.83→10.06、ground 15.75→15.02。冠幅 ×1.3 時 mid +2.7 ms、×1.15 時 +1.8 ms，不採用；occupancy-mip 空格跳躍使 voxel1 5.4→12.5 ms，不採用。
- T46-C floor_seedling／elderberry_03：branchlet yaw 由 a 改 a−90°（放射向外），半徑 0.06–0.16 m 隨高度縮、俯仰 −14…22°；幼苗基部半徑 0.025→0.011 m。
- T46-D juniper：twig 反照率線性均值 0.202/0.253/0.192→0.050/0.078/0.060；主枝 10 點蛇行路徑、末端高 0.18–0.45 H、葉自 t=0.12 起；樹皮 broad_bark_2。
- T46-E arrow_bamboo 稈：hemlock 樹皮→程序產生的黃綠竹稈貼圖（節環、縱紋）。無貼圖常數色材質在林下層渲染近黑，未追查。
- T46-F fir／hemlock spray 卡改正交雙卡（--crossed）。1440p GPU：ground 2900 15.68→15.11、ground 2400 16.00→15.63、mid 2900 10.50→10.53、mid 2400 13.27→13.31 ms。
- T46-G 蕨類基部：樹皮樁 0.14 m／半徑 0.018 → 0.035 m／0.012，葉叢原點同步降低。
- T46-H lowland_shell_ginger／taro 莖：wet_log→bamboo_culm 綠色；月桃葉 j=1..10（原 3..10），莖三點微彎。
- T46-I elderberry_03：4 莖叢生（高 0.65–1.0×1.9 m、外傾 0.28 m），每莖 6 枝葉；三角面 4,504→6,872。
- T46 temporal suite：walk 1.35/3.14、tree 0.58/1.62、handoff 2.90/4.32（ref 9.32）通過；fern 前 8 幀目標未提交（蕨包圍球 −2.3%，林下像素淡入門檻邊緣），未放寬閘門。
- T46-J spruce_twig：非針葉像素線性 ×0.45；重產 spruce（--crossed）。
- T46-K fir spray scale 1.1→1.35。1440p 2900：ground 15.11→15.33、mid 10.53→10.54；aerial 前 8.54/9.19 → 後 8.63/8.56 ms。
- T46-L 成熟闊葉 bend/curl ×1.7、leader bow 0.42；elderberry 莖 bamboo_culm。1440p：ground 15.15→15.14、mid 15.31→15.32、aerial 10.03→10.09。
- T46-M rhododendron：9 莖基點 0.06–0.22 m、8 點上彎路徑、葉 t≥0.5、每莖 30 葉簇；中央葉簇短枝。LOD0 76,040→96,200 三角面。
- T46 總計（1440p RTX 3080 Ti，T46 前 baked vs 現在，各 2 次平均，freeze-time/no-wind）：

  | 視角 | 總 GPU ms | veg:phase1 | veg:voxel1 |
  |---|---|---|---|
  | ground | 15.37 → 14.70 | 6.83 → 6.24 | 1.38 → 1.30 |
  | mid | 14.86 → 15.35 | 1.60 → 1.57 | 5.43 → 6.04 |
  | aerial | 9.87 → 10.00 | 0 → 0 | 2.22 → 2.45 |

  mid +0.49 ms 來自闊葉樹冠加深（voxel 盒內射線較長）。
- T46-N bird_nest_fern whole LOD 不再簡化（目標全 1200 ≥ LOD0）；ground 14.70→14.81、mid 15.35→15.30（雜訊內）。
- T46 終版計時（含 T46-K…P）：ground 14.80、mid 15.39–16.14（中位約 15.7）、aerial 10.09–10.54 ms；temporal suite 終版同上（fern 閘門仍失敗）。
- T46-Q 成熟冠深 height−clear、外團下移 0.42 冠深：mid 15.38/15.33/15.35（voxel1 5.97/5.89/5.96）、ground 15.00/15.05、aerial 10.06/10.02 ms。lobe 0.44 冠半徑試驗 voxel1 6.28–6.37，未採用。

## T47 森林整體視覺（2026-11-23）

- T47-A 成熟闊葉樹冠：花椰菜頭（小花團在冠殼橢球 0.60 冠半徑／0.45 冠深上，極角 35–85°；團軸 0.48/0.46/0.32）。1440p GPU：ground 15.00→14.95、mid 15.35→14.91（voxel1 5.94→5.31）、aerial 10.05→9.88 ms。
- T47-B 林下可見度 extent：min(h,w) → sqrt(h·min(w,2h))（WGSL＋Rust 串流半徑同步）。fern 路徑通過。1440p：ground 14.95→16.10/16.03、mid 14.91→15.00/15.02、aerial 9.88→10.03/10.06 ms；林下串流半徑 10→13。
- T47-C 樹冠色：CANOPY_ALBEDO (0.069,0.125,0.0275)；CONIFER_RGB (0.79,0.72,1.17) × 物種 leaf_hue；針葉貼圖色度校正。2900 approach 逐幀最大均色差 2.37/255。1440p：ground 15.95、mid 15.08、aerial 10.15 ms。
- T47-D 地面視角亮度分布（線性亮度，1536 寬；參考 broadleaf_trail.png）：

  | 版本 | 樹冠底中位 | 林下葉中位 | 比值 | 全畫面 p10/p50/p90 | 近黑比例 |
  |---|---|---|---|---|---|
  | 參考照 | 0.045 | 0.034 | 1.30 | 0.011/0.039/0.224 | 0.019 |
  | T47-C | 0.261 | 0.041 | 6.31 | 0.023/0.111/0.548 | 0.003 |
  | 冠中心＋天空可見度＋自遮蔽，cap 0.85 | 0.113 | 0.048 | 2.35 | 0.026/0.090/0.501 | 0.002 |
  | 同上，cap 1.2（採用） | 0.078 | 0.032 | 2.47 | 0.017/0.060/0.411 | 0.009 |
  | 同上，cap 1.6 | 0.051 | 0.020 | 2.57 | 0.011/0.038/0.316 | 0.029 |

  1440p：ground 16.05、mid 14.93、aerial 10.05 ms；EV ground 9.29→9.53、mid 12.81→12.70、aerial 13.39→13.37。
- T47-E 蕨 whole LOD [12000,4000,1500,700]：ground 16.05→15.06/14.98 ms，veg:phase1 7.37→6.40，主 pass 三角形 6.32M→5.44M。
- T47-F mid_layer 林內 1.0／步道邊 0.18；成熟枝下高 0.38/0.42/0.38。地面樹冠／林下 2.48→2.08；1440p ground 14.92、mid 14.95、aerial 10.02 ms。
- T47 終版：temporal suite 全過（fern 0.54/1.25、handoff 3.12/5.61）；1440p ground 15.10/15.03、mid 14.92/14.86、aerial 10.01/9.96 ms。

## M4 / M7 / M8 與台灣山林遠中景重整（`dev-agy`，2026-12-12）

完成 `AGENTS.md` 四大架構支柱中剩餘的 **M4 執行期 Cluster LOD**、**M7 Visibility Buffer / Deferred Vegetation Shading**、**M8 遠距 Voxel 樹冠 GI**，並一併修復 compute >65535 dispatch 上限、實作三層 3D tile-block 剔除與 M5 voxel 三環凸殼＋跨頻帶深度遮擋加速，以及針對 `docs/look-target.md` 台灣亞熱帶山林參考照校準中遠景視覺。

- **架構決策紀錄**：
  - `docs/adr/0013-runtime-clod.md`（M4 連續不透明網格執行期 meshopt 群組誤差無裂縫叢集選擇＋法線錐／Hi-Z 叢集剔除，共 86,297 clusters／27,628 KiB）。
  - `docs/adr/0014-visibility-buffer.md`（M7 `Rg32Uint` 64-bit Visibility Buffer + `PRIMITIVE_INDEX` + 齊次 2D 裁剪空間透視正確重心座標與解析螢幕導數延遲著色）。
  - `docs/adr/0015-far-field-voxel-gi.md`（M8 複用 M5 56 個 `.fvox` 3D 體積與 GPU 實例緩衝區，於 512×512×48 m `128×128×32` 地形相對 3D 網格注入並傳播陽光／天空／葉片多次散射黃綠環境光，與近場 SSIL／contact shadow 混合）。
- **視覺校準（`docs/look-target.md`）**：
  - 消除 1.5–4 km 地形樹冠殼雙重平方調變造成的 Worley 豹紋圓點，改為無分支重疊花椰菜冠肩與林分起伏。
  - 校準台灣芒草稜線（`G >= R` 翠綠至淡金花穗光澤＋散生深綠灌叢團塊），消除鳥瞰稜線的褐土裸路感。
  - 收窄步道喬木排除帶（2.8–5.2 m）並在 >48 m 與上游細溪谷加入闊葉冠層懸挑覆蓋，抑制林帶內小乾溝的灰岩條紋；積雲邊緣銳化並加入精確 mip-3 空域跳躍。
- **量測（RTX 3080 Ti、Vulkan、2560×1440、300 幀／30 暖機，`tools/bench.py compare dev-agy-base dev-agy-final` 81 項指標 0 退步）**：

| 視角 / 關鍵 pass（GPU ms） | `dev-agy-base` (`9d89f8b`) | `dev-agy-final` (`3c8e985`) | 變化 |
|---|---:|---:|---:|
| **ground 總幀時間** | **18.5238 ms（53.98 FPS）** | **11.8468 ms（84.41 FPS）** | **−36.05%** |
| ground `veg:phase1`（M7 VisBuffer + M4 CLOD） | 8.6234 | 4.0697 | −52.81% |
| ground `veg:voxel1` | 1.5091 | 0.7700 | −48.98% |
| ground `veg:cull` + `veg:cull2` | 1.1314 | 0.5407 | −52.21% |
| ground `veg:hiz` | 0.1145 | 0.0798 | −30.31% |
| ground `gi:trace` + `gi:resolve`（含 M8 Canopy GI） | 0.5692 | 0.5265 | −7.50% |
| **mid 總幀時間** | **15.9910 ms（62.54 FPS）** | **10.8115 ms（92.49 FPS）** | **−32.39%** |
| mid `veg:voxel1` | 5.3707 | 2.6678 | −50.33% |
| mid `veg:phase1` | 1.6866 | 0.8272 | −50.95% |
| mid `veg:cull` + `veg:cull2` | 1.2355 | 0.5594 | −54.72% |
| mid `sky+atmosphere` | 1.6180 | 1.4633 | −9.56% |
| **aerial 總幀時間** | **10.6924 ms（93.52 FPS）** | **8.0763 ms（123.82 FPS）** | **−24.47%** |
| aerial `veg:voxel1` | 2.1930 | 0.9154 | −58.26% |
| aerial `veg:cull` + `veg:cull2` | 1.1581 | 0.1839 | −84.12% |
| aerial `air` | 0.0255 | 0.0136 | −46.67% |

- **截圖與基準輸出**：`out/bench/dev-agy-base/{ground,mid,aerial}.png`、`out/bench/dev-agy-final/{ground,mid,aerial}.png`、`out/step6-travel10.png`；逐 pass JSON 位於 `out/bench/dev-agy-base.json` 與 `out/bench/dev-agy-final.json`。
- **驗證**：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、全 workspace **176 項測試**（含 CLOD 群組切割／GPU 渲染、VisBuffer A/B 像素等價、56-volume Canopy Voxel GI 動態更新測試）全數通過。
