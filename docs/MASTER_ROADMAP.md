# CUBES master roadmap

Status labels: **Not started**, **In progress**, **Implemented**, **Tested**, **Verified**.
Verified requires a real application workflow and evidence, not compilation.

Current commit: `e066f6d`.

| Workstream | Priority | Status | Next milestone |
|---|---|---|---|
| A — Stability and lifecycle | highest | In progress | the GPU is healthy again and the pond is verified on it; the two root causes of the 2026-12-01 TDRs are fixed and documented in `GPU_SAFETY.md` |
| B — Playable forest demo | high | Verified | first person, terrain collision, realistic movement, swimming, a pond that renders as water and a forest that moves in the wind; collision with solid objects and a character model are still missing |
| C — Rendering | high | In progress | HDR, ACES, sRGB output, the water path, the wind, a sun-driven atmosphere sky, the aerial perspective, GPU timestamps and in-engine capture are verified; IBL, CSM and SSAO/GTAO are not |
| D — Godot-inspired editor | medium | In progress | see `EDITOR_STATUS.md`; the mouse look, the Godot visual language and a debugger dock are in; floating docks, breakpoints and asset thumbnails are missing |
| E — Assets/physics/animation/scripting | medium | In progress | real physics bodies, script breakpoints and call stacks, a character model |

## Rules
- Preserve `project.vela.json`, `*.velascene`, `vela://`, `vela_*` MCP and crate names.
- No claim of completion without tests and visual evidence.
- Every cycle must advance at least two workstreams.
- Commit stable milestones locally; never push without permission.
- Never modify GPU settings, drivers, firmware or the registry, never send a display-reset
  hotkey and never capture the screen from outside a process that owns a swapchain. See
  `GPU_SAFETY.md`.

## Immediate next steps
1. IBL: render the sky into a cubemap, build the irradiance and the prefiltered
   specular maps, and add the BRDF lookup table. The atmosphere sky is the source of
   the environment map.
2. Cascaded shadow maps and SSAO/GTAO for the forest.
3. The ray tracing path behind an explicit opt-in, with acceleration structures and a
   raster fallback. The path stays off on this device after the GPU loss.
4. The editor: a 2D/3D/Script workspace switch, an asset browser with thumbnails, a
   timeline with real lanes, and breakpoints in the script debugger.
5. Collision with the solid objects of the forest, and a character model for the player.
6. Continue feature-by-feature Godot parity work in `FEATURE_PARITY.md`.
