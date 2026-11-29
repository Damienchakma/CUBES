# Reconstruction feature matrix

State vocabulary: **Not researched** → **Researched** → **Architecture designed** → **Implemented**
→ **Integrated** → **Tested** → **Complete**. A state means the *whole row*, not a visual stub.
`Tested` requires automated tests; `Complete` additionally requires a recorded live workflow check.

Godot reference: pinned 4.7.2-stable source outside this repository. The CUBES audit was completed
2026-11-28 by reading the current Rust sources; evidence below points at the implementation.

| Subsystem | State | CUBES evidence | Godot reference | Gap / next step |
|---|---|---|---|---|
| Editor shell, docking and workspaces | Tested | `ui.rs:28-272` menu/toolbar; fixed side/bottom panels; `preferences.rs:86-140` schema 2; `state.rs:525-626` persistence | `editor/docks/editor_dock_manager.*`, `editor/editor_node.cpp` | Fixed slots only; no floating/reparentable docks, tabs or named workspaces. Modal flags are ad-hoc |
| Scene hierarchy and node editing | Tested | `scene.rs:190-400` create/delete/parent validation; `state.rs:796-879` selection; `ui.rs:402-620` tree UI; tests `state.rs:2662-2930`, `scene.rs:427-508` | `editor/docks/scene_tree_dock.*`, `scene_tree_editor.*` | `locked` now blocks viewport picking and authoring edits; no sibling order, node catalog, cut/paste, prefab/subscene, layers/tags; reparent loses world pose |
| Inspector and property system | Tested | `properties.rs` 37 descriptors with typed `PropertyValue` get/set/default/validate hooks; `state.rs` snapshot/mixed/modified/revert now delegate to those hooks; `ui.rs` widgets with inline asset-path validation; `design.rs` property rows | `editor/inspector/editor_inspector.*`, `editor/editor_properties.cpp` | Revert/modified cover the whole selection; still a primary-only displayed snapshot, no plugin API, resource/node path pickers or script-variable section |
| Filesystem / asset browser / resources | Tested | `vela-assets/src/filesystem.rs` Godot-derived cache: UID, `.import` sidecars (now written on import), checksum diffing, GLB/GLTF dependency tracking, JSON cache in `.vela/`; `state.rs` scan/select/open + import refresh + scene open with unsaved guard; `ui.rs` folder tree dock with filter, rescan (Ctrl+R) and open | `editor/file_system/editor_file_system.*`, `editor/import/resource_importer.cpp` | Still no reimport pipeline (sidecars are written but importers do not re-run on source changes), no metadata/previews, no drag-from-browser; asset references are still raw strings |
| 3D viewport, camera and gizmos | Tested | `state.rs` orbit/fly/pan/zoom with a right-handed camera basis; `ui.rs` right-drag orbit, middle-drag pan, wheel-up zoom, hover-to-fly WASD/QE; `renderer.rs` grid + new world-space overlay line pass; `app.rs` selection bounding boxes; live capture confirmed outline and +1 draw call | `editor/plugins/spatial_editor_plugin.*`, `editor/plugins/gizmos/*` | Navigation matches Godot (hover to fly); selection outlines are real 3D lines; still no snapping, local/world space, multi-axis handles, view cube, ortho presets, object-ID picking; gizmos remain 2D egui strokes |
| Bottom docks: output/debugger/animation/audio | Tested (output/profiler only) | `ui.rs` Output with timestamps/type filters/search/clear; Profiler with 240-sample frame-time graph; `state.rs` coalescing, 10k log cap, ring buffer; Ctrl+1/2/3 tab shortcuts | `editor/plugins/output_editor_plugin.*`, `editor/editor_log.*`, `debugger_plugin.*` | No debugger, animation or audio dock; no error navigation to source locations; profiler has no GPU timing or per-system breakdown |
| Animation / timeline / dope sheet / graph | Not researched | None; `PlayMode` is a preview switch, not an animation player | `editor/plugins/animation_editor_plugin.*`, `editor/animation/*` | Entire subsystem missing |
| Skeleton and rigging | Not researched | `gltf.rs` imports all primitives with per-primitive materials but still drops skins/morphs/animations | `scene/3d/skeleton*`, `editor/plugins/skeleton_editor_plugin.*` | No bone data or skinning shader |
| Physics debugging / collision editing | Researched | `components.rs:236-275` data; `runtime/main.rs:524-570` toy floor integrator | `editor/plugins/gizmos/*`, `scene/3d/physics_*` | No wireframes, collider gizmos, contacts, broad-phase or trigger handling; capsule half-height ignored |
| Material and shader editing | Implemented | `MaterialComponent` with five PBR map keys; `gltf.rs` imports base/normal/ORM/AO/emissive; renderer binds one material bind group, sRGB vs linear uploads and full mip chains; WGSL normal mapping via derivatives and ORM/AO/emissive sampling; inspector rows; live textured GLB verified | `editor/shader_editor_plugin.cpp`, `servers/rendering/*` | No material resource/sharing, shader editor or hot reload; no IBL, point/spot lights, HDR post stack or clearcoat/transmission |
| Lighting and environment | Integrated | `environment.rs:6-100`; `scene_adapter.rs:86-112`; `ui.rs:1121-1274`; tests in `scene.rs`, `environment.rs`, `scene_adapter.rs` | `scene/3d/light_*`, `servers/rendering/environment/*` | Point/spot lights are authorable but skipped by renderer; no IBL/local shadows/cascades/post stack |
| Audio authoring | Researched | `vela-assets` classifies audio; `components.rs:284-302` write-only `AudioSourceComponent` | `editor/plugins/audio_stream_editor_plugin.*`, `scene/audio/*` | No decoding, playback, buses, import preview or inspector rows for audio |
| UI/control authoring | Not researched | None; egui is editor-only | `editor/plugins/control_editor_plugin.*`, `scene/gui/*` | Entire subsystem missing |
| Navigation and terrain | Not researched | None | `editor/plugins/navigation_editor_plugin.*`, `scene/3d/navigation_*` | Entire subsystem missing |
| Particles | Not researched | None; no renderer pass | `editor/plugins/particles_editor_plugin.*`, `scene/particles/*` | Entire subsystem missing |
| Profiler and debugger | Integrated | `ui.rs:1442-1470`; `app.rs:486-502`; MCP log | `editor/plugins/profiler_plugin.*`, `editor/debugger/*` | Instantaneous counters only; no history/GPU timing/breakpoints/remote inspection |
| Project settings and input mapping | Integrated | `project.rs:14-456`; `vela-input/src/lib.rs`; `ui.rs:1842-2638`; tests `state.rs:3529-3670` | `editor/project_settings_editor.cpp`, `core/input/*` | Several render fields inert; no per-user gameplay binding overrides or editor shortcut rebinding |
| Build and export | Researched | `vela-cli` has hardware/new/inspect only; desktop installer is editor-only | `editor/export/*` | No presets, dependency resolver, packaging or relaunch test |
| Command palette / shortcuts / context menus | Tested | `commands.rs:12-1282`; `ui.rs:274-321,548-600,2849-2982` | `editor/editor_command_palette.*`, `editor/shortcut/*` | Fixed accelerators, substring-only search, one context menu; no rebinding or dynamic commands |
| MCP integration | Tested | `vela-mcp/src/server.rs:21-442`; `client.rs`; editor settings `ui.rs:2638-2838`; tests in `crates/vela-mcp/tests` | No equivalent | CUBES-specific; keep sandbox/trust, add typed mutations and undo integration later |
| Scripting | Implemented | `vela-scripting/src/lib.rs:15-87`; `runtime/main.rs:830-857`; inert `ScriptComponent` | `editor/plugins/script_editor_plugin.*`, `modules/gdscript/*`, `modules/mono/*` | No editor, diagnostics, attach workflow, gameplay API or reload; path/enabled fields unused |

## Architectural blockers from the audit

1. **Parallel selection state**: `selected: Option<EntityId>` plus `selected_ids` plus `selection_anchor`
   (`state.rs:273-276`). Inspector snapshot, revert, gizmo origin, focus, status bar and rename still
   read the primary only. Locked nodes remain editable.
2. **Closed component enum**: `Component` has 8 fixed variants (`components.rs:52-61`) with no
   schema/metadata; adding a subsystem requires edits in the model, properties, UI, state and adapter.
3. **Undo is a full `Scene` clone** (`state.rs:881-923`), so no typed transactions, coalescing or
   non-scene editor history.
4. **No render overlay hook**: scene and egui share one swapchain (`app.rs:338-435`); selection is a
   colour tint, gizmos are 2D strokes, and there is nowhere to draw collider/nav/skeleton/outline
   overlays without a render-target abstraction.

## Reconstruction order (revised from audit)

1. **Editor core vertical slice**: unify selection, make `PropertyDescriptor` own typed
   get/set/default/validate, replace full-scene snapshots with typed transactions, add a minimal
   3D overlay pass. This unblocks scene, inspector, viewport, physics, materials, audio and MCP.
2. Filesystem/asset resource model (UID, `.import` records, dependency graph, folder tree, drag/drop).
3. Dock/workspace framework with named persistent layouts.
4. Real editor/runtime play session and render-target abstraction.
5. Bottom docks, animation/rigging, physics debugging, materials/shaders, audio, UI, nav, particles,
   export — each researched, designed, implemented, integrated, tested, then marked Complete.

Every state change is committed with its evidence and validation result.
