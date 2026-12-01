# CUBES master roadmap

Status labels: **Not started**, **In progress**, **Implemented**, **Tested**, **Verified**.
Verified requires a real application workflow and evidence, not compilation.

Current commit: `2a56af9`.

| Workstream | Priority | Status | Next milestone |
|---|---|---|---|
| A — Stability and lifecycle | highest | In progress | GPU recovered and re-verified after the 2026-12-01 TDRs; the two root causes are fixed and documented in `GPU_SAFETY.md` |
| B — Playable forest demo | high | In progress | first person, terrain collision, realistic movement and a pond are implemented; visual verification of the pond waits for the GPU |
| C — Rendering | high | In progress | HDR, ACES, sRGB output, the water path and in-engine capture are implemented; real RT, IBL, CSM, SSAO/GTAO are not |
| D — Godot-inspired editor | medium | In progress | see `EDITOR_STATUS.md`; many workflows verified, advanced features missing |
| E — Assets/physics/animation/scripting | medium | In progress | real physics bodies, animation tracks, script debugging |

## Rules
- Preserve `project.vela.json`, `*.velascene`, `vela://`, `vela_*` MCP and crate names.
- No claim of completion without tests and visual evidence.
- Every cycle must advance at least two workstreams.
- Commit stable milestones locally; never push without permission.
- Never modify GPU settings, drivers, firmware or the registry, never send a display-reset
  hotkey and never capture the screen from outside a process that owns a swapchain. See
  `GPU_SAFETY.md`.

## Immediate next steps
1. Reboot the machine to recover the GPU, then run one short controlled runtime session
   with `--benchmark --screenshot` against `projects/Nature Forest`. Never run a build
   older than `3c275a5`.
2. Verify the pond visually: the water surface, the shoreline, the transparency and the
   swimming.
3. Add hardware timestamp queries so the frame time is measured on the GPU and not only
   on the CPU.
4. Restore real ray tracing behind an explicit opt-in, with acceleration structures and a
   raster fallback.
5. Continue feature-by-feature Godot parity work in `FEATURE_PARITY.md`.
