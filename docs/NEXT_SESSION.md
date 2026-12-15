# Next session — state at 2026-12-16 (HEAD 3eea1be and later)

Read PROGRESS.md (latest entries first) and TASKS.md. Evidence for the
GPU pass: docs/evidence/gpu-pass-2026-12-16/FINDINGS.md.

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

## Verified on screen (2026-12-16 GPU pass)

- Village hero passes visual gate (presence rings, textured houses,
  lantern pools, tower framing). Scene camera locked to verified pose.
- Editor: full shell renders (app bar, outliner 328 nodes, inspector
  summary + selected Camera fields, Settings incl. AI page, palette,
  Render Lab queue panel, Game Studio script dock). Fresh-profile
  default layout is correct; persisted user layout may hide outliner
  (View → Reset Workspace Layout restores).
- Gameplay: spawn HUD objective, W-walk with grounding, Lua firing,
  60 FPS. Full objective chain playthrough still owed (human session).
- Daytime templates render; Emerald establishing acceptable, Coastal/
  Alpine improved, Canyon still washed with spotted river segments.

## Fixed today (do not rediscover)

- Editor `--project` blank window: AutoNoVsync→Immediate/Mailbox never
  composite on Windows/Vulkan. Capability-aware FifoRelaxed/Fifo in
  BOTH editor and runtime (commit 0a89b2c + twin). Never reintroduce
  AutoNoVsync/Mailbox selection.
- Runtime `--benchmark-hidden` hang: hidden winit window gets no
  redraws; hidden benchmarks drive draw() directly (bf384d2).
- Crash 0xc0000409 = panic="abort" fastfail(7), mechanism proven,
  triggers unproven; dumps preserved at
  C:\Users\damie\cubes-crash-preservation-2026-12-16\. Panic hooks now
  log to %LOCALAPPDATA%\CUBES\logs\ before abort (live-fire check owed).
- ColliderShape serde casing (halfExtents) — village loads again.

## In flight / next

1. Editor bloom/post parity (2.6) — worker running; verify captures.
2. Beginner usability walkthrough (5.2) — internal, label honestly;
   record launch→world→render→save→reopen (needs GUI driving).
3. Freeze Dec 30: rebuild release editor+runtime+cli from tag,
   repackage (tools/package_submission.py, deterministic), clean-dir
   launch test, demo video, Devpost text final, presentation rehearsal.
4. USER G0 (Dec 16–19): Devpost browser fields/rules, Discord Google
   Form link, organizer questions (AI disclosure etc.) — drafts ready
   in docs/competition/ (REQUIREMENTS/DEVPOST_DRAFT/AI_DISCLOSURE).
   Disclosure decision locks Dec 22.
5. Optional if time: canyon river segment density (19→38), Coastal
   sand final polish, inspector spot sliders are DONE (1.14).

## Gates

Gate 1 Dec 22 (visuals) · Gate 2 Dec 27 · FREEZE Dec 30 ·
submission-ready Jan 1 evening Dhaka · deadline Jan 2, 12:00 EST ·
live presentation Jan 3.
