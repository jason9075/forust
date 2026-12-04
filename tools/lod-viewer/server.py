#!/usr/bin/env python3
"""植被 LOD 檢視器：本機 web server。

列出 manifest 裡已烘焙的資產，依需求呼叫 `lod_export`（與渲染器同一條
`VegLibraryData` 展開路徑）產生單一資產的執行期 LOD 資料，交給瀏覽器端的
WebGL2 viewer。BCn 貼圖直接從 `.fasset` 依位移串流，不解碼。
"""

from __future__ import annotations

import argparse
import json
import mmap
import re
import subprocess
import sys
import threading
import tomllib
import webbrowser
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, unquote, urlparse

ROOT = Path(__file__).resolve().parent.parent.parent
VIEWER_DIR = Path(__file__).resolve().parent
EXPORTER = ROOT / "target/release/examples/lod_export"
CACHE_DIR = ROOT / "out/lod-viewer"
ID_PATTERN = re.compile(r"^[A-Za-z0-9_.-]+$")
LAYERS = {"tree": "喬木", "understory": "林下", "groundcover": "地被"}


class Catalog:
    """manifest 名稱 → 資產 id → manifest 條目（只含找得到 .fasset 的）。"""

    def __init__(self, manifests: list[Path], baked: Path):
        self.baked = baked
        self.manifests = {m.stem: m for m in manifests}
        self.export_lock = threading.Lock()

    def entries(self) -> list[dict]:
        items = []
        for name, path in self.manifests.items():
            with path.open("rb") as file:
                assets = tomllib.load(file).get("assets", [])
            for a in assets:
                asset_id = str(a.get("id", ""))
                fasset = self.baked / f"{asset_id}.fasset"
                if not ID_PATTERN.match(asset_id) or not fasset.is_file():
                    continue
                items.append({
                    "manifest": name,
                    "id": asset_id,
                    "name": a.get("name", asset_id),
                    "kind": a.get("kind", ""),
                    "layer": a.get("layer", ""),
                    "layer_label": LAYERS.get(a.get("layer", ""), a.get("layer", "")),
                    "bytes": fasset.stat().st_size,
                    "voxel": fasset.with_suffix(".fvox").is_file(),
                })
        return items

    def fasset(self, manifest: str, asset_id: str) -> Path:
        if manifest not in self.manifests or not ID_PATTERN.match(asset_id):
            raise FileNotFoundError(asset_id)
        path = self.baked / f"{asset_id}.fasset"
        if not path.is_file():
            raise FileNotFoundError(asset_id)
        return path

    def bundle(self, manifest: str, asset_id: str) -> Path:
        fasset = self.fasset(manifest, asset_id)
        out = CACHE_DIR / manifest / f"{asset_id}.lodv"
        sources = [fasset, self.manifests[manifest], EXPORTER]
        voxel = fasset.with_suffix(".fvox")
        if voxel.is_file():
            sources.append(voxel)
        # 一次只跑一個匯出：它會把整個資產展開到記憶體。
        with self.export_lock:
            if out.is_file() and out.stat().st_mtime >= max(s.stat().st_mtime for s in sources):
                return out
            command = [
                str(ROOT / "tools/capped"), "12", "--", str(EXPORTER),
                "--manifest", str(self.manifests[manifest]), "--baked", str(self.baked),
                "--id", asset_id, "--out", str(out),
            ]
            result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
            if result.returncode != 0:
                raise RuntimeError(result.stderr.strip() or f"lod_export 結束碼 {result.returncode}")
        return out


APP = ROOT / "target/release/forest-app"
MAP_DIR = ROOT / "out/species-map"


class SpeciesMaps:
    """`forest-app --headless --species-census` 的全地形物種普查（分佈地圖頁）。"""

    def __init__(self, manifests: dict[str, Path]):
        self.manifests = manifests
        self.lock = threading.Lock()

    def prefix(self, manifest: str, base: int) -> Path:
        if manifest not in self.manifests or not 0 <= base <= 3000:
            raise FileNotFoundError(manifest)
        return MAP_DIR / f"{manifest}-{base}"

    def ensure(self, manifest: str, base: int, force: bool = False) -> Path:
        prefix = self.prefix(manifest, base)
        meta = prefix.with_suffix(".json")
        sources = [self.manifests[manifest], APP]
        with self.lock:
            fresh = meta.is_file() and meta.stat().st_mtime >= max(s.stat().st_mtime for s in sources)
            if force or not fresh:
                if not APP.is_file():
                    raise RuntimeError(f"找不到 {APP.relative_to(ROOT)}；先 cargo build --release -p forest-app")
                command = [
                    "flock", "/tmp/rust-forest-build.lock", str(ROOT / "tools/capped"), "12", "--",
                    str(APP), "--headless", "--manifest", str(self.manifests[manifest]),
                    "--base-elevation", str(base), "--species-census", str(prefix),
                ]
                result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
                if result.returncode != 0 or not meta.is_file():
                    raise RuntimeError(result.stderr.strip()[-2000:] or f"forest-app 結束碼 {result.returncode}")
        return prefix


class Handler(SimpleHTTPRequestHandler):
    catalog: Catalog
    maps: SpeciesMaps

    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=str(VIEWER_DIR), **kwargs)

    def log_message(self, format, *args):  # noqa: A002 - 介面由標準函式庫決定
        if not args or "/api/" in str(args[0]) or not str(args[0]).startswith("GET"):
            super().log_message(format, *args)

    def end_headers(self):
        self.send_header("Cache-Control", "no-cache, must-revalidate")
        super().end_headers()

    def do_GET(self):
        url = urlparse(self.path)
        parts = [unquote(p) for p in url.path.split("/") if p]
        try:
            if parts[:2] == ["api", "assets"]:
                return self.send_bytes(json.dumps(self.catalog.entries(), ensure_ascii=False).encode(),
                                       "application/json; charset=utf-8")
            if parts[:2] == ["api", "bundle"] and len(parts) == 4:
                return self.send_file(self.catalog.bundle(parts[2], parts[3]))
            if parts[:2] == ["api", "texture"] and len(parts) == 4:
                query = parse_qs(url.query)
                return self.send_file(self.catalog.fasset(parts[2], parts[3]),
                                      int(query["offset"][0]), int(query["bytes"][0]))
            if parts[:2] == ["api", "map"] and len(parts) == 4:
                # /api/map/<manifest>/<base>?force=1 → json；.../counts、.../env 為原始陣列
                query = parse_qs(url.query)
                prefix = self.maps.ensure(parts[2], int(parts[3]), query.get("force") == ["1"])
                return self.send_file(prefix.with_suffix(".json"))
            if parts[:2] == ["api", "map"] and len(parts) == 5 and parts[4] in ("counts", "env"):
                prefix = self.maps.prefix(parts[2], int(parts[3]))
                return self.send_file(prefix.with_suffix(".counts.u16" if parts[4] == "counts" else ".env.f32"))
            if parts[:2] == ["api", "manifests"]:
                return self.send_bytes(json.dumps(sorted(self.catalog.manifests)).encode(), "application/json")
            if parts[:1] == ["api"]:
                return self.send_error(404, "unknown api")
        except FileNotFoundError:
            return self.send_error(404, "asset not found")
        except (KeyError, ValueError):
            return self.send_error(400, "bad request")
        except RuntimeError as error:
            print(f"匯出失敗：{error}", file=sys.stderr)
            return self.send_bytes(str(error).encode(), "text/plain; charset=utf-8", 500)
        return super().do_GET()

    def send_bytes(self, body: bytes, content_type: str, status: int = 200):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def send_file(self, path: Path, offset: int = 0, length: int | None = None):
        size = path.stat().st_size
        length = size - offset if length is None else length
        if offset < 0 or length < 0 or offset + length > size or length > 1 << 30:
            raise ValueError("range")
        self.send_response(200)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Length", str(length))
        self.end_headers()
        if length == 0:
            return
        # mmap：大檔不整批讀進記憶體。
        with path.open("rb") as file, mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as data:
            step = 1 << 20
            for start in range(offset, offset + length, step):
                self.wfile.write(data[start:min(start + step, offset + length)])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", type=Path, action="append",
                        help="可重複；預設 assets/forest.toml 與 assets/forest-next.toml")
    parser.add_argument("--baked", type=Path, default=ROOT / "baked")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=8765)
    parser.add_argument("--open", action="store_true", help="啟動後開啟瀏覽器")
    args = parser.parse_args()
    manifests = args.manifest or [p for p in (ROOT / "assets/forest.toml", ROOT / "assets/forest-next.toml")
                                  if p.is_file()]
    if not EXPORTER.is_file():
        sys.exit(f"找不到 {EXPORTER.relative_to(ROOT)}；請用 `just lod-viewer` 啟動，或先執行\n"
                 "  tools/capped -- cargo build --release -p forest-render --example lod_export")
    Handler.catalog = Catalog([m.resolve() for m in manifests], args.baked.resolve())
    Handler.maps = SpeciesMaps(Handler.catalog.manifests)
    count = len(Handler.catalog.entries())
    server = ThreadingHTTPServer((args.host, args.port), Handler)
    url = f"http://{args.host}:{args.port}/"
    print(f"LOD 檢視器：{url}（{count} 個資產；Ctrl+C 結束）", flush=True)
    if args.open:
        webbrowser.open(url)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print()


if __name__ == "__main__":
    main()
