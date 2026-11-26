# CUBES product assessment

This assessment reflects the current Windows-verified tree on 2026-11-26. It intentionally separates
working foundations from incomplete product features.

## What exists now

- A native Rust application stack: winit, wgpu 30, egui, standalone runtime, CLI, Lua, assets,
  compact ECS, sandboxed MCP, and a repeatable GPU benchmark.
- A serializable scene/project model with hierarchy, camera controller modes, scene-owned world
  environment, legacy fallbacks, and atomic writes.
- A real 3D editor with object picking, transform gizmos, undo/redo, an environment inspector,
  asset workflow, profiler, and play-mode separation.
- A renderer with procedural sky/environment, analytic ambient, directional lighting, one filtered
  directional shadow map, instanced meshes, glTF geometry, and base-colour textures.
- A reusable input layer with named actions, serializable bindings, canonical keyboard names,
  conflict-aware validation/rebinding, aggregate edge/held state, radial deadzones, and
  keyboard/mouse/gamepad state.
- A first-person runtime controller with camera-relative movement, mouse/gamepad look, sprint, and
  cursor lifecycle.
- Automated coverage across core formats, input, scenes, renderer, editor state, runtime controller,
  scripting, assets, ECS, platform policy, and MCP stdio integration.

## Strongest foundations

1. **Stable compatibility boundary.** Existing Vela project/scene files, MCP resource/tool names,
   and crate names remain valid. New fields are defaulted instead of forced through a migration.
2. **Testable state separation.** Project, scene, input, editor state, renderer context, and camera
   controller logic can be exercised without requiring a window for every assertion.
3. **Real graphics path.** The current renderer runs through wgpu/Vulkan and exercises environment,
   scene, and shadow passes on a discrete GPU.
4. **Honest platform boundary.** Windows is the current verified platform; the old Pi result is
   clearly labelled historical rather than presented as a current benchmark.

## Largest product gaps

- No character capsule, gravity, camera collision, or general rigid-body contacts.
- No editor input-map/rebinding UI or per-user binding overrides.
- No stable script-facing transform/input/time/world API.
- No animation workspace, skeletal rendering, audio, particles, terrain, navigation, or UI authoring.
- No local lights, HDRI/IBL, cascades, post-processing, GPU timestamp profiling, or applied
  internal/dynamic render scaling.
- No complete material/import pipeline, model editing, or animation interchange.
- No Roblox/Blender interchange, native export workflow, or packaged installers.
- No current Linux/macOS/Pi/ARM64 validation for the environment/shadow/input milestone.
- No physical gamepad verification.

## Architectural risks

1. **Two world models.** The serializable scene graph remains authoritative while `vela-ecs` exists
   as a separate tested system. A gameplay migration needs an explicit ownership boundary.
2. **Snapshot undo.** Editor undo is bounded scene snapshots. It is functional but does not scale to
   large scenes or command-level collaboration.
3. **Input data versus input UI.** The action map and conflict rules are stable, but users cannot yet
   rebind safely in the editor.
4. **Rendering tier is narrow.** One directional shadow map and analytic ambient are useful, but not a
   scalable lighting solution.
5. **Gameplay API is narrow.** Lua receives entity IDs and delta time but cannot yet consume the new
   action/state or transform systems.
6. **Platform confidence is asymmetric.** Cross-platform code paths exist, but only the current
   Windows tree has complete build/test/run evidence.

## Current milestone outcome

The reusable gameplay-systems increment is real: the new `vela-input` crate, project-level action
map, scene camera mode, and runtime first-person controller form a coherent vertical slice. It is
not yet a complete player controller because collision, gravity, buffering, scripting access, and
physical-gamepad verification remain.

The smallest coherent next slice is **player movement and collision**, followed by an editor input
map UI and a script-facing gameplay API. That order makes the new input and camera systems usable
without expanding into unrelated editor subsystems.

## Recommendation

Continue incrementally on Windows while preserving cross-platform abstractions. Do not broaden the
feature list until the player loop has collision, the input map is editable in the editor, and the
runtime API is exposed consistently to scripts. Re-establish a current Pi/Linux build and benchmark
before claiming that the environment, shadow, or input milestone remains Raspberry Pi compatible.
