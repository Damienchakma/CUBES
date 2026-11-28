# CUBES product identity

## Product statement

**CUBES is an original, Rust-native 3D engine and creation environment for people who want a
compact, inspectable workflow without inheriting a monolithic engine's conventions.**

It combines a native wgpu renderer, an egui editor, a standalone runtime, a stable Vela project
format, an action-mapped input system, Lua scripting hooks, and a permission-aware MCP integration.
It is designed to remain understandable on modest hardware and to expose what the engine is doing
rather than hiding platform and capability decisions behind marketing labels.

## Name and compatibility identity

- **CUBES** is the user-facing product name.
- **Vela** is the stable project, scene, MCP, and internal Rust-crate identity.
- The `vela-*` crate names, `vela://` resource URIs, `vela_*` MCP tools, `project.vela.json`, and
  `*.velascene` formats remain compatibility surfaces.
- The CUBES rename does not invalidate existing Vela projects or integrations.
- Godot is an architectural and UX reference only. CUBES is not a Godot wrapper, fork, reskin, or
  compatibility build.

## Product principles

### 1. Real behavior over impressive mockups

Every visible control must perform a real operation or clearly state that it is unavailable.
Inert buttons, invented metrics, placeholder import reports, and cosmetic "play" modes are not
acceptable substitutes for working systems.

### 2. Small, inspectable native core

The editor and runtime share real scene, project, renderer, and input formats. The engine is
implemented in Rust with winit, wgpu, and egui. New dependencies are justified by concrete needs;
the product does not adopt a framework merely to resemble another engine.

### 3. Stable ownership boundaries

- Project data lives in `project.vela.json` and `*.velascene`.
- Per-user editor preferences live outside projects.
- Runtime state is not serialized into project files.
- MCP configuration stores connection metadata and environment-variable names, never secret values.
- Project access remains sandboxed to the project root.

### 4. Capability-driven behavior

The engine measures the host and reports the selected renderer, adapter, driver, limits, and
software state. Automatic selection never silently claims hardware acceleration when only a CPU
adapter exists. Unsupported APIs and features fail with actionable diagnostics.

### 5. Compatibility without migration traps

New serialized fields receive safe defaults. Existing Vela projects load without conversion.
Unknown future fields are ignored by the current serde policy where the parent format allows it.
Writes remain atomic so a failed save does not leave a partially written manifest.

### 6. Honest status

`STATUS.md` distinguishes verified, limited, historical, planned, and unsupported behavior. A
plan is never presented as a feature. Adapter discovery is not called a rendering result. A
backgrounded frame-rate reading is not called a benchmark.

### 7. Safety for untrusted integrations

MCP servers are out-of-process, explicitly trusted, capability-discovered, sandboxed, and
permission-gated. The engine does not expose an in-process shell or unrestricted code-execution
tool merely to make automation convenient.

## Core product pillars

### A coherent creation loop

Open or create a project, edit a real 3D hierarchy, inspect and transform entities, configure
actions and rendering, save atomically, then run the project in a standalone runtime.

### Transparent native rendering

A small renderer with a visible environment pass, directional lighting, one configurable shadow
map, instanced mesh batches, imported glTF geometry, and base-colour textures. Performance and
quality settings affect real renderer values; inactive fields are labelled as reserved.

### Input that behaves consistently

Named actions, canonical physical keys, conflict-aware rebinding, mouse/gamepad state, analog
deadzones, and editor shortcuts that share one central command registry and searchable command
palette. Gameplay input and editor input remain separate systems.

### A runtime worth extending

Lua lifecycle hooks exist now; the next contract is a stable, script-facing transform, input, time,
and world API. Physics and character movement must become real before they are advertised.

### Safe external assistance

Connected MCP servers expose real capabilities and can be managed from the editor. Future assistant
actions must be typed, permissioned, auditable, and subject to the same sandbox and history rules
as native editor commands.

## Voice and visual identity

CUBES uses an original graphite-and-cyan visual language: dense but calm panels, clear hierarchy,
compact labels, restrained accent use, visible system state, and explicit empty/error states. The
interface should feel like a precise native tool, not a web dashboard with a game-engine theme.

Copy should be direct and operational:

- use **Apply**, **Cancel**, **Save**, **Open**, and **Remove** for concrete actions;
- identify the selected backend and software mode plainly;
- distinguish **Unavailable**, **Not implemented**, and **Not verified**;
- avoid sparkle badges, feature-launch language, vague AI labels, and decorative technical jargon.

## Compatibility promise

CUBES promises stability for the **Vela surface**, not imitation of every Godot feature:

1. existing Vela projects and scenes continue to load;
2. existing `vela://` resources and `vela_*` tools remain available;
3. existing `vela-*` crate names remain valid;
4. project writes remain atomic and sandboxed;
5. old serialized data receives safe defaults when fields are added.

Godot's project format, GDScript, C# API, editor plugins, renderer internals, and binary formats are
not CUBES compatibility targets. See [GODOT_COMPATIBILITY.md](GODOT_COMPATIBILITY.md).

## Near-term product definition

CUBES already provides one command registry and searchable command palette for global and repeated
editor actions, a versioned fixed-dock layout across sessions, and Godot-familiar scene-tree
selection, rename, and validated reparenting. The next coherent CUBES release should let a creator:

- edit many selected entities with one gizmo and a generic property inspector;
- run a real separate editor/runtime session;
- control a character with collision, gravity, and ground detection;
- call input, transform, time, and world APIs from Lua;
- export a deterministic standalone project;
- run on a measured low-end machine without relying on a misleading hardware label.

These are sequenced deliverables, not a claim that every item already exists.

## Non-goals

- Reproducing Godot feature-for-feature.
- Copying Godot source, assets, UI, or product identity.
- Maintaining a C++-style runtime class database before it is needed.
- Adding multiple rendering backends or a plugin ecosystem before the core loop is complete.
- Claiming legacy hardware support from a capability label without a measured run.
- Embedding secrets in project files or treating an MCP server as trusted code.
- Replacing the Rust/winit/wgpu/egui architecture with another engine framework.

## Success criteria

CUBES succeeds when a new user can understand the project structure, trust the save and sandbox
boundaries, diagnose graphics limitations, edit a scene without hidden state, and ship a small
game whose editor and runtime share the same deterministic source of truth.

Feature count is secondary. A smaller number of real, interoperable, tested systems is the product
identity CUBES is intentionally building.
