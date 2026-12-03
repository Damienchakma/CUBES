# Agent handoff

Current state of CUBES at the commit that follows `6f1c7a2`, with the message
"render: verify the image based lighting on the GPU and share the records of the scene".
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
| `tools/compare_ibl.py` | the GPU maps against the replica |
| `tools/sample_png.py`, `tools/compare_png.py` | the pixels of a capture, read as numbers |
| `tools/make_ibl_test_project.py` | the small project that proves the environment maps |
| `projects/IBL Test` | six entities, no clouds: the test bed of the environment maps |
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

## The controlled GPU runs of 2026-12-03

The user granted a standing authorisation on 2026-12-03 ("you can use it but dont mess
it up alr"). Every run is still announced with what it does, how long it lasts, what it
loads the GPU with, and that no setting is changed. Eight runs were made; every one of
them was short, used the runtime only, and was surrounded by a read-only `nvidia-smi`.

| Run | What it did | Result |
|---|---|---|
| 1 | the forest, 30 frames, benchmark | clean; the image showed the flat-ambient fallback |
| 2 | the forest, 30 frames | **the IBL encoder was invalid**: `Copy at offset 0 for 384 bytes would end up overrunning the bounds of the Destination buffer of size 352` |
| 3 | the forest, 30 frames, after the buffer-size fix | clean; the surfaces and the shadows brightened by 10 to 61 units — the signature of the environment light filling the shadows |
| 4 | the forest, 30 frames, with the readback | the sky cube was 6 to 42 % away from the replica; the worst face was 507 % |
| 5 | the forest, 30 frames, after the normalisation fix | clean; the sky cube came down to 0.04 to 4.0 % mean and 132 % worst |
| 6, 7 | the small `projects/IBL Test` project | clean; the maps of the six faces matched the replica to 0.11 % with the clouds off |
| 8 | the small project, with the readback of the BRDF table | **all four maps match**: sky 0.10 to 0.11 %, irradiance 0.29 %, prefiltered 0.61 %, BRDF 0.84 % |

The heat and the power stayed where they should: 42.69 °C and 51.49 W before the last
run, 44.12 °C and 58.12 W after it, no driver event, no timeout, no throttling. The
reports are in `docs/reports/`.

## What was implemented in this cycle

### Phase 2 — the image based lighting (implemented and verified on the GPU)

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
  surfaces.

### The four defects that the GPU runs found

1. **A dynamic offset cannot share the `as_entire_binding()` binding.** The rule is
   `offset + binding_size <= buffer_size`, and `as_entire_binding()` makes the binding
   size the whole buffer. Every dynamic group now has an explicit size, each pass has
   its own stride, and the buffers are sized to their last slot. Two regression tests
   hold the last slot of every uniform buffer inside it and keep `as_entire_binding`
   out of the module.
2. **The buffers were too small.** They were sized `(slots - 1) * stride + structure_size`
   while `slots * stride` bytes were written. The driver said so exactly:
   `Copy at offset 0 for 384 bytes would end up overrunning the bounds of the
   Destination buffer of size 352`. `uniform_buffer_size` now returns `slots * stride`,
   with two more regression tests.
3. **`cube_direction` did not return a unit vector.** The direction was only a unit
   vector in the middle of a face and sqrt(3) times too long at the corners, so the
   three lighting passes sampled the sky in the wrong directions. The function now
   normalises, `tools/sky_probe.py` mirrors it, and two regression tests hold the
   length of the six faces. The image changed: the sky is the same, and the lit ground
   lost 5 to 13 units of light that it was never supposed to have
   (`docs/reports/ibl-pixel-sampling-2026-12-03.txt`).
4. **The read-back of the half-float textures was wrong for the subnormal values.**
   The exponent of a subnormal half starts at -14 and not at -1, so the values came
   back 8192 times too large. The map on the GPU was never wrong; the measurement was.
   `half_to_f32_bits` is fixed and a test reads nine half-floats back.

The third one is the only defect that changed what the player sees. The second one
stopped the passes from running at all, and the fourth one made the measurement of the
third one impossible.

### The measurement path

- `IblMaps::read_cube_face` reads a face of a cube map back from the GPU, and
  `IblMaps::read_brdf_lut` reads the lookup table. The cube textures and the table
  carry the `COPY_SRC` usage.
- `SceneRenderer::read_environment_map` and `SceneRenderer::read_environment_brdf`
  are the doors into them.
- The runtime writes them with `--dump-ibl <path>` in a documented binary format: the
  magic `VELAIBL1`, the number of entries, and then per entry the map, the face, the
  mip level, the size and the four floats of every texel.
- `tools/compare_ibl.py` compares the dump against `tools/sky_probe.py` face by face
  and mip by mip. `tools/diagnose_ibl.py` finds which face of the CPU matches which
  face of the GPU, which is how the face order was settled.
- `tools/sample_png.py` and `tools/compare_png.py` read the pixels of a capture as
  numbers. **No image enters the conversation.**
- `tools/make_ibl_test_project.py` writes `projects/IBL Test`: the environment of the
  forest with the clouds turned off, six entities and nothing else. The clouds cannot
  be compared texel by texel because the noise is f32 on the GPU and f64 in the
  replica.

### The result

All four environment maps of the GPU match the CPU replica:

| Map | Worst | Mean |
|---|---|---|
| the sky cube, six faces | 0.10 to 0.11 % | 0.03 to 0.04 % |
| the irradiance | 0.29 % | — |
| the prefiltered specular, five mips | 0.61 % | — |
| the BRDF lookup table | 0.84 % | 0.03 % |

The report is `docs/reports/ibl-gpu-verification-2026-12-03.txt`, and the pixels of the
capture of the small project are in `docs/reports/ibl-pixel-sampling-2026-12-03.txt`:
no pure black, no pure white, no clipped patch, the ground below the horizon is a
colour and not a hole.

**The image based lighting is verified.** It is not finished: there is no roughness
split of the ambient, no horizon occlusion, no specular occlusion and no importance
sampling of the sky by the camera.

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

### Phase 3 — the engine: a copy of the scene does not copy the records

The forest scene is 113,703 entity records. The editor keeps 64 copies of it for the
undo, and every copy was a deep copy of every record.

- `Scene::entities` is now a `BTreeMap<EntityId, Arc<EntityRecord>>`. A copy of the
  scene copies the table and not the records; a record is copied only when it is
  written to, with `Arc::make_mut`. The `.velascene` format is unchanged: `serde`'s
  `rc` feature writes an `Arc` as the record itself, and a test reads the JSON and
  fails when the word `Arc` appears in it.
- Measured on the forest: a copy went from **193 ms to 15.6 ms** (12×), a history of
  64 copies from **988 ms and 4218 MiB to 624 MiB** (6.75× less memory), and a write
  after 64 copies from a full copy to **25.2 µs**.

### Phase 3 — the engine: the scene says what changed

A number that changes on every write is not enough: the tools that keep a cache need
to know *which* entities changed, or they rebuild everything.

- `Scene::changed_entities` holds the entities that were written to, and
  `Scene::take_changed_entities` hands them out and empties the set. The list never
  grows past 8192 entries: when it is full the tools are told to look at every entity
  instead, so a long run cannot make the scene grow without end.
- `Scene::content_revision` is the coarse number, for a tool that only wants to know
  that something changed. Neither number is written to the scene file.
- The editor's cull cache holds the world-space bounds of the meshes in a list with a
  table that says where the bounds of an entity are, so one changed entity costs one
  lookup instead of a walk of 113,700. A child moves with its parent, so the index of
  the hierarchy gives everything below a changed entity.
- The camera and the light of the scene are resolved once. The walk of 113,703
  entities took 923 µs; it only happens again when an entity that has a camera or a
  light was written to.
- The renderer writes the instance buffer only when its bytes change. The buffer was
  written twice per frame, once for the scene pass and once for the shadow pass.

### The documents

`docs/ENGINE_ROADMAP.md` and `docs/ENGINE_STATUS.md` are new. The status document holds
the audit with file and line evidence, and it separates what is implemented from what
is compiled, unit-tested, integration-tested, runtime-tested and visually verified.

## Measured result (the IBL cycle, on the Vulkan backend)

Nature Forest, first person, `custom` preset, 1280×720, vsync off, 120 warm-up and 30
measured frames:

- average 5.55 ms (180.0 FPS), 1% low 5.64 ms (177.4 FPS), worst 5.65 ms (176.9 FPS)
- CPU 5.54 ms (cull 0.26 ms, submit 0.56 ms, post 0.01 ms)
- GPU scene pass 0.99 ms over 75 samples, GPU shadow pass 0.02 ms
- 8 draw calls, 4 shadow draw calls, 631,880 triangles, 787 instances,
  13 unique meshes, 8 unique textures, 25.7 MiB texture VRAM
- the temperature went from 44.28 °C and 52.17 W to 45.25 °C and 69.26 W; no driver
  event, no timeout, no throttling

The earlier `high`-preset reference was 180.0 FPS average, 167.4 FPS 1% low, 6.73 ms
worst, 5.57 ms CPU and 0.74 ms GPU scene pass. **The two are not comparable:** the
preset and the frame count are different. The raw reports are in `docs/reports/`, and
the details are in `docs/PERFORMANCE_BENCHMARKS.md`.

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
| `cargo check --workspace --all-targets` | clean, no warnings |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo fmt --all -- --check` | clean |
| `cargo test --workspace` | all pass: 60 in `vela-renderer`, 100 in `vela-editor`, 56 in `vela-scene`, 36 in `vela-scripting`, 19 in `vela-core`, 13 in `vela-runtime`, and the rest |
| naga validation of every shader | passes, including the three new passes of the environment maps |
| `python tools/sky_probe.py --scene` | the numbers in `docs/reports/ibl-numeric-verification-2026-12-02.txt` |
| `python tools/compare_ibl.py … --maps sky,irradiance,prefiltered,brdf` | the numbers in `docs/reports/ibl-gpu-verification-2026-12-03.txt` |

## Known problems

1. **The editor crash (`0xc0000409`) is not fixed.** It is still open and it has to be
   fixed before the editor may touch the display again.
2. **The ray tracing is reachable but not started.** The device advertises the three
   extensions that decide it, but there is no BLAS, no TLAS, no ray query and no
   acceleration structure in the engine. The engine keeps
   `ExperimentalFeatures::disabled()` and the ray tracing stays off.
3. **The image based lighting is verified but thin.** There is no roughness split of
   the ambient, no horizon occlusion, no specular occlusion and no importance sampling
   of the sky by the camera. The irradiance is 32² and the sky cube is 64², which is
   enough to see that it works and not enough for a close-up of a shiny surface.
4. The editor still tests every cull candidate against the camera on every frame. The
   frustum test itself is 225 µs for 113,700 candidates; the way around it is a
   spatial index, which the runtime has and the editor does not.
5. The shadow pass draws the whole visible set again every frame, with no frustum of
   the light and no alpha cutout, so a foliage card writes a solid depth.
6. The scene is still a 128 MB JSON document. The copy-on-write of the records made the
   undo cheap, but the parse, the load and the file size are unchanged.
7. `PhysicsComponent` still describes a world that does not exist, and there is still
   no audio subsystem at all.

## The last commit

The commit that carries this handoff, the one after `6f1c7a2`, with the message
"render: verify the image based lighting on the GPU and share the records of the scene".
It carries every file of the list below:

```
crates/vela-renderer/src/ibl.rs                     (the buffer-size fix, the read-back, the half-float fix)
crates/vela-renderer/src/renderer.rs                 (the read-back doors, the dirty instance upload)
crates/vela-renderer/src/shaders/cube.wgsl           (the unit direction)
crates/vela-renderer/src/lib.rs
apps/vela-runtime/src/main.rs                        (the --dump-ibl flag)
crates/vela-scene/src/scene.rs                       (the shared records, the changed entities)
crates/vela-scene/src/lib.rs
crates/vela-scene/Cargo.toml                         (the rc feature of serde)
apps/vela-editor/src/app.rs                          (the cull cache, the lookups)
apps/vela-editor/src/state.rs                        (the epoch of the scene)
apps/vela-editor/src/hierarchy.rs                    (the descendants of a node)
tools/sky_probe.py                                   (the unit direction)
tools/compare_ibl.py, tools/compare_png.py           (new)
tools/diagnose_ibl.py, tools/sample_png.py           (new)
tools/make_ibl_test_project.py                       (new)
projects/IBL Test/                                   (new)
docs/RENDERING_STATUS.md                             (the verified image based lighting)
docs/ENGINE_STATUS.md, docs/ENGINE_ROADMAP.md        (the cost of a frame)
docs/AGENT_HANDOFF.md
```

## Next steps

1. **Ask the user for the authorisation of the next controlled GPU run.** The proposed
   run is short and fixed: the small `projects/IBL Test` project with the forest
   environment, `--benchmark --benchmark-frames 30 --animation-time 2.0 --screenshot
   <path> --dump-ibl <path>`, with a read-only `nvidia-smi` before and after and no
   capture from outside the process. It has to show that the new copy-on-write scene
   and the dirty instance upload did not change the image.
2. **Fix the editor crash** (`0xc0000409`) before the editor is allowed to touch the
   display again. The crash dumps are in `C:\Users\damie\AppData\Local\CrashDumps`.
3. Phase 4 of the rendering roadmap: cascaded shadow maps, GTAO, SSR, probe-based GI,
   leaf translucency, TAA. Every one of them needs its own authorised GPU run.
4. Phase 6 of the rendering roadmap: the ray-tracing path behind an explicit opt-in,
   with acceleration structures and a raster fallback. The path stays off on this
   device.
5. The engine: the spatial index for the editor's cull test (E10), then the resource
   system (E3), the scene architecture (E2) and the physics solver (E4).
6. The editor: a 2D/3D/Script workspace switch, an asset browser with thumbnails, a
   timeline with real lanes, and breakpoints in the script debugger. See
   `docs/EDITOR_STATUS.md`.
