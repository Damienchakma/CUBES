# Changelog

All notable CUBES changes are recorded here. The project is still `0.1.0-dev`; dates identify
milestone validation rather than a stable release.

## [Unreleased] — 2026-11-28

### Added

- Godot-style project resource model in `vela-assets`: stable `uid://` identifiers, `.import`
  sidecars using Godot's `[remap]`/`[deps]`/`[params]` layout, a directory cache persisted to
  `.vela/filesystem_cache.json`, checksum/mtime diffing that reuses unchanged files, and real
  dependency tracking for GLB/glTF buffers and textures.
- FileSystem dock rebuilt on that database: expandable folder tree, filter, file count, dependency
  counts, import status, `Rescan` (Ctrl+R), and double-click to add a model to the scene. Imports
  and project opens refresh the database automatically.
- Right-handed camera basis (`forward`/`right`/`up`) driving viewport navigation, with unit tests
  for fly, pan and zoom directions.
- Godot-style Output dock: UTC timestamps, per-level filters with counts, full-text search, clear,
  run-length coalescing of repeated messages and a 10,000-line cap.
- Profiler frame-time history: a fixed 240-sample ring buffer rendered as a graph with average and
  peak values, alongside the existing frame/draw/instance counters.
- Ctrl+1/2/3 shortcuts for the Assets, Console and Profiler bottom tabs.
- Full multi-primitive glTF/GLB import: every mesh primitive is loaded with its own transform,
  material and texture and addressed by the stable `path#index` key. Dropping a multi-primitive
  model creates one scene entity per primitive, and both the editor and runtime resolve indexed
  assets.
- `.gltf` imports now copy their external buffers and textures into the project, with path-traversal
  validation, so models with separate `.bin`/image files render instead of loading empty.
- Imports write a Godot-style `.import` sidecar with importer, resource type, UID and import status,
  so the FileSystem dock can show which project files are actually imported.
- Double-clicking a scene in the FileSystem dock opens it, with an unsaved-changes guard so edits
  are never discarded silently.
- A real 3D overlay pass in `vela-renderer`: world-space line primitives with their own pipeline and
  vertex buffer. The editor uses it to draw a cyan bounding box around every selected node instead
  of relying on 2D strokes.
- Typed property hooks on the descriptor registry: `PropertyValue` plus `default_value`,
  `get_entity`, `get_world`, `set_entity`, `set_world` and `validate`. Inspector modified/revert now
  call these hooks instead of duplicated per-component matches in editor state, and asset text
  fields reject absolute or `..` paths inline.
- Profiler now reports per-frame UI, 3D render and overlay CPU times alongside the frame-time graph.
- Full glTF PBR map support: base colour, tangent-space normal, packed metallic/roughness, occlusion
  and emissive maps are decoded per primitive, uploaded with the correct colour space, bound to the
  scene shader and exposed in the Material inspector. A single bind group now carries all five maps.
- Texture uploads generate a full mip chain with a 2x2 box filter, so distant foliage no longer
  shimmers. Colour maps use sRGB; normal/ORM/AO maps use linear data textures.
- glTF metallic/roughness factors are applied to the imported material.
- Authored Material texture paths (PNG base colour/normal/ORM/AO/emissive) are now decoded and
  uploaded by both editor and runtime, with project-sandbox validation.
- Alpha-cutout foliage: adjustable per-material discard threshold, a double-sided scene pipeline
  for foliage cards, and alpha-coverage-preserving mipmaps instead of dropping mip levels.
- Shared atlas UV and billboard math with regression tests for all eight conifer cells and for
  ground-seated vertical cards.
- Reusable Unity environment importer that converts TerrainData heightmaps, all 9,986 tree
  instances, grass/detail patches, prefab instances and materials into a portable CUBES scene.
- Runtime terrain-following collision from the imported 16-bit heightmap, camera entity caching,
  one-time material texture loading and camera-relative instance culling.
- GPU terrain splatmap blending with the original 4 Unity terrain layers and 512x512 splat weights.
- Full grass density restored from the original 209,686 detail objects (104,553 cards at 1:2), with
  original patch distribution, a spatial entity grid and distance-based grass LOD.
- Fixed disappearing terrain: culling now uses real mesh bounding spheres and the terrain is always
  included; fixed grass patch normalization and triangle winding. Physics bodies and clear colour
  are cached instead of rescanning 114k entities each frame.
- Rendering architecture audit with measured wgpu/RTX 3060 Ti capabilities in
  `docs/RENDERING_ARCHITECTURE_AUDIT.md` and a reusable capability probe example.
- Optional ray-tracing device features are requested when the adapter advertises them, with a
  raster fallback; capability flags are shown in editor Project Settings.
- HDR render target in the standalone runtime with exposure, approximate bloom and ACES
  filmic tonemapping in a configurable post pass. Scene shaders skip their own tonemap when
  rendering into HDR, and editor Project Settings exposes exposure/bloom controls.
- The Nature Forest is now a permanent project in `projects/Nature Forest` with one-click Play,
  Edit and Play-in-Editor launchers. The editor supports `--play` to start directly in play mode.
- Editor Play mode now creates a third-person player with acceleration, sprint, jump, gravity and
  terrain collision from the imported heightmap, with a follow camera and scene restore on Stop.
- Editor rendering uses the same camera-relative bounds culling as the runtime, preventing freezes
  in large imported scenes.
- Experimental ray-tracing device features are disabled by default after driver instability;
  adapter capabilities are still reported honestly.
- Importing a GLB no longer clears authored material texture paths when the GLB has no embedded map.

- Central editor command registry with stable command IDs, titles, categories, centralized
  enablement, one execution path, and conflict-checked fixed keyboard accelerators.
- Searchable Ctrl/Cmd+K command palette that remains available in play mode while project-mutating
  commands are disabled there.
- Editor-preference schema 2 with a separately versioned fixed-dock layout (currently fixed-dock
  schema 1) for hierarchy/inspector widths, bottom height, and active bottom/inspector tabs; legacy
  top-level schema 1 preserves visibility, recent-project, and MCP data with safe layout defaults.
- Godot-familiar scene-tree interactions: Ctrl/Cmd-click toggles, Shift-click ranges, F2/right-click
  rename, drag-to-reparent with batch cycle validation, and disclosure triangles for child nodes.
- Original font-independent vector icons for transform tools, undo/redo, play controls, theme, node
  types, visibility, and lock, replacing Unicode glyphs that rendered as missing-font boxes.
- Typed property descriptors for the inspector: label, section, editor kind, search text, and a
  readable default. The inspector filter, collapsible sections, and revert actions are driven by
  that registry rather than hand-written per-panel logic.
- Per-property revert actions for node flags, transform, mesh, material, light, camera, physics, and
  world environment, each as one undoable action against the typed default.
- Multi-node editing: inspector setters and component add/remove apply to the whole selection with
  one undo checkpoint; gizmo drags apply a relative delta to every selected entity from its own
  starting transform. Differing values are labelled "(mixed)" in the inspector.
- Batch parent validation in `Scene` (`can_set_parent`, `can_reparent_many`, `reparent_many`) that
  rejects self/descendant cycles, missing parents, and cycles formed only by combining changes.
- Typed project graphics backend and quality-preset settings with legacy-safe defaults, validation,
  and concrete Legacy/Low/Balanced/High/Ultra/Custom renderer values.
- Capability-based hardware Tier A–D classification using physical CPU cores when available and
  installed memory, plus an advisory recommended quality policy.
- Explicit `auto`, Vulkan, OpenGL, Direct3D 12, Metal, and software graphics policies with adapter,
  driver, device-type, discovered-API, limit, feature, and downlevel reporting.
- Editor Project Settings page for backend, quality preset, renderer-wide shadows, shadow-map
  resolution, target FPS, and VSync, with atomic project-manifest persistence.
- Standalone-runtime target-FPS redraw limiting, VSync presentation selection, project backend
  selection, and project shadow settings.
- Combined hardware/graphics JSON output from `vela-cli hardware`, including the requested backend.
- Pinned Godot research, feature matrix, compatibility boundary, product identity, upstream-code
  tracking, and third-party notice documents under `docs/`.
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
- Directional shadow mapping with a configurable 256–4096 px depth map, transformed-bounds frustum
  fitting, depth bias, and five-tap comparison filtering.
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

### Added

- Editor-core reconstruction slice: property revert and modified-state now cover every selected
  entity instead of only the primary selection; locked nodes are protected from inspector edits,
  gizmo transforms, component changes and viewport picking while their flags remain editable.

### Fixed

- Forest trees no longer render as horizontal streaks. Root cause: Blender's glTF exporter flips V,
  so billboard cards sampled the wrong atlas row upside down; additionally the cards were generated
  in Z-up coordinates, prefab trees were scaled up to 4x and their rotations used non-unit
  quaternions. Atlas cells now use an inset, trees are Y-up and ground-seated, and rotations are
  unit quaternions.
- The 3D overlay no longer rewrites its vertex buffer every frame when the selection is unchanged.
- Debug-only `CUBES_SELECT` preselection now survives opening the startup project.
- glTF/GLB base-colour textures now resolve through the texture's `source` image instead of using
  the texture index against the image list. Models whose texture and image indices differed loaded
  without textures; a regression test now covers that case.
- The 3D viewport now uses Godot's navigation scheme: right-drag orbits (the old code gated
  orbiting on a left-button drag flag, so right-drag did nothing), middle-drag pans along the
  camera's own axes, wheel-up zooms in (it used to zoom out), and hovering the viewport is enough to
  fly with W/A/S/D (Q/E vertical, Shift faster) — no mouse button has to be held. W/E/R transform
  shortcuts yield while the pointer is over the viewport, and navigation drags that leave the
  viewport keep working.
- The editor scene pass now uses wgpu's top-left viewport origin instead of an OpenGL-style
  bottom-origin calculation. This removes the black band above the 3D viewport and aligns the
  rendered scene with the egui viewport rectangle.
- The editor surface presentation mode follows the project `vsync` setting: `Fifo` when enabled and
  `AutoNoVsync` when disabled, instead of always forcing `Fifo`.
- The menu strip uses a slimmer frame and the toolbar/status-bar project labels truncate, preventing
  the project name from colliding with adjacent controls at narrow window widths.

### Changed

- The editor shell now has a separate menu strip (File, Edit, Project, View, Debug, Help) and a
  toolbar row, instead of one crowded bar. Menu labels use command titles and show accelerators.
- Scene-tree rows use ASCII type tags, visibility/lock toggles with tooltips, and contextual menus;
  hierarchy toggles are undoable and apply to the whole selection. The status bar is now the
  bottom-most panel and uses the shared panel frame.
- Fixed accelerators now include W/E/R for Move/Rotate/Scale, F2 for Rename, and F6/F8 for
  play/stop preview, matching familiar editor workflows while retaining text-input guards.
- Inspector name edits now commit once on Enter or focus loss instead of checkpointing per keystroke.
- Menus, toolbar actions, repeated hierarchy/inspector/bottom-panel actions, play controls, and
  welcome/template actions now route through the shared command registry. Fixed accelerators use
  exact modifiers: Ctrl/Cmd+K and Ctrl/Cmd+S work while a text field owns focus, while undo/redo,
  Delete, and F are suppressed there. Matched accelerators are consumed so Ctrl+K cannot also
  trigger egui's "delete to end of paragraph" action in a focused field.
- Fixed hierarchy/inspector/bottom-panel dimensions, active tabs, and visibility now persist per
  user. Dimension changes use a 300 ms debounce; visibility/tab changes save on the next editor
  frame; writes are atomic, and a final save runs when the editor closes.
- New projects now target the host OS/architecture instead of hardcoded `linux-arm64`.
- Output resolution, window resolution, internal render scale, and UI scale are separate project
  settings. New defaults are 1920×1080 output, 1280×720 window, and unit render/UI scales.
  Window dimensions and UI scale are applied by the current editor/runtime. Backend, renderer-wide
  shadows, and shadow resolution are applied as well; target FPS and VSync are
  standalone-runtime-only. Named quality presets are startup macros (`custom` keeps stored values),
  and the detected hardware tier is advisory. Internal/dynamic scale, output resolution, and MSAA
  remain reserved.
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

- The renderer previously ignored the requested backend policy during adapter selection. Project,
  editor, runtime, CLI, and benchmark paths now enforce their explicit API mask.
- Every non-software backend policy now rejects a CPU adapter instead of allowing a strict Vulkan,
  OpenGL, or Direct3D 12 request to silently select software rendering.
- Hardware classification now prefers physical core count over logical thread count, so a
  dual-core/4-thread legacy CPU is not promoted solely by SMT. Four physical cores with 16 GiB
  RAM now classify as mainstream rather than low-end.
- A missing Linux thermal directory now means unknown thermal data instead of aborting the complete
  hardware report.
- VSync-off now uses wgpu's `AutoNoVsync` fallback chain instead of requiring `Immediate`, which is
  unsupported on some valid surface backends.
- Disabled renderer-wide shadows now skip shadow-batch grouping, bounds expansion, and buffer
  uploads instead of only suppressing the depth draw.
- A failed project-settings manifest write now rolls back the in-memory values and keeps the
  settings draft open.
- The benchmark's default render context no longer disables its directional shadow pass; the
  refreshed Vulkan artifact records four shadow draw calls.
- Named quality presets now expand to concrete values when the editor/runtime starts, including
  when a preset was edited directly in the project file. Hardware tier remains advisory.
- Unknown manifest/render/scene extension fields are preserved, externally changed manifests block
  stale editor saves, and newer scene schema versions are rejected without modifying the file.
- Windows release startup failures now open a native error dialog instead of disappearing behind
  the GUI-subsystem process.
- An explicitly requested editor project that cannot be opened now fails startup instead of
  silently continuing with a blank Auto-backend editor.
- `vela-cli hardware` still prints its partial JSON report but now exits non-zero when the
  hardware probe fails.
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
- `cargo test --workspace --no-fail-fast` passed with 163 tests.
- `cargo clippy --workspace --all-targets -- -D warnings` passed.
- Windows Vulkan benchmark completed at 1280×720 with 512 instances, 30 warmup frames, and 300
  measured frames (0.3810 ms average, 0.7891 ms p95); raw output is in
  `docs/benchmarks/windows-vulkan.json`.
- Windowed runtime smoke selected the NVIDIA RTX 3060 Ti through Vulkan and logged scene draw
  metrics.
- Current Windows adapter probes succeeded for `auto` (Vulkan), OpenGL, Direct3D 12, and explicit
  software (Microsoft Basic Render Driver through D3D12). The software editor/runtime smoke stayed
  running and reported about 29.7 FPS under a 30 FPS project cap with shadows disabled; this is a
  smoke result, not a benchmark.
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
- A live Windows capture confirmed the new menu strip, toolbar row, scene-tree rows, and bottom-most
  status bar. The first capture showed egui's default fonts rendering the Unicode icon glyphs as
  missing-glyph boxes, so the shipped controls use reliable ASCII tags with tooltips instead.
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
- Editor preferences are per-user only; the fixed-dock layout and command palette are implemented,
  but there is no full project settings editor, true floating/reparentable docking, named workspace,
  icon set, or backup-count policy yet. Per-user gameplay binding overrides are also absent.
- The command palette, fixed accelerators, and fixed-dock persistence have automated coverage, but
  the full Windows pointer/keyboard acceptance pass for this slice has not yet been recorded.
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
