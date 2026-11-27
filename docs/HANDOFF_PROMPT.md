# Full CUBES handoff prompt

Copy everything below the divider into another AI session. This is the current state as of
2026-11-26.

---

You are continuing an existing native Rust 3D engine project called **CUBES** at
`C:\Users\damie\CUBES`. Do not restart it, discard working code, replace the architecture
unnecessarily, or stop at a proposal. Inspect the workspace, preserve working systems, and implement
improvements incrementally. Keep changes minimal but complete, compile and test continuously, and
never claim a feature works unless it was actually run or tested. Update `docs/STATUS.md` honestly
whenever feature status changes.

A "ponytail" senior-dev style is requested: smallest complete change, no unnecessary abstraction,
no features nobody asked for. The user prefers clear, concise progress and dislikes fake or
placeholder claims.

## Hard rules

- Primary development target is now **Windows 11 x86_64**. Raspberry Pi support remains a target,
  but current-tree Linux/ARM64 validation is required before claiming it.
- Preserve the Vela-compatible surface: `project.vela.json`, `*.velascene`, `vela://` resources,
  `vela_*` MCP tools, `vela_*` Rust crate names, and legacy project files.
- New serialized fields must remain optional or defaulted so old projects and scenes load without a
  migration.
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
- Base commit before this milestone: `56c9b13` (`Document current validation and platform limits`)
- Current code milestone: `e9e6010` (`Fix editor viewport selection and camera zoom`)
- Current documentation/evidence milestone: the commit containing this file; inspect it with
  `git log -2`.
- Rust validation toolchain: stable Rust `1.100.0`; workspace minimum is Rust `1.95`.
- Cargo is not on the default shell `PATH` in this environment. In PowerShell use:
  `& "$env:USERPROFILE\.cargo\bin\cargo.exe" ...`
- Current machine: Windows 11 Pro build 26300 x86_64, AMD Ryzen 5 5600 (6C/12T), about 16 GiB
  RAM, NVIDIA GeForce RTX 3060 Ti 8 GiB.
- Current graphics evidence: Vulkan 1.4 on NVIDIA driver `621.01`; wgpu selected adapter
  `NVIDIA GeForce RTX 3060 Ti`, vendor `0x10de`, device `0x2489`, Vulkan, discrete GPU. The portable
  probe reports vendor `NVIDIA Corporation` and an unknown Windows driver version.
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
  - `vela_*` Rust crate names
  - legacy project files
- The original CUBES identity and legacy Vela launcher assets remain in the repository.
- Windows is the current primary development environment. Keep Raspberry Pi buildable, but label
  the old Pi run as historical until the current tree is rebuilt and run there.

## Workspace overview

- `apps/vela-cli` — binary named `vela`; project creation/inspection and hardware probe.
- `apps/vela-editor` — native winit/wgpu/egui editor.
- `apps/vela-runtime` — standalone winit/wgpu player with action-mapped first-person controls.
- `benchmarks/vela-bench` — deterministic offscreen GPU throughput benchmark.
- `crates/vela-core` — project format, atomic JSON, canonical path sandbox, stable IDs.
- `crates/vela-input` — serializable actions/bindings and runtime device state.
- `crates/vela-scene` — serializable scene graph, camera controller mode, world environment.
- `crates/vela-ecs` — compact dense ECS with generation reuse; tested but not the authoritative world.
- `crates/vela-platform` — portable hardware, API, GPU/VRAM, storage, and thermal probe.
- `crates/vela-renderer` — wgpu adapter, camera, environment, shadows, instanced meshes, glTF, textures.
- `crates/vela-assets` — asset classification, checksum, and project-local copy.
- `crates/vela-scripting` — embedded Lua 5.4 with `on_start`/`on_update` hooks.
- `crates/vela-mcp` — rmcp 3.11 stdio server with sandboxed tools/resources/prompts.

Major dependency versions are recorded in `Cargo.toml` and `docs/DEPENDENCIES.md`; `Cargo.lock` is the
resolved source of truth. Important current additions are `gilrs 0.11.2` and `sysinfo 0.40.4`.

## Implemented and tested on the current Windows tree

### Editor

- Native resizable editor with hierarchy, Object/World inspectors, asset browser (including native
  file drops), console, profiler, status bar, and a searchable Editor Settings window with persisted
  per-user preferences.
- Scene creation/open/save, hierarchy search, add/duplicate/delete/focus, visibility/lock toggles,
  and Move/Rotate/Scale gizmos.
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
  registry, and a project input-map editor with physical-key capture/conflict validation. MCP entries require trust before enabling and store only environment variable names.
  Real stdio sessions perform initialize, capability discovery, status reporting, and bounded
  graceful shutdown on a background thread.
- Live FPS, frame time, draw calls, triangles, instances, adapter information, and a status bar.
- `apps/vela-editor/src/design.rs` provides shared design tokens/components; the shell, hierarchy,
  inspector, bottom panel, settings window, and Input Map page use them. Settings uses a computed
  sidebar/content layout, and Input Map uses computed action/detail columns with explicit egui
  `id_salt` values. Live Windows captures confirm no clipping or overlap.
- Official Godot 4.7.2-stable binary/source were obtained outside CUBES and inspected; see
  `docs/GODOT_COMPARISON.md`.

### Runtime and input

- Opens a project and loads `scenes/main.velascene`; uses the scene camera and environment.
- Loads sorted `scripts/*.lua`, calls `on_start`, then `on_update(entity, delta)`.
- Existing simple dynamic-body physics remains in place.
- New `vela-input` crate provides serializable named button, axis, and delta actions, canonical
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

### Renderer and world environment

- Surface-compatible wgpu adapter selection with all wgpu backends requested. Current Windows
  evidence is Vulkan on the RTX 3060 Ti; other backends were not benchmarked.
- Scene-owned `WorldEnvironment` serialized as optional `Scene.environment`; legacy scenes fall back
  to camera clear colour and the old ambient behaviour until explicitly edited.
- Fullscreen solid/gradient/procedural sky pass with a procedural sun disc.
- Shared environment uniforms drive scene ambient, fog, exposure, Linear/Reinhard/ACES tone
  mapping, and gamma.
- One directional shadow caster using a 1024×1024 depth map, transformed-bounds orthographic fit,
  depth bias, five-tap comparison filtering, a light-level switch, and per-mesh shadow flags.
- Instanced renderer groups draws by mesh and texture key. Draw metrics include main and shadow
  calls.
- Existing glTF geometry and base-colour texture import remains supported.

### Platform and MCP

- Portable CPU, memory, GPU/VRAM, storage, and API probing with `sysinfo`, plus Windows OS/CPU/
  storage detail and Linux `/proc`, `/sys`, DRM, Vulkan ICD, GPU vendor/driver, and thermal paths.
- `vela-mcp` exposes tools, resources, and prompts over stdio, with canonical project-root sandboxing
  and no shell/code-execution tool.

## Serialization and compatibility details

- `ProjectManifest.inputMap` is optional/defaulted.
- `Scene.environment` is optional/defaulted.
- Missing legacy render settings receive safe defaults.
- `CameraControllerMode` is serde-compatible; old camera components deserialize as `Fixed`.
- `LightComponent.cast_shadow` and `MeshComponent.cast_shadow` default to enabled for old scenes.
- Internal/dynamic render-scale and related output-quality project fields are reserved; only
  window dimensions and UI scale are currently applied.
- Do not rename the Vela project/scene formats or MCP resource/tool prefixes.

## Validation evidence

Run from `C:\Users\damie\CUBES`:

```powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" fmt --all -- --check
& "$env:USERPROFILE\.cargo\bin\cargo.exe" check --workspace --all-targets
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test --workspace --no-fail-fast
& "$env:USERPROFILE\.cargo\bin\cargo.exe" clippy --workspace --all-targets -- -D warnings
```

The current baseline passed all four commands with **88 tests**, including editor regressions
for renderer-aligned/off-center picking, near-miss tolerance, imported bounds, empty-space
clearing, click/drag discrimination, wheel-zoom direction, and native file-drop import.

A current Windows Vulkan benchmark used 512 instances, 30 warmup frames, and 300 measured frames:

- Average frame time: `0.3128 ms`
- p95 frame time: `0.3264 ms`
- Offscreen throughput: `3196.56 FPS`
- Main draws: `5`
- Shadow draws: `4`
- Triangles: `50,944`
- Raw evidence: `docs/benchmarks/windows-vulkan.json`

A real windowed runtime smoke run selected the RTX 3060 Ti through Vulkan and logged scene draw
metrics. The editor also opened a smoke project and remained alive with a real surface. The settings
and AI & MCP pages rendered in a live Windows editor run; automated pointer clicks did not reliably
target the Connect button, so the exact gesture remains unverified even though the client lifecycle
has a real integration test. Frame rates reported by short smoke processes are not performance
results and must not be published as such.

The editor environment controls were visually checked on Windows. The shadow pipeline was exercised
by the benchmark and runtime, but shadow appearance was not separately visually inspected in this
milestone.

The viewport-selection increment was manually exercised in the final Windows editor build: an
approximately 5 px near miss selected the cube rather than the ground; empty space did not select
the cube; an orbit drag changed 136,379 viewport pixels but zero Inspector pixels; hierarchy
selection changed 41,537
Inspector pixels; gizmo dragging changed the transform field and nearby viewport pixels; and
right-drag panning changed 75,917 viewport pixels. Synthetic Windows wheel events did not reach
winit, so physical wheel input is not claimed. Native file drops are wired through Winit's
`DroppedFile` event and tested at editor-state level; synthetic Explorer drags did not reach winit's
OLE drop target here, so physical drag-and-drop is not claimed.

## Important technical gotchas

- Keep egui's `default_fonts` feature or text renders as tofu boxes.
- Egui `InputState::zoom_delta()` is a multiplicative factor whose idle value is `1.0`; plain wheel
  zoom must consume `smooth_scroll_delta()` instead.
- Viewport picking must keep using the renderer's inverse view projection. Do not reintroduce a
  separately maintained FOV/ray calculation.
- Viewport selection uses a 4 px drag threshold and selects on release; camera/gizmo drags must not
  mutate the selected entity.
- Editor file drops must go through `EditorState::drop_files`; use the imported asset's actual path,
  not the source file name, because duplicates are collision-renamed.
- Editor preferences are per-user JSON, not project data. Project `render.uiScale` and editor UI scale
  multiply; settings are edited in a draft and only persisted by Apply or deferred state changes.
- `MeshComponent::default()` must keep `visible = true`.
- Plane geometry must remain wound counter-clockwise from above.
- Editor/runtime must keep winit `ApplicationHandler`/`ActiveEventLoop` and select a surface-compatible
  adapter.
- Wgpu 30 uses `CurrentSurfaceTexture` and `queue.present(frame)`.
- `MaterialComponent` owns a texture path and is clone-but-not-copy.
- Texture rows use `Rgba8UnormSrgb`, a texture bind group, and a white default texture.
- The runtime camera currently moves a scene entity transform. It is free-fly, not a character
  controller.
- `gilrs` adds a Linux `pkg-config`/`libudev-dev` build requirement.
- Input keyboard names are exact canonical identifiers; do not accept aliases such as `keyw` or
  `Key W`.
- Internal/dynamic render-scale fields are reserved until an offscreen scaled target exists.
- Preserve old Pi benchmark evidence as historical; it predates the current environment, shadow, and
  input code.

## Known gaps / do not claim as working

- No current Linux, macOS, Raspberry Pi, ARM64, OpenGL, packaged build, or installer validation.
- No physical gamepad, touch controller, gyroscope, or force-feedback gameplay verification.
- No physical mouse-wheel event was manually confirmed after the viewport zoom-input correction;
  deterministic zoom tests pass.
- No capsule/character controller, gravity, camera collision, world collision, or broad-phase
  physics.
- No per-user gameplay binding overrides layered over the project input map.
- No live AI assistant or tool invocation UI; connected MCP servers expose real capability names.
  No project settings editor, editor layout persistence, or backup-count policy.
- No script-facing transform, input, time, or world API.
- No HDRI/IBL, local-light shadows, cascaded shadows, contact shadows, reflections, or post stack.
- No skeletal animation, audio, particles, terrain, UI authoring runtime, or navigation.
- No normal/ORM maps, texture compression, FBX, model editing, or animation interchange.
- No Roblox or Blender export.
- No standalone export/package workflow for Windows, Linux, macOS, or ARM64 Linux.
- No applied internal/dynamic render scaling, output-resolution export, MSAA setting, target-FPS
  controller, or configurable shadow-resolution path.

## Next coherent milestone

Continue **Milestone A/B/C completion**, then the editing foundation:

1. Add a central command/shortcut registry and versioned editor layout persistence.
2. Add hierarchy multi-selection, rename, reparenting, deterministic ordering, and context menus.
3. Define hardware tiers and a capability/backend report in code; investigate whether current wgpu
   can select a compatible OpenGL/D3D path for the i3-M370 target before adding any renderer.
4. Add per-user binding overrides layered over project `inputMap`, with validation and reset.
5. Add permission-aware AI assistance on top of connected MCP tools with explicit user approval.

Acceptance requires deterministic override/layout/security tests, a Windows manual pass, honest
documentation of supported transports and unverified platforms, and no claim of Tier A support until
the exact GPU/driver/OS and a representative-scene run have been recorded.

## Immediate instruction

Inspect `git status` and the latest two commits first. Do not overwrite or discard existing
functionality. Continue from the next small slice, validate the whole workspace, update the affected
documentation, and create a stable local milestone commit. Report exactly what changed, what passed,
what failed, and what remains incomplete. Do not push without explicit instruction.
