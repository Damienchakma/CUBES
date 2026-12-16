# CUBES feature implementation plan (master mission, 2026-12-16)

Deadline context: InnovArt deadline Jan 2, code freeze Dec 30,
submission-ready Jan 1 evening Dhaka. Stability and demonstrated quality
beat feature count.

## A. Submission-critical (do first)

| # | Item | Already exists | Missing / next | Verify by |
|---|---|---|---|---|
| A1 | Crash `0xc0000409` | Mechanism proven (panic under `panic=abort` -> fastfail(7)); hooks log payload/location/backtrace | Exact trigger unproven; watch repros, keep dumps | Repro + log + fix |
| A2 | Settings window growth | Drag now works; growth measured at +4 pt/frame to the 86% cap; window margin and tab body ruled out by experiment | Root cause in egui `Resize` size bookkeeping; needs a real fix, not a clamp | Regression test asserting no idle growth |
| A3 | Dock resizing | `fill_dock` keeps dragged sizes; bottom dock holds 300 | Visual check of all docks at several window sizes | Editor capture |
| A4 | Selection | Viewport presses require pointer-over-viewport; Esc deselects; modifier and locked/hidden rules | Visual check; terrain-mode separation | Editor capture + tests |
| A5 | Render distance | `view_distance`/`foliage_distance` settings, editor reach decoupled from zoom, runtime grid follows; runtime captures at 500/900 m | Editor visual pass at 2000 m; LOD is the long-term answer | Editor capture |
| A6 | Emerald Horizons | Generated forest (1551 entities), 3 recorded iterations | Iterations 4-5: overlap canopies, close the horizon, light the ground, cluster understory; add stream/path/cabin focal point per mission; independent review | Capture per iteration, rubric >= 4 |
| A7 | Full objective playthrough | Village objective chain implemented and logic-tested | Human-driven run start->finish | Recorded session |
| A8 | Audio audibility | Wind loop + bell generated | Listen check | Manual check list |
| A9 | Beginner session | Internal walkthrough | Real beginner test | Notes + recording |
| A10 | Release rebuild + package | Deterministic packaging script, freeze rehearsal | Rebuild from tag, repackage, clean-dir launch | Checksums + launch |
| A11 | Demo video / Devpost / presentation | 58 s demo, 10-slide deck | Update with final forest; Devpost text; rehearsal | Reviewed artifacts |
| A12 | Competition unknowns (G0) | Drafts ready | User browser/Discord steps; disclosure decision Dec 22 | User confirmation |

## B. High-value before the deadline

- Terrain: painting layers reused for the forest; rivers/paths as simple
  splines if cheap; vegetation scatter density controls in World Lab.
- AI-native operations: widen `vela-mcp` intent coverage (terrain paint,
  scatter, material edits), keep dry-run + undo parity.
- Living Canvas v1 (mission §6): stroke -> geometry -> material ->
  behaviour -> playable object, small but real, with undo.
- Renderer: LOD meshes/impostors (the real fix for far-field cost), and
  move the Render Lab queue onto the full-scene offline renderer or label
  the split honestly.
- Editor UX: Frutiger-Aero-inspired visual language on the existing token
  system (glass surfaces, aqua accents) without breaking readability;
  CUBES cube mark identity.

## C. Long-term roadmap (after submission)

- Skeletal animation + skinning + IK; glTF animation import.
- Chunked terrain with LOD and streaming; biome masks; erosion brushes.
- True docking/floating panel system and named workspaces.
- Asset pipeline: OBJ/FBX import; material graph.
- Delete-or-wire `vela-ecs`; one offline renderer; renderer performance
  work (cache eviction, bloom levels, shadow submit folding).
- Hot reload for scripts/materials/assets with a sound design.

## Sequencing now

1. A2 root cause (P0, small).
2. A6 iterations 4-5.
3. A3/A4/A5 visual editor pass in one GPU session.
4. Docs, commit, continue down the list.
