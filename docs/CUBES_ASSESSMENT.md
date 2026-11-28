# CUBES product assessment

This assessment reflects the current Windows-verified tree on 2026-11-28. It separates working
foundations from incomplete product features and does not treat roadmap items as shipped behavior.

## What exists now

- A native Rust application stack: winit, wgpu 30, egui, standalone runtime, CLI, Lua, assets,
  compact ECS, sandboxed MCP, and a repeatable GPU benchmark.
- A serializable scene/project model with hierarchy, camera controller modes, scene-owned world
  environment, legacy fallbacks, and atomic writes.
- A real 3D editor with object picking, transform gizmos, undo/redo, an environment inspector,
  asset workflow, profiler, a project Input Map editor, a shared visual design system, a central
  command registry with a searchable Ctrl/Cmd+K palette, and persisted fixed-dock geometry/tabs.
- A renderer with procedural sky/environment, analytic ambient, directional lighting, one filtered
  configurable shadow map, instanced meshes, glTF geometry, and base-colour textures.
- A reusable input layer with named actions, serializable bindings, canonical physical keys,
  conflict-aware validation/rebinding, aggregate edge/held state, radial deadzones, and
  keyboard/mouse/gamepad state.
- A first-person runtime controller with camera-relative movement, mouse/gamepad look, sprint, and
  cursor lifecycle.
- Capability-driven graphics: Tier A–D classification, explicit backend policies, adapter/driver/
  limit reporting, startup quality-preset macros, a runtime frame limiter, VSync selection, and
  labelled explicit software rendering. The tier recommendation is advisory.
- Automated coverage across core formats, input, scenes, renderer, editor state, runtime controller,
  scripting, assets, ECS, platform policy, and MCP stdio integration.

## Strongest foundations

1. **Stable compatibility boundary.** Existing Vela project/scene files, MCP resource/tool names,
   and crate names remain valid. New fields are defaulted instead of forced through a migration.
2. **Testable state separation.** Project, scene, input, editor state, renderer context, and camera
   controller logic can be exercised without requiring a window for every assertion.
3. **Real graphics path.** The current renderer runs through wgpu/Vulkan and exercises environment,
   scene, and shadow passes on a discrete GPU. Adapter discovery, backend policy, and an explicit
   WARP software path were also exercised.
4. **Credible editor foundation.** The hierarchy, inspectors, viewport, assets, console, profiler,
   settings, Input Map, MCP, command palette, and fixed-dock surfaces perform real work and share
   one visual language.
5. **Honest platform boundary.** Windows is the current verified platform; the old Pi result is
   clearly labelled historical rather than presented as a current benchmark.

## Largest product gaps

- No character capsule, gravity, camera collision, or general rigid-body contacts.
- No stable script-facing transform/input/time/world API.
- No script editor, animation workspace, skeletal rendering, audio, particles, terrain,
  navigation, or game UI authoring.
- No local lights, HDRI/IBL, cascades, post-processing, GPU timestamp profiling, applied
  internal/dynamic render scaling, MSAA, or texture compression.
- No complete import-record/material pipeline, model editing, or animation interchange.
- No Roblox/Blender interchange, deterministic game export, or signed/packaged release installers.
- No generated full-text license bundle for all resolved transitive crates in release packaging.
- No current Linux/macOS/Pi/ARM64 validation for the environment/shadow/input/graphics milestone.
- No physical gamepad verification.
- No multi-node gizmo transforms, user-rebindable editor shortcuts, true floating/reparentable docks,
  or named workspaces. Hierarchy multi-selection, inline rename, and validated reparenting exist.
- No real separate editor/runtime play session or structured debugger.

## Architectural risks

1. **Two world models.** The serializable scene graph remains authoritative while `vela-ecs` exists
   as a separate tested system. A gameplay migration needs an explicit ownership boundary.
2. **Snapshot undo.** Editor undo is bounded scene snapshots. It is functional but does not scale to
   large scenes or command-level collaboration.
3. **Hand-written inspector.** The current Object/World panels work, but search, revert, generic
   multi-object editing, and plugin-owned properties need typed descriptors.
4. **Rendering tier is narrow.** One directional shadow map and analytic ambient are useful, but not a
   scalable lighting solution.
5. **Gameplay API is narrow.** Lua receives entity IDs and delta time but cannot yet consume the
   action/state or transform systems.
6. **Platform confidence is asymmetric.** Cross-platform code paths exist, but only the current
   Windows tree has complete build/test/run evidence.
7. **Legacy renderer uncertainty.** wgpu's desktop GL path requires OpenGL 3.3+. A confirmed
   OpenGL 2.1-only target would require a separate renderer, not a settings change.

## Current increment and recent milestone outcomes

The capability-driven graphics increment is real and narrow: CUBES now measures CPU/RAM capability,
selects a native backend under an explicit policy, refuses to hide CPU rendering, reports the
selected adapter, and applies real shadow/FPS/VSync settings. Named quality presets are startup
macros; the detected hardware tier is advisory and does not rewrite projects. This does **not**
establish native support for the requested i3 M370 / i3-370M-era machine.

The editor reference increment is also real: CUBES now has a cohesive visual system, a working Input
Map editor, a central command registry, a searchable Ctrl/Cmd+K palette, and a versioned fixed-dock
layout. It still lacks generic property descriptors, multi-node gizmo transforms, and true
floating/reparentable docking; hierarchy multi-selection, inline rename, and validated reparenting
are implemented.

The current command-routing/fixed-dock increment is real: the visual system, Input Map editor, central
command registry, searchable Ctrl/Cmd+K palette, and versioned fixed-dock layout all perform real
work. Automated registry, palette-filtering, shortcut, text-input-safety, migration, and layout-
persistence tests pass. That increment has a stable local commit; the full Windows pointer/keyboard
acceptance pass is still not recorded. The current scene-tree increment adds real multi-selection,
inline rename, and validated batch reparenting with one-checkpoint undo.

## Recommended next sequence

1. multi-node gizmo transforms and a generic property inspector;
2. a real editor/runtime play session with structured diagnostics;
3. character capsule, gravity, ground detection, camera collision, and script APIs;
4. formal import records and deterministic export;
5. measured legacy-hardware compatibility, adding a separate renderer only if the exact target
   proves incompatible with wgpu.

Re-establish a current Pi/Linux build and benchmark before claiming that the environment, shadow,
input, or graphics milestone remains Raspberry Pi compatible.
