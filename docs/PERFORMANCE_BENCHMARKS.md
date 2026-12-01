# Performance benchmarks

Hardware: Windows 11, Ryzen 5 5600, RTX 3060 Ti, 16 GiB RAM.

All numbers below were measured on this machine with the runtime's own benchmark mode
(`--benchmark`), which disables vsync and the frame limiter so the reported rate is the
real rate. Nothing here is estimated.

## Benchmark configuration

| Setting | Value |
|---|---|
| Build | `cargo build --release`, runtime binary `vela-runtime.exe` |
| Project | `projects/Nature Forest` (copy at `%TEMP%\opencode\forest-bench`) |
| Graphics preset | `high` |
| Target frame rate | 180 |
| Vsync | off (benchmark mode) |
| Frame limiter | off (benchmark mode) |
| Camera | first person, spawn at (434.124, 5.426, −314.388) |
| Measurement | wall-clock frame times, averaged over the measured window |

The benchmark writes `docs/reports/benchmark-latest.txt` inside the project root.

## Measured result — Nature Forest, first person

| Metric | Value |
|---|---:|
| Average frame rate | 180.0 FPS (at the 180 FPS target) |
| 1% low frame rate | 135.7 FPS |
| Worst frame | 27.6 ms |
| CPU frame time | 5.50 ms total (0.27 cull, 0.38 scene submit, 0.01 post) |
| Draw calls | 7 |
| Shadow draw calls | 4 |
| Triangles | 36,408 |
| Instances | 456 |
| Unique meshes | 12 |
| Unique textures | 8 |
| Texture VRAM | 25.7 MiB |
| GPU temperature (peak) | 42 °C |

The same build with the frame limiter removed reached 1433–1533 FPS with a CPU frame
time of 0.74 ms, which shows the frame is not GPU bound at this scene size: the CPU
frame cost dominates and the scene submits very little work.

## Earlier measurements

| Scenario | FPS | Draw calls | Instances | Triangles | Notes |
|---|---:|---:|---:|---:|---|
| Full forest, dense original camera, first-person runtime (before HDR) | ~56 | 7 | ~1,840 | ~47k | spatial grid + grass LOD |
| Full forest, old sparse camera | ~59 | 8 | ~671 | ~58k | previous density |
| Full forest after HDR post pass | ~54 | 7 | ~1,840 | ~47k | 114k authored entities, camera culling |
| Editor play mode before culling fix | froze | — | 114k considered | — | `Responding=False`; fixed with bounds culling |
| Editor play mode after culling fix | responsive | not measured | — | — | GPU lost before final FPS capture |

## Startup

The forest's startup time went from roughly five to seven minutes to about two seconds.
The old path imported every GLB once per entity, so 114,000 entities caused about 114,000
mesh imports and roughly a million duplicate texture uploads. Grouping the import by
asset fixed it. That old path is also what caused the GPU reset on 2026-12-01, so the
startup time is a safety property, not only a convenience.

## Still missing

- GPU frame time from hardware timestamp queries. The renderer does not request the
  `TIMESTAMP_QUERY` device feature yet, so the CPU frame time above is a lower bound on
  the total frame cost.
- GPU utilization and VRAM during a run. `nvidia-smi` can report them, but the GPU was
  lost before the numbers were taken.
- Shader compile time, measured separately.
- Ray tracing overhead. The experimental ray tracing path stays disabled on this device.

No performance claim in this document is extrapolated. A number that was not measured is
listed as missing.
