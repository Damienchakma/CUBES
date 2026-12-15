# Task board

Status: TODO / DOING / REVIEW / DONE. Acceptance checks are evidence-based
(see docs/EVIDENCE.md). Gates per docs/competition/PLAN.md: G0 unknowns
Dec 16–19, G1 visual verification Dec 16–29, G2 AI/third-party decision
Dec 22, FREEZE Dec 30, clean rehearsal Dec 31, submission-ready Jan 1
20:00 Dhaka, internal hard-submit Jan 2 20:00 Dhaka. Official deadline
Jan 2, 12:00 EST (= 23:00 Dhaka). Live presentation Jan 3 (mandatory).

## Phase 0 — audit & specifications (Gate 0)

| # | Task | Owner | Acceptance | Status |
|---|---|---|---|---|
| 0.1 | Verify InnovArt rules online, write RULES.md + PLAN.md | AI/MCP agent | URLs + access dates; verified vs unverified separated | REVIEW (docs written 2026-12-15; Devpost 403-blocked, human check owed — see 0.9) |
| 0.2 | CODEBASE.md audit incl. Claims vs Reality | Audit worker | file:line evidence per claim | REVIEW (lead-reviewed 2026-12-15; 11-row table, 431 tests counted) |
| 0.3 | RENDERER.md audit + plan | Audit worker | architecture, artefacts, phased plan | REVIEW (lead-reviewed 2026-12-15; Phase 0/1/2 plan adopted below) |
| 0.4 | HARDWARE.md audit (3060 Ti / i3-M370 / Pi) | Audit worker | measured vs assumed separated; no false support claims | REVIEW (Ironlake = unsupported by construction; Pi untested — never claim support. External Ironlake API facts unverified: websearch 402) |
| 0.5 | ART_DIRECTION.md + tokens.json (single source of truth) | Design Director | tokens machine-readable; rubric defined | DONE — lead-approved 2026-12-15 (Fira Sans/Mono OFL; build-time SVG icon rasterisation; rubric gate ≥4) |
| 0.6 | UI_SPEC.md (windowing, DPI, outliner, inspector, workspaces) | Design Director | implementable by UI agent without reinterpretation | DONE — lead-approved 2026-12-15 (no new framework: egui panels + persisted floating-window geometry; Settings pilot first) |
| 0.7 | Lead approves 0.5 + 0.6; freeze interfaces (command API, render snapshot, ui-kit API) | Lead | approval recorded here | DONE 2026-12-15. Interfaces frozen: `COMMANDS` table (UI_SPEC §11), tokens.json → design.rs constants, render snapshot per Render Lab spec. Unverified registry (egui `Image::tint` on 0.37, `egui_dock` pin deferred, `dropped_files` name, contrast pair measurement) becomes Gate-1 probes in tasks 1.1/1.6/1.7 |
| 0.8 | Nature Forest removal verified (grep + tracked files + launch) | Lead | removal report + clean launch log | DONE (2026-12-15, `8b8dd32`; re-grep at audit) |
| 0.9 | HUMAN G0 (user, Dec 16–19): open innovart2027.devpost.com in a browser and capture every submission field + rules page; join InnovArt Discord and capture the Google Form link; send organizer questions (AI assistance/disclosure, third-party assets, team size, video requirement, eligibility, pre-existing project) via Discord/email | User + Lead | screenshots saved to docs/competition/; answers recorded verbatim in RULES.md | TODO (user-only steps: Devpost account, Discord) |
| 0.10 | G2 decision (Dec 22): lock AI-assistance/third-party disclosure text from organizer answer, or voluntary factual disclosure if unanswered | Lead + AI | decision recorded in RULES.md + PLAN.md | TODO |

## Phase 1 — core foundations

| # | Task | Owner | Acceptance | Status |
|---|---|---|---|---|
| 1.1 | UI foundation per UI_SPEC (in-editor, no new framework/crate): tokens.json → design.rs constants; floating-window system (movable/resizable/`.open()` close button/Esc stack, persisted point geometry clamped to screen, per-workspace layout map + Custom pill); Settings pilot rebuilt (880×600 default, 640×420 min, filled-row nav, draft indicator) | UI agent | Settings movable/resizable/closable + geometry persisted; §13 screenshot matrix started; rubric ≥4 on Settings surface | DOING — implemented+unit-tested 2026-12-15 (132 editor + 21 core tests, clippy clean; schema v3). Deferred per spec slices: other windows unmigrated, workspaceLayouts/expandedByProject, Reset-layout menu entry+confirm, nav icons (→1.7), beginner_mode consumption. VISUAL verification owed (user screenshot pass) |
| 1.12 | All remaining windows migrated to floating_window helper (Welcome/Templates/QuickStart/About non-modal+persisted; New/Open + generic Confirm MODAL with backdrop + shortcut gate; palette anchored top-centre by design, now with ×/Close) + `ResetLayout` CommandId (no shortcut per §11) wired View menu/palette/Settings with confirm modal (§1.7) | UI agent | every window movable/resizable/closable ×/Esc; reset clears geometry+dock only | DONE implemented+tested 2026-12-15 (165 editor tests, clippy clean; Window::new only in helper + palette). Visual verification owed |
| 1.13 | First-run tour (§10.1): 8-step predicate-gated non-modal card (starter→orbit→select→move→terrain→Emerald preset→Play→Save), Next enabled only by true predicate, skip/resume via Help, `tour_completed` persisted (serde default, no schema bump); Beginner consumption: 72pt labelled rail, collapsed Physics/Particles + advanced fog with filter reveal, World guide line + presets-first, quiet Pro empty state | UI agent | tour completable start→finish on a fresh profile; Pro UI unchanged where spec'd | DONE implemented+tested 2026-12-16 (editor 188, core 27; clippy clean). Deferred rows: outliner one-level expansion, Settings "Advanced" marking, global tooltip density, preset cards (need §6.3). Visual verification owed |
| 1.6 | Font embedding: Fira Sans + Fira Mono static TTFs via `include_bytes!`, OFL.txt in repo, About credit, `docs/competition/LICENSES.md` entry; migrate hard-coded sizes to type roles. Probe: egui `Image::tint` signature on 0.37 | UI agent | fonts render in editor; licence files present; probe result recorded | DONE implemented+tested 2026-12-15 (134 editor tests, clippy clean; Fira registered with builtin fallback; probe: `Image::tint` EXISTS on egui 0.37.0 — ART_DIRECTION Appendix B). Visual check owed (GPU untouched). Remaining: `.strong()`→`fira_bold` weight migration (~24 sites, later slice) |
| 1.7 | Icon pipeline: interim filled painter for existing glyphs → `build.rs` resvg/usvg rasterisation (24/48/96 alpha masks) → original single-author SVG set (pilot surfaces first, full 120 by Gate 2) | UI agent | icons crisp at 100–200% scale in screenshots; no hand-painter glyphs remain on piloted surfaces | DOING — pilot DONE 2026-12-15 (25 SVGs authored, build.rs resvg 0.47 rasterises deterministically, +100 KB exe; tool rail/app bar/Settings nav migrated with painter fallback; 143 editor tests, clippy clean). Remaining ~95 icons by Gate 2 (outliner/inspector/bottom next). Visual legibility check owed |
| 1.8 | Single 52pt app bar (UI_SPEC §3): merged menu bar + toolbar deleted, project name once, workspace pills (+Custom, collapse <900pt), undo/redo, MCP status-dot button, Play-primary transport, collapsed play bar; status bar §3.1 from real sources only (no fabricated memory/queue) | UI agent | §13 screenshot matrix for chrome at 3 sizes; rubric ≥4 | DONE implemented+tested 2026-12-15 (139 editor tests, clippy clean). Visual verification owed (GPU untouched); pill-centring constants are tuning points |
| 1.9 | Outliner §5 + inspector empty state §6.2: parent-preserving Group by prefix/type + Ungroup (one checkpoint, ≥2-member groups), per-kind SVG row icons (18 new; 43 total), hover-only eye/lock gutter, persisted/pruned expansion (`expandedByProject`), search temp-expansion + zero-match fix, scene-summary card with real counts + existing-command quick actions | UI agent | §13 screenshots; rubric ≥4 | DONE implemented+tested 2026-12-15 (156 editor + 26 core tests, clippy clean). Deferred: generator named groups, CommandId registration for Group actions, §6.3 inspector rebuild, drop-between line. Visual verification owed |
| 1.2 | Renderer quality: sky dither DONE (post.wgsl display-space + env floor, 2026-12-15 — matches ART_DIRECTION §6.3 recipe); shadow stability check remains | Renderer agent | before/after captures of village hero shot (runtime path) | DOING |
| 1.3 | Material system v1: procedural stone/timber/plaster/shingle albedo+normal+ORM+occlusion sets generated in Rust (`vela-assets::procedural`, tileable, seeded), emitted via `vela-cli gen-materials`, assigned per house part in the village generator; authored albedo/grade untouched | Renderer + World Lab | village surfaces textured, no flat colour in hero shot | DONE implemented+tested 2026-12-15 (assets 16, scene 81, renderer 87 tests; 127 materials textured, 176 entities, deterministic). VISUAL verification owed: normal green-channel orientation, per-face scale at night (GPU untouched) |
| 1.10 | `MaterialComponent.uvScale` for world-consistent texel density (today cycles-per-tile; feature size stretches per face) + plaster wall-base damp as worldY shader term | Renderer agent | same texture density on house walls and tower | TODO (Gate 2) |
| 1.4 | Intent Layer v1: create_world / place_village / set_mood semantic ops | AI/MCP agent | MCP + CLI parity, dry-run, tests | DONE implemented+tested 2026-12-15 (vela-scene intent module; MCP tools vela_create_world/vela_place_village/vela_set_mood + CLI create-world/place-village/set-mood; dry-run clone semantics; 87 scene + MCP/CLI suites green, clippy clean). Visual/GPU verification owed (GPU untouched per user rule) |
| 1.5 | Renderer Phase 0 capture fixes (audit RENDERER.md §7): post display-space dither DONE in post.wgsl + exposure-independent env dither; village shadowResolution 1024→2048 DONE (generator); amber emissives doubled (all >1.79× bloom threshold) DONE, violet eye ×3 / halo ×4 DONE (generator + regenerated scene, 176 entities, deterministic); shadow reach now per-project `shadowDistance` (village 200 m, task 2.8 DONE); judge stills from runtime, never editor | Lead (dither) + Showcase (config) | before/after runtime captures; banding/glow visible in reply | DOING (capture verification BLOCKED — GPU device-lost) |

## Phase 2 — renderer build-out

| # | Task | Owner | Acceptance | Status |
|---|---|---|---|---|
| 2.1 | Offline path tracer upgrade (BVH over scene snapshot, GI-lite, soft shadows) | Renderer agent | renders village scene snapshot; memory cap; cancel/resume | TODO |
| 2.2 | Shared material/environment snapshot between realtime + offline | Lead + Renderer | same scene renders both paths; comparison test with tolerances | TODO |
| 2.3 | Point lights in realtime renderer (12 nearest-to-camera, packed in Globals, softened inverse-square attenuation, no point shadows v1); spot deferred — no angle fields in LightComponent (see 2.11) | Renderer agent | ≤10-light night rig on village (9 points + moon = 10); perf measured when GPU allowed | DONE implemented+tested 2026-12-15 (renderer 92 incl. shader validation, editor 156, runtime 18, scene 88; clippy clean). VISUAL verification + perf owed — look for wall light-leak (no point shadows) |
| 2.4 | SSR decouple from AO toggle: AO-off frames with water draw a depth-only prepass (scene attachment can't be sampled — attachment-only + MSAA); `ao_ssr_params.w` now pure readiness truth table; no layout change | Renderer agent | water reflects with AO off; no UI surprise | DONE implemented+tested 2026-12-15 (renderer 96 incl. shader validation, editor 165, runtime 18; clippy clean). Visual check owed: Emerald water AO-off in runtime+editor when GPU permitted |
| 2.5 | Vegetation wind/translucency by material `sway` flag (serde-default false; filename heuristic kept as fallback for unflagged GLB vegetation); primitive wind_height fixed so flagged canopies actually bend; scatter canopies flagged in editor+MCP | Renderer + World Lab | primitive trees sway; filename-independent | DONE implemented+tested 2026-12-15 (390 tests across 5 crates, clippy clean; zero .wgsl changes — translucency follows instance wind). Visual check owed (canopy shear/translucency on solid spheres). Inspector UI toggle is a later slice |
| 2.6 | Editor render parity: editor has no bloom/post today (viewport ≠ runtime look) — either wire post into editor or badge the difference in UI | Renderer + UI agents | editor hero matches runtime grade within tolerance, or explicit UI notice | TODO |
| 2.7 | POST-COMPETITION debt (audit §7 Phase 2): fold shadow submit into frame encoder; 2-level bloom; budgeted cache eviction (2 GiB constant unsafe on shared-memory HW); delete-or-wire `vela-ecs` (zero dependents) | Renderer/Lead | after Dec 30 freeze only | TODO (deferred) |
| 2.8 | `RenderSettings.shadow_distance` (serde default 300, clamped 30–1000) plumbed vela-core → renderer/runtime/editor/bench; village set 200 m in generator | Renderer agent | setting honoured in runtime+editor; village shadows denser at 30–80 m | DONE implemented+tested 2026-12-15 (255 tests across core/editor/renderer/runtime, clippy clean). Visual density check owed — GPU device-lost, see docs/reports/gpu-lost-2026-12-15.txt |
| 2.11 | Spot-light schema: add cone fields to `LightComponent` (serde-defaulted, e.g. inner/outer cos) + direction packing + cone falloff in the point-light loop | Renderer agent (lead approves schema) | spot entities light a cone; old scenes load unchanged | TODO (Gate 2; lead decision) |

## Phase 3 — World Lab / Render Lab completion

| # | Task | Owner | Acceptance | Status |
|---|---|---|---|---|
| 3.1 | Kit-based village generator v2 (foundations, framing, grouped outliner) | Showcase agent | grouped hierarchy in editor; deterministic | TODO |
| 3.2 | Terrain material painting: `terrainPaint` material flag (serde default false) → instance material.z → WGSL smoothstep bands (valley/meadow/rock/snow) mirroring offline.rs edges; CPU mirror + parity tests; flagged on Emerald (5) + village moor (1) terrains via generators | Renderer + World Lab | no flat terrain colour in hero shot | DONE implemented+tested 2026-12-15 (390 tests across 4 crates incl. shader validation; deterministic generators). VISUAL verification owed (snowline tint on bright authored peaks is a known v1 multiplier limit) |
| 3.3 | Render Lab workspace: camera position/target/FOV fields + Vista/Stills lens chips, atmosphere preset picker, size chips + Pro W×H fields, background-thread render queue (real per-row progress + AtomicBool cancel, FIFO, survives workspace switch), thumbnail gallery with preview/context menu/delete-confirm; honest terrain-only labelling | UI agent | screenshot vs rubric ≥4 | DONE implemented+tested 2026-12-15 (editor 178, scene 94 tests incl. real worker-thread render + cancel tests; clippy clean). VISUAL verification owed (layout/clipping at sizes). Deferred: camera bookmarks, panel-width persistence, full-res preview |
| 3.4 | Three extra world templates (coastal island, canyon, alpine) | Showcase agent | each loads + renders; saved in evidence | DONE content+structural checks 2026-12-16 (Coastal Island 125 entities/Oceanic, Canyon 110/Classic CGI, Alpine 108/Misty; deterministic generators + key-set checker vs Emerald PASS, lead re-ran). Load/render visual verification owed (GPU untouched) |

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
| 5.3 | Submission package: build zip (RUN-FIRST, checksums, THIRD_PARTY_NOTICES), demo video, README, Devpost text, Google Form answers | Lead | PLAN.md gates G4–G6; hard-submit Jan 2 20:00 Dhaka | TODO |
| 5.4 | Jan 3 live presentation (mandatory for awards): 7-min talk + live demo with video/slides fallback, rehearsed Dec 31; 3-min Q&A prep incl. AI-use question | Lead + QA | rehearsal recording; fallback rehearsed once | TODO |

## Standing

- QA veto at gates; Design Director scores every visual change ≥4/5 per rubric line.
- No new features after Dec 30 freeze. No push/publish without user approval.
- AI Studio tab stays removed; AI & Automation lives in Settings.
