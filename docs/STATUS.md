# CUBES feature status

> The editor is undergoing a documented subsystem-by-subsystem reconstruction. See
> [RECONSTRUCTION_PROGRESS.md](RECONSTRUCTION_PROGRESS.md) and
> [RECONSTRUCTION_FEATURE_MATRIX.md](RECONSTRUCTION_FEATURE_MATRIX.md) for the current state.
> The tables below are the previous validated baseline, not claims of reconstruction completion.

Last current-tree validation: **2026-11-28 on Windows 11 x86_64**.

Status labels:

- **Verified** — automated coverage and/or a real run on the current Windows tree.
- **Limited** — implemented, but an important device, platform, scale, or workflow is not verified.
- **Historical** — previously verified on the Raspberry Pi 5, but not revalidated after the current
  environment/shadow/input milestone.
- **Planned** — not implemented.
- **Unsupported** — deliberately absent or not valid for the current format/runtime.

## Current validation baseline

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | Pass |
| `cargo check --workspace --all-targets` | Pass |
| `cargo test --workspace --no-fail-fast` | Pass, 153 tests |
| `cargo clippy --workspace --all-targets -- -D warnings` | Pass |
| Windows Vulkan benchmark | Pass, 512 instances, environment and shadows enabled (2624.83 FPS offscreen) |
| Windowed editor frame rate | Display-refresh capped when project `vsync` is on; set `vsync: false` to use `AutoNoVsync`. This is presentation policy, not a renderer throughput regression |
| Windows desktop installer | Pass; release build installed and Desktop shortcut launched a responsive editor window |
| Windowed runtime smoke | Pass; RTX 3060 Ti selected and scene draw metrics logged |
| Windowed software fallback | Pass; editor/runtime launched through Microsoft Basic Render Driver/D3D12, software was labelled, and the 30 FPS project cap produced a ~29.7 FPS runtime report with shadows disabled; not a performance benchmark |
| Editor environment controls | Implemented and visually checked on Windows |
| Editor viewport selection | Renderer-aligned picking, near-miss tolerance, imported bounds, and click/drag checks |
| Native editor file import | Winit `DroppedFile` to project-local asset copy and model scene instance; synthetic Windows drag gestures did not reach winit, so no physical-drop claim |
| Per-user editor preferences | Atomic JSON settings with Apply/Cancel, validated ranges, theme/UI scale, panel visibility, editor-preference schema 2 containing a separately versioned fixed-dock layout (schema 1) for dimensions/tabs, autosave, and recent projects; top-level schema-1 visibility, MCP, and recent data are covered by migration tests |
| MCP client lifecycle | Real stdio initialize/capability discovery/graceful shutdown with trust gating, status, and no stored secrets; verified by integration test against the CUBES MCP binary |
| Hardware capability report | CPU/RAM-based Tier A–D classification plus wgpu adapter/backend/driver/limit reporting; auto, OpenGL, Direct3D 12, and explicit WARP probes run on the current PC |
| Project graphics settings | Backend, startup quality-preset macro, renderer-wide shadows, shadow resolution, target FPS, and VSync persist atomically; backend/shadow-map resource changes apply on restart, while target FPS/VSync affect the standalone runtime only |
| Godot reference study | Official 4.7.2-stable binary/source obtained outside CUBES, editor run and source inspected; findings in `docs/GODOT_COMPARISON.md` |
| Editor design system | Shared tokens/components in `apps/vela-editor/src/design.rs`; live Windows screenshots confirm cohesive toolbar, panels, settings, and Input Map layout |
| Shadow appearance | Pipeline exercised; no separate visual inspection in this milestone |

The benchmark and runtime numbers are documented in [BENCHMARKS.md](BENCHMARKS.md). A backgrounded
runtime FPS value is not treated as a performance benchmark.

The viewport-selection increment was manually exercised in the Windows editor: an approximately
5 px near miss selected the nearby cube rather than the ground, empty space left the object
deselected, an orbit drag did not change the selection, hierarchy selection still worked, gizmo
dragging moved the cube
and updated the transform inspector, and right-drag panning changed the view. Wheel-zoom direction
and magnitude are unit-tested; synthetic Windows wheel events were not accepted by winit, so a
physical wheel event is not claimed as manually verified in this milestone.

## Verified on the current Windows tree

| Feature | Evidence / limit |
|---|---|
| Native editor and runtime startup | winit/wgpu applications launch on Windows with Vulkan; explicit WARP software launch also verified |
| Windows desktop app | Release editor with embedded CUBES icon; installer creates Desktop and Start-menu shortcuts; Desktop shortcut launch verified |
| Cross-platform hardware probe | `sysinfo` plus platform-specific Windows/Linux paths; separate GPU vendor/driver metadata; unit-tested API policy |
| Hardware tiers | Physical CPU cores (logical fallback) and installed memory classify Tier A–D without model-name matching; the current machine reports Tier C. The recommendation is advisory and does not rewrite projects |
| Explicit graphics backend | Project/CLI `auto`, Vulkan, OpenGL, D3D12, Metal, and software policies; every non-software policy refuses silent CPU selection |
| Adapter capability report | Selected adapter/backend/driver/device type, discovered backends, limits, features, and software status are reported |
| Runtime graphics quality | Named quality presets expand at startup (or `custom` keeps stored values); renderer-wide shadows, shadow-map size, target-FPS limiter, and VSync are applied by the standalone runtime |
| Project creation, opening, inspection, and atomic writes | Core/CLI tests and live project open; unknown manifest/render fields are preserved, and stale saves are refused if the manifest changed externally |
| Project path sandbox | Traversal and symlink-escape checks in `vela-core` |
| Editor asset import | Supported drops copy into `assets/`, models become entities, duplicates get unique names, unsupported files are reported |
| Backward-compatible project loading | Missing `inputMap` and legacy render fields receive defaults; newer scene schema versions are rejected |
| Editor UI scale | Project `render.uiScale` and per-user editor UI scale are combined and applied at startup/every frame |
| Input map editor | Editor Settings → Input Map captures physical keys, edits mouse/gamepad bindings, detects conflicts, and saves the project `inputMap`; page now uses responsive columns and explicit egui IDs |
| Editor visual language | Consistent graphite/cyan tokens, shared panel headers, tabs, buttons, fields, empty states, and status pills; verified in a live Windows build |
| Editor commands | Stable command IDs, central enablement/execution, searchable Ctrl/Cmd+K palette, and centralized accelerators. Ctrl/Cmd+K and Ctrl/Cmd+S remain available in text fields, while undo/redo, Delete, and F are suppressed there; matched keys are consumed so Ctrl+K cannot delete text. Registry, shortcut-conflict, play-mode enablement, failure logging, and state behaviour are unit-tested. Live Windows pointer/keyboard acceptance remains a separate manual check |
| Editor status bar | Project, modified state, mode, current tool, selection count, adapter, and FPS are always visible; rendered as the bottom-most panel with the shared panel frame |
| Scene tree interactions | Ctrl/Cmd-click toggles and Shift-click ranges, F2/context rename, drag-to-reparent with batch cycle validation, ancestor-preserving filter, disclosure triangles, and undoable visibility/lock toggles; original vector icons for core controls |
| Editor icons | Font-independent egui shapes for transform tools, undo/redo, play controls, theme, node types, visibility, and lock; the icon set is intentionally small, not a complete Godot-style library |
| Inspector properties | Typed descriptor registry drives filtering, collapsible sections, labels, and per-property revert to defaults with one undo checkpoint each; specialised widgets remain for colours, vectors, and enums |
| Multi-node editing | Inspector setters, component add/remove, and gizmo drags apply to all selected entities with one undo checkpoint; differing values show "(mixed)" in the inspector |
| Scene serialization and hierarchy | Scene unit tests and editor/runtime use |
| Editor viewport selection | Shared renderer camera and inverse projection; 8 px projected-hull tolerance; imported-mesh vertex bounds; click-versus-drag release handling |
| Empty-space selection | Clicking empty viewport space clears the current selection |
| Scene-owned world environment | Solid, gradient, and procedural sky; ambient, exposure, tone mapping, and fog |
| Legacy environment fallback | Old scenes preserve camera clear colour until the environment is edited |
| Procedural environment render pass | Fullscreen WGSL pass; editor controls and runtime integration |
| Directional shadow pass | Configurable 256–4096 px depth map, fitted orthographic frustum, depth bias, five-tap PCF |
| Shadow opt-out | Editor `LightComponent.cast_shadow` switch and per-mesh shadow flags control the shadow draw |
| Edit/play visual separation | Grid and editor overlays are edit-mode-only; play mode uses the scene camera |
| Camera projection/transform extraction | Scene adapter unit tests and editor/runtime rendering |
| Action-mapped input format | Serializable button, axis, and delta actions in `vela-input`; move/look/sprint/cancel are consumed by the runtime, while jump/interact are mapped but not yet consumed |
| Canonical keyboard names | Exact physical-key identifiers are validated when loading and rebinding; invalid aliases are rejected |
| Rebinding conflict detection | Duplicate and cross-action physical keyboard/mouse/gamepad conflicts are rejected by validation and `InputMap::rebind` |
| Edge-triggered and held action state | Aggregated action edges, focus-loss clearing, and held state are unit-tested |
| Analog deadzone | Radial deadzone with range rescaling; unit-tested |
| Keyboard/mouse/gamepad state | State API implemented and tested; physical gamepad not available for verification |
| First-person camera controller | Yaw/pitch and camera-relative movement unit-tested; Windows runtime integration compiled and launched |
| Cursor confinement lifecycle | Escape/Start releases; left click re-confines for a first-person camera |
| Lua `on_start`/`on_update` | Scripting unit test and runtime integration |
| MCP stdio tools/resources/prompts | Real child-process protocol test |
| glTF geometry and base-colour texture import | Renderer unit tests and editor/runtime integration |
| Compact ECS storage and generation reuse | ECS unit tests |
| Repeatable offscreen Vulkan benchmark | `docs/benchmarks/windows-vulkan.json` |

## Limited

| Feature | Current limit |
|---|---|
| First-person movement | Free-fly camera translation; no character capsule, gravity, or world collision |
| Mouse look | Relative desktop mouse motion only; no touch or gyro input |
| Gamepad support | Gilrs backend is wired and initializes on the test PC, but no physical controller was exercised |
| Rebinding | Project input map editor is implemented; per-user gameplay binding overrides are not yet available |
| Environment | Procedural sky and analytic lighting only; no HDRI, local lights, reflections, or baking |
| Shadows | One directional light, one configurable 256–4096 px map, no cascades, contact shadows, or translucent receivers |
| Tone mapping | Linear, Reinhard, and ACES fits; no colour grading or post-processing stack |
| Physics | Dynamic bodies, gravity, floor collision, friction, and restitution; no broad-phase or body-to-body contacts |
| Materials | Base colour, metallic, roughness, emissive, and one base-colour texture |
| Profiler | CPU frame timing and draw counters; no GPU timestamp queries |
| Editor panels | Fixed side/bottom layout persists panel visibility, dimensions, and active tabs under editor-preference schema 2 with a separately versioned fixed-dock layout (schema 1); there is no true floating/reparentable docking, named workspace, consistent icon set, or full typography scale |
| Editor command coverage | Global and repeated menu/toolbar/panel actions share one registry and executor; context-specific entity-row selection/visibility/lock, component, MCP-session, and form-submission operations remain direct actions. Editor shortcuts are fixed rather than user-rebindable |
| MCP assistant | No provider-specific AI assistant yet; connected MCP servers expose their real tool/resource/prompt names in the editor |
| Asset pipeline | glTF geometry/base colour only; skins, animation, normal/ORM maps, and import reports absent |
| Native file drops | Winit drop event path and state behaviour are covered; a synthetic Windows drag did not reach winit, so physical Explorer-to-editor drops remain unverified |
| glTF dependencies | Dropped `.gltf` files are copied alone; external `.bin`/texture sidecars must be imported separately |
| Scripting | Lua hooks only; transform/input/world APIs are not exposed yet |
| MCP mutations | Scene creation exists; component/material mutation and editor-history integration remain |
| Output/export | Runtime exists; Windows desktop editor shortcut/install path exists, but no signed installer or game-export workflow |
| Render-scale project fields | Internal/dynamic scale, output resolution, and MSAA remain reserved and are not applied; backend and shadow enable/resolution are applied in the editor/runtime; target FPS and VSync are runtime-only. Named presets are startup macros and the hardware tier is advisory |
| Legacy graphics compatibility | wgpu 30 requires OpenGL 3.3+. OpenGL adapter discovery works on the RTX 3060 Ti, but no target-compatible legacy Intel context or windowed OpenGL performance run is verified |
| Raspberry Pi support | Linux evdev paths remain, and Gilrs adds a `libudev` build requirement; current tree was not rebuilt on Pi/ARM64 |
| macOS support | Code is intended to be portable, but no current build or run was performed |

## Historical Raspberry Pi 5 evidence

These results came from the earlier Pi-first baseline. They demonstrate that the original editor,
runtime, MCP, asset, and Vulkan paths worked on a Pi 5, but they do **not** validate the current
environment, shadow, or input code.

- Raspberry Pi 5 Model B, Kali GNU/Linux aarch64, Broadcom V3D Vulkan adapter.
- Original editor/runtime, glTF/texture import, and MCP were launched and checked.
- The original offscreen result is recorded in `docs/benchmarks/pi5-vulkan.json`.
- The current tree has not been cross-compiled, launched, or benchmarked on Pi/ARM64.

## Planned

1. Character movement and camera collision, followed by broader physics contacts.
2. Permission-aware AI assistant integration on top of connected MCP servers.
3. Per-user gameplay binding overrides layered over the project input map.
4. Script-facing transform, input, time, and world APIs.
5. Animation workspace and skeletal/glTF animation playback.
6. UI authoring, audio, particles, terrain, and navigation.
7. Local lights, HDRI/IBL, cascaded or improved shadow quality, and post-processing.
8. Native export/package workflows for Windows, Linux, macOS, and ARM64 Linux.
9. Interoperability for Roblox and Blender workflows.
10. More complete templates, prefabs, multi-node gizmo transforms, snapping, and true editor docking.

## Unsupported / not claimed

- No physical gamepad, touch controller, gyroscope, or force-feedback gameplay is verified.
- No character collision, rigid-body contacts, vehicles, or complete physics engine.
- No audio device, particle system, terrain system, skeletal animation, or UI authoring runtime.
- No normal/ORM maps, texture compression, OBJ rendering, model editing, or animation interchange.
- No Roblox or Blender export.
- No signed Windows installer or packaged Linux/macOS application/release.
- No current Linux, macOS, Raspberry Pi, ARM64, windowed OpenGL/D3D12, or non-Vulkan rendering
  verification result. Adapter discovery alone is not a rendering/performance result.
- Capability classification, explicit backend selection, graceful startup errors, and labelled
  software fallback exist, but no i3-M370/i3-370M legacy Intel integrated-graphics build, launch,
  compatibility, or 60 FPS result has been measured. Tier A is not claimed as verified.
- No GPU timestamp profiling result is claimed.
