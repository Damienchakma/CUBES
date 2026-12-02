# Editor status

Status labels: Verified / Implemented / Not implemented.

Verified in real application workflows:
- Menu strip, toolbar, status bar, fixed dock layout with persistence.
- Scene tree: multi-select, rename, reparent, visibility/lock, filter.
- Descriptor-driven inspector with typed get/set/default/validate, filter, revert.
- FileSystem dock with UID/cache/import status, rescan, rescan shortcut, scene open.
- Output dock with timestamps/type filters/search, Profiler with CPU breakdown.
- Command palette, stable command IDs, shortcuts.
- 3D viewport navigation (orbit/pan/zoom/hover-to-fly), gizmo drags, overlay selection outlines.
- `--play` opens a project directly in play mode (window observed; rendering verified before RT experiment).
- Opening the forest no longer freezes: the hierarchy uses a one-pass child index with a
  200-row cap, and the per-frame bounds are cached.
- **Mouse look in play mode**: the mouse is captured when the game starts, so the
  camera follows the mouse without holding a button. Escape releases the mouse, a
  click in the viewport captures it again, and the play controls stay clickable.
  The vertical axis is no longer inverted: moving the mouse up turns the camera up.
  The sensitivity (radians per pixel) and an "invert vertical look" switch live in
  Editor Settings → Interface.
- **Godot-style visual language**: neutral grey panels, the blue accent of the Godot
  editor, Godot-style active tabs (accent text with an underline), and category
  headings in the inspector and the new docks.
- **Debugger dock** (bottom dock): the runtime errors of the open script, the problems
  found by the compiler, and the errors of the editor itself. "Run script" executes the
  open script in the same safe Lua sandbox the game uses and reports the line the
  error happened on.

Implemented but not fully verified:
- First-person play demo driven by the shared character controller, with terrain
  collision, realistic movement and swimming (`PLAYABLE_DEMO.md`).
- HDR post-processing controls in project settings.
- The strength of the wind that moves the vegetation, in project settings.
- The inspector's Water section, which shows and edits a `WaterVolume` component.
- Quality presets Low, Medium, High, Ultra and Cinematic in the project settings, with
  the legacy `Balanced` alias still loading.
- The Animation dock: a keyframe timeline over the clip model of
  `crates/vela-scene/src/animation.rs`, with tracks, keyframes and three interpolations.
- The Script dock: a script editor with the diagnostics of `vela-scripting::diagnose`.
- The fog of the world environment can follow the sky in the direction of the view,
  and can thin out with the height.

Not implemented:
- Floating/reparentable docks, named workspaces, light/dark theme switching.
- A skeleton editor and a bone animation pipeline.
- Breakpoints and call stacks in the script debugger (the dock reports errors and
  problems, but it cannot stop a script on a line).
- Node resource inheritance, signals inspector, prefab/subscene workflow.
- Drag-from-browser into viewport, asset thumbnails, full reimport pipeline.
- A GPU timing graph in the profiler (the runtime measures the GPU with timestamp
  queries; the editor does not show them yet).

See `RECONSTRUCTION_FEATURE_MATRIX.md` for the detailed Godot parity matrix.
