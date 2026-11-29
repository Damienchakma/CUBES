# Tutorial: build and play a small scene

## 1. Create a project

```bash
. "$HOME/.cargo/env"
cargo run -p vela-cli -- new-project /tmp/vela-demo "CUBES Demo"
cargo run -p vela-cli -- inspect-project /tmp/vela-demo
```

The starter scene has a first-person camera, a sun light, a blue cube with a physics body, and a
ground plane. It also owns a procedural daylight environment.

## 2. Edit it

For a double-clickable desktop app, run `desktop/install-desktop-app.sh` once and find **CUBES
Editor** in your application menu. It opens the starter scene; pass `--project /path/to/project` via
`~/.local/bin/cubes-editor-desktop` to open a specific project.

From a terminal:

```bash
cargo run -p vela-editor -- --project /tmp/vela-demo
```

- Click a node in the left scene tree or an object in the viewport to select it. Ctrl/Cmd-click
  toggles extra nodes and Shift-click selects a range; the status bar shows the selected count and
  all selected meshes are highlighted. Small near misses are accepted, empty space clears the
  selection, and camera drags do not change it. The primary node's data appears in the Inspector.
- Press F2 or right-click a tree row to rename it; Enter commits one undo step and Escape cancels.
  Drag selected rows onto another row to reparent them, or onto `Scene (root)` to move them to the
  root. Cycles and missing parents are rejected with a Console error. Use the `>`/`v` triangles to
  expand or collapse children, and the V/L buttons to toggle visibility/lock as undoable edits.
- Use Move, Rotate, or Scale in the toolbar (or press W/E/R). Drag the red X, green Y, or blue Z
  gizmo arrow or ring in the viewport to transform the primary selection. Drag
  position/rotation/scale values in the Inspector for precise numbers.
- Undo with Ctrl+Z (Command+Z on macOS) or Edit > Undo. Redo with Ctrl+Y, Ctrl+Shift+Z, or
  Edit > Redo. The shortcuts use exact modifiers and do not replace text while a field has focus.
- Use the Mesh dropdown to switch cube, sphere, plane, or cylinder.
- Use the Material color picker and sliders to edit base color, metallic, and roughness.
- The Inspector has a property filter: type a term such as "rough" or "sky" to keep only matching
  sections. Each changed property shows a small undo icon; click it to revert that property to its
  typed default as one undo step. When several nodes are selected, Inspector edits and gizmo drags
  apply to all of them as one undo step; values that differ between nodes are labelled "(mixed)".
- Use the World inspector to edit the procedural sky, ambient light, exposure, tone mapping, and fog.
- In the Light inspector, disable `Cast shadows` for a directional light when needed.
- In the Camera inspector, choose Fixed or First person controller behaviour.
- Use Add in the hierarchy to create an empty object, cube, plane, camera, or light.
- Right-drag in the viewport to orbit, middle-drag to pan, and scroll (wheel up) to zoom in. Hover the
  viewport and use W/S to move forward/back, A/D to strafe, Q/E for down/up, and Shift to move
  faster — no mouse button has to be held. While the pointer is over the viewport, W/E/R do not
  switch transform tools, matching Godot; use the toolbar to change tools. `F` focuses the primary
  selection, `Delete` removes the whole selection, and `F6`/`F8` start and stop the play preview.
- Press Ctrl+K (Command+K on macOS) to open the searchable command palette. Search matches command
  titles, categories, and stable command IDs; whitespace-separated terms are combined and every term
  must match. Use the arrow keys to choose, Enter to run, and Escape to dismiss. The palette remains
  available during play preview, while project-mutating commands are disabled there. Ctrl+K also
  works while a text field has focus without changing the field's text.
- File → Editor settings opens searchable Appearance, Interface, Project, Input Map, and AI & MCP preferences.
  Changes take effect after Apply; Cancel discards them. AI & MCP can add, edit, remove, enable, and
  trust stdio server configurations. Apply an enabled, trusted server, then use Connect to launch it
  and inspect its real tools/resources/prompts; Disconnect shuts it down. Only environment variable
  names are stored, never their values. Input Map edits the project `inputMap`: use Capture key for
  keyboard bindings, dropdowns for mouse/gamepad values, and Apply to save. The status bar shows the
  current project, modified state, mode, tool, selection, graphics adapter, and FPS. The Project
  page also shows the active startup policy, project backend, driver, discovered APIs, and advisory
  hardware tier. Its Graphics section edits backend, quality preset, renderer-wide shadows,
  shadow-map size, target FPS, and VSync; Apply writes these to `project.vela.json`. Named presets
  expand at startup into concrete values, while `custom` keeps the individual values. Backend and
  shadow-resource changes take effect after restarting the editor/runtime. Explicit software
  rendering is always labelled.
- Ctrl+1/2/3 switch the Assets, Console (Output), and Profiler bottom tabs. The Output shows UTC
  timestamps and type filters with counts, supports search and Clear, and collapses repeated
  messages. The profiler draws a rolling frame-time graph and reports per-frame UI, 3D render and
  overlay CPU times. Use a release build for normal work: an unoptimized debug build can drop from
  180 to ~48 FPS when the inspector fills with properties. The profiler reports actual FPS, frame time,
  draw calls, triangles, instances, and graphics adapter. Hierarchy/inspector widths, bottom height,
  active tabs, and panel visibility are stored per user and restored on the next editor start.
- The editor uses one shared visual language across the toolbar, hierarchy, inspector, bottom panel,
  status bar, and settings: consistent headings, tabs, buttons, search fields, empty states, and
  status pills. The settings window uses a category sidebar; Input Map places the action list beside
  the selected action's binding editor.
- `Ctrl+S` (Command+S on macOS) or File → Save scene writes `scenes/main.velascene` atomically.
  Saving is disabled while play preview is active.

## 3. Add a script

Create `/tmp/vela-demo/scripts/player.lua`:

```lua
function on_start()
    print("CUBES demo started")
end

function on_update(entity, delta)
    _G.last_delta = delta
end
```

Run the runtime from the project directory or pass the path:

```bash
cargo run -p vela-runtime -- /tmp/vela-demo
```

The runtime loads sorted `scripts/*.lua`, calls `on_start`, calls `on_update` for each entity, and
logs a runtime frame-rate report every two seconds. The physics cube falls and settles on the
starter ground. The runtime uses the project's graphics backend, VSync mode, target-FPS limit, and
shadow settings.

For a camera using the **First person** controller mode:

- `WASD` moves relative to camera yaw.
- The mouse looks around; Arrow keys or the right stick provide an alternate look axis.
- The left stick moves when a gamepad is connected.
- `Shift` or gamepad East sprints.
- `Space` or gamepad South is mapped to the `jump` action; character jumping is not implemented yet.
- `E` or gamepad West is mapped to the `interact` action; no interaction system consumes it yet.
- `Escape` or gamepad Start releases the cursor; click the viewport to confine it again.

Bindings live under `inputMap` in `project.vela.json`. Older projects without that field receive the
default map when opened. Keyboard bindings use exact canonical physical-key identifiers such as
`KeyW`, `Digit1`, `F12`, `ArrowLeft`, and `ShiftLeft`; aliases are rejected when the project is
loaded. The validation/rebinding API and Editor Settings → Input Map both detect conflicts.

## 4. Import an asset

Drag files into an open project editor, or type an absolute file path into Assets → Import path and
press Import. Supported extensions are `png`, `jpg`, `jpeg`, `webp`, `ktx2`, `gltf`, `glb`, `obj`,
`wav`, `ogg`, `mp3`, `velascene`, and `lua`. Files are checksummed and copied into `assets/`; a
repeated name gets a numeric suffix instead of overwriting the existing asset. Dropped `.glb` and
`.gltf` files also create a selected scene entity; other supported assets only appear in the Assets
browser. Unsupported drops are reported in the Console.

The Assets tab is a project FileSystem: it lists the project tree with expandable folders, a
filter, dependency counts and import status, and it is backed by a cached scan of the project
(`Rescan`, or Ctrl+R, refreshes it). Every file has a stable `uid://` identifier, and the scan
records the assets each file depends on — a GLB reports the buffers and textures it uses, so a
changed texture is visible as a dependency change. Double-click a `.glb`/`.gltf` entry to add it to
the scene, or select it and press `Open`. Double-clicking a `.velascene` opens it as the current
scene; unsaved changes must be saved first.

For `gltf` and `glb`, every mesh primitive is loaded to the GPU and rendered; a model with several
primitives becomes several scene entities, each with its own material and texture. `.gltf` files
also copy their external `.bin` and image files into the project. Importing a model while an object
is selected assigns the new asset to that object's Mesh component. You can also type a
project-relative path such as `assets/model.gltf` (or `assets/model.gltf#1` for a specific
primitive) into the Mesh → Asset field in the Inspector.
glTF geometry and materials are applied automatically: base colour, normal, packed
metallic/roughness, occlusion and emissive maps are all imported, uploaded with the correct colour
space and sampled by the renderer. Metallic/roughness factors and the five map paths appear in the
Material inspector and can be edited. Textures get a full mip chain, so large downloaded forest or
foliage assets do not shimmer at a distance.

Foliage cards use an adjustable alpha discard threshold and a double-sided cutout pipeline. The
atlas debug mode ( `-forest-atlas-test --debug` ) renders one tree per cell with cell boundaries
marked, which is useful when diagnosing UV problems.

Photorealism still depends on the renderer's remaining gaps: there is no image-based lighting,
point/spot/area lights or HDR post-processing yet, and glTF skins/morph targets/animations are not
imported. Audio files are stored and listed but not yet used by the runtime.

## 5. Use MCP

Start the server with the workspace root that may contain projects:

```bash
cargo run -p vela-mcp -- /tmp
```

Ask an MCP client to call `vela_project_info` with `project: /tmp/vela-demo`, then
`vela_list_entities`, `vela_create_entity`, or `vela_read_asset`. See [MCP.md](MCP.md).
