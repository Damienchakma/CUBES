# Unreal asset compatibility

Status: **Missing** for Unreal-native files; the documented route below is a
design, not an implementation. Nothing in this repository reads `.uasset`
or `.umap`.

## What the Pine Forest download actually is

The exact ZIP the user supplied (`pine_forest.zip`, sha256 `9d08c488...`)
contains `polyhaven_pine_fir_forest.blend` and 98 textures - a **Blender**
scene, not an Unreal project. The Poly Haven site does offer Unreal-format
downloads of its scenes; this download is not one, so no Unreal adapter is
needed for this source. The Blender route is documented in
`ASSET_CONVERSION_PIPELINE.md`.

## Why CUBES cannot read Unreal assets directly

`.uasset`/`.umap` are Unreal's proprietary binary packages: versioned
serialization with engine-version-specific layouts, cooked or editor-only
variants, and material graphs represented as node bytecode. Reading them
requires Unreal's own code (large, C++, per-version) - out of scope, and
never something to imitate by renaming files.

## Reusable adapter design (for Unreal-origin content)

```
.uasset / .umap
  -> FORMAT DETECTION      magic 0x9E2A83C1 (Unreal package) -> Unreal origin
  -> EXPORT VIA UNREAL     Unreal Editor's own export (glTF / FBX / OBJ)
  -> PIPELINE              the same sanitize -> import -> translate stages
```

The practical, licence-clean bridge is to let Unreal export its own content
(its glTF/FBX exporters are part of the engine), then feed that into the
CUBES pipeline - never parse or convert proprietary packages ourselves.

## What a future adapter would support

- Detection of Unreal-origin files and a clear diagnostic ("export it from
  Unreal as glTF/FBX first").
- Mesh, texture and material translation from Unreal's **exported** glTF/
  FBX (the existing glTF/FBX importers already cover the formats).
- A material translation table (base colour, metallic/roughness, normal,
  AO, emissive, alpha mask) with documented approximations for specular/
  ior/clear-coat graphs.
- A conversion report per asset: what was translated, approximated or
  dropped.

## Honest status labels

| Piece | Status |
|---|---|
| Unreal package reader | Missing (by design - use Unreal's exporter) |
| Exported glTF/FBX ingestion | Implemented (CUBES importers) |
| Scene translation | Implemented for glTF (`tools/translate_gltf_scene.py`) |
| Material approximation table | Partial (base colour/metallic/roughness/normal/AO/emissive/alpha) |
