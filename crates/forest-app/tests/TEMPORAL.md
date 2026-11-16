Run the deterministic full-scene temporal suite from the repository root:

```sh
DISPLAY=:1 tools/capped -- python3 crates/forest-app/tests/temporal_suite.py run \
  --out out/t13/dynamic --scene-cache out/t12/after-scene.bin
```

The cache argument is optional. Without it, the first route generates terrain
inside the output directory; subsequent routes reuse it. Replay caches retain
scatter masks as well as heights: a new binary does not upgrade old masks.
After a terrain recipe change, generate a cache at a new path. T19-B acceptance
uses `out/t19b/accepted-scene.bin` and `out/t19b/dynamic-final`; the old T19 cache
is retained only as the comparison baseline. Install Python numpy,
OpenCV and Pillow in the existing environment. Build forest-app in release mode
first, through tools/capped. Keep the same manifest and baked asset set across
comparisons. Each route writes every PNG, a JSONL camera/depth/statistics trace,
GPU timestamps, and report.json. The runner exits nonzero if any route fails.
`check DIRECTORY --kind KIND [--reference DIRECTORY]` reruns only analysis.

Routes: 1,200 frames along 200 m of trail; 360 each approaching an actual fern
pinnule and tree blade from 5 m to 5 cm; 120 static sky frames with time running;
1,200 frames from 30 m to 3 km across geometry, voxel and terrain crown-shell distances (M6, ADR 0005).
Approaches use logarithmic spacing along a straight line. Wind is disabled for
surface verification; sky time and cloud wind remain enabled. Forty hold frames
precede capture. The depth probe verifies the centre really reaches a surface;
merely aiming at an alpha corner does not pass. Statistics are synchronized to
the captured frame. Handoff is repeated without TAA to detect excessive history
smearing. All captures use 960x540; performance acceptance uses separate native
2560x1440 default-preset runs, without diagnostic readbacks.

Fixed gates, expressed in RGB8 units after area reduction to 320x180: optical
flow compensated adjacent MAE <=14; a spike is >6 above the rolling median AND
>2 times it; >35% draw-instance drop combined with a spike fails. Isolated drops
are reported separately, because LOD overlap changes draw counts without changing
physical tree counts. Static upper-sky MAE <=0.30 after eight frames; TAA versus
no-TAA MAE <=12. Target species must remain submitted in every approach frame;
last 20 centre depths must be between 0.4 and 2 times the intended distance.
See GATES in temporal_suite.py. Failed probes are retained, never filtered out.

These are reproducible regression screens, not a proof that no small leaf can
pop: optical flow can explain some shape changes, tiny defects can disappear at
analysis resolution, and species submission does not identify an individual.
Inspect full-resolution worst pairs and the retained consecutive frames too.
The automatic depth check strengthens the close-approach case. Re-run at native
resolution or add a route when a user reports a defect not covered here.

Sky also checks the union of cloud pixels in adjacent frames (neutral grey /
white versus blue sky), with the same 0.30 RGB8 gate. At least 500 cloud pixels
at analysis resolution are required so an empty blue view cannot pass. Both
whole-region and cloud-only differences are reported. The 30 m off-trail ground
occlusion regression is separate: run interior_coverage.py through tools/capped;
its 80% gate includes all vegetation, trunks, rocks and logs, and supplements
rather than replaces native-resolution review of species and sight lines.

Tree diagnostic targets use an outer-crown blade facing an outward radial
approach, matching the existing close-up camera convention. A most-upward leaf
normal is not an exterior approach: another blade can sit centimetres above it,
then disappear at the 2 cm near plane. T19's old tree route hit that occluder at
frames 340–342. Isolated controls with bilinear root heights and unshared
vertices both retained the failure and identical target; neither production
change caused leaf motion. The corrected route still approaches a real blade
from 5 m to 5 cm and retains every depth/temporal gate above. No failed frames
are skipped or reclassified by the checker.
