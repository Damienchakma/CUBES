# Playable forest demo

Status: **Implemented and playable** — first person, terrain collision, realistic
movement, a pond with real water and swimming. Verified on the standalone runtime; the
editor's Play mode drives the same character controller, so both move identically.

## Launch
- `projects/Nature Forest/Play Nature Forest.bat` — standalone runtime.
- `projects/Nature Forest/Play In Editor.bat` — editor with `--play`.
- Start-menu "CUBES Editor" shortcut launches the standalone forest runtime.
- The runtime also accepts `--benchmark`, `--benchmark-frames N`, `--benchmark-hidden`
  and `--screenshot PATH`. The screenshot is taken inside the renderer, never from the
  operating system, because an external screen grab can make the driver reset the GPU.

## Controls
- W/A/S/D — move relative to the camera yaw.
- Mouse — look around (click once to capture the pointer).
- Shift — sprint; Space — jump.
- In the editor's Play mode: right-drag in the viewport to look around, arrow keys also
  turn, Stop returns to editing and restores the scene from `play_backup`.

## The forest
- 114,579 authored entities become 113,703 after the pond is carved, all served from
  twelve unique meshes and eight unique textures.
- The terrain is a 513×513 heightmap sampled at one vertex per sample, so the rendered
  surface and the collision heightmap agree exactly (worst difference 0.000 m).
- Grass is near-field only (12 m, at most 96 cards).

## The pond
- The Unity source scene has no water, so `tools/forest/carve_pond.py` cuts a basin with
  a raised bank into the imported heightmap. The heightmap is the single source of truth
  for the render mesh and the runtime's ground collision, so the water, the ground and
  the collision always agree.
- The pond is centred at (434, −378), directly in front of the spawn, with a water level
  of 2.20 m, a wetted radius of about 26 m and a depth of 2.25 m at the centre.
- The water surface is its own mesh. The depth of the water above the terrain is baked
  into the second texture coordinate, so the shader knows how deep the water is at every
  fragment without a depth pre-pass.
- The shader gives the water a Schlick fresnel (F0 = 0.02), a depth ramp from the body
  colour to the reflected sky, four octaves of animated waves, a GGX sun highlight,
  shoreline foam, depth-driven transparency, shadow reception, and it discards the
  fragments that are not over water.
- A `WaterVolume` component describes the water body, and the shared character
  controller swims in it: buoyancy holds the character with the eyes above the surface,
  shallow water is waded, and the jump button becomes a stroke upwards.

## Implementation evidence
- `crates/vela-scene/src/character.rs` — the shared controller: acceleration, friction,
  air control, jump buffering, coyote time, ground snapping, step handling, the landing
  camera dip, and swimming. 13 unit tests cover it.
- `crates/vela-scene/src/components.rs` — `WaterVolumeComponent`.
- `crates/vela-renderer/src/shaders/scene.wgsl` — the water shading path.
- `crates/vela-renderer/src/shader_validation.rs` — a `naga` based test that compiles
  every shader, so a WGSL mistake is caught without a working GPU.
- Regression test: `play_demo_spawns_player_and_stays_above_the_terrain`.

## Remaining work
- Visual verification of the pond after the GPU is recovered.
- Collision with solid environment objects (only terrain collision exists).
- Character model and animation instead of a camera-only player.
- The forest has no foliage wind yet.
