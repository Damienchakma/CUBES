# Implementation roadmap

Dependency-ordered. Status is evidence-labelled; detail lives in
`ENGINE_STATUS.md`, `RENDERING_STATUS.md`, `OVERNIGHT_PROGRESS.md`.

## Level 1 — Engine foundation: mostly in place

Scene/ECS, undo/redo, serialisation, editor/runtime separation, command
registry, persistent preferences, hardware probe. Remaining: prefabs,
async/streamed asset loading, resource-lifetime hardening for very large
scenes.

## Level 2 — Shared world/rendering: in place, verification debt

Shared scene format drives editor and runtime identically (vegetation
thinning, fog, physics bridge proved shared). Debt: editor launch
verification of MSAA + redesign; flicker-in-motion judgement.

## Level 3 — World Lab: foundations landed, workflow next

Done: deterministic generator, per-entity parameters, sculpt brush
(raise/lower/smooth, one undo per stroke), seeded rock scatter, particle
emitters, water volumes + reflective pond rendering, artistic presets.
Next: vegetation scatter beyond rocks (needs original vegetation meshes,
not the forest's), terrain material painting (height/slope layers beyond
the CPU renderer's bands), erosion-style passes over delta grids, chunked
terrain LOD for >1 km worlds, river paths as first-class objects.

## Level 4 — Render Lab: real-time path complete-ish, offline path started

Real-time: CSM, IBL, SSAO, SSR water, leaf translucency, MSAA, fog —
GPU-verified in pieces (see RENDERING_STATUS). Offline: progressive CPU
heightfield renderer (`vela-scene::offline`) with CLI and editor proof
renders. Next: render queue/gallery surfaces in the editor, higher
fidelity CPU materials (strata/snow/water reflection of terrain, not just
sky), supersampling, and preset-driven colour grading beyond exposure.

## Level 5 — Game engine systems: uneven

- Physics: solver + shared editor/runtime bridge done; character
  controller done; queries exist in the physics crate.
- Animation: transform keyframes + timeline done; skeletal import,
  blending and state machines not implemented.
- Audio: `vela-audio` (WAV decode, mixer, spatial voices, cpal) in
  runtime and editor Play; no mp3/ogg, no buses/mixer UI, unlistened.
- Gameplay: Lua sandbox + bridge done; editor Play runs scripts;
  `set_visible`/`destroy`/`play_sound` added. Runtime UI (in-world UI
  authoring) still missing.
- Packaging: CLI `export` produces a playable copy (project + runtime).
  Store/installer flow not audited this session.

## Level 6 — AI Studio: tools exist, workflow incomplete

MCP server is sandboxed (workspace-scoped paths, read caps) with
inspection tools plus `vela_create_entity`, `vela_generate_terrain`,
`vela_scatter_rocks`, `vela_apply_preset` (all dry-run capable where they
mutate). Editor and CLI do not yet share one command layer with MCP —
terrain generation exists in three parallel paths (editor command, MCP
tool, Python showcase generator) over one placement definition. Next:
shared operation layer, undo support for MCP mutations, screenshot and
run-validation tools (need attended GPU).
