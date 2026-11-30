# CUBES editor reconstruction — persistent progress

This document is the durable handoff for the editor reconstruction. Work is subsystem by subsystem.
A subsystem is only **Complete** when its real workflow has been exercised, not merely compiled.

## Direction and constraints

- Godot 4.7.2-stable (commit `ed1daf0bf001b61586d9930840f2f1394092c079`) is the functional and UX
  reference. Its source checkout lives outside this repository at
  `C:\Users\damie\ReferenceEngines\Godot\godot-source`.
- CUBES stays an original native Rust engine: winit + wgpu + egui, `vela-*` crates,
  `project.vela.json`, `*.velascene`, `vela://` resources, `vela_*` MCP tools, sandboxing and
  atomic writes. Existing projects and preferences must keep loading with safe defaults.
- Godot's MIT licence permits reuse, modification and translation subject to notice preservation.
  The implementation policy is now to inspect actual source files, verify each file's licence and
  dependencies, and choose direct C++ reuse, C++/Rust FFI, or Rust translation per subsystem based
  on engineering merit. The fastest maintainable path is preferred over artificial reinvention.
- Assets, fonts, icons and themes are audited separately; never assume they share Godot's MIT
  licence. Every reused, modified or translated upstream item is recorded in
  [UPSTREAM_CODE_TRACKING.md](UPSTREAM_CODE_TRACKING.md) with attribution and required notices.
- Every tool must have a real underlying system. No decorative buttons or synthetic capabilities.

## Required state vocabulary

`Not researched` → `Researched` → `Architecture designed` → `Implemented` → `Integrated` →
`Tested` → `Complete`. See [RECONSTRUCTION_FEATURE_MATRIX.md](RECONSTRUCTION_FEATURE_MATRIX.md).

## Current baseline (2026-11-28)

- Local commits after `6079e9f`: `29a62b7` (command registry/palette/fixed docks), `5921f40`
  (Godot-familiar scene-tree interactions), `c953737` (original vector icons), `8aee643`
  (descriptor-driven inspector), `82eba1f` (multi-node editing/gizmos), `cc57712` (viewport origin
  and presentation-mode fix). Nothing has been pushed.
- Last full validation: `cargo fmt --all -- --check`, `cargo check --workspace --all-targets`,
  `cargo test --workspace --no-fail-fast` (141 tests), `cargo clippy --workspace --all-targets --
  -D warnings`, `git diff --check`, and local Markdown links all pass.
- Live Windows check: the viewport renders inside its egui rectangle after the wgpu origin fix;
  the menu strip and toolbar no longer overlap.

## Session log

### 2026-11-28 — audit phase

- Launched two read-only audits: (1) CUBES editor subsystem-by-subsystem implementation status,
  (2) Godot 4.7.2 source architecture for editor shell/docking, scene tree, inspector, filesystem,
  bottom docks, plus licence/third-party audit and reuse-path recommendations.
- Created this progress document and the state-based feature matrix.
- Updated the implementation policy to allow verified Godot source reuse, FFI or Rust translation
  with per-file attribution (`5df99fe`).
- CUBES audit returned. It identified four architecture blockers: parallel selection state,
  closed component enum, full-scene undo snapshots, and no render overlay hook. The matrix was
  updated with exact evidence and honest states. No row is Complete from this session.
- Godot source/licence audit returned. Root `LICENSE.txt` and `COPYRIGHT.txt` confirm MIT/Expat for
  studied editor C++; SVG icons are MIT, but bundled fonts are OFL-1.1/Apache-2.0 and third-party C
  libraries have their own licences. Full notice text is in
  [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md); per-subsystem reuse decisions are in
  [UPSTREAM_CODE_TRACKING.md](UPSTREAM_CODE_TRACKING.md). Direct C++ reuse and FFI were rejected on
  dependency/ABI grounds; Rust translation of state machines, schemas and algorithms is the chosen
  path for editor subsystems.
- Implemented the first editor-core slice: property modified/revert now act on all selected nodes,
  and `locked` blocks picking, inspector/gizmo/component edits while remaining toggleable. Tests
  added; full suite passes at 143 tests.

### 2026-11-28 — workflow fixes

- Fixed glTF/GLB texture resolution (texture index was being used as an image index), with a
  regression test where the indices differ.
- Added Godot-style viewport navigation: right-drag orbit, middle-drag pan, wheel zoom, and
  right-drag + W/A/S/D/Q/E with Shift for speed. Transform shortcuts yield while navigating.
- Full suite passes at 144 tests.

### 2026-11-29 — camera navigation and FileSystem resource model

- **Camera navigation fixed and matched to Godot.** Right-drag orbit was dead code (it was gated on
  a left-button drag flag), wheel-up zoomed out, middle-drag panned in world axes, and the fly keys
  only worked while the right button was held. Now: right-drag orbits, middle-drag pans along the
  camera axes, wheel-up zooms in, and hovering the viewport is enough to fly with W/A/S/D/Q/E
  (Shift is faster). W/E/R tool shortcuts yield while the pointer is over the viewport, matching
  Godot's viewport key priority. A right-handed camera basis (`forward`/`right`/`up`) is unit
  tested, and navigation drags that leave the viewport keep working.
- **FileSystem/asset resource model implemented as a Rust translation of Godot's design**
  (`crates/vela-assets/src/filesystem.rs`): stable `uid://` identifiers derived from the path,
  Godot-style `.import` sidecars (`[remap]`/`[deps]`/`[params]`), a directory cache persisted to
  `.vela/filesystem_cache.json`, checksum/mtime diffing that reuses unchanged files, and real
  dependency tracking — GLB and glTF containers report their external buffers and textures, and
  JSON project files report the assets they mention.
- **FileSystem dock rebuilt** on that database: folder tree with expand/collapse, filter, file
  count, dependency counts, import status, `Rescan` (Ctrl+R), and double-click to add a model to
  the scene. Imports refresh the database automatically.
- Full suite passes at 153 tests; fmt, workspace check and Clippy `-D warnings` are clean.

### 2026-11-29 — Output and Profiler docks

- Output dock now has UTC timestamps, Info/Warning/Error filters with counts, full-text search, a
  Clear button, run-length coalescing of identical consecutive messages and a 10,000-line cap.
- Profiler has a fixed 240-sample frame-time history rendered as a graph with average/peak values.
- Added Ctrl+1/2/3 shortcuts for Assets/Console/Profiler tabs; verified live on Windows: Ctrl+2
  showed the filtered/timestamped Output, Ctrl+3 showed the frame-time graph and counters.
- Full suite passes at 155 tests.

### 2026-11-29 — multi-primitive glTF import

- `vela-renderer` now imports every mesh primitive with its node world transform baked in, its own
  PBR material and base-colour texture. `path#index` keys address individual primitives; the editor
  and runtime both resolve them, so one dropped model becomes one entity per primitive.
- `.gltf` imports copy external buffers/images into the project, with traversal validation. A test
  that previously exposed the missing dependencies now covers multi-primitive instancing too.

### 2026-11-29 — scene opening and 3D overlay pass

- Double-clicking a scene in the FileSystem dock now loads it; unsaved changes block the switch
  instead of being discarded.
- Added a dedicated wgpu line pipeline and overlay vertex buffer to `SceneRenderer`. The editor
  uploads a world-space bounding box for every selected node, drawn after the scene with depth
  testing and no depth writes. Live verification on Windows: selecting Ground drew the cyan outline
  and increased draw calls from 4 to 5.

### 2026-11-29 — typed property descriptors

- `properties.rs` now owns typed `PropertyValue` get/set/default/validate hooks for all 37 keys.
  `state.rs` modified/revert delegate to them, deleting the duplicated per-component matches.
  Asset path fields reject absolute and `..` paths inline.
- Full suite passes at 163 tests.

### 2026-11-29 — selection FPS investigation

- A reported 180 → 48 FPS drop on selection was reproduced in the **debug** build (61 MB binary,
  unoptimized egui/inspector code). The **release** build stays at 180 FPS / 5.56 ms with Player
  Cube selected and the overlay visible: UI 0.28 ms, 3D render 0.09 ms, overlay 0.00 ms after
  caching, 5 draw calls. This was not a renderer regression.
- The overlay now skips the GPU upload when the line set is unchanged, and the profiler shows the
  per-frame CPU breakdown so this can be diagnosed without guesswork.
- The installed Start-menu shortcut was updated from the 11/27 build to the current optimized
  release so the normal launch path gets the fast binary.

### 2026-11-29 — photorealistic asset support

- Imported and rendered a GLB-style forest asset with base colour, normal, packed ORM, AO and
  emissive maps. Live capture confirmed the colour texture renders, glTF metallic (0.20) and
  roughness (0.80) factors reach the inspector, the shader compiles and the editor stays at 180 FPS.
- Material bind group now carries all five maps with neutral defaults; colour maps are sRGB, data
  maps linear, and every upload has a full mip chain.

### 2026-11-29 — Unity forest asset import

- The downloaded "Forest Scene.zip" was a Unity project, not a glTF file. Blender converted five
  FBX rock/bush models to GLB; the forest ground albedo/normal and a tiled ground mesh were used
  directly. A CUBES project at `forest-walk` now contains 156 entities (procedural conifers,
  converted rocks/bushes, textured ground, first-person camera).
- Live runtime check: 59 FPS, 154 instances, 60,893 triangles, real ground texture visible, and
  holding W moved the camera through the forest — first-person walking works.
- Fixed two real gaps found during this work: authored PNG material paths were never uploaded to
  the GPU, and GLB import cleared authored texture paths when the GLB had no embedded maps.

### 2026-11-29 — forest tree rendering fix

- Audited the conifer atlas: 1024x1024, 4x2 cells of 256x512, trees upright with transparent side
  padding (silhouettes occupy roughly 0.23-0.77 of each cell). Generated a diagnostic grid image.
- **Root cause**: Blender's glTF exporter flips V. Cards were assigned Blender UVs as if they were
  glTF UVs, so the bottom sampled v=0.5 (the row boundary) and the top v=1.0 — the wrong atlas row,
  upside down. Secondary causes: Z-up geometry, giant prefab scales and non-unit rotation
  quaternions in the generated scene.
- Added `foliage.rs` with tested atlas-cell, card-UV and vertical-billboard math; a 0.006 UV inset;
  an eight-tree diagnostic scene with a `--debug` atlas-cell-boundary mode; a double-sided cutout
  pipeline; adjustable alpha threshold; and alpha-coverage-preserving mipmaps.
- Visual verification: the eight-tree diagnostic renders eight upright, distinct conifers; the
  rebuilt forest renders recognizable trees from two viewpoints after walking forward, with no
  streaks. Runtime ~59 FPS, 674 entities.
- Full suite: 167 tests, fmt/check/Clippy/links clean.

### 2026-11-29 — full Nature Forest environment reconstruction

- Full source audit: 491 source files (3 scenes, 49 prefabs, 96 materials, 23 FBX, 5 OBJ, 47 PNG,
  69 TGA, 53 TIF, 17 PSD), 2 TerrainData assets, 4 terrain layers, 1 splatmap.
- Solved the tree-instance extraction with UnityPy `read_typetree()`: TerrainData exposes
  **9,986 tree instances** across 4 prototypes plus **209,686 grass/detail objects** across 717
  nonempty detail patches. All original tree positions/rotations/scales are imported.
- Reusable importer `tools/forest/import_unity_environment.py` writes a portable 35,808-entity
  CUBES scene with a JSON import report (`import_report.json`).
- Terrain: original 1000x1000 m, 513x513 heightmap, full elevation range; ground texture/normal from
  the pack. Fixed terrain winding (triangles faced down and were culled) and the Blender Y->-Z flip.
- Runtime: camera entity cached, authored textures loaded once, camera-relative culling and a
  16-bit heightmap for terrain-following collision. Measured ~59 FPS on RTX 3060 Ti with 2,567
  visible instances and 74,024 triangles.
- Visual verification: original spawn viewpoint and after walking 2.5 s forward — dense upright
  conifers spanning the full landscape, ground visible, camera stays above hills.
- Unsupported: post-processing Volume, ReflectionProbe, SpeedTree wind, splatmap blending (single
  ground texture). No water exists in the source scene.
- Final comparison captures are in `docs/screenshots/nature-forest-cubes.png` (spawn) and
  `nature-forest-cubes-walked.png` (after walking); the earlier approximation is kept as
  `forest-previous-approximation.png`. Reconstruction report: `import_report.json` in the project
  directory. Measured ~59 FPS on RTX 3060 Ti / Ryzen 5 5600; 8 draw calls, ~73k visible triangles,
  ~2,568 visible instances after culling from 35,808 authored entities.

### 2026-11-29 — visual fidelity restoration

- Terrain disappearance root cause: camera-relative culling used entity translation, so the 1 km
  terrain (origin-centred) vanished once the player walked away. Culling now uses the mesh's real
  bounding sphere and terrain is always submitted. Fixed the terrain winding (triangles faced down).
- Restored original terrain appearance with GPU splatmap blending: Bark, Forest Ground, Grass and
  Mud layers plus the original 512x512 splatmap; corrected Unity channel-to-layer mapping.
- Restored grass density from 209,686 original detail objects to 104,553 cards (1:2), fixed patch
  normalization that had scattered grass up to 31 km outside the terrain, and placed spawn at the
  original Unity camera position (934.12, 25.35, 185.61) where the original grass is dense.
- Performance: spatial entity grid, one-time mesh/material loads, cached physics bodies and clear
  colour, distance grass LOD. Measured ~56 FPS at the dense original spawn on RTX 3060 Ti with
  1,840 visible instances / 47k triangles; earlier sparse viewpoints held ~59 FPS.
- Visual verification captures: `docs/screenshots/nature-forest-fidelity.png` and
  `nature-forest-fidelity-walk.png`.

### 2026-11-30 — one-click forest playback

- The rendered Nature Forest project was moved from temp storage to a permanent
  `projects/Nature Forest` directory with the complete asset set (~142 MB).
- Added `Play Nature Forest.bat`, `Edit Nature Forest.bat` and `Play In Editor.bat`. The Start-menu
  shortcut now launches the forest directly. The editor accepts `--play` to open a project and
  enter play mode immediately.
- Verified the Play launcher opens "Nature Forest - CUBES" runtime window from the permanent path.

## Next action

1. Replace full-scene undo snapshots with typed transactions shared by scene edits, inspector edits,
   gizmo drags and MCP mutations.
3. Add a minimal 3D overlay pass so selection outlines, collider/nav/skeleton debug and 3D gizmos
   have a real render hook instead of 2D strokes.
4. Finish the resource model: run real importers (texture/model import steps), write `.import`
   sidecars on import, open scenes from the FileSystem dock and drag assets into the viewport.

## Validation checklist for every subsystem

- [ ] Research notes cite Godot source paths and licence status.
- [ ] CUBES audit cites current files/functions and gaps.
- [ ] Architecture written in CUBES terms (ownership, crates, formats).
- [ ] Implementation uses real data and real workflows.
- [ ] Automated tests cover state transitions and failure cases.
- [ ] Live editor workflow exercised on Windows; result recorded honestly.
- [ ] Documentation and matrix updated in the same commit.
