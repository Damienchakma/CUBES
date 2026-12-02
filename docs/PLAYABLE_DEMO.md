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
- The player spawns on the bank at (424, 5.006, −340), twelve metres from the water, and
  looks straight at the pond. The spawn point is the eye position: the camera transform
  is not the character's feet.
- The water surface is its own mesh. The depth of the water above the terrain is baked
  into the second texture coordinate, so the shader knows how deep the water is at every
  fragment without a depth pre-pass.
- The shader gives the water a Schlick fresnel (F0 = 0.02), six travelling waves with
  different directions and lengths, a fine ripple, a GGX sun highlight, shoreline foam,
  depth-driven transparency, shadow reception, and it discards the fragments that are
  not over water.
- The reflection is the sky the background pass draws — including its clouds — tinted by
  the absorption of water and darkened by the canopy of the surrounding forest, so the
  pond mirrors a tree line instead of a flat gradient.
- A `WaterVolume` component describes the water body, and the shared character
  controller swims in it: buoyancy holds the character with the eyes above the surface,
  shallow water is waded, and the jump button becomes a stroke upwards.

## Three bugs that made the pond look like a white sheet

The pond was a flat, pale sheet for three independent reasons. All three are fixed and
covered by tests where a test can cover them.

1. **The glTF importer overwrote the authored material.** `pond_water.glb` carries no
   material, and the importer used the glTF default (white, fully metallic, fully
   rough) for it. The authored water material was destroyed on every load. The imported
   material is now optional, and the scene keeps its own material when the file does
   not carry one.
2. **The animation clock lost its precision.** The renderer passed the Unix epoch time
   in an `f32`; at 1.8 billion seconds its resolution is minutes. The wave phase is the
   sum of the world position and the time, so the spatial part of it was rounded away
   and every wave froze in place. The renderer now uses a monotonic clock that starts
   at zero.
3. **The reflection was a mirror of a bright sunset horizon.** A horizon of
   (1.0, 0.78, 0.62) is nearly white after the exposure and the tone mapping. The
   reflection is now tinted by the absorption of water and darkened by the canopy.

## Implementation evidence
- `crates/vela-scene/src/character.rs` — the shared controller: acceleration, friction,
  air control, jump buffering, coyote time, ground snapping, step handling, the landing
  camera dip, and swimming. 28 unit tests cover it.
- `crates/vela-scene/src/components.rs` — `WaterVolumeComponent`.
- `crates/vela-renderer/src/shaders/scene.wgsl` — the water shading path.
- `crates/vela-renderer/src/gltf.rs` — the optional imported material and its test.
- `crates/vela-renderer/src/shader_validation.rs` — a `naga` based test that compiles
  every shader, so a WGSL mistake is caught without a working GPU.
- Regression test: `play_demo_spawns_player_and_stays_above_the_terrain`.
- Screenshot: `docs/screenshots/nature-forest-pond-first-person.png` (taken inside the
  renderer with the GPU readback).

## Remaining work
- Collision with solid environment objects (only terrain collision exists).
- Character model and animation instead of a camera-only player.
- The forest has no foliage wind yet.
- The pond has no refraction of the pond bed yet: the bed is only mixed into the colour
  of the shallow water.
