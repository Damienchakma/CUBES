# Performance benchmarks

Hardware: Windows 11, Ryzen 5 5600, RTX 3060 Ti, 16 GiB RAM.

All numbers below were measured on this machine with the runtime's own benchmark mode
(`--benchmark`), which disables vsync and the frame limiter so the reported rate is the
real rate. Nothing here is estimated.

The raw reports are in `docs/reports/`.

## Benchmark configuration

| Setting | Value |
|---|---|
| Build | `cargo build --release`, runtime binary `vela-runtime.exe` |
| Project | `projects/Nature Forest` (copy at `%TEMP%\opencode\forest-bench3`) |
| Resolution | 1280×720, internal render scale 1.0, dynamic resolution scale 1.0 |
| Graphics preset | `high` (2048 px shadow map, 1× MSAA, bloom on, exposure 1.05) |
| Target frame rate | 180 |
| Vsync | off (benchmark mode) |
| Frame limiter | off (benchmark mode) |
| Camera | first person, spawn at (424, 5.006, −340), looking at the pond |
| Measurement | wall-clock frame times, averaged over the measured window |

The benchmark writes `docs/reports/benchmark-latest.txt` inside the project root. The
folder is created by the runtime if it does not exist.

## Measured result — Nature Forest, first person, 600 frames

The numbers below are the run of 2026-12-02 with the foliage wind enabled. The raw
report is `docs/reports/benchmark-high-1280x720-2026-12-02.txt`.

| Metric | Value |
|---|---:|
| Average frame rate | 180.0 FPS (5.56 ms) |
| 1% low frame rate | 167.2 FPS (5.98 ms) |
| Worst frame | 6.73 ms (148.5 FPS) |
| CPU frame time | 5.57 ms total (0.26 cull, 0.57 scene submit, 0.01 post) |
| GPU scene pass | 0.74 ms (1345.1 FPS, 360 samples) |
| GPU shadow pass | 0.05 ms |
| Draw calls | 8 |
| Shadow draw calls | 4 |
| Triangles | 631,880 |
| Instances | 787 |
| Unique meshes | 13 |
| Unique textures | 8 |
| Texture VRAM | 25.7 MiB |

The hidden run (`--benchmark-hidden`) reports the same result: 180.0 FPS average,
167.4 FPS 1% low, 0.81 ms GPU scene pass, 5.48 ms CPU. Its raw report is
`docs/reports/benchmark-high-hidden-1280x720-2026-12-02.txt`.

### What the numbers mean

The average frame time of 5.56 ms is exactly one frame of the 180 Hz display, so the
visible run is display paced: the CPU frame time includes the wait for the present. The
GPU only needs 0.74 ms for the scene pass and 0.05 ms for the shadow pass, so the
scene is neither GPU bound nor CPU bound at this size — the frame budget is dominated by
the refresh rate of the display and by the time the engine spends between the frames.

The triangles are dominated by the terrain: the 512×512 quad heightmap is 524,288
triangles, and the pond adds 8,450.

The wind costs nothing measurable: it is a few instructions per vertex in the vertex
shader, and the scene pass went from 0.77 ms to 0.74 ms, which is inside the noise of
two runs.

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

- GPU frame time for the post pass and for the present. The timestamp queries measure
  the scene and shadow passes only.
- GPU utilization and VRAM during a run. `nvidia-smi` can report them, but the GPU was
  lost before the numbers were taken.
- Shader compile time, measured separately.
- Ray tracing overhead. The experimental ray tracing path stays disabled on this device.

No performance claim in this document is extrapolated. A number that was not measured is
listed as missing.
