# Next session — state at 2026-12-16 master reset (HEAD d560a9d and later)

Read PROGRESS.md (latest entries first) and TASKS.md (Phase 6 is the
master-reset board). Evidence for the GPU pass:
docs/evidence/gpu-pass-2026-12-16/FINDINGS.md. Capability audit:
docs/product/CURRENT_CAPABILITY_AUDIT.md.

## Hard rules (unchanged)

- Never shut down/reboot/sleep/log out/power-cycle the computer.
- No driver/BIOS/clock/voltage/power-limit/fan changes. No stress tests.
- GPU IS authorized for normal controlled dev/verification (user lifted
  CPU-only on 2026-12-16): read-only nvidia-smi before/after captures,
  short bounded runs, stop on device-lost/instability. One GPU job at a time.
- Nature Forest is permanently banned (removed; never restore/use).
- Commit locally only. Never push/publish/submit without user approval.
- Workspaces are exactly Studio / World Lab / Render Lab / Game Studio.
  AI config lives in Settings → AI & Automation (no AI Studio tab).
- Never write "Unreal-level" in submission materials.

## Master reset direction (2026-12-16)

- Dark Fantasy Village is retired as flagship (source kept, no deletion).
- New flagship: realistic forest named `Emerald Horizons`, assembled in
  CUBES itself, five recorded visual iterations, independent visual review,
  per-asset licence records. The old `projects/Emerald Horizons` terrain
  showcase is not the new project.
- P0 first: panel resizing, selection, disappearing geometry, crash,
  renderer visual verification.

## Done this session (do not rediscover)

- Render distance (dc27f5c): editor reach was zoom-coupled 160 m; runtime
  hard cutoff 420 m; vegetation cap 420 m. Now project settings
  `view_distance` (2000 default) + `foliage_distance` (420 default);
  `editor_reach = min(camera far, view distance)`; runtime grid follows.
  Report docs/reports/render-distance-investigation.md.
- Dock resizing (6f3b855): `fill_dock` in hierarchy/inspector/bottom/Render
  Lab content; the recorded preference is now the dragged size.
- Settings resizing (6f3b855): footer-first bottom-up layout replaced the
  `available_height - 44` reserve. Residual: idle height ratchets ~4 pt per
  frame to the screen cap (egui `Resize` keeps `desired.max(last_content)`).
- Selection (d560a9d): viewport presses require the pointer over the
  viewport on the viewport layer; Esc deselects as the lowest-priority Esc
  layer.
- Capability audit committed: docs/product/CURRENT_CAPABILITY_AUDIT.md.

## In flight / next

1. Crash 0xc0000409: mechanism proven (panic under panic=abort →
   fastfail(7)); panic hooks log payload/location/backtrace. Exact trigger
   still unproven. Watch for a repro; do not claim it fixed.
2. Editor visual pass for the new view distance (2000 m at default zoom) +
   the Settings residual growth, on the GPU when convenient.
3. New Emerald Horizons forest (Phase 6.6): terrain tools first
   (chunking, painting, splines, biomes, scatter), then the forest with
   five recorded iterations and an independent visual review.
4. USER G0: Devpost browser fields/rules, Discord Google Form link,
   organizer questions (AI disclosure etc.). Disclosure decision locks
   Dec 22. Drafts in docs/competition/.
5. Freeze Dec 30: rebuild release editor+runtime+cli from tag, repackage
   (tools/package_submission.py, deterministic), clean-dir launch test,
   demo video, Devpost text final, presentation rehearsal.

## Gates

Gate 1 Dec 22 (visuals) · Gate 2 Dec 27 · FREEZE Dec 30 ·
submission-ready Jan 1 evening Dhaka · deadline Jan 2, 12:00 EST ·
live presentation Jan 3.

## Overnight 2026-12-17 (autonomous)

- Starting commit: f60b712 (recovery tag recovery/pre-v3-2026-12-17).
- Ending commit after this entry: see the last commit on main.
- Agents: three implementers were dispatched (Settings root cause, crash
  diagnostics, forest iteration 5). ALL THREE died immediately with
  "Free usage limit reached. Connect a provider or subscribe to OpenCode Go
  to keep going, or switch models." No parallel capacity was available, so
  the work continued solo. Retry subagents once a provider is connected.
- DONE solo: Settings window growth root-caused and fixed (8e70c08). It was
  not the window margin, tab content, body reserve or geometry feedback: a
  bottom-up layout with a footer overshoots egui's resize area by 4 pt per
  frame (minimal repro: one button row in Layout::bottom_up). The footer is
  now a bottom Panel, which reserves exactly its height. Regression test
  asserts idle stability and that the drag still resizes and sticks.
- DONE solo: forest iteration 5 (af52669). Closer camera, relocated
  clearing, denser stand (80/50/28), a carved stream channel authored as
  real MeshComponent terrainDeltas (the engine applies them), 13 water
  surfaces, larger cabin, brighter exposure. Captured v5.png and scored it
  honestly in docs/showcase/EMERALD_HORIZONS_ITERATIONS.md.
- Tests: cargo test -p vela-editor 207 passed; clippy -D warnings clean;
  cargo fmt clean. Runtime capture on the debug build, bounded, one run.
- Unfinished: the cabin still does not read from the hero camera; the
  stream is not obvious; bookmark captures (3 ground + 2 aerial) not done;
  independent visual review not done. Crash 0xc0000409 remains unproven.
- Next exact actions: (1) capture the 5 bookmark views and score them;
  (2) reframe the hero so the cabin reads (or move it nearer the path end);
  (3) connect a subagent provider and resume the dispatched stability work;
  (4) crash-path audit in editor/runtime main.rs.

### Update after the v4 directive (same night)

- HEAD moved from f60b712 to the commit that adds iteration 6 (see git log).
- Subagent capacity is STILL blocked ("Free usage limit reached"); no parallel
  agents could run. Work continued solo.
- Fixed the Settings growth root cause (8e70c08, bottom-up footer overshoot).
- Emerald Horizons is now at iteration 6; the cabin still does not read from
  the hero camera. Next: reframe the cabin, capture the 5 bookmarks, independent
  review.

### Correction directive: engine work, not showcase (2026-12-17)

- Verified HEAD 3dfd5fd -> now 7c6ab05, branch main, tree clean except the
  Dark Fantasy Village .vela cache, recovery tag present.
- Subagent provider quota is still exhausted; do not re-dispatch until it is
  fixed. Continue solo.
- DONE: Render Lab foundation step 1 (7c6ab05) - the snapshot mesh provider
  (primitive/terrain/glTF geometry + authored texture decoding, cached) moved
  from the CLI into vela-renderer as ProjectMeshProvider and is now shared by
  the CLI; vela-renderer 119 and vela-cli 11 tests pass, clippy clean.
- NEXT (step 2, exact): in apps/vela-editor/src/state.rs make the Render Lab
  queue job render the FULL scene (vela_scene::snapshot_from_scene with
  vela_renderer::ProjectMeshProvider + vela_scene::render_scene and the
  scene camera) instead of vela_scene::render_landscape. The job needs the
  scene (Arc) + project paths + camera; update the gallery kind labels
  (is_cpu_proof_name / render_kind_label) so a full-scene shot is not called
  a "terrain study", keep cancel/progress wiring, and update the queue tests
  around state.rs:1125/4008/8873. Then verify by queueing a render of the
  Emerald Horizons project in the editor.

## Solo session 2026-12-17 (no subagents)

- Starting HEAD 3dfd5fd -> ending HEAD after this entry (see git log; last code commit 603f487, docs af4523b).
- DONE: Render Lab now queues the FULL-SCENE CPU renderer (SceneRenderJob:
  snapshot + scene camera + settings; worker calls render_scene; scene-*.png;
  accurate gallery chip). Shared provider = vela_renderer::ProjectMeshProvider.
  vela-editor 207 tests, clippy -D warnings and fmt clean.
- OWED: interactive click-through of the Render Lab button in the running
  editor; the automated worker test covers the pipeline, not the click.
- NEXT TASK (start here): Terrain Maker storage + LOD contract. Read the
  current terrain (crates/vela-scene/src/terrain.rs, MeshComponent terrain
  params + terrain_deltas, apps/vela-editor terrain tools). Write the
  contract in docs/proposals/ (regions/chunks, 16-bit heights, weight/
  control map, holes, wetness, foliage masks, per-region files via vela://,
  quadtree LOD with skirts/morphing), get it into docs/decisions/, then
  implement storage + persistence with tests before touching rendering.
- Then: material layers, tree species, vegetation LOD/impostors, asset
  providers, splines, skeletal animation (see RESEARCH_TRACEABILITY.md).

## OmO Ultimate (OpenCode plugin) - 2026-12-18
- Installed: bunx oh-my-openagent install --no-tui --platform=opencode
  (all subscriptions no, --skip-auth). Plugin registered as
  oh-my-openagent@latest in ~/.config/opencode/opencode.json.
- Backups: OpenCode config at ~/omo-config-backup-2026-12-18, omo.jsonc at
  ~/.omo/omo.jsonc.backup-20261218. Nothing was uninstalled or overwritten.
- Agent model mappings fixed from the nonexistent opencode/gpt-6-luna to
  ofm-local/deepseek-v4.1-flash-free (the user's existing default). Doctor:
  only optional ast-grep/comment-checker warnings remain.
- Loads on the NEXT OpenCode launch (cannot restart the host from inside its
  own session). Single-agent preserved: Team Mode is opt-in and not enabled;
  avoid the ultrawork/ulw keyword if you want to stay single-agent.
- Persistent goal: in the new session run /goal <text> (set/show/pause/
  resume/clear, auto-continues); /handoff for a context summary; ulw-loop is
  multi-goal orchestration and may delegate, so it trades away single-agent.
- Engine next task unchanged: terrain scene-component integration (vela://
  region files), then the LOD render pipeline.

## Engine session 2026-12-18 (after OmO install)

Latest checkpoints (git log --oneline has the full list; PROGRESS.md has the
detail): terrain scene component over vela://, camera-driven chunk LOD
streaming with a real quadtree, editor sculpting with lockstep undo, region
terrain picking and Play collision, skeletal animation (glTF skin + clips,
GPU skinning, inspector, offline skinning), screen-space UI elements, OBJ
import, script save data and physics joints. Terrain Maker is now usable in
the editor and runtime; the remaining terrain work is material-layer painting
and splines (docs/proposals/0001-terrain-chunked-storage-lod.md).

Next territory: deeper animation blending/state machines, morph targets, IK,
multi-scene projects, asset hot reload and renderer LOD/impostors. Keep
committing one coherent, fully green checkpoint at a time.

## 2026-12-20 - UI design direction change (active goal)

The Frutiger Aero x Bryce 3D direction is RETIRED. The active direction is a
grounded, professional native-tool interface: dark graphite and blue-gray
surfaces, one restrained blue accent, professional typography, minimal
decoration, following the 2026-12-20 CUBES reference image and the layout
discipline of Godot. All remaining UI work follows that; the Aero sections of
docs/design/ART_DIRECTION.md are history.

## Current state (2026-12-21, appended by the agent)

- GPU access was SUSPENDED by the user this session: no NVIDIA commands,
  no GPU initialisation, no driver or system changes. All work since is
  CPU-side and the GPU is untouched.
- Verified CPU-side this session (see PROGRESS.md): nested scenes and
  instances, the a-trous denoiser with a PSNR convergence report
  (`vela path-trace-report`), offline alpha cutout, a gzip scene
  container, per-asset import settings (`vela import --param`) and
  import validation, a runtime CPU trace pass, spline flattening and a
  spline footpath, fixed-step render interpolation, sphere casts, scene
  streaming through a reader, and glTF mesh export. The workspace audit
  is green (30 test binaries, clippy, fmt).
- Pending: the ambient-fill forest capture (ambientIntensity 0.34 to
  0.52 is uncommitted until measured against the reference image and
  kept or reverted).
- When GPU access returns, the GPU checklist is: display upload of the
  resolved path-traced image, visual validation of the sun-shaft
  shader, the Emerald Horizons capture/compare loop against the
  reference, and the High/Medium/Low preset benchmarks.
- Decisions needed from the user: an OGG decoder dependency, the Basis
  transcoder for KTX2, and the official identity of INNOV 2027.