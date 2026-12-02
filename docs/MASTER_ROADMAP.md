# CUBES master roadmap

Status labels: **Not started**, **In progress**, **Implemented**, **Tested**, **Verified**.
Verified requires a real application workflow and evidence, not compilation.

Current commit: `e066f6d`.

| Workstream | Priority | Status | Next milestone |
|---|---|---|---|
| A — Stability and lifecycle | highest | In progress | the GPU is healthy again and the pond is verified on it; the two root causes of the 2026-12-01 TDRs are fixed and documented in `GPU_SAFETY.md` |
| B — Playable forest demo | high | Verified | first person, terrain collision, realistic movement, swimming, a pond that renders as water and a forest that moves in the wind; collision with solid objects and a character model are still missing |
| C — Rendering | high | In progress | HDR, ACES, sRGB output, the water path, the wind, GPU timestamps and in-engine capture are verified; a physical sky, IBL, CSM and SSAO/GTAO are not |
| D — Godot-inspired editor | medium | In progress | see `EDITOR_STATUS.md`; many workflows verified, advanced features missing |
| E — Assets/physics/animation/scripting | medium | In progress | real physics bodies, script debugging, a character model |

## Rules
- Preserve `project.vela.json`, `*.velascene`, `vela://`, `vela_*` MCP and crate names.
- No claim of completion without tests and visual evidence.
- Every cycle must advance at least two workstreams.
- Commit stable milestones locally; never push without permission.
- Never modify GPU settings, drivers, firmware or the registry, never send a display-reset
  hotkey and never capture the screen from outside a process that owns a swapchain. See
  `GPU_SAFETY.md`.

## Immediate next steps
1. A physical sky and a time of day: the sky colours of the forest are the washed out
   sunset of the Unity source scene. A sun-driven sky is also the source of the
   environment map that IBL needs.
2. IBL: render the sky into a cubemap, build the irradiance and the prefiltered
   specular maps, and add the BRDF lookup table.
3. Cascaded shadow maps and SSAO/GTAO for the forest.
4. The ray tracing path behind an explicit opt-in, with acceleration structures and a
   raster fallback.
5. Collision with the solid objects of the forest, and a character model for the player.
6. Continue feature-by-feature Godot parity work in `FEATURE_PARITY.md`.
