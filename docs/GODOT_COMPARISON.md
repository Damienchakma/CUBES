# Godot 4.7.2 comparison and CUBES design lessons

## Baseline and method

This comparison is based on the actual reference engine, not marketing screenshots.

- Official release: `4.7.2-stable`, published 2026-08-18.
- Portable binary: `C:\Users\damie\ReferenceEngines\Godot\bin\Godot_v4.7.2-stable_win64.exe`.
- Verified version: `4.7.2.stable.official.ed1daf0bf`.
- Archive SHA-256 verified against the official GitHub release metadata.
- Source: `C:\Users\damie\ReferenceEngines\Godot\godot-source`.
- Source tag: `4.7.2-stable`; commit `ed1daf0bf001b61586d9930840f2f1394092c079`.
- Godot was launched against a temporary project using the Compatibility renderer.
- Live output reported: `Native OpenGL API detected: 3.3` on the development machine's RTX 3060 Ti,
  demonstrating that Godot's Compatibility path selects OpenGL rather than requiring Vulkan.
- The Godot editor, 3D workspace, scene tree, inspector, FileSystem panel, bottom Output/Debugger/
  Audio/Animation/Shader Editor tabs, viewport gizmo toolbar, and workspace switcher were inspected
  in a live run. Captures are outside the CUBES repository:
  - `C:\Users\damie\AppData\Local\Temp\opencode\godot-editor-main.png`
  - `C:\Users\damie\AppData\Local\Temp\opencode\godot-editor-exact.png`

Godot source was inspected read-only for architecture. No Godot source or assets were copied into
CUBES. MIT attribution is reproduced at the end of this document.

Interaction counts below are estimates from source/UI inspection, not instrumented user studies.

## Editor layout comparison

| Area | Godot 4.7.2 | CUBES baseline | Current CUBES |
|---|---|---|---|
| Startup / project manager | Dedicated Project Manager with project list, import, create, scan, and export-template configuration | Native project modal and recent-project menu | Same workflows, now using shared tokens and clearer actions |
| Main shell | Menu bar, workspace switcher, play controls, left Scene dock, central viewport, right Inspector, FileSystem dock, bottom panels | File/Edit/Help menu, toolbar, Scene, Inspector, viewport, bottom panel, status bar | Shared visual language, central command registry, searchable Ctrl/Cmd+K palette, and persisted fixed-dock geometry/tabs; no fake workspace switcher |
| Hierarchy | Scene tree with search, add-node dialog, incremental `NodeCache`, central selection | Rebuilt rows each frame; search, add, visibility, lock, duplicate, delete, focus | Same behavior with structured header, full-width search, empty state, consistent spacing |
| Inspector | Property editor with reusable `EditorProperty`, inspector plugins, revert, category groups | Hand-written Object/World inspector with separators | Shared sections, labelled fields, empty state, consistent tabs and headings |
| Viewport | Perspective/orthographic, grid, gizmo toolbar, local/global, snap, camera navigation | Perspective, grid, orbit/pan/zoom, translate/rotate/scale, focus, picking, gizmos | Unchanged behavior; toolbar now matches the rest of the application |
| Bottom panel | Output, Debugger, Audio, Animation, Shader Editor | Assets, Console, Profiler | Consistent tab treatment, clearer empty states, profiler metrics unchanged |
| Docking | `EditorDockManager`: named slots, floating docks, persisted layouts | Fixed egui side/bottom panels, resizable and hideable | Editor-preference schema 2 contains a separately versioned fixed-dock layout (currently schema 1) that persists visibility, dimensions, and active tabs; floating/reparentable docks and named workspaces remain future work |

## Interaction comparison

| Ordinary task | Godot workflow (approx. interactions) | CUBES workflow (approx. interactions) | Gap |
|---|---|---|---|
| Create a project | Project Manager → New Project → name/path → Create (4–6) | File → New project → name/path → Create (4–5) | CUBES has no standalone project manager yet |
| Create a scene | Scene → New Scene → choose root → Save (3–4) | A scene is created with a project; save writes `main.velascene` (1–2) | No multi-scene authoring or scene picker |
| Add a 3D object | Add Node → search/filter → select type (2–4) | Hierarchy Add → choose object type (2) | CUBES lacks scene instancing and a rich catalog |
| Change transform | Select in viewport/tree → gizmo drag or Inspector fields (2–4) | Select → gizmo drag or Inspector drag values (2–4) | Comparable for basic transforms |
| Add camera/light | Add Node → search `Camera3D`/`Light3D` (2–4) | Add → Camera/Light (2) | CUBES lacks node-type composition and light types beyond current components |
| Import GLB | Copy into project or Import dock → inspect import settings → reimport (3–6) | Drop file or set path → Import (2–3) | CUBES imports first primitive only; no import records/dependencies/reimport |
| Configure input action | Project Settings → Input Map → add action → add event → capture key (4–7) | File → Editor settings → Input Map → select action → Capture key → Apply (5–6) | Comparable core flow; CUBES lacks per-user overrides and full event editing |
| Create a script | Script tab → Attach script → name/template → Create (4–5) | No script editor; Lua runtime hooks exist but no authoring UI | Major gap |
| Run the game | Play button/F6; separate editor and game windows (1–2) | Play button toggles a preview mode (1–2) | CUBES play mode is not yet a true runtime instance |
| Inspect a runtime error | Debugger stack/variables and Output errors (2–5) | Console text log (0–2) | No structured debugger or remote inspection |
| Change project settings | Project Settings dialog, many typed pages (2–5) | Editor Settings → Project page exposes a small subset (2–4) | CUBES lacks full project configuration UI |
| Configure editor preferences | Editor → Editor Settings, searchable categories (2–4) | File → Editor settings, searchable categories (2–4) | Theme/scale/visibility and a versioned fixed-dock layout persist; font/logging/performance pages and named workspaces are absent |
| Export a project | Project → Export → preset → Export (3–6) | Not implemented | Major gap |
| Dock a panel | Drag dock to slot or float (1–3) | Show/hide and resize fixed panels (2–3) | Fixed geometry/tabs are saved; there is no true floating or reparentable docking |

## Settings comparison

Godot separates `EditorSettings` (per-user) from `ProjectSettings` (project data). CUBES already
does the same with `EditorPreferences` and `ProjectManifest`, which is the right boundary. Godot's
`InputMap::Action` stores deadzone and event bindings; CUBES's `vela-input` stores canonical
physical keys, mouse, gamepad, deadzone, sensitivity, conflict validation, and rebinding. CUBES's
MCP registry is also per-user and stores environment variable names only, never secret values.

Remaining settings gaps: font size, named workspaces, viewport navigation, logging, performance
overlay, output/internal resolution, texture filtering/compression, anti-aliasing, post-processing,
physics, scripting, audio, export presets, and platform configuration. Backend selection,
renderer-wide shadows, and shadow-map size are applied in the editor/runtime; VSync and frame cap
are applied in the standalone runtime. Further settings should be added only when the corresponding
system consumes them.

## Project workflow comparison

Godot's Project Manager tracks project metadata, config version, unsupported features, and
export templates in a dedicated process. CUBES creates/opens projects from in-editor modals,
validates `project.vela.json`, sandboxes paths, and writes atomically. CUBES has no multi-scene
browser, no per-project import database, no script editor, no export presets, and no standalone
project manager. These are sequencing gaps, not compatibility problems.

## Asset pipeline comparison

Godot's `EditorFileSystem` coordinates importers, hashes, metadata, dependencies, grouping, and
threaded reimports. Source metadata and generated files are separated. CUBES classifies, checksums,
and copies supported assets into a project and can create mesh entities for dropped `.glb`/`.gltf`
files. The renderer decodes only the first usable glTF primitive, OBJ is classified but not
renderable, and there are no import records, dependency closures, reimport reports, skins, or
animation imports. A formal import-record model should precede advanced material/animation work.

## Rendering comparison

Godot provides a backend-neutral `RenderingServer` above `RenderingDevice`, and validates renderer
and driver combinations such as Forward+, Mobile, Compatibility, and dummy in `Main::setup`.
CUBES uses wgpu directly through `BackendPolicy`, `GpuContext`, and `SceneRenderer`. That is a
defensible Rust-native design and should not be replaced by a Godot-style server abstraction unless
CUBES actually gains multiple renderer implementations.

The important lesson is the compatibility contract: detect features, choose a compatible backend,
show the chosen backend, explain unavailable effects, and fail gracefully. CUBES now derives a
CPU/RAM hardware tier, exposes explicit backend policies, rejects silent CPU-adapter selection,
reports adapter/driver/limit facts, offers conservative startup quality-preset macros, and labels
explicit software rendering. The tier recommendation is advisory. The exact legacy Intel target
remains unverified.

## Runtime comparison

Godot's `SceneTree`/`Node` hierarchy is authoritative in both editor and runtime. CUBES shares
`vela_scene::Scene` between editor and runtime, but also has a separate tested `vela_ecs::World`
that is not authoritative. This boundary must be resolved explicitly before gameplay systems grow:
either make ECS an implementation detail behind a scene-facing API or retire it. CUBES play mode is
still a preview toggle rather than a separate runtime process with restore semantics.

## Debugging comparison

Godot separates collection (`RemoteDebugger`) from presentation (`EditorDebuggerNode`,
`EditorProfiler`). CUBES has a console and real frame/draw counters but no structured diagnostic
protocol, profiler capture history, remote tree, or inspector. The next useful step is a versioned
runtime message format and a bounded profiler ring buffer, not a full debugger UI.

## Extension and MCP comparison

Godot has `EditorPlugin`, `EditorImportPlugin`, and GDExtension for in-process extension. CUBES has
an out-of-process MCP server and a real, sandboxed stdio client in the editor. Keep these separate:
MCP should remain an untrusted external integration with trust, capability discovery, no stored
secret values, and permission-gated actions. A narrow Rust inspector/import hook API can be added
later after those contracts stabilize.

## Performance and compatibility comparison

Godot supports a broad hardware envelope including a Compatibility renderer and 32-bit builds.
CUBES currently verifies Windows x86_64/Vulkan on the development machine only. No claim is made
for the i3-M370 target, Linux, macOS, ARM64, OpenGL, gamepad hardware, or 60 FPS on legacy
hardware. The development run showed ~171–180 FPS in the CUBES editor viewport on an RTX 3060 Ti;
that is not evidence for low-end performance. Godot's live run used OpenGL 3.3 Compatibility on the
same machine, which is evidence that an OpenGL-class path is realistic in principle, not that
wgpu 30 will support the i3-M370's driver.

## Feature matrix

Legend: **P0** next blocker, **P1** high, **P2** medium, **P3** later.

| Feature | Godot | CUBES | Gap | Priority |
|---|---|---|---|---|
| Standalone project manager | Yes | No; in-editor modals | No project browser/scan | P2 |
| Cohesive editor visual system | Yes | Implemented after redesign with original vector icons for core controls | No complete icon set or full typography scale | P1 |
| Saved dock layout / workspaces | Yes | Versioned fixed-dock geometry, visibility, and tabs | No floating docking or named workspaces | P1 |
| Command palette / shortcut registry | Yes | Central registry, palette, and fixed accelerators | Contextual payload commands and user rebinding remain | P1 |
| Multi-selection, rename, reparent | Yes | Scene-tree multi-select, F2 rename, validated drag reparent, multi-node property/gizmo edits | World-pose preservation on reparent remains | P1 |
| Generic component inspector | Yes | Typed descriptors with filter, sections, revert, mixed labels, and multi-node setters | No inspector plugins or per-property differing-value edits | P1 |
| GLB hierarchy/material/animation import | Yes | First primitive only | Major import gap | P1 |
| Script editor and gameplay API | Yes | No editor; Lua hooks only | Major authoring gap | P0 |
| Real play mode / runtime instance | Yes | Preview toggle | No separate runtime session in editor | P0 |
| Character physics controller | Yes | No | No capsule, gravity, ground detection, steps | P0 |
| Runtime game UI | Yes | No | No independent game UI system | P1 |
| Audio | Yes | No | No playback/buses | P1 |
| Skeletal animation timeline | Yes | No | No editor or runtime animations | P2 |
| Structured debugger/profiler | Yes | Console/counters only | No capture history or remote inspection | P2 |
| Export standalone game | Yes | No | No presets/dependency resolver/package | P0 |
| MCP/untrusted external tools | N/A | Yes, sandboxed | CUBES-specific strength; keep permission-aware | P1 |
| Legacy hardware compatibility | Yes, Compatibility renderer | Tiering, backend policy, graceful errors, and labelled software fallback exist | Exact i3-370M-era machine remains unverified; wgpu needs OpenGL 3.3+ | P0 |
| Atomic project writes and sandboxing | Yes, via project settings | Yes | Preserve | — |
| Separate editor/runtime binaries | Yes | Yes | Preserve | — |

## What CUBES should adopt from Godot

1. Stable separation of user preferences, project data, and runtime state.
2. Central selection and history services; the command registry, palette, selection set, and
   one-checkpoint history now provide the editor-action boundary more advanced tools can build on.
3. Extend the implemented property descriptors to multi-node editing and inspector plugins; keep
   specialised widgets only where a descriptor alone would be too weak.
4. Formal import records with dependencies and generated-cache separation.
5. Capability checks and graceful backend/feature degradation.
6. Versioned diagnostic and export data contracts.

## What CUBES should not copy

- Monolithic `EditorNode` composition.
- Full runtime reflection or a C++-style class database.
- Multiple renderer implementations before a measured need.
- A broad addon ecosystem before core contracts are stable.
- PCK/encrypted package complexity before a basic export works.

## CUBES UI redesign evidence

Before: `C:\Users\damie\AppData\Local\Temp\opencode\input-ui2.png`. The settings window was
680×460 logical pixels with fixed `120 + 480` columns; the Input Map page nested `150 + 300`
columns inside that area. Names, sliders, and binding rows overlapped.

After: `C:\Users\damie\AppData\Local\Temp\opencode\cubes-inputmap-clean.png`. The settings window is
920×640 with a responsive sidebar and computed content column. The Input Map page uses a 32% action
list and a computed detail column; both columns scroll independently, action buttons wrap, analog
bindings use label/value grids, and search has an explicit no-results state. A live Windows run
confirmed the actions, bindings, sliders, and Apply/Cancel actions render without clipping or
overlap. The initial rebuild exposed egui ID-collision warnings from two anonymous ScrollAreas;
explicit `id_salt` values removed them, and the final capture is clean.

The redesign is original CUBES styling: graphite panels, cyan accent, structured spacing, shared
components in `apps/vela-editor/src/design.rs`. It is not a Godot theme copy.

## Godot MIT attribution

Source inspection used the Godot Engine repository under the MIT License:

> Copyright (c) 2014-present Godot Engine contributors (see AUTHORS.md).
> Copyright (c) 2007-2014 Juan Linietsky, Ariel Manzur.
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
> associated documentation files (the "Software"), to deal in the Software without restriction,
> including without limitation the rights to use, copy, modify, merge, publish, distribute,
> sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or
> substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
> NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
> NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
> DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
