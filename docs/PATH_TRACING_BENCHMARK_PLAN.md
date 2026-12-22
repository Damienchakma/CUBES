# Path tracing benchmark plan

How to measure the path tracer fairly, and against what. Nothing here has
been run on a GPU yet; the CPU numbers live in `ENGINE_PERFORMANCE_AUDIT.md`.

## Principles

- Same scene, same camera, same resolution, same samples, same bounce
  limits, same denoising, same exposure and colour management for every
  comparison.
- Never compare CUBES' CPU offline tracer against another engine's GPU
  renderer and call it a win or a loss.
- Never inflate FPS by silently dropping detail.
- Report the build (debug/release), the hardware and the workload with every
  number.

## Workloads

| Workload | Scene | Resolution | Purpose |
|---|---|---|---|
| B0 | starter scene (14 triangles) | 48x27 | the algorithm itself, no asset noise |
| B1 | Dark Fantasy Village | 320x180 | small real scene with point lights |
| B2 | Tropical Jungle | 320x180 | dense cutout foliage |
| B3 | Pine Forest (imported Poly Haven scene) | 320x180 | heavy 4K-textured hero scene |
| B4 | Emerald Horizons | 320x180 | 5.9 M-triangle scale |

## Metrics

- Wall time and CPU time per pass (accumulated), and per sample per pixel.
- Peak resident memory (the Pine Forest already showed 8.15 GB).
- Convergence: PSNR against a high-sample reference - with the documented
  caveat that a noisy HDR reference punishes convergence (see
  `vela path-trace-report`); use enough reference samples.
- Denoiser gain in dB.
- BVH build time vs traversal time, when instrumented.

## Method

1. `vela path-trace-report <project> --width W --height H --passes N --reference-samples R`
   for CPU convergence on B0-B4 (release build for the real numbers).
2. The runtime's `--benchmark-hidden --benchmark-frames N` for GPU frame
   times once GPU permission returns, with the path-traced display enabled.
3. Record every run in a table here with its command line.

## Baseline to beat (recorded, not aspirational)

- Earlier GPU-side submission time: 11.56 ms (RTX 3060 Ti, a previous
  session's measurement, before this session's changes).
- The 60 FPS target on the RTX 3060 Ti at High settings.

## Status

Plan only - no GPU benchmark can run while GPU access is suspended, and the
CPU numbers are partial (debug builds).
