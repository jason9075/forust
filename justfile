set shell := ["sh", "-eu", "-c"]
set positional-arguments

# 列出可用指令
default:
    @just --list

# 編譯整個 workspace（release）
build:
    cargo build --workspace --release

# 啟動視窗；例如 just run --camera ground --size 2560x1440
run *args:
    cargo run --release -p forest-app -- "$@"

# 無視窗截圖與 GPU 計時；可指定相機、尺寸與幀數
headless camera="mid" size="2560x1440" frames="300":
    mkdir -p out
    cargo run --release -p forest-app -- --headless --camera "$1" --size "$2" --frames "$3" --out "out/$1.png" --timings "out/$1.json"

# 格式化 Rust 程式碼
fmt:
    cargo fmt --all

# 檢查 Rust 格式
fmt-check:
    cargo fmt --all --check

# 執行 Clippy，所有警告視為錯誤
clippy:
    cargo clippy --workspace --all-targets -- -D warnings

# 執行 workspace 測試
test:
    cargo test --workspace

# 完整驗證：格式、Clippy、測試
check: fmt-check clippy test

# 依 USD manifest 烘焙資產（需要 Python pxr）
bake manifest="assets/forest.toml" output="baked":
    cargo run --release -p forest-bake -- bake --manifest "$1" --out "$2"

# 檢查已烘焙的 .fasset 檔案
inspect file:
    cargo run --release -p forest-bake -- inspect "$1"

# 輸出地形與散佈遮罩預覽至 out/terrain/
terrain:
    cargo run --release -p forest-terrain --example dump

# 三視角 GPU benchmark；例如 just bench --label before
bench *args:
    python3 tools/bench.py run "$@"

# 比較兩次 benchmark（label 或 JSON 路徑）
bench-compare before after:
    python3 tools/bench.py compare "$1" "$2"

# 將最近完成的 benchmark 寫入 docs/bench-baseline.json
bench-baseline:
    python3 tools/bench.py baseline

# 植被 LOD 檢視器（瀏覽器）：單獨叫出資產，用 WASDQE 移動看不同距離的 LOD；例如 just lod-viewer --port 8765 --open
lod-viewer *args:
    tools/capped 12 -- cargo build --release -p forest-render --example lod_export
    python3 tools/lod-viewer/server.py "$@"
