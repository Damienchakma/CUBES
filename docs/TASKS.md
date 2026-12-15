# Task board

Status: TODO / DOING / REVIEW / DONE. Acceptance checks are evidence-based
(see docs/EVIDENCE.md). Gates: G0 Dec 17, G1 Dec 22, G2 Dec 27, FREEZE Dec 30,
submission-ready Jan 1 (Dhaka evening). Deadline Jan 2, 12:00 EST.

## Phase 0 — audit & specifications (Gate 0)

| # | Task | Owner | Acceptance | Status |
|---|---|---|---|---|
| 0.1 | Verify InnovArt rules online, write RULES.md + PLAN.md | AI/MCP agent | URLs + access dates; verified vs unverified separated | DOING |
| 0.2 | CODEBASE.md audit incl. Claims vs Reality | Audit worker | file:line evidence per claim | DOING |
| 0.3 | RENDERER.md audit + plan | Audit worker | architecture, artefacts, phased plan | DOING |
| 0.4 | HARDWARE.md audit (3060 Ti / i3-M370 / Pi) | Audit worker | measured vs assumed separated; no false support claims | DOING |
| 0.5 | ART_DIRECTION.md + tokens.json (single source of truth) | Design Director | tokens machine-readable; rubric defined | DOING |
| 0.6 | UI_SPEC.md (windowing, DPI, outliner, inspector, workspaces) | Design Director | implementable by UI agent without reinterpretation | DOING |
| 0.7 | Lead approves 0.5 + 0.6; freeze interfaces (command API, render snapshot, ui-kit API) | Lead | approval recorded here | TODO |
| 0.8 | Nature Forest removal verified (grep + tracked files + launch) | Lead | removal report + clean launch log | DONE (2026-12-15, `8b8dd32`; re-grep at audit) |

## Phase 1 — core foundations

| # | Task | Owner | Acceptance | Status |
|---|---|---|---|---|
| 1.1 | cubes_ui_kit crate: tokens loader, window manager, component primitives | UI agent | Settings pilot rebuilt on it; tests for token loading/layout persistence | TODO (after 0.7) |
| 1.2 | Renderer quality: sky dither (banding), shadow stability check | Renderer agent | before/after captures of village hero shot | TODO |
| 1.3 | Material system v1: procedural strata/stone/timber recipes in shaders | Renderer + World Lab | village surfaces textured, no flat colour in hero shot | TODO |
| 1.4 | Intent Layer v1: create_world / place_village / set_mood semantic ops | AI/MCP agent | MCP + CLI parity, dry-run, tests | TODO |

## Phase 2 — renderer build-out

| # | Task | Owner | Acceptance | Status |
|---|---|---|---|---|
| 2.1 | Offline path tracer upgrade (BVH over scene snapshot, GI-lite, soft shadows) | Renderer agent | renders village scene snapshot; memory cap; cancel/resume | TODO |
| 2.2 | Shared material/environment snapshot between realtime + offline | Lead + Renderer | same scene renders both paths; comparison test with tolerances | TODO |
| 2.3 | Point/spot lights in realtime renderer (lanterns/windows feel) | Renderer agent | ≤10-light night rig on village; perf measured | TODO |

## Phase 3 — World Lab / Render Lab completion

| # | Task | Owner | Acceptance | Status |
|---|---|---|---|---|
| 3.1 | Kit-based village generator v2 (foundations, framing, grouped outliner) | Showcase agent | grouped hierarchy in editor; deterministic | TODO |
| 3.2 | Terrain material painting (height/slope layers in realtime shader) | Renderer + World Lab | no flat terrain colour in hero shot | TODO |
| 3.3 | Render Lab workspace: camera/lens, queue, progress+cancel, gallery thumbs | UI agent | screenshot vs rubric ≥4 | TODO |
| 3.4 | Three extra world templates (coastal island, canyon, alpine) | Showcase agent | each loads + renders; saved in evidence | TODO |

## Phase 4 — game engine completion (before freeze)

| # | Task | Owner | Acceptance | Status |
|---|---|---|---|---|
| 4.1 | Playable slice: walk village, collision, objective chain, escalation, ending | Showcase + Game agents | exported standalone run start→finish recorded (Gate 3) | TODO |
| 4.2 | Ambient audio for village (original/generated, licensed) | Game agent | audible in runtime (manual check list) | TODO |
| 4.3 | Runtime UI minimal (objective text/reticle overlay) | Game agent | visible in slice run | TODO |

## Phase 5 — AI benchmark + submission

| # | Task | Owner | Acceptance | Status |
|---|---|---|---|---|
| 5.1 | AI benchmark: 10 tasks, pass rates published | AI/MCP agent | docs/ai-benchmark/RESULTS.md honest rates | TODO |
| 5.2 | Beginner test: launch→world→render <10 min, recorded | QA agent | recording + notes in evidence | TODO |
| 5.3 | Submission package: build zip, demo video, README, Devpost text | Lead | Gate 4 checklist in PLAN.md | TODO |

## Standing

- QA veto at gates; Design Director scores every visual change ≥4/5 per rubric line.
- No new features after Dec 30 freeze. No push/publish without user approval.
- AI Studio tab stays removed; AI & Automation lives in Settings.
