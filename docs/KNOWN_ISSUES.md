# Known issues

Updated 2026-11-30.

| Issue | Severity | Evidence | Status |
|---|---|---|---|
| Windows reports RTX 3060 Ti "GPU is lost — reboot required" | critical | `nvidia-smi` after several editor/runtime launches; adapter enumeration falls back to Microsoft Basic Render Driver | Requires reboot; contributor factor: experimental wgpu ray-tracing features were requested in `8339f2d`, now disabled by default in `backend.rs` |
| egui-wgpu panic "Failed to create staging buffer for index data" during forest play mode | high | `editor-play` log, index count 2004, required 8016 bytes, actual 12288 | Symptom of GPU loss/staging allocation failure; not reproduced after RT features disabled, but not yet verified |
| Editor play mode froze with the 114k-entity forest | resolved | `Responding=False` before culling; responsive after adding bounds-based culling to `EditorApp::render_instances` | Implemented, awaiting post-reboot visual verification |
| No water in forest | medium | Source Unity scene contains no water; user requested a pond | Not started |
| Ray tracing advertised by capability flags but not used | medium | `GraphicsCapabilities` reports adapter features; device uses stable features only | Honest: not implemented |
| 3D player is a cube/capsule approximation | medium | `PlayDemo` spawns a scaled default mesh | Implemented, not visually verified |
| No animation timeline, script editor, CSM, SSAO, IBL, DOF, TAA | medium | feature matrix | Not implemented |
