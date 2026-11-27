# Benchmarks

## Method

`vela-bench` creates deterministic instance matrices (LCG seed `0x9e3779b97f4a7c15`) across four
primitive kinds and renders them to an offscreen 1280×720 RGBA8 target with depth. The current
renderer path includes the procedural environment pass and a directional shadow pass.

Each measured frame records CPU command encoding plus a `wgpu` device wait for GPU completion. The
result is offscreen throughput under backpressure. It is **not** vsynced presentation FPS and not a
pure GPU timestamp query.

```bash
cargo run --release -p vela-bench -- \
  --width 1280 --height 720 --instances 512 \
  --frames 300 --warmup 30 --backend vulkan \
  --output docs/benchmarks/local-vulkan.json
```

The benchmark backend is explicit and strict. `--backend auto` can select Vulkan, Direct3D 12,
Metal, or OpenGL, but refuses a CPU adapter; `--backend software` is the separate opt-in fallback
and its result must be labelled software.

## Current Windows Vulkan result

Run on 2026-11-28 from
[windows-vulkan.json](benchmarks/windows-vulkan.json):

| Metric | Value |
|---|---:|
| CPU | AMD Ryzen 5 5600, 6C/12T |
| GPU | NVIDIA GeForce RTX 3060 Ti, 8 GiB |
| API | Vulkan on NVIDIA driver 621.01 |
| Resolution | 1280 × 720 |
| Instances | 512 |
| Measured frames | 300 after 30 warmup frames |
| Average frame time | 0.3810 ms |
| Throughput | 2624.83 FPS |
| p95 frame time | 0.7891 ms |
| Main draw calls | 5 |
| Shadow draw calls | 4 |
| Triangles | 50,944 |

This is a high-throughput discrete-GPU result, not a frame-rate target for a real window. The
benchmark uses back-to-back offscreen submission and does not include swap-chain presentation. A
live Godot 4.7.2 Compatibility run on the same machine selected OpenGL 3.3, which shows the
reference engine can choose a legacy-style API there; it is not evidence that current CUBES/wgpu
works on the requested i3 M370 / i3-370M-era target.

The benchmark validates that the current environment, mesh, and shadow paths execute and complete on
the selected adapter. It does not measure shadow quality, image quality, CPU gameplay cost, or
sustained thermal behaviour.

## Historical Raspberry Pi 5 result

The original Pi-first baseline is retained in [pi5-vulkan.json](benchmarks/pi5-vulkan.json):

| Metric | Value |
|---|---:|
| Adapter | V3D 7.1.7.0, Vulkan, V3DV Mesa |
| Resolution | 1280 × 720 |
| Instances | 512 |
| Measured frames | 300 after 30 warmup frames |
| Average frame time | 39.51 ms |
| Throughput | 25.31 FPS |
| p95 frame time | 78.05 ms |
| Main draw calls | 5 |
| Triangles | 50,944 |
| Thermal state at run | 82.1 °C, throttling detected |

That run predates the current environment and shadow passes. It must not be presented as a current
Pi result, a current shadow benchmark, or a stable 25 FPS frame budget. The high p95 and thermal
warning were part of the original observation.

## Runtime smoke observations

A real windowed runtime smoke run on the current Windows machine selected the RTX 3060 Ti through
Vulkan and logged 3 main draw calls, 2 shadow draw calls, 14 triangles, and 2 instances for the
starter scene. Short smoke processes report variable frame rates; those values are not used as a
benchmark or performance claim.

## Reproducing responsibly

- Record the exact adapter, driver/API, resolution, instance count, warmup, and measured frame count.
- Keep the raw JSON beside the interpretation.
- Do not replace a missing or unrun configuration with an estimate.
- Do not compare a vsynced window FPS directly with the offscreen throughput metric.
- Re-run a current Pi/Linux result before making current ARM64 or Raspberry Pi performance claims.
- The 60 FPS objective requires a separate representative scene run on the actual target hardware.
  Record average FPS, 1% low FPS, p95 frame time, CPU/RAM/GPU usage where available, frame spikes,
  startup time, output resolution, exact GPU/driver/OS, and the graphics backend selected. Until that
  run exists, Tier A numbers remain unmeasured; do not infer them from this RTX 3060 Ti result.
