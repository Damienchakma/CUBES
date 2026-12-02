# Known issues

Updated 2026-12-02.

| Issue | Severity | Evidence | Status |
|---|---|---|---|
| Windows reports RTX 3060 Ti "GPU is lost — reboot required" | critical | `nvidia-smi` after the 2026-12-01 TDRs; adapter enumeration falls back to Microsoft Basic Render Driver | Requires reboot. Root cause is documented in `GPU_SAFETY.md`: the first TDR came from the old per-entity import path, the second from an operating-system screen grab while the swapchain was presenting. The experimental wgpu ray-tracing features stay disabled on this device. |
| egui-wgpu panic "Failed to create staging buffer for index data" during forest play mode | high | `editor-play` log, index count 2004, required 8016 bytes, actual 12288 | Symptom of GPU loss and staging allocation failure, not reproduced after the RT features were disabled. Not yet verified on a recovered GPU. |
| Editor play mode froze with the 114k-entity forest | resolved | `Responding=False` before culling; responsive after bounds-based culling | Implemented |
| No water in forest | resolved | The source Unity scene contains no water | Implemented: the basin is carved into the heightmap, the water surface carries the baked depth, and the shader gives it fresnel, waves, a sun highlight, foam, transparency and shadows. Verified on the GPU in `docs/screenshots/nature-forest-pond-first-person.png`. |
| The pond rendered as a flat white sheet | resolved | `pond-check8.png` before the fix, `nature-forest-pond-first-person.png` after | Three causes, all fixed: the glTF importer overwrote the authored water material with the glTF default, the animation clock was the Unix epoch in an `f32` and froze every wave, and the reflection was a mirror of a near-white sunset horizon. |
| The glTF importer replaced an authored material with the glTF default | resolved | `ImportedPrimitive::material` is `Option<ImportedMaterial>`; the test `loads_a_minimal_gltf_triangle` asserts that a primitive without a material imports without one | Implemented in the runtime and in the editor |
| The animation clock was the Unix epoch in an `f32` | resolved | `SceneRenderer::animation_start` | Implemented: a monotonic clock that starts at zero |
| The forest scenery is re-seated by the pond tool, not by the importer | low | `tools/forest/carve_pond.py` rewrites the scene's entity positions | By design. The tool always starts from the untouched heightmap in `assets/terrain_height.original.json`, so it is idempotent. Re-run it after importing a new Unity scene. |
| Ray tracing advertised by capability flags but not used | medium | `GraphicsCapabilities` reports adapter features; the device uses stable features only | Honest: not implemented |
| 3D player is a camera, not a character model | medium | The player is the first-person camera entity | By design for a first-person demo. No body mesh or animation yet. |
| No animation timeline, script editor, CSM, SSAO, IBL, DOF, TAA | medium | feature matrix | The animation timeline and the script editor are implemented. CSM, SSAO, IBL, DOF and TAA are not. |
| GPU frame time is not measured for the post pass | low | the timestamp queries cover the scene and the shadow pass | The scene pass (0.74 ms) and the shadow pass (0.05 ms) are measured with hardware timestamp queries; the post pass and the present are not. |
| The pond bed is not refracted | low | the shader mixes the bed colour into the shallow water instead of sampling the scene below | Known limitation of the baked-depth water |
| The wind is one global direction with one strength | low | `shaders/wind.wgsl` uses a fixed direction | Implemented as a global wind with a project setting for the strength. Wind zones, a wind tree and a collision of the branches are not implemented. |
| The sky is washed out in the forest | low | `docs/screenshots/nature-forest-pond-first-person.png` | The sky colours come from the Unity source scene: a bright peach horizon at (1.0, 0.78, 0.62) and a pink zenith at (0.78, 0.42, 0.58). A physical sky and a time of day are not implemented yet. |
| The OpenCode image budget is not persisted across restarts | low | `packages/core/src/session/image-budget.ts` keeps the learned budget in memory | Known limitation of the upstream design. The configured budget is still applied on every request. |
