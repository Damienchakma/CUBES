# CUBES master roadmap

Status labels: **Not started**, **In progress**, **Implemented**, **Tested**, **Verified**.
Verified requires a real application workflow and evidence, not compilation.

Current commit: `4bac4a3` plus in-progress stability/play-demo work (see below).

| Workstream | Priority | Status | Next milestone |
|---|---|---|---|
| A — Stability and lifecycle | highest | In progress | GPU-driver stability after disabling experimental RT; editor/play shutdown regression |
| B — Playable forest demo | high | In progress | third-person player (implemented, awaiting visual verification), water pond |
| C — Rendering | high | In progress | HDR/bloom implemented; real RT, IBL, CSM, SSAO/GTAO not implemented |
| D — Godot-inspired editor | medium | In progress | see `EDITOR_STATUS.md`; many workflows verified, advanced features missing |
| E — Assets/physics/animation/scripting | medium | In progress | real physics bodies, animation tracks, script debugging |

## Rules
- Preserve `project.vela.json`, `*.velascene`, `vela://`, `vela_*` MCP and crate names.
- No claim of completion without tests and visual evidence.
- Every cycle must advance at least two workstreams.
- Commit stable milestones locally; never push without permission.

## Immediate next steps
1. Verify editor play-mode player after GPU recovery (the GPU is currently reported lost by Windows).
2. Add water material with Fresnel/depth/waves to the forest scene.
3. Restore real ray tracing behind an explicit opt-in, with acceleration structures and fallback.
4. Continue feature-by-feature Godot parity work in `FEATURE_PARITY.md`.
