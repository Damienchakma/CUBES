# CUBES feature capability matrix

Mission classes mapped onto the 140 classified rows of
`docs/product/CURRENT_CAPABILITY_AUDIT.md` (2026-12-16, read-only audit of
HEAD 9793ee1 + later commits). That file carries the row-by-row evidence
(file:line or capture); this page is the mission view.

| Mission class | Audit class | Count |
|---|---|---:|
| Implemented and verified | 1 Fully implemented + verified | 66 |
| Implemented but partially verified | 3 Partial | 32 |
| Implemented, not integrated | 2 Implemented not integrated | 3 |
| Prototype | 4 Prototype | 1 |
| Planned | 5 Planned | 2 |
| Broken | 6 Broken | 1 |
| Missing | 7 Missing | 35 |

A button, empty panel or stub never counts as a feature.

## Strengths (real, protect them)

- Deterministic generation pipeline (terrain recipes, materials, showcase
  worlds) replaying byte-identically.
- Realtime renderer core: GGX PBR, CSM, IBL, SSAO, SSR, fog, water, post
  dither, with shader-validation tests and GPU captures.
- Physics + character slice (fixed-step solver, capsule controller) and
  the sandboxed Lua API the village script uses.
- Intent/MCP/CLI parity with dry-run and a drift-proof agent guide.
- Descriptor-driven inspector + command registry; persisted docks/windows.
- Offline snapshot/BVH renderer with honest 1-bounce naming.
- Panic hooks verified live (exit code + log file).

## Missing or broken highlights

- Skeletal animation, skinning, IK, morph targets: missing.
- LOD meshes / impostors: missing.
- Terrain chunking, splines, biomes, vegetation scatter deltas: missing/partial.
- Asset-mesh pipeline: every showcase is primitives (0 imported meshes).
- OBJ/FBX import: classify then refuse.
- `vela-ecs`: dead code.
- Full objective-chain playthrough, audio audibility, human beginner session:
  unverified, not proven.

## Verification levels used from here

implemented -> unit-tested -> integration-tested -> runtime-verified ->
visually verified -> independently reviewed. A row moves up only with
evidence recorded in `docs/reports/CUBES_FEATURE_VERIFICATION.md`.
