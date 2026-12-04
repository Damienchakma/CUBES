# GPU safety report — the 2026-12-02 display incident

Status: **investigation complete; no GPU workload has been run since the incident.**
Machine: NVIDIA GeForce RTX 3060 Ti (8 GiB), AMD Ryzen 5 5600, Windows 11, driver
621.01 (32.0.16.2101, dated 2026-10-19), AOC monitor on **DisplayPort** at
2560×1440 @ 180 Hz.

Raw evidence: [`reports/gpu-incident-evidence-2026-12-02.txt`](reports/gpu-incident-evidence-2026-12-02.txt).
Every number in this report came from read-only sources: `Get-WinEvent`, `nvidia-smi`
queries, `Get-PnpDevice`, `Get-CimInstance`, `reg query`, and file listings.

**No GPU configuration was changed.** The power limit is 200 W, which equals the
default, the maximum and the enforced limit. The driver version, the firmware, the
VBIOS, the registry, the BIOS and the power management are all untouched.

---

## 1. What the incident actually is

The symptom the user reported — *the machine stayed powered on but the monitor showed
NO SIGNAL* — corresponds to three Windows kernel live-dump events, all of which are
present on this machine:

| Event | Meaning | Count (45 days) |
|---|---|---:|
| `0x1A8 10_OSGraphicsMonitorNoModeSetTSDD` | the OS display-state checker saw that **no display mode was set** | 7 |
| `0x1A8 10_OSGraphicsMonitorNoModeSetSdcFailedApply` | **`SetDisplayConfig` failed to apply the mode** | 10 |
| `0x1B8 NV_Blackscreen_Blackbox_dxgkrnl` | the NVIDIA driver captured a **black screen** | 23 |
| `0x141 Tdr:6_IMAGE_nvlddmkm.sys_Ampere` | the **video engine timed out** inside `nvlddmkm.sys` | 5 |

The signature is therefore *not* a single failure. Two independent mechanisms are
visible:

1. **A display-configuration failure.** The mode could not be applied to the panel.
   This is the failure that produces "NO SIGNAL" while the machine keeps running.
2. **A GPU hang.** The video engine stopped making progress and the driver had to
   recover it (`0x141`), which in turn produces a black screen (`0x1B8`).

The user then hard-reset the machine. That is recorded as `Kernel-Power 41` plus
`EventLog 6008 "the previous system shutdown was unexpected"` — **12 times in 30
days**, several of them with `PowerButtonTimestamp` set and `SleepInProgress = 6`,
which is the signature of a person holding the power button after a black screen.
There is also one genuine bugcheck: `0x10E VIDEO_MEMORY_MANAGEMENT_INTERNAL`
(parameter `0x2E`) at 2026-12-01 02:14, with a 3.8 MB minidump at
`C:\Windows\Minidump\120126-6546-01.dmp`. That dump needs elevation to read and
**elevation was not attempted**; it is still available for a proper analysis.

## 2. Timeline of 2026-12-02

| Time | Event |
|---|---|
| 11:43 | CUBES benchmark recorded, **backend `vulkan`**, 180 FPS at 1280×720 |
| 12:48:54 | unexpected shutdown |
| 12:53:13 | **`vela-editor.exe` crashed** (`0xc0000409`, Rust fast-fail), dump written 12:53:19 |
| 12:53:19 | `0x141` + `0x1B8` |
| 12:53:34 | `0x141 Tdr:6_IMAGE_nvlddmkm.sys_Ampere` |
| 12:53:49 | `0x1B8 NV_Blackscreen` |
| 13:15 – 13:16 | `0x1B8`, `0x1B8`, `0x1A8 SdcFailedApply` |
| 13:38 | `0x1A8 TSDD` + `0x1B8` |
| 14:17 | the CUBES editor was launched for inspection |
| 14:19:23–49 | `0x1B8`, `0x1A8 TSDD`, `0x1B8` |
| 14:20:04 | unexpected shutdown |
| 14:41:18 → 14:41:39 | unexpected shutdown, then `0x141` and `0x1B8` |
| 14:41:20 / 14:45:59 | on the two following boots, **Microsoft Gaming Services installs a virtual display driver** (`xvdd.inf`) |

## 3. What is established, and what is not

**Established by the evidence**

- The "no signal" events are display-mode-set failures detected by the OS graphics
  monitor, several of them accompanied by a video-engine timeout in `nvlddmkm.sys`.
- CUBES editor/runtime runs are **temporally adjacent** to several clusters. The
  tightest one: the editor crashed at 12:53:13 and the `0x141` video-engine timeout
  followed **21 seconds later**. The 14:19 cluster happened while the editor was
  open.
- The machine was **not clean before CUBES existed**: `0x193` display live dumps on
  2026-10-21, an AMD host-bus `0x124` error on 2026-10-28, `0x141` TDRs on 2026-10-29,
  USB controller events on 11-26 and 11-28.
- The display is **DisplayPort at 180 Hz**. The `0x1A8 SdcFailedApply` bucket is
  literally "the mode could not be applied", and a virtual display driver is being
  installed by Microsoft Gaming Services on the boots that follow the resets.
- There is **no WHEA hardware error**, no thermal or power anomaly, and no pending
  GPU repair.

**Not established**

- **CUBES is not proven to be the root cause.** The same event classes occurred in
  October, before the project existed. CUBES is a plausible *trigger* for at least
  some clusters — most likely because it opens a full-screen Vulkan surface on a
  180 Hz DisplayPort panel and draws a large scene — but the underlying instability
  of the display path pre-dates the engine.
- Whether the 0x1A8 mode-set failures come from the CUBES surface, from the virtual
  display driver, from the DisplayPort link, or from a driver fault cannot be
  separated without the kernel live dumps, which are root-owned and were not read.

**One concrete defect in CUBES is already known and is a plausible contributor:**
`vela-editor.exe` crashed with `0xc0000409` (Rust panic / fast fail) *and* the
editor crashes are reproducible on this machine — five `CUBES Editor.exe` crashes in
13 minutes on 2026-11-30. A process that dies while it owns a Vulkan surface leaves
the display in exactly the state the `0x1A8`/`0x1B8` checker complains about. This
must be fixed before the engine is allowed near the display again.

## 4. The Vulkan ICD — CORRECTED 2026-12-03

> **This section previously claimed that the NVIDIA Vulkan ICD was no longer installed
> and that hardware ray tracing was therefore unreachable. That conclusion was wrong,
> and it is retracted here.** The method was too narrow: only the classic
> `HKLM\SOFTWARE\Khronos\Vulkan\Drivers` registry key was checked. The runtime then
> reported `backend: vulkan` on the RTX 3060 Ti, which contradicted the claim. The
> real mechanism was then found by reading the driver itself. No driver file was
> changed, and none needs to be.

### What the driver actually does

The NVIDIA display driver registers its Vulkan ICD through the **display-driver INF
mechanism**, not through the Khronos registry key. `nv_dispi.inf` contains:

```
HKR,,VulkanDriverName,%REG_SZ%,"%13%\nv-vk64.json"
HKR,,VulkanImplicitLayers,%REG_SZ%,"%13%\nv-vk64.json"
HKR,"CopyToVmWhenNewer",VulkanFiles,%REG_MULTI_SZ%,"vulkan-1-x64.dll"
HKR,"CopyToVmWhenNewer",VulkanFiles,%REG_SZ_APPEND%,"vulkan-1.dll"
```

`%13%` is the driver store folder. The loader discovers the ICD through the driver
store, and the driver **copies its own Vulkan loader into `System32` as
`vulkan-1.dll`** — which is why `C:\Windows\System32\vulkan-1.dll` reports version
`1.4.357.0`, exactly the `api_version` of `nv-vk64.json`. The NVIDIA loader is
therefore installed and registered, and it loads the NVIDIA ICD from the driver store
through the relative path `".\\nvoglv64.dll"` inside `nv-vk64.json`.

The driver store folder holds the whole Vulkan stack:

| File | Size | What it is |
|---|---|---|
| `nvoglv64.dll` | 42.5 MB | the Vulkan ICD |
| `nv-vk64.json` | 1189 B | the ICD manifest, plus the Optimus and Present implicit layers |
| `vulkan-1-x64.dll` | 1.7 MB | NVIDIA's Vulkan loader |
| `vulkaninfo-x64.exe` | 2.8 MB | NVIDIA's own enumeration tool |

### Verified with `vulkaninfo-x64.exe` (read-only enumeration)

```
Vulkan Instance Version: 1.4.357
GPU0: apiVersion 1.4.357, driverVersion 621.1.0.0, driverID DRIVER_ID_NVIDIA_PROPRIETARY
      deviceName "NVIDIA GeForce RTX 3060 Ti", vendorID 0x10de, deviceID 0x2489
      deviceType PHYSICAL_DEVICE_TYPE_DISCRETE_GPU, conformanceVersion 1.4.3.3
Device Extensions: count = 290
```

The three extensions that decide whether hardware ray tracing is possible are all
present on this device:

```
VK_KHR_acceleration_structure
VK_KHR_ray_query
VK_KHR_ray_tracing_pipeline
```

together with the extensions they depend on — `VK_KHR_deferred_host_operations`,
`VK_KHR_buffer_device_address`, `VK_EXT_buffer_device_address`,
`VK_EXT_descriptor_indexing`, `VK_KHR_shader_draw_parameters`, `VK_KHR_timeline_semaphore`,
`VK_KHR_spirv_1_4` — plus the NVIDIA extensions `VK_NV_ray_tracing`,
`VK_NV_cluster_acceleration_structure`, `VK_NV_ray_tracing_motion_blur` and
`VK_EXT_ray_tracing_invocation_reorder`.

### What this changes

1. **The driver is healthy. Nothing needs to be reinstalled.** The option (A) of the
   previous version of this section — restoring the Vulkan component through the
   NVIDIA installer — is **withdrawn as unnecessary**. Doing it would have modified a
   working driver installation for no reason. The user had authorised option (A);
   that authorisation is not used, because the premise it rested on was false.
2. **wgpu's Vulkan backend opens the NVIDIA device** and reports it as
   `NVIDIA GeForce RTX 3060 Ti (vulkan, DiscreteGpu)`. The controlled run of
   2026-12-02 confirmed this at runtime.
3. **wgpu 30.0.2's experimental ray tracing is reachable on this machine.** The
   blocker is not the driver, it is that **no ray-tracing code exists yet** in CUBES.
   The engine still keeps `ExperimentalFeatures::disabled()` and requests no
   experimental feature; the ray tracing stays opt-in and off until it is written and
   the user authorises its validation.

### An observation about implicit layers

The loader reports six implicit layers, of which three are third-party overlays that
are injected into **every** Vulkan application on this machine:

- `VK_LAYER_RTSS` — the RivaTuner Statistics Server overlay hook (API 1.3, older than
  the 1.4 the application asks for; the loader itself warns about it)
- `VK_LAYER_VALVE_steam_overlay`
- `VK_LAYER_ROCKSTAR_GAMES_social_club`

The loader also reports an error about a missing manifest for the Epic Online
Services overlay (`EOSOverlayVkLayer-Win64.json`), which is harmless.

These overlays sit between the application and the driver and are a known source of
conflicts with display drivers. **This is an observation, not a cause**: the black
screen events were already happening before CUBES existed. Nothing has been changed,
and disabling these overlays would be an operating-system change that needs explicit
permission. It is recorded here so that the possibility is not lost.

## 5. Standing rules for this cycle

1. **No engine launch, no benchmark, no capture** until the user authorizes the
   first controlled validation run. This report is the gate.
2. **No driver, firmware, VBIOS, registry, BIOS or power-management change.**
3. Read-only monitoring only (`nvidia-smi` queries, `Get-WinEvent`).
4. No operating-system screen capture; the in-engine readback is the only path.
5. No ray-tracing features requested on the device, no unbounded submissions, no
   stress test. The first validation run will be short, fixed-frame and monitored.
6. If a device-lost event occurs: stop submitting, preserve the logs, record it, do
   **not** attempt any automatic recovery, and never send a display-reset hotkey.

## 6. Required before the first validation run

| # | Item | Status |
|---|---|---|
| 1 | Read-only investigation, this report | **done** |
| 2 | Uncommitted work preserved and audited | **done** — `shaders/globals.wgsl`, `shaders/cube.wgsl` (new), `scene.wgsl`, `environment.wgsl` (migrated to the shared globals) |
| 3 | Fix the editor crash (`0xc0000409`) before it may touch the display again | **open** |
| 4 | Decide the Vulkan question | **settled — the ICD is installed and working, no driver change is needed or wanted** (§4) |
| 5 | CPU-only build, `cargo test --workspace`, Clippy, naga shader validation | run continuously |
| 6 | A device that is watched, so that one timeout does not become a cascade | **done** — `GpuContext` registers the device-lost callback and the uncaptured-error handler; the editor and the runtime stop drawing and report it instead of submitting to a dead device |
| 7 | The editor must not saturate the graphics card while it waits for a mouse movement | **done** — the editor draws at the frame rate of the project and the event loop waits for the next frame |
| 8 | The editor must not submit more instances than the runtime | **done** — the cone of the culling was tested against an unnormalised direction and kept almost everything; the direction is a unit vector now and the rule lives in one tested place (`crates/vela-renderer/src/culling.rs`) |
| 9 | First controlled GPU run | **done** - fifteen short runs on 2026-12-02, 2026-12-03 and 2026-12-04, every one of them announced with its duration and its workload, surrounded by a read-only `nvidia-smi`, with no driver event and no timeout |

## 7. What the fifteen runs showed

The runs are listed in `docs/AGENT_HANDOFF.md`. The short version:

| Run | What it proved |
|---|---|
| 1 | the renderer works on Vulkan; the image was the flat-ambient fallback |
| 2 | the uniform buffers of the environment maps were too small; the driver said so exactly |
| 3 | after the fix the encoder is valid and the environment light fills the shadows |
| 4 | the sky cube was 6 to 42 % away from the CPU replica; the cause was a direction that was not a unit vector |
| 5 | after the normalisation the sky cube came down to 0.04 to 4.0 % mean |
| 6, 7 | the small test project matches the replica to 0.11 % on all six faces |
| 8 | all four maps match: sky 0.10 %, irradiance 0.29 %, prefiltered 0.61 %, BRDF 0.84 % |
| 9 | the copy-on-write scene and the dirty instance upload changed nothing: the image was identical to the last unit of every cell of a 4×4 grid |
| 10, first attempt | the cascaded shadow pass was rejected by wgpu: a timestamp write with neither a beginning nor an end. A CPU-side validation error, not a driver fault |
| 10 | the three cascades drew cleanly: 12 shadow draw calls instead of 4, and the shadow pass went from 0.02 ms to 0.09 ms of GPU time |
| 11 | the split of the cascades, mixed in the logarithm instead of in plain metres, put the near texel at 0.045 m instead of 0.342 m; no acne, no detached shadow and no seam |
| 14 | the ambient occlusion, with the half-pixel reconstruction fixed and the emissive glare of the test scenes removed: the sky of the occlusion map is exactly 255, the floor at the foot of a box is 76.9 units darker than the open floor, and the map agrees with the exact geometry to a mean of 0.08 of 255; the image based lighting is unchanged |
| 14, second capture | the first forest capture did not write its screenshot; the identical run was repeated and the capture landed. The frame time was the same both times (5.56 ms, 5.57 ms) |
| 15 | the sun through a leaf: against the capture of run 14 with identical arguments, only the left canopy cells changed (the sun comes from the left), the sky, the right half and the ground stayed 0.0, and the scene without vegetation was the same to the last unit |

The heat and the power stayed where they should: 46.47 °C and 24.67 W in the idle
state before run 15 and 56.06 °C and 87.03 W in the working state after it. No
driver event, no timeout, no throttling, no change of any setting. The whole
evidence is in `docs/reports/`.

**The rule that is still in force:** every new GPU benchmark or rendering validation
is announced first with what it does, how long it lasts, what it loads the GPU with,
and the statement that no setting is changed. The standing authorisation the user gave
on 2026-12-03 covers the run that is announced; it does not cover a run that is not.
