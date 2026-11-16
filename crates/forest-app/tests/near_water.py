#!/usr/bin/env python3
"""Reproduce T26 at fixed, above-ground near-water poses (no scene edits).

DISPLAY=:1 tools/capped -- python3 crates/forest-app/tests/near_water.py \
  --app target/release/forest-app --out out/t26/repro \
  --scene-cache out/t19b/accepted-scene.bin --manifest out/t19/manifest.toml

Optional --tuning / --no-gi permit one-variable diagnostic captures. Keep the
same options for before/after. PNGs are real 1440p captures; zooms are crops.
"""
import argparse
import json
import mmap
import os
from pathlib import Path
import struct
import subprocess
from PIL import Image

POSES = {
    "river": ((2423.757359, 5575.757359, 57.488781),
              (2431.535534, 5583.535534, 50.488781), (750, 650, 2450, 1400)),
    "lake": ((4254.0, 2500.0, 11.641729),
             (4254.0, 2458.0, 1.641729), (800, 400, 2250, 1050)),
}


def validate_pose(scene, position):
    """Reject buried cameras and pin height above the fixture's wet surface."""
    with open(scene, "rb") as terrain, open(Path(scene).with_suffix(".water"), "rb") as water:
        with mmap.mmap(terrain.fileno(), 0, access=mmap.ACCESS_READ) as t, \
             mmap.mmap(water.fileno(), 0, access=mmap.ACCESS_READ) as w:
            assert t[:8] == b"T9REPLAY" and w[:8] == b"T17WATR1"
            size, cell = struct.unpack_from("<If", t, 8)
            gx, gy = position[0] / cell, position[1] / cell
            x, y = int(gx), int(gy)
            u, v = gx - x, gy - y
            ids = [y*size+x, y*size+x+1, (y+1)*size+x, (y+1)*size+x+1]
            weights = [(1-u)*(1-v), u*(1-v), (1-u)*v, u*v]
            def sample(data, offset):
                return sum(struct.unpack_from("<f", data, offset + 4*i)[0]*k
                           for i, k in zip(ids, weights))
            bed, surface = sample(t, 24), sample(w, 8)
            depth = sample(w, 8 + 4*size*size)
            height = position[2] - surface
            assert depth > 0 and position[2] > bed + 1 and 5 <= height <= 50, \
                f"invalid camera: bed={bed}, surface={surface}, height={height}, depth={depth}"
            return {"bed_m": bed, "surface_m": surface, "height_above_water_m": height}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--scene-cache", required=True)
    parser.add_argument("--manifest", required=True)
    parser.add_argument("--frames", type=int, default=120)
    parser.add_argument("--tuning")
    parser.add_argument("--no-gi", action="store_true")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    metadata = {}
    for camera, (pos, look, crop) in POSES.items():
        info = validate_pose(args.scene_cache, pos)
        info.update(position=pos, look=look, crop=crop)
        metadata[camera] = info
        output = args.out / camera
        command = ["tools/capped", "--", args.app, "--headless", "--camera", camera,
                   "--scene-cache", args.scene_cache, "--manifest", args.manifest,
                   "--size", "2560x1440", "--frames", str(args.frames), "--freeze-time",
                   "--pos", ",".join(map(str, pos)), "--look", ",".join(map(str, look)),
                   "--out", str(output.with_suffix(".png")),
                   "--timings", str(output.with_suffix(".json"))]
        if args.tuning:
            command += ["--tuning", args.tuning]
        if args.no_gi:
            command += ["--no-gi"]
        info["command"] = command
        with output.with_suffix(".log").open("w") as log:
            subprocess.run(command, env=dict(os.environ, DISPLAY=":1"), stdout=log,
                           stderr=subprocess.STDOUT, check=True)
        with Image.open(output.with_suffix(".png")) as image:
            image.crop(crop).convert("RGB").save(args.out / (camera + "-zoom.png"))
        print(camera, info, flush=True)
    (args.out / "poses.json").write_text(json.dumps(metadata, indent=2) + "\n")


if __name__ == "__main__":
    main()
