# CUBES dependency map

Text graph of the live workspace at 2026-12-17. Arrows mean "depends on".

```
apps/vela-editor ──► vela-core, vela-scene, vela-renderer, vela-physics,
                    vela-scripting, vela-audio, vela-input, vela-assets,
                    vela-platform, vela-mcp
apps/vela-runtime ─► vela-core, vela-scene, vela-renderer, vela-physics,
                    vela-scripting, vela-audio, vela-input, vela-assets,
                    vela-platform
apps/vela-cli ─────► vela-core, vela-scene, vela-renderer, vela-mcp
crates/vela-mcp ───► vela-core, vela-scene
crates/vela-renderer ► vela-core, vela-scene   (wgpu, image, gltf)
crates/vela-scene ──► vela-core               (serde, glam)
crates/vela-physics ► vela-core, vela-scene
crates/vela-scripting ► vela-core, vela-scene (mlua)
crates/vela-audio ──► vela-core
crates/vela-input ──► vela-core
crates/vela-assets ─► vela-core, vela-scene
crates/vela-platform ► vela-core             (winit, wgpu)
crates/vela-ecs ────► vela-core               (DEAD: nothing depends on it)
```

Notes:
- `vela-renderer` and `vela-scene` are the two heaviest shared crates; both
  hosts (editor, runtime) depend on them, so their public interfaces need
  lead approval before changes.
- The offline renderer lives in `vela-scene` (snapshot + CPU path) and the
  geometry provider lives in `vela-renderer`; the CLI and editor share both.
- No crate depends on `vela-cli` or `vela-mcp` except the apps.
