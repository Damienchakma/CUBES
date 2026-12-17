# CUBES repository digest

Recorded 2026-12-17 at HEAD `52a4ef6` (+ later commits). This is a map, not a
claim of complete coverage; deeper per-area detail is in
`docs/audit/{CODEBASE,RENDERER,HARDWARE}.md` and the 140-row
`docs/product/CURRENT_CAPABILITY_AUDIT.md`.

## Workspace

- `crates/vela-core` - ids, project manifest (`project.vela.json`,
  RenderSettings incl. view/foliage/shadow distance), preferences, input map.
- `crates/vela-scene` - live scene model (fat-enum components), terrain
  heightfield + deltas, environment presets, intent layer, JSON persistence,
  offline renderer (landscape + full scene).
- `crates/vela-renderer` - wgpu renderer (PBR, CSM, IBL, SSAO, SSR, fog, sky,
  water, bloom, post dither), culling/spatial helpers, glTF importers,
  offline `ProjectMeshProvider`.
- `crates/vela-physics` - fixed-step solver, world-transform bridge,
  capsule character controller.
- `crates/vela-scripting` - sandboxed Lua with engine bindings.
- `crates/vela-audio`, `vela-input`, `vela-assets`, `vela-platform` -
  mixer, action maps, importers, windowing/backends.
- `crates/vela-mcp`, `vela-cli` - MCP server and `cubes` CLI over the intent
  layer.
- `crates/vela-ecs` - DEAD (zero dependents); do not build on it.
- `apps/vela-editor` - egui editor: `app.rs` shell/GPU host, `ui.rs` panels
  and windows, `state.rs` editor state/commands/render queue, `commands.rs`
  registry, `properties.rs` inspector, `design.rs` tokens, `cull.rs`
  viewport index, `hierarchy.rs`.
- `apps/vela-runtime` - winit + wgpu runtime (play, Lua, physics, HUD,
  benchmark/screenshot modes).
- `tools/` - deterministic world generators, packaging, checkers.
- `projects/` - Dark Fantasy Village, Emerald Horizons (V7 forest), Coastal
  Island, Canyon, Alpine.

## Key data flow

Editor UI (`ui::show`) mutates `EditorState` (scene + preferences +
undo) -> `app.rs` draws the scene through `vela-renderer` -> scene saved
atomically as `*.velascene` -> runtime loads the same JSON -> physics /
scripting / renderer consume components.

## Build and run

- `cargo test -p vela-editor` etc. per crate; `cargo build -p vela-runtime`.
- Editor: `target\debug\vela-editor.exe --project "projects\Emerald Horizons"`.
- Runtime capture: `vela-runtime.exe "<project>" --benchmark-hidden
  --benchmark-frames 3 --screenshot out.png --animation-time 5`.
- Packaging: `tools/package_submission.py` (deterministic zip).

## Known dead / duplicate systems

- `vela-ecs` (dead), two offline renderers (terrain-only vs full scene -
  Render Lab UI still uses the terrain-only one), CLI sibling-runtime export
  vs the packaging zip.
