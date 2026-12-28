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
| `compare_15_terrain.png` | CPU Cycles 1024×1024 `main_terrain` re-bake (16× texel density; ORM packed) | same | 101.6/93.8/77.4, 94.2 (water 100.x, VRAM 131.2 → 146.2 MiB) | 39.6/82.1/191.5 |
| **`compare_16_water.png`** | **calm shallow-stream wave amplitude (`depth_calm`), 64-step SSR march with wider grazing angle & thickness, grazing Fresnel opacity** | **same** | **101.5/93.6/77.2, 94.1 (water 98.3/91.1/75.0)** | **39.6/82.3/191.5** |
| `compare_17_ibl.png` | broad Mie solar halo in `ibl_sky.wgsl` (0.7 / 0.9, no sharp disc) | same | 117.6/108.1/86.7, 108.6 | 47.9/101.5/196.0 |
| `compare_18_ibl.png` | tuned HDRI IBL solar halo (0.35 / 0.45) for warmer sky/foliage without washing shadows | same | 110.3/101.4/82.2, 101.9 | 44.3/92.7/193.6 |
| **`compare_26_final.png`** | **canopy-occluded, calibrated water sky fallback (0.45 × mix(0.42, 1, shadow)) + broader background HDRI solar glow (0.9 / 1.2)** | **same** | **108.3/99.6/80.6, 100.1 (water 86.9/79.4/61.4)** | **44.3/87.4/197.1** |
| **`compare_30_wetbed.png`** | **water-level wet-surface darkening of the submerged bed (`wet = 0.72` at depth ≥ 0.18 m), surface radiance preserved** | **same** | **107.7/99.0/80.2, 99.5 (water 83.9/76.6/59.4)** | **44.3/86.2/197.1** |

Fixed regions (`tools/compare_forest_regions.py`, 480x270 reference coordinates,
`rt_forest26.png` → `rt_forest29_wet072.png` vs `pine_baseline_19.png`): water
`(56,212)-(248,232)` Blender `[75.1,69.3,48.4]`, baseline `[102.2,94.6,75.3]`,
sky-fallback `[86.9,79.4,61.4]`, wet-bed `[83.9,76.6,59.4]` (delta `+27` → `+12`
→ `[+8.8,+7.3,+11.0]`); sky gap `(348,36)-(444,96)` Blender
`[170.8,160.5,139.3]`, final `[141.0,131.4,111.7]`; canopy `(0,48)-(176,108)`
Blender `[89.7,78.1,50.7]`, final `[77.7,70.1,55.5]`.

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
   RGB improved from `[115.1, 108.7, 95.3]` to `[98.3, 91.1, 75.0]` (Blender
   `[74.9, 70.0, 49.4]`).
7. Added `--benchmark-warmup N` to `vela-runtime` (default 120 unchanged) so
   bounded GPU captures finish in ~5 s (~45–56 °C) instead of 115 s.
8. Root-caused the reusable adapter duplicate bug in
   `tools/blender_export_forest.py`: `gather()` emitted both static and
   instanced entries for the same object (`109` overlapping names in
   `export2/manifest.json`, including `river_water`). Added transform-matching
   and hidden-prototype deduplication plus an `if __name__ == "__main__":`
   guard; verified with a unit test.
9. Re-baked `main_terrain` via CPU Cycles at **1024×1024** (`baked_hd/` →
   `projects/Pine Forest/assets/baked/`, ORM repacked; 256×256 originals backed
   up in temp). Confirmed the colour matches Blender's source texture directly
   (`forest_leaves_04_diff.png` mean `[127.8, 98.4, 58.3]` vs bake
   `[127.4, 95.1, 61.3]`): the bare orange hillside behind the ruins is due to
   the 40 m bounded instance distance omitting far ground-cover instances, not
   a bake colour error.
10. Diagnosed SSR on `river_water` directly (`diag_ssr_crop.png`: R=`ssr.a`,
    G=`fresnel`, B=`dir.y*2`). Found ocean-sized wave slopes tilting grazing
    reflection rays below the horizon (green bands where `dir.y <= 0` aborted
    SSR), and `smoothstep(0.0, 0.12, dir.y)` suppressing grazing stream
    reflections. Added depth-scaled calm waves, 64-step SSR march with
    grazing-angle confidence and `thickness = max(0.12, step * 1.15)`, and
    grazing-Fresnel opacity (`alpha`). Cross-checked `Coastal Island`
    (740.3 FPS, 1.35 ms/frame, clean dock reflection/shadow, zero regression).

11. Added the broad Mie-like solar halo (no sharp disc) to
    `crates/vela-renderer/src/shaders/ibl_sky.wgsl` for HDRI mode so
    irradiance and prefiltered reflections match `environment.wgsl`. Tuned to
    `0.35 / 0.45` (`compare_18_ibl.png`: mean RGB `[110.3, 101.4, 82.2]`, lum
    `101.9` vs Blender `[105.7, 96.3, 72.2]`, lum `96.5`).
12. Calibrated the water sky fallback in `scene.wgsl`: the LDR-converted HDRI
    overstates sky radiance, so SSR misses and rays leaving the screen are
    scaled by `0.45` and further attenuated by `mix(0.42, 1.0, shadow)` where
    the sun's shadow map says the stream lies under canopy. Shadow
    visibility is now computed once per water fragment and shared with the
    body tint and sun specular (no extra shadow fetch). Water region RGB
    improved `[102.2, 94.6, 75.3]` → `[86.9, 79.4, 61.4]` (Blender
    `[75.1, 69.3, 48.4]`), with the warm R−B ratio now matching (`25.5` vs
    `26.7`). Raising water opacity from `0.36` to `0.62` was tested and
    reverted: it made the water brighter because the water surface is
    brighter than the submerged bed. Broadening the background-only HDRI
    solar glow in `environment.wgsl` (`0.7/0.9` → `0.9/1.2`) raised visible
    sky pixels `[198.0, 189.8, 170.1]` → `[199.5, 191.7, 172.8]` and p90
    `193.6` → `197.1` (Blender `203.1`) without changing surface irradiance.
    A cutout-foliage warm transmission tint was A/B tested and reverted
    (canopy changed by < 0.2 RGB: the gap is the atlas, not the transmission
    colour). `Coastal Island` cross-check: 733.4 FPS (1.36 ms/frame), mean
    RGB `[165.4, 189.7, 189.4]` vs `[168.1, 191.9, 192.8]` before.
13. Added water-level wet-surface darkening of the submerged bed in
    `scene.wgsl`: rocks and soil under water keep `72%` of their dry albedo at
    depths ≥ 18 cm, fading back to dry at the shoreline (`wet = 0.72` at
    depth ≥ 0.18 m). Standard alpha blending attenuates the bed by
    `dst * (1 - alpha)`, so the shader scales the remaining bed transmittance
    `(1 - opacity)` by `wet` and rescales the water colour by
    `opacity / wet_opacity`, leaving body, reflection, foam and fog surface
    radiance unchanged. Water region RGB improved `[86.9, 79.4, 61.4]` →
    `[83.9, 76.6, 59.4]` (Blender `[75.1, 69.3, 48.4]`; delta `[+11.8,
    +10.1, +12.9]` → `[+8.8, +7.3, +11.0]`), whole frame `[108.3, 99.6, 80.6]`
    → `[107.7, 99.0, 80.2]`, p50 `87.4` → `86.2` (Blender `78.7`), p10/p90
    unchanged (`44.3 / 197.1`). A stronger `wet = 0.62` variant darkened the
    already-slightly-dark left half of the stream too far (quadrant `x 56–104`
    `[76.8, 69.9, 53.9]` vs Blender `[84.6, 78.8, 57.2]`), so `0.72` was kept.
    `Coastal Island` cross-check: 768.3 FPS (1.30 ms/frame), mean RGB `[158.8,
    184.9, 187.6]` vs `[165.4, 189.7, 189.4]` before — the turquoise shallows
    read deeper with the dock shadow and reflection intact. GPU telemetry
    during the Pine Forest capture: 43.6 °C, 671 MiB, 512–564 ms/frame hidden
    (75,275 instances, 523,316,675 tris, 144 draw calls / 442 shadow draws).
14. Removed a leftover debug assignment in `scene.wgsl`'s point-light loop
    (`base_color = vec3<f32>(point_shadow_factor(...))`, introduced with the
    cube-shadow commit `ee0315b`). `base_color` feeds the ambient and IBL
    terms evaluated after the loop, so every surface near a point light lost
    its albedo in ambient/IBL (becoming un-albedoed grey, or black inside a
    point shadow). Verified on `Dark Fantasy Village` — used only as the one
    existing scene with point lights (9, no cube shadows), with **no project
    content or scene file changed** — bounded 1280×720 runtime A/B
    (`village_before_pointbug.png` → `village_after_pointfix.png`, 3 warmup +
    2 measured frames): 104,383 px (11.3%) changed, bottom half mean RGB
    `[71.4, 61.5, 109.3]` → `[62.1, 53.4, 97.4]`; lit roofs, walls and
    lantern ground pools regain their authored albedo/warm pools instead of a
    uniform washed purple-grey, while the sky/top half is unchanged. Frame
    time 1.33 → 1.51 ms/frame (660 FPS), 26 draw calls / 41 shadow calls, GPU
    48–50 °C, 625 MiB. New regression test
    `the_point_light_loop_does_not_overwrite_the_surface_albedo` (renderer
    suite 161 tests) pins that the loop uses its cube-shadow factor only in
    the point-light term and never assigns `base_color`.

### Twig-atlas resolution A/B (2026-12-28)
- Fixed a resumable-bake defect in `tools/blender_bake_materials.py`: baking a
  cutout material in isolation (`--only`) chose a tiny 2-polygon needle card as
  its representative and wrote a black atlas, and base PNGs had `alpha=False`
  so the shader's cutout mask was lost. The base bake now writes RGBA with
  alpha, `--samples`/`--margin` are configurable, and UV-space materials such
  as `pine_twig`/`fir_twig` use `--representative pine_twig=PLANE,fir_twig=PLANE`.
  A 1024 px bake reproduces the verified 512 px atlas's mean RGB and alpha
  coverage exactly (`pine_twig` `[68.3,61.1,50.2]`, 77.6% vs 77.7% opaque;
  `fir_twig` `[31.6,27.4,16.9]`, 47.2% vs 47.7%).
- Adopting those 1024 px atlases in `projects/Pine Forest/assets/baked/`
  changed the canopy region from `[77.7,70.1,55.5]` to `[77.7,70.1,55.5]`
  (no measurable gain) and raised GPU VRAM 638 → 671 MiB. Reverted to the 512 px
  originals (SHA-256 verified). The atlas's needle colour/coverage in the
  4096 px source textures, not its bake resolution, is the limiting factor.

## Honest remaining gaps
- Water is still ~7-11 RGB brighter than Blender's `[75.1, 69.3, 48.4]`
  (mostly the right half of the stream, where SSR cannot reflect off-screen
  canopy and the surface, not the bed, dominates the brightness).
- `pine_twig-base.png` / `fir_twig-base.png` atlases have sparse green needles
  and broad UV-padded regions, leaving the canopy ~12/8 RGB darker in R/G and
  ~5 RGB bluer than Cycles' multi-scattering needles (a transmission tint did
  not fix it: the atlas is the limiting factor).
- The sky gap's `-30` RGB delta is mostly *occlusion coverage*, not sky
  brightness: CUBES has ~37% bright-sky pixels there vs Blender's ~56%, while
  sky pixels themselves are within ~10-20 RGB (`[199.5,191.7,172.8]` vs
  `[209.0,204.9,193.8]`).
- The original compositor's volumetric `fog` view layer is approximated by
  uniform exponential scene fog.
- Bounded 40 m instance distance omits far trees and the distant hillside
  ground cover; full fidelity (6.68 B tris) is unstable on this GPU under
  bounded safety rules.
