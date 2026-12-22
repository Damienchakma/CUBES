# Asset conversion pipeline

How a foreign 3D source becomes a CUBES scene. Built and used on the Poly
Haven Pine Forest download; reusable for any glTF-expressible source.

## The stages

```
SOURCE (blend / gltf / glb / fbx / obj)
  -> FORMAT DETECTION        file magic + extension (vela-assets validation)
  -> DEPENDENCY INSPECTION   textures, buffers, external libraries
  -> EXTRACTION / EXPORT     Blender headless export (tools/blender_export_gltf.py)
  -> SANITIZE                drop unsupported required extensions (tools/sanitize_gltf.py)
  -> IMPORT                  vela import: validates, checksums, copies dependencies
  -> SCENE TRANSLATION       tools/translate_gltf_scene.py: nodes -> CUBES entities
  -> VALIDATION              vela inspect-project, CPU render, visual inspection
```

## Stage notes

**Format detection / dependency inspection.** The Pine Forest ZIP holds one
Blender file and 98 textures; Blender is the only tool that can read the
`.blend`, so it is the extraction stage.

**Export** (`tools/blender_export_gltf.py`, run inside Blender):

```
blender --background scene.blend --python tools/blender_export_gltf.py -- --report
blender --background scene.blend --python tools/blender_export_gltf.py -- --export out/scene.gltf
```

`--report` prints objects, meshes, materials and images without writing
anything. The export is `GLTF_SEPARATE` (JSON + .bin + texture files) and
does **not** apply modifiers - applying a subdivision modifier to a multi
million-polygon scene could exhaust memory.

**Sanitize.** Blender exports `KHR_texture_transform` as a *required*
extension even when every texture uses the default mapping; the CUBES
importer then rejects the whole file. `tools/sanitize_gltf.py` removes it
(and its per-texture blocks), keeping the default 0..1 mapping.

**Import.** `vela import <project> <file.gltf>` validates the source,
writes the `.import` sidecar and copies the buffer and image files with
their relative URIs preserved, so the glTF resolves inside the project.

**Scene translation** (`tools/translate_gltf_scene.py`). Walks the glTF
scene graph depth-first exactly like the CUBES importer (so
`<gltf>#<primitive index>` asset keys match), composes world matrices,
decomposes them into transform/rotation/scale, translates PBR materials
(base colour, metallic, roughness, alpha mask and the diffuse/normal/
ORM/AO maps), adds a camera framing the bounds and an atmosphere
environment, and writes a `.velascene`.

## Known limits

- Modifiers in the source are not applied (deliberate; see above).
- Morph targets and animations are not carried by the scene translation.
- Two-sided materials and texture transforms are dropped with the
  extension.
- The CUBES material model has no separate specular/ior, so
  `KHR_materials_specular` / `KHR_materials_ior` are ignored (documented,
  not silently pretended to be equal).
