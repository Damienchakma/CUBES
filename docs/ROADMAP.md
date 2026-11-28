# Roadmap

This roadmap prioritizes a coherent, testable creation workflow over a long list of disconnected
features. Features are marked complete after implementation, focused validation, and documentation;
a milestone is marked completed only after a stable local milestone commit.

## Milestone A/B — reference study and editor redesign (core complete; follow-ups remain)

- [x] Obtain official Godot 4.7.2-stable release/source outside CUBES and verify the checksum/tag.
- [x] Run the real Godot editor, inspect the 3D workspace, and study relevant source architecture.
- [x] Publish `docs/GODOT_COMPARISON.md` with an honest feature matrix and adopted/rejected ideas.
- [x] Establish `apps/vela-editor/src/design.rs` with shared tokens and reusable components.
- [x] Apply the design system to toolbar, hierarchy, inspector, bottom panel, status bar, settings,
  and Input Map page.
- [x] Replace cramped fixed settings columns with computed responsive columns, add detail scrolling,
  unique egui IDs, wrapped action buttons, grid-based analog editors, and clearer empty states.
- [x] Verify the redesigned UI in a live Windows build with before/after captures.
- [ ] Add a consistent icon set and full typography scale.
- [x] Add true multi-selection, inline rename, and validated reparenting.

**Acceptance:** live Windows screenshots, focused tests, full workspace validation, and honest
documentation. Hardware-tier and gameplay gaps remain explicitly listed below.

## Milestone D — command routing and fixed-dock foundation (in progress)

- [x] Implement the central command registry, fixed keyboard accelerators, shared executor, and
  searchable Ctrl/Cmd+K palette.
- [x] Implement editor-preference schema 2 with a separately versioned fixed-dock layout (currently
  fixed-dock schema 1).
- [ ] Complete and record the Windows palette/layout acceptance pass.
- [ ] Re-run validation and create the stable local milestone commit.

## Milestone E — Godot-familiar editor interactions (in progress)

- [x] Separate menu strip and toolbar with command titles, accelerator hints, and grouped play controls.
- [x] Scene-tree multi-selection (Ctrl/Cmd toggle, Shift range), F2/context rename, and drag reparent
  with batch cycle validation and one undo transaction each.
- [x] Undoable hierarchy visibility/lock toggles, ancestor-preserving hierarchy filter, and a
  bottom-most status bar using the shared panel frame.
- [x] Typed property descriptors driving the inspector filter, collapsible sections, and per-property
  revert actions with one undo checkpoint each.
- [x] Multi-node property editing, component changes, and relative gizmo transforms across the
  selection with one undo checkpoint each.
- [ ] Record the Windows pointer/keyboard acceptance pass for the new interactions.
- [ ] Create a stable local milestone commit after the final validation suite.

## Milestone C — capability-driven graphics (completed)

- [x] Classify hardware Tier A–D from physical/logical CPU capability and installed memory
  without model-name matching.
- [x] Add explicit `auto`, Vulkan, OpenGL, Direct3D 12, Metal, and software backend policies.
- [x] Refuse silent software selection in automatic mode and label explicit software rendering.
- [x] Report selected/driver/backend/device type, discovered APIs, limits, and features.
- [x] Add backward-compatible project graphics fields: backend, quality preset, renderer-wide
  shadows, shadow resolution, target FPS, and VSync.
- [x] Apply backend selection and shadow enable/resolution in the editor/runtime; apply target FPS
  and VSync in the standalone runtime.
- [x] Treat named quality presets as startup macros and keep the detected hardware-tier
  recommendation advisory.
- [x] Probe Vulkan, OpenGL, Direct3D 12, and explicit WARP software adapters on the current Windows PC.
- [ ] Add an offscaled internal render target so `internalRenderScale` is real.
- [ ] Add multisampled scene targets so `msaaSamples` is real.
- [ ] Probe the exact legacy Intel machine and record driver/API/OS evidence.
- [ ] Benchmark a representative scene and the 60 FPS objective on that machine.

**Acceptance:** deterministic tests, real Windows adapter probes, graceful backend errors, honest
documentation. Native OpenGL 2.1 support is not promised by the current wgpu renderer.

## Milestone 3 — reusable gameplay systems (in progress)

### Completed in the current increment

- [x] Windows desktop app installer with Desktop and Start-menu shortcuts.
- [x] Scene-owned world environment with procedural/solid/gradient sky.
- [x] Environment inspector with ambient, exposure, tone mapping, and fog.
- [x] Directional shadow map with fitted frustum and filtered comparison sampling.
- [x] Edit/play renderer separation and explicit grid policy.
- [x] Serializable action map with keyboard, mouse, gamepad, and analog bindings.
- [x] Canonical keyboard names, duplicate/cross-action conflict detection, and aggregate edge/held
  runtime state.
- [x] First-person camera controller with camera-relative movement and mouse/gamepad look.
- [x] Editor shadow switch, gesture-level environment undo, and project UI-scale refresh.
- [x] Renderer-aligned viewport picking with near-miss tolerance, imported-mesh bounds, and
  click-versus-drag handling.
- [x] Windows manual selection pass covering empty space, hierarchy selection, gizmo dragging,
  orbit, and pan; wheel-zoom math remains automated-only evidence.
- [x] Native editor file drops with project-local asset copies, GLB/GLTF scene instances, duplicate
  naming, and explicit unsupported-file errors.
- [x] Versioned per-user editor preferences with atomic saves, searchable settings Apply/Cancel,
  theme/UI scale, panel visibility, autosave, and recent projects.

### MCP connection manager

- [x] Add a per-user MCP server registry with validated add/edit/remove/enable/trust.
- [x] Keep secrets out of project files by storing only allowed environment variable names and
      requiring explicit trust before enabling a server.
- [x] Add real stdio connection lifecycle/status, capability inspection, and bounded graceful
  shutdown.
- [ ] Add an extensible AI assistant that uses connected MCP tools with explicit permissions.
- [ ] Improve `vela_*` tools with validation, typed mutation, and destructive-action confirmation.

**Acceptance:** automated config/lifecycle/security tests, a Windows manual connection pass, and
honest documentation of supported transports and unverified platforms.

### Following slice — player movement and collision

- [ ] Add a player/capsule component with gravity and ground detection.
- [ ] Add camera collision so the near plane does not clip through world geometry.
- [ ] Add input buffering for jump-like actions.
- [ ] Expose controller state and actions to scripts through a stable API.
- [ ] Add a physical-gamepad verification checklist and capture results on real hardware.

**Acceptance:** automated controller/physics tests, a repeatable runtime scene, and a Windows manual
pass with keyboard plus a physical controller.

## Milestone 4 — editing and authoring

- [x] Input Map editor: list actions/bindings, capture a replacement, show conflicts, reset defaults,
  and save the project manifest atomically.
- [x] Hierarchy multi-selection, inline rename, and validated reparenting (implemented in Milestone E).
- [ ] Per-user binding overrides separate from project defaults.
- [ ] Material slots for normal, metallic-roughness, occlusion, and emissive maps.
- [ ] Import report with mesh, material, texture, and unsupported-feature details.
- [ ] Multi-node gizmo transforms, snapping, and multi-axis gizmos.
- [ ] True draggable/floating/reparentable docks and named workspaces; fixed-dock persistence is
  already implemented.
- [ ] Prefab/scene-instance workflow with deterministic IDs and overrides.
- [ ] More templates: first-person, third-person, top-down, platformer, racing, puzzle, survival,
  and exploration.

## Milestone 5 — animation and live content

- [ ] Animation clips, tracks, curves, and an editor timeline/dope sheet.
- [ ] Skeletal mesh rendering and glTF animation import/playback.
- [ ] Audio buses, 2D/3D sources, looping, variation, and beat synchronization.
- [ ] Particle emitters and preview controls.
- [ ] Terrain authoring and height/splat material workflow.
- [ ] Navigation mesh authoring/querying.
- [ ] UI authoring with anchors, safe areas, input focus, and responsive scaling.

## Milestone 6 — rendering quality

- [ ] Local point/spot lights and clustered or forward light limits.
- [ ] HDRI/image-based lighting and reflection probes.
- [ ] Cascaded shadows or a quality-tiered shadow strategy.
- [ ] Contact shadows, SSAO, bloom, colour grading, anti-aliasing, and post-processing.
- [ ] Texture compression and streaming budgets.
- [ ] GPU timestamp profiling and dynamic resolution/quality controls.
- [ ] Asset and draw-call budgets exposed in the editor.

## Milestone 7 — export and interoperability

- [ ] Deterministic project export and relaunch outside the source tree.
- [x] Packaged Windows desktop application shortcut/install path (unsigned local installer).
- [ ] Linux `.deb`/AppImage and ARM64 package, including a current Raspberry Pi validation.
- [ ] macOS application bundle and notarization path.
- [ ] Roblox interchange/assistant workflow.
- [ ] Blender add-on/interchange workflow.
- [ ] C++/Rust plugin SDK with a stable engine API.

## Cross-cutting requirements

Every milestone must preserve:

- `project.vela.json`, `*.velascene`, `vela://` resources, `vela_*` tools, and `vela-*` crate names.
- Optional/defaulted serialization for old projects and scenes.
- Atomic writes, project sandboxing, and no secret-bearing generated files.
- Cross-platform code without pretending that an unbuilt platform is supported.
- Automated tests plus documented manual/hardware verification.
- Honest [STATUS.md](STATUS.md), [BENCHMARKS.md](BENCHMARKS.md), and [CHANGELOG.md](CHANGELOG.md)
  updates.

## Deferred or intentionally excluded

- A rewrite to a third-party engine framework.
- Force-pushes or destructive Git history changes.
- Shipping a feature name before the corresponding implementation and verification exist.
- Treating a backgrounded runtime frame rate as a benchmark.
