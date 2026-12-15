# Beginner usability — internal walkthrough (2026-12-16)

Label: **internal usability review** (lead-driven via synthetic
mouse/keyboard + screenshots), NOT a real-beginner test. A human
beginner session is still owed before submission (PLAN G1).

## Route attempted (fresh profile, Dark Fantasy Village via --project)

1. Launch → editor paints (after present-mode fix); Welcome dialog
   appears even though a project is already open (first-run only,
   fresh profile). Buttons: Create New Game / Open Existing Project /
   Start From Template / Learn CUBES / Browse Example Projects
   (planned, disabled) / Close / Don't show again.
2. Misclick landed "Start From Template" → Templates window:
   Basic 3D Starter usable; 7 planned template kinds listed but
   disabled. Finding: template entries that exist as packaged
   projects (Emerald/templates) are NOT reachable here — judges may
   expect examples here. "Planned" labels are honest but the button
   reads as if examples are missing entirely.
3. Tree selection: click "Main Camera" row → inspector shows
   Transform (m/°/× units, revert icons), Camera controller,
   FOV slider+numeric (42.0° from scene), Near/Far sliders,
   Components footer (Transform cannot be removed). Works as spec'd.
4. Tour card LIVE (second attempt, corrected coordinates):
   "Learn CUBES" → tour card bottom-left, Step 2 of 8 "Orbit the
   camera" (Step 1 auto-completed: Main Camera exists in the loaded
   project), Next disabled until predicate true. Right-drag orbit
   + tree selection of Main Camera auto-advanced to Step 4
   "Move the selection" (tour-card.png, tour-after-select.png).
   Remaining steps (move via gizmo/W, terrain add, Emerald preset,
   Play, Save) unit-tested but not driven live this pass.

## Verified live in this pass (real GUI)

- Launch to full shell rendering (app bar, scene tree 328 nodes,
  inspector summary + selected fields, bottom dock) in <60 s.
- Workspace switching (Studio/World Lab/Render Lab/Game Studio).
- Command Palette (Ctrl+K) search + execute Editor Settings.
- Settings window movable with nav/AI page (see screenshot matrix).
- Runtime: spawn HUD + WASD walk + grounding (gameplay captures).

## Confusing / missing feedback found

- Welcome over an already-open project on first run (by design,
  but judges opening the packaged DFV will hit it first).
- "Browse Example Projects (planned)" suggests examples don't
  exist; they ship in Projects/ but aren't surfaced here.
- Persisted user layout can hide the outliner (Reset Layout exists
  in View menu + Settings→Interface; not discoverable for beginners).
- Editor viewport has no bloom/post yet (2.6 in flight): windows
  read dim in editor vs runtime glow — confusing parity gap.
- Status bar can clip at maximized bottom edge under the Windows
  taskbar at some sizes.

## Time

Launch→painted editor: ~15 s. Launch→selected object inspector:
~35 s including load. Tour: reached Step 4 of 8 live within ~40 s
of launch (steps 5–8 not driven; gizmo drag + F6 + Ctrl+S by a
human remains the owed segment).
