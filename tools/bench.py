#!/usr/bin/env python3
"""Fixed-preset GPU benchmarks; Python standard library only."""

import argparse
from datetime import datetime, timezone
import json
import math
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
PRESETS = ("ground", "mid", "aerial")
CONFIG = {"width": 2560, "height": 1440, "frames": 300, "presets": list(PRESETS)}
SCHEMA = 1
MEMORY_LIMIT_GB = 12


class BenchError(Exception):
    """Invalid measurements, incompatible runs, or failed commands."""


def command(args, timeout=600, capped=False):
    args = list(map(str, args))
    if capped:
        args = [str(ROOT / "tools" / "capped"), str(MEMORY_LIMIT_GB), "--", *args]
    result = subprocess.run(args, cwd=ROOT, capture_output=True, text=True, timeout=timeout)
    if result.returncode:
        raise BenchError(f"Command failed ({result.returncode}): {' '.join(map(str, args))}\n"
                         f"{result.stdout}\n{result.stderr}")
    return result


def read_json(path):
    with Path(path).open(encoding="utf-8") as handle:
        return json.load(handle)


def atomic_json(path, data):
    """Publish only complete files; keep the previous baseline on write failure."""
    path = Path(path)
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=path.parent,
                                         prefix=f".{path.name}.", delete=False) as handle:
            temporary = Path(handle.name)
            json.dump(data, handle, ensure_ascii=False, indent=2, allow_nan=False)
            handle.write("\n")
        temporary.replace(path)
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)


def number(value, name, positive=False):
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise BenchError(f"{name}: expected numeric milliseconds, got {value!r}")
    if not math.isfinite(value) or value < 0 or (positive and value == 0):
        raise BenchError(f"{name}: invalid measurement {value!r}")
    return float(value)


def validate(data):
    if not isinstance(data, dict):
        raise BenchError("Benchmark JSON must be an object")
    if data.get("schema_version") != SCHEMA:
        raise BenchError("Unsupported benchmark schema_version")
    if data.get("config") != CONFIG:
        raise BenchError("Expected all three presets, 300 frames, 2560x1440")
    if not isinstance(data.get("gpu"), str) or not data["gpu"].strip():
        raise BenchError("Missing actual rendering GPU model")
    if not isinstance(data.get("git_commit"), str) or not data["git_commit"]:
        raise BenchError("Missing git commit")
    results = data.get("results", {})
    if not isinstance(results, dict) or set(results) != set(PRESETS):
        raise BenchError("Missing or unexpected camera presets")
    for preset in PRESETS:
        item = results[preset]
        if not isinstance(item, dict):
            raise BenchError(f"{preset}: expected a result object")
        number(item["frame_ms"], f"{preset}.frame_ms", positive=True)
        number(item["fps"], f"{preset}.fps", positive=True)
        passes = item["passes_ms"]
        if not isinstance(passes, dict) or not passes:
            raise BenchError(f"{preset}: missing GPU timestamp passes")
        for name, value in passes.items():
            if not isinstance(name, str) or not name:
                raise BenchError("Invalid GPU pass name")
            number(value, f"{preset}.{name}")
    return data


def normalize(raw, preset):
    """Adapter for forest-app headless timing JSON; never infer GPU from host tools."""
    if not isinstance(raw, dict):
        raise BenchError("Headless timing JSON must be an object")
    if raw.get("camera") != preset:
        raise BenchError(f"Headless camera mismatch: expected {preset}")
    # Current T1 CLI reports measured frames, excluding its built-in warm-up.
    warmup = min(CONFIG["frames"] // 5, 30)
    measured = CONFIG["frames"] - warmup
    if raw.get("frames") != measured or raw.get("gpu_frames_averaged") != measured:
        raise BenchError(f"{preset}: expected {measured} timestamped frames after {warmup} warm-up")
    if raw.get("size") != [CONFIG["width"], CONFIG["height"]]:
        raise BenchError(f"{preset}: headless resolution mismatch")
    gpu = raw["adapter"]
    frame_ms = number(raw["gpu_frame_ms"], f"{preset}.gpu_frame_ms", positive=True)
    cpu_ms = number(raw["cpu_frame_ms_blocking"], f"{preset}.cpu_frame_ms_blocking", positive=True)
    return gpu, {"passes_ms": raw["passes_ms"], "frame_ms": frame_ms,
                 "fps": 1000.0 / frame_ms, "cpu_frame_ms_blocking": cpu_ms,
                 "warmup_frames": warmup, "measured_frames": measured}


def build():
    print("Building forest-app (release)…", flush=True)
    result = command(["cargo", "build", "--release", "-p", "forest-app",
                      "--message-format=json-render-diagnostics"], timeout=1200, capped=True)
    if result.stderr:
        print(result.stderr, file=sys.stderr, end="")
    executable = None
    for line in result.stdout.splitlines():
        message = json.loads(line)
        if (message.get("reason") == "compiler-artifact"
                and message.get("target", {}).get("name") == "forest-app"
                and "bin" in message.get("target", {}).get("kind", [])
                and message.get("executable")):
            executable = Path(message["executable"])
    if executable is None:
        raise BenchError("Cargo did not report the forest-app executable")
    return executable


def run(label):
    if label is None:
        label = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S.%fZ")
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,119}", label):
        raise BenchError("Label must be 1–120 letters, digits, dots, underscores or hyphens")
    folder = ROOT / "out" / "bench"
    destination = folder / f"{label}.json"
    artifacts = folder / label
    if destination.exists() or artifacts.exists():
        raise BenchError(f"Label already exists: {label}; choose a new label")
    commit = command(["git", "rev-parse", "HEAD"]).stdout.strip()
    dirty = bool(command(["git", "status", "--porcelain"]).stdout.strip())
    executable = build()
    folder.mkdir(parents=True, exist_ok=True)
    staging = Path(tempfile.mkdtemp(prefix=f".{label}.", dir=folder))
    data = {"schema_version": SCHEMA, "label": label,
            "created_at": datetime.now(timezone.utc).isoformat(),
            "git_commit": commit, "worktree_dirty": dirty,
            "config": CONFIG.copy(), "gpu": None, "results": {}}
    try:
        for preset in PRESETS:
            print(f"Running {preset}: 300 frames @ 2560x1440…", flush=True)
            timing = staging / f"{preset}.json"
            screenshot = staging / f"{preset}.png"
            args = [str(executable), "--headless", "--camera", preset, "--size", "2560x1440",
                    "--frames", "300", "--out", str(screenshot), "--timings", str(timing)]
            result = command(args, capped=True)
            (staging / f"{preset}.log").write_text(result.stdout + result.stderr, encoding="utf-8")
            if not timing.is_file() or not screenshot.is_file():
                raise BenchError(f"{preset}: headless did not write PNG and timing JSON")
            gpu, normalized = normalize(read_json(timing), preset)
            if data["gpu"] is not None and data["gpu"] != gpu:
                raise BenchError("Rendering GPU changed between presets")
            data["gpu"] = gpu
            data["results"][preset] = normalized
        if command(["git", "rev-parse", "HEAD"]).stdout.strip() != commit:
            raise BenchError("Git HEAD changed during benchmark; rerun under a new label")
        validate(data)
        staging.rename(artifacts)
        try:
            atomic_json(destination, data)
        except BaseException:
            shutil.rmtree(artifacts, ignore_errors=True)
            raise
    except BaseException:
        shutil.rmtree(staging, ignore_errors=True)
        raise
    print(f"\nGPU: {data['gpu']} | commit: {commit} | dirty: {dirty}")
    rows = []
    for preset in PRESETS:
        item = data["results"][preset]
        rows.extend((preset, name, f"{ms:.4f}", "") for name, ms in item["passes_ms"].items())
        rows.append((preset, "GPU FRAME", f"{item['frame_ms']:.4f}", f"{item['fps']:.2f}"))
    table(("Preset", "Metric", "ms", "FPS"), rows)
    print(f"Saved {destination.relative_to(ROOT)}")
    return 0


def table(headers, rows):
    rows = [headers, *rows]
    widths = [max(len(str(row[k])) for row in rows) for k in range(len(headers))]
    for i, row in enumerate(rows):
        print("  ".join(str(value).ljust(width) for value, width in zip(row, widths)))
        if i == 0:
            print("  ".join("-" * width for width in widths))


def resolve(reference):
    path = Path(reference)
    if path.is_file():
        return path
    rooted = ROOT / path
    if rooted.is_file():
        return rooted
    path = ROOT / "out" / "bench" / f"{reference}.json"
    if path.is_file():
        return path
    raise BenchError(f"Benchmark not found: {reference} (use label or JSON path)")


def compare(a, b):
    old, new = validate(read_json(resolve(a))), validate(read_json(resolve(b)))
    if old["gpu"] != new["gpu"]:
        raise BenchError(f"Cannot compare different GPUs: {old['gpu']} / {new['gpu']}")
    rows = []
    regressions = 0
    for preset in PRESETS:
        before, after = old["results"][preset], new["results"][preset]
        if set(before["passes_ms"]) != set(after["passes_ms"]):
            raise BenchError(f"{preset}: pass set changed; explicitly establish a new baseline")
        metrics = [(name, before["passes_ms"][name], after["passes_ms"][name], 5.0)
                   for name in sorted(before["passes_ms"])]
        metrics.append(("TOTAL FRAME", before["frame_ms"], after["frame_ms"], 3.0))
        for name, previous, current, limit in metrics:
            change = (current / previous - 1.0) * 100.0 if previous else (math.inf if current else 0.0)
            failed = change > limit and not math.isclose(change, limit, rel_tol=1e-12)
            regressions += failed
            rows.append((preset, name, f"{previous:.4f}", f"{current:.4f}",
                         f"{change:+.2f}%", f"REGRESSION (>{limit:g}%)" if failed else "OK"))
    table(("Preset", "Metric", "A ms", "B ms", "Change", "Result"), rows)
    print(f"{regressions} regression(s).")
    return int(regressions > 0)


def baseline():
    candidates = []
    for path in (ROOT / "out" / "bench").glob("*.json"):
        value = read_json(path)
        if isinstance(value, dict) and "schema_version" in value:
            candidates.append(path)
    if not candidates:
        raise BenchError("No completed benchmark; run tools/bench.py run first")
    latest = max(candidates, key=lambda path: (path.stat().st_mtime_ns, path.name))
    data = validate(read_json(latest))
    destination = ROOT / "docs" / "bench-baseline.json"
    atomic_json(destination, data)
    print(f"Baseline: {latest.relative_to(ROOT)} → {destination.relative_to(ROOT)}")
    print("Review and commit docs/bench-baseline.json with the relevant change.")
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    run_parser = commands.add_parser("run", help="Build release and benchmark all presets")
    run_parser.add_argument("--label")
    compare_parser = commands.add_parser("compare", help="Compare baseline A with candidate B")
    compare_parser.add_argument("a")
    compare_parser.add_argument("b")
    commands.add_parser("baseline", help="Promote the latest completed run to a tracked baseline")
    args = parser.parse_args()
    try:
        if args.action == "run":
            return run(args.label)
        if args.action == "compare":
            return compare(args.a, args.b)
        return baseline()
    except (BenchError, OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f"bench: {error}", file=sys.stderr)
        return 2
    except KeyboardInterrupt:
        print("bench: interrupted; no completed result published", file=sys.stderr)
        return 130


if __name__ == "__main__":
    sys.exit(main())
