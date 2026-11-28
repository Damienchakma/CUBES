# Godot 4.7.2 feature matrix

## Scope and legend

This matrix compares the pinned Godot 4.7.2 reference with the current CUBES tree. Godot is a UX
and architecture reference; this table does **not** imply format, source, plugin, or binary
compatibility.

CUBES status values:

- **Complete** — implemented and covered by the current validation baseline;
- **Partial** — a real working slice exists, but important scope or verification is missing;
- **Planned** — accepted direction, not implemented;
- **Unsupported** — deliberately outside the current product boundary.

Priority values use **P0** for the next coherent blocker, **P1** for high-value follow-up, and
**P2** for later work.

## Product and project workflow

| Capability | Godot 4.7.2 | CUBES | CUBES status | Gap / next step | Priority |
|---|---|---|---|---|---|
| Standalone project manager | Yes | In-editor New/Open and recent-project list | Partial | Add project browser, import status, and export-template integration only after runtime/export foundations | P2 |
| Create project | Yes, with renderer choice and paths | Validated `project.vela.json`, starter scene, atomic writes | Complete | Add project templates without changing format identity | P2 |
| Open/save existing project | Yes | Yes | Complete | — | — |
| Project path sandbox | Strong project/resource boundary | Canonical root, traversal and symlink-escape checks | Complete | Preserve on every file-producing API | — |
| Atomic project writes | Yes | Temporary sibling plus replacement rename | Partial | Add crash-durability and multi-process-write hardening before concurrent editors | P2 |
| Per-user editor preferences | Yes | Versioned JSON outside projects, Apply/Cancel, validation; editor-preference schema 2 contains a separately versioned fixed-dock layout (currently schema 1) | Complete | Preserve migration and atomic-save boundaries | — |
| Project settings | Large typed property system | Small project draft covering graphics and input map | Partial | Add typed pages as systems consume settings; do not serialize inert controls | P1 |
| Export project | Yes, presets and templates | Not implemented | Planned | Deterministic dependency resolver, presets, package, relaunch test | P0 |
| Standalone game build | Yes | Runtime exists; editor desktop shortcut is not a game export | Partial | Build export/package pipeline | P0 |

## Editor shell and workflows

| Capability | Godot 4.7.2 | CUBES | CUBES status | Gap / next step | Priority |
|---|---|---|---|---|---|
| Main editor shell | Yes | Native winit/wgpu/egui shell | Complete | Preserve real panels and avoid placeholder controls | — |
| Shared visual system | Yes | Graphite/cyan tokens and reusable design components | Complete | Add coherent icon set and fuller type scale | P1 |
| Resizable/hideable panels | Yes | Fixed side/bottom egui panels with persisted visibility and dimensions | Complete | Keep fixed slots until true docking is designed | — |
| True dock/floating layout | Yes | Not implemented | Planned | Build only after the fixed workflow and hierarchy tools stabilize | P1 |
| Saved workspaces/layouts | Yes | Editor-preference schema 2 with a separately versioned fixed-dock layout (schema 1) storing geometry, visibility, and active tabs | Partial | Add named workspaces later; this is not floating docking | P1 |
| Command registry | Yes | Stable IDs, metadata, enablement, and one executor for global/repeated actions | Partial | Route remaining contextual operations where a stable payload contract exists | P1 |
| Searchable command palette | Yes | Ctrl/Cmd+K palette backed by the command registry | Complete | Add dynamic recent-project rows only if useful | — |
| Consistent keyboard shortcuts | Yes | Central fixed accelerators with exact modifiers; Ctrl/Cmd+K and Ctrl/Cmd+S work in text fields while undo/redo, Delete, and F are suppressed, and matched keys are consumed | Partial | Add user rebinding and conflict UI without mixing with gameplay input | P1 |
| Modal/window policy | Yes | Independent project/settings/help windows | Partial | Central overlay state and focus/escape policy | P2 |
| Multiple editor workspaces | Yes | Single 3D-oriented shell | Planned | Add only after core 3D workflow is complete | P2 |
| Undo/redo | Yes | Bounded scene snapshots | Partial | Replace snapshots with command transactions at larger scale | P1 |

## Scene, hierarchy, and inspection

| Capability | Godot 4.7.2 | CUBES | CUBES status | Gap / next step | Priority |
|---|---|---|---|---|---|
| Scene hierarchy | Yes | Serializable parent/child scene graph and hierarchy panel | Complete | Preserve cycle and deletion semantics | — |
| Scene tree search | Yes | Hierarchy filter retains matching ancestors | Complete | Improve large-tree behavior | P2 |
| Multi-selection | Yes | Ctrl/Cmd-click toggles, Shift-click ranges, viewport additive picking | Complete | Transform snapping remains separate work | P1 |
| Rename inline | Yes | F2/right-click inline rename and one-checkpoint inspector commit | Complete | Batch rename patterns are intentionally identical names only | P1 |
| Reparent entity | Yes | Drag-to-reparent with batch cycle/missing-parent validation | Complete | World-pose preservation on reparent is not implemented | P1 |
| Sibling ordering | Yes | Deterministic entity-id order | Planned | Explicit ordered sibling model if authoring requires it | P2 |
| Generic property inspector | Yes | Typed descriptors drive filter, collapsible sections, labels, revert, and mixed-value display on the whole selection | Partial | Inspector plugins and per-property multi-edit of differing values remain | P1 |
| Inspector plugins | Yes | Not implemented | Planned | Add after stable property metadata and extension boundary | P2 |
| Transform editing | Yes | Move/Rotate/Scale tools and gizmos | Complete | Add snapping and multi-axis workflows | P1 |
| Viewport picking | Yes | Renderer-aligned ray/hull picking with near-miss tolerance | Complete | Add occlusion and drag semantics refinements | P2 |
| Prefabs/scene instances | Yes | Not implemented | Planned | Deterministic IDs, overrides, dependency tracking | P2 |

## Assets and import

| Capability | Godot 4.7.2 | CUBES | CUBES status | Gap / next step | Priority |
|---|---|---|---|---|---|
| Project asset browser | Yes | Assets panel and project-local copy | Partial | Add folders, metadata, import status, and dependency view | P1 |
| Native file drop | Yes | winit `DroppedFile` path | Partial | Behaviour tested; physical Explorer drag remains unverified on this machine | P2 |
| Import records/metadata | Yes | Classification and checksum only | Planned | Versioned import records with source/generated separation | P1 |
| Dependency graph/reimport | Yes | Not implemented | Planned | Required before advanced materials, skins, and animation | P1 |
| glTF/GLB geometry | Yes | First usable primitive; no hierarchy/skins | Partial | Full mesh hierarchy and primitive/material preservation | P1 |
| glTF materials | Yes | Base-colour values/texture | Partial | Normal, metallic-roughness, occlusion, emissive maps | P1 |
| glTF animation | Yes | Not imported | Planned | Clips, tracks, curves, and playback | P2 |
| OBJ and other formats | Yes, broad importer set | Classified but not rendered | Planned | Prioritize from real project needs | P2 |
| Model editing | Yes | Not implemented | Planned | Requires mesh editing contracts and history | P2 |

## Scripting, extensions, and tools

| Capability | Godot 4.7.2 | CUBES | CUBES status | Gap / next step | Priority |
|---|---|---|---|---|---|
| Runtime scripting | GDScript/C# | Embedded Lua 5.4 | Partial | Expand stable gameplay API | P0 |
| Script editor | Yes | Not implemented | Planned | Editor surface, diagnostics, attach workflow | P0 |
| Lifecycle hooks | Broad node lifecycle | `on_start`, `on_update` | Partial | Add time, transform, input, world, and entity APIs | P0 |
| In-process plugin API | GDExtension/EditorPlugin | Not implemented | Planned | Add a narrow Rust API after core contracts stabilize | P2 |
| MCP-style external tools | Not Godot's model | Sandboxed stdio MCP server/client | Complete | Keep permission-gated and out of process | — |
| MCP mutation safety | N/A | Trust gate, sandbox, secret-free config | Partial | Typed mutations, confirmations, editor-history integration | P1 |
| AI assistant UI | Addons vary | Capability names/status only; no provider assistant | Planned | Build on connected MCP capabilities with explicit permissions | P1 |

## Input and gameplay

| Capability | Godot 4.7.2 | CUBES | CUBES status | Gap / next step | Priority |
|---|---|---|---|---|---|
| Named input actions | Yes | Serializable actions and bindings | Complete | — | — |
| Keyboard/mouse/gamepad | Yes | Yes, with deadzones and edge/held state | Partial | Physical gamepad verification remains open | P1 |
| Input-map editor | Yes | Editable project map with capture and conflict checks | Complete | Add per-user overrides | P1 |
| Rebinding conflicts | Yes | Duplicate and cross-action detection | Complete | Expand to complete event semantics | P2 |
| Character controller | Yes | Free-fly first-person camera only | Planned | Capsule, gravity, ground detection, step handling | P0 |
| Camera collision | Yes | Not implemented | Planned | Prevent near-plane clipping in real scenes | P0 |
| Input buffering/coyote time | Yes | Not implemented | Planned | Add with character controller | P1 |
| Rigid-body physics | Yes, broad engine | Simple dynamic bodies, gravity, floor, friction, restitution | Partial | Broad phase and body contacts | P0 |
| Vehicle/character physics | Yes | Not implemented | Planned | Depends on stable physics backend boundary | P1 |
| Script-facing input/time | Yes | Not exposed | Planned | Add versioned runtime API | P0 |

## Runtime, UI, audio, and content

| Capability | Godot 4.7.2 | CUBES | CUBES status | Gap / next step | Priority |
|---|---|---|---|---|---|
| Separate runtime process | Yes | Standalone runtime binary exists | Complete | — | — |
| Editor play session | Separate game process | Preview mode with restore | Partial | Spawn/manage runtime session and reconnect diagnostics | P0 |
| Runtime game UI | Yes | Not implemented | Planned | Independent UI authoring/runtime with anchors and safe areas | P1 |
| Audio buses and playback | Yes | Not implemented | Planned | Bus/mixer architecture, 2D/3D sources, variation | P1 |
| Skeletal animation | Yes | Not implemented | Planned | Import and render clips after asset pipeline | P2 |
| Particles | Yes | Not implemented | Planned | GPU/CPU budgeted emitters | P2 |
| Terrain | Yes | Not implemented | Planned | Heightfield/splat authoring | P2 |
| Navigation | Yes | Not implemented | Planned | Navigation mesh and agent queries | P2 |
| Debugger/remote inspection | Yes | Text console and live counters | Partial | Versioned runtime messages and bounded profiler history | P1 |

## Rendering and hardware

| Capability | Godot 4.7.2 | CUBES | CUBES status | Gap / next step | Priority |
|---|---|---|---|---|---|
| Backend-neutral renderer API | Yes | Direct wgpu renderer | Complete | Add abstraction only if a second renderer exists | — |
| Modern native backends | Vulkan, D3D12, Metal | Auto/Vulkan/D3D12/Metal policies | Partial | Adapter discovery exercised; only Vulkan rendering verified | P1 |
| OpenGL compatibility | OpenGL ES 3 class | wgpu desktop OpenGL 3.3+ policy | Partial | Adapter discovery works on RTX 3060 Ti; no windowed OpenGL performance run | P1 |
| OpenGL 2.1 renderer | Not the modern compatibility target | Not supported | Unsupported | Requires a separate renderer architecture | — |
| Software renderer/fallback | Compatibility/dummy variants | Explicitly requested CPU adapter, always labelled | Partial | Improve diagnostics and target-specific performance measurement | P1 |
| Capability reporting | Broad | Adapter, backend, driver, limits, features, discovered APIs | Complete | — | — |
| Hardware capability tiering | Broad compatibility modes | CPU/RAM-derived advisory Tier A–D | Complete | Add measured GPU feature/thermal signals when useful | P1 |
| Quality presets | Yes | Legacy/Low/Balanced/High/Ultra/Custom startup macros with concrete values | Partial | Internal scale, MSAA, texture/post budgets remain inactive | P1 |
| Target FPS | Yes | Runtime redraw limiter; 0 means unlimited | Complete | — | — |
| VSync | Yes | Fifo/AutoNoVsync presentation selection in runtime | Complete | — | — |
| Internal render scale | Yes | Serialized but inactive | Planned | Add scaled internal target | P1 |
| MSAA | Yes | Serialized but inactive | Planned | Add multisampled scene target | P1 |
| Procedural environment | Yes | Solid/gradient/procedural sky, ambient, fog, exposure, tone mapping | Complete | — | — |
| Directional shadows | Yes | One configurable directional map, PCF | Partial | Cascades, local lights, translucent receivers | P2 |
| HDRI/IBL and reflections | Yes | Not implemented | Planned | Add environment probes | P2 |
| Post-processing | Yes | Not implemented | Planned | Budgeted post stack after measurement | P2 |
| GPU timestamp profiling | Yes | CPU timing and draw counters | Partial | Add optional timestamp queries | P2 |
| Texture compression/streaming | Yes | PNG/JPEG/WebP decode only | Planned | Compression, mipmaps, streaming budgets | P1 |

## Platform and verification boundary

| Capability | Godot 4.7.2 | CUBES | CUBES status | Gap / next step | Priority |
|---|---|---|---|---|---|
| Windows x86_64 | Yes | Editor, runtime, benchmark, installer exercised | Complete | Current verification platform | — |
| Linux x86_64 | Yes | Portable code paths exist | Planned | Current-tree build/run/test required | P1 |
| Linux ARM64/Raspberry Pi | Yes | Historical earlier-tree evidence only | Partial | Rebuild and rerun current renderer/input stack | P1 |
| macOS | Yes | Portable code paths exist | Planned | Current-tree build/run/test required | P1 |
| Legacy Intel integrated graphics | Broad compatibility coverage | Tier A exists; exact target unavailable | Partial | Measure API/driver, then choose wgpu or separate GL2.1 renderer | P0 |
| 60 FPS on requested legacy target | Workload dependent | Not measured | Planned | Define representative scene and capture repeatable result | P0 |

## Milestone priority summary

The smallest coherent order from this matrix is:

1. multi-node gizmo transforms and a generic property inspector;
2. a real editor/runtime play session;
3. character capsule, gravity, ground detection, camera collision, and script APIs;
4. formal import records and deterministic export;
5. measured legacy-hardware compatibility and a separate renderer only if wgpu cannot meet the
   confirmed target requirement.

Each item must preserve the Vela formats, defaulted migration behavior, sandboxing, atomic writes,
and honest platform claims described in [ARCHITECTURE.md](ARCHITECTURE.md).
