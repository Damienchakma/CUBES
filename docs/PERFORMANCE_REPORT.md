# Performance report

Only measured numbers belong here. Date, scene, resolution and settings
travel with every figure; estimates are labelled as such.

## 2026-12-15 — Nature Forest authorised validation (RTX 3060 Ti, Vulkan)

1280×720, custom preset, MSAA 4×, bloom on, shadows 1024px, 120 warm-up +
120 measured frames, visible window:

| Metric | Value |
|---|---|
| Average frame | 9.20 ms (108.7 FPS) |
| 1% low | 10.16 ms |
| Worst frame | 10.82 ms |
| CPU/frame | 8.39 ms (cull 3.72, scene submit 4.32, post 0.01) |
| GPU scene pass | 4.06 ms |
| GPU shadow pass | 0.12 ms (12 shadow draw calls) |
| Instances drawn | 6,550 (pre-fix baseline: 787 with the 96-card/12 m grass caps) |
| Triangles | 677,984 |
| Texture VRAM | 25.7 MiB (+ ~1 GiB driver/desktop baseline) |

The frame-time increase against the pre-fix 5.56 ms baseline is the cost
of the grass fix (8.3× instances) plus MSAA 4×. AO Test was unchanged
(byte-identical capture, 0.90 ms average) — the vegetation/fog/water
changes do not regress non-vegetation scenes.

## After 2026-12-15 (not yet re-measured on GPU)

- Runtime cull walk: hash-map cell lookups replaced by a dense grid array
  (commit `85e4596`). The 3.72 ms cull above predates it; re-measurement
  pending a free GPU.
- Editor draws at the project sample count since `c2519d1`; no editor
  frame-time number exists yet.
- Emerald Horizons: scene loads (100 entities); GPU frame time unmeasured.
  Its CPU proof render (320×180, debug build) completes in seconds and is
  deterministic, but debug-build timing is not a performance claim.

## Standing costs to watch

- Forest-class scenes: cull cost scales with candidates inside the 420 m
  walk, mitigated by the 32 m grid + vision cone + vegetation thinning.
- Sculpt variants upload one terrain mesh per distinct delta hash
  (bounded by the 4,096 unique-mesh budget).
- Audio mixer renders silence at the device rate even with no voices
  (inaudible, negligible CPU; voices are the real cost).
