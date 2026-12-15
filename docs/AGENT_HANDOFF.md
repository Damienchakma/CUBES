# Agent handoff

Current state of CUBES at the commit that follows `4dcb5eb`, which carries the
cascaded shadow map and the physics solver.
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
| `projects/Emerald Horizons` | the original CUBES-generated showcase (100 entities) |
| `apps/vela-runtime` | the standalone first-person player |
| `apps/vela-editor` | the editor |
| `crates/vela-scene` | the scene graph, the components and the shared character controller |
| `crates/vela-renderer` | the wgpu renderer, the shaders and the post processor |
| `crates/vela-scripting` | the Lua runtime, the sandbox and the bridge to the scene |
| `crates/vela-physics` | the rigid body solver: the narrow phase, the broad phase and the impulses |
| `tools/forest` | the Unity importer, the heightmap tools and the pond carver |
| `tools/sky_probe.py` | the CPU replica of the sky and of the environment maps |
| `tools/compare_ibl.py` | the GPU maps against the replica |
| `tools/sample_png.py`, `tools/compare_png.py` | the pixels of a capture, read as numbers |
| `tools/shadow_check.py` | the faults of a shadow map: acne, peter-panning and seams |
| `tools/cascade_report.py` | the arithmetic of the cascades, repeated on the scene file |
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

## The controlled GPU runs of 2026-12-04

The standing authorisation of 2026-12-03 covers the runs; each one is still announced
with what it does, how long it lasts, what it loads the GPU with, and that no setting
is changed.

| Run | What it did | Result |
|---|---|---|
| 9 | the forest and the small project, after the copy-on-write scene and the dirty instance upload | the image was **identical** to the run before, to the last unit of every cell of a 4×4 grid; the four environment maps kept their numbers |
| 10, first attempt | the forest, with the new shadow map | **a validation error**: the middle cascade of the shadow pass carried a timestamp write with neither a beginning nor an end, which wgpu rejects |
| 10 | the forest and the small project, after the fix | clean; the shadow draw calls went from 4 to 12 (three cascades); the near texel was still 0.342 m, because the split was mixed in plain metres |
| 11 | the forest and the small project, with the split mixed in the logarithm | clean; no acne, no detached shadow and no seam; the frame time did not move |

The heat and the power stayed where they should: 42.00 °C and 48.60 W before run 11,
44.03 °C and 54.98 W after it, no driver event, no timeout, no throttling. The reports
are in `docs/reports/`.

## What was implemented in this cycle

### Phase 4 — the rendering: cascaded shadow maps

One shadow map over a forest of a kilometre has one texel for a metre, so the shadow
of a tree is a blob. The view is now split into slices and every slice has its own map.

- **Three cascades**, one `Depth32Float` texture with three array layers. The forest
  draws 12 shadow draw calls instead of 4 and the shadow pass went from 0.02 ms to
  0.09 ms of GPU time.
- **The split is mixed in the logarithm** (`cascade_splits`). Mixing the plain metres
  pulled the first cascade out to 150.7 m, which left the near ground with a texel of
  0.342 m. The logarithm puts the first cascade at 19.8 m and the texel at **0.045 m**,
  which is twenty times finer than the old map.
- **The projection is snapped to the texel grid**, so a shadow does not crawl when the
  camera moves.
- **The depth of every cascade reaches the whole scene**, so a tree outside the slice
  still casts its shadow into it.
- **Every cascade has its own list of casters**, culled with `cascade_reaches`.
- **The fragment picks its cascade by the depth in the view**, not by the distance to
  the camera, and the two cascades are mixed over a band around their border.
- **The shadow fades out with the distance** and the margin grows with the slope of the
  surface.

The measurement is numerical: `tools/shadow_check.py` looks for acne (the energy
between neighbouring rows), for peter-panning (how far a shadow reaches past a bright
edge) and for seams (the change per band of rows). The report is
`docs/reports/csm-validation-2026-12-04.txt`.

| | before | after |
|---|---|---|
| the energy between neighbouring rows of the forest | 7.519 | 7.393 |
| the reach of a shadow past a bright edge | 14 rows | 13 rows |
| the mean change over the picture | — | 2.03 |
| the picture of the small project | — | 0.00, the same to the last unit |

### Phase 3 — the engine: a real physics solver

The audit found that the physics was gravity and a floor that was always at the same
height, that `PhysicsComponent` was inert, and that the shapes, the layers, the masks
and the triggers were declared and never used. All of that is fixed:

- **A new crate `crates/vela-physics`.** The shapes of the scene are reused, so a body
  and a `PhysicsComponent` always mean the same thing.
- **A fixed timestep with an accumulator.** The world runs on a sixtieth of a second;
  the number of steps depends on the length of the frame and not on the frame rate.
- **The narrow phase** is exact: point against point for two spheres, point against box
  for a sphere and an oriented box, and the separating axis test for two oriented
  boxes. A capsule is a chain of points.
- **The contact point matters.** It is the middle of the two places where the shapes
  come closest, never the far corner of a large floor. The first version took the
  corner of the ground box, which gave the solver a lever of many metres and let a
  body sink through the floor; the test `the_contact_of_a_box_on_a_large_floor_is_under_the_box`
  holds it down.
- **The broad phase** is a uniform grid of eight-metre cells, so the forest with a
  hundred thousand meshes does not cost a hundred thousand tests.
- **The solver** uses impulses with friction and restitution, a threshold under which a
  landing does not bounce, and a positional correction for the overlap that is left.
- **Bodies that stand still fall asleep**, and a body that is hit hard enough wakes
  them up.
- **Layers and masks, triggers and events, raycasts and overlaps** are all there.
- **The runtime builds the world from the scene** and writes the bodies back into it
  after every step. A scene that declares no body that stands still gets a floor at
  the old height, so the old behaviour keeps working.

Eighteen tests in the crate and two in the runtime. The old floor is gone from the
runtime: `apps/vela-runtime/src/main.rs` has `build_physics_world` and
`update_physics` instead.

### Phase 3 — the engine: the spatial index of the editor

The audit found that the editor tested every one of the 113,700 bounds of the forest
against the camera on every frame. The runtime already keeps a grid of the meshes; the
editor did not. It does now:

- **A new module `apps/vela-editor/src/cull.rs`.** A grid of 32 m cells over the
  bounds of the meshes — the same cell size as the grid of the runtime, so the two
  agree about what "near" means.
- **Every mesh is in one cell, the one that holds its middle.** A mesh that lies over
  the edge of a cell is therefore in one cell and not in two, and the search does not
  have to tell the copies apart.
- **The cells are visited from the middle outwards**, so the meshes that are closest
  to the camera come first. That matters for the grass: the first 96 cards are drawn
  and the rest are dropped.
- **The reach follows the zoom.** At the default zoom of the editor the reach is
  160 m, which is what the runtime actually reaches; it grows to 420 m at the
  largest zoom, so a wide view shows the whole scene.
- **The selected entities are always drawn**, even when they are outside the reach,
  because the user has to be able to see what they picked. The mark belongs to the
  search that asked for it and is cleared by the next one.
- **The wide meshes — the ground of the forest — are drawn from everywhere.** They
  are one draw call and they hold the whole world, so putting them into a thousand
  cells would cost more than testing them every frame.
- **The bounds of one entity are replaced without a walk.** The table that says where
  the bounds of an entity are holds the place, and the place is emptied when the
  entity is taken out, so the table and the list never disagree.

Measured on the forest, release build, 500 ms of work per case:

| | whole list | grid at the default zoom | grid at the largest zoom |
|---|---|---|---|
| time per search | 0.930 ms | **0.146 ms** | 0.272 ms |
| bounds examined | 113,700 | **39,073** | 65,557 |
| meshes drawn | 16,297 | 11,322 | 16,289 |

The index is built in 47.6 ms for the 113,700 meshes of the forest, and the forest
scene itself loads in 334 ms.

The numbers were taken with a temporary probe (`apps/vela-editor/src/cull_probe.rs`)
that was deleted afterwards. The probe's walk was slightly pessimistic, because it
looked the selection up in a hash set while the editor looks it up in a list of a few
entries; the saving is therefore at least the 6.4× that was measured.

Ten tests in `cull.rs`, of which one holds the rule that a mesh whose bounds overlap
the far edge of the reach is never lost.

### Phase 4 - the rendering: screen-space ambient occlusion

New `crates/vela-renderer/src/ao.rs` and four shaders: `octahedral.wgsl` (the
normals of the prepass, with a drift test against the Rust replicas),
`ao_common.wgsl` (the full-screen triangle and the unprojection),
`ao.wgsl` (the search) and `ao_blur.wgsl` (the smoothing). A depth prepass
draws the scene into its own `Depth32Float` texture and writes the world
normal, octahedral-packed, into an `Rgba8Unorm` buffer; the search takes 16
points in the cosine-weighted hemisphere above every pixel, spread on a
golden spiral and turned by a per-pixel number; a point is hidden when the
depth at the pixel it projects to is nearer to the camera than the point and
within the reach of the search. The smoothing averages the nine neighbours
that lie on the same surface. The result darkens the ambient and the
specular environment light in `shaders/scene.wgsl`, never the sun. The sky
is exactly unoccluded.

`SceneRenderer` was split into `prepare` / `render_ambient_occlusion` /
`draw_scene`; the AO textures are always the size of the render target and
the prepass uses the same viewport as the scene pass. The prepass pipelines
got their own pipeline layout — reusing the scene layout made wgpu reject
the draw with "expects a BindGroup to be set at index 2".

Two defects the verification found and fixed:

1. The search read the depth of a pixel with the place of another: it
   reconstructed the sampled surface from the continuous sample position
   instead of from the middle of the sampled pixel. At a grazing angle the
   half pixel is worth metres, the floor hid itself, and the open ground
   read 221 of 255. The search now reconstructs from `(pixel + 0.5) / size`
   and compares with a 1 cm margin (`AO_DEPTH_MARGIN`).
2. The generated test scenes carried `"emissiveFactor": [1,1,1]` with no
   emissive map, and the engine's default emissive mask is white: every
   surface gave off constant white light that swamped the picture and hid
   the occlusion. The generators now write `[0,0,0]` and the scenes were
   regenerated. The engine's emissive picker defect was fixed too — see the
   engine part of this cycle.

The verification path: `--dump-ao` writes the blurred map
(`VELAAO01`, 16-byte header, one byte per pixel); `tools/check_ao.py` checks
the map against the places of the scene (the sky exactly 255, the contact
band 76.9 units darker than the open floor); `tools/ao_replica.py` walks the
exact geometry of the scene — the floor plane and the two boxes — performs
the same search and the same smoothing and compares over a grid of 3600
places: **mean difference -0.08 of 255, worst 12.7, 95.6 % of the places
within four units**. Before the fixes the worst was 71.4. One bug in the
replica itself was found on the way: a loop variable shadowed the picture
height, so every sample after the first read the sky row.

### Phase 3 - the engine: the emissive colour is not only red

`RenderInstance.emissive: f32` carried `material.emissive[0]` — the red
channel — so the editor's emissive picker was wrong for green and blue. It
is now `emissive_color: [f32; 3]`, a fourth instance attribute (location 14)
carries the colour to the shader, and the self-illumination term of
`shaders/scene.wgsl` is `base_color * emissive_color.rgb`. The glTF-style
map term (`emissive_factor.rgb * emissive_map.rgb`) is unchanged. The stride
of the instance buffer is derived from `size_of::<InstanceVertex>()` and
grew with the field; the packing, the runtime's `CachedInstance`, the
editor's selection glow and the bench were updated.

The temporary probes `crates/vela-renderer/examples/projection_probe.rs` and
`scene_camera_probe.rs` were deleted; `examples/probe_rt.rs` stays, it is the
read-only capability probe of the ray tracing.

### Phase 4 - the rendering: the sun through a leaf

The foliage of the engine is cards, and a card is one surface: the direct term
is scaled by `normal_dot_light`, which is zero on the back of the card, so a
tree against the sun was black. `shaders/scene.wgsl` now adds a transmitted
term for the swaying (vegetation) surfaces — the colour of the leaf tinted by
the sun, strongest when the camera looks into the sun through the card, cut
off by the shadow visibility so a leaf in the shadow of another passes
nothing. The constants are `LEAF_TRANSLUCENCY = 0.35` and
`LEAF_TRANSLUCENCY_SHARPNESS = 4.0`. The sway attribute doubles as the mark of
a leaf, so no instance data had to grow.

GPU run 15 verified it against the capture of the run before, with identical
arguments: only the left canopy cells changed (4 to 9 sRGB units, brighter —
the sun comes from the left and 27 degrees up), every sky cell, the right
half and the ground rows stayed 0.0, and the image of the scene without
vegetation (`AO Test`) is the same to the last unit. The image based lighting
is unchanged and the frame time did not move (5.56 ms). The details are in
`reports/leaf-translucency-physics-play-2026-12-04.txt`.

### Phase 3 - the engine: the play mode drives the same physics world

The audit said the editor's Play mode and the runtime moved bodies in two
different ways; in fact the editor's Play mode did not move physics bodies at
all. The world now lives in one place:

- `crates/vela-physics/src/scene_bridge.rs` — `ScenePhysics::bind` builds the
  world from the physics components of a scene (and invents a floor at
  `DEFAULT_FLOOR_Y` when the scene has none), `ScenePhysics::step` advances
  it and writes the moving transforms back through `Scene::component_mut`,
  which marks the moved entities as changed.
- the runtime steps the same bridge (`update_physics` now takes the list of
  moved entities from it and moves its instance cache from that list); the
  duplicated `build_physics_world` of the runtime is gone.
- the editor builds the world when Play starts (after the demo player moved
  the camera to its feet), steps it while the mode is Playing, and throws it
  away when Play ends or the scene is replaced, so a stale body can never
  move an entity of a new scene.

`vela-physics` now depends on `vela-core` for `EntityId` (no cycle: core
depends only on input). 24 tests in `vela-physics` (6 new), 17 in the
runtime, 114 in the editor (4 new): the whole workspace is green with 371
tests and `cargo clippy -D warnings` is clean.

### The documents

`docs/ENGINE_ROADMAP.md` and `docs/ENGINE_STATUS.md` are new. The status document holds
the audit with file and line evidence, and it separates what is implemented from what
is compiled, unit-tested, integration-tested, runtime-tested and visually verified.

## Measured result (the shadow map cycle, on the Vulkan backend)

Emerald Horizons class scenes were measured after the forest was removed; the
forest numbers in this section are the historical record of the shadow/AO cycles:

- average 5.55 ms (180.1 FPS), 1% low 5.67 ms (176.4 FPS), worst 5.77 ms (173.5 FPS)
- CPU 5.51 ms (cull 0.26 ms, submit 1.24 ms, post 0.01 ms)
- GPU scene pass 0.95 ms over 75 samples, GPU shadow pass 0.09 ms
- 8 draw calls, 12 shadow draw calls, 631,880 triangles, 787 instances,
  13 unique meshes, 8 unique textures, 25.7 MiB texture VRAM
- the temperature went from 42.00 °C and 48.60 W to 44.03 °C and 54.98 W; no driver
  event, no timeout, no throttling

The small project measured 0.43 ms average (2339.8 FPS), 0.55 ms 1% low, 0.59 ms
worst, 4 draw calls, 9 shadow draw calls, 1336 triangles, 12 instances.

The earlier `high`-preset reference was 180.0 FPS average, 167.4 FPS 1% low, 6.73 ms
worst, 5.57 ms CPU and 0.74 ms GPU scene pass. **The two are not comparable:** the
preset and the frame count are different. The raw reports are in `docs/reports/`, and
the details were in `docs/PERFORMANCE_BENCHMARKS.md` (removed with the project).

## Measured result (the ambient occlusion cycle, on the Vulkan backend)

Run 14 of 2026-12-04, three short visible runs of 30 measured frames, read-only
`nvidia-smi` before and after, one repeated capture (the first forest capture did not
write its screenshot):

- (historical, removed project) 5.56 ms average (179.8 FPS), worst 8.34 ms, CPU 6.20 ms
  (cull 1.49, submit 2.92), GPU scene pass 1.08 ms, shadow pass 0.10 ms —
  the frame time is unchanged from the run before the occlusion (5.55 ms)
- `AO Test`: 0.85 ms average (1172.2 FPS), worst 1.38 ms, CPU 0.78 ms
- `IBL Test`: 0.79 ms average (1273.0 FPS), worst 1.20 ms
- the temperature went from 42.88 °C and 51.29 W to 43.41 °C and 51.29 W; no driver
  event, no timeout, no throttling

The occlusion map against the exact geometry (`tools/ao_replica.py`, 3600 places):
mean -0.08 of 255, worst 12.7, 85.6 % the same, 95.6 % within four units. The sky of
the map is exactly 255; the floor at the foot of a box is 76.9 units darker than the
open floor. The image based lighting is unchanged (sky 0.11 %, irradiance 0.29 %,
prefiltered 0.61 %, BRDF 0.84 %). In the forest picture every sky cell and the
nearest ground are unchanged to the last unit; the mid-field forest cells are 4 to 11
sRGB units darker. The details are in `docs/reports/ao-validation-2026-12-04.txt`.

The player spawns on the bank of the pond at (424, 5.006, —340). The camera transform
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
| `cargo test --workspace` | all pass: 69 in `vela-renderer`, 110 in `vela-editor`, 56 in `vela-scene`, 36 in `vela-scripting`, 18 in `vela-physics`, 19 in `vela-core`, 15 in `vela-runtime`, and the rest |
| naga validation of every shader | passes, including the three new passes of the environment maps |
| `python tools/sky_probe.py --scene` | the numbers in `docs/reports/ibl-numeric-verification-2026-12-02.txt` |
| `python tools/compare_ibl.py … --maps sky,irradiance,prefiltered,brdf` | the numbers in `docs/reports/ibl-gpu-verification-2026-12-03.txt` |
| `python tools/shadow_check.py <after> --before <before>` | the numbers in `docs/reports/csm-validation-2026-12-04.txt` |
| `python tools/cascade_report.py "projects/Emerald Horizons/scenes/main.velascene"` | the split and the texels of the cascades |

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
4. The editor now looks at the cells of a grid around the camera instead of at the
   whole scene, but the grid is rebuilt from the bounds of every mesh whenever the
   bounds change in bulk. The runtime's grid reach follows the draw distance now
   (`grid_cell_radius` from `DRAW_DISTANCE = 420`), so the trees no longer pop in at
   160 m; the bulk rebuild of the editor's grid is the part that is left.
5. The shadow pass draws the whole visible set again every frame, with no frustum of
   the light and no alpha cutout, so a foliage card writes a solid depth. The shadow
   pass now draws the set **three times**, once for every cascade. The occlusion
   prepass adds a fourth draw of the set.
5. The shadow pass draws the whole visible set again every frame, with no frustum of
   the light and no alpha cutout, so a foliage card writes a solid depth. The shadow
   pass now draws the set **three times**, once for every cascade.
6. The scene is still a 128 MB JSON document. The copy-on-write of the records made the
   undo cheap, but the parse, the load and the file size are unchanged.
7. The physics solver has no joints, no shape casts, no interpolation between the two
   states of the fixed timestep and no debug drawing. The editor's Play mode does not
   drive it yet: it uses the first-person character controller, which has its own
   heightmap collision.
8. There is still no audio subsystem at all.

## The last commit

The commit that carries this handoff, the one after `faf05b4`, with the message
"render: let the sun through the leaves" — the leaf translucency and the physics
of Play mode. It carries every file of the list below:

```
crates/vela-physics/src/scene_bridge.rs                 (new: the one physics world of the scene)
crates/vela-physics/src/lib.rs                          (the module)
crates/vela-physics/Cargo.toml                          (vela-core for EntityId)
crates/vela-renderer/src/shaders/scene.wgsl             (the transmitted sun of the leaves)
apps/vela-runtime/src/main.rs                           (the bridge in, the duplicate out)
apps/vela-editor/src/state.rs                           (the world of the play mode)
apps/vela-editor/src/app.rs                             (the step of the play mode)
apps/vela-editor/Cargo.toml                             (vela-physics)
docs/reports/leaf-translucency-physics-play-2026-12-04.txt (new)
docs/reports/leaf-forest-2026-12-04.png, leaf-ao-test-2026-12-04.png
docs/reports/leaf-ibl-test-2026-12-04.png, leaf-ibl-maps-2026-12-04.bin
docs/RENDERING_STATUS.md, docs/RENDERING_ROADMAP.md
docs/ENGINE_STATUS.md, docs/ENGINE_ROADMAP.md
docs/GPU_SAFETY_REPORT.md
docs/AGENT_HANDOFF.md
```

The commit before it, `faf05b4`, carries the screen-space ambient occlusion and the
full emissive colour.

## Next steps

1. **Fix the editor crash** (`0xc0000409`) before the editor is allowed to touch the
   display again. The crash dumps are in `C:\Users\damie\AppData\Local\CrashDumps`.
   The physics of Play mode now needs the editor working to be checked on the screen.
2. Phase 4 of the rendering roadmap: SSR, probe-based GI, TAA, bark shading and the
   grass LOD, and the roughness split of the ambient that the occlusion's application
   to the environment light still lacks. Every one of them needs its own authorised
   GPU run.
3. Phase 6 of the rendering roadmap: the ray-tracing path behind an explicit opt-in,
   with acceleration structures and a raster fallback. The path stays off on this
   device.
4. The engine: the resource system (E3), the scene architecture (E2), the rest of the
   physics (the joints, the shape casts, the interpolation, the debug drawing) and
   the audio (E5).
