# Agent handoff

Current state of CUBES at the commit that follows `c11bf21`, with the message
"render: add image based lighting and harden the editor against a lost device".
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
| `tools/forest` | the Unity importer, the heightmap tools and the pond carver |
| `tools/sky_probe.py` | the CPU replica of the sky and of the environment maps |
| `docs/GPU_SAFETY.md` | binding rules for anything that touches the GPU |
| `docs/GPU_SAFETY_REPORT.md` | the read-only investigation of the 2026-12-02 incident |

## Hard rules

1. Never modify GPU settings, drivers, firmware, VBIOS, clocks, power limits or the
   registry. Never send `Win+Ctrl+Shift+B`. Never capture the screen from outside a
   process that owns a swapchain. See `docs/GPU_SAFETY.md`.
2. Never run a build older than `3c275a5`. That commit contains the asset-import fix and
   the renderer resource limits; the older path caused the first GPU reset.
3. **Do not launch the engine, the editor or a benchmark until the user authorises the
   first controlled GPU validation run.** The investigation and the report are done;
   the authorisation is not.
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

## The GPU is blocked until the user says otherwise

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
- **The NVIDIA Vulkan ICD is no longer installed.** The loader is there, the manifest and
  the library are in the driver store, but nothing is registered and `nvoglv64.dll` is
  not in `System32`. The Vulkan backend of wgpu therefore cannot open a device, and the
  experimental ray tracing of wgpu is Vulkan-only. The user has to choose between
  restoring the Vulkan component of the driver (a driver change), writing a native DXR
  path, or shipping the raster pipeline and documenting the ray tracing as blocked.
- The kernel live dumps are root-owned and were not read. The report says so instead of
  claiming a cause.

## What was implemented in this cycle

### Phase 1 — the safety investigation

- `docs/GPU_SAFETY_REPORT.md`: the evidence, the timeline of 2026-12-02, what is
  established and what is not, and the Vulkan finding.
- `docs/reports/gpu-incident-evidence-2026-12-02.txt`: the raw output of the
  read-only commands.
- `docs/RENDERING_ROADMAP.md`: the seven phases, each item marked implemented, tested,
  verified or not implemented.

### Phase 2 — the image based lighting (implemented, numeric-verified, not yet seen)

- `shaders/globals.wgsl` is now the single uniform block of the renderer. The four
  copies of the `Globals` struct are gone, and a test compares the fields of the
  shader with the Rust struct so that the two cannot drift.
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

### The three findings of the editor audit

- **No device-lost handler.** The editor kept submitting to a dead device after a
  timeout, which is what turns one timeout into a cascade. `GpuContext` now registers
  the device-lost callback and the uncaptured-error handler; the editor and the runtime
  stop drawing, the editor shows it in the status bar, and the runtime exits with the
  reason.
- **The cone of the culling was tested against an unnormalised direction.** The orbit
  camera sits at a distance from its target, so the raw difference was up to a hundred
  times too long and the cone kept almost everything behind the camera. The rule now
  lives in one tested place, `crates/vela-renderer/src/culling.rs`, and takes a unit
  vector.
- **The editor drew as fast as it could.** The event loop polled and requested a
  redraw in every iteration, so the graphics card was busy all the time. The editor now
  draws at the frame rate of the project and the event loop waits for the next frame.

## Measured result (before this cycle, on the Vulkan backend)

Nature Forest, first person, `high` preset, 1280×720, 180 FPS target, vsync off:
180.0 FPS average, 167.2 FPS 1% low, 6.73 ms worst frame, 5.57 ms CPU frame time,
0.74 ms GPU scene pass, 8 draw calls, 4 shadow draw calls, 631,880 triangles,
787 instances, 13 unique meshes, 8 unique textures, 25.7 MiB texture VRAM. The raw
reports are in `docs/reports/`. Details in `docs/PERFORMANCE_BENCHMARKS.md`.

**This number was measured on Vulkan. The Vulkan ICD is no longer installed, so the
engine now runs on Direct3D 12 and the number is not directly comparable. Both
backends have to be benchmarked separately and labelled.**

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
| `cargo test --workspace` | all pass: 51 in `vela-renderer`, 88 in `vela-editor`, 48 in `vela-scene`, 19 in `vela-core`, 12 in `vela-runtime`, and the rest |
| naga validation of every shader | passes, including the three new passes of the environment maps |
| `python tools/sky_probe.py --scene` | the numbers in `docs/reports/ibl-numeric-verification-2026-12-02.txt` |

## Known problems

1. **The IBL has never run on the GPU.** It compiles, it passes naga, the CPU replica
   reproduces it, but nobody has looked at it. The first controlled run has to check
   three things: that the sky is not white, that the ground is not black, and that the
   metal of the pond is not a mirror of a black cube.
2. **The editor crash (`0xc0000409`) is not fixed.** It is still open and it has to be
   fixed before the editor may touch the display again.
3. **The ray tracing is blocked** by the missing Vulkan ICD, see the report.
4. The editor walks all 113,703 entities twice per frame on the CPU (the cull cache and
   the hierarchy). It does not submit GPU work, but it costs frame time.
5. The instance data is uploaded again every frame, for the scene pass and for the
   shadow pass.
6. The shadow pass draws the whole visible set again every frame, with no frustum of
   the light and no alpha cutout, so a foliage card writes a solid depth.

## The last commit

The commit that carries this handoff, the one after `c11bf21`, with the message
"render: add image based lighting and harden the editor against a lost device".
It carries every file of the list below:

```
crates/vela-renderer/src/ibl.rs                  (new)
crates/vela-renderer/src/culling.rs              (new)
crates/vela-renderer/src/shaders/globals.wgsl    (new)
crates/vela-renderer/src/shaders/cube.wgsl       (new)
crates/vela-renderer/src/shaders/ibl_sky.wgsl    (new)
crates/vela-renderer/src/shaders/ibl_convolve.wgsl (new)
crates/vela-renderer/src/shaders/ibl_brdf.wgsl   (new)
crates/vela-renderer/src/shaders/scene.wgsl      (the environment light)
crates/vela-renderer/src/shaders/environment.wgsl (the shared globals)
crates/vela-renderer/src/shaders/shadow.wgsl     (the shared globals)
crates/vela-renderer/src/shaders/overlay.wgsl    (the shared globals)
crates/vela-renderer/src/shaders/sky.wgsl        (the two atmosphere fixes)
crates/vela-renderer/src/renderer.rs             (the maps, the bind group, the drift guard)
crates/vela-renderer/src/backend.rs              (the device-lost callback)
crates/vela-renderer/src/shader_validation.rs    (the new shaders and the new guards)
crates/vela-renderer/src/lib.rs
crates/vela-scene/src/environment.rs             (ibl_intensity)
apps/vela-editor/src/app.rs                      (the device loss, the frame limiter, the culling)
apps/vela-editor/src/state.rs
apps/vela-editor/src/ui.rs                       (the field, the banner)
apps/vela-runtime/src/main.rs                    (the device loss, the culling)
tools/sky_probe.py                               (new)
docs/GPU_SAFETY_REPORT.md                        (new)
docs/RENDERING_ROADMAP.md                        (new)
docs/RENDERING_STATUS.md
docs/AGENT_HANDOFF.md
```

## Next steps

1. **Ask the user for the authorisation of the first controlled GPU run** and for the
   decision about the Vulkan component of the driver (option A, B or C of the report).
   The proposed first run is short and fixed:
   `target\release\vela-runtime.exe "<project>" --benchmark --benchmark-frames 30
   --animation-time 2.0 --screenshot <path>`, with a read-only `nvidia-smi` before and
   after and no capture from outside the process.
2. **Fix the editor crash** (`0xc0000409`) before the editor is allowed to touch the
   display again. The crash dumps are in `C:\Users\damie\AppData\Local\CrashDumps`.
3. Phase 3: cascaded shadow maps, GTAO, SSR, probe-based GI, leaf translucency, TAA.
4. Phase 4: the ray tracing path behind an explicit opt-in, with acceleration
   structures and a raster fallback. The path stays off on this device.
5. Phase 5: the performance work of the known problems above.
6. The editor: a 2D/3D/Script workspace switch, an asset browser with thumbnails, a
   timeline with real lanes, and breakpoints in the script debugger. See
   `docs/EDITOR_STATUS.md`.
