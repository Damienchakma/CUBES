# Playable forest demo

Status: **Implemented** (third-person character, terrain collision, jump/gravity, camera follow);
**Verified** only for the standalone first-person runtime before this cycle.

## Launch
- `projects/Nature Forest/Play Nature Forest.bat` — standalone runtime.
- `projects/Nature Forest/Play In Editor.bat` — editor with `--play`.
- Start-menu "CUBES Editor" shortcut now launches the standalone forest runtime.

## Controls (editor play mode)
- W/A/S/D — move relative to camera yaw.
- Right-drag in viewport — look around; arrow keys also turn.
- Shift — sprint; Space — jump.
- Stop button — return to editing; scene is restored from `play_backup`.

## Implementation evidence
- `EditorState::spawn_play_demo` creates a visible player entity, finds the first-person scene camera,
  and spawns above the sampled Unity heightmap.
- `EditorState::step_play_demo` applies acceleration/deceleration, gravity, jump impulse, terrain
  clamping and a third-person follow camera.
- `EditorApp::update_play_preview` feeds egui keyboard/mouse input into the demo.
- Regression test: `play_demo_spawns_player_and_stays_above_the_terrain`.

## Remaining work
- Visual verification after GPU recovery.
- Water pond with Fresnel/depth/waves/reflections.
- Collision with solid environment objects (only terrain collision exists).
- Character model/animation instead of a scaled primitive.
