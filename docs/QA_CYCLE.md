# QA cycle record

Run from `D:\CUBES`. GPU-dependent steps are marked BLOCKED until GPU access is
explicitly authorised; nothing below claims them.

## Automated gates

```
cargo fmt --check                            exit 0
cargo clippy --workspace --all-targets -D warnings   exit 0
cargo test --workspace                     30 test binaries, all green
```

## Workflow tests (CPU)

| Test | Result |
|---|---|
| Every project opens: `vela inspect-project` for all 9 projects | 9/9 exit 0, 0 warnings, all imports current |
| Every project renders: release, 64x36, 1 spp | 8/8 exit 0, 0 warnings, real PNGs written - 0.1-0.2 s for the six small ones, 26.3 s (Emerald Horizons) and 15.8 s (Tropical Jungle) for the two large |
| Package a project: `vela export` (release) | Works: project files + `vela-runtime.exe` + `export-report.json` |
| Pine Forest scene loads (155 entities) | Pass |
| Pine Forest capture in release | 14.6 s (debug: ~160 s) |

One workflow lesson: `vela export` refused with a clear message when
`vela-runtime.exe` was missing from the release build - the tool tells the
user to build the runtime instead of shipping a broken bundle.

## Defects found and fixed (with their regression tests)

| Defect | Fix |
|---|---|
| Side/bottom dock width ratcheted back after any click | Record only a separator-gated real resize (`is_panel_resize`, tested) |
| Pine Forest re-imported its whole glTF per entity (>920 s) | Per-file parse cache (64x36 render: >920 s -> 162 s) |
| BVH rebuilt on every accumulation pass | Prebuilt-BVH reuse (village report 2.8 -> 2.2 s, equivalence test) |
| Spline entities vanished from offline renders / the path tracer | `Spline::ribbon` moved to vela-scene + snapshot flattening (tested) |
| Offline renderer drew foliage cards as opaque rectangles | Alpha cutout in the CPU tracer (tested) |
| HDRI painted the background but lit nothing | Hemisphere sampling uses the HDRI (tested) |
| Leaves seen from below shaded black | Two-sided shading via glTF `doubleSided` (tested) |
| Canopy interiors black | Leaf sky transmission (tested) |
| `create-world` left the camera buried | Camera framed above the terrain (tested) |

## BLOCKED (needs GPU permission)

- Launching the editor and exploring the Pine Forest interactively
  (camera navigation, picking, every editor feature, panel persistence).
- Realtime visual verification of the forest against the reference.
- High/Medium/Low benchmarks on the RTX 3060 Ti.
- Confirming the path-traced display in the live runtime.

## Honest limits

The offline CPU captures reach mean colour within ~6 of the official
reference; the remaining contrast difference and all interactive quality
questions need the GPU viewport. No benchmark numbers are claimed.
