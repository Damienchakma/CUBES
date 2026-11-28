# Architecture

CUBES is a Rust workspace. The editor, runtime, tools, and reusable engine systems are separate
crates, but they share the same scene, project, renderer, and input formats.

## Upstream reuse policy

Godot 4.7.2 is a functional and architectural reference, and verified reuse of eligible upstream
code is allowed. For each subsystem the reconstruction inspects the actual source, verifies the
file-level licence and dependencies, then chooses direct C++ reuse, a C++/Rust FFI boundary, or a
Rust translation. The decision is recorded in
[UPSTREAM_CODE_TRACKING.md](UPSTREAM_CODE_TRACKING.md) with attribution; assets, fonts, icons and
themes are audited separately. CUBES remains independent through its product identity, formats and
overall architecture, not by refusing useful open-source implementations.

## Workspace boundaries

| Crate/app | Responsibility |
|---|---|
| `vela-core` | Project manifest, per-user editor preferences, atomic JSON writes, canonical path sandbox, stable IDs |
| `vela-input` | Serializable actions/bindings, conflict-aware rebinding, runtime device state |
| `vela-scene` | Serializable entities, transforms, components, camera mode, world environment |
| `vela-ecs` | Dense type-specific component storage and generation reuse |
| `vela-platform` | Host hardware, API, GPU/VRAM, storage, and thermal probe |
| `vela-renderer` | wgpu setup, camera, scene adapter, environment, shadows, meshes, textures, WGSL |
| `vela-assets` | Asset classification, checksum, and project-local copy |
| `vela-scripting` | Lua 5.4 runtime and current lifecycle hooks |
| `vela-mcp` | Sandboxed stdio MCP server, tools, resources, and prompts |
| `vela-editor` | Native editor application, Windows desktop resources, and testable editor state |
| `vela-runtime` | Standalone player, input bridge, first-person camera, Lua and physics loop |
| `vela-bench` | Deterministic offscreen renderer benchmark |

## Project and scene flow

1. `vela-core::Project` opens `project.vela.json`, validates the schema, validates the optional input
   map, canonicalizes the project root, and resolves project-relative paths.
2. `vela-scene::Scene` loads `scenes/main.velascene` into entities and components. New scenes own a
   `WorldEnvironment`; old scenes can omit it and receive a legacy camera-colour fallback. Scene
   files newer than the supported schema are rejected, and unknown extension fields are preserved.
3. The editor or runtime walks entities, computes world transforms, and creates renderer
   `RenderInstance` values grouped by primitive, mesh asset, and texture.
4. `SceneRenderContext::from_scene` extracts the effective environment, the first first-person
   camera (or the first fixed camera when none exists), and the first real directional light.
5. `SceneRenderer` submits the environment, optional shadow, opaque mesh, and editor-grid passes.

The project format remains Vela-compatible. `project.vela.json`, `*.velascene`, and the legacy
`vela_*` crate/tool names are not renamed.

## Renderer

The renderer owns one wgpu device/queue and an explicit, surface-compatible backend policy.
Project settings map to `auto`, Vulkan, OpenGL, Direct3D 12, Metal, or explicit software mode.
`Auto` considers native Vulkan/D3D12/Metal/OpenGL adapters, and every non-software policy refuses
to select a CPU adapter; explicit software mode uses wgpu's fallback adapter and is labelled
throughout the UI and CLI. The context enumerates the backends that exposed adapters, records adapter/driver/limit/
feature details, applies limit buckets, and uses memory-usage allocation hints for software devices.
The current Windows verification selected Vulkan; OpenGL, Direct3D 12, and explicit WARP software
adapter discovery were also exercised, but only Vulkan has a windowed performance result.

### Environment pass

A scene environment owns:

- sky mode: solid, gradient, or procedural;
- sky/ambient/fog colours and intensities;
- exposure and tone-mapping mode;
- fog density.

The environment is rendered by one fullscreen WGSL pass. Shared environment uniforms are also used
by the scene shader for ambient light, fog, exposure, tone mapping, and gamma. The environment pass
is not a skybox mesh and does not claim HDRI support.

### Shadow pass

A directional light with `cast_shadow = true` creates a project-configured depth texture (256–4096
pixels per side; 1024 by default). The renderer:

1. computes transformed bounds for shadow-casting meshes only;
2. fits an orthographic light matrix around those bounds;
3. renders depth-only geometry from a separate shadow instance batch;
4. samples the depth map with bias and five-tap comparison filtering.

The renderer-wide shadow switch, the light-level `cast_shadow` switch, and each mesh's
`cast_shadow` flag are respected.

The current implementation supports one directional shadow caster. Cascades, local-light shadows,
soft-shadow parameters, and shadow casters other than meshes are not implemented.

### Scene pass

Geometry is instanced and grouped to bound draw calls. The WGSL scene shader combines a direct
directional term, environment ambient, shadow visibility, fog, exposure, the selected tone-mapping
mode, and gamma. Grid rendering is an explicit context policy: the editor enables it only while
editing; the runtime and editor play mode do not.

## Editor

`apps/vela-editor` uses winit for the window/event loop, wgpu for rendering, and egui for panels. The
3D viewport is rendered with a scissor rectangle before egui draws over the surface.

Editor state is plain Rust in `state.rs` so it can be tested without a window. It owns scene
selection (a primary ID plus a stable selection set and Shift anchor), undo/redo snapshots, the
play-mode backup, viewport metrics, and project state. UI code reads snapshots and writes back only
after a real widget change. `vela-scene::Scene` validates parent changes with `can_set_parent` and
`can_reparent_many` before any mutation, so an editor drag can be rejected without entering undo
history. Batch operations (rename, delete, duplicate, visibility/lock, reparent) take exactly one
checkpoint each. `apps/vela-editor/src/properties.rs` holds typed property descriptors (label,
section, editor kind, search text, default); the inspector uses them for filtering, collapsible
sections, and per-property revert, while specialised egui widgets remain for colours, vectors, and
enums. Inspector setters and gizmo drags iterate the selection set so one edit covers every selected
entity with a single undo checkpoint.

Viewport picking uses the same `Camera::view_projection`/`inverse_view_projection` path as the
renderer. Exact primitive/imported-mesh bounds are intersected first; an 8 px projected-hull
fallback prevents small near misses from selecting large background geometry. The editor tracks
the press origin and a 4 px drag threshold so selection occurs on a click release without
reclassifying camera or gizmo drags as selections.

The Object inspector edits scene components, including the directional-light shadow switch. The World
inspector edits the scene-owned environment. Discrete environment changes participate in undo/redo;
continuous slider and colour gestures checkpoint once, while keyboard-style changes remain
undoable. Legacy scenes remain in legacy mode until the environment is explicitly edited.

The editor's global and repeated panel actions use the app-local registry in
`apps/vela-editor/src/commands.rs`. Stable command IDs carry titles, categories, enablement, and
fixed keyboard accelerators; menus, toolbar buttons, the Ctrl/Cmd+K palette, and shortcut dispatch
all use the same executor. The palette remains available during play preview, while project-
mutating commands are disabled there. Contextual form submissions and entity-row operations that
require local state remain direct UI operations rather than pretending to be global commands.

The editor UI is assembled from `apps/vela-editor/src/design.rs`, a small local design system: shared
colour/spacing tokens, typography sizes, panel and surface frames, headings, sections, labelled
fields, search fields, toolbar/tab buttons, status pills, and empty states. The settings window uses
a computed sidebar/content split and the Input Map page uses computed action/detail columns instead
of fixed widths that clipped at smaller window sizes. Explicit `id_salt` values prevent egui
ScrollArea ID collisions when both columns contain scrollable lists. This is original CUBES
styling; `docs/GODOT_COMPARISON.md` records the Godot 4.7.2 reference study and the architectural
lessons adopted or deliberately rejected.

The editor multiplies the active project's `render.uiScale` by the per-user editor UI scale before
each egui frame, so opening or creating a project refreshes UI scale without a restart.
`vela_core::EditorPreferences` is a versioned, defaulted JSON document under the user config
directory. It is written atomically, never stored in a project, and owns theme, UI scale, panel
visibility, status-bar visibility, autosave, a bounded recent-project list, and a bounded MCP server
registry. Schema version 2 adds a separately versioned fixed-dock layout with hierarchy/inspector
widths, bottom height, and active bottom/inspector tabs; schema-1 files retain their visibility
choices and receive safe layout defaults. Project graphics settings remain in `project.vela.json`:
backend, quality preset,
renderer-wide shadow switch, shadow-map size, target FPS, and VSync are edited through a validated
project draft and written with the same atomic manifest path. Unknown manifest/render fields are
preserved on save, and a manifest changed by another tool since it was opened causes the stale editor
save to be refused instead of overwriting that change. MCP entries store a name, stdio
command/arguments, optional absolute working directory,
and allowed environment variable **names only**; secret values are never persisted. A server must be
trusted before it can be enabled. The settings window edits a draft copy and only persists it on
Apply; Cancel discards it. The Input Map page edits a draft of the project's `inputMap`, captures
physical winit keys, validates conflicts through `vela-input`, and writes the manifest atomically on
Apply. `vela_mcp::McpSession` runs a real stdio MCP client on a dedicated thread
with a current-thread Tokio runtime, forwards only the allowed environment variable values, performs
initialize and capability discovery, reports status/capability events to the editor, and closes with
a bounded timeout on disconnect or editor shutdown.
Internal/dynamic render-scale and MSAA fields are reserved: there is no offscreen scaled render
target, dynamic-resolution controller, or multisampled scene target yet. Backend selection, shadow
resolution, and renderer-wide shadow enablement are applied by the editor and standalone runtime.
Target FPS and VSync are runtime-only today; the editor uses FIFO presentation and has no editor
frame cap. Backend and shadow-resource changes take effect on the next editor/runtime start.

Play mode snapshots the edited scene, hides editor panels/gizmos/selection highlighting and the
grid, and renders through the scene camera. Stopping play restores the edited scene.

On Windows, `desktop/install-desktop-app.ps1` builds the release editor, copies it into the
per-user Programs directory, and creates Desktop/Start-menu shortcuts. The editor build embeds the
CUBES icon and release executables use the Windows GUI subsystem.

## Runtime and input

`apps/vela-runtime` opens the project directly, loads the main scene and sorted Lua scripts, and
renders on the project window size. It updates scripts and simple dynamic-body physics before
drawing. The project backend selects the initial wgpu adapter policy, `targetFps` limits redraw
requests (0 means unlimited), `vsync` selects the presentation mode, and the project graphics
preset is expanded at startup into concrete shadow/FPS/VSync values (or `custom` keeps the stored
values); the configured shadow texture remains allocated while
the renderer exists so the bind group and pipeline layout remain stable. Hardware tier detection is
advisory and does not automatically rewrite project settings.

`vela-input` separates gameplay from physical controls:

- `InputMap` contains named button, axis, and delta actions;
- bindings are serializable keyboard, mouse, gamepad, and analog data;
- keyboard names use exact canonical physical-key identifiers; unknown names are rejected on load
  and rebind, while legacy manifests without `inputMap` receive the default map;
- duplicate or cross-action physical controls are rejected during validation and rebinding;
- `InputState` aggregates button edges across all bound controls and tracks held state, mouse
  delta, and analog values;
- gamepad sticks use a radial deadzone with range rescaling.

The desktop runtime bridges winit keyboard/window mouse events and Gilrs gamepad events into
`InputState`. The default map contains `move`, `look`, `mouse_look`, `jump`, `sprint`, `interact`,
and `cancel` actions.

A camera component can select `Fixed` or `FirstPerson` control. The first-person controller derives
yaw/pitch from the authored transform, applies mouse and held-look input, and moves relative to
camera yaw. It currently provides free-fly translation without character collision or gravity.
Legacy camera components default to `Fixed`; newly created starter scenes use `FirstPerson`.

## MCP

`vela-mcp` implements `rmcp::ServerHandler` over stdio. It exposes tools, resources, and prompts and
does not expose shell execution. Project tools first require a canonical project path inside the
configured workspace root, then use `vela-core` path validation for scene and asset access.

## ECS

`vela-ecs` stores components in dense type-specific arrays with sparse entity lookup and generation
reuse. It is independently tested. The editor/runtime still use the serializable scene graph as the
authoritative world; the ECS is available for future gameplay systems but is not silently swapped in
as the scene representation.

## Asset geometry pipeline

`vela-renderer::load_gltf_mesh` imports the first usable glTF 2.0 primitive, bakes the first node
transform into vertices, and returns geometry, base colour, and an optional decoded texture.
`SceneRenderer::load_asset_mesh` and `load_texture` upload project-relative GPU resources.
Untextured batches use a white default texture. The editor receives Winit `DroppedFile` events,
routes them through `EditorState`, copies supported files into the project's `assets/` directory
with collision-safe names, and creates scene mesh entities for `.glb`/`.gltf` drops.

glTF skins, animation tracks, normal/ORM maps, texture compression, FBX, and formal import reports
are not implemented.

## Current architectural risks

- The scene graph, not the ECS, owns runtime state; the gameplay-system boundary still needs a
  deliberate migration plan.
- The input map is stable project data with a working rebinding UI, but per-user overrides layered
  over the project map are not yet present.
- The editor now has shared visual components, a central command registry, a searchable command
  palette, and a persisted fixed-dock layout, but no true floating/reparentable docks, user-rebindable
  editor shortcuts, icon set, or multiple workspaces.
- First-person translation has no collision/capsule layer.
- The renderer has one configurable directional shadow map and analytic ambient, not a full
  lighting solution. wgpu 30 requires OpenGL 3.3+; a native OpenGL 2.1 path would require a
  separate renderer, while explicit software mode remains a labelled fallback.
- Export, audio, animation, and UI authoring do not yet share a stable gameplay API.
