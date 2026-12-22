# Progress log

Dated entries, newest last. Detail in OVERNIGHT_PROGRESS.md (historical) and
docs/reports/. Levels: see EVIDENCE.md.

## 2026-12-15 (daytime) — forest fixes, validation, overnight slices

- Grass LOD thinning shared editor/runtime; fog direction bug fixed;
  screen-space reflections replace the procedural canopy fake; coverage-
  true alpha mips, derivative cutout, alpha-tested shadows, MSAA 4.
- GPU-validated runtime (forest 6.42–9.20 ms across runs, AO byte-identical,
  IBL within replica tolerances).
- Editor Frutiger Aero pass, workspace tabs, reduced-effects mode.

## 2026-12-15 (evening) — continuous session

- Terrain generator/sculpt/erosion/scatter/trees, particles, prefabs,
  audio crate + editor Play audio, Lua set_visible/destroy/play_sound,
  editor Play scripts, CLI export, MCP terrain/scatter/erode/preset tools.
- Emerald Horizons original showcase generated; grid-overdraw bug found by
  measurement (16.2M tris → 78,820) and fixed; benchmark present-mode bug
  fixed (forest 6.42 ms honest measurement).
- Dark Fantasy Village generated (176 entities); runs 1.03 ms; Lua ritual
  fires; five cinematic stills captured after authored-night grade fix.

## 2026-12-15 (late) — complete-product mission v2, Phase 0

- Nature Forest removed entirely (project, tools, screenshots, docs);
  removal record in docs/reports/nature-forest-removal-2026-12-15.txt.
  Emerald Horizons is the showcase; Dark Fantasy Village is the
  competition vertical-slice candidate.
- AI Studio removed from workspace tabs (Settings → AI & Automation);
  four creative workspaces remain.
- Phase 0 workers launched: competition rules verification, codebase/
  renderer/hardware audits, design director (ART_DIRECTION + UI_SPEC +
  tokens). Lead: OWNERS/TASKS/EVIDENCE/PROGRESS scaffolding.
- Deadline clock: InnovArt 2027, Jan 2 2027 noon EST; internal freeze
  Dec 30; submission-ready Jan 1 Dhaka evening. See TASKS.md gates.

## 2026-12-15 (late) — competition rules verified (official site)

- `docs/competition/RULES.md` + `PLAN.md` written from innovart-hack.com
  (fetched 2026-12-15). Deadline Jan 2 noon EST = 23:00 Dhaka confirmed.
- Award eligibility requires ALL THREE: Devpost submission + Google Form
  registration (both by Jan 2 noon EST) + live presentation Jan 3
  (tentative 10:00 EST / 21:00 Dhaka, 10 min incl. ~3 min Q&A). The
  Google Form must link to public evidence of a working outcome.
- Devpost returns 403 to scrapers: submission fields, video requirement,
  team-size, and any Devpost-side AI/third-party rules are UNVERIFIED.
  Human browser check + organizer questions are PLAN gate G0 (Dec 16–19,
  user steps), disclosure decision locked Dec 22 (G2). Nothing on the
  fetched official pages mentions AI-assisted development or disclosure.
- Judging 2027: Impact, Creativity & innovation, Execution, Presentation.
  No money prizes listed; certificates + categories.

## 2026-12-15 (late) — Phase 0 audits reviewed and adopted

- `docs/audit/CODEBASE.md`, `RENDERER.md`, `HARDWARE.md` reviewed by lead.
  431 `#[test]` counted; 11-row Claims-vs-Reality table (most feature
  claims: works-unverified or partial).
- Harshest findings adopted into TASKS: `vela-ecs` has zero dependents
  (post-competition delete-or-wire); both showcases have 0 textured
  materials / 0 asset meshes / 1 light (look-dev is a content problem);
  Point/Spot lights are inert in the shader today; wind/translucency are
  gated on asset-filename substrings; editor viewport has no bloom/post
  so it does not match the runtime look; SSR dies when AO is toggled off.
- Hardware verdicts: RTX 3060 Ti/Vulkan supported (measured, narrowly);
  i3-M370/Ironlake unsupported by construction (GL 2.1 vs wgpu GL 3.3
  floor) — never claim support; Pi current tree untested, 2 GiB texture
  budget unsafe on shared memory. Ironlake external API facts marked
  unverified in-file (websearch HTTP 402 outage; Mesa V3D docs fetched).
- Lead fix: display-space dither moved into `post.wgsl` (unconditional,
  exposure-independent) + environment-pass dither floor raised to a
  constant — the earlier exposure-scaled version was weakest exactly on
  the dark night sky where banding showed. Renderer Phase 0 capture
  config (shadow 2048, emissive HDR) tracked as TASKS 1.5.

## 2026-12-15 (late) — Phase 0 design specs APPROVED (Gate 0 complete)

- `docs/design/ART_DIRECTION.md` (733 lines) + `UI_SPEC.md` (~1,096 lines)
  + `tokens.json` (validated JSON) reviewed and approved by lead.
  Tasks 0.5/0.6/0.7 DONE; interfaces frozen (COMMANDS table, tokens →
  design.rs, render snapshot).
- Key decisions: Fira Sans/Mono (OFL 1.1, static TTFs embedded);
  single-author 120-icon SVG set rasterised at build time via resvg;
  NO new UI framework — egui panels stay, floating windows gain
  movable/resizable/closable + persisted geometry (Settings pilot
  first; root cause of D5: Settings window has no `.open()` at all);
  `egui_dock` deferred (0.37-compatible pin unverified); one 52pt app
  bar; grouped outliner; inspector scene-summary empty state;
  screenshot matrix (§13) binds the ≥4/5 rubric gate.
- Phase 1 UI work re-scoped to the spec (TASKS 1.1/1.6/1.7); the spec's
  unverified-claims registry becomes implementation probes.
- Remaining Phase 0 item: 0.9 (user, Dec 16–19) Devpost/Discord G0.
  Websearch remains down (HTTP 402); specs rest on fetched primary
  sources (OFL texts, resvg, Mesa docs) + code, flagged in-file.

## 2026-12-15 (late) — Gate 1: village capture config (content)

- Generator (`tools/make_dark_fantasy.py`) + regenerated scene:
  shadowResolution 1024→2048 (per-project RenderSettings field);
  amber emissives ×2 (dim windows were below bloom threshold: 0.717 →
  1.435 luminance vs 0.8); violet eye ×3 (0.549→1.646), halo ×4
  (0.274→1.095). Albedo/hue/night grade unchanged. 176 entities,
  deterministic double-run hashes verified.
- Shadow reach left at hardcoded 300 m (`SHADOW_DISTANCE`,
  renderer.rs:34): no content lever without clipping the Presence
  silhouettes. Engine setting tracked as TASKS 2.8.
- Runtime captures to verify bloom/dither/shadows on the new values
  are owed (TASKS 1.5 acceptance).

## 2026-12-15 (late) — Gate 1 UI pilot implemented (visual check owed)

- Window system per UI_SPEC §1: `floating_window` helper (movable,
  resizable, `.open()` × + labelled Cancel + Esc, 92%×86% cap),
  geometry persisted in `EditorPreferences.window_geometry`
  (schema bumped 2→3 with serde defaults; legacy-load test updated),
  clamped on restore. Settings rebuilt per §4 (880×600/640×420,
  200pt filled nav, flat content, footer Reset/Cancel/Apply,
  unsaved indicator, draft semantics preserved exactly). Note:
  egui 0.37 has no `ctx.screen_rect()` — worker probed registry
  source and used `viewport_rect()`.
- Custom-workspace pill bug fixed (+test). New unit tests: geometry
  clamp/title-bar visibility, tiny-screen max-wins, round-trip,
  legacy schema load. Lead-verified: 132 editor + 21 core tests
  pass, clippy `-D warnings` clean on both crates.
- NOT yet visually verified — no GUI was launched. User screenshot
  pass (drag/resize Settings, close via ×/Esc, reopen = restored
  geometry) is the Gate 1 acceptance. Deferred slices tracked in
  TASKS 1.1 (other windows, Reset-layout menu entry, nav icons).
- Release editor+runtime rebuilt with the pilot (shortcut binaries
  current as of `f5e2417`).

## 2026-12-15 (late) — GPU device-lost; captures blocked

- Read-only `nvidia-smi` before planned village runtime captures
  returned "GPU is lost… No devices were found". No GPU workload was
  running from this session (CPU cargo build only) and none was
  attempted after detection. No reboot/settings touched (standing
  rules). Evidence: `docs/reports/gpu-lost-2026-12-15.txt`.
- Blocked until user recovers the device: runtime capture
  verification (TASKS 1.5), editor GUI visual pass (1.1). CPU work
  (docs, unit tests, content generation) unaffected.

## 2026-12-15 (late) — shadow distance is now a project setting (2.8)

- `RenderSettings.shadowDistance` (serde default 300 m, clamped
  30–1000, NaN→300) plumbed core → renderer (`shadow_far =
  camera.far.min(shadow_distance)`), runtime, editor (new
  "Shadow distance" field, restart-to-apply like shadow_resolution),
  and bench. Cascade splits untouched. Old projects load unchanged:
  missing-field and legacy-manifest tests pass (300 m = old behaviour).
- Village manifest sets 200 m from the generator (justified: authored
  span ~145 m; 1.5× denser far-cascade texels at 2048 maps; Presence
  silhouettes at ~250 m+ cast no shadows by design). Scene hash
  unchanged (c7d7b545…), 176 entities.
- Lead-verified scope: 8 files, +138/−8. Worker ran 255 tests
  (core 24, editor 132, renderer 81, runtime 18) + clippy clean —
  CPU only; no GPU/editor/runtime launched while device is lost.
  User correction recorded: never power off/reset/disable the GPU
  or reboot to recover it; recovery is the user's decision.

## 2026-12-15 (late) — Intent Layer v1 implemented (CPU-only)

- New additive `vela-scene::intent` module (single implementation):
  `create_world` (terrain upsert + optional preset), `place_village`
  (seeded, grouped "Village" root + parented houses on effective
  heightfield incl. sculpt deltas, density floor enforced),
  `set_mood` (environment-only, alias-aware preset matching).
  Exposed identically as MCP tools (`vela_create_world`,
  `vela_place_village`, `vela_set_mood`) and CLI subcommands
  (`create-world`, `place-village`, `set-mood`) with `--dry-run`:
  ops run on a scene clone and return an `IntentSummary`
  (counts + change list) without saving.
- Validation mirrors existing tools (workspace confinement, strict
  typed args, ranges, unknown preset/mood rejection with known list,
  all checks before mutation). Village kit quality deliberately
  primitive (7 parts/house) — designed kit is a later content task.
- Worker paused mid-flight at user instruction, resumed on user
  "continue" — CPU cargo only throughout, no GPU commands/launches.
  Suites: vela-scene 87, vela-mcp lib 9 + lifecycle 3 + stdio intent
  1 + stdio 1, vela-cli 6; clippy clean. Lead spot-ran scene intent
  (11) + CLI tests green. Visual verification owed when GPU work is
  permitted again.

## 2026-12-15 (late) — Fira fonts wired into the editor (1.6)

- Static Fira Sans/Mono TTFs (verified no fvar/gvar) embedded via
  `include_bytes!`; `design::font_definitions()` prepends Fira to
  Proportional/Monospace with egui built-ins retained as fallback;
  Bold/Italic/BoldItalic/Mono-Bold registered as named families with
  `fira_*` helpers. egui 0.37 probe: `RichText::strong()` is
  colour-only, so real faces come from FontId family selection.
- Type roles completed (`FONT_BUTTON` 14, `FONT_WORDMARK` 16);
  TextStyle Button/Monospace/Heading mapped; pilot surfaces migrated
  (wordmark bold, panel/category headings bold, About OFL credit).
  Remaining `.strong()` sites (~24) tracked for a weight slice.
- Probe resolved: `egui::Image::tint` EXISTS on 0.37.0
  (image.rs:228) — icon slice (1.7) can tint rasterised masks
  directly; colour-keyed fallback only if a shortfall appears.
  Recorded in ART_DIRECTION Appendix B.
- 134 editor tests + clippy clean (CPU only, no GUI launch);
  lead spot-ran design tests (4) green. Visual check owed.

## 2026-12-15 (late) — single app bar (UI slice 2, TASKS 1.8)

- Two stacked top bars (84pt, project name 3×) merged into ONE 52pt
  app bar: identity + project name once (+ dirty ●), all six menus
  verbatim, workspace pills (Custom muted; collapse to a Workspace
  menu below 900pt), undo/redo, MCP plug icon with status dot,
  theme toggle, Play-primary transport (labelled in Beginner mode).
  `editor_toolbar` deleted; nothing dropped (mapping in commit).
  Play mode gets the collapsed bar per spec §3 item 7.
- Status bar rebuilt from real sources only: mode → tool →
  selection (now "Nothing selected" when empty) → modified; right:
  quality profile `{preset} · {backend}` → FPS pill. Memory and
  render-queue centre omitted honestly (no such state exists;
  comments mark where they land later).
- 139 editor tests + clippy clean (CPU only); lead verified
  `editor_toolbar` gone and spot-ran pill tests green. Visual
  tuning owed: pill-centring estimates, narrow-width collapse,
  AiPlug glyph — screenshot pass when GUI verification resumes.

## 2026-12-15 (late) — icon pipeline pilot landed (1.7 part 1)

- 25 original single-author SVGs (24px grid, white alpha masks) in
  `apps/vela-editor/assets/icons/`; `build.rs` rasterises via
  resvg/usvg 0.47 (build-only deps) at 24/48/96 into OUT_DIR PNGs,
  deterministic (byte-identical across rebuilds; malformed SVG
  fails the build). Runtime `IconRegistry` lazily uploads textures
  and tints via `egui::Image::tint`; painter glyphs remain fallback.
- Migrated: tool rail, app bar (undo/redo/transport/theme/MCP/
  identity), Settings nav + search + reset-layout glyph. Beginner
  Play is now icon+label primary. `entity-cube` uses stepped
  face opacity (documented §4.1 deviation, may be redone).
- Cost: +100,352 B debug exe (+0.15%), negligible steady rebuild.
  143 editor tests + clippy clean (CPU build only); lead spot-ran
  icon tests green. Remaining ~95 icons = Gate 2 (outliner first).
  Visual legibility check owed.

## 2026-12-15 (late) — outliner grouping + inspector summary (1.9)

- Outliner (§5): Group by prefix/type + Ungroup as one-checkpoint
  state ops that reparent under the members' existing parent with
  identity transforms (world transforms preserved; validated before
  checkpoint kept; singleton groups skipped, nothing ever dropped).
  16pt indents, SVG chevrons, per-kind 16pt row icons (18 new SVGs,
  43 total), hover-only eye/lock gutter, child-count chips, search
  temp-expands without mutating stored expansion (zero-match bug
  fixed: no longer shows everything), footer Add row deleted.
  Expansion persisted per project (`expandedByProject`, schema-3
  compatible, pruned to live ids, capped).
- Inspector empty state (§6.2): scene-summary card — real counts
  by kind, environment preset name, quick actions bound only to
  existing commands with enabled gating. Full §6.3 rebuild deferred.
- 156 editor + 26 core tests, clippy clean (CPU only); lead
  spot-ran grouping tests (6) green. Deferred honestly: generator
  named groups (editor/MCP twins would diverge), CommandId
  registration for Group actions, drop-between line. Visual
  verification owed.

## 2026-12-15 (late) — procedural materials v1 in the village (1.3)

- New `vela-assets::procedural`: deterministic, tileable, seeded
  stone/timber/plaster/shingle sets (albedo sRGB, tangent-space
  normal from height, ORM + standalone occlusion; near-white
  multipliers so authored night grade passes through). 7 unit
  tests (determinism, periodicity, seam continuity, normal
  sanity). `vela-cli gen-materials` emits 16 PNGs, CPU-only.
- Village generator assigns sets per part (walls by character,
  roofs shingle, tower/frames/trunks stone+timber): 127 material
  entities gain texture keys only — stripping them reproduces the
  old scene byte-for-byte; 176 entities, deterministic hash.
  All referenced paths exist; `inspect-project` loads the scene.
- Known limits (tracked 1.10): no uvScale field ⇒ cycles-per-tile
  (density stretches per face); plaster damp gradient needs a
  worldY term; ORM.R packed but shader reads dedicated occlusion.
- Suites: assets 16, scene 81, renderer 87 (shader validation),
  cli 6; clippy clean on touched crates. Lead spot-ran procedural
  tests (7) green. VISUAL check owed incl. normal-map V orientation
  (hero + close-up captures when GPU work is permitted).

## 2026-12-15 (late) — point lights live in the realtime renderer (2.3)

- Up to 12 nearest-to-camera Point lights packed into the existing
  Globals uniform (656→1056 B, zero pipeline-layout change):
  `(1-(d/range)^4)²/(1+d²)` attenuation, shared Cook-Torrance terms
  with the directional light, invalid lights skipped, deterministic
  EntityId tie-break. Both hosts cache light ids (no per-frame scene
  scans; editor refreshes on light/camera change, runtime at load).
  No point shadows in v1 — wall light-leak is the known artefact to
  check visually. Water not point-lit (village has none).
- Spot lights NOT delivered: LightComponent has no angle fields;
  schema addition is a lead decision (tracked as TASKS 2.11) rather
  than an invented format change.
- Village: 9 point lights via generator (6 lanterns intensity 14/
  range 12 m + 3 window clusters intensity 8/10 m) — 10 lights
  total with the moon, inside rig budget. Emissives/grade untouched
  (mechanically verified); 185 entities, deterministic hash.
- Suites: renderer 92 (incl. naga validation of extended Globals),
  editor 156, runtime 18, scene 88; clippy clean. Lead spot-ran
  point-light tests (7) green. Visual + perf verification owed.

## 2026-12-15 (late) — all windows on the floating system (1.12)

- Welcome/Templates/Quick Start/About: non-modal, movable,
  resizable, persisted geometry, ×/Esc/Close. New/Open project and
  generic Confirm: true modals (backdrop token from tokens.json,
  centred-default + movable, editor shortcuts gated off while up).
  Command palette stays anchored top-centre by design (§11.3) and
  gained × + Close. `Window::new` now exists only in the helper and
  the palette. One Esc helper implements §1.6 order (popup → rename
  → palette → modal/confirm → Settings → simple windows).
- `ResetLayout` is a real CommandId (`view.reset_workspace_layout`,
  no shortcut — §11 assigns none): View menu, palette, and
  Settings→Interface all run one path — confirm modal, then factory
  workspace layout + all window geometry cleared + expansion
  cleared; theme/scale/projects/MCP untouched.
- 165 editor tests + clippy clean (CPU only, worker resumed after a
  provider crash mid-task); lead verified Window::new inventory and
  spot-ran reset tests (8) green. Visual verification owed (modal
  backdrop, × hit areas, centred defaults at small sizes).

## 2026-12-15 (late) — SSR decoupled from the AO toggle (2.4)

- Deviation from the literal brief, with evidence: the scene depth
  texture is RENDER_ATTACHMENT-only and multisampled, so it cannot
  be bound into SSR's sampler slot. Instead both modes march
  against the prepass depth; AO-off frames containing water draw
  only that depth prepass (no AO search/blur/copy), AO-on unchanged.
- `ao_params` renamed `ao_ssr_params`; its `.w` SSR-enable is a pure
  readiness truth table (`ssr_enable_value`) that never reads the AO
  toggle — Legacy/Low presets keep water reflections. No bind-group
  layout change (new SSR read group reuses existing layout); a
  `depth_prepass_rendered` flag prevents sampling stale depth.
- Suites: renderer 96 (incl. naga validation), editor 165, runtime
  18; clippy clean. Lead spot-ran SSR tests (3) green. Visual check
  owed: Emerald Horizons water with AO off (runtime + editor).

## 2026-12-15 (late) — vegetation wind by material flag (2.5)

- Additive `MaterialComponent.sway` (serde default false; legacy
  scenes unchanged). `vegetation_wind_for(sway, asset)` truth table:
  flagged ⇒ full tree wind (0.35) for any mesh incl. primitives;
  unflagged ⇒ today's filename heuristic verbatim (no GLB regression).
  Threaded through both hosts via `wind_from_material`; zero shader
  changes (translucency gate follows instance wind, shadows share it).
- Necessary companion fix: primitives had wind_height 0 (no bend);
  `wind_height_for` falls back to unit-shape heights × Y scale for
  asset-less meshes. Scatter canopies flagged `sway:true` in editor
  and MCP (trunks still); showcase generators checked, untouched.
- Suites: 390 tests across renderer/scene/editor/runtime/mcp,
  clippy clean. Lead spot-ran wind tests (8) green. Visual check
  owed: canopy bend anchor (sphere centre) + translucency on solid
  spheres in motion. Inspector toggle for the flag is a later slice.

## 2026-12-15 (late) — terrain height/slope painting (3.2)

- Additive `terrainPaint` material flag threaded both hosts into
  previously-constant InstanceVertex.material.z (no vertex-layout
  change). WGSL smoothstep bands use offline.rs edges verbatim
  (valley→meadow, rock-on-steep, rock-near-peak, snowline+facing);
  colours are multipliers on the authored base (derived from
  offline palette ratios, blue damped) so night/day grades survive.
  CPU mirror `terrain_paint.rs` with parity tests pins GPU/CPU logic.
- Generators flag Emerald (5 terrains) + village moor (1) only;
  counts/hashes deterministic (Emerald 100, Village 185 entities).
- Suites: 390 across renderer/scene/editor/runtime incl. naga
  validation; clippy clean. Lead spot-ran terrain_paint tests (11)
  green. Visual check owed: snowline on bright peaks (known
  multiplier limit — yellow-green risk), moor knoll frost at night,
  band-edge banding, sculpted-terrain saturation.

## 2026-12-15 (late) — Render Lab workspace + render queue (3.3)

- Left control column (Render Lab only): camera position/target +
  FOV field with Vista 24/Still 48mm lens chips (new VFOV state used
  by editor camera and proof jobs), atmosphere preset picker via
  existing set_environment path, proof size chips + Pro exact W×H
  (Beginner hides exact fields), realtime quality shown read-only
  with honest CPU-sampling caption.
- Queue is a pure FIFO state machine in EditorState on a worker
  thread: real per-row progress from the existing offline hook,
  AtomicBool cancel (queued jobs drop payload; running job lands
  Cancelled), writes assets/renders/proof-*.png, survives workspace
  switches. Old synchronous proof render deleted — World inspector
  button now enqueues. Gallery: cached thumbnails, preview strip,
  context menu (Open/Reveal/Copy path/Delete via confirm modal).
  offline.rs unchanged except additive tests.
- Suites: editor 178 (+13), scene 94 (+2), clippy clean (CPU only;
  worker resumed after provider crash). Lead spot-ran queue tests
  (5) green. Visual check owed: layout at 720p/150–200%, gallery
  clipping in bottom dock, status-bar overflow. Deferred: camera
  bookmarks, panel-width persistence, full-res preview texture.

## 2026-12-16 — three world templates generated (3.4)

- Coastal Island (125 entities, Oceanic World): island terrain +
  sea disc + native waterVolume, sand ring, 5 grouped houses, pier,
  9 sway palms, rocks. Canyon (110, Classic CGI): 560 m terrain,
  19-segment pitched river, strata buttes/walls/terraces, dead
  trees. Alpine (108, Misty Mountains): 640 m terrain with
  terrainPaint snow, tarn lake, 3 emissive-window cabins, 12 sway
  pines. All: grouped scale-free roots, 1 camera + 1 directional,
  deterministic double-run hashes, Emerald key-set parity checker.
- Lead re-ran tools/check_world_templates.py: all 3 PASS. Visual
  verification (load/render/composition) owed — python-only this
  slice, no cargo/GPU touched.

## 2026-12-16 — first-run tour + beginner consumption (1.13)

- 8-step predicate-gated tour card (non-modal, bottom-left):
  starter present → camera moved → selection → entity moved →
  terrain exists → Emerald preset applied → Play seen+returned →
  saved. Next never advances without a true predicate; poll runs
  per frame in Edit and Play; completion persists
  (`tour_completed`, serde default, no schema bump) and logs the
  spec line. Welcome "Learn CUBES" + Help→First-run tour launch it
  (Help entry deviates from §3's inventory — flagged for lead).
- Beginner rows landed: 72pt labelled tool rail, Physics/Particles
  collapsed with explainers (filter search reveals + "· Advanced"
  chip), advanced fog hidden unless searching fog, World numbered
  guide + presets first, Pro quiet empty-state line.
- Suites: editor 188 (+10), core 27, clippy clean (CPU only). Lead
  spot-ran tour tests (6) green. Deferred honestly: outliner
  one-level expansion, Settings "Advanced" marking, global tooltip
  density, preset cards (await §6.3). Visual check owed.

## 2026-12-16 — offline full-scene renderer stage 1 (2.1/2.2)

- New `vela-scene::snapshot`: flattened world triangles + materials
  (adapter-parity emissive/light semantics), lights, resolved
  environment/fog/water, skip accounting; median-split BVH
  (brute-force-equivalence tests). `render_scene` direct-lighting
  CPU renderer: GGX sun w/ shadow rays, hemisphere ambient, point
  lights, terrain-paint bands, EXP2 fog, water Fresnel, ACES +
  §6.3 dither, deterministic SplitMix seeding, progress+cancel,
  64Mpx budget. Explicitly NOT a path tracer yet (no GI, textures
  ignored analytically — village smoke reports 127 textured mats).
- `cubes render-scene` CLI (provider trait bridges vela-renderer
  geometry without inverting dependencies; one forced terrain-mesh
  duplication flagged for cleanup). Village smoke: 34,004 tris,
  9 point lights, 320×180 @1 sample in 2.26s debug CPU.
- Suites: scene 111 (+19 new), cli 8; clippy clean. Lead spot-ran
  BVH tests green. Stage 2 owed: texture sampling, GI bounce,
  camera override for establishing proofs. Visual parity owed.

## 2026-12-16 — playable slice core implemented headlessly (4.1–4.3)

- Runtime character controller: terrain grounding now samples the
  effective heightfield (generated+sculpt deltas) instead of falling
  forever without the legacy PNG; fixed ≤1/60 substeps; capsule
  horizontal push-out vs authored static colliders (no sweep —
  tunnelling/step-up limits documented). Village ships the full
  default input map (player previously could not move at all).
- Lua: entity_position/player_position/key_pressed/set_objective+
  hint text/set_light_intensity/set_emissive (additive sandbox
  pattern). Runtime egui HUD draws objective+hint after post.
- Village objective chain (186 entities): square → light 3 lanterns
  with E (intensity+emissive+bell) → Presence eyes brighten →
  tower door ending. Original generated audio: 38s looping wind
  (AudioSource path) + bell chime (play_sound); deterministic.
- Suites: runtime 24, scripting 49, physics 28, scene 111;
  clippy clean; generator double-run hashes identical. Lead
  spot-ran HUD + objective tests green. Recorded GPU playthrough,
  HUD legibility, wall feel, and audio audibility all owed.

## 2026-12-16 — village kit v2 + AI benchmark 10/10 (3.1/5.1)

- Village kit v2 (generator-only): foundations, timber framing,
  prism chimneys, door steps per house; fences, square well,
  market crates/barrels, extra rocks, sway grass tufts. 186→288
  entities, colliders 21→38; all 186 v1 entities byte-preserved,
  objective anchors/lights/textures/audio unchanged; deterministic.
  Lead verified 288 entities on disk + objective tests (3) green
  with remapped ids (worker used a temp driver to avoid cargo
  contention — normal generator run still owed at integration).
- BUG FOUND: physics scene bridge places colliders from LOCAL
  transforms (scene_bridge.rs:58-63), so grouped parenting would
  misplace collision. Generator keeps flat prefix names; fix
  tracked as TASKS 3.5 before any parenting adoption.
- AI benchmark EXECUTED (not paper): 10 tasks via real CLI/MCP
  binaries on temp copies, twice, 10/10 both runs, byte-identical
  scene hashes. Harness + RESULTS.md in docs/ai-benchmark/.
  Findings kept honest: village visual quality unverified (F1),
  export needs sibling release runtime (F2). Lead verified the
  10/10 headline in RESULTS.md; no source edits were made.

## 2026-12-16 — physics bridge speaks world transforms (3.5)

- Root cause was three sites in scene_bridge.rs (bind used local
  translation/rotation; step pull-in teleported bodies to local
  coords every frame; write-back stamped world values into local
  fields). All three now use Scene::world_transform; write-back
  converts through the parent inverse (mirrors runtime controller),
  authored scale preserved. Bodies are oriented (rotation exact,
  no AABB approximation); scaled parents deliberately do not
  resize colliders (world-metre authoring convention, pinned test).
- 8 new tests: parented/nested/rotated/pitched placement, stepping
  stability, dynamic fall under yawed group, capsule blocked at
  world face. Suites: physics 36, runtime 24, scene 111; clippy
  clean. Lead spot-ran parent tests (7) green. Verdict: grouped
  parenting safe for scale-free groups; adoption tracked as 3.6.

## 2026-12-16 — village houses grouped (3.6)

- 10 scale-free yawed House NN Group roots; 146 house parts + 20
  colliders parented with local transforms (group_inverse × world);
  everything else stays flat (documented). 298 entities.
- Preservation proof: composed world transforms vs pre-change
  snapshot max deviation 3.6e-6 m / 2.5e-6 rad; non-transform
  components identical; objective ids remapped by name (anchors
  unchanged: square (4.813, 3.52), door (5, −74.95)).
- Lead integration: ran the NORMAL generator end-to-end (incl.
  gen-materials cargo step) — scene hash 82975774… identical,
  manifest/textures/audio byte-identical; objective scripting
  tests (3) green. Visual outliner/walk check owed.

## 2026-12-16 — third-party licence inventory generated

- `tools/gen_third_party_notices.py` (cargo metadata, stdlib-only,
  atomic write, deterministic) → THIRD_PARTY_NOTICES.md: 540 packages
  total, 525 third-party (471 normal / 54 build-only incl. resvg
  stack), licence strings verbatim — 0 missing. Lead spot-checked
  egui/wgpu/resvg rows against metadata: exact matches.
- Copyleft flags: exactly 2 (`r-efi`, `self_cell`), both permissive
  OR expressions. Lead determination recorded in LICENSES.md: CUBES
  takes the MIT/Apache-2.0 alternatives; no GPL/LGPL accepted.
  Remaining at packaging: copy NOTICES into submission zip (PLAN G5).

## 2026-12-16 — offline renderer stage 2 + ColliderShape bugfix (2.1)

- Texture sampling in snapshot renderer: UVs carried, provider/CLI
  decodes PNGs into a validated pool (no image dep in vela-scene),
  bilinear+Repeat mirroring the realtime sampler, sRGB roles
  converted per-texel, normal perturbation via cotangent frame
  (OpenGL green-up assumption documented), ORM/occlusion/emissive
  ordering mirrors scene.wgsl. Village smoke: 220 textured
  materials sampled, 0 ignored, 16 textures decoded.
- 1-bounce direct-indirect (cosine hemisphere, emissive receivers
  add emission, throughput ≤ albedo; bounce_samples=0 reproduces
  stage 1 bit-identical). CLI camera override flags added;
  terrain-mesh duplication deleted via exported builder.
- BUGFIX (lead-accepted, worker-flagged out-of-scope hunk):
  ColliderShape lacked rename_all_fields — Python-authored scenes
  (halfExtents) failed to load at HEAD. Now camelCase + snake_case
  aliases (both directions compatible). Suites: scene 121, cli 10,
  renderer 115; clippy clean. Lead spot-ran texture (6) + village
  CLI smoke (1) green. Visual parity verification owed.

## 2026-12-16 — spot lights implemented (2.11)

- Schema (lead-approved): spot_inner_cos/outer_cos serde-defaulted
  (cos25°/cos40°), validated in collectors (finite fallback, clamp
  [-1,1], inner<outer swap). Direction = world rotation × −Z (the
  codebase forward convention). Combined nearest-12 budget with
  points (one fragment bound); Globals grows 1056→1824B with a
  separate spot array — point slots byte-identical (pack test).
  Cone = smoothstep(outer,inner,cosθ) with equal-edge guard;
  CPU mirrors in adapter + snapshot/offline (integration-tested).
- Lead integration: editor app.rs SceneLookups/context gained the
  spot cache mirroring points (worker flagged the exhaustive-literal
  compile break); editor --no-run compile verified green. Inspector
  sliders NOT registered (properties.rs is manual — next UI slice).
- Suites: scene 127, renderer 119 (naga), runtime 24; clippy clean.
  Visual cone/penumbra verification owed; no spot entities authored.

## 2026-12-16 — icon set complete at 120 (1.7)

- All 77 remaining §4.2 icons authored (43→120, script-verified ID
  parity with ART_DIRECTION §4.2, no renames); structural painters
  completed (PrefabBadge, DragGrip, SortArrow + fallbacks).
- Honest migrations only where controls exist: command_button
  icon resolution (menus), bottom-dock tab glyphs, asset-browser
  folders/chevrons + corrected audio-kind mapping, inspector
  terrain toolbar, outliner context actions, component-remove and
  animation +/−, MCP connect/disconnect. Console/Debugger tabs stay
  text-only (no §4.2 glyph — none borrowed). Unused icons listed.
- 360 PNGs embedded (+197 KB payload), deterministic rasterisation
  re-verified; 188 editor tests + clippy clean. Lead verified 120
  files on disk + registry tests green. Legibility pass owed.

## 2026-12-16 — Inspector §6.3/§6.4 rebuild complete (1.14)

- 16 new property keys with descriptors/defaults/get/set: Light
  (colour, range, cast-all-types, spot cosines clamped, pair stored
  as-authored — collector swap stays authoritative), Material
  (emissive factor, water, cutout+threshold, sway, terrain_paint),
  Camera near/far (sibling-aware guard fixed — edits previously
  dropped), Script + AudioSource sections (new snapshot/setters),
  Animation summary section. §6.4 slider+numeric row helper with
  revert affordance; wide-range fields keep numeric DragValue.
- World-tab summary lead-in implemented (adapted title/no self-link);
  full World group rebuild deferred. 191 editor tests + clippy
  clean. Lead spot-ran §6.3 round-trip + spot-cosine setters green.
- GPU re-authorized by user (read-only health check: RTX 3060 Ti,
  driver 621.47, 38.6°C, 1.17/8 GiB — healthy). Visual verification
  pass begins: runtime captures + editor screenshots next.

## 2026-12-16 — GPU visual pass begins: first captures + defects

- Emerald runtime capture (78,820 tris): renders correctly; default
  camera composition poor (low, washed by fog/terrain paint) —
  establishing shot owed. Village hero (39,040 tris, 279 instances,
  16 textures): textures/lighting/fog/sky all read, but Presence
  heads (pink discs slicing spheres), floaty houses on black
  ground, weak lantern pools, cropped foreground roof keep it
  below the 4/5 gate. Evidence: docs/evidence/gpu-pass-2026-12-16/.
- BUG: runtime --benchmark-hidden hangs (hidden window gets no
  redraws; killed our own spun process after 10 min, GPU stayed
  38°C/0%). Visible captures work (~seconds). Fix launched.
- Art iteration launched from FINDINGS.md defects 1–4 (presence
  geometry, grounding skirts from terrain sampling, light lifts,
  street-level camera). Editor screenshot matrix still owed.

## 2026-12-16 — benchmark-hidden hang fixed and GPU-verified (1.15)

- Root cause: hidden winit window never receives RedrawRequested;
  benchmark advanced only in draw(), so Poll spun forever. Fix:
  hidden-benchmark predicate drives draw() synchronously in
  about_to_wait; unavailable-swapchain fallback still renders to
  HDR, counts frames, screenshots from HDR target. Interactive and
  visible paths unchanged (idle impact none).
- Lead reran the exact hanging command: exit 0 in 1.2 s, screenshot
  written (emerald-hidden.png, same size as visible capture), GPU
  41 °C after. Runtime tests 25 (incl. predicate truth table via
  real flag parsing), clippy clean.

## 2026-12-16 — village art iteration 1 + editor --project hang found

- Art iteration from first captures (generator only, 298→328):
  Presence eyes symmetric/proud on front surface, halo discs →
  16-segment rings clear of silhouettes; foundations sized from
  sampled terrain corners (old tops were buried at every house);
  lanterns 14→20 (objective value too), window points 8→11, moon
  +25%, ambient +20% rel.; Main Camera street-level (0,3,44)→
  (4,8,−25), spawn→square 40.8 m. 274 baseline entities byte-identical.
  Recapture owed to verify rings/pools/grounding.
- P0 BUG: editor `--project <path>` hangs blank-white before first
  frame (Vulkan ok, then idle creep; starter scene without
  --project renders fine). Reproduced on Emerald + Village.
  Diagnosis worker launched with launch/terminate-own-process
  authorization. Blocks all editor visual verification until fixed.
- Iteration 1 landed + verified by lead recaptures (hero-2..6,
  final): rings/eyes/grounding/light fixes all read on screen;
  scene camera locked to (-6,9,66)->(6,12,-55) @42deg (lead-edited
  generator, normal run hash f4279dda...). Hero-5/final framing is
  the submission still candidate. Editor starter-scene capture
  shows new shell (app bar, labelled rail, inspector summary)
  rendering correctly — project-load hang is the only blocker.

## 2026-12-16 — daytime calibration recaptured (Emerald/templates)

- Lead recaptures at new default cameras: Emerald v2 layered ridges
  + saturated valley (mountain sheets sunk 45–66 m, edges occluded
  at the new pose; fog −40%, saturated bases, manifest exposure
  aligned 1.0 — runtime uses manifest exposure, found by worker).
  Alpine v2 readable cabins/tarn on blue-grey slopes (snow band
  unreachable on this sheet: max local 0.81 < 0.90 — documented).
  Coastal pier framing closer but sand still pink-pale; Canyon
  improved but still washed, river segments spot through terrain.
- Accepted as template proofs with documented limits; one more
  saturation pass only if time remains after editor-hang fix and
  packaging. Evidence: docs/evidence/gpu-pass-2026-12-16/*-v2.png.

## 2026-12-16 — submission packaging script (5.3 part 1)

- tools/package_submission.py: deterministic zip (1980 timestamps,
  sorted, deflate-9) with both release exes, 5 projects (caches/
  archives/secrets excluded by asserts incl. Nature Forest paths),
  RUN-FIRST (31 lines; honestly states Windows+Vulkan required — no
  --software flag exists, manifest backend is the only software path),
  README (verified-only features + known limitations), LICENSES
  (ledger + NOTICES), VERSION (git HEAD + toolchain), checksums.
- Verified: run twice byte-identical (SHA256 b05f86ff…68810c, lead
  reran identical), clean-extract checksum recompute 0 mismatches,
  debug CLI inspect PASS on all 5 extracted projects (328/100/125/
  110/108 entities). Stale Dec-15 release CLI fails DFV load
  (half_extents) — vintage trap documented; repackage at freeze G3/G4.

## 2026-12-16 — crash 0xc0000409 mechanism proven; agent-guide shipped

- Forensics (docs/evidence/crash-0xc0000409-investigation.md committed):
  every event/dump is sub-code 7 = Rust panic with panic="abort" →
  __fastfail(7), NOT a GS stack overrun (that would be code 2).
  Fault bytes are the literal fastfail stub; 5 editor crashes were
  Nov 30 (not Dec 2), lifetimes 0.7–32 s on the Nature Forest load
  path; zero vela crashes after Dec 2 12:53. Exact triggers
  unrecoverable (stderr never captured, symbols stripped) — panic
  hook to a persistent log is the decided follow-up. Dec 2 dumps
  preserved outside repo with SHA256s recorded in the report.
- `cubes agent-guide` + docs/AGENT_GUIDE.md + MCP cubes://agent-guide
  resource, single-sourced via include_str; parity test scans
  server.rs tool names (16) + intent CLI ops so guide drift fails
  the build. Suites: cli 11, mcp lib 9/lifecycle 3/intent 1/stdio 1.
- Panic hook (follow-up to crash forensics): editor+runtime main()
  now persist payload/location/backtrace to
  %LOCALAPPDATA%\CUBES\logs\<app>-panic.log (CUBES_LOG_DIR override)
  before aborting, chaining the previous hook; IO failures swallowed.
  14 new tests; editor 198 / runtime 32 green, clippy clean.
  Live-fire verify owed at next release-build rehearsal. Editor
  --project hang diagnosis continues in app.rs (presentation-mode
  fix in flight by that worker, not yet integrated).

## 2026-12-16 — editor --project blank-window root-caused + fixed (1.18)

- Root cause was present-mode selection, not a deadlock: editor
  frames presented 600/600 yet never composited. vsync:false →
  AutoNoVsync → wgpu 30 resolves Immediate-first; measured
  Immediate AND explicit Mailbox stay blank on this Windows/Vulkan
  path, Fifo/FifoRelaxed paint. (Starter scene used vsync:true.)
- Fix: capability-aware presentation_mode (FifoRelaxed if offered
  else Fifo; never AutoNoVsync/Mailbox) + regression tests.
  Lead-verified on screen: editor-village-fixed.png — DFV loads
  (328 entities in summary card), full shell paints. Runtime twin
  (same mapping in vela-runtime) launched as the follow-up.

## 2026-12-16 — runtime twin fixed; editor matrix + daytime v3 verified

- Runtime presentation_mode mirrors the editor fix (FifoRelaxed/
  Fifo, never AutoNoVsync/Mailbox) incl. benchmark reconfigure
  site; bench is offscreen, unaffected. Lead windowed-ran DFV:
  paints at 60 FPS, Lua firing (capture partially under console).
- Editor fresh-profile capture: default layout correct (scene
  tree 328 nodes w/ type icons, Welcome floating, inspector
  summary, Assets dock). Persisted user layout hides outliner —
  Reset Layout path exists; noted for screenshot matrix.
- Daytime iteration 3 recaptured: Coastal sand now warm tan
  (pink mechanism was paint rock-multiplier blue lift on terrain
  flanks; rebased authored colours by multiplier arithmetic).
  Canyon saturation improved; river still spots where terrain
  humps poke segments (segment-density fix queued if time).

## 2026-12-16 — editor screenshot matrix captured (Gate 1 evidence)

- Fresh-profile maximized captures: Studio default layout (scene
  tree 328 nodes w/ type icons, Welcome floating, Assets dock),
  World Lab (World inspector: Beginner guide, preset pills, Sky
  gradient), Render Lab (camera/FOV/lens chips, atmosphere, proof
  sizes, honest terrain-only captions, queue button), Game Studio
  (Script dock auto-open), Command Palette (Ctrl+K, shortcuts),
  Editor Settings (Appearance + UI scale chips) and AI & Automation
  (trust/enable, env-name-only storage), Inspector with Main Camera
  selected (slider+numeric rows, revert icons, components footer).
- Findings: persisted user layout can hide the outliner (Reset
  Layout restores); editor viewport has no bloom/post (2.6 owed);
  status bar clips at maximized bottom edge under taskbar.
  Screenshots in docs/evidence/gpu-pass-2026-12-16/.

## 2026-12-16 — gameplay verified live (spawn HUD + walk)

- Windowed runtime with CreateNoWindow launch: HUD banner "Walk
  to the village square" renders from Lua objective text; W-key
  walk (scancode injection) advances the player toward the tower
  with terrain grounding; Lua motes script fires in logs at 60 FPS.
- Runtime present-mode twin fix verified live (window paints;
  previously blank under AutoNoVsync→Immediate).
- Full objective-chain playthrough + audio audibility still owed
  (needs human-driven session; blind key automation can't mouse-look).

## 2026-12-16 — editor matrix + tour verified live (Gate 1 evidence)

- Fresh-profile maximized captures: default layout correct (scene
  tree w/ type icons, Welcome floating, inspector summary, Assets
  dock). Persisted user layout can hide outliner (Reset Layout path
  exists). All four workspaces captured: World Lab (Beginner guide,
  preset pills, Sky fields), Render Lab (camera/FOV/lens chips,
  queue + honest terrain-only captions), Game Studio (Script dock),
  Command Palette (Ctrl+K), Settings Appearance + AI & Automation
  (trust/enable, env-name-only storage) — pilot spec met on screen.
- Tour LIVE through Step 4/8: card auto-advanced Starter→Orbit→
  Select→Move with Next correctly gated (tour-card.png);
  steps 5–8 unit-tested only. Internal walkthrough recorded in
  docs/evidence/BEGINNER_WALKTHROUGH.md (honestly labelled).

## 2026-12-16 — editor bloom/post parity (2.6)

- Editor now mirrors runtime: bloom-enabled projects render into
  an MSAA HDR PostTarget + shared post pass (exposure/threshold/
  intensity from effective settings) confined to the viewport;
  bloom-off keeps the byte-identical direct path (worker-verified
  PNG-identical). Live settings toggle rebuilds the renderer;
  SSR history source follows HDR/direct mode like runtime.
- Worker GPU A/B: viewport luminance +5.9%, warm window pixels
  0→372 in house region, low-threshold diagnostic proves bloom
  taps live; lead recaptured editor-parity-after.png confirming
  the lifted grade. Suites: editor 200, renderer 119, clippy clean.

## 2026-12-16 — cinematic assembled from runtime captures

- 6 scripted poses (hero → push-in → street → square → tower →
  presence close-up; animation-time varied for motes), captured
  hidden-mode, assembled with FFmpeg slow zooms + fades:
  docs/evidence/cinematic-2026-12-16/cubes-village-cinematic.mp4
  (36 s, 1280x720, 4.5 MB). Mid-frame spot-check passed.
- Square/presence poses reframed after first captures (empty /
  inside-ring) — final frames in frames/04-square.png, 06-presence.png.
- Panic hook LIVE-FIRE verified (lead): temporary panic in release
  runtime → exit 0xC0000409 with CUBES_LOG_DIR log file containing
  timestamp/thread/payload/location/backtrace, stderr chained;
  trigger reverted, clean rebuild done. Silent-crash gap closed.

## 2026-12-16 — freeze rehearsal (early) + 54s showcase cut

- Repackaged with current release binaries (zip SHA256
  e1577db1…, 37 files), extracted to a clean temp dir, and
  launch-tested BOTH packaged binaries on the extracted Dark
  Fantasy Village: runtime hidden screenshot exit 0; editor
  windowed launch paints full shell with village loaded
  (editor-extracted.png). Clean-machine path works a week early.
- Showcase cinematic extended to 54 s (title/end cards in Fira,
  village 6 poses + Emerald/Coastal/Alpine segments, slow zooms +
  fades): cubes-showcase-60s.mp4, frame spot-checks pass.

## 2026-12-16 — small-window layout fixed and verified (1.19)

- Root causes: app bar used estimate constants (88pt/pill + 360pt
  reserve, slack floored at 0) so pills+right cluster overlapped
  at 1100pt; dock recorded egui's content-expanded PanelState rect
  (hierarchy rows compounded +1pt/frame to 960pt), squeezing
  viewport/inspector and persisting the damage into prefs.
- Fix: allocation-ahead measured fit with tiered degradation
  (pills→Workspace menu→truncate→hide descriptor→icon Play→hide
  menus→dirty dot; right cluster never degraded); §2.2 breakpoints
  via per-frame effective_dock_layout (persisted widths untouched
  while clamped, restored on widen). 203 editor tests + clippy clean.
- Lead-verified at 1100×650 (editor-small-fixed.png): collapsed
  Workspace pill, no overlaps, all panels reachable.

## 2026-12-16 — canyon river density (iteration 4)

- 19→38 segments (9m step/length, abutting joints): signed audit
  poke-through −1.56→−0.43m, spear +0.44→+0.13m (11.5m candidate
  audited+rejected at +0.35/−0.81). 110→129 entities, deterministic,
  non-river entities byte-identical, checker PASS.
- Lead recapture: river foreground still shows dappled spots
  (now likely water sparkle/segment seams, not poke-through) —
  accepted as documented template limit; village remains hero.
- Demo video assembled (58 s, cubes-demo.mp4): title/end cards in
  Fira + village cinematic poses + clean editor segments
  (welcome-closed Game Studio, palette, AI settings) + Emerald/
  Coastal/Alpine, slow zooms/fades, frame-verified at 26 s.

## 2026-12-16 - master reset: P0 render distance, resizing, selection

- Render distance (commit dc27f5c): the disappearing objects were three
  hardcoded cutoffs, not the far plane - editor reach 160 m at the default
  orbit zoom, runtime 420 m opaque cutoff, vegetation 420 m cap. New
  per-project `view_distance` (2000 m default, 100-10000) and
  `foliage_distance` (420 m default, 50-5000); editor reach is
  `min(camera far, view distance)` independent of zoom; runtime grid
  follows the draw distance; Project graphics gains both fields. Runtime
  ladder recaptured at 60/200/500/900 m: the village and Presence heads
  persist at 900 m (before: terrain only). Docs/reports/render-distance-
  investigation.md; evidence in docs/evidence/render-distance/. Editor
  visual pass owed.
- Dock resizing (commit 6f3b855): egui sizes a panel to its content, and
  the editor stored that content rect as the user's dock preference, so
  the bottom dock shrank 300->245.25 and every drag snapped back.
  `fill_dock` makes hierarchy/inspector/bottom/Render Lab content claim the
  panel they were given; a headless egui test on the real UI holds 400/400/
  300 across frames.
- Settings resizing (same commit): the body height came from a hand-tuned
  `available_height - 44`; the footer is now laid out first (bottom-up) and
  the body takes exactly the rest. Synthetic pointer drag on the real
  Settings window resizes it and the size sticks. Residual: the idle window
  still ratchets ~4 pt/frame to the screen cap (egui Resize keeps
  `desired.max(last_content)`); documented, not yet root-caused.
- Selection (commit d560a9d): viewport press handling had no pointer-over-
  viewport guard, so clicks on dock panels could begin a viewport press and
  pick/deselect on release. Presses now require the pointer inside the
  viewport rect on the viewport's own layer (floating windows excluded).
  Esc now clears the selection as the lowest-priority Esc layer (after
  rename/palette/modals/Settings/confirm). Editor 207 tests, clippy
  -D warnings clean.
- Capability audit: docs/product/CURRENT_CAPABILITY_AUDIT.md (140 rows:
  66 verified, 32 partial, 35 missing, 1 broken). Harshest: vela-ecs is
  dead code, no skeletal animation/skinning at all, playable slice and
  audio unverified end-to-end, Render Lab UI still queues the terrain-only
  renderer, front docs stale.

## 2026-12-16 - Emerald Horizons forest rebuild, iterations 1-3

- Replaced the old terrain-showcase content of projects/Emerald Horizons with
  a generated forest (tools/make_emerald_forest.py on the shared template
  library): 1551 entities, 92 mixed trees, 120 ferns, 260 grass, bushes,
  rocks, logs, mushrooms, fireflies, one warm backlight, the engine's
  "Emerald Horizons" atmosphere preset. Deterministic (two builds, equal
  canonical hash 10cec16a...).
- The old scene is preserved at tools/reference/emerald-terrain.velascene and
  check_world_templates.py now reads it there.
- Three visual iterations captured with the runtime screenshot mode and
  scored honestly in docs/showcase/EMERALD_HORIZONS_ITERATIONS.md (v1 murky,
  v2 blobs, v3 reads as forest but sparse). Iterations 4-5, the visual gate
  and the independent human review remain.

## 2026-12-18 - terrain completion, skeletal animation, UI, OBJ, save data, physics joints

Continuous engine session on the master mission. Checkpoints (all local, no push):
- dd8c50a terrain scene component: `vela://` project URIs (`ProjectPaths::resolve_uri`),
  `TerrainComponent`, load/save to region storage, editor inspector section.
- 6b4c371 chunk LOD streaming: `TerrainChunkStreamer` (selection with hysteresis, cone
  culling, per-chunk/LOD meshes, residency budget, reload on external edits), the
  `terrain_bands` instance attribute for correct paint bands, editor+runtime wiring,
  runtime character collision, CLI `terrain-import`. Runtime-verified: 16 chunks,
  126k triangles on a 512 m imported terrain.
- 596a62d hierarchical quadtree above the region leaves (fully populated squares merge),
  `grid_chunk_mesh`; runtime frame dropped 16 leaves -> 10 nodes / 7,950 triangles at 1.5 km.
- c8c706f editor sculpt/smooth on region storage with lockstep terrain undo history and
  live viewport streaming (`select_with_storage`).
- 822cf9d region terrain picking + streamer reset on project change.
- ff8c678 Play mode stands on region terrain.
- 1860ac5 skeleton/joint clips in vela-scene + glTF skin and animation import.
- 7890d57 GPU joint skinning (vertex influences, joint palette storage buffer in the scene,
  shadow and AO prepass passes). Visually verified with a hand-authored skinned glTF.
- a55a199 Skeletal Animation inspector (clip, play, time, speed, loop).
- 40aefe6 screen-space UI elements (panel/text/button/bar) with anchored layout, runtime
  egui HUD drawing, one-frame button press write-back, inspector section; HUD layout is a
  pure function tested headlessly.
- 2bf307e Wavefront OBJ import (+ model dispatch by extension).
- b431fd6 persistent save data for scripts (`vela.save/load/erase`, `.vela/save.json`),
  verified across two runtime runs.
- 0e849f8 offline skinning in the full-scene CPU renderer.
- 1698780 physics joints (ball/hinge/spring/distance) + `JointComponent` bridge.
- Also: clip blending (`blend_poses`), `TerrainStorage::smooth`, per-project mesh reset.

Regression evidence: every project in `projects/` rendered through the runtime capture with
0 validation errors after the vertex-format and bind-group changes; Dark Fantasy Village and
Emerald Horizons screenshots inspected. Workspace: 30 test binaries green, clippy
`-D warnings` clean, fmt clean at every checkpoint.

### Later on 2026-12-18 (same session, more checkpoints)

- 1860ac5 skeleton/clip model + glTF skin and animation import; 7890d57 GPU
  joint skinning (scene/shadow/AO passes, joint palette storage buffer);
  a55a199 Skeletal Animation inspector; a2d5f9c two-bone IK goals;
  27946db parameter-driven state machine + `vela.set_animation_parameter`.
- 40aefe6 screen-space UI elements (panel/text/button/bar) with the HUD
  drawn by egui in the runtime; c0a4d34 image elements.
- b431fd6 script save data (`vela.save/load/erase`); e838157 runtime scene
  transitions (`vela.load_scene`); 2bf307e OBJ import; e52f4fe OBJ export
  and `cubes terrain-export`.
- 1698780 physics joints (ball/hinge/spring/distance) + `JointComponent`.
- adb24a6 splines (+ ribbon rendering); 8079815 spline inspector and
  spline-to-terrain roads/rivers; cdb1906 material layer weights in region
  storage (format v2, v1 still reads); 7887968 painted layers render via a
  generated splat texture; 5bd21a6 splat/layer texture rows in the inspector.
- 77c4f94 audio mix buses; 5f65de2 scatter follows sculpt deltas.
- Every checkpoint: workspace tests green, clippy `-D warnings` clean,
  fmt clean. All projects re-captured through the runtime with 0 validation
  errors after the vertex-format and bind-group changes.

### 2026-12-18 (continued): morph targets and mesh LOD

- 75fe976 morph targets (blend shapes): glTF import into MeshData, the
  MorphWeightsComponent, CPU application in the snapshot, tests.
- 8d4b793 GPU morphing: per-mesh morph delta storage bind groups, the
  morph weights instance attribute, scene/shadow/AO shaders apply the
  deltas before skinning. Runtime-verified with a skinned worm glTF whose
  blend shape shifts it 2 m while the joint animation still plays.
- dc1a007 editor blend-shape weight sliders.
- 18fde50-ish render(lod): vertex-clustering decimation, LOD asset
  variants uploaded at import, distance-based selection per instance.
  Runtime-verified on a sphere (2408 triangles near vs 2184 at 150 m).

- CI workflow added (.github/workflows/ci.yml): fmt, clippy -D warnings and
  the workspace tests on Windows, Linux and macOS. It is unverified until
  it first runs on GitHub; the Linux job installs the usual winit/cpal
  development libraries.

### 2026-12-18 (continued): hot reload, interactive UI, CI

- f504832 asset hot reload: vela-core FileWatch (stamp polling), renderer
  reload_texture/reload_asset_mesh primitives with material-bind-group
  invalidation, editor throttled poller (tested) applying texture/mesh/script
  reloads, runtime poller. Verified live: a texture rewritten on disk four
  seconds into a runtime capture turned the pyramid red in the final frame.
- 0ead623 interactive game-UI widgets: checkbox, slider, text field with
  generic widget write-back to the component (headless click test).
- CI workflow for Windows/Linux/macOS (unverified until it first runs).

### 2026-12-19: point-light shadows

- 517c3aa shadow-casting point lights: cube shadow maps for the nearest
  four casting lights (layered depth texture sampled as a cube array), a
  dedicated linear-depth fragment entry, nine-tap PCF, and per-light cube
  metadata in Globals (2016 bytes now). Fixed two real bugs on the way:
  cube face up-vectors not following the cube-map convention, and a
  64-byte uniform slot holding an 80-byte payload (overlapping slots, so
  the light data read as zero). Runtime-verified: 12,002 pixels differ
  between shadowed and unshadowed captures of the same geometry, zero
  validation errors; the village renders at 53 FPS with the shadow pass
  at 0.17 ms.

### 2026-12-19 (continued): shadows, multi-scene, LOD, UI focus, panic log

- 517c3aa point-light shadows (cube shadow maps, linear depth, per-face
  fixed-offset bind groups). Real bugs fixed: cube face orientation and
  an 80-byte uniform in a 64-byte slot.
- dd3c0ef editor multi-scene: Save writes the open scene (it used to
  overwrite the startup scene - data loss), New Scene and Set as Startup
  Scene commands.
- 9910706 blend shapes are remapped by LOD decimation.
- 616ff60 keyboard/gamepad focus navigation for the game UI (paused only),
  focus ring, tested focus walk and widget activation.
- 0d5cefd one shared panic-to-file hook in vela-core, installed by the
  editor, runtime, CLI and MCP server (the last two had none).

### 2026-12-19 (continued): ragdolls

- Ragdolls: every skeleton joint becomes a sphere body (radius and mass
  from its bone) connected to its parent by a distance joint; ragdoll bodies
  share a collision layer that excludes itself. Ragdoll::pose aims each
  bone at its child body and rebuilds the local pose, which the ordinary
  skinning palette renders through a non-saved `overridePose`.
  `vela.start_ragdoll()` starts it in the runtime (entities' meshes are now
  imported before scripts start so on_start sees the skeleton). Verified in
  the runtime: a 40-degree tilted skinned worm folds into a bent arc under
  gravity.

### 2026-12-20: root motion and editor capture tooling

- fbc65fd root motion for skeletal animation: opt-in `rootMotionEnabled`
  extracts the root joint's translation delta into a pending value, the
  sampled pose is compensated so the mesh does not move twice, and the
  compensation resets on loop/rewind/clip change. Runtime and editor Play
  move the entity by it. The whole component now deserialises with serde
  defaults, so a scene can author playback settings while the import fills
  the skeleton and clips (adopt_asset). Unit test (forward/loop/rewind) and
  a runtime capture where the worm ends 2 m right of its start marker.
- 24d729e editor offscreen capture (`--capture <png> [--capture-frames N]`):
  the editor renders into its own texture (never a swapchain screen grab,
  per docs/GPU_SAFETY.md), reads it back and exits. First capture of the
  Studio workspace retained for the UI redesign reference.

### 2026-12-19/20: editor redesign increments 3-4

- f076200 two-row chrome: workspace pills always visible on their own row
  with the transport, the measured fit split into app_bar_fit (menu row)
  and toolbar_fit (pills/menu/icon Play), the 900pt pill breakpoint gone.
- --software opens the editor on a software adapter; this session sees no
  GPU any more (Vulkan finds no device, GLES is 1.1), so captures run on the
  Microsoft Basic Render Driver. The GPU-dependent verification is blocked
  by the environment, not by the code.

### 2026-12-19 (continued): floating dock cards and per-workspace captures

- aab4766 panel_frame became a floating glass card (4pt outer gap, themed
  aqua-hairline fill), panel_heading a glossy header band, and the editor's
  command line one EditorOptions struct with --workspace. All four
  workspaces captured with --capture --software at 1600x1000.
- This session has no GPU: Vulkan finds no device and GLES is 1.1, so the
  editor and runtime run on the Microsoft Basic Render Driver (--software).
  GPU-dependent visual verification is limited to software rendering until
  the hardware is available again.

### 2026-12-19 (continued): Game Settings card, fullscreen, inspector clipping

- 7a8a492 the World tab leads with a Game Settings card (output/window
  resolution, fullscreen toggle, VSync, quality preset, shadows, MSAA,
  Apply through EditorState::apply_render_settings). F11 and --fullscreen
  toggle borderless fullscreen. The 960pt inspector clipping is fixed
  (wrapping environment row, truncating quick-action buttons) - the first
  truncation attempt inflated the inspector to 600pt and was caught by the
  dock-size regression test.
- Hardware note: the RTX 3060 Ti (Vulkan, driver 621.47) was available again
  this turn and every capture ran on it; no --software was used and no GPU
  configuration was changed. The earlier 'no GPU' session state was an
  environment condition, reported then and gone now.
- A server restart interrupted a file write and left ui.rs full of nulls;
  it was restored from HEAD and the edits re-applied.

### 2026-12-20: KTX2 import, professional dark retheme

- KTX2 texture import (uncompressed RGBA/BGRA, top level) through the engine's
  own container reader; supercompressed KTX2 is rejected with a reason. The
  one decode path is shared by the realtime loader and the offline snapshot.
- Design direction changed by the user: the Frutiger Aero x Bryce direction
  is retired. The active direction is a grounded professional interface
  (graphite/blue-gray surfaces, one blue accent, minimal decoration, Godot-
  inspired usability) per the 2026-12-20 reference. ART_DIRECTION.md marks
  the Aero material rules as history.
- The design tokens, chrome (flat, hairline), dock frame (flat card) and panel
  headings were rethemed and captured on the RTX 3060 Ti at 1672x941.

### 2026-12-20 (continued): professional redesign iterations

- Underline tabs everywhere and a functional viewport display-mode strip
  (Perspective / Lit / Shadows / GI toggles feeding the render context).
- The inspector's component sections are raised cards (one surface per
  component with a hairline edge), matching the reference hierarchy.
- All captures on the RTX 3060 Ti at 1672x941; the four workspaces differ
  in composition (World Lab opens the World inspector, Game Studio the
  script editor, Render Lab the renders dock).

### 2026-12-20 (continued): forest showcase, panel resize, submission performance

- Forest Showcase iterations 5-9 (committed one by one, each captured on the
  RTX 3060 Ti and compared with the reference): backlit sun and slender
  trunks, conical eight-tier spruce canopies, seven-frond ferns, denser
  near-camera understory within 32 m, the engine's generated stone texture
  set on the ground under a mossy tint, and a winding dirt footpath. Still
  short of the reference: sphere-based canopies, a thin fern read and a flat
  ground material remain the honest gaps.
- Panel resize root cause (width trace from the running editor): the stored
  width crept +7 pt per frame because the panel's response rect (frame
  margins + hairline) was re-recorded every frame, feeding the chrome back
  into the preference until it hit the layout cap. Now only a deliberate
  drag records the width. The trace is still in place for one confirmation
  round from the user.
- Submission performance on the Forest Showcase (11k instances, 1.6 M
  triangles): 14.77 ms average / worst frame 18.9 ms -> 11.56 ms average
  (86.5 FPS), 1% low 78.8 FPS, worst frame 77.0 FPS, with the GPU scene pass
  at 1.6 ms. The instance buffer compares bytes instead of hashing them,
  batch keys carry interned material ids, and batches are drained instead
  of cloned and re-hashed. The capture is bit-identical before and after.
- The render settings' Target FPS is now a preset list (Unlimited, Display
  refresh rate, 30/60/90/120/144/165/240) plus a custom field; the editor
  reads the monitor's refresh rate at startup.

### 2026-12-20 (continued): binary FBX, offline HDRI/splat, render scale, presets

- Binary FBX import: the FBX 7.x container decodes into the same node tree
  as the ASCII parser (u32 fields before 7500, u64 after; typed properties;
  zlib mesh arrays via flate2, already in the tree). A hand-built binary
  container test triangulates identically to the ASCII fixture.
- The offline scene renderer now samples the scene's HDRI sky (the CLI
  loads it like render-land) and blends splat ground layers: render-scene of
  Emerald Horizons reports 0 ignored textured materials (1 before), with
  unit tests for both.
- Dynamic render scale is real: internalRenderScale x dynamicResolutionScale
  size the HDR target and the post pass stretches it to the window. The
  depth attachment follows the target extent (a window-sized depth made the
  pass invalid and the frame black) and the screenshot read-back uses the
  target size. Verified on the RTX 3060 Ti at scale 0.5: same composition,
  GPU scene pass 2.9 -> 2.2 ms.
- Quality presets measured on an idle RTX 3060 Ti: High 112.8 FPS avg /
  64.1 1% low, Medium 114.4 / 89.9, Low 117.9 / 98.6; recorded in
  projects/Emerald Horizons/docs/reports/benchmark-presets.txt.
- The debugger panel prints the offending source line under each error
  (state::source_line, one-based and bounded, unit tested).
- Emerald Horizons was rebuilt around real Poly Haven CC0 assets (models,
  PBR ground sets, HDRIs) with assets/CREDITS.md and MANIFEST.json; the
  heavy hero trees were Blender-decimated (tools/decimate_gltf.py) and the
  glTF extensions the importer lacks are stripped (tools/sanitize_gltf.py).
- Panel resize: confirmed fixed from a live width trace (the stored width
  persists with no creep); the trace was removed afterwards.
### 2026-12-21: path-trace mode state, denoiser, forest grounding

- The runtime's path-traced mode now owns its decision state
  (`PathTraceMode`: the plan plus a scene epoch). The view revision is
  FNV-hashed from the camera pose and the epoch, a scene switch restarts
  the accumulation, and finished RGBA8 passes convert to accumulator
  triples. The trace pass and the display upload are still pending.
- Edge-aware denoiser (`vela_scene::denoise`): an iterative a-trous
  B3-spline filter with colour edge stopping, exposed as
  `PathTracePlan::resolved_denoised`, a `path_trace_denoise` render
  setting (default on) and a Denoise checkbox in the editor's
  path-tracing block. Tested: noise variance more than halves on a flat
  field with the mean preserved, and a sharp edge stays sharp.
- Editor path-tracing controls: progressive toggle, sample target,
  resolution scale, denoise.
- Emerald Horizons: the fern layer went from 120 plants at 24 m to 200 at
  26 m (CPU offline render: 5.37 M triangles, 0 ignored materials); and
  boulders no longer float - measured glTF POSITION bounds show every
  imported model's origin at its base, so the old 0.45-size lift became a
  small sink that hides the base edge on slopes.
- Workspace audit: 30 green test binaries, clippy `-D warnings` clean,
  fmt clean.
- Nested scenes: a scene lists other project scenes in `instances`
  (`SceneInstance`: project-relative path + root offset). Editing keeps
  the links; `vela_scene::expand_instances` bakes them at play time -
  loading each scene, expanding its own instances first, appending every
  entity with fresh ids and preserved parents. Cycles, missing files and
  the depth limit are refused with warnings and the reference is kept.
  The runtime expands on every scene switch. Tested in vela-scene
  (offset, nesting, cycles, missing, depth, parenting, serde round-trip).
- Asset dependency tracking is real: `diff` now propagates an in-place
  change of a dependency (a texture) to the files that use it to a
  fixpoint, so the model and the scene re-import; the editor's scan
  message reports the re-import count. Tested transitively in
  vela-assets.
- `AsyncLoader<T>` in vela-assets: bounded worker threads with a
  completion queue the main loop drains without blocking (the first
  half of the roadmap's async loading; the editor hookup still needs a
  GPU session). Tested with bounded waits.
- Import status: `vela_assets::import_status` compares a sidecar's
  importer version with this build's, and flags failed or
  artifact-missing imports; `vela inspect-project` prints the stale
  list with reasons. Verified against Emerald Horizons ("every imported
  asset is current"). Tested: six status cases plus the CLI report.
- Offline alpha cutout (parity bug): the CPU renderer ignored the
  material's alpha cutout, so foliage cards drew as solid rectangles
  with black transparent texels. `SnapshotMaterial` now carries
  `alpha_cutout`/`alpha_threshold`; the tracer walks past discarded
  texels for eye, shadow and ambient rays. A 320x180 understory
  close-up shows fern silhouettes along the path instead of black
  quads. Tested with a half-transparent card in front of a wall.
- Gzip scene container: `Scene::save` compresses a `.gz` path and
  `Scene::load` inflates by magic bytes (JSON still the format;
  `write_bytes_atomic` added to vela-core). Verified end to end - a
  gzipped starter scene (6.9 KB -> 1.2 KB) loads through
  `vela inspect-project` - plus a 50-entity round-trip test.
- GPU access was suspended by the user this session: no NVIDIA command
  ran and nothing was reconfigured. Realtime captures, the path-trace
  display and the preset benchmarks remain NOT VERIFIED - GPU ACCESS
  TEMPORARILY UNAVAILABLE.- The editor's project scan now reports stale imports: `stale_imports`
  lists sidecars whose importer version changed, failed imports or
  missing artifacts with the reason, and the rescan summary appends the
  count and first entry. Tested headlessly against a temp project.- Emerald rocks: the 100 procedural sphere rocks (grey eggs in the
  wide capture) are mostly the real Poly Haven boulder now - 15 hero
  instances at 1.2-2.4 scale, 30 mossy sphere accents kept. Triangle
  budget drove the count (the boulder is 66k triangles): 40 cost
  2.6 M, 15 cost about one million. Determinism PASS; the scene loads
  through inspect-project (8,813 entities).
- The 4-sample wide CPU render with cutout is clean foliage, but the
  honest read against the reference is still "improved, not
  convincing": repetitive tree silhouettes, a warm ground palette and
  very dark ferns.- Measurable path-trace convergence: `vela_scene::psnr` plus a
  `vela path-trace-report` CLI command that renders a high-sample
  reference and accumulates one-sample passes through the runtime's own
  plan and denoiser, printing raw vs denoised PSNR per pass. On a 48x27
  starter scene (12 spp reference) the denoised image is about 1 dB
  above raw at every pass (33.92 vs 32.99 at pass 1); the raw curve
  wobbles because the reference is noisy at 12 spp. Reproducible and
  GPU-free.- Per-asset import settings: ImportSettings (gltfDependencies, default
  true) round-trips through the sidecar params map, which was always
  empty; `vela import <project> <file> [--param key=value]` is the new
  CLI workflow. Verified end to end: with the setting off the glTF's
  referenced texture is not copied, with the default it is.- Understory palette: the procedural fern/grass/leaf cards were
  saturated dark greens (mean luminance ~68/255) that read black in
  shade; measured against the real fern asset (86, 98, 42) they now use
  that yellow-green palette - (78, 100, 44), (68, 98, 39), (83, 125, 43)
  after regeneration. A 320x180 CPU close-up reads green instead of
  near-black.- Runtime path-traced mode now traces real CPU passes:
  `PathTraceMode::trace` runs a bounded pass through the plan (offline
  tracer, 1 spp, 1 bounce, per-pass seed), converts and averages the
  RGBA8 result and returns the resolved image (denoised on request).
  The frame loop caches the snapshot by content revision (edits and
  scene switches rebuild it and restart the accumulation) and converts
  the runtime camera to the tracer's. Headless test: two passes resolve
  a 16x9 image, the target stops it, a scene change restarts it. The
  resolved image's display upload is the GPU half - NOT VERIFIED.- Footpath: the 84 dirt patches had random widths and a +-9 degree yaw
  jitter that sawed the band into planks; the width now follows the
  curve smoothly and the jitter is +-4 degrees. Verified with a
  determinism check and a 320x180 CPU close-up (continuous trail).
- Known defect recorded for a future session: snapshot_from_scene does
  not flatten Spline entities, so a spline ribbon renders in the
  realtime hosts but silently vanishes from offline renders and the
  path tracer.- The spline snapshot gap is fixed: `Spline::ribbon` now lives in
  vela-scene (vela-renderer's spline_ribbon adapts it), and the snapshot
  flattens spline entities into ribbon triangles with their world
  transform and material - offline renders and the path tracer no
  longer lose trails. Tested for geometry and for the snapshot path.
  The Emerald footpath could now become one spline ribbon.- The Emerald footpath is one spline ribbon: the 84 overlapping dirt
  patches became a single Spline entity (worldtools `spline_comp`),
  each point above the highest ground across the ribbon width, and the
  ribbon is sampled every 0.5 m (was 2 m) in the runtime, the editor
  and the snapshot alike. Verified: determinism PASS, inspect-project
  (8,730 entities), and a 320x180 CPU render showing one continuous
  trail hugging the ground.- Linear HDR path-trace passes: `render_scene_hdr` returns the linear
  radiance before exposure and tone mapping (the byte renderer is
  unchanged and now shares its row loop). The runtime's trace and
  `vela path-trace-report` accumulate linear passes, so noise converges
  in light rather than display space - the documented compromise is
  gone. Tested: an emissive quad's HDR output exceeds 1.0 while every
  byte equals its tone-mapped value.- Tree height variety: measured across species, scales spanned only
  +-20% (0.80-1.25) - the same silhouette repeated. The generic plant
  range is now 0.65-1.45 (firs 0.65-1.45, jacarandas 0.68-1.36);
  determinism PASS.
- The convergence report now measures linear radiance: at 48x27 with a
  12 spp reference, raw/denoised PSNR is 27.65/28.16 at pass 1 and
  29.05/29.70 at pass 3 - the denoiser gains 0.5-0.65 dB per pass. The
  absolute values are lower than the display-space ones because
  radiance has a wider dynamic range; that is the honest measure.- Imports validate what they copy: textures are really decoded (image
  crate formats), KTX2 is checked against its identifier, .gltf must be
  JSON with an asset section and .glb must carry its magic - a broken
  file is reported at import instead of failing later. The editor test
  fixtures that imported fake files now write real content. vela-assets
  has 29 tests, the editor 224.- The 4-sample wide capture of the widened tree scales (0.65-1.45)
  finished: the stand shows more varied heights than the +-20% band,
  but the honest read is still "improved, not convincing" against the
  reference - 320x180 offline renders remain weak authority.
- Roadmap sweep: import validation, joints/constraints (ragdolls) and
  the audio mixer buses are ticked after checking them in the code;
  open items are down to 24.- Fixed-step render interpolation (physics): each body keeps its
  previous state, snapshotted before every step, and
  `interpolated_transform` returns the standard one-step-lag lerp by
  the accumulator fraction; a teleport resets it. Tested (half steps,
  1/3 and 2/3 positions, teleport). The render-side consumer belongs to
  the view path and waits for a GPU session - writing lagged transforms
  through the scene bridge would trip its external-write pull.
- Roadmap after the verified sweep: 24 -> 23 open items.- Shape casts: `PhysicsWorld::sphere_cast` sweeps a sphere next to the
  raycast and returns the first ShapeHit (body, distance, centre,
  normal). Sphere cores are exact; boxes use conservative advancement
  with a 0.1 mm contact tolerance (a strict test never converges at
  exact contact - the failing test found it). Tested: face hit,
  grazing hit where a ray misses, sphere body, layers/distance,
  overlapping start. vela-physics: 50 tests.- Scene loading goes through a reader: `Scene::load_reader` parses
  from any Read (plain or gzip by magic), so the file is never held
  twice in memory; `Scene::load` is a buffered-file wrapper. Tested:
  both containers, a future schema version refused through the reader,
  and an empty stream erroring. vela-scene: 201 tests. This is the
  step the "streaming a scene in parts" roadmap item builds on.- Scene streaming: `Scene::load_streaming(reader, on_entity)` hands each
  entity record to a callback as it parses (a manual DeserializeSeed over
  the top-level map, with every other field keeping its serde name and
  default). `Scene::load_reader` delegates to it, so the ordinary load
  path is the streaming path and the whole existing suite exercises it;
  the gzip container still works by magic. Tested: callback order/count,
  and a fully non-default scene streaming equal to a plain parse.
  vela-scene: 202 tests.- glTF 2.0 mesh export: `write_gltf` writes POSITION (with min/max),
  NORMAL, TEXCOORD_0 and 32-bit indices as one primitive with a neutral
  material and a .bin buffer sidecar; an empty mesh is refused. Verified
  by round-trip through the engine's own `load_gltf_mesh` (same
  vertices, normals, UVs, indices). vela-renderer: 153 tests.- Forest calibration against the downloaded reference image (the
  engagebellingham hero photo): the reference measures mean RGB
  (86.5, 96.2, 57.2) with median luma 76, the forest (76.6, 71.2, 49.8)
  and 47 - green-dominant and much brighter than ours. A change to 500
  ferns and exposure 1.35 was rendered (2 spp) and measured: mean R fell
  to 68.4 and p90 to 126.2 with the median unchanged, a WORSE match, so
  it was reverted. Why the exposure lift did not raise the median is
  unexplained; resolving it needs GPU-quality captures.
- The asset browser already shows real thumbnails (decoded through the
  shared texture decoder and cached as egui textures in ui.rs) - a
  duplicate state-level preview was written, found redundant and
  reverted, and the roadmap item is ticked as verified in code.- Shared-mutable-state audit (roadmap): every Mutex/atomic in the
  workspace is a cross-thread bridge (audio mixer to the cpal callback,
  device-lost flags, async readback slots, script budget/context), a
  cancellation flag (offline renderer), a lock-free counter (scene ids,
  async pending) or an interior-mutability UI cache. No static mut,
  lazy_static or thread_local exists. Ticked in the roadmap.- The ambient-fill forest capture was measured against the reference
  and reverted: ambientIntensity 0.34 -> 0.52 moved the median luma only
  47.3 -> 47.8, because the offline renderer mixes the flat ambient with
  the sampled sky by IBL intensity - with IBL on, ambientIntensity is
  largely overridden. Recorded so a future session does not retry it.
- `vela export-texture <source> <out.png>` re-encodes any supported
  texture (PNG/JPEG/WebP/KTX2/HDR) through the shared decoder - the
  texture half of the exporter item. Tested (PNG round-trip, broken
  input errors).- An end-to-end CLI workflow was run on a temp project: new-project,
  import (status current), export-texture, inspect-project and export
  (6 files plus vela-runtime.exe). It exposed that the export shipped the
  project's .vela cache; '.vela' is now skipped and the export test
  seeds a cache and asserts it is left behind. vela-cli: 17 tests.- Compact binary scene container (.velab): the scene's JSON value as
  tagged binary (varints, zigzag signs, little-endian f64, a string
  table for repeated keys/paths). `Scene::save` picks it by extension,
  `load` by the VELAB1 magic; entities still stream through the load
  callback. Measured on a 40-entity scene: 23,747 bytes of JSON vs
  6,728 binary (72% smaller). Tested: value round-trips, repeated
  strings shrink, corrupt/truncated/trailing input errors without
  panicking or over-allocating, scene round-trip and disguised name.
  vela-scene: 207 tests. Roadmap: 17 -> 16 open.- Intent workflow defect found and fixed: after create-world, the
  starter camera sat at eye height under the new hill, so render-land
  produced a blank frame. create_world now frames the camera above the
  peak looking at the centre (reported as a modified entity). Verified
  end to end - the workflow (new-project, create-world, render-land)
  now renders the island under the sky - plus a test pinning the
  vantage, its downward facing and dry-run purity. vela-scene: 208
  tests.
- The Intent Layer workflow itself ran end to end on CPU: create-world
  (4 -> 5 entities), place-village (5 -> 46), set-mood (preset applied),
  render-land (CPU, 0.3 s at 320x180).- Terrain workflow verified end to end on CPU: a generated 64x64
  heightmap imported into region storage (one 25 KB .velaterrain file
  plus metadata, a Terrain entity created, spacing 2 m, height scale
  100 m) and exported back to OBJ with exactly 4,225 vertices and 8,192
  triangles - the heightmap's 65x65 grid and 64x64x2 quads.- The convergence report was run on the flagship forest (48x27, 5.9 M
  triangles): with a 12 spp reference the raw PSNR FALLS over passes
  (12.85, 10.19, 7.88) and denoising gains ~0.05 dB, unlike the
  low-dynamic-range starter scene (27.65 -> 29.05, denoise +0.5). The
  suspected cause is the reference under-sampling the extremely bright
  sun pixels - a noisy reference punishes convergence toward the true
  mean - but that is a hypothesis; a much higher-sample reference (or a
  variance-aware metric) would confirm it. The metric is not yet
  trustworthy for HDR textured scenes.- Dark Fantasy Village (the second real project) verified through the
  current engine: inspect-project loads it (328 entities, imports
  current) and the CPU renderer draws it in 3.4 s (40,160 triangles,
  6 point lights, 220 textured materials, 0 ignored) as a moonlit
  village with glowing windows and lantern.- Object animations import: glTF node TRS channels become engine
  AnimationClips on their primitives (translation/scale verbatim,
  rotation through `euler_degrees_from_quat` - the inverse of the
  engine's XYZ apply, choosing the nearer Euler triple and unwrapping
  turns so 170 -> 190 stays continuous). The editor attaches the clip on
  import (`adopt_object_animation`, merged by name). Tested: the
  conversion, a glTF fixture (90 degrees around Y), the editor merge.
  Playback in the editor/runtime is GPU-session work.- Background scene loading: `BackgroundSceneLoad` parses a scene on a
  worker thread and drains entity records into a display scene per
  frame (id counter and revisions kept consistent), with `finish`
  returning the authoritative scene or the error. Tested: 50 entities
  arrive exactly once and the joined result matches; a missing file
  errors. The roadmap's streaming item is ticked.- Path-traced display upload (GPU-VERIFIED): `ImageDisplay` uploads the
  resolved linear image (Rgba32Float, nearest) and draws it into the HDR
  target, so the post pass tone-maps it and the screenshot path sees it.
  The runtime clears it when path tracing is off or the scene changes.
  Evidence: Dark Fantasy Village traced at 0.1 scale with 1 sample
  captured through the runtime - a 10x-blocky traced frame with the
  crisp HUD over it. Remaining GPU items: sun-shaft visuals, realtime
  forest captures, High/Medium/Low benchmarks.