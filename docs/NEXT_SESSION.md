# Next session

State at HEAD (see git log). Nature Forest was removed 2026-12-15
(see docs/reports/nature-forest-removal-2026-12-15.txt); Emerald Horizons
is the showcase project now. Working tree should be clean apart from
generated caches.

## Hard rules (unchanged)

- Never shut down, reboot, sleep, log out or power-cycle the computer.
- No driver/clock/voltage/power-limit/fan/BIOS changes. No stress tests.
- One GPU workload at a time; if the user is gaming, GPU work defers to
  CPU-side work. Read-only `nvidia-smi` before/after GPU runs.
- Commit locally, never push. Scene JSON edits via targeted Python only.

## Verified so far

- Forest fix cycle implemented and GPU-validated for the runtime
  (`docs/reports/forest-fix-validation-2026-12-15.txt`): grass thinning,
  fog, SSR pond, MSAA 4x at 9.20 ms/108.7 FPS 720p, 6,550 instances.
- Workspace: 388+ tests green, clippy `-D warnings` clean (re-run to get
  the exact current count).

## Concrete next tasks, in order

1. Launch the editor when the user is not gaming; walk every workspace tab
   (Studio/World Lab/Render Lab/Game Studio/AI Studio), the tool rail and
   the viewport toolbar; fix clipping at small window sizes. This is the
   top unverified surface.
2. ~~Editor MSAA resolve target~~ implemented (project sample count,
   MSAA colour+depth resolved into the swapchain); still needs its first
   editor launch to verify no validation errors, ideally alongside item 1.
3. Judge foliage flicker in motion (editor Play or runtime free camera),
   not from stills.
4. ~~Editor Play-mode audio~~ done: Play builds the shared `vela-audio`
   engine, registers `AudioSource` clips and syncs voices per step with
   the play camera as listener; tests use a silent WAV.
5. ~~Per-entity terrain parameters~~ done: `terrainSeed/Resolution/Island`
   on `MeshComponent` (serde-defaulted), renderer meshes keyed by
   parameter set, inspector fields, MCP `seed/resolution/island` args.
6. The `0xc0000409` editor crash from 2026-12-02 remains undiagnosed;
   capture stdout/stderr on any spontaneous editor exit.
7. Also done since the list above was written: World Lab terrain
   (generator, per-entity seed/resolution/island, sculpt brush, seeded
   rock scatter), `vela-audio` (runtime + editor Play), Lua
   `set_visible`/`destroy`/`play_sound`, editor Play-mode scripts,
   particle emitters, MCP `vela_generate_terrain`/`vela_scatter_rocks`,
   and the CLI `export` command. All CPU-tested; none GPU-verified except
   through the earlier runtime validation.
