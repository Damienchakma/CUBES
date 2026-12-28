# Poly Haven Pine Forest integration

The original download is preserved unchanged:

- `pine_forest.zip` — 2,746,288,533 bytes, SHA-256
  `9d08c4883a0b0eac2bd001ef874795d5120889b59e97c52f482cf1da77e42c33`
- extracted source: `D:\polyhaven-pine-forest\source\polyhaven_pine_fir_forest.blend`
  (417 MB, Blender-native; 98 texture files including the 8K EXR sky).

Nothing in the forest is recreated, regenerated or approximated: every tree,
fern, moss patch, rock, ruin and terrain triangle comes from the original
`.blend` and is exported through Blender's own render depsgraph.

## What the original scene actually renders

Measured with a custom `RenderEngine` hook on Blender 5.2.3 LTS
(`main_scene` view layer, frame 37; the second render pass is the `fog` layer):

| Quantity | Value |
|---|---|
| Evaluated instances | **1,116,683** across **132 prototypes** |
| Non-instance objects | 146 (140 MESH, 3 CURVE, 2 LIGHT, 1 CAMERA) |
| Instances in the original `Camera1` frustum | 228,553 across 87 prototypes |
| Triangles in that frame | **6.68 billion** (sum of prototype tris × instances) |
| Unique prototype triangles | 48.39 M |
| Unique static triangles | 5.17 M |

The scene is huge by construction: `silver_fir_02..06` alone contribute 4.6 B
in-frame triangles (mostly trunk/bark columns at 42–160 m) and `pine_01..05`,
`silver_fir_01` and the saplings are multi-million-triangle twig meshes.

Camera `Camera1`: 25 mm lens, sensor 36×24 AUTO, 3840×2160 at 50 %, frame 37,
clip 0.1–465.7, world position `(23.155, 0.922, 47.560)` (Y-up), forward
`(-0.982, 0.126, -0.140)`.

World `belfast_sunset_puresky`: Nishita Sky Texture × 0.7 lights the scene,
the rotated Environment Texture `evening_road_01_puresky_8k.exr` × 0.2 is
what camera rays see. Suns: `sun_main` (5.0 W/m², warm) and `sun_secondary`
(1.0 W/m²). The compositor mixes a separate `fog` view layer over
`main_scene`, then applies a warm colour balance.

Reference image: `projects/Pine Forest/docs/reference/blender_reference.png`
(Cycles CPU, 16 samples, 480×270).

## The reusable adapter pipeline

| Stage | Tool | Output |
|---|---|---|
| 1. Material bake | `tools/blender_bake_materials.py` | `projects/Pine Forest/assets/baked/*-{base,rough,normal}.png` — 46 original materials, CPU-Cycles, 512 px, with alpha masks (fir/pine twig, pine cover, fern, grass, moss) composited into the base maps |
| 2. Scene export | `tools/blender_export_forest.py` | `protos/*.glb` (one per prototype × material, welded vertices with UVs and split normals), `statics/*.glb` (world-baked), `instances/*.veinst` sidecars, `manifest.json` |
| 3. Scene translation | `tools/blender_translate_forest.py` | `.velascene` with one entity per prototype primitive carrying `Mesh` + `Material` + `Instances`, static entities, the original camera, the primary sun (secondary folded into ambient), rotated/tinted HDRI, ORM maps |
| 4. Compare | `tools/compare_forest_capture.py` | side-by-side PNG + luminance statistics |

Notes on faithful adaptation decisions (all documented, none hide the source):

- Blender materials are shader graphs; CUBES renders PBR maps. The .blend materials
  are therefore *baked* with Cycles (diffuse colour, roughness, tangent normal),
  and the vertex-colour trunk gradients are captured by baking with the real
  evaluated meshes as representatives.
- `VERTEX_COLOR` is not exported; it is baked into the maps.
- Curve-based geometry-nodes meshes store UVs as a `UVMap` FLOAT_VECTOR corner
  attribute, not a UV layer — the exporter reads it explicitly (fixed in
  `blender_export_forest.py`; verified on `pine_01`: 16,988,889 corners, UV
  range 0..1, 57,694 distinct coordinates).
- The original `river_flow` material samples named curve attributes and
  procedural noise, so it cannot be baked to static maps. The river uses CUBES'
  animated water shader (`water: true`, roughness 0.12) with the river UV.y set
  to a plausible 0.6 m water depth. This is an explicit, documented adaptation.
- Proxy materials in the original scene are flat 0.8-grey Principled BSDFs;
  they are exported as flat grey materials.
- CUBES supports one directional light: `sun_main` is the directional light and
  `sun_secondary` is folded into the ambient colour.
- CUBES uses the same HDRI for visible sky and IBL; the translator rotates it by
  the original world mapping angle (3.0439 rad), scales it in linear light
  (`--hdri-scale`) and tints it warm (`--hdri-tint`) to approximate the
  Nishita-sunset lighting while keeping the original sky composition.

## Instances and the renderer

`crates/vela-renderer/src/instance_batch.rs` implements the `VEINST01` binary
sidecar (40-byte header + 48 bytes per instance: x/y/z rotation-scale columns +
translation) and an in-memory XZ grid rebuilt at load. The scene stores one
entity per prototype primitive with `InstancesComponent { source }`
(project-relative sidecar). `SceneRenderer::prepare` expands batches with
per-instance sphere-vs-frustum culling and per-cascade orthographic shadow
culling, composing `entity_model * instance_matrix`. Hosts skip auto-LOD,
decimation and impostors for batch prototypes. The offline snapshot path counts
and skips batches (`skipped_instance_batches`) instead of exhausting memory.

### Bounded rendering (PC-safe verification mode)

CUBES cannot render 6.7 B triangles per frame on an RTX 3060 Ti without
exceeding the GPU command timeout (repeated full-fidelity submissions on the
development machine returned `VK_ERROR_DEVICE_LOST`). A new, documented,
configurable project setting bounds the workload **without touching the scene
data**:

```json
"render": { "instanceDistance": 40.0 }
```

- `instanceDistance = 0` (default) is full fidelity: every instance is drawn.
- A positive value culls batch instances whose bounding sphere is farther than
  that distance from the camera, for the main pass and shadow casters alike.
  The original meshes, sidecars and placement are untouched.

With `instanceDistance = 40` `Pine Forest` draws 75,276 instances and 523.8 M
triangles: GPU scene pass 212 ms + shadow pass 514 ms per frame at 1280×720
(measured by `vela-runtime --benchmark-hidden`).

Full-fidelity reference measurement (unbounded, 1280×720, 2 frames):
7.29 B triangles, 300,731 instances, 143 draw calls / 504 shadow draw calls,
GPU scene pass 2391 ms, GPU shadow pass 6771 ms, 1595 ms average frame.
That is ~0.6 FPS — real-time gameplay is **not** claimed for the unmodified
full-detail forest on this GPU.

## Verified captures

| Capture | Settings | Blender mean RGB / lum | CUBES mean RGB / lum |
|---|---|---|---|
| `compare_04.png` (before UV fix, unbounded) | pale, washed out | 105.7 / 96.3 / 72.2, lum 96.5 | 41.9 / 45.1 / 49.8, lum 44.7 |
| `compare_07.png` (corrected UVs, bounded, warm world) | 40 m, hdri ×0.5 tinted, sun 2.2, fog 0.004 | 105.7 / 96.3 / 72.2, lum 96.5 | 115.4 / 106.8 / 90.1, lum 107.4 |

The corrected capture shows the original composition from `Camera1`: tall
pines, leaning trunks, ferns, the stream bed with rocks and the medieval ruins
in the distance. Remaining fidelity gaps (honest): the sky lacks the bright
warm sun glow of the Blender render, the golden fog layer of the original
compositor is approximated by a uniform warm fog, the airborne/translucent
needle shading of Cycles is replaced by cutout PBR, and the bounded mode
omits instances beyond 40 m. These are tracked as follow-up work.

## Reproduce

```powershell
# 1. bake materials (resumable, CPU only)
blender --background source\polyhaven_pine_fir_forest.blend --python tools\blender_bake_materials.py -- --output D:\polyhaven-pine-forest\baked --max 512 --include-all
# 2. export the render depsgraph (about 4-5 minutes)
blender --background source\polyhaven_pine_fir_forest.blend --python tools\blender_export_forest.py -- --output D:\polyhaven-pine-forest\export2
# 3. translate into the CUBES project
python tools\blender_translate_forest.py --export-dir D:\polyhaven-pine-forest\export2 --project "D:\CUBES\projects\Pine Forest" --force --hdri-scale 0.5 --hdri-tint 1.0,0.86,0.68 --sun-intensity 2.2 --ibl-intensity 0.9 --ambient-intensity 0.3 --fog-density 0.004 --fog-color 0.86,0.66,0.42
# 4. bounded GPU capture
target\release\vela-runtime.exe "D:\CUBES\projects\Pine Forest" --benchmark-hidden --benchmark-frames 1 --screenshot capture.png
python tools\compare_forest_capture.py capture.png compare.png
```

Imported forest meshes (`projects/Pine Forest/assets/forest/`, ~2.2 GB) are
generated artifacts and are git-ignored; the 132 sidecars total 51.1 MB.

### Shader iteration (foliage transmission + HDRI sun halo) — measured 2026-12-27
- Root cause 1: CUBES gated leaf translucency on `input.wind > 0`, but the
  imported original forest is static (wind disabled), so no sunlight passed
  through needle cards. Fixed in `shaders/scene.wgsl`: alpha-cutout cards
  (`input.material.w > 0`) now receive transmission too, with
  `LEAF_TRANSLUCENCY` 0.35 -> 0.55 and sharpness 4.0 -> 1.8 (broader
  backlit canopy glow for the original sun angle).
- Root cause 2: the LDR-converted 8K HDRI lost the sun's dynamic range, so
  the HDRI sky had no solar glow while the directional sun was present.
  Fixed in `shaders/environment.wgsl` and `shaders/sky.wgsl`: HDRI mode now
  adds a Mie-like halo/disc derived from `globals.light_direction` and
  `sun_disc_intensity`, so sky, water reflections and fog agree with the sun.
- A/B bounded 40 m capture (1280x720, 1 frame, RTX 3060 Ti):
  before `compare_08.png` mean RGB [115.7, 106.9, 89.9], lum 107.6,
  p90 176.0; after `compare_09.png` [120.4, 111.6, 93.6], lum 112.2,
  p90 198.3 (Blender reference [105.7, 96.3, 72.2], lum 96.5, p90 203.1).
  GPU scene 212.4 ms and shadow 515.9 ms — unchanged cost.
- Remaining gap: the overall image is still brighter and lower-contrast than
  Blender (pale foreground/water, flat beige sky, no volumetric golden fog
  layer); tuning fog density/colour, water tint and shadow contrast is next.

### World/lighting midpoint tune (bounded 40 m, 1280x720, RTX 3060 Ti)
- Parameters (`tools/blender_translate_forest.py`): `--hdri-scale 0.42`,
  `--hdri-tint 1.0,0.85,0.66`, `--sun-intensity 2.4`, `--ibl-intensity 0.85`,
  `--ambient-intensity 0.22`, `--fog-density 0.0022`,
  `--fog-color 0.70,0.54,0.38`, `--exposure 1.0` (`render.instanceDistance=40`).
- `compare_10.png` (darker test: hdri 0.35, fog 0.0012) mean RGB
  [91.9, 84.7, 69.1], lum 85.1; `compare_11.png` (midpoint) [103.3, 95.6,
  79.6], lum 96.0, p10 39.6, p50 83.4, p90 191.5 — close to Blender
  [105.7, 96.3, 72.2], lum 96.5, p10 35.4, p50 78.7, p90 203.1.
- GPU cost unchanged: scene 212.8 ms, shadow 514.0 ms for 523.8 M triangles.
- Verified with a Blender render-depsgraph probe that the diagonal leaning
  trunks in the foreground are **genuine original instances**
  (`silver_fir_02..06` tilted 0.5-1.03 rad, 18,574 tilted instances within
  45 m of Camera1), not an axis-conversion defect. They stand out more in
  the bounded 40 m view than in the full original scene.
- Remaining visual gaps: sky still lacks the bright white-gold sun glow,
  foliage reads greyer/less lush than Blender's Cycles translucent needles,
  and the foreground stream/rocks are paler; the compositor's volumetric
  golden fog layer is approximated by uniform scene fog.

### Reusable adapter end-to-end verification (2026-12-28)
- Ran the patched `tools/blender_export_forest.py` against the immutable
  `D:\polyhaven-pine-forest\source\polyhaven_pine_fir_forest.blend` into a
  separate output directory `D:\polyhaven-pine-forest\export3` (CPU-only render
  depsgraph hook; no rendering, no writes to the `.blend`, whose timestamp is
  still 2026-12-23). Existing `export2/`, generated project assets and backups
  were left untouched.
- `export3/manifest.json`: 132 prototypes, 140 statics — identical prototype
  name set to `export2` (132), with exactly one static removed: `river_water`,
  the duplicate static matching an emitted instance matrix. This confirms the
  dedupe fix end-to-end and explains why `pine_forest.velascene` had to hide
  entity `257` from the earlier export.
- Added `tools/compare_forest_regions.py` to measure fixed water, sky-gap,
  canopy and whole-frame regions consistently between captures and the Blender
  reference. See `docs/GRAPHICS_QUALITY_REPORT.md` for measured A/B results.
- Fixed resumable isolated material bakes in `tools/blender_bake_materials.py`
  (RGBA base bake with alpha mask, `--samples`/`--margin`, and
  `--representative pine_twig=PLANE,fir_twig=PLANE` for UV-space cutout
  atlases). 1024 px twig atlases matched the 512 px colour/alpha distribution
  exactly but gave no canopy capture gain, so the project keeps its 512 px maps.

### Water-level wet-bed darkening (2026-12-28)
- `scene.wgsl` now attenuates the submerged riverbed/rocks (`wet = 0.72`
  below 18 cm, fading to dry at the shoreline) without dimming the water
  surface: the alpha blend's bed term `dst * (1 - alpha)` is scaled by `wet`
  and the water colour is rescaled by `opacity / wet_opacity` before fog.
- Bounded 40 m Pine Forest A/B (`rt_forest26.png` → `rt_forest29_wet072.png`):
  water region `[86.9, 79.4, 61.4]` → `[83.9, 76.6, 59.4]` vs Blender
  `[75.1, 69.3, 48.4]` (delta `[+11.8, +10.1, +12.9]` → `[+8.8, +7.3, +11.0]`);
  whole frame `[108.3, 99.6, 80.6]` → `[107.7, 99.0, 80.2]` (Blender
  `[105.7, 96.3, 72.2]`); p50 `87.4` → `86.2` (Blender `78.7`), p90 `197.1`
  (Blender `203.1`). `wet = 0.62` overshot the already-slightly-dark left
  quadrant and was not kept. `Coastal Island` cross-check: 768.3 FPS,
  1.30 ms/frame, dock shadow/reflection intact; its shallows read a deeper
  turquoise (`[158.8, 184.9, 187.6]` vs `[165.4, 189.7, 189.4]`). Shader
  regression test `the_water_sky_fallback_respects_canopy_occlusion` pins the
  wet-bed formulas; renderer tests 160 pass. GPU 43.6 °C / 671 MiB during the
  forest capture.
