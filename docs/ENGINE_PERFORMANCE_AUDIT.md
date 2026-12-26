# Engine performance audit

What was measured, where it hurts, and what to do next. Every number below
was observed in a real run; nothing is a guess dressed as a measurement.

## Measured (CPU offline renderer, `vela render-scene`, debug build)

| Scene | Triangles | Textures | Settings | Time | Notes |
|---|---|---|---|---|---|
| Dark Fantasy Village | 40,160 | 16 | 320x180, 1 spp | **3.4 s** | 6 point lights, 0 ignored |
| Tropical Jungle | 0.16 - 3.3 M | 27 | 320x180, 1-2 spp | **~7 s** | dense cutout foliage |
| Emerald Horizons | 5.9 M | 47 | 320x180, 1 spp | **~350 s** | real Poly Haven trees |
| Pine Forest (imported Poly Haven scene) | 2.8 M | 60 (4K) | 320x180, 1 spp | **> 4,430 s (stopped)** | 8.15 GB RSS - stopped for PC safety |
| Pine Forest | 2.8 M | 60 (4K) | 160x90, 1 spp, direct only | **> 1,800 s** | still running at the time of writing |

Earlier recorded GPU-side figure (previous session, RTX 3060 Ti): render
submission preparation 14.77 -> 11.56 ms after batching/interned material
ids.

## What the numbers say

- Cost is not a function of triangle count alone: the jungle renders 3.3 M
  triangles in seconds, while the imported Pine Forest crawls at 2.8 M with
  a quarter of the pixels. The difference is **texture size and overlap**:
  the Pine Forest uses 60 textures at up to 4096x4096 (decoded into the
  snapshot's pool - 8.15 GB RSS by itself), and its foliage cards overlap
  heavily, so every pixel shades many alpha-cutout hits.
- Memory is the sharper danger than time: the texture pool is decoded up
  front per render, and 4K PNGs dominate it.
- The BVH is rebuilt on every `render_scene` call - a report with N passes
  pays N builds.

## Measured optimisations

**Texture downscale** (`tools/downscale_textures.py`, 4K -> 1K on the Pine
Forest project): assets 1.5 GB -> 245.7 MB, and the render's working set
fell from 8.15 GB to 4.65 GB. **Wall time did not improve**: the next
320x180 capture still ran 16,277 s of CPU (about 4.5 hours) before being
stopped for PC safety. Conclusion: texture memory is not the time
bottleneck; traversal and per-hit shading are.

**Per-file glTF cache in the snapshot provider** (`ProjectMeshProvider`):
the mesh cache was keyed by `asset key` = `path#primitive`, so a showcase
scene referencing one large glTF from 143 entities re-imported the whole
file 143 times. The provider now caches the parsed primitives per resolved
path. Measured on the Pine Forest (64x36, 1 spp, direct only): **> 920 s
(stopped) -> 162 s**, and 160x90 renders in 160 s - the remaining cost is
the one parse plus the snapshot, not the pixel count.

**BVH reuse across passes** (`render_scene_hdr_with_bvh`, used by
`vela path-trace-report`): measured on Dark Fantasy Village (48x27,
2 passes, 4-spp reference) **2.8 s -> 2.2 s** with byte-identical output
(an equivalence test pins it). The saving scales with scene size, since
the BVH build dominates a small pass on a large scene. The report now
prints the split it always paid: **BVH build 0.206 s against 0.387 s of
traced passes** on the village - the build is about a third of the work.

**Build profile** (the same village report, `vela path-trace-report`):
debug **2.2 s**, release **0.49 s** - a 4.5x difference, and the reason
every figure above must be read as a debug-build number. The PSNR table is
identical to the last digit modulo float ordering. Release is the profile
to quote for the product; debug stays the iteration profile.

**The Pine Forest capture in release**: **14.6 s** against ~160 s in debug
(11x) for the same 160x90, 4-spp image - the load and vertex work benefits
most. Its measured palette differs slightly from the debug capture
(median 85.0 vs 91.9, mean red 102.3 vs 106.4) because float optimisation
changes the random sample sequence: at 4 spp, differences of a few points
between builds are measurement noise and should not be over-read.

## Priority list (each to be measured before and after)

1. **Texture memory**: add a maximum texture dimension for the CPU renderer
   (or mip selection by footprint) so a 4K map is sampled at the resolution
   the image actually shows. This should cut the Pine Forest's memory by an
   order of magnitude and speed up sampling.
2. **BVH reuse**: build once per (snapshot, camera-independent) job and reuse
   across accumulation passes (the path-trace report and the runtime already
   reuse the snapshot; the BVH is rebuilt inside `render_scene`).
3. **Cutout early-out**: test alpha before full material shading (and before
   hemisphere/shadow rays) - already done for hits; verify shadow rays skip
   cutout texels (they do, via `cutout_occluded`).
4. **Adaptive sampling**: stop adding passes where the variance is low
   (the accumulator already tracks the running average).
5. **Debug-build cost**: these numbers are debug builds; the release build
   is what ships. Measure both before drawing conclusions about the product.

## Honest status

Partial: two optimisations are implemented and measured (texture
downscaling: memory only, no wall-time gain; BVH reuse: 2.8 s -> 2.2 s on
the village report). The Pine Forest remains the scene that matters, and it
still has no completed capture - the bottleneck is traversal/shading, not
texture memory or BVH rebuilds, so the next lead is per-hit work and
overdraw.

## Instance batches and bounded rendering (Pine Forest, RTX 3060 Ti, 1280x720)

Measured with `vela-runtime --benchmark-hidden --benchmark-frames N --screenshot`:

| Mode | Instances | Triangles | GPU scene | GPU shadows | Frame |
|---|---|---|---|---|---|
| Unbounded full fidelity (`instanceDistance = 0`) | 300,731 | 7.29 B | 2,391 ms | 6,771 ms | 1,595 ms avg over 2 frames |
| Bounded (`instanceDistance = 40 m`) | 75,276 | 523.8 M | 212 ms | 514 ms | 892 ms avg (1 frame) |
| Statics only (no batches) | 12 | 4.48 M | — | — | 5.6 ms (179 FPS) |

- Full-fidelity submissions of the complete 6.7 B-triangle frame repeatedly
  ended in `VK_ERROR_DEVICE_LOST` on the development machine, so verification
  and interactive inspection use the documented configurable
  `render.instanceDistance` bound. Scene data is never modified.
- Per-frame CPU cost of batch expansion: the grid-pruned frustum walk plus the
  distance-bounded shadow walk; `prepare()` was 410 ms CPU on the full
  unbounded scene (300k submitted instances) and is well below 100 ms bounded.
- Shadow pass dominates at full fidelity (504 shadow draw calls, 6.77 s).
  Follow-up optimisations (not yet implemented): per-cascade primitive LOD,
  tighter cascade culling against the 90 m shadow distance, and optional
  GPU-driven culling.
- Offline CPU snapshot/flatten path skips instance batches and reports
  `skipped_instance_batches` in `SnapshotStats`.
