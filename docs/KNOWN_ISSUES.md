# Known issues

Updated 2026-12-02.

| Issue | Severity | Evidence | Status |
|---|---|---|---|
| Windows reports RTX 3060 Ti "GPU is lost — reboot required" | critical | `nvidia-smi` after the 2026-12-01 TDRs; adapter enumeration falls back to Microsoft Basic Render Driver | Requires reboot. Root cause is documented in `GPU_SAFETY.md`: the first TDR came from the old per-entity import path, the second from an operating-system screen grab while the swapchain was presenting. The experimental wgpu ray-tracing features stay disabled on this device. |
| egui-wgpu panic "Failed to create staging buffer for index data" during forest play mode | high | `editor-play` log, index count 2004, required 8016 bytes, actual 12288 | Symptom of GPU loss and staging allocation failure, not reproduced after the RT features were disabled. Not yet verified on a recovered GPU. |
| Editor play mode froze with the 114k-entity forest | resolved | `Responding=False` before culling; responsive after bounds-based culling | Implemented |
| No water in forest | resolved | The source Unity scene contains no water | Implemented: the basin is carved into the heightmap, the water surface carries the baked depth, and the shader gives it fresnel, waves, a sun highlight, foam, transparency and shadows. Not yet seen on a recovered GPU. |
| The forest scenery is re-seated by the pond tool, not by the importer | low | `tools/forest/carve_pond.py` rewrites the scene's entity positions | By design. The tool always starts from the untouched heightmap in `assets/terrain_height.original.json`, so it is idempotent. Re-run it after importing a new Unity scene. |
| Ray tracing advertised by capability flags but not used | medium | `GraphicsCapabilities` reports adapter features; the device uses stable features only | Honest: not implemented |
| 3D player is a camera, not a character model | medium | The player is the first-person camera entity | By design for a first-person demo. No body mesh or animation yet. |
| No animation timeline, script editor, CSM, SSAO, IBL, DOF, TAA | medium | feature matrix | Not implemented |
| GPU frame time is not measured | medium | The renderer does not request the `TIMESTAMP_QUERY` device feature | Not implemented. The reported frame times are CPU side. |
| No foliage wind | low | The vegetation is static | Not implemented |
| The OpenCode image budget is not persisted across restarts | low | `packages/core/src/session/image-budget.ts` keeps the learned budget in memory | Known limitation of the upstream design. The configured budget is still applied on every request. |
