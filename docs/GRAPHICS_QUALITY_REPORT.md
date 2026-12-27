# Graphics quality report (Blender reference vs CUBES)

Reference: `projects/Pine Forest/docs/reference/blender_reference.png`
(Cycles CPU, 16 samples, 480×270, original `polyhaven_pine_fir_forest.blend`).
CUBES captures: bounded 40 m instance distance, 1280×720 runtime screenshot,
resized to 480×270 for side-by-side comparison
(`tools/compare_forest_capture.py`).

## Iterations (all with the same original geometry and camera)

| Capture | Changes | Blender mean RGB / lum | CUBES mean RGB / lum | p10 / p50 / p90 |
|---|---|---|---|---|
| `compare_04.png` | pre-UV-fix, unbounded | 105.7/96.3/72.2, 96.5 | 41.9/45.1/49.8, 44.7 | — |
| `compare_06.png` | corrected UVs, bounded 40 m, warm world | same | 76.6/75.9/71.5, 75.8 | 29.6/63.4/148.9 |
| `compare_07.png` | HDRI ×0.5 warm tint, sun 2.2, fog 0.004 | same | 115.4/106.8/90.1, 107.4 | 54.2/101.8/175.5 |
| `compare_08.png` | cutout leaf-transmission gate enabled | same | 115.7/106.9/89.9, 107.6 | 54.4/102.5/176.0 |
| `compare_09.png` | transmission 0.55/1.8 + HDRI sun halo | same | 120.4/111.6/93.6, 112.2 | 54.5/104.6/198.3 |
| `compare_10.png` | darker test (HDRI ×0.35, fog 0.0012) | same | 91.9/84.7/69.1, 85.1 | 30.0/69.4/186.3 |
| `compare_11.png` | midpoint (HDRI ×0.42, sun 2.4, fog 0.0022) | same, p10 35.4 / p50 78.7 / p90 203.1 | 103.3/95.6/79.6, 96.0 | 39.6/83.4/191.5 |
| `compare_12_ssr.png` | 120 warmup frames + 2 measured (SSR on) | same | 103.7/95.9/79.9, 96.4 (water 115.1/108.7/95.3) | 39.6/83.5/191.5 |
| `compare_13_water.png` | `prefiltered_cube` water reflection + skip water shadow cast + hide duplicate `river_water` #257 | same | 102.1/94.3/78.1, 94.8 (water **102.6/96.3/81.9**) | 39.6/83.1/191.5 |
| **`compare_14_water.png`** | **remove milky shallow-water beige tint & +0.12 unshadowed ambient floor; shadow-modulate water body; boost grazing Fresnel** | **same** | **101.7/93.8/77.4, 94.3 (water 100.9/93.8/77.5)** | **39.6/82.2/191.5** |

## Root causes fixed
1. Curve-based GN prototypes stored `UVMap` as a `FLOAT_VECTOR` corner
   attribute; the exporter now reads it (pine_01: 16,988,889 corners, 57,694
   distinct UVs).
2. Y-up axis conversion was missing on GLB vertices and mishandled on world
   matrices; fixed in `blender_export_forest.py` and in the in-place GLB patch.
3. Leaf translucency was gated on `wind > 0`, but the original scene is static;
   cutout foliage cards now transmit sunlight.
4. LDR HDRI lost solar dynamic range; the HDRI sky now adds a sun halo derived
   from the directional sun.
5. Diagonal leaning foreground trunks were verified as genuine original
   `silver_fir_02..06` instances (0.5–1.03 rad tilt), not an importer bug.
6. HDRI water reflections sampled the diffuse `irradiance_cube` instead of the
   specular `prefiltered_cube`, turning forest water into a flat grey wash;
   transparent water also cast opaque shadows onto its own riverbed, and
   `pine_forest.velascene` carried two identical overlapping `river_water`
   meshes (`127` and `257`, max vertex delta 7.6e-5 m after `t.y = -0.647`).
   Fixed in `scene.wgsl`, `renderer.rs`, and `pine_forest.velascene` (duplicate
   hidden, data preserved); shadow draw calls dropped 448 → 442, water mean
   RGB improved from `[115.1, 108.7, 95.3]` to `[100.9, 93.8, 77.5]` (Blender
   `[74.9, 70.0, 49.4]`).
7. Added `--benchmark-warmup N` to `vela-runtime` (default 120 unchanged) so
   bounded GPU captures finish in ~5 s (~45 °C) instead of 115 s.
8. Inspected the baked textures directly: `main_terrain-base.png` is a 256×256
   noisy orange-brown bake (`[127.6, 95.3, 61.5]`), and `pine_twig-base.png` /
   `fir_twig-base.png` are texture atlases with sparse green needles and broad
   UV-padded bark/cone regions (explaining the muted foliage and orange ridge).

## Honest remaining gaps
- Water still reflects bright unoccluded HDRI sky where SSR misses, and
  submerged rocks lack wet-surface darkening; water RGB `[100.9, 93.8, 77.5]`
  is still brighter and cooler than Blender's `[74.9, 70.0, 49.4]`.
- `main_terrain-base.png` (256×256) needs a higher-resolution bake to match
  Blender's mossy dark bank rather than orange-brown clay.
- Sky still lacks Blender's bright white-gold sun glow; foliage reads greyer
  and less lush than Cycles' multi-scattering needles; the loaded HDRI is
  `assets/textures/evening_road_sky_rotated.png` (`[114.6, 122.3, 114.0]`).
- The original compositor's volumetric `fog` view layer is approximated by
  uniform exponential scene fog.
- Bounded 40 m instance distance omits far trees; full fidelity (6.68 B tris)
  is unstable on this GPU under bounded safety rules.
