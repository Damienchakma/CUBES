# Overnight progress

Cycle of 2026-12-02.

## Workstreams advanced

### 1. The forest moves in the wind

The grass and the trees were static. They now bend with the wind in the vertex shader.

- `crates/vela-renderer/src/shaders/wind.wgsl` holds the displacement. It is a shared
  include: the scene pass and the shadow pass prepend it, so the shadow of a tree stays
  under the tree while the tree moves.
- The bend grows with the square of the height above the base of the instance, so the
  trunk of a tree stays planted and the crown moves the most.
- Every instance has its own phase, so the forest does not move as one block, and a
  slow swell passes over the whole forest on top of the individual movement.
- The instance data carries the sway of the top of the mesh and the height of the mesh
  in two new vertex attributes. The rocks, the terrain and the water keep their sway at
  zero.
- The strength of the wind is a project setting, `RenderSettings::wind_strength`, with
  a field in the editor's project settings. The default is 1.0, so an old manifest
  without the field keeps working.
- The classification of what moves lives in the renderer (`vegetation_wind`), so the
  editor and the runtime agree.

The wind was verified with a controlled experiment rather than by eye: the same two
frames, at animation time 0 and at animation time 3, with the wind on and with it off.

| Region | Wind on | Wind off |
|---|---:|---:|
| Tree line | 43.6% of the pixels changed | 10.0% |
| Left trees | 43.8% | 2.9% |
| Ground (terrain) | 0.3% | 0.0% |
| Sky | 12.0% | 0.0% |

### 2. A reproducible clock for the shaders

The runtime can now fix the animation time: `--animation-time 2.0`. Two captures of
the same scene are then comparable, which is what made the experiment above possible.
The renderer keeps the override in `SceneRenderer::set_animation_time` and falls back to
its monotonic clock when there is none.

### 3. The pond is a pond again

The pond rendered as a flat, pale sheet. It took three independent bugs to make it look
that way, and all three are fixed:

- **The glTF importer overwrote the authored material.** `pond_water.glb` carries no
  material, and the importer used the glTF default (white, fully metallic, fully
  rough) for it, so the authored water material was destroyed on every load. The
  imported material is now `Option<ImportedMaterial>`; when the file has none, the scene
  keeps the material that was authored. The runtime and the editor both use it, and the
  glTF tests cover it.
- **The animation clock lost its precision.** The renderer passed the Unix epoch time in
  an `f32`; at 1.8 billion seconds the resolution of that number is minutes. The wave
  phase is the sum of the world position and the time, so the spatial part of it was
  rounded away and every wave froze in place — the water was a mirror of a flat sky. The
  renderer now keeps a monotonic clock that starts at zero.
- **The reflection was a mirror of a near-white sunset horizon.** The reflection is now
  tinted by the absorption of water, darkened by the canopy of the surrounding forest,
  and it carries the same structure as the sky the background pass draws.

The water now has six travelling waves in different directions, a fine ripple, a tree
line in the reflection, a pond bed colour in the shallows, foam at the shore and
depth-driven transparency. The scene's sky mode is `procedural`, so the pond reflects
the clouds of the sky above it.

### 4. The render path got faster and the measurements got real

- The render cache is indexed by entity id and rebuilt once the meshes are loaded, so
  the real bounds of a mesh are known when the spatial index is built. The index is
  keyed by the bounds of the mesh, not by the translation of the entity: the pond water
  carries its vertices in world space and sits at the origin.
- Transparent batches are drawn after the opaque geometry. The water does not write
  depth, so the terrain was painting over it.
- Hardware timestamp queries measure the GPU: 0.74 ms for the scene pass and 0.05 ms for
  the shadow pass at 1280×720.
- The in-engine screenshot decodes the HDR buffer, so the capture is the image the
  display transform produced and not the tone mapped buffer.
- The benchmark report creates its folder instead of silently dropping the file.

### 5. The benchmark of the playable demo

`docs/reports/benchmark-high-1280x720-2026-12-02.txt` and its hidden twin:

| Metric | Value |
|---|---:|
| Average | 180.0 FPS (5.56 ms) |
| 1% low | 167.2 FPS (5.98 ms) |
| Worst frame | 6.73 ms |
| CPU frame | 5.57 ms (0.26 cull, 0.57 submit, 0.01 post) |
| GPU scene pass | 0.74 ms |
| GPU shadow pass | 0.05 ms |
| Draw calls | 8 (4 for the shadow pass) |
| Triangles | 631,880 |
| Instances | 787 |
| Texture VRAM | 25.7 MiB |

The player now spawns on the bank of the pond at (424, 5.006, −340), twelve metres from
the water, and looks at it. The previous spawn was sixty-four metres away, which made
the pond a stripe on the horizon.

### 6. The OpenCode image budget is installed in the desktop app

The patched 2.4.2 binary now sits in both places the desktop app reads it from:

- `%APPDATA%\ai.opencode.desktop\cli\2.4.2-x64\opencode-cli.exe`
- `%LOCALAPPDATA%\Programs\ai.opencode.desktop\resources\opencode-cli.exe`

Windows allows a running executable to be renamed, so the swap was done without
stopping the app: the running process keeps the old file and the next launch of the app
starts the patched one. Both binaries report `opencode v2.4.2` and carry the image
budget patch.

### 7. Documentation

`PERFORMANCE_BENCHMARKS.md`, `PLAYABLE_DEMO.md`, `KNOWN_ISSUES.md`,
`RENDERING_STATUS.md`, `MASTER_ROADMAP.md`, `AGENT_HANDOFF.md` and this file were
updated to match the code and the measurements.

## Commits

| Commit | Content |
|---|---|
| `ee12f71` | the multisampling setting became real |
| `e066f6d` | the water rendering, the glTF material import, the animation clock, the render cache and the capture path |
| `11a61a7` | the wind, the fixed animation time and the wind setting |
| this cycle | the mouse look of the play preview, the Godot visual language of the editor, the debugger dock, the atmosphere sky in the forest and the aerial perspective |

## Not done

- IBL, CSM, SSAO/GTAO, SSR, volumetric fog, TAA and DOF. The distance fog that exists
  follows the sky and thins out with the height; it is not a volumetric fog.
- The real ray tracing path. It stays behind an explicit opt-in, and the opt-in stays
  off on this device after the GPU loss.
- Breakpoints and call stacks in the script debugger: the dock reports the errors and
  the problems of the open script, but it cannot stop a script on a line.
- Floating and reparentable docks, the 2D/3D/Script workspace switch and asset
  thumbnails in the editor.
- The pond bed is not refracted; the bed colour is mixed into the shallow water instead.
