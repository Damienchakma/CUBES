# Devpost submission draft (fields to confirm at G0 browser check)

> Devpost returns 403 to scrapers; exact fields/video rules UNVERIFIED.
> Fill bracketed items after the Dec 16–19 human browser capture.
> Deadline: Jan 2, 12:00 EST. Internal hard-submit: Jan 2 20:00 Dhaka.

## Title / tagline
CUBES — a small original Rust 3D creative studio & game engine
[confirm field lengths at G0]

## Inspiration
Building 3D worlds usually means heavyweight engines and steep
toolchains. CUBES asks: how small can a real editor + renderer +
game runtime be while staying pleasant for artists and programmable
for agents? An original, dependency-light Rust codebase (~15 crates)
with a Frutiger-Aero-inspired editor, a Bryce-inspired World Lab,
a Render Lab with threaded CPU proof renders, and an MCP/CLI Intent
Layer that lets AI assistants build worlds deterministically.

## What it does
- Editor (Studio / World Lab / Render Lab / Game Studio workspaces):
  grouped outliner, typed inspector with revert, gizmo editing,
  movable/resizable windows with persisted layouts, first-run tour.
- Renderer: realtime PBR (CSM shadows, SSAO, IBL, SSR water, bloom,
  point/spot lights ≤12, procedural textures, terrain painting,
  wind sway) + offline full-scene CPU renderer (snapshot+BVH,
  textured direct lighting + 1-bounce, deterministic seeds).
- World Lab: seeded terrain generation/sculpt/erode, scatter,
  presets, templates (Emerald Horizons, Coastal, Canyon, Alpine).
- Game slice: Dark Fantasy Village — walkable, collidable, Lua
  objective chain (light 3 lanterns → Presence wakes), ambient
  generated audio, HUD.
- Intent Layer: create_world / place_village / set_mood via MCP and
  CLI with dry-run previews (benchmark: 10/10 executed tasks ×2).

## How I built it
Rust · wgpu renderer (shared WGSL) · egui editor · action-mapped
input · Lua scripting (sandboxed) · rmcp MCP server · CPU offline
renderer. [Built-with tags TBD at G0]

## Challenges
GPU device-lost during development; an undiagnosed editor crash
(0xc0000409) under investigation; making the editor viewport match
the runtime grade; honest performance work (grid-overdraw bug found
by measurement: 16.2M → 79k triangles).

## What's next (roadmap, not claims)
Editor post-processing parity · spot-light inspector polish ·
terrain UV-scale · deeper offline GI · legacy-GL/portable targets.

## Links
[ ] Public repo URL (push only with user approval)
[ ] Build zip (Windows, RUN-FIRST + checksums)
[ ] Demo video [only if required/confirmed at G0]

## Disclosure
[Insert AI_DISCLOSURE.md text as locked at G2, Dec 22]
Third-party licences: THIRD_PARTY_NOTICES.md (525 crates).
