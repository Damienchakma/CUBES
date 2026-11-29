# Full CUBES handoff prompt

Copy everything below the divider into another AI session. Inspect the repository before acting;
this file is a concise snapshot, not a substitute for source and `git log`.

---

You are continuing an original native Rust 3D engine project called **CUBES** at
`C:\Users\damie\CUBES`. Do not restart it, discard working code, replace the architecture
unnecessarily, or stop at a proposal. Implement improvements incrementally, compile and test
continuously, and never claim a feature works unless it was actually run or tested. Update
`docs/STATUS.md` honestly whenever feature status changes.

A "ponytail" senior-dev style is requested: smallest complete change, no unnecessary abstraction,
no features nobody asked for. The user prefers clear, concise progress and dislikes fake or
placeholder claims.

## Hard rules

- Primary development target is Windows 11 x86_64. Raspberry Pi support remains a target, but a
  current-tree Linux/ARM64 validation is required before claiming it.
- Preserve the Vela-compatible surface: `project.vela.json`, `*.velascene`, `vela://` resources,
  `vela_*` MCP tools, `vela-*` Rust crate names, and legacy project files.
- New serialized fields must remain optional or defaulted so old projects and scenes load without
  a migration.
- Do not fabricate benchmark results, platform support, hardware support, or visual verification.
  A backgrounded runtime FPS value is not a benchmark.
- Keep project writes atomic, keep MCP project access sandboxed, and do not commit secrets or
  generated build artifacts.
- Use a "ponytail" senior-dev style: smallest complete change, no unnecessary abstraction, and no
  features nobody asked for.
- Run formatting, workspace checks, tests, and Clippy after changes. Record honest platform and
  hardware limits in the documentation.
- Ask before destructive Git actions, force pushes, deleting branches/worktrees, or creating a new
  repository. Never force-push this repository.
- Make stable local milestone commits when a coherent increment is validated. Do not push unless the
  user explicitly asks.

## Environment and toolchain

- Repository: `C:\Users\damie\CUBES`
- Branch: `main`
- Inspect `git status` and `git log -3`; both the capability-driven graphics and the
  command/palette/fixed-dock milestones are committed. The Godot-familiar scene-tree increment is
  the current uncommitted work in this tree.
- Rust validation toolchain: stable Rust `1.100.0`; workspace minimum is Rust `1.95`.
- Cargo is not on the default shell `PATH` in this environment. In PowerShell use:
  `& "$env:USERPROFILE\.cargo\bin\cargo.exe" ...`
- Current machine: Windows 11 Pro build 26300 x86_64, AMD Ryzen 5 5600 (6C/12T), about 16 GiB
  RAM, NVIDIA GeForce RTX 3060 Ti 8 GiB.
- Current graphics evidence: Vulkan 1.4 on NVIDIA driver `621.01`; wgpu selected adapter
  `NVIDIA GeForce RTX 3060 Ti`, vendor `0x10de`, device `0x2489`, Vulkan, discrete GPU.
- OpenGL and explicit WARP software adapter discovery were exercised on this machine. Only Vulkan
  has a current windowed render/performance result.
- The requested Intel i3 M370 / commonly named i3-370M-era machine is unavailable. Do not claim
  compatibility or 60 FPS for it.
- Temporary smoke projects used during validation:
  `C:\Users\damie\AppData\Local\Temp\opencode\cubes-runtime-shadow-smoke` and
  `C:\Users\damie\AppData\Local\Temp\opencode\cubes-input-project-1795661202`.

## Product identity and compatibility

- User-facing product name: **CUBES**.
- Internal Rust crate names remain `vela-*` to avoid risky renames.
- The project format and integration surface remain Vela-compatible:
  - `project.vela.json`
  - `*.velascene`
  - `vela://` MCP resource URIs
  - `vela_*` MCP tool names
  - `vela-*` Rust crate names
  - legacy project files
- The original CUBES identity and legacy Vela launcher assets remain in the repository.
- Godot 4.7.2-stable is a pinned UX/architecture reference only. No Godot source or substantial
  asset was copied into CUBES.
- Read `docs/CUBES_PRODUCT_IDENTITY.md` and `docs/GODOT_COMPATIBILITY.md` before changing product
  boundaries.

## Workspace overview

- `apps/vela-cli` — binary named `vela`; project creation/inspection and hardware probe.
- `apps/vela-editor` — native winit/wgpu/egui editor.
- `apps/vela-runtime` — standalone winit/wgpu player with action-mapped first-person controls.
- `benchmarks/vela-bench` — deterministic offscreen GPU throughput benchmark.
- `crates/vela-core` — project format, atomic JSON, canonical path sandbox, stable IDs.
- `crates/vela-input` — serializable actions/bindings and runtime device state.
- `crates/vela-scene` — serializable scene graph, camera controller mode, world environment.
- `crates/vela-ecs` — compact dense ECS with generation reuse; tested but not the authoritative world.
- `crates/vela-platform` — portable hardware, API, GPU/VRAM, storage, thermal, and Tier A–D report.
- `crates/vela-renderer` — wgpu adapter policy, camera, environment, shadows, instanced meshes,
  glTF, and textures.
- `crates/vela-assets` — asset classification, checksum, and project-local copy.
- `crates/vela-scripting` — embedded Lua 5.4 runtime.
- `crates/vela-mcp` — rmcp 3.11 stdio server with sandboxed tools/resources/prompts.

Major dependency versions are recorded in `Cargo.toml` and `docs/DEPENDENCIES.md`; `Cargo.lock` is the
resolved source of truth. License/provenance details are in `docs/THIRD_PARTY_NOTICES.md` and
`docs/UPSTREAM_CODE_TRACKING.md`.

## Implemented and tested on the current Windows tree

### Editor

- Native resizable editor with hierarchy, Object/World inspectors, asset browser (including native
  file drops), console, profiler, status bar, and a searchable Editor Settings window with persisted
  per-user preferences.
- Central editor command registry with stable IDs, enablement/execution, and a searchable Ctrl/Cmd+K
  palette. Fixed accelerators use exact modifiers: Ctrl/Cmd+K and Ctrl/Cmd+S remain available while
  a text field owns keyboard focus; undo/redo, Delete, and F are suppressed there. The palette itself
  is available in play mode, but project-mutating commands are disabled.
- Editor-preference schema 2 contains a separately versioned fixed-dock layout (currently fixed-dock
  schema 1) that persists panel visibility, hierarchy/inspector widths, bottom height, and active
  bottom/inspector tabs. Legacy top-level schema 1 preserves visibility, recent-project, and MCP
  data and receives safe layout defaults.
- Scene creation/open/save, hierarchy search, add/duplicate/delete/focus, visibility/lock toggles,
  and Move/Rotate/Scale gizmos.
- Godot-familiar shell: a separate menu strip (File/Edit/Project/View/Debug/Help) and toolbar,
  bottom-most status bar, scene-tree type tags, disclosure triangles, context menus, Ctrl/Cmd and
  Shift selection, F2 inline rename, and drag-to-reparent with batch cycle validation.
- W/E/R switch transform tools, F2 starts rename, and F6/F8 start/stop the play preview; accelerators
  are consumed so text fields keep their contents.
- The inspector uses typed property descriptors for filtering, collapsible sections, and per-property
  revert actions with one undo checkpoint each. Specialised widgets remain for colours, vectors, and
  enums. Inspector setters, component add/remove, and gizmo drags apply to the whole selection with
  one undo step, and differing values show "(mixed)".
- Viewport selection uses a shared renderer-compatible camera, inverse-view-projection rays, an
  8 px projected-hull near-miss tolerance, and imported glTF vertex bounds. A 4 px gesture
  threshold separates click selection from orbit/gizmo drags; empty space clears selection.
- Viewport wheel input uses egui's smooth scroll delta and changes orbit distance
  proportionally. Zoom direction/magnitude is unit-tested; physical wheel input was not manually
  confirmed in this milestone.
- Bounded snapshot undo/redo, including discrete environment edits, gesture-level continuous
  slider/colour edits, and keyboard-style environment changes.
- Scene-owned world environment controls: solid/gradient/procedural sky, ambient, exposure, tone
  mapping, and fog.
- Directional-light `cast_shadow` control in the Object inspector.
- Project UI scale is reapplied before each editor frame, including after project open/create.
- Edit/play renderer separation: edit mode retains the grid; play mode uses the scene camera and
  hides editor panels, grid, gizmos, and selection highlighting.
- Play mode restores the edited scene when stopped. Saving is disabled during play.
- Versioned per-user editor preferences under `%LOCALAPPDATA%\cubes\editor-preferences.json` (or the
  XDG/HOME equivalent), with atomic writes, validated ranges, future-schema fallback, Apply/Cancel,
  dark theme, editor UI scale, panel visibility, autosave, recent projects, a validated MCP
  registry, and a project input-map editor with physical-key capture/conflict validation.
- MCP entries require trust before enabling and store only environment variable names. Real stdio
  sessions perform initialize, capability discovery, status reporting, and bounded graceful
  shutdown on a background thread.
- Live FPS, frame time, draw calls, triangles, instances, adapter/backend information, and a status
  bar.
- `apps/vela-editor/src/design.rs` provides shared design tokens/components; the shell, hierarchy,
  inspector, bottom panel, settings window, and Input Map page use them.
- Official Godot 4.7.2-stable binary/source were obtained outside CUBES and inspected. See
  `docs/GODOT_RESEARCH.md`, `docs/GODOT_FEATURE_MATRIX.md`, and
  `docs/GODOT_COMPATIBILITY.md`.

### Runtime and input

- Opens a project and loads `scenes/main.velascene`; uses the scene camera and environment.
- Loads sorted `scripts/*.lua`, calls `on_start`, then `on_update(entity, delta)`.
- Existing simple dynamic-body physics remains in place.
- `vela-input` crate provides serializable named button, axis, and delta actions, canonical
  physical-key names, keyboard/mouse/gamepad/analog bindings, duplicate and cross-action conflict
  detection, aggregate edge/held state, mouse deltas, and radial deadzones with range rescaling.
- Optional project `inputMap`; legacy projects receive the default map without migration.
- Camera components select `Fixed` or `FirstPerson`. Legacy cameras remain `Fixed`; newly created
  starter scenes use `FirstPerson`.
- Runtime first-person controls support WASD, mouse look, arrow/right-stick look, left-stick
  movement, sprint, Escape/Start cursor release, left-click re-confinement, and focus-loss held-key
  clearing.
- Gamepad events use `gilrs`; no physical controller was available, so controller hardware behaviour
  is not claimed.

### Renderer, graphics policy, and world environment

- Surface-compatible wgpu adapter selection driven by explicit `auto`, Vulkan, OpenGL, Direct3D 12,
  Metal, or software policy. Non-software policies reject a CPU adapter; explicit software mode is
  labelled.
- Adapter report includes selected backend, driver information, device type, discovered native APIs,
  limits, adapter features, and downlevel capabilities.
- Physical CPU cores (logical fallback) and installed memory classify hardware Tier A–D. A hardware
  tier is separate from the selected rendering path and its recommendation is advisory.
- Project graphics fields include backend, quality preset, renderer-wide shadows, shadow-map
  resolution, target FPS, and VSync. Legacy manifests receive safe defaults.
- Quality presets are startup macros that expand to concrete renderer values. Manual edits in the
  editor become `custom`, which keeps the stored individual values.
- Standalone runtime applies the project backend, VSync mode, target-FPS redraw interval (0 means
  unlimited), shadow switch, and configured shadow-map size.
- Scene-owned `WorldEnvironment` serialized as optional `Scene.environment`; legacy scenes fall back
  to camera clear colour and the old ambient behaviour until explicitly edited.
- Fullscreen solid/gradient/procedural sky pass with a procedural sun disc.
- Shared environment uniforms drive scene ambient, fog, exposure, Linear/Reinhard/ACES tone
  mapping, and gamma.
- One directional shadow caster using a configurable 256–4096 px depth map, transformed-bounds
  orthographic fit, depth bias, five-tap comparison filtering, a light-level switch, and per-mesh
  shadow flags.
- Instanced renderer groups draws by mesh and texture key. Draw metrics include main and shadow
  calls.
- Existing glTF geometry and base-colour texture import remains supported.

### Platform and MCP

- Portable CPU, memory, GPU/VRAM, storage, and API probing with `sysinfo`, plus Windows OS/CPU/
  storage detail and Linux `/proc`, `/sys`, DRM, Vulkan ICD, GPU vendor/driver, and thermal paths.
- `vela-cli hardware` emits one JSON document containing host capability data, requested backend,
  adapter report, and graphics capabilities.
- `vela-mcp` exposes tools, resources, and prompts over stdio, with canonical project-root sandboxing
  and no shell/code-execution tool.

## Serialization and compatibility details

- `ProjectManifest.inputMap` is optional/defaulted.
- `Scene.environment` is optional/defaulted.
- Missing legacy render settings receive safe defaults, including the new backend/preset/shadow
  fields.
- Unknown manifest/render/scene extension fields are preserved. A manifest changed externally since
  it was opened causes the stale editor save to be refused.
- Scene files newer than the supported schema version are rejected without modification.
- `CameraControllerMode` is serde-compatible; old camera components deserialize as `Fixed`.
- `LightComponent.cast_shadow` and `MeshComponent.cast_shadow` default to enabled for old scenes.
- Internal/dynamic render-scale, output-resolution, and MSAA fields are reserved. Backend,
  renderer-wide shadows, and shadow resolution are applied in the editor/runtime; target FPS and
  VSync are standalone-runtime-only.
- Do not rename the Vela project/scene formats or MCP resource/tool prefixes.

## Validation commands

Run from `C:\Users\damie\CUBES`:

```powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" fmt --all -- --check
& "$env:USERPROFILE\.cargo\bin\cargo.exe" check --workspace --all-targets
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test --workspace --no-fail-fast
& "$env:USERPROFILE\.cargo\bin\cargo.exe" clippy --workspace --all-targets -- -D warnings
```

The last fully recorded baseline passed all four commands with 163 tests after the Godot-style
camera fix, FileSystem/Output/Profiler docks, multi-primitive glTF import, scene opening, 3D overlay
and typed property descriptors. Re-run and record the new result before each commit.

Useful focused probes:

```powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" run -p vela-cli -- hardware --backend auto
& "$env:USERPROFILE\.cargo\bin\cargo.exe" run -p vela-cli -- hardware --backend opengl
& "$env:USERPROFILE\.cargo\bin\cargo.exe" run -p vela-cli -- hardware --backend software
```

## Known gaps / do not claim as working

- No current Linux, macOS, Raspberry Pi, ARM64, windowed OpenGL/D3D12, or non-Vulkan rendering
  verification result. Adapter discovery alone is not a rendering/performance result.
- No physical gamepad, touch controller, gyroscope, or force-feedback gameplay verification.
- No capsule/character controller, gravity, camera collision, world collision, or broad-phase
  physics.
- No per-user gameplay binding overrides layered over the project input map.
- No script-facing transform, input, time, or world API and no script editor.
- No HDRI/IBL, local-light shadows, cascaded shadows, contact shadows, reflections, or post stack.
- No skeletal animation, audio, particles, terrain, UI authoring runtime, or navigation.
- No normal/ORM maps, texture compression, FBX, model editing, or animation interchange.
- No Roblox or Blender export and no deterministic game export/package workflow.
- No multi-node gizmo transforms, user-rebindable editor shortcuts, true floating/reparentable
  docking, or named workspaces. Hierarchy multi-selection, F2/rename, and validated reparenting are
  implemented.
- No real separate editor/runtime play session, structured debugger, or remote runtime inspection.
- No current i3-370M-era build, launch, API/driver evidence, compatibility claim, or 60 FPS result.
- Internal render scale, dynamic resolution, output resolution, and MSAA are not applied.
- No signed release installer or current Linux/macOS application package.

## Recommended next move

1. Inspect `git status` and the partial diff; complete the Windows palette/layout acceptance pass
   for the implemented command-registry, command-palette, and versioned fixed-dock slice.
2. Re-run the full fmt/check/test/Clippy suite and record the exact test count.
3. Review the diff and create an organized local milestone commit without pushing.
4. Add a real editor/runtime play session, then the character/physics/script-API slice.
5. Keep extending the property registry as new components gain real runtime consumers.

## Reference files

- `docs/STATUS.md` — current verified/limited/planned boundary.
- `docs/ROADMAP.md` — sequenced milestones.
- `docs/ARCHITECTURE.md` — crate boundaries and runtime flow.
- `docs/TESTING.md` — automated and manual validation.
- `docs/HARDWARE.md` — measured hardware and legacy-target limits.
- `docs/BENCHMARKS.md` — benchmark method and raw results.
- `docs/CHANGELOG.md` — milestone record.
- `docs/CUBES_PRODUCT_IDENTITY.md` — product principles and non-goals.
- `docs/GODOT_RESEARCH.md` — pinned upstream study.
- `docs/GODOT_FEATURE_MATRIX.md` — current feature-by-feature comparison.
- `docs/GODOT_COMPATIBILITY.md` — explicit compatibility boundary.
- `docs/UPSTREAM_CODE_TRACKING.md` — provenance and future-import rules.
- `docs/THIRD_PARTY_NOTICES.md` — dependency/license notices.
