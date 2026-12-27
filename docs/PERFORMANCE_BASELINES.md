# Performance baselines (measured, not estimated)

Test host: Windows 11, RTX 3060 Ti (8 GB), 16 GB DDR4. Bounded, short runs with
read-only `nvidia-smi` monitoring; no GPU/driver settings changed.

## Pine Forest (original `.blend`, 1,116,683 instances)
`vela-runtime --benchmark-hidden --benchmark-frames 1 --screenshot` at 1280×720,
`render.instanceDistance = 40 m`, shadows 1024 px / 90 m:

| Metric | Measured |
|---|---|
| Instances submitted | 75,276 |
| Triangles submitted | 523,800,003 |
| GPU scene pass | 212–213 ms |
| GPU shadow pass | 514–516 ms |
| Total frame | 889–892 ms (~1.1 FPS) |
| Draw calls / shadow draw calls | 145 / 448 |
| Unique meshes / textures | 537 / 231 |
| Texture VRAM | ~131 MiB |

Unbounded full-fidelity baseline (2 frames, same resolution):
7.29 B triangles, 300,731 instances, GPU scene 2,391 ms, GPU shadow 6,771 ms,
1,595 ms/frame (0.6 FPS); CPU `prepare()` 410 ms/frame. Full-fidelity
submissions repeatedly triggered `VK_ERROR_DEVICE_LOST` during development,
hence the documented bounded mode; original data is untouched.

## Ragdoll physics (CPU, release, 240 frames at 60 Hz)
`cargo run --release -p vela-physics --example ragdoll_bench`:

| Configuration | 1 substep | 2 substeps | 4 substeps |
|---|---|---|---|
| 1 passive ragdoll | 0.030 ms/frame | 0.053 ms/frame | 0.098 ms/frame |
| 1 active ragdoll | 0.040 ms/frame | 0.072 ms/frame | 0.137 ms/frame |
| 4 active ragdolls | 0.156 ms/frame | 0.290 ms/frame | 0.547 ms/frame |
| 4 passive ragdolls | 0.114 ms/frame | 0.212 ms/frame | 0.400 ms/frame |

Each humanoid has 14 capsule bodies (~69 kg). All runs finite. Re-measured 2026-12-27 after the
per-corner foot contact solve and world-inertia drive scaling (previously 0.026–0.38 ms/frame;
the extra cost is the 3-pass rigid corner contact and 2×2-substep solver work).

## Editor UI (hardware-GPU captures, `IBL Test`)
- 1280×720: 57 FPS (`docs/screenshots/ui_final_1280x720.png`)
- 1600×900: 52 FPS (`docs/screenshots/ui_final_1600x900.png`)

## Not yet measured
720p/1080p Low/Medium/High matrix across all nine projects, shader compilation
time, async asset loading time, and system RAM under repeated scene switches.
