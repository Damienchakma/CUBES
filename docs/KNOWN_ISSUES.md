# Known issues

## Editor crash `0xc0000409` (open, since 2026-12-02)

`vela-editor.exe` crashed with a Rust fast-fail on 2026-12-02, in the same
minute as a video-engine timeout (`0x141`). Five editor crashes are on
record that day. Recent launches (Dec 4–5) did not reproduce it, but one
launch exited by itself after ~25 s with no dump. Undiagnosed. Evidence:
`GPU_SAFETY_REPORT.md`. Next occurrence must be captured with
stdout/stderr redirected. The editor is not trusted unattended until this
is understood.

## Unverified surfaces (implemented, not yet visually confirmed)

- Frutiger Aero editor redesign (needs an editor launch and a human look;
  small-window clipping unexamined).
- Editor MSAA viewport path (`c2519d1`) — compiles and tests pass, first
  GPU launch pending; watch for validation errors on depth sample count.
- Terrain sculpt brush, rock scatter, particles — unit-tested placement and
  simulation, not yet seen on screen.
- Emerald Horizons composition (camera framing, lake shoreline, mountain
  seams) — scene loads in Rust and CPU-renders, but no human has seen it.
- Audio actually sounding through a device (mixer is unit-tested silent;
  editor/runtime device output unlistened since the cpal backend landed).
- Foliage flicker improvements are code-verified only; stills cannot prove
  temporal stability.

## Structural gaps

- Editor still does not run Lua scripts outside Play mode (Play mode does
  since `b626e92`); editor Play has no script debugger session.
- No skeletal animation import/playback (transform keyframes only).
- No prefab system; instancing is per-entity.
- Terrain primitive is one generated sheet per parameter set — no chunked
  streaming terrain yet; per-entity seed/resolution/island exist, sculpt
  deltas are stored per entity.
- Nature Forest is third-party-derived content (see
  `docs/reports/forest-provenance-audit.txt`): keep local-only, never push,
  and do not present the forest screenshots as original CUBES work.
  Local `main` was 86 commits ahead of `origin/main` at audit time —
  verify the remote state before any future push is even considered.
- `projects/Nature Forest/.vela/filesystem_cache.json` has a pre-existing
  uncommitted modification of unknown ownership. Preserved deliberately;
  do not commit or discard it without establishing what changed it.
