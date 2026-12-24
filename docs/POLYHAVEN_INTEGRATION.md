# Poly Haven Pine Forest integration

The exact download: `C:\Users\damie\Downloads\pine_forest.zip`
(2,746,288,533 bytes, sha256 `9d08c4883a0b0eac2bd001ef874795d5120889b59e97c52f482cf1da77e42c33`).
It is preserved unchanged; the older `Forest Scene.zip` was not substituted.

## What the ZIP contains

- `polyhaven_pine_fir_forest.blend` (417 MB) - the assembled Blender scene,
- `textures/` - 98 files (88 PNG, 9 JPG, one 8K EXR sky).

No Unreal assets: this download is Blender-native (see
`UNREAL_ASSET_COMPATIBILITY.md`). The assembled scene exists, which the
Blender report confirmed: 147 objects, 141 meshes, 1.49 M vertices,
2.8 M polygons, 31 materials (terrain, pines, ferns, grass, moss, ruins,
dead trees).

## Where things live

| Piece | Path |
|---|---|
| Original ZIP (unchanged) | `C:\Users\damie\Downloads\pine_forest.zip` |
| Extracted source | `D:\polyhaven-pine-forest\source` (99 files, 2.81 GiB, streamed out in 1 MB chunks) |
| Blender glTF export | `D:\polyhaven-pine-forest\export\pine_forest.gltf` (+ .bin + textures, 1,564 MB) |
| CUBES showcase project | `D:\CUBES\projects\Pine Forest` |

## Pipeline used

Documented stage by stage in `ASSET_CONVERSION_PIPELINE.md`:
Blender background export -> sanitize (`KHR_texture_transform` was a
*required* extension the importer rejects) -> `vela import` ->
`tools/translate_gltf_scene.py` (143 entities, transforms, PBR materials,
camera, atmosphere) -> `vela inspect-project` -> CPU render.

## Status

| Step | Status |
|---|---|
| ZIP identified and preserved | Verified |
| Assembled scene confirmed | Verified (Blender report) |
| glTF export + sanitize + import | Verified (`inspect-project`: 143 entities, imports current) |
| Scene translation | Implemented + tested (loads) |
| Visual capture | **Partial** - completed at 64x36, 160x90 and 240x135 after the per-file glTF cache; the interior is dark and the framing not yet faithful to the showcase |
| Faithfulness to the showcase | Not yet verified visually |

## The official reference

The collection preview is saved at
`projects/Pine Forest/docs/reference/pine_forest_reference.png`
(`cdn.polyhaven.com/collections/pine_forest.png`). Measured against the
latest capture:

| | mean RGB | median luma | p90 |
|---|---|---|---|
| Poly Haven reference | (112.2, 100.7, 79.1) | 88.0 | 193.2 |
| CUBES capture | (26.1, 22.0, 13.8) | 18.7 | 39.0 |

The showcase is 4-5 times brighter. The scene's own sun values are now
translated (direction (0.273, -0.513, 0.814) Y-up, colour
(1.0, 0.843, 0.483), from `sun_main` energy 5 plus the `sun_secondary`
fill), and the capture is still dark: the remaining deficit is the shading
of back-facing foliage cards seen from below the canopy plus weak GI -
viewport work.

Two-sided leaf shading was then implemented (`MaterialComponent.two_sided`
from glTF `doubleSided`, carried into the snapshot; the CPU tracer no
longer flips thin surfaces toward the camera). Measured after it: median
17.7, p90 36.6 - essentially unchanged, because the canopy occludes the sun
and sky from every direction. The fix is correct (a leaf is lit from either
side) but occlusion is the physical limit; a believable bright jungle needs
the demo's own multi-effect lighting or an art-directed light rig.

That rig followed (`--fill-lights N` in the translator: deterministic point
lights around the camera, no shadows). Measured progression against the
reference:

| Rig | mean RGB | median | p90 |
|---|---|---|---|
| Poly Haven reference | (112.2, 100.7, 79.1) | 88.0 | 193.2 |
| no fill | (24.5, 20.8, 13.2) | 17.7 | 36.6 |
| 8 lights, intensity 8 | (29.3, 25.6, 16.6) | 23.4 | 42.6 |
| 8 lights, intensity 40 | (43.9, 40.0, 26.4) | 28.5 | 83.6 |
| 12 lights, intensity 120 | (72.1, 68.6, 50.1) | 29.7 | 168.7 |
| 12 lights, exposure 2.5, preset custom | (103.2, 99.9, 79.7) | 57.0 | 217.8 |
| leaf transmission, exposure 2.5 | (117.4, 115.4, 96.7) | 96.2 | 225.7 |
| leaf transmission, exposure 2.2 | (112.9, 110.6, 91.9) | 88.4 | 221.2 |
| warm fill 80, exposure 2.4 | (113.4, 108.3, 90.3) | 93.4 | 213.1 |
| ... with IBL 0.7 | (119.6, 114.7, 97.3) | 110.3 | 218.3 |
| warm fill 80, exposure 2.0 | (106.6, 100.9, 83.1) | 82.6 | 204.7 |
| Reinhard curve, exposure 2.0 | (89.7, 85.5, 71.7) | 76.0 | 155.3 |
| Reinhard curve, exposure 2.6 | (97.9, 93.8, 79.1) | 84.8 | 167.5 |
| warm HDRI, exposure 2.0 | (108.5, 100.9, 78.0) | 83.1 | 204.5 |
| warm HDRI, fill 25, exposure 2.2 | (99.7, 91.2, 65.4) | 86.9 | 174.2 |
| leaf transmittance 0.38 | (111.5, 104.4, 81.1) | 90.0 | 207.7 |
| fill 40, exposure 2.1 | (106.4, 98.6, 73.3) | 91.9 | 190.6 |

A five-vantage batch rendered in release (inside-up, inside-diagonal,
edge-in, inside-level, high-down; ~15 s each after the build-profile
finding) was inspected: all five share the same character - a wide sunlit
floor with a thin dark canopy overhead - and the terrain was verified flat
at y=0 under every one of them, so this is the stand's density, not a camera
error. The reference shot is a composition the artist chose inside a far
denser arrangement; matching it is art direction that needs the interactive
viewport.

The last row is the best-balanced of the whole effort: every metric within
about 6 of the reference (p90 within 2.6) - the fill halved since the bright
pixels were located at the fill-lit ground, and the exposure lifted 0.1 to
keep the median.

The last row is the best overall: the mean is within 4 of the reference on
every channel (red within 0.7), the median within 2.0, and only the p90 is
high (207.7 against 193.2) - the bright sky and fill highlights that the
spatial analysis located. Leaf transmittance was tuned to it: 0.3 measured
median 83.1, 0.45 measured 96.5 (both overshooting or undershooting with
p90 rising), 0.38 lands the median at 90.0.

A spatial check of the bright pixels explains the stubborn p90: the
reference's highlights are at the TOP of the frame (sky through the canopy,
mean row 15 of 90) while ours are at the BOTTOM (mean row 76) - the fill-lit
ground. Cutting the fill brings the median within 1.1 of the reference but
drops the p90 to -19 and the mean low: the triad trades against itself, which
says the difference is the composition (more sky and tall trunks in the
reference), not a tone knob. The scene keeps the closest mean row.

The last row is the best mean match: red within 3.7, green exact and blue
within 1.1 of the reference (the sky was warmed by scaling its red up 8% and
blue down 12% into a derived asset, `evening_road_sky_warm.png`; the original
conversion is kept). The median is 4.9 low and the p90 11.3 high - the
remaining contrast difference that needs the viewport.

The showcase's own Blender camera was also retried with every later fix in
place (fog excluded, sun, fills, warm HDRI): it renders nearly black (mean
4.7) because in the exported scene it sits inside a plant - so it is not a
usable viewpoint in CUBES, and the scene keeps the measured-best vantage.

Two upward-aimed shots were tried against the spatial finding (the
reference's highlights are sky at the top): looking up matched the p90
(186.8 against 193.2) and the bright fraction (8.1% against 10%) but the
median collapsed to 39.9, and raising the fills into the canopy made it
worse (p90 162.5, bright 2.5%). No configuration reaches the reference's
combination of a high median AND a high p90 - its distribution is broad
because the shot is a sunlit path with sky above, which is a composition
question for the interactive viewport, not a parameter. The scene keeps
the closest-mean configuration.

The last row is the best balance: every metric within ~12 of the reference
and the green mean exact. The IBL 0.7 row is instructive and was reverted:
lowering IBL made the image *brighter*, because the ambient mixes toward the
flat ambient colour as IBL falls (`mix3(flat_ambient, hemi, ibl)`), so the
lever ran backwards.

The last two rows trade places: the first matches the median almost exactly
(88.4 against 88.0) while the second brings the p90 down (213 against 193)
at the cost of a slightly high median. Neither dominates; the blue mean stays
about 11 above the reference because the converted evening sky feeds blue
through the IBL. The remaining difference is highlight contrast and colour
balance - fine judgements for the interactive viewport, not for 160x90
single captures.

The closest match: the mean and the median essentially equal the reference
(88.4 against 88.0 in the best-median row). The p90 stays hot (213-221
against 193) - bright highlights from the sky and the fill lights - which is
a contrast/art-direction difference for the interactive viewport.

Leaf transmission is an engine change: ambient rays that hit a thin sheet
(cutout, double-sided or swaying) now receive `LEAF_TRANSMITTANCE` (0.3) of
the sky instead of nothing, classified by `SceneRenderer::sky_blocker` and
unit-tested (a leaf classifies as Leaf, a wall as Solid, nothing as Clear).
That is what lifted the median from 57 to 96, because the canopy underside
is most of the frame.

The last row is the closest match yet. Two findings behind it: raising the
lights into the canopy REGRESSED the p90 (86.3 vs 168.7) because the falloff
cost light at the camera, so the low rig was restored; and every earlier
exposure change had been a silent no-op because the project's `balanced`
preset overrides the authored fields in `effective_values()` - with
`preset: custom` the exposure finally applied. The remaining difference is
in distribution, not level: the reference has more mid-tones (median 88 vs
57) while ours has hotter highlights (p90 218 vs 193), i.e. a contrast
difference that is art direction, best judged in the interactive viewport.

The mean and p90 are now in the reference's range; the median stays low
because most of the frame is still shadowed canopy. Further parity is
art-direction work, best done in the interactive viewport.

## The original-scene adapter (current approach)

The earlier glTF translation approximated the scene; the requirement is the
original `.blend` itself. CUBES renders PBR maps while Blender renders shader
node graphs, so the adapter is built around **evaluating the original in
Blender and transferring its appearance**:

```
original .blend (read-only, from the preserved ZIP)
  -> blender_scene_report.py     deep structure report: collections, objects,
                                 materials and node types, images and colour
                                 spaces, world, camera, lights
  -> blender_bake_materials.py   CPU-Cycles bakes of each material's appearance
                                 into base colour / roughness / normal maps
                                 (resumable; the GPU is never used)
  -> blender_export_gltf.py      evaluated geometry, hierarchy and transforms
  -> translate_gltf_scene.py --baked-dir   preserves the node hierarchy and
                                 maps the baked maps onto the materials
  -> vela render / inspect-project
```

Verified so far:

- The deep report of the original: 53 materials (Principled BSDF with image,
  normal-map, mapping, attribute, vertex-colour, hue and mix nodes), 127
  images (87 Non-Color), a sky-texture world, Camera1 (25 mm) and two suns.
- The original scene rendered by Blender itself as the visual reference:
  `docs/reference/blender_reference.png` (Cycles CPU, 480x270, 16 samples) -
  a sunlit clearing with a stream, rocks, ferns and tall pines.
- The bake stage is proven end to end on two materials; a full attempt
  produced partial maps before its two-hour limit. The current resumable pass
  uses one sample and hides non-target geometry while baking (restoring every
  object's prior render visibility afterward). A missing-map retry wrote
  `tree_roots_01-normal.png` successfully in 56 seconds. Completion of all
  materials is still pending; `--baked-dir` support exists but has not yet
  been applied to a completed scene.
- Hierarchy preserved: 286 entities, 285 parented, three roots.

Still to do: the world sky and original lighting reproduced in CUBES, a
completed bake applied to the whole scene, and the side-by-side comparison
against the Blender reference.

Attempted this far (recorded so it is not repeated blindly): the world sky
is the scene's `evening_road_01_puresky_8k.exr` (already converted to
`assets/textures/evening_road_sky.png`), and the camera converted by hand
(position (23.155, 0.922, 47.56), target (13.3, 2.2, 46.2), 44.1 degree
vertical FOV) renders a nearby rock face instead of the reference clearing -
the hand conversion is the suspect. The exporter now requests the camera (`export_cameras=True`) and the
translator reads that node so Blender does the axis conversion; a new export
and camera-view verification are still pending.

## Known limits
- Modifiers are not applied on export (memory safety).
- Morph targets and animations are not carried by the scene translation.
- The CUBES tracer is pathologically slow on this scene; the performance
  audit tracks it.

## Framing investigation (recorded so it is not repeated)

- The 140 tree instances cluster at centroid (105.1, 0.2, 96.7), rms spread
  34.6 / 1.0 / 18.3; the densest 20 m neighbourhood is at (115.7, 0.0, 101.5)
  with 129 trees.
- The scene's own Blender camera is `Camera1` at (23.16, -47.56, 0.92)
  (Z-up), 25 mm on a 36 mm sensor - converted: (23.16, 0.92, 47.56),
  ~44 degree vertical FOV.
- Exterior vantages are readable but distant; interior vantages are
  dominated by near foliage cards at 1 spp. A vertical ray query at the
  centroid finds no surface (the stand is sparse at any exact point).
- Conclusion: choosing the showcase shot needs the interactive viewport.
  That is GPU-dependent and GPU permission is suspended, so the current
  framing is the readable exterior one.

## The "near foliage card" was the fog volume (fixed)

A world-AABB scan of every primitive found the largest object by far: a
`fog` mesh spanning 208.8 m around the whole scene (AABB +/-104 x 14.6 m).
CUBES supports alpha cutout but not blended transparency, so the demo's fog
volume drew as an opaque noisy wall from anywhere inside the scene - that is
what filled half of every interior capture. `translate_gltf_scene.py` now
takes `--skip` (default `fog`) and leaves it out; CUBES' own height fog in the
environment takes its place.

The sky was also converted: the scene's 8K EXR cannot be decoded by CUBES,
so `tools/blender_sky_to_png.py` saves it as a 4096x2048 equirect PNG, used
through the new `--sky-hdri` option.

Even with the fog gone, the brighter sun/ambient/exposure and the HDRI sky,
the interior capture stays dark at 1-2 spp: the remaining gap is shading
parity (multi-bounce GI, denoised high-sample renders), not a missing knob.

Further attempts, all inspected and all dark (recorded so they are not
repeated): 8 spp at the densest neighbourhood (260 s), and a 4 spp view from
the sunlit south-east edge with the sun behind the camera. A material sanity
check confirmed the translation binds the real diffuse maps as base colour
(`pine_cover_01_diffuse.png`, `dead_tree_tiled_diff.png`, ...), so the
darkness is the scene's own shading under a single translated sun - the
showcase's look depends on engine-specific lighting that one directional
light plus ambient does not reproduce.

Eliminated one by one (each tested, none the cause): exposure (1.4, 1.8),
sun intensity (2.4, 5.0, 8.0), ambient (0.35, 0.7, 1.0), the HDRI sky, the
fog volume, cutout foliage casting shadows (now off, mirroring CUBES' own
forest convention), and material metallic (0 everywhere) or texture
binding. The remaining explanation: Godot's demo look relies on its full
lighting stack (SDFGI, SSIL, SSAO), which a single sun cannot reproduce -
faithful visual parity is a project of its own, best judged in the
interactive viewport once GPU permission returns.

Two further fixes came out of this even though the capture is still dark:

- The offline tracer's hemisphere sampling ignored the HDRI (only the
  background used it), so a scene's real sky lit nothing. Ambient rays now
  sample the HDRI when the scene has one (test: a bright HDRI raises the
  mean radiance over a black one). The interior is still dark because most
  rays are occluded by the canopy - that is physical.
- `render-scene --gi-samples N` exposes the hemisphere sample count
  (default 4) for cheaper or deeper GI; 12 samples still left the interior
  dark, which is further evidence the occlusion, not the sampling, is the
  limit.
