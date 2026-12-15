# Architecture decisions

Short records of decisions that would otherwise be re-litigated. Newest last.

## 2026-12-03 — RT stays opt-in and off by default

The RTX 3060 Ti advertises `VK_KHR_acceleration_structure` /
`VK_KHR_ray_query` / `VK_KHR_ray_tracing_pipeline`, so hardware ray tracing
is reachable. No RT code ships yet; `ExperimentalFeatures` stays disabled.
SSR water must never be described as ray-traced reflections.

## 2026-12-04 — One physics world for editor and runtime

`vela-physics::ScenePhysics` is the single bridge: the editor binds it in
Play mode, the runtime binds it at load. Two implementations moving bodies
differently was an audit finding, not a migration.

## 2026-12-15 — Vegetation thinning is a shared renderer rule

`keep_vegetation` lives in `vela-renderer::culling` and is keyed on the
stable entity id, so editor and runtime show the same grass population
with no circular pop boundary. Density: full to 24 m, `(24/d)^0.85`, 5%
floor, max 420 m.

## 2026-12-15 — Terrain is a recipe plus deltas, not baked mesh data

`TerrainParams` (seed/resolution/island) generate the sheet deterministically
everywhere; sculpting stores only per-vertex deltas
(`MeshComponent.terrain_deltas`). Renderer meshes are keyed by parameter
set + delta hash. Old scenes without the fields load as the canonical island.

## 2026-12-15 — Audio has a silent fallback by design

`vela-audio` opens the default cpal device when present and otherwise runs
the same mixer silently. Gameplay code never branches on device presence;
a missing device is a log warning, not an error path.

## 2026-12-15 — Offline rendering is CPU-first and progressive

`vela-scene::offline` raymarches the shared heightfield definition (not a
second scene format), renders band by band with cancellation, and is the
Render Lab proof path on machines without a usable GPU. The real-time
renderer remains the quality reference; the CPU path states its limits
(sky-only reflections, one-bounce sun visibility) in its module docs.

## 2026-12-15 — Nature Forest removed; Emerald Horizons is the showcase

The provenance audit (`docs/reports/forest-provenance-audit.txt`) found no
licence evidence for the converted Unity asset-store content, so the
project was deleted entirely (record:
`docs/reports/nature-forest-removal-2026-12-15.txt`). The original
`Emerald Horizons` showcase (CUBES-generated primitives only) is the
distributable demo path. Nothing is pushed to the remote without
re-verification.
