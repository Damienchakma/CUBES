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

Partial: the measurements above exist, and the likely causes are reasoned
from them, but no optimisation in this list has been implemented and
measured yet. The Pine Forest scene is the benchmark that matters.
