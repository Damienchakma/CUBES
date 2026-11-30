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

Implemented but not fully verified:
- Third-person play demo with terrain collision, sprint and jump (`PLAYABLE_DEMO.md`).
- HDR post-processing controls in project settings.

Not implemented:
- Floating/reparentable docks, named workspaces, light/dark theme switching.
- Animation timeline/dope sheet,骨骼 editor, script editor with diagnostics.
- Node resource inheritance, signals inspector, prefab/subscene workflow.
- Drag-from-browser into viewport, asset thumbnails, full reimport pipeline.
- Debugger breakpoints/call stacks, GPU timing graph.

See `RECONSTRUCTION_FEATURE_MATRIX.md` for the detailed Godot parity matrix.
