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
| Visual capture | **Incomplete** - the CPU render of the 2.8 M-polygon scene exceeded 74 min / 8.15 GB and was stopped for PC safety; a 160x90 direct-only attempt is still running |
| Faithfulness to the showcase | Not yet verified visually |

## Known limits

- Modifiers are not applied on export (memory safety).
- Morph targets and animations are not carried by the scene translation.
- The CUBES tracer is pathologically slow on this scene; the performance
  audit tracks it.
