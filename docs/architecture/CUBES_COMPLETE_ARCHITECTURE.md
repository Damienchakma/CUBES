# CUBES complete architecture

Status: 2026-12-16. Deeper per-area detail lives in `docs/audit/CODEBASE.md`,
`docs/audit/RENDERER.md`, `docs/audit/HARDWARE.md` and the 140-row
`docs/product/CURRENT_CAPABILITY_AUDIT.md`; this page is the map that ties
them together. Preserve: `project.vela.json`, `*.velascene`, `vela://`,
`vela_*` MCP conventions.

## Workspace and crate graph

- `vela-core` - ids, math/serialization basics, project manifest
  (`RenderSettings` incl. shadows, exposure, `view_distance`,
  `foliage_distance`), editor preferences, input map types.
- `vela-scene` - the live scene model: `Scene`, `Entity`, 11 fat-enum
  `Component` kinds (Transform, Mesh, Material, Camera, Light, Terrain
  paint, Script, Audio, Physics/Collider, Animation, Environment/water),
  terrain heightfield (`terrain.rs`), environment presets
  (`environment.rs`), intent layer (`intent.rs`), JSON (de)serialization.
- `vela-renderer` - wgpu renderer: scene pass (PBR GGX, IBL, CSM shadows,
  SSAO, SSR, fog, sky atmosphere, water, post dither/tonemap/bloom), CPU
  culling/spatial helpers (`culling.rs`), offline snapshot/BVH renderer.
- `vela-physics` - fixed-step impulse solver, world-transform bridge,
  capsule character controller.
- `vela-scripting` - sandboxed Lua (mlua), per-script isolation and budgets.
- `vela-audio` - mixer/voices; `vela-input` - action maps;
  `vela-assets` - importers (glTF real, OBJ/FBX classify-then-refuse);
  `vela-platform` - windowing/backends.
- `vela-mcp` - MCP server exposing the intent/operation layer;
  `vela-cli` - `cubes` CLI (inspect, render-scene, agent-guide, export...).
- `vela-ecs` - **dead**: workspace member, zero dependents. Do not build
  new systems on it; the live model is `vela-scene`.
- `apps/vela-editor` - egui editor (app.rs shell/renderer host, ui.rs
  panels and windows, state.rs editor state + commands, commands.rs
  registry/executor, properties.rs inspector registry, design.rs tokens,
  cull.rs viewport spatial index, hierarchy.rs).
- `apps/vela-runtime` - winit + wgpu game runtime (scene playback, Lua,
  physics, HUD, benchmark/screenshot modes).

## Execution flow (editor)

`main.rs` parses `--project`, builds winit window + wgpu surface, creates
`EditorApp`. Each frame: `app.rs` runs `egui_context.run_ui(raw_input,
|root| ui::show(root, state))` for the UI, then renders the 3D viewport
through the renderer and composites egui on top. UI actions mutate
`EditorState` (scene + preferences + undo history); the renderer reads the
scene every frame through its host cache.

## Lifecycles

- **Scene**: `vela_scene::Scene` entities/components -> editor edits
  (checkpoint/undo) -> serialized atomically to `*.velascene` -> runtime
  loads the same file -> renderer/physics/scripting consume components.
- **Asset**: `vela-assets` importer -> mesh/material uploaded by the host ->
  instance list -> editor cache or runtime grid.
- **Rendering**: host culls instances (distance cone + spatial grid) ->
  renderer `prepare` (uniforms, lights, shadow cascades) -> passes ->
  post -> surface.
- **Terrain**: heightfield generated/painted in `vela-scene` -> renderer
  terrain params -> offline renderer mirrors the same edges.
- **Physics**: scene components -> world-transform bridge -> fixed-step
  solver -> write-back through parent inverse.
- **Scripting**: project scripts -> Lua sandbox -> `vela.*` bindings ->
  scene mutation/HUD.
- **AI/MCP/CLI**: `vela-mcp`/`vela-cli` operations -> the same intent layer
  (`vela-scene/src/intent.rs`) -> scene -> persisted project.
- **Persistence**: project manifest + scene JSON + preferences JSON
  (window geometry, dock layout).

## Weaknesses and gaps (see capability matrix)

- No skeletal animation/skinning at all; animation is one active transform
  clip.
- No LOD meshes; draw distance is a hard cutoff (now configurable).
- Render Lab UI queues the terrain-only offline path while the full-scene
  renderer is CLI-only.
- `vela-ecs` dead code; two offline renderers; OBJ/FBX unsupported.
- Terrain has painting/sculpt but no chunking, splines, biomes or
  scatter-with-deltas.
- Editor Settings window idle-growth quirk in egui's `Resize` bookkeeping
  (measured 4 pt/frame to the cap; drag works).
