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
