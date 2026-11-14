# 固定視角 GPU benchmark

需要 Python 3.10+（只用標準函式庫）、Rust release 工具鏈與支援 GPU timestamp 的 Vulkan 裝置。從 repo 執行：

```sh
python3 tools/bench.py run --label before
# 修改後再跑同一套測試
python3 tools/bench.py run --label after
python3 tools/bench.py compare before after
python3 tools/bench.py baseline
python3 tools/bench.py compare docs/bench-baseline.json after
```

`run` 先以 `tools/capped 12 -- cargo build --release -p forest-app` 建置，再以相同 12 GB 上限依序呼叫 T1 headless CLI：ground（地面森林）、mid（中景）、aerial（鳥瞰）各 300 幀、2560×1440。腳本會替這些子程序套上上限，直接執行 `python3 tools/bench.py run` 也不會略過限制。印出每個 GPU pass 平均毫秒、GPU 總幀時間與 GPU FPS，完整結果在 `out/bench/<label>.json`；原始 timing JSON、PNG 與執行紀錄在同名子目錄。不指定 label 時使用 UTC 時間；已有 label 不覆寫。輸出先寫入隱藏暫存目錄，三個 preset 全部成功且量測有效後才發布結果；一般失敗會清除暫存目錄。若遇到整機重啟或 `SIGKILL`，可能留下隱藏暫存目錄，但不會發布成正式結果。結果包含 git commit、工作樹 dirty 狀態及實際渲染 GPU 型號。

目前 T1 CLI 的 300 幀包含 30 幀暖機，JSON 的 `frames` 與 `gpu_frames_averaged` 皆為 **270**，腳本會檢查並保存。結果的 `frame_ms` 對應原始 `gpu_frame_ms`（首 pass 開始至最後 pass 結束），`fps = 1000 / frame_ms` 是 GPU 計時換算值，非視窗呈現 FPS；CPU 端含等待的 `cpu_frame_ms_blocking` 另存，不混入 GPU 退步判斷。GPU 型號讀自原始 `adapter`，解析度讀自 `size`，pass 讀自 `passes_ms`。

`compare A B` 將 A 當基準、B 當候選，也接受 JSON 路徑。逐視角逐 pass：**任何 GPU pass 增加 >5%** 或 **總幀時間增加 >3%** 即標示退步並回傳 **1**；剛好門檻不算退步。成功回傳 0；資料無效、GPU／設定不一致、pass 新增或移除、執行失敗回傳 2。零基準增加至正值算退步。跨 GPU 不比較，避免產生誤導結論。

`baseline` 將最近完成的結果（依結果檔修改時間）原子寫入 `docs/bench-baseline.json`；這個檔應納入 git，由整合者審閱後提交。腳本不執行 git commit，更新 baseline 也不會自動略過退步。比較時維持相同 GPU、驅動、電源模式、解析度與相機設定，關閉其他 GPU 工作；接近門檻時重跑確認。dirty 工作樹的結果只標記當時 HEAD，正式基準建議在乾淨工作樹建立。

端到端驗證：RTX 3080 Ti / Vulkan，`bench-smoke` 三個 preset 各 300 幀均成功；GPU 總幀時間 ground **0.5590 ms**、mid **0.5747 ms**、aerial **0.4671 ms**，結果在 `out/bench/bench-smoke.json`（dirty 工作樹，僅作腳本驗證）。加入記憶體上限後，`memcap-check` 也在 12 GB 限制下完成三個視角，GPU 總幀時間分別為 **1.0828 ms**、**1.2408 ms**、**1.0284 ms**；資料在 `out/bench/memcap-check.json`（commit `032aec8`、dirty 工作樹）。兩次跑測來自不同 commit，只用來驗證腳本與記憶體限制，不作前後效能比較。已驗證同結果比較回傳 0、pass +6%／總幀 +4% 回傳 1、剛好門檻不退步，以及暫存目錄中的 baseline 寫入。以上是目前地形渲染器的量測，不是完整森林場景的效能基準。
