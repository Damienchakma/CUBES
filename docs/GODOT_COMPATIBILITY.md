# Godot compatibility boundary

## Summary

CUBES uses Godot 4.7.2 as a **reference for editor workflow, architecture, and compatibility
lessons**. It is not a Godot fork, wrapper, source port, theme reskin, or drop-in replacement.

CUBES does not currently import Godot projects, execute GDScript, load Godot plugins, reproduce
Godot's renderer behavior, or open `.godot`/`.tscn` files. Its stable compatibility promise is to
existing **Vela** projects and integrations, not to Godot data formats.

## Four meanings of compatibility

| Meaning | CUBES position |
|---|---|
| Editorial/workflow compatibility | Adopt proven UX ideas such as project settings, a command palette, dock persistence, typed properties, and a real runtime/debug boundary |
| Architectural compatibility | Learn from Godot's separation of editor, scene, rendering server, import system, and project manager without copying its class structure |
| Rendering-platform compatibility | Support the same broad capability categories where practical, while documenting the real wgpu API floor and adapter limits |
| Data/binary/plugin compatibility | Not supported; no `.godot`, `.tscn`, GDScript, C# API, addon, or GDExtension compatibility is claimed |

This document prevents the broad word "compatible" from implying an unimplemented interchange
contract.

## Stable CUBES/Vela compatibility

The following remain supported and are treated as product invariants:

- `project.vela.json` project manifests;
- `*.velascene` scene files;
- `vela://` MCP resource URIs;
- `vela_*` MCP tool names;
- `vela-*` Rust crate names;
- existing Vela projects and legacy serialized fields;
- canonical project-root sandboxing;
- atomic project writes.

New manifest fields are additive and defaulted. A legacy project missing the current backend,
quality preset, shadow switch, shadow resolution, target FPS, or VSync fields receives safe
defaults and continues to load.

## Project and scene interchange

| Godot input/output | Current CUBES result |
|---|---|
| `project.godot` | No importer; use a CUBES `project.vela.json` |
| `.tscn` / `.scn` | No importer |
| GDScript `.gd` | No importer or runtime |
| C# project/assembly | No importer or runtime |
| Godot resources `.tres` / `.res` | No importer |
| Godot addons/plugins | No plugin host |
| Godot export presets/templates | No importer |
| glTF/GLB | Partially supported: first usable primitive and base-colour texture; no hierarchy, skins, or animation yet |
| OBJ | Classified as an asset but not rendered |
| PNG/JPEG/WebP | Decoded for material textures |

A future Godot importer would be a separate, versioned conversion tool. It would translate concepts
into Vela data and report unsupported nodes, properties, scripts, resources, and dependencies. It
would not make CUBES a binary-compatible Godot runtime.

## Editor and extension compatibility

CUBES currently has no host for Godot `EditorPlugin`, `EditorImportPlugin`, GDExtension, or
GDExtension-compatible native libraries.

Its own extension boundary is intentionally different:

- Lua scripts run inside the CUBES runtime and currently receive entity identity and delta time;
- MCP servers run out of process over stdio;
- MCP servers require explicit trust, are sandboxed to the project, expose discovered capability
  names, and never have secret values stored in CUBES preferences or projects;
- a future Rust plugin API should be narrow and versioned, not a copy of Godot's class database.

## Rendering compatibility

Godot 4.7.2 offers `forward_plus`, `mobile`, `gl_compatibility`, and `dummy` rendering methods.
CUBES uses a direct wgpu 30.0.2 renderer and exposes these project/CLI backend policies:

| CUBES policy | Native API mask | Software behavior |
|---|---|---|
| `auto` | Vulkan, Metal, Direct3D 12, desktop OpenGL | CPU adapter is rejected rather than selected silently |
| `vulkan` | Vulkan | CPU adapter is rejected; software requires the separate `software` policy |
| `opengl` | Desktop OpenGL | CPU adapter is rejected; software requires the separate `software` policy |
| `d3d12` | Direct3D 12 | CPU adapter is rejected; software requires the separate `software` policy |
| `metal` | Metal | CPU adapter is rejected; software requires the separate `software` policy |
| `software` | wgpu fallback-adapter request | CPU adapter is explicitly permitted and labelled |

The selected adapter, backend, driver information, device type, limits, features, and discovered
native APIs are reported. Explicit software mode is visible in the editor and CLI.

### OpenGL version boundary

wgpu 30's native desktop GL backend requires **OpenGL 3.3 or newer**. This is a renderer
constraint, not merely a preference. OpenGL 2.1 cannot be enabled by lowering a version check or
switching a project enum.

The requested Intel i3 M370 / commonly named i3-370M-era integrated graphics may expose only an
older API in some driver configurations. That machine is not available for measurement, so CUBES
does not claim compatibility. If measurement confirms only OpenGL 2.1, CUBES would need a separate
native GL2.1 renderer or a different compatibility strategy; it would not call the current wgpu
path legacy-compatible.

## Low-end hardware compatibility

CUBES separates two concepts:

1. **Hardware tier** — a capability estimate from physical/logical CPU count and installed memory;
2. **Rendering path** — the API and adapter actually selected at runtime.

A Tier A label does not guarantee that the current renderer can create a context. Conversely, a
software adapter is a rendering-path choice, not a hardware tier.

Current intended guidance is:

| Tier | Typical signal | Matching quality preset |
|---|---|---|
| A — Legacy | At most two physical cores, or at most four physical cores with at most 4 GiB RAM | Legacy: disable shadows, 512 shadow map, 60 FPS target; verify a compatible API before claiming support |
| B — Low-end modern | Remaining systems with at most 8 GiB RAM | Low: 512 shadow map, 60 FPS target |
| C — Mainstream | Remaining systems with at most eight physical cores or at most 16 GiB RAM | Balanced: 1024 shadow map, 60 FPS target |
| D — High-end | More than eight physical cores and over 16 GiB RAM | High: 2048 shadow map, 60 FPS target; the current 16 GiB development machine is intentionally classified C |

Tier detection is advisory: it reports a recommended preset but does not rewrite a project or
silently change the active renderer. A named preset is a startup macro that expands to concrete
renderer values; `custom` keeps the stored individual values. The current implementation does not
yet honour `internalRenderScale`, dynamic resolution, or MSAA; those fields remain explicitly
reserved.

## What would constitute a compatibility claim

CUBES may claim compatibility with a named platform only when all applicable evidence exists:

1. exact CPU, GPU, driver, OS, and API version;
2. a successful clean build on that machine;
3. editor and runtime startup without fallback to an unlabelled CPU adapter;
4. project open/save and scene round-trip;
5. a defined representative scene;
6. measured frame time/FPS at the agreed resolution and quality;
7. a repeatable command and raw result capture;
8. graceful behavior when the required API is unavailable.

Until then, the correct status is **limited**, **planned**, or **unverified**.

## Relationship to the Godot study

- The pinned research baseline and source findings are in
  [GODOT_RESEARCH.md](GODOT_RESEARCH.md).
- The feature-by-feature status is in [GODOT_FEATURE_MATRIX.md](GODOT_FEATURE_MATRIX.md).
- The earlier workflow comparison and screenshots are in
  [GODOT_COMPARISON.md](GODOT_COMPARISON.md).
- Upstream provenance is in [UPSTREAM_CODE_TRACKING.md](UPSTREAM_CODE_TRACKING.md).
- CUBES's own identity and compatibility promise are in
  [CUBES_PRODUCT_IDENTITY.md](CUBES_PRODUCT_IDENTITY.md).

## Compatibility roadmap

The next useful interoperability work is deliberately narrow:

1. finish CUBES's own editor/runtime workflow and deterministic export;
2. define a versioned asset import record and report unsupported glTF features;
3. provide a standalone Godot-project analyzer that reports nodes/resources/scripts CUBES cannot
   convert;
4. only then build a best-effort `.tscn`/GDScript-aware conversion path with explicit loss reports;
5. preserve the rule that imported Godot data becomes ordinary Vela data and never depends on
   Godot at runtime.

This approach delivers useful interchange without weakening CUBES's native architecture or making
false runtime-compatibility claims.
