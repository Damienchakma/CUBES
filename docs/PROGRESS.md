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
