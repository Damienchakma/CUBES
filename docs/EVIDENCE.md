# Evidence ledger

No artefact, no claim. Every feature claim in docs/progress/submission
material must point at an artefact here: screenshot, render output, log,
measurement, or named test.

## UI baseline defects (user-supplied screenshots, 2026-12-15)

Screenshots S1 (main editor, Dark Fantasy Village open) and S2 (Settings,
AI & Automation tab) were supplied in-session as attachments. They are not
persisted as files in this repo (no binary attachment path was available);
the defect list below is transcribed from the mission brief and verified
against the live editor code paths.

| ID | Defect | Code location |
|---|---|---|
| UI-D1 | Three stacked top strips (OS title, menu bar, toolbar); project name twice; identical pill style for menus/tabs/tools | `ui.rs` menu_bar + editor_toolbar |
| UI-D2 | Left rail: five tiny unlabeled icons | `tool_rail_panel` |
| UI-D3 | Scene panel: flat 176-node list, no grouping/icons semantics, cramped Add row | `hierarchy_panel` |
| UI-D4 | Inspector mostly empty (“Nothing selected”); Object/World tabs cryptic | `inspector_panel`, `object_inspector` |
| UI-D5 | Viewport: flat-shaded primitives, no visible shadows/bloom, banded purple sky with horizontal streaks, near-black foreground | renderer (sky gradient, no dither; untextured primitives) |
| UI-D6 | Bottom dock text-only tabs, empty console, tiny type at 2560px | `bottom_panel`, `design::apply` (no DPI-aware sizing beyond UI scale pref) |
| UI-D7 | Settings: full-width slab, cannot move/resize/close visibly | `settings_window` (egui Window anchored, fixed min size) |
| UI-D8 | Settings interior: floating tiny fields in a void, debug-dump MCP form | `appearance_settings`, `mcp_settings` |
| UI-D9 | Same fixed-slab approach engine-wide; no floating/docked/persisted layouts | ui.rs windows |

## Artefact index (selected)

| Claim | Artefact |
|---|---|
| Forest grass/fog/SSR fixes work (historical, project removed) | `docs/reports/forest-fix-validation-2026-12-15.txt` was deleted with the project; numbers retained in PERFORMANCE_REPORT.md |
| Emerald Horizons runs fast | runtime benchmark log 2026-12-15: 0.77 ms, 78,820 tris (`docs/reports/emerald-runtime-2026-12-15.png`) |
| Dark Fantasy village runs + Lua fires | `docs/reports/dark-fantasy-runtime-2026-12-15.png`; log lines “The village wakes.” / “The motes stir…” |
| Cinematic stills C1–C5 | `docs/reports/dark-fantasy-c{1..5}-*-2026-12-15.png` (numeric means recorded in OVERNIGHT_PROGRESS) |
| IBL maps correct | `docs/reports/ibl-recheck-2026-12-15.bin` vs `tools/compare_ibl.py` (worst 0.61%/0.84%) |
| AO regression-free | AO Test capture SHA-256 `6f391d0a…8bf512` identical across 2026-12-04/15 runs |
| Nature Forest removed | `docs/reports/nature-forest-removal-2026-12-15.txt`; git ls-files scan clean |
| InnovArt deadline Jan 2 noon EST; 3 mandatory deliverables; Jan 3 live presentation | `docs/competition/RULES.md` (official site fetched 2026-12-15, URLs + access dates; Devpost fields explicitly unverified) |
| Submission gates G0–G7, organizer questions, disclosure draft | `docs/competition/PLAN.md` |

## Verification levels used in this repo

Implemented → Compiled → Unit-tested → Integration-tested → Runtime-tested →
Visually verified → Performance-validated → Compatible (hardware-tested).
A claim may only be stated at the level its artefact supports.
