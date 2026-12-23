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

## GPU session findings (authorised GPU access)

- Editor capture mode did not produce its PNG: `vela-editor --capture ...
  --capture-frames 12` spent 1,337 s of CPU without writing it, and the
  interactive editor had sat idle for 4,275 s. Both were stopped at the
  user's request. The capture loop only counts a frame after a successful
  readback, so a very slow debug render of the 2.8 M-triangle scene is the
  likelier explanation than a hard hang - not proven either way. Editor
  workspace captures remain unverified; a release editor is the obvious
  next attempt.

- All nine projects GPU-captured and inspected (hidden-window runtime screenshots):
  Alpine (coherent landscape with cottages and pond), AO Test (white test
  boxes - as designed), Canyon (dunes, stone path, adobe blocks), Coastal
  Island (dock, palms, reflective water), Dark Fantasy Village (correct),
  Emerald Horizons (sunlit forest - the best-looking project),
  IBL Test (spheres and cube - as designed), Pine Forest (imported; the
  material-approximation limit applies), Tropical Jungle (dense interior).
- Defect seen: heavy cutout moiré/hatching on the Tropical Jungle foliage
  (alpha-tested cards at 1x MSAA) and light white speckling on Emerald's
  foliage edges. Alpha-to-coverage or MSAA would reduce it - recorded, not
  yet fixed.

- Shadow-pass experiment (High preset, 240 frames): with terrain-only shadow
  casters the shadow pass fell from **3.98 to 0.02 ms** and the frame from
  ~130 to **180 FPS average** (5.56 ms; shadow draw calls 20 -> 3). It was
  REVERTED: both configurations are far above the 60 FPS target and tree
  shadows are visually significant, so the 4 ms is not worth the quality
  loss. The measurement stands for any future decision.

- Showcase material finding: the translated terrain albedo is a normal mid-tone
  (rocky_trail_diff mean (147, 128, 107)) which the bright sky IBL lifts to
  near-white in realtime, while the pine foliage albedo is almost black
  (pine_cover_01_diffuse mean (23, 19, 15)) - the source materials are complex
  Blender node graphs whose glTF approximation cannot reproduce the showcase's
  lush look. The geometry, hierarchy and transforms import correctly; the
  appearance gap is a documented conversion limit (ASSET_CONVERSION_PIPELINE.md).
- Control experiment: the Dark Fantasy Village renders correctly through the
  same realtime path, so the renderer is sound and the wash-out is specific to
  the translated materials.
- Realtime lighting was lowered to the realtime-appropriate sun 1.5 / IBL 0.5
  (from the CPU-tuned 4.0 / 1.0).

- High/Medium/Low presets benchmarked on the Pine Forest (240 frames,
  1280x720, report in `projects/Pine Forest/docs/reports/benchmark-presets.txt`):
  High worst frame 7.87 ms (127 FPS), Medium 9.29 ms (108), Low 5.81 ms (172) -
  every preset is more than twice the 60 FPS target. At High the shadow pass
  (3.98 ms) costs more than the scene pass (2.20 ms). The Medium row's GPU
  timestamps resolved to 0 ms (printed as 8.4e9 FPS) - a reporting defect now
  fixed by `format_gpu_pass` (a zero or negative time with samples counted
  reads "not measured", with a unit test).

- Culling verdict (instrumented): `instances: 8 submitted, 138 considered,
  130 culled by view, 0 hidden` with the camera override confirmed applied
  (forward (0, 0.03, -1); every sampled culled centre sits at z 125-151,
  behind a camera at z 97, with a negative cone dot). The culling is correct
  - the stand is sparse in front of that vantage, not buggy. The washed-out
  captures are a lighting/exposure matter, not missing geometry (the same
  frame draws 1.9 M triangles).

- The first realtime GPU capture of the Pine Forest (`vela-runtime --benchmark-hidden
  --screenshot`, release) came out blown out white: the exposure 2.0 and twelve
  120-intensity fill lights tuned for the CPU path tracer are far too bright for
  the realtime renderer, which has real lighting. The CPU-tuned art direction
  does not transfer between the two renderers; each needs its own settings.
- Re-capture started with exposure 1.1 and no fill rig (the realtime
  renderer has proper sun/sky/shadows), same camera - result pending.
- First GPU benchmark (1280x720, Custom preset, release runtime):
  average **7.68 ms (130.1 FPS)**, 1% low 7.86 ms (127.2), worst 8.01 ms;
  CPU per frame 7.58 ms (cull 0.02, scene submit 0.25, post 0.01); GPU scene
  pass 3.56 ms, **GPU shadow pass 6.19 ms**; 14 draw calls (20 shadow), 1.89 M
  triangles, 192 unique textures, 311.7 MiB VRAM. The measured bottleneck is
  the shadow pass, not the scene - and the 60 FPS target is already exceeded
  by 2x at 720p.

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
