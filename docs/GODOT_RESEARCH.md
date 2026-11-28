# Godot 4.7.2 research notes

## Purpose

This document records the upstream engine research used to improve CUBES. Godot is a **product and
architecture reference**, not a CUBES dependency, runtime backend, source donor, or compatibility
promise. CUBES remains an original Rust-native engine using winit, wgpu, egui, and Vela formats.

The detailed status comparison is in [GODOT_FEATURE_MATRIX.md](GODOT_FEATURE_MATRIX.md). The exact
meaning of compatibility is in [GODOT_COMPATIBILITY.md](GODOT_COMPATIBILITY.md).

## Pinned reference

| Item | Value |
|---|---|
| Engine | Godot Engine 4.7.2-stable |
| Release date | 2026-08-18 |
| Source tag | `4.7.2-stable` |
| Source commit | `ed1daf0bf001b61586d9930840f2f1394092c079` |
| Portable binary | `C:\Users\damie\ReferenceEngines\Godot\bin\Godot_v4.7.2-stable_win64.exe` |
| Read-only source checkout | `C:\Users\damie\ReferenceEngines\Godot\godot-source` |
| Verification date | 2026-11-27 |
| Binary version string | `4.7.2.stable.official.ed1daf0bf` |

The release archive checksum was checked against the official GitHub release metadata. The source
checkout and binary live **outside** the CUBES repository. No Godot source, icons, screenshots,
themes, sample assets, generated project data, or other substantial source material were copied
into CUBES.

## Method

The study combined:

1. a live launch of the official editor against a temporary project;
2. inspection of the 3D workspace, Scene tree, Inspector, FileSystem, bottom workspaces, viewport
   toolbar, and project/editor settings;
3. read-only inspection of the pinned source tree;
4. comparison with CUBES's current source, serialized formats, tests, and live Windows evidence.

Interaction counts in [GODOT_COMPARISON.md](GODOT_COMPARISON.md) are workflow estimates, not
instrumented usability-study results.

## Architecture findings

### Editor shell and docks

Godot separates the main editor shell from named dock components. Relevant source areas include:

- `editor/editor_node.*` — central editor composition and lifecycle;
- `editor/docks/editor_dock_manager.*` and `editor/docks/editor_dock.*` — named docks, floating
  state, tabs, and layout persistence;
- `editor/docks/scene_tree_dock.*`, `inspector_dock.*`, and `filesystem_dock.*` — principal 3D
  authoring surfaces;
- `editor/settings/editor_command_palette.*` — searchable command palette.

**CUBES lesson:** central command metadata, a searchable command palette, a selection service, and
versioned fixed-dock layout preceded multi-selection; the scene tree now uses that service for Ctrl/
Shift selection, F2 rename, and validated reparenting. True docking and named workspaces are still
future work: CUBES must not call a fixed set of resizable egui panels "true docking."

### Settings boundary

Godot uses project settings for shared project behavior and editor settings for per-user editor
preferences. CUBES already follows the same ownership boundary with `ProjectManifest` and
`EditorPreferences`.

**CUBES lesson:** keep user preferences out of projects and project graphics/input settings in the
project manifest. New serialized fields must remain defaulted so old projects keep loading.

### Import pipeline

Godot's `EditorFileSystem` coordinates source-file discovery, import metadata, dependencies, and
reimport work; the FileSystem dock visualizes that state. CUBES currently classifies, checksums,
copies, and partially decodes imported files.

**CUBES lesson:** introduce a formal import record and dependency graph before advanced glTF
materials, skeletons, or animation. The current copy/decode path must not be described as a
complete importer.

### Property inspection

Godot's Inspector is driven by reusable property metadata and editor plugins. CUBES currently uses
hand-written Object and World inspectors.

**CUBES lesson:** a typed property descriptor is the prerequisite for search, revert, generic
multi-object editing, and plugin-owned properties. A single giant inspector function is not a
scalable answer.

### Commands, history, and selection

Godot routes editor actions through command/history infrastructure and central selection state.

**CUBES lesson:** menus, toolbar buttons, keyboard shortcuts, and the command palette should share
one registry and one execution path. CUBES now implements that boundary; a later selection service
can replace the current single `Option<EntityId>` without rewriting every action.

### Rendering and compatibility

Godot exposes a backend-neutral `RenderingServer`, with `RenderingDevice` used by modern renderers
and a separate OpenGL ES 3 compatibility implementation. `main/main.cpp` validates renderer and
driver combinations before startup. The Compatibility renderer uses OpenGL 3-class APIs rather than
requiring Vulkan.

CUBES deliberately uses wgpu directly. A second renderer abstraction is not justified until CUBES
actually has multiple renderer implementations.

**CUBES lesson:** report the selected backend and capabilities, refuse to imply hardware
acceleration when it is absent, and make feature degradation visible. The current wgpu 30 path
requires desktop OpenGL 3.3 or newer; it is not a native OpenGL 2.1 renderer.

### Runtime and project manager

Godot has a standalone Project Manager and a separate game process. CUBES currently creates and
opens projects from the editor and runs games in a standalone binary, while its editor Play button
is a preview mode.

**CUBES lesson:** project discovery/import/export deserves a dedicated workflow eventually, but a
real runtime process and restore semantics are more important than a project-manager shell first.

### Scripting, extensions, and MCP

Godot uses in-process GDScript/C# and GDExtension/plugin APIs. CUBES uses an embedded Lua 5.4
runtime and an out-of-process MCP server. These are intentionally different extension boundaries.

**CUBES lesson:** keep MCP untrusted and permission-gated. Do not turn an MCP server into an
in-process code-execution bridge, and do not store secrets in project or preference files.

## UX findings

The following reference behaviors are worth reproducing in an original CUBES visual language:

- a coherent panel hierarchy with clear headings and empty states;
- a command palette discoverable from the keyboard;
- user preferences separated from project configuration;
- visible renderer/device status and actionable startup failures;
- an import surface that distinguishes source assets from generated metadata;
- a real runtime/debug boundary rather than a cosmetic play toggle.

The current CUBES design system, command routing, searchable palette, and versioned fixed-dock
layout are implemented. Generic properties, formal imports, and a real editor/runtime session
remain open.

## Ideas deliberately not copied

- Godot's monolithic `EditorNode` composition;
- a C++-style runtime class database or full reflection model;
- multiple renderer backends before CUBES has a measured need for them;
- a broad plugin ecosystem before project/runtime contracts stabilize;
- PCK, encryption, and export-template complexity before basic deterministic export exists;
- Godot names, icons, theme assets, sample projects, or UI artwork.

## Low-end hardware conclusion

Godot's Compatibility renderer is evidence that an OpenGL-class path is practical for a broad
hardware envelope. It is **not** evidence that CUBES supports the requested Intel i3 M370 /
i3-370M-era machine.

CUBES uses wgpu 30.0.2. Its native desktop GL backend requires OpenGL 3.3+. OpenGL 2.1 support
would require a separate renderer architecture. CUBES therefore distinguishes:

- a capability-derived hardware tier;
- the selected graphics backend;
- an explicitly requested, clearly labelled software fallback.

See [HARDWARE.md](HARDWARE.md) for the measured boundary.

## Refresh procedure

When the reference Godot release changes:

1. update the pinned version, tag, commit, binary path, and verification date in this document and
   [UPSTREAM_CODE_TRACKING.md](UPSTREAM_CODE_TRACKING.md);
2. verify the release checksum against official metadata;
3. place the new read-only checkout outside the repository;
4. repeat the live editor inspection;
5. review only the source areas relevant to the next CUBES milestone;
6. update the feature matrix and compatibility notes from observed behaviour, not release notes
   alone;
7. run the full CUBES validation suite and record the result in the milestone changelog.

## Evidence limits

- Only Windows x86_64 was inspected for the live Godot run.
- Godot's source was not compiled in this milestone.
- No Godot project import/export test was performed.
- No claim is made that CUBES is source-compatible, data-compatible, plugin-compatible, or
  performance-equivalent to Godot.
