# CUBES autonomous development log

Newest first. This mission log records investigations, decisions, changes,
tests and known issues; the full dated history stays in `docs/PROGRESS.md`.

## 2026-12-16 - master mission intake

Repository state: `main`, HEAD `248691b`, tree clean except the
pre-existing untracked `projects/Dark Fantasy Village/.vela/` cache. The
editor was open from the user's request (do not terminate it).

Understanding phase was already completed this session via
`docs/product/CURRENT_CAPABILITY_AUDIT.md` (140 rows, read-only, with
file:line evidence) and the Dec-15 audits; this mission adds the maps in
`docs/architecture/` and the plan in `docs/roadmap/`.

### Landed this session (commits)

- `dc27f5c` render: `view_distance` (2000 m default) and `foliage_distance`
  (420 m) replace the hardcoded 160 m editor / 420 m runtime cutoffs; editor
  reach is `min(camera far, view distance)`, independent of zoom; runtime
  grid follows; Project graphics fields; investigation report + before/after
  captures.
- `6f3b855` ui: dock content claims its panel (`fill_dock`) so dragged sizes
  survive; Settings footer laid out first (bottom-up) instead of a guessed
  reserve. Headless egui tests on the real UI.
- `d560a9d` ui(selection): viewport presses require the pointer over the
  viewport on its own layer; Esc clears selection as the lowest-priority Esc
  layer.
- `248691b` content(forest): Emerald Horizons rebuilt as a generated forest,
  iterations 1-3 recorded with captures and honest scores.

### Settings window growth (P0, open)

Measured on the real UI (headless egui, 1280x800):
- Recorded window geometry grows exactly 4 pt/frame while idle, from
  880x608 to the 86% screen cap (880x688), then stops.
- The resize drag itself works and the size sticks after release.
- Ruled out by experiment: `window_margin` (same growth with zero margin),
  the active tab content (same growth with the body replaced by a label),
  the body-height reserve (same growth with a fixed body height), and the
  stored-geometry feedback (same growth with a constant placement).
- The remaining suspect is egui 0.37 `Resize`'s
  `desired_size.max(last_content_size)` ratchet, where the measured content
  rect is 4 pt larger than the area. A real fix needs the exact source of
  the 4 pt; a clamp is explicitly rejected by the mission.

### Tests and builds

- `cargo test -p vela-editor`: 207 passed.
- `cargo test -p vela-core -p vela-renderer -p vela-runtime -p vela-editor`:
  30 / 119 / 33 / 203 at the render-distance commit; editor alone 207 after
  the later additions.
- `cargo clippy -p vela-editor --all-targets -- -D warnings`: clean.
- `cargo fmt --all -- --check`: clean at commit time.

### Runtime verification

- Runtime distance ladder (Dark Fantasy Village, hidden benchmark,
  3 frames, same poses): before, presences and most houses gone at 500 m
  and terrain only at 900 m; after, village + presences persist at both.
  Captures in `docs/evidence/render-distance/`.
- Forest captures v1-v3 in `docs/evidence/emerald-forest/` (runtime
  screenshot mode, 3 frames, ~5-7 s each).

### Known issues carried forward

- Settings idle growth (above).
- No LOD: distant objects draw full detail up to the view distance.
- Editor visual pass for the new view distance owed.
- Crash trigger unproven; audio/playthrough/beginner session unverified.

## 2026-12-17 - Render Lab full-scene integration (603f487)

- The Render Lab queue rendered only the terrain/sky/water proof
  (`vela_scene::render_landscape`) while the full-scene CPU renderer was
  CLI-only. The queue now carries a `SceneRenderJob` (flattened snapshot +
  scene camera + render settings) and the worker calls
  `vela_scene::render_scene`; outputs are `scene-*.png` and the gallery chip
  says "full-scene render (CPU)".
- Snapshot geometry comes from the shared `vela_renderer::ProjectMeshProvider`
  (the same code the realtime renderer draws), built at queue time.
- Tests: `queued_render_runs_on_the_worker_and_survives_workspace_switches`
  runs the whole pipeline (snapshot -> render_scene -> PNG -> gallery state)
  on the worker thread; the queue-state tests were ported to the new payload.
  `cargo test -p vela-editor` 207 passed; clippy -D warnings and fmt clean.
- Owed: an interactive click-through in the running editor (the automated
  worker test covers the pipeline but not the button).
