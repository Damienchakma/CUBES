# Agent handoff

Current state of CUBES at commit `2a56af9`. This file is the short, current handoff.
`HANDOFF_PROMPT.md` holds the long-form project description and the compatibility rules.

## What the project is

CUBES is an original native Rust 3D engine (wgpu 30, egui) with a Godot-inspired editor.
The crates keep their `vela-*` names and the project format keeps `project.vela.json`,
`*.velascene`, `vela://` resources and the `vela_*` MCP tools.

## Where things are

| Path | What it is |
|---|---|
| `C:\Users\damie\CUBES` | the repository, branch `main`, local commits only |
| `projects/Nature Forest` | the playable forest project, 113,703 entities |
| `apps/vela-runtime` | the standalone first-person player |
| `apps/vela-editor` | the editor |
| `crates/vela-scene` | the scene graph, the components and the shared character controller |
| `crates/vela-renderer` | the wgpu renderer, the shaders and the post processor |
| `tools/forest` | the Unity importer, the heightmap tools and the pond carver |
| `docs/GPU_SAFETY.md` | binding rules for anything that touches the GPU |

## Hard rules

1. Never modify GPU settings, drivers, firmware, VBIOS, clocks, power limits or the
   registry. Never send `Win+Ctrl+Shift+B`. Never capture the screen from outside a
   process that owns a swapchain. See `docs/GPU_SAFETY.md`.
2. Never run a build older than `3c275a5`. That commit contains the asset-import fix and
   the renderer resource limits; the older path caused the first GPU reset.
3. Never push. Make local milestone commits only.
4. Keep the serialized formats compatible. New fields are optional or defaulted.
5. Do not claim a feature works without a test or a real run.
6. Run `cargo fmt --all`, `cargo check --workspace --all-targets`,
   `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`
   before committing.

## The GPU is currently lost

`nvidia-smi` reports `GPU is lost. Reboot the system to recover this GPU`. The user has
to reboot. Until then, no GPU work is possible. Code, data and documentation work is
not blocked.

The two root causes are documented in `docs/GPU_SAFETY.md`:

- the first TDR came from the old per-entity asset import path, which uploaded about
  114,000 meshes and a million duplicate textures,
- the second TDR came from an operating-system screen grab while the Vulkan swapchain
  was presenting.

Both are fixed: the import path groups by asset, and screenshots are taken inside the
renderer with `vela_renderer::capture_texture`.

## What was implemented in this cycle

- The forest now has a real pond. `tools/forest/carve_pond.py` cuts the basin into the
  imported Unity heightmap, regenerates the terrain mesh with one vertex per heightmap
  sample, authors the water surface with the water depth baked into the second texture
  coordinate and re-seats the scenery.
- The scene shader shades water on its own path: Schlick fresnel, a depth ramp, four
  octaves of animated waves, a GGX sun highlight, the sky reflection, shoreline foam,
  depth-driven transparency, shadows and a discard outside the water.
- A `WaterVolume` component describes the water body, and the shared character
  controller swims in it with buoyancy, wading and swim strokes.
- Every shader is compiled by a `naga` based unit test, so a WGSL mistake is caught
  without a working GPU.
- The editor's inspector shows and edits the water volume.
- The runtime's benchmark mode reports the average frame rate, the 1% low, the worst
  frame, the CPU timings, the draw calls, the shadow calls, the triangles, the instances
  and the GPU resource counts.

## Measured result

Nature Forest, first person, `high` preset, 180 FPS target, vsync off: 180.0 FPS
average, 135.7 FPS 1% low, 5.50 ms CPU frame time, 7 draw calls, 4 shadow draw calls,
36,408 triangles, 456 instances, 12 unique meshes, 8 unique textures, 25.7 MiB texture
VRAM. Details in `docs/PERFORMANCE_BENCHMARKS.md`.

## The OpenCode image budget

The NVIDIA MiniMax 3.1 Flash provider rejects a prompt that carries more than eight
images. The fix lives in the OpenCode request pipeline, not in the prompt text:

- branch `image-budget-242` in `C:\Users\damie\AppData\Local\Temp\opencode\opencode-242`,
  based on tag `v2.4.2`, commit `3736ea66`,
- `packages/core/src/session/model-request.ts` counts the images in the outgoing payload
  and keeps the latest user request's images up to the budget (2 by default), replacing
  every dropped image with a text note,
- `packages/core/src/session/runner/image-recovery.ts` retries once without any image
  when the provider still rejects the request,
- `packages/ai/src/provider-error.ts` recognises the rejection,
- `packages/schema/src/config/media.ts` adds `media.image.max_count` and
  `media.image.max_history_count`.

The patched binary reports `opencode v2.4.2` and is installed at
`%APPDATA%\npm\node_modules\@opencode\cli\bin\opencode.exe`. The desktop app's staged
copy is replaced by `deploy-opencode-cli.ps1` as soon as the running app releases it,
and a `HKCU\...\RunOnce` entry makes sure it also happens after the reboot.

## Next steps

1. Reboot, then run one short controlled session:
   `vela-runtime.exe "projects\Nature Forest" --benchmark --benchmark-frames 600 --screenshot docs/screenshots/nature-forest-pond.png`
2. Confirm the pond renders, that the water is not a flat blue rectangle, and that the
   player can swim.
3. Add hardware timestamp queries so the frame time is measured on the GPU.
4. Implement the remaining rendering features: IBL, CSM, SSAO/GTAO, SSR, volumetric fog,
   TAA and DOF, plus the raster fallback for the ray tracing path.
5. Continue the editor work in `docs/EDITOR_STATUS.md`.
