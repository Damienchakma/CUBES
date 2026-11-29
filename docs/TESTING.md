# Testing

## Current result

The current tree was validated on Windows 11 x86_64 on 2026-11-28:

```text
cargo fmt --all -- --check                                      PASS
cargo check --workspace --all-targets                           PASS
cargo test --workspace --no-fail-fast                           PASS (163 tests)
cargo clippy --workspace --all-targets -- -D warnings           PASS
cargo run --release -p vela-bench -- ... --backend vulkan       PASS
```

The Windows Vulkan benchmark used 512 instances, 30 warmup frames, and 300 measured frames. A
windowed runtime smoke run selected the RTX 3060 Ti and logged scene draw metrics. The Windows
desktop installer was also run successfully; its Desktop shortcut opened a responsive editor. An
explicit-software project launched both editor and runtime through Microsoft Basic Render
Driver/D3D12; the runtime reported its software adapter, disabled shadow draws, and a ~29.7 FPS
frame-rate report under a 30 FPS project cap. That smoke value is not a benchmark.

## Prerequisites

- Rust stable 1.95 or newer (validation used 1.100.0).
- A GPU and driver supported by wgpu. Vulkan is the current verified path.
- On Linux/BSD, the Gilrs gamepad backend additionally needs `pkg-config` and `libudev` development
  files.

```bash
cargo --version
rustc --version
```

## Automated test layers

| Layer | Location | Coverage |
|---|---|---|
| Property descriptor tests | `apps/vela-editor/src/properties.rs` | Unique descriptors, label/section/default matching, and section filtering |
| Core unit tests | `crates/vela-core/src/project.rs`, `crates/vela-core/src/preferences.rs` | Project creation, defaults, legacy manifests, sandbox paths, typed graphics defaults/startup presets, extension-field preservation, external-change refusal, versioned editor preferences, schema-1 preference migration, editor-preference schema 2 with a separately versioned fixed-dock layout (schema 1), fixed-dock round trips/future fallback, null-field safety, atomic writes, validation, recent-project bounds, MCP registry validation/trust/persistence |
| Input unit tests | `crates/vela-input/src/lib.rs` | Serialization, canonical keyboard names, aggregate edge/held state, axis/deadzone, mouse delta, validation/rebind conflicts |
| Scene unit tests | `crates/vela-scene/src` | Hierarchy, parent validation, self/descendant cycles, missing parents, atomic batch reparent, combined-change cycles, environment fallback, legacy camera/shadow defaults, starter scene, future-schema rejection, extension-field preservation |
| Renderer unit tests | `crates/vela-renderer/src` | Camera inverse, primitives, glTF geometry/texture, environment context, shadow bounds, backend-policy parsing/mapping, native/software rejection |
| Platform unit tests | `crates/vela-platform/src/lib.rs` | Capability-based Tier A–D classification, quality policy, and missing Linux thermal-root fallback |
| Editor state, command, and design tests | `apps/vela-editor/src/state.rs`, `apps/vela-editor/src/commands.rs`, `apps/vela-editor/src/app.rs`, `apps/vela-editor/src/design.rs` | Renderer-aligned/off-center picking, near-miss tolerance, imported bounds, empty-space clearing, click/drag threshold, wheel zoom, gizmos, undo/redo, continuous environment edits, UI-scale sanitisation, play restore, file-drop import/model entity/duplicates/unsupported/missing project, settings Apply/Cancel/reset, invalid input-map Apply keeps the draft open, project graphics persistence/failed-save rollback/external-change refusal, recent projects, autosave gating, input-map capture/conflict/persistence, command ID/shortcut uniqueness and a stable-ID snapshot, palette filtering/reset, keyboard selection that skips disabled commands, shortcut consumption in focused text fields, disabled execution, play-mode enablement, close-editor exit request, central failure logging, schema-1 preference migration with a safe rewrite, fixed-dock persistence, Ctrl/Shift selection sets, one-checkpoint rename/delete/duplicate/reparent, batch reparent rejection without checkpoint, undoable hierarchy flags, per-property default detection/revert with undo, multi-node setter/component edits with one checkpoint, relative gizmo deltas for every selected entity, mixed-value detection, and semantic design colours |
| Asset test | `crates/vela-assets/src/lib.rs` | Import copy, checksum, and collision-safe duplicate naming |
| Desktop installer | `desktop/install-desktop-app.ps1` | Release build, per-user install, Desktop/Start-menu shortcuts |
| Runtime unit tests | `apps/vela-runtime/src/controller.rs`, `apps/vela-runtime/src/main.rs` | First-person yaw/pitch round trip, camera-relative movement, hierarchy conversion, canonical physical-key names, target-FPS interval, and VSync presentation fallback |
| Scripting test | `crates/vela-scripting/src/lib.rs` | Lua lifecycle hooks |
| MCP tests | `crates/vela-mcp/tests/stdio.rs`, `crates/vela-mcp/tests/client_lifecycle.rs`, `crates/vela-mcp/src/client.rs` | Real stdio child process, tools/resources/prompts, sandbox rejection, client connect/capability/disconnect, spawn failure, trust gating |
| ECS tests | `crates/vela-ecs/src/lib.rs` | Sparse lookup, generation reuse, component round trip |

Run one package while iterating:

```bash
cargo test -p vela-input
cargo test -p vela-renderer
cargo test -p vela-mcp --test stdio
```

Run the complete suite:

```bash
cargo test --workspace --no-fail-fast
```

`--no-fail-fast` is intentional for milestone validation: one broken package must not hide failures
in the remaining workspace crates.

## Manual checks

These checks complement, rather than replace, automated coverage.

### Editor

1. Run `desktop/install-desktop-app.ps1`, launch **CUBES Editor** from the Desktop shortcut, and
   confirm the welcome screen opens without a console window.
2. Open/create a project and confirm the scene hierarchy, inspector, assets, console, and profiler.
3. Change `render.uiScale` in the manifest, reopen the project, and confirm the editor UI scale
   refreshes without restarting the application.
4. Change Object and World inspector values; confirm the viewport updates.
5. Click the visible centre of an object and then click a few pixels from its rendered silhouette;
   confirm the same nearby object is selected rather than the ground behind it.
6. Click empty viewport space and confirm the current selection is cleared.
7. Press and drag in the viewport; confirm the camera orbits but the selection does not change.
8. Select the same object from the hierarchy and drag a coloured gizmo axis; confirm the object moves
   and the transform inspector updates.
9. Right-drag and scroll in the viewport; confirm pan and zoom respond without changing selection.
10. Edit sky/ambient/exposure/tone mapping/fog; confirm one gesture creates one undo entry and undo
    and redo restore the environment.
11. Toggle the directional light's `Cast shadows` option and confirm the shadow pass changes.
12. Move/rotate/scale an entity and verify the scene remains dirty until saved.
13. Enter play mode; confirm editor panels, grid, gizmos, and selection highlighting disappear and the
    scene camera is used.
14. Stop play mode and confirm the edited scene is restored.
15. Drag a `.glb` file from Windows Explorer into the editor; confirm it is copied into `assets/`, a
    selected mesh entity appears in the hierarchy/viewport, and the scene is dirty. Drag the same
    file again and confirm a numbered copy is created instead of overwriting. Drag an unsupported
    file and confirm the Console reports the failure.
16. Open File → Editor settings; change theme, UI scale, panel visibility, and autosave; confirm
    Apply persists them across an editor restart and Cancel discards a draft. Open a project and
    confirm File → Open recent lists it.
17. Open the toolbar MCP button or Editor Settings → AI & MCP; add a stdio server, confirm trust is
    required before enabling, Apply, then use Connect/Disconnect and confirm status plus discovered
    capability names. A failed command should show an error instead of connecting.
18. Open Editor Settings → Input Map; capture a new physical key for an action, confirm a conflicting
    binding is rejected, reset defaults, and confirm Apply writes `inputMap` to `project.vela.json`.
19. Confirm the redesigned shell uses one visual language: consistent toolbar buttons, panel
    headings, tabs, search fields, empty states, and status pills. Open each settings page and the
    Input Map page; confirm no clipping, overlap, or egui ID-collision warnings.
20. Open Editor Settings → Project → Graphics; confirm the selected adapter, active startup
    policy, project backend, driver, discovered APIs, and advisory hardware tier are visible.
    Change backend/quality/shadow settings, Apply, and confirm `project.vela.json` contains the typed
    values. Restart and confirm the project backend is active; software mode must be visibly
    labelled.
Steps 21–30 are the pending Windows acceptance checklist for the command/palette/fixed-dock,
scene-tree, generic-inspector, and multi-node editing slices; they are not part of the recorded
manual evidence for this baseline.

21. Press Ctrl+K (Command+K on macOS), search for a command, use the arrow keys and Enter, and
    confirm the selected action runs. Repeat while a text field owns keyboard focus; Delete, F,
    Ctrl/Cmd+Z, and either redo accelerator (Ctrl/Cmd+Y or Ctrl/Cmd+Shift+Z) must not mutate the
    scene, while Ctrl/Cmd+K and Ctrl/Cmd+S still work and typing is not lost.
22. Resize the Hierarchy and Inspector panels and the bottom panel; switch the bottom and inspector
    tabs; restart the editor and confirm the dimensions and active tabs are restored.
23. Toggle each panel's visibility, restart, and confirm the visibility is restored. Confirm the
    preference file still uses atomic replacement and contains schema version 2.
24. Load a copy of a schema-1 preference file and confirm panel visibility, recent projects, and MCP
    entries survive while the saved copy advances to schema 2 with safe fixed-dock defaults.
25. Open the menu strip and confirm File/Edit/Project/View/Debug/Help labels show accelerators; verify
    W/E/R switch Move/Rotate/Scale and F6/F8 start/stop the play preview.
26. Ctrl/Cmd-click two scene-tree nodes, then Shift-click a third; confirm the highlighted set and the
    status-bar selection count, and that Delete or Duplicate acts on the whole set as one undo step.
27. Press F2 on a node, rename it, press Enter, and confirm one undo step restores the old name. Drag
    a node onto another node and onto `Scene (root)`; confirm cycle attempts are rejected and logged.
28. Confirm a filtered hierarchy retains ancestor rows, disclosure triangles expand/collapse children,
    and visibility/lock toggles are undoable from either the tree or the inspector.
29. Type "rough" in the inspector filter and confirm only matching sections remain; change Roughness,
    use the revert icon, and confirm one undo step restores the previous value.
30. Select two nodes with different transforms; confirm "(mixed)" labels, drag a gizmo axis, and check
    both nodes move by the same delta with one undo step. Change a material property and confirm it
    applies to both selected nodes and one undo restores both.

Current desktop-app evidence on Windows: the release editor installed at
`%LOCALAPPDATA%\Programs\CUBES\CUBES Editor.exe`, Desktop and Start-menu shortcuts were created,
and the Desktop shortcut launched a responsive `CUBES Editor` window without a console window.

Current MCP-client evidence: `crates/vela-mcp/tests/client_lifecycle.rs` spawns the real
`vela-mcp` binary over stdio, performs a real initialize, discovers tools/resources/prompts, and
disconnects cleanly. The Windows editor AI & MCP page was rendered in a live run; automated pointer
clicks did not reliably target the Connect button, so that exact gesture is not claimed as manually
verified. The redesigned editor shell, settings window, and Input Map page were captured from a live
Windows build: `cubes-ui-window2.png`, `cubes-settings-final.png`, and
`cubes-inputmap-clean.png` in the temporary capture directory. The Input Map capture is clean; an
intermediate capture exposed duplicate egui ScrollArea IDs, which were fixed with explicit
`id_salt` values.

Current selection-pass evidence on Windows: an approximately 5 px near miss selected the cube,
empty space left it deselected, an orbit drag produced 136,379 changed viewport pixels but zero
Inspector pixels, hierarchy selection produced 41,537 Inspector pixels, gizmo dragging changed the transform field
and nearby viewport pixels, and right-drag panning changed 75,917 viewport pixels. A synthetic
Windows wheel event did not reach winit, so wheel zoom is covered by deterministic tests rather
than counted as physical manual evidence. Synthetic Explorer-to-editor drag gestures likewise did
not reach winit's OLE drop target in this environment; file-drop behaviour has deterministic state
tests but no physical-drop claim.

### Runtime and input

1. Launch a project whose camera controller is `FirstPerson`.
2. Confirm WASD moves relative to camera yaw and the mouse changes yaw/pitch.
3. Confirm Arrow keys/right stick can look and the left stick can move.
4. Press Escape and confirm the cursor is released; click and confirm it is confined again.
5. Focus the window with a key held, move focus away, and confirm the key does not remain stuck.
6. With a physical controller available, verify button edges, stick deadzone, diagonal normalization,
   reconnect/disconnect, and that the correct controller is active.

### Rendering

1. Confirm the procedural sky, horizon, sun, ambient response, fog, and tone mapping in the editor.
2. Enable/disable `cast_shadow` on a directional light and inspect receivers from multiple angles.
3. Run `vela-cli hardware --backend auto`, `opengl`, `d3d12`, and `software`; confirm each report
   identifies the requested backend, actual adapter/backend, and software status without claiming
   that adapter discovery is a rendering benchmark.
4. Run the benchmark and save raw JSON before interpreting it.

## Platform matrix

| Platform | Current build | Current run | Current automated tests | Notes |
|---|---|---|---|---|
| Windows 11 x86_64 | Yes | Editor/runtime/benchmark/desktop shortcut; Vulkan/OpenGL/D3D12/software adapter probes | Yes | Vulkan render verified; other APIs discovery-only |
| Linux x86_64 | Not run | Not run | Not run | Code paths exist; current tree unverified |
| Linux aarch64 / Raspberry Pi 5 | Not run | Not run | Not run | Historical baseline only; current Gilrs/shadow/environment code unverified |
| macOS | Not run | Not run | Not run | winit/wgpu code is portable in intent; no claim |
| Windows ARM64 | Not run | Not run | Not run | No claim |

Unit tests are platform-independent where possible, but the table above records where the **whole
workspace** was actually compiled and run. A passing test on Windows does not validate a platform
API or GPU path.

## Adding a test

- Put deterministic logic tests next to the implementation.
- Add compatibility tests when a serialized field is introduced or its default changes.
- Use an assert-based self-check for every new parser, branch, or migration path.
- Avoid tests that require a real GPU or physical controller in the default unit suite.
- When a feature needs hardware, document both the automated boundary and the manual checklist.
