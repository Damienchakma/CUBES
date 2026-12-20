# Emerald Horizons - visual iteration log

Every iteration below was captured with the real runtime on the RTX 3060
Ti (Vulkan, `isSoftware: false`), inspected as an image and compared with
the forest reference before it was committed. Absolute frame rates swing
with the machine's background load; the structural changes are what the
commits record.

## Procedural era (Forest Showcase lineage, iterations 5-14)

| # | Change | What it fixed | What stayed wrong |
| - | ------ | ------------- | ----------------- |
| 5 | Backlit sun, slender trunks, radius-limited understory, fog 0.0018 | Flat, uniformly dense stand | Spheres read as balloons |
| 6 | Eight overlapping spruce tiers, five-frond ferns | Lollipop silhouettes | Canopies still smooth discs |
| 7 | Understory concentrated within 32 m, darker floor | Empty near ground | Flat material slab |
| 8 | Engine-generated stone textures on the ground, seven-frond ferns | No ground detail at all | Texture near-white, invisible |
| 9 | Winding footpath of 48 patches | No composition line | Path floating slightly |
| 10 | 6.4 m spruce bases, path ferns, upright grass | Thin canopies, grass lying flat | Ferns read as slivers |
| 11 | Fronds long on the vertical axis | Needle-like ferns | - |
| 12 | Splat ground layers, canopy boughs | Single-albedo ground | Still procedural |
| 13 | Alpha-cutout leaf cards over every lobe | Balloon canopies | +5.8 ms frame cost |
| 14 | Leaf cards stop casting shadows | Shadow pass cost | Canopies still cards |

## Real-asset era (Emerald Horizons, V8 onward)

| Step | Change | Evidence |
| ---- | ------ | -------- |
| V8 | Poly Haven CC0 models, HDRIs and PBR ground imported (assets/CREDITS.md); heavy trees decimated in Blender; HDRI sky and ground textures wired | Capture: textured firs, woodland sky, mottled ground |
| V9 | Per-primitive asset keys so trunks and twig canopies carry their own maps | Capture: full fir silhouettes |
| V10 | The procedural disc-canopy trees were removed at the user's request; real firs carry the stand | Capture: clean stand, no floating discs |
| V11 | Textured dirt path, 64 real fern clusters, bush lobes reduced to hidden cores | Capture: fern understory, readable path |
| V12 | Vegetation stops casting (shadow pass 15.06 -> 2.55 ms); hero fir 140k -> 70k triangles | Benchmark: GPU shadow pass, 52 shadow draws |
| V13 | Path clearances for trees, per-instance scale variety | Determinism check PASS |
| V14 | Mossy ground base (Forest Leaves 02), 84-patch trail sunk into the terrain | Capture: continuous path band |
| V15 | Near understory packed in (640 ferns, 1600 grass), bush domes removed, organic path edges, larger ferns | Capture: vegetated near ground |

## Known gaps at the last capture

- The 1% low (46 FPS measured on a loaded machine) is not yet stable 60.
- The ground skews red-brown and the splat layers are subtle at distance.
- The HDRI horizon meets the terrain mesh visibly at low angles.
- Ferns near the camera are thin; the reference has a fern carpet.

## Benchmark records

Preset measurements live in `benchmark-presets.txt` once the GPU is free
(`python tools/benchmark_presets.py`); `benchmark-latest.txt` holds the
last full runtime report.
