# Performance benchmarks

Hardware: Windows 11, Ryzen 5 5600, RTX 3060 Ti, 16 GiB RAM.

| Scenario | FPS | Draw calls | Instances | Triangles | Notes |
|---|---:|---:|---:|---:|---|
| Full forest, dense original camera, first-person runtime (before HDR) | ~56 | 7 | ~1,840 | ~47k | spatial grid + grass LOD |
| Full forest, old sparse camera | ~59 | 8 | ~671 | ~58k | previous density |
| Full forest after HDR post pass | ~54 | 7 | ~1,840 | ~47k | 114k authored entities, camera culling |
| Editor play mode before culling fix | froze | — | 114k considered | — | `Responding=False`; fixed with bounds culling |
| Editor play mode after culling fix | responsive | not measured | — | — | GPU lost before final FPS capture |

Missing measurements: 1% low FPS, GPU/CPU utilization, GPU memory, GPU frame time, shader compile
time, asset load time, and ray-tracing overhead. Timestamp queries are not enabled. These are
required before performance claims can be considered complete.
