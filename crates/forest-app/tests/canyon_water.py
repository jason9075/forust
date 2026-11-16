#!/usr/bin/env python3
"""T31 fixed canyon repro. Uses near_water's capture/pose checks; no scene edits.

DISPLAY=:1 tools/capped -- python3 crates/forest-app/tests/canyon_water.py \
  --app target/release/forest-app --out out/t31/canyon \
  --scene-cache out/t31/accepted-scene.bin --manifest out/t19/manifest.toml
The original T30-B fixture also reproduces at this exact world-space pose.
"""
import near_water

# Ground preset retains a 60 degree vertical FOV, matching the free camera.
near_water.POSES = {
    "ground": ((3602.0, 3854.0, 66.8), (3587.0, 3854.0, 76.0),
               (0, 200, 2560, 1440)),
}

if __name__ == "__main__":
    near_water.main()
