# Reconstruction feature matrix

State vocabulary: **Not researched** → **Researched** → **Architecture designed** → **Implemented**
→ **Integrated** → **Tested** → **Complete**. A state means the *whole row*, not a visual stub.
`Tested` requires automated tests; `Complete` additionally requires a recorded live workflow check.

Godot reference: pinned 4.7.2-stable source outside this repository. Evidence paths are filled in
from the audit; empty evidence means work has not been verified.

| Subsystem | State | CUBES evidence | Godot reference | Gap / next step |
|---|---|---|---|---|
| Editor shell, docking and workspaces | Tested | `apps/vela-editor/src/ui.rs` fixed side/bottom panels; `crates/vela-core/src/preferences.rs` schema 2 | `editor/docks/editor_dock_manager.*`, `editor/editor_node.cpp` | Fixed slots only; no floating/reparentable docks or named workspaces |
| Scene hierarchy and node editing | Tested | `ui.rs` scene tree; `state.rs` selection set; `crates/vela-scene/src/scene.rs` parent validation | `editor/docks/scene_tree_dock.*`, `scene_tree_editor.*` | No Add Node dialog, node-type registry, paste/duplicate branch, or scene root model |
| Inspector and property system | Tested | `apps/vela-editor/src/properties.rs`, `state.rs::property_is_modified/revert_property` | `editor/inspector/editor_inspector.*`, `editor/editor_properties.cpp` | No inspector plugins, per-type property hints, or differing-value multi-edit |
| Filesystem / asset browser / resources | Integrated | `ui.rs::asset_browser`, `crates/vela-assets` import copy/checksum | `editor/docks/filesystem_dock.*`, `editor/file_system/editor_file_system.*` | No project-relative tree, folders/import metadata/dependency tracking; rebuild next |
| 3D viewport, camera and gizmos | Tested | `ui.rs::viewport_panel`, `state.rs` camera/picking/gizmo, `app.rs` viewport scissor | `editor/plugins/spatial_editor_plugin.*`, `editor/plugins/gizmos/*` | No snapping, local/global space, view gizmo, ortho views or grid settings |
| Bottom docks: output/debugger | Integrated | `ui.rs::console`, `mcp_log`, profiler grid | `editor/plugins/output_editor_plugin.*`, `editor/plugins/debugger_plugin.*` | Not real Output/Debugger docks; no structured diagnostics or dock tabs |
| Animation timeline / dope sheet / graph | Not researched | — | `editor/plugins/animation_editor_plugin.*`, `editor/animation/*` | Research then design a CUBES-native animation resource |
| Skeleton and rigging | Not researched | — | `scene/3d/skeleton*`, `editor/plugins/skeleton_editor_plugin.*` | Research; no skeletal data in CUBES scene format |
| Physics debugging / collision editing | Researched | `PhysicsComponent` serialised but no runtime consumer | `editor/plugins/gizmos/*`, `scene/3d/physics_*` | No runtime physics, no debug draw or collision editing |
| Material and shader editing | Researched | Base colour/metallic/roughness/emissive/texture in `MaterialComponent`; no shader system | `editor/shader_editor_plugin.cpp`, `servers/rendering/*` | No shader resources, graph/text editor, or material resource system |
| Lighting and environment | Tested | `WorldEnvironment`, sky/fog/ambient/shadow controls | `scene/3d/light_*`, `servers/rendering/environment/*` | One directional shadow; no local lights, IBL, reflection probes or post stack |
| Audio authoring | Researched | `AudioSourceComponent` serialised, no consumer | `editor/plugins/audio_stream_editor_plugin.*`, `scene/audio/*` | No playback/buses/import |
| UI/control authoring | Not researched | — | `editor/plugins/control_editor_plugin.*`, `scene/gui/*` | No gameplay UI runtime |
| Navigation and terrain | Not researched | — | `editor/plugins/navigation_editor_plugin.*`, `scene/3d/navigation_*` | No navigation meshes or terrain resources |
| Particles | Not researched | — | `editor/plugins/particles_editor_plugin.*`, `scene/particles/*` | No particle system |
| Profiler and debugger | Integrated | `ui.rs::profiler` CPU FPS/draw counters; MCP log | `editor/plugins/profiler_plugin.*`, `editor/debugger/*` | No capture history, GPU timings, breakpoints or remote runtime inspection |
| Project settings and input mapping | Tested | `ui.rs::settings_window`, `input_settings`, `project_settings`; `vela-core` | `editor/project_settings_editor.cpp`, `core/input/*` | No per-user binding overrides or plugin settings |
| Build and export | Not researched | Desktop installer only | `editor/export/*` | No deterministic game export/presets |
| Command palette, shortcuts, context menus | Tested | `commands.rs`, palette, scene-tree context menu | `editor/editor_command_palette.*`, `editor/shortcut/*` | Shortcuts fixed; no user rebinding or global context-menu registry |
| MCP integration | Tested | `crates/vela-mcp` sandboxed stdio lifecycle; editor settings | No Godot equivalent | Preserve as CUBES-specific capability |
| Scripting | Researched | `crates/vela-scripting` Lua hooks; no script editor | `editor/plugins/script_editor_plugin.*`, `modules/gdscript/*`, `modules/mono/*` | No script editor/API; do not copy GDScript/C# compatibility |

## Reconstruction order

1. Filesystem/asset browser and resource model (foundation for assets, import, drag/drop, docks).
2. Editor shell/docking/workspaces (named layouts, real dock slots, persistence).
3. Scene/node model and inspector completion (node registry, contextual editors, plugins).
4. Bottom docks and structured diagnostics.
5. Animation/rigging/physics/material/audio/UI/navigation/particles/export, in that order.

Each row's state will be updated in the same commit as its implementation and validation evidence.
