# Overnight progress

Cycle of 2026-12-01 to 2026-12-02.

## Workstreams advanced

### 1. The forest now has a real pond

The Unity source scene has no water, so the basin had to be built. The imported Unity
heightmap is the single source of truth for both the terrain mesh and the runtime's
ground collision, so the pond was carved into it.

- `tools/forest/carve_pond.py` cuts a bowl with a raised bank around (434, −378), right
  in front of the spawn. It always starts from the untouched heightmap in
  `assets/terrain_height.original.json`, so it is idempotent.
- The terrain mesh was regenerated with one vertex per heightmap sample: 263,169
  vertices and 524,288 triangles. The rendered surface and the collision heightmap now
  agree exactly (worst difference 0.000 m over the sampled grid).
- `assets/models/pond_water.glb` is a flat water surface whose second texture
  coordinate carries the depth of the water in metres above the terrain. The shader
  reads that depth, so no depth pre-pass is needed.
- 878 entities that would have stood in the water were removed and 113,698 were
  re-seated on the new terrain.
- The water level is 2.20 m, the wetted radius about 26 m, the depth 2.25 m at the
  centre, and the wetted area about 2,060 m².

### 2. The water is no longer a flat blue rectangle

`crates/vela-renderer/src/shaders/scene.wgsl` gained a dedicated water path:

- Schlick fresnel with F0 = 0.02, so the water is nearly transparent when looked at
  straight down and mirrors the sky at grazing angles,
- a depth ramp from the body colour to the reflected sky,
- four octaves of animated travelling waves, with the ripple scale following the
  distance to the eye,
- a GGX sun highlight that uses the same roughness as the rest of the scene,
- the sky reflection matched to the background pass, with the sun's glow,
- shoreline foam where the water is shallower than 28 cm,
- depth-driven transparency, so the bottom shows through the shallows,
- shadow reception, and a discard for the fragments that are not over water.

### 3. Swimming

- `crates/vela-scene/src/components.rs` gained `WaterVolumeComponent` (centre, radius,
  level) and a `WaterVolume` component kind.
- `crates/vela-scene/src/character.rs` gained buoyancy, wading and swim strokes: a
  damped spring holds the character with the eyes above the surface, shallow water slows
  the walk, and the jump button becomes a stroke upwards.
- The runtime and the editor's Play mode both sample the water bodies and feed the
  shared controller, so they move identically.
- The editor's inspector shows and edits the water volume.

### 4. Shaders are validated without a GPU

The GPU is lost, so a WGSL mistake could not be found by running the renderer. A
`naga` based unit test now compiles every shader and validates it. It caught a real
type error in the first version of the water path.

### 5. The OpenCode image budget

- Ported the image budget patch from the `dev` branch to tag `v2.4.2`, branch
  `image-budget-242`, commit `3736ea66`.
- Built a Windows x64 binary that reports `opencode v2.4.2`.
- Installed it into the npm command line. The desktop app's staged copy is replaced by a
  watcher as soon as the running app releases the file, and a `RunOnce` entry covers the
  reboot.
- Tests: 15 image budget tests over the real serialized request body, 52 provider error
  tests, 12 config tests, 290 core session tests. All pass. The type checks for
  `packages/core`, `packages/ai` and `packages/schema` are clean.

### 6. Documentation

`GPU_SAFETY.md`, `PERFORMANCE_BENCHMARKS.md`, `PLAYABLE_DEMO.md`, `KNOWN_ISSUES.md`,
`RENDERING_STATUS.md`, `MASTER_ROADMAP.md`, `FEATURE_PARITY.md`, `AGENT_HANDOFF.md` and
this file were updated to match the code.

## Commits

| Commit | Content |
|---|---|
| `c66de53` | the pond, the water shader, the water volume, swimming, the shader test |
| `2a56af9` | the inspector's water section |

Earlier commits in this cycle: `3c275a5`, `83dd4a3`, `59cb401`, `76de787`.

## Blocked

- The GPU is lost. The user has to reboot the machine. No visual verification of the
  pond is possible until then.
- The desktop app's staged command line binary is locked by the running app. The
  watcher and the `RunOnce` entry take care of it once the app closes.

## Not done

- Hardware timestamp queries, so the frame time is still CPU side.
- IBL, CSM, SSAO/GTAO, SSR, volumetric fog, TAA and DOF.
- The real ray tracing path.
- Foliage wind.
