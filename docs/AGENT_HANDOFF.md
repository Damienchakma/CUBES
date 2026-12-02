# Agent handoff

Current state of CUBES at the commit that follows `ea171c2`, with the message
"engine: sandbox the scripting runtime and stop walking the scene every frame".
This file is the short, current handoff. `HANDOFF_PROMPT.md` holds the long-form project
description and the compatibility rules.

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
| `crates/vela-scripting` | the Lua runtime, the sandbox and the bridge to the scene |
| `tools/forest` | the Unity importer, the heightmap tools and the pond carver |
| `tools/sky_probe.py` | the CPU replica of the sky and of the environment maps |
| `docs/GPU_SAFETY.md` | binding rules for anything that touches the GPU |
| `docs/GPU_SAFETY_REPORT.md` | the read-only investigation of the 2026-12-02 incident |
| `docs/ENGINE_ROADMAP.md` | the plan of the engine workstream |
| `docs/ENGINE_STATUS.md` | the honest state of every engine subsystem |

## Hard rules

1. Never modify GPU settings, drivers, firmware, VBIOS, clocks, power limits or the
   registry. Never send `Win+Ctrl+Shift+B`. Never capture the screen from outside a
   process that owns a swapchain. See `docs/GPU_SAFETY.md`.
2. Never run a build older than `3c275a5`. That commit contains the asset-import fix and
   the renderer resource limits; the older path caused the first GPU reset.
3. **Every new GPU benchmark or rendering validation needs the explicit authorisation of
   the user first.** The authorisation is for one run and is consumed by it. State what
   the run does, how long it lasts, what it loads the GPU with, and that no setting is
   changed.
4. Never push. Make local milestone commits only.
5. Keep the serialized formats compatible. New fields are optional or defaulted.
6. Do not claim a feature works without a test or a real run.
7. Run `cargo fmt --all`, `cargo check --workspace --all-targets`,
   `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`
   before committing.
8. Keep the number of images that enter a prompt small. The provider rejects a request
   with more than eight images, and the patched OpenCode binary keeps that budget
   itself, but the agent should not rely on it: sample the pixels of a screenshot with a
   script instead of reading the image into the conversation.
9. **Two workstreams, always.** Every cycle advances at least one rendering task and at
   least one engine, editor, physics, scripting, asset or runtime task.

## The GPU

`docs/GPU_SAFETY_REPORT.md` holds the whole read-only investigation. The short version:

- The RTX 3060 Ti shows **no hardware fault**: no WHEA error, no thermal or power
  anomaly, 36 °C while idle, and the power limit is 200 W, which is the default, the
  maximum and the enforced limit. Nothing was changed.
- The "monitor NO SIGNAL" events are Windows display-mode failures
  (`0x1A8 OSGraphicsMonitorNoModeSetSdcFailedApply`) and driver black screens
  (`0x1B8`), several of them right after a video-engine timeout in `nvlddmkm.sys`
  (`0x141`). 123 such records exist over 45 days, and they started in October, before
  CUBES existed. CUBES is temporally adjacent to the clusters of 2026-12-02, but it is
  **not proven** to be their cause.
- **The Vulkan ICD is installed and working — the earlier claim that it was gone is
  retracted.** The NVIDIA driver registers it through the display-driver INF
  (`HKR,,VulkanDriverName` → `%13%\nv-vk64.json`), not through the Khronos registry
  key, and it copies its own loader to `System32\vulkan-1.dll`. `vulkaninfo` reports
  `apiVersion 1.4.357`, driver 621.01, and **290 device extensions**, including
  `VK_KHR_acceleration_structure`, `VK_KHR_ray_query` and `VK_KHR_ray_tracing_pipeline`.
  **No driver change was made and none is needed.**
- Three third-party overlay layers are injected into every Vulkan application on this
  machine: `VK_LAYER_RTSS`, `VK_LAYVE_steam_overlay` and
  `VK_LAYER_ROCKSTAR_GAMES_social_club`. That is an observation, not a cause.
- The kernel live dumps are root-owned and were not read. The report says so instead of
  claiming a cause.

## The first controlled GPU run

The user authorised one run on 2026-12-02. It was consumed by that run.

- Backend **vulkan**, adapter **NVIDIA GeForce RTX 3060 Ti**.
- 39.22 °C before → 43.28 °C after; power 21.46 W → 22.52 W; P8 idle. No timeout, no
  driver event, no throttling.
- Benchmark (preset Custom, 1280×720, vsync off, 120 warm-up + 30 measured frames):
  average 5.56 ms (179.7 FPS), 1% low 6.58 ms (151.9 FPS), worst 7.03 ms, CPU 5.60 ms,
  GPU scene pass 1.01 ms, GPU shadow pass 0.02 ms, 8 draw calls, 4 shadow draw calls,
  631,880 triangles, 787 instances, 13 unique meshes, 8 unique textures, 25.7 MiB
  texture VRAM.
- The pixels were sampled numerically, not looked at: no pure black anywhere, no white
  blowout. **That image shows the flat-ambient fallback**, because the IBL encoder of
  that build was invalid.

## What was implemented in this cycle

### Phase 2 — the image based lighting (implemented, numeric-verified, still not seen)

- `shaders/globals.wgsl` is the single uniform block of the renderer. The four copies of
  the `Globals` struct are gone, and a test compares the fields of the shader with the
  Rust struct so that the two cannot drift.
- `shaders/cube.wgsl` holds the table of the cube map, the Hammersley sequence, the
  cosine sampling and the GGX importance sampling.
- `shaders/ibl_sky.wgsl` renders the sky into a cube map (64², six faces).
- `shaders/ibl_convolve.wgsl` builds the irradiance map (32², 64 samples) and the
  prefiltered specular map (64², five mips, one roughness per level, 128 samples).
- `shaders/ibl_brdf.wgsl` builds the lookup table of the environment BRDF (128²).
- `crates/vela-renderer/src/ibl.rs` owns the maps: it builds them, hashes the sky so
  that they are only rebuilt when the sky changes, and holds them for as long as the
  bind group that reads them.
- `shaders/scene.wgsl` lights the surfaces with the environment: the irradiance for
  the diffuse part, the prefiltered map and the lookup table for the specular part.
- `SkySettings::ibl_intensity` is the strength of the environment light, with a field
  in the inspector. At zero the scene keeps the flat ambient it had before.
- `tools/sky_probe.py` reproduces the whole chain on the CPU: the sky, the cube map,
  the irradiance, the prefiltered map, the lookup table and the light on a few
  surfaces. The numbers are in `docs/reports/ibl-numeric-verification-2026-12-02.txt`.

### The IBL binding defect, found by the first GPU run

The run rejected the IBL encoder:

```
Dynamic binding offset index 0 with offset 64 would overrun the buffer bound to
'vela-ibl-face-bind-group' ... Buffer size is 384 bytes
```

A buffer bound with `as_entire_binding()` cannot take a dynamic offset: the rule is
`offset + binding_size <= buffer_size`, and `as_entire_binding()` makes the binding
size the whole buffer. The fix gives every dynamic group an explicit size, gives each
pass its own stride, and sizes each buffer to its last slot. Two regression tests hold
the last slot of every uniform buffer inside it and keep `as_entire_binding` out of the
module. **The fix is unit-tested and has not run on the GPU.**

### The two atmosphere defects, found numerically

1. The ground below the horizon was `bottom_color × strength × 0.25`, which multiplies
   a *surface albedo* with the strength of the atmosphere. It read `(2.21, 1.56, 1.47)`
   linear — white after the tone mapper — and it polluted the lower half of the
   irradiance map. The ground is an albedo and is no longer scaled. It now reads
   `(0.085, 0.060, 0.057)`, and the sideways irradiance is below the upward one
   instead of five times above it.
2. `smoothstep(0.02, -0.06, y)` has descending edges, which leaves the result
   undefined in WGSL. It is `1.0 - smoothstep(-0.06, 0.02, y)` now, and a test reads
   every `smoothstep` of every shader and fails when the edges are in the wrong order.

### Phase 3 — the engine: the scripting runtime

The audit found that the scripting layer was four functions in one shared Lua state,
that the sandbox leaked `io` and `os` (so `os.execute` was callable from a gameplay
script), that `ScriptComponent` was ignored, and that the runtime made **113,703 Lua
calls every frame**. All of that is fixed:

- **One Lua state per script file.** `ScriptInstance` owns its state; two scripts that
  both define `on_update` no longer overwrite each other.
- **A real sandbox.** The `io` and `os` libraries are never loaded, `dofile`, `load`,
  `loadfile` and `print` are removed, and the state has an instruction budget of
  250,000 per call and a memory budget of 32 MiB. Six tests try to run a program, to
  open a file, to compile a string and to load a module; one test runs an endless loop
  and checks that the budget stops it.
- **A real API.** `vela.get`, `vela.set`, `vela.transform`, `vela.set_transform`,
  `vela.move`, `vela.input`, `vela.log`, and the plain fields `vela.entity`,
  `vela.delta`, `vela.time`. The names and the shapes of the components are the ones of
  the scene file: `transform` with `translation` as an array of three numbers.
- **`ScriptComponent` is honoured.** `SceneScripts::bind` finds the entities that carry
  a script component and matches the path against the file name of the scripts. The
  runtime calls only those entities, and none when no entity asks for a script. The
  **113,703 calls per frame are gone**.
- **A script can change its entity.** The bridge writes the changes back into the
  scene through the same names and shapes the scene file uses.
- **Diagnostics.** `vela-scripting::diagnose` reports the line of a syntax error and
  `runtime_diagnostic` turns a runtime error into one. The editor's script panel uses
  both.

### Phase 3 — the engine: the hierarchy of the editor

The editor rebuilt a 113,703-entry child index every frame. The index now lives in
`apps/vela-editor/src/hierarchy.rs`, is built once and is kept until the hierarchy
changes. The scene carries two hints for that: `hierarchy_revision`, which changes when
an entity is created, deleted or moved, and `scene_id`, which tells two scenes apart.
Neither is written to the scene file, so the format is unchanged.

### Phase 3 — the engine: `--benchmark-hidden`

The flag was parsed and thrown away: `BenchmarkOptions::visible` never reached the
window, so the benchmark always ran with a visible window and always carried the
compositor noise the flag exists to remove. It now reaches
`WindowAttributes::with_visible`.

### The documents

`docs/ENGINE_ROADMAP.md` and `docs/ENGINE_STATUS.md` are new. The status document holds
the audit with file and line evidence, and it separates what is implemented from what
is compiled, unit-tested, integration-tested, runtime-tested and visually verified.

## Measured result (before the IBL cycle, on the Vulkan backend)

Nature Forest, first person, `high` preset, 1280×720, 180 FPS target, vsync off:
180.0 FPS average, 167.2 FPS 1% low, 6.73 ms worst frame, 5.57 ms CPU frame time,
0.74 ms GPU scene pass, 8 draw calls, 4 shadow draw calls, 631,880 triangles,
787 instances, 13 unique meshes, 8 unique textures, 25.7 MiB texture VRAM. The raw
reports are in `docs/reports/`. Details in `docs/PERFORMANCE_BENCHMARKS.md`.

The player spawns on the bank of the pond at (424, 5.006, −340). The camera transform
in the scene is the eye position, not the character's feet.

## What the sky looks like now

The sky of the forest is a physical single-scattering atmosphere: the colour is
computed from the direction of the sun, so the sky, the light and the reflection in
the pond agree with each other. The sun follows the source Unity scene (27° up, from
the left). The distance fog takes the colour of the sky in the direction of the view
and thins out with the height, so the far trees fade into the air instead of standing
in front of a flat backdrop. That sky is now also the environment of the scene: it is
rendered into a cube map and convolved into the maps of the image based lighting.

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

## Tests that were run

| What | Result |
|---|---|
| `cargo check --workspace` | clean, no warnings |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo fmt --all -- --check` | clean |
| `cargo test --workspace` | all pass: 53 in `vela-renderer`, 97 in `vela-editor`, 51 in `vela-scene`, 36 in `vela-scripting`, 19 in `vela-core`, 13 in `vela-runtime`, and the rest |
| naga validation of every shader | passes, including the three new passes of the environment maps |
| `python tools/sky_probe.py --scene` | the numbers in `docs/reports/ibl-numeric-verification-2026-12-02.txt` |

## Known problems

1. **The IBL has never run on the GPU.** It compiles, it passes naga, the CPU replica
   reproduces it, but nobody has looked at it. The binding defect of the first run is
   fixed and unit-tested, but the fix has not run on the GPU either. The next
   controlled run has to check three things: that the sky is not white, that the
   ground is not black, and that the metal of the pond is not a mirror of a black cube.
2. **The editor crash (`0xc0000409`) is not fixed.** It is still open and it has to be
   fixed before the editor may touch the display again.
3. **The ray tracing is reachable but not started.** The device advertises the three
   extensions that decide it, but there is no BLAS, no TLAS, no ray query and no
   acceleration structure in the engine. The engine keeps
   `ExperimentalFeatures::disabled()` and the ray tracing stays off.
4. The editor still re-evaluates every cull candidate every frame, with a recursive
   `world_transform` and a full material clone per candidate.
5. The instance data is uploaded again every frame, for the scene pass and for the
   shadow pass.
6. The shadow pass draws the whole visible set again every frame, with no frustum of
   the light and no alpha cutout, so a foliage card writes a solid depth.
7. The undo history clones the whole scene per step, 64 steps deep.

## The last commit

The commit that carries this handoff, the one after `ea171c2`, with the message
"engine: sandbox the scripting runtime and stop walking the scene every frame".
It carries every file of the list below:

```
crates/vela-scripting/src/lib.rs                   (the sandbox, the API, the budgets)
crates/vela-scripting/src/scene_bridge.rs          (new: the bridge to the scene)
crates/vela-scripting/Cargo.toml
Cargo.toml                                           (the serde feature of mlua)
crates/vela-scene/src/scene.rs                      (the revision and the identity)
apps/vela-runtime/src/main.rs                       (the dispatch, the hidden window)
apps/vela-editor/src/hierarchy.rs                   (new: the index of the tree)
apps/vela-editor/src/ui.rs                          (the index)
apps/vela-editor/src/state.rs                       (the cache, the script panel)
apps/vela-editor/src/main.rs                        (the module)
crates/vela-renderer/src/ibl.rs                     (the dynamic offset fix)
docs/GPU_SAFETY_REPORT.md                           (the corrected Vulkan finding)
docs/RENDERING_STATUS.md                            (the corrected Vulkan finding)
docs/ENGINE_ROADMAP.md                              (new)
docs/ENGINE_STATUS.md                               (new)
docs/AGENT_HANDOFF.md
```

## Next steps

1. **Ask the user for the authorisation of the next controlled GPU run.** The proposed
   run is short and fixed:
   `target\release\vela-runtime.exe "<project>" --benchmark --benchmark-frames 30
   --animation-time 2.0 --screenshot <path>`, with a read-only `nvidia-smi` before and
   after and no capture from outside the process. It has to show that the IBL encoder
   is valid now and that the scene uses the environment light instead of the flat
   ambient.
2. **Fix the editor crash** (`0xc0000409`) before the editor is allowed to touch the
   display again. The crash dumps are in `C:\Users\damie\AppData\Local\CrashDumps`.
3. Phase 4 of the rendering roadmap: cascaded shadow maps, GTAO, SSR, probe-based GI,
   leaf translucency, TAA. Every one of them needs its own authorised GPU run.
4. Phase 6 of the rendering roadmap: the ray-tracing path behind an explicit opt-in,
   with acceleration structures and a raster fallback. The path stays off on this
   device.
5. The engine: the cull cache of the editor, the dirty tracking of the instance buffer,
   the undo history, then the resource system and the scene architecture.
6. The editor: a 2D/3D/Script workspace switch, an asset browser with thumbnails, a
   timeline with real lanes, and breakpoints in the script debugger. See
   `docs/EDITOR_STATUS.md`.
