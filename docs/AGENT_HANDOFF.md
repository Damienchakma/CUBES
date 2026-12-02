# Agent handoff

Current state of CUBES at commit `e066f6d`. This file is the short, current handoff.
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
7. Keep the number of images that enter a prompt small. The provider rejects a request
   with more than eight images, and the patched OpenCode binary keeps that budget
   itself, but the agent should not rely on it: sample the pixels of a screenshot with a
   script instead of reading the image into the conversation.

## The GPU is healthy again

`nvidia-smi` reports a normal RTX 3060 Ti at 50 °C. The two root causes of the
2026-12-01 resets are documented in `docs/GPU_SAFETY.md` and both are fixed: the import
path groups by asset, and screenshots are taken inside the renderer with
`vela_renderer::capture_texture` and `capture_hdr_texture`.

Keep GPU runs short and controlled. Never run a build with the old import path.

## What was implemented in this cycle

- The pond renders as water. Three separate bugs had to be fixed:
  1. the glTF importer replaced an authored material with the glTF default when the
     file had no material of its own — `ImportedPrimitive::material` is now optional,
  2. the animation clock was the Unix epoch in an `f32`, whose resolution there is
     minutes, so the wave phase lost its spatial part and every wave froze — the
     renderer now uses a monotonic clock that starts at zero,
  3. the reflection was a mirror of a near-white sunset horizon — it is now tinted by
     the absorption of water and darkened by the canopy of the forest around the pond.
- The water has six travelling waves in different directions, a fine ripple, a tree line
  in the reflection, a pond bed colour in the shallows, foam at the shore and
  depth-driven transparency. The scene's sky mode is `procedural`, so the pond reflects
  the clouds of the sky above it.
- The render cache is indexed by entity id and rebuilt after the meshes are loaded; the
  spatial index is keyed by the bounds of the mesh, not by the translation of the
  entity; transparent batches are drawn after the opaque geometry.
- Hardware timestamp queries measure the GPU: 0.77 ms for the scene pass, 0.05 ms for
  the shadow pass.
- The in-engine screenshot decodes the HDR buffer, so the capture is the image the
  display transform produced.
- The animation timeline and the script editor in the editor, and real MSAA.

## Measured result

Nature Forest, first person, `high` preset, 1280×720, 180 FPS target, vsync off:
180.0 FPS average, 161.4 FPS 1% low, 7.55 ms worst frame, 5.58 ms CPU frame time,
0.77 ms GPU scene pass, 8 draw calls, 4 shadow draw calls, 631,880 triangles,
787 instances, 13 unique meshes, 8 unique textures, 25.7 MiB texture VRAM. The raw
reports are in `docs/reports/`. Details in `docs/PERFORMANCE_BENCHMARKS.md`.

The player spawns on the bank of the pond at (424, 5.006, −340). The camera transform
in the scene is the eye position, not the character's feet.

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

The patched binary reports `opencode v2.4.2` and is installed in three places: the npm
command line, the desktop app's staged copy
(`%APPDATA%\ai.opencode.desktop\cli\2.4.2-x64\opencode-cli.exe`) and the desktop app's
resource copy (`%LOCALAPPDATA%\Programs\ai.opencode.desktop\resources\opencode-cli.exe`).
The swap was done by renaming the running executable, so the app was never stopped. The
running process still uses the old file; the next launch of the app uses the patched one.

## Next steps

1. Foliage wind: displace the vegetation in the vertex shader with the clock the water
   uses, and keep the naga shader test green.
2. IBL: render the procedural sky into a cubemap, build the irradiance and the
   prefiltered specular maps, and add the BRDF lookup table.
3. Cascaded shadow maps and SSAO/GTAO for the forest.
4. The ray tracing path behind an explicit opt-in, with acceleration structures and a
   raster fallback.
5. Collision with the solid objects of the forest, and a character model for the player.
6. Continue the editor work in `docs/EDITOR_STATUS.md`.
