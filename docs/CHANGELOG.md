# Changelog

All notable CUBES changes are recorded here. The project is still `0.1.0-dev`; dates identify
milestone validation rather than a stable release.

## [Unreleased] — 2026-11-27

### Added

- Official Godot 4.7.2-stable reference study with source/architectural comparison, live editor
  inspection, and an honest CUBES feature matrix in `docs/GODOT_COMPARISON.md`.
- Reusable CUBES editor design system with shared tokens, typography, panels, sections, fields,
  tabs, buttons, status pills, and empty states; applied to the shell, hierarchy, inspector, bottom
  panel, settings, and Input Map page.
- Responsive 920×640 settings layout with a 176 px category sidebar and computed content column;
  the Input Map page now uses computed action/detail columns and explicit egui ScrollArea IDs.
- Versioned per-user editor preferences with atomic JSON writes, safe defaults, validation, and
  future-schema fallback.
- Per-user MCP server registry with validated stdio configuration, explicit trust gating, and no
  stored secret values; available from the toolbar MCP button and Editor Settings → AI & MCP.
- Real MCP client sessions: background stdio process launch, MCP initialize, tool/resource/prompt
  discovery, status display, reconnect, and bounded graceful shutdown.
- Editor Settings window with searchable Appearance, Interface, Project, Input Map, and AI & MCP pages
  plus Apply/Cancel and reset-to-defaults.
- Input Map editor with physical-key capture, mouse/gamepad binding editors, deadzone/sensitivity
  controls, conflict reporting, reset-to-defaults, and atomic project manifest save.
- Persisted theme, editor UI scale, panel visibility, status-bar visibility, autosave, and recent
  projects; File → Open recent and a live status bar are now functional.
- Windows desktop installer for the CUBES Editor with an embedded application icon and
  Desktop/Start-menu shortcuts.
- Scene-owned `WorldEnvironment` with solid, gradient, and procedural sky modes.
- Configurable ambient light, exposure, Linear/Reinhard/ACES tone mapping, and distance fog.
- Fullscreen procedural environment render pass and shared environment shader uniforms.
- Directional shadow mapping with a 1024×1024 depth map, transformed-bounds frustum fitting,
  depth bias, and five-tap comparison filtering.
- `LightComponent.cast_shadow` control for directional-light shadow rendering, exposed in the
  editor's Object inspector.
- Edit-mode-only grid policy and a play-mode renderer that uses the scene camera while hiding
  editor overlays.
- Object/World inspector split and undoable environment editing.
- New `vela-input` crate with serializable actions, canonical keyboard names,
  keyboard/mouse/gamepad bindings, aggregate edge/held state, mouse deltas, radial deadzones, and
  conflict-aware validation/rebinding.
- Optional `inputMap` project field with default bindings for legacy projects.
- Fixed and first-person scene camera-controller modes with backward-compatible legacy defaults.
- Runtime first-person movement, mouse look, gamepad look/movement, sprint, cursor confinement, and
  focus-loss key clearing.
- Cross-platform Windows/Linux hardware, GPU/VRAM, API, storage, and thermal probing through
  `sysinfo` plus platform-specific detail paths.
- Renderer-aligned viewport picking with inverse-view-projection rays, projected-hull near-miss
  tolerance, and imported-mesh vertex bounds.
- Click-versus-drag viewport gesture tracking that selects on release and preserves camera/gizmo
  drags.
- Native editor file drops: supported files copy into the open project's `assets/` directory,
  `.glb`/`.gltf` drops create selected mesh entities, and unsupported files are reported.
- `docs/TESTING.md`, `docs/ROADMAP.md`, and `docs/CHANGELOG.md`.

### Changed

- New projects now target the host OS/architecture instead of hardcoded `linux-arm64`.
- Output resolution, window resolution, internal render scale, and UI scale are separate project
  settings. New defaults are 1920×1080 output, 1280×720 window, and unit render/UI scales. Only
  window dimensions and UI scale are applied by the current editor/runtime; the remaining fields
  are reserved for future rendering/export work.
- Runtime windows use project window dimensions; editor pixels-per-point include project UI scale
  and refresh after opening or creating a project.
- The renderer now uses an environment pass and optional shadow pass before the scene pass.
- README and status documentation now identify Windows as the primary current development platform
  and clearly label old Raspberry Pi results as historical.
- The editor, picker, and gizmos now share one renderer-compatible editor camera instead of
  duplicating projection constants.
- Viewport wheel input now uses egui's smooth scroll delta; zoom changes orbit distance
  proportionally instead of treating the no-input zoom factor as a scroll notch.
- Asset imports now use the actual project-relative destination path, so collision-renamed copies
  are referenced correctly by both manual import and file drops.
- Editor UI scale multiplies the project's render UI scale instead of replacing it; preferences are
  loaded before the first frame and saved after explicit Apply or a deferred preference change.

### Fixed

- Cramped and overlapping settings/Input Map layout: fixed-width nested columns were replaced with
  computed responsive columns, and duplicate egui ScrollArea IDs no longer produce red layout
  warnings in a live run.
- Windows path handling in `vela-assets` no longer assumes POSIX path separators.
- Legacy scenes without an explicit environment preserve their camera clear-colour look until the
  environment is edited.
- Editor play mode no longer leaks the edit grid, gizmos, selection highlight, or editor panels
  into the scene camera view.
- First-run marker handling now works outside Windows.
- The starter ground is smaller so the procedural environment is visible in the default viewport.
- Button action edges are aggregated across bound controls, focus loss no longer emits a press and
  release together, and duplicate/cross-action bindings are rejected during validation.
- Legacy light and mesh components without `castShadow` now deserialize with shadows enabled.
- Linux graphics probing now distinguishes Vulkan availability from the preferred API and reports
  GPU vendor separately from driver-module metadata.
- Per-mesh `cast_shadow` flags are respected by a separate shadow instance batch.
- Viewport clicks no longer select from a stale pre-press ray, and camera movement starts only after
  the pointer crosses the drag threshold.
- A near miss now prefers the nearby object over large background geometry, while empty-space
  clicks still clear the selection.
- Imported glTF meshes use their loaded vertex bounds for viewport picking, and switching project
  roots invalidates the editor's loaded-asset cache.
- Repeated asset imports no longer overwrite an existing file with the same name.

### Verification

- `cargo fmt --all -- --check` passed.
- `cargo check --workspace --all-targets` passed.
- `cargo test --workspace --no-fail-fast` passed with 90 tests.
- `cargo clippy --workspace --all-targets -- -D warnings` passed.
- Windows Vulkan benchmark completed at 1280×720 with 512 instances, 30 warmup frames, and 300
  measured frames (0.3128 ms average, 0.3264 ms p95); raw output is in
  `docs/benchmarks/windows-vulkan.json`.
- Windowed runtime smoke selected the NVIDIA RTX 3060 Ti through Vulkan and logged scene draw
  metrics.
- Editor environment controls were visually checked on Windows. Shadow execution was exercised by
  the benchmark, but shadow appearance was not separately visually inspected in this milestone.
- Windows desktop installation was manually checked: the release editor installed under the
  per-user Programs directory, the Desktop shortcut opened a responsive `CUBES Editor` window, and
  the executable was using the Windows GUI subsystem.
- Viewport selection was manually checked on Windows: near-miss selection, empty-space clearing,
  orbit without selection, hierarchy selection, gizmo dragging, and right-drag panning all
  behaved as intended. Wheel-zoom direction and magnitude are unit-tested; synthetic wheel events
  did not reach winit and are not presented as physical manual evidence.
- Native drop handling is wired to Winit's `DroppedFile` event and exercised through editor-state
  tests. Synthetic Windows drag gestures did not reach winit's OLE drop target here, so Explorer-to-editor
  drops are not claimed as physically verified in this milestone.
- The rebuilt Windows editor was launched with a real project; File → Editor settings opened the new
  settings window with its category list and controls rendered, the AI & MCP page rendered its
  registry form, and the Input Map page rendered the project's actions and bindings. Live captures
  confirmed the redesigned shell, settings window, and Input Map page have no clipping or overlap;
  an intermediate egui duplicate-ScrollArea-ID warning was fixed with explicit IDs. Apply/Cancel,
  persistence, autosave gating, and recent-project recording are covered by deterministic tests.
- Official Godot 4.7.2-stable was downloaded, checksum-verified, launched, and inspected alongside
  its source; findings are documented in `docs/GODOT_COMPARISON.md`.
- MCP client lifecycle is verified by an integration test that spawns the real `vela-mcp` binary,
  completes initialize, discovers tools/resources/prompts, and disconnects; automated UI clicking of
  the Connect button did not produce a reliable Windows pointer target in this environment, so that
  exact gesture is not claimed as manually verified.

### Known limits

- The Windows desktop app is an unsigned local installer, not a signed or store-ready package.
- No physical gamepad was available for hardware verification.
- No physical mouse-wheel event was manually confirmed in the viewport-selection milestone; zoom
  mapping has deterministic coverage.
- Connected MCP servers expose capability names, not a provider-specific AI assistant or tool-call
  UI.
- No physical Explorer drag was delivered to winit in this environment; drop logic has deterministic
  coverage, and `.gltf` external dependencies still need separate imports.
- Editor preferences are per-user only; there is no full project settings editor, editor layout
  persistence, command palette, icon set, multiple workspaces, or backup-count policy yet. Per-user
  gameplay binding overrides are also absent.
- First-person translation has no capsule, gravity, or world collision.
- Input rebinding captures physical keyboard keys and edits stored mouse/gamepad bindings; live
  gamepad capture was not hardware-verified.
- Internal/dynamic render-scale and related output-quality project fields are reserved and not
  applied by the current renderer.
- Linux, macOS, Raspberry Pi, ARM64, OpenGL, and packaging remain unverified on the current tree.
  The i3-M370/legacy Intel target has no hardware or graphics-API result yet.
- See [STATUS.md](STATUS.md) for the full limitation list.

## [0.1.0-dev] — Initial CUBES baseline

### Added

- Native Rust editor, runtime, CLI, MCP server, scripting, assets, ECS, renderer, and benchmark
  workspace.
- Project/scene formats, sandboxed path resolution, hierarchy, transform gizmos, undo/redo,
  play-mode scene restoration, glTF geometry, and base-colour texture import.
- Original Raspberry Pi 5 Vulkan baseline and historical benchmark evidence.
