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

Implemented but not fully verified:
- First-person play demo driven by the shared character controller, with terrain
  collision, realistic movement and swimming (`PLAYABLE_DEMO.md`).
- HDR post-processing controls in project settings.
- The inspector's Water section, which shows and edits a `WaterVolume` component.
- Quality presets Low, Medium, High, Ultra and Cinematic in the project settings, with
  the legacy `Balanced` alias still loading.

Not implemented:
- Floating/reparentable docks, named workspaces, light/dark theme switching.
- Animation timeline/dope sheet, skeleton editor, script editor with diagnostics.
- Node resource inheritance, signals inspector, prefab/subscene workflow.
- Drag-from-browser into viewport, asset thumbnails, full reimport pipeline.
- Debugger breakpoints/call stacks, GPU timing graph.

See `RECONSTRUCTION_FEATURE_MATRIX.md` for the detailed Godot parity matrix.
