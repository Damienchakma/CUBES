# CUBES feature verification

Mission verification ladder: implemented -> unit-tested ->
integration-tested -> runtime-verified -> visually verified ->
independently reviewed. Every claim below states its level and evidence;
nothing is marked verified from a unit test alone.

| Feature | Level | Evidence | Known limits |
|---|---|---|---|
| View/foliage distance settings | Runtime- and capture-verified | `dc27f5c`; 500/900 m before/after captures in `docs/evidence/render-distance/`; core 30, runtime 33 tests | Editor visual pass owed; no LOD |
| Editor reach decoupled from zoom | Unit-tested + reasoned from code | `cull.rs` `editor_reach` tests; report §3 | Not yet captured in the editor |
| Dock panel resizing | Integration-tested (real UI headless) | `6f3b855`; `dock_panels_keep_its_stored_size` holds 400/400/300 | Editor capture at several sizes owed |
| Settings window resizing | Integration-tested + measured | `6f3b855`; synthetic drag grows and sticks | Idle +4 pt/frame growth open |
| Viewport selection / Esc deselect | Integration-tested (real UI headless) | `d560a9d`; press-in-panel and Esc tests | Editor visual check owed |
| Emerald Horizons forest | Runtime-verified, visually judged 3/5 | `248691b`; v1-v3 captures, scores in `docs/showcase/EMERALD_HORIZONS_ITERATIONS.md` | Iterations 4-5 and independent review owed |
| Crash diagnostics `0xc0000409` | Mechanism proven | Panic hooks live-fire (exit code + log) | Trigger unproven |
| Playable village slice | Runtime-verified (spawn/walk/HUD) | GPU pass captures | Full objective chain unverified |
| Audio | Implemented + unit-tested | Mixer/loop tests, generated wind/bell | Audibility never checked by ear |
| Offline renderer | Implemented + parity-captured | Snapshot/BVH/textures/1-bounce; village parity | No GI/denoise; Render Lab queues the terrain-only path |
| AI/MCP/CLI operations | Executed | AI benchmark 10/10 twice, byte-identical | Live external MCP session on this tree not redone |
| Packaging | Executed | Deterministic zip, clean-extract launch rehearsal | Final freeze rebuild owed |
| Skeletal animation | Missing | Capability audit | No skinning/IK at all |

## Submission gate

Not submission-ready yet: A1 (crash), A2 (Settings growth), A6 (forest
iterations + review), A7-A11 (playthrough, audio, beginner, release,
demo) remain. See `docs/roadmap/CUBES_FEATURE_IMPLEMENTATION_PLAN.md`.

## Update 2026-12-17

| Feature | Level | Evidence | Known limits |
|---|---|---|---|
| Render Lab full-scene queue | Integration-tested (worker pipeline) | `603f487`; `queued_render_runs_on_the_worker_and_survives_workspace_switches` | Interactive click-through in the editor owed |
