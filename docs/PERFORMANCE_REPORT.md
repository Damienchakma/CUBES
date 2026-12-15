# Performance report

Only measured numbers belong here. Nature Forest was removed on 2026-12-15
(third-party-derived content, see docs/reports/nature-forest-removal-2026-12-15.txt);
forest figures below are the historical record, Emerald Horizons is current. Date, scene, resolution and settings
travel with every figure; estimates are labelled as such.

## 2026-12-15 — authorised validation of the removed forest project (historical)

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

## After 2026-12-15

- Runtime cull walk: hash-map cell lookups replaced by a dense grid array
  (commit `85e4596`).
- **Grid overdraw bug found and fixed (same day):** entities whose bounds
  span many 32 m cells were inserted into every overlapped cell and drawn
  once per cell. Emerald Horizons' five terrains measured 16.24M triangles
  and 17 FPS from this alone. Wide entities (radius > 64 m) now bypass the
  grid like the editor's wide list, and the walk dedups slots.
- **Emerald Horizons measured (RTX 3060 Ti, 1280×720, MSAA 4×, 30 frames):**
  0.77 ms average (1299 FPS), GPU scene 0.27 ms, shadow 0.07 ms, 78,820
  triangles, 95 instances — after the grid fix; before it, 58.55 ms and
  16,243,620 triangles on identical frames. The editor launched on the
  project at MSAA 4× with no validation errors in its log.
- **Present-mode benchmark bug found and fixed:** benchmark mode set
  `render.vsync = false` after the surface was already configured Fifo, so
  runs silently measured the refresh rate (a 16.67 ms/60 FPS plateau with
  1.9 ms of GPU work). The surface is now reconfigured to AutoNoVsync for
  benchmarks. Re-measured the forest before its removal (60 frames): **6.42 ms average
  (155.9 FPS)**, 1% low 7.01 ms, CPU 5.77 ms (cull 2.57 with stamp dedup —
  a HashSet dedup measured slower at 7.21 ms and was replaced), GPU scene
  1.40 ms, shadow 0.07 ms, 574,058 triangles, 5,167 instances. The earlier
  9.20 ms authorised figure remains on record above; treat the 6.42 ms as
  the current comparable number (same flags, present mode actually off).
- Editor draws at the project sample count since `c2519d1`; no editor
  frame-time number exists yet (the launch above was a liveness check).
- Emerald Horizons CPU proof render (320×180) completes in seconds and is
  deterministic, but debug-build timing is not a performance claim.

## Standing costs to watch

- Forest-class scenes: cull cost scales with candidates inside the 420 m
  walk, mitigated by the 32 m grid + vision cone + vegetation thinning.
- Sculpt variants upload one terrain mesh per distinct delta hash
  (bounded by the 4,096 unique-mesh budget).
- Audio mixer renders silence at the device rate even with no voices
  (inaudible, negligible CPU; voices are the real cost).
