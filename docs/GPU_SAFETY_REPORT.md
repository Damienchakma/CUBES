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

## 4. The Vulkan ICD is no longer installed — this changes the ray-tracing plan

This is the single most important technical finding of the investigation.

```
reg query "HKLM\SOFTWARE\Khronos\Vulkan\Drivers"   -> key does not exist
C:\Windows\System32\nvoglv64.dll                     -> absent
C:\Windows\System32\nv-vk64.json                     -> absent
...DriverStore\FileRepository\nv_dispi.inf_...\nv-vk64.json   -> present
...DriverStore\FileRepository\nv_dispi.inf_...\nvoglv64.dll   -> present (42 MB)
C:\Windows\System32\vulkan-1.dll                     -> 1.4.357.0 (loader present)
```

The Vulkan **loader** is installed, but **no ICD is registered** and the NVIDIA ICD
library is not in `System32` — only in the driver store. Yet the CUBES benchmark at
11:43 today recorded `backend: "vulkan"`. So the Vulkan component of the display
driver was present in the morning and is gone now. Whatever happened to it (a driver
update, a repair, a partial install) it is a **driver-level change**, and the
instructions for this cycle forbid touching drivers without explicit permission.

Two consequences follow, and both are hard facts rather than opinions:

1. **wgpu's Vulkan backend cannot open a device right now.** With the `Auto` policy,
   CUBES will silently fall back to Direct3D 12. Any benchmark taken now is a DX12
   number and must be labelled as such.
2. **wgpu's experimental ray tracing is Vulkan-only.** `wgpu` 30.0.2 implements
   `EXPERIMENTAL_RAY_QUERY`, `EXPERIMENTAL_RAY_TRACING_PIPELINES` and acceleration
   structures for the Vulkan backend only. With no Vulkan ICD there is no way to get
   hardware ray tracing through wgpu on this machine in its current driver state.
   The RTX 3060 Ti itself is fully capable — the blocker is the driver's Vulkan
   component, not the GPU.

**Options for the user (none of them will be taken unilaterally):**

- **(A)** Restore the NVIDIA Vulkan component through the NVIDIA installer / driver
  repair. This is the only path that keeps the "wgpu experimental ray tracing"
  architecture. It *is* a driver modification, so it needs explicit permission.
- **(B)** Keep the driver as it is and implement ray tracing through a native
  Direct3D 12 / DXR path instead of wgpu's experimental API. That is a much larger
  change and would add a second graphics backend to CUBES.
- **(C)** Keep the driver as it is, ship the raster pipeline (IBL, CSM, GTAO, SSR,
  probe-based GI) and document the ray-tracing path as blocked by the missing
  Vulkan ICD.

Until the user chooses, the engine keeps `ExperimentalFeatures::disabled()`, reports
adapter capabilities honestly, and never requests the ray-tracing features.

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
| 4 | Decide the Vulkan question (option A, B or C above) | **open — user decision** |
| 5 | CPU-only build, `cargo test --workspace`, Clippy, naga shader validation | run continuously |
| 6 | A device that is watched, so that one timeout does not become a cascade | **done** — `GpuContext` registers the device-lost callback and the uncaptured-error handler; the editor and the runtime stop drawing and report it instead of submitting to a dead device |
| 7 | The editor must not saturate the graphics card while it waits for a mouse movement | **done** — the editor draws at the frame rate of the project and the event loop waits for the next frame |
| 8 | The editor must not submit more instances than the runtime | **done** — the cone of the culling was tested against an unnormalised direction and kept almost everything; the direction is a unit vector now and the rule lives in one tested place (`crates/vela-renderer/src/culling.rs`) |
| 9 | First controlled GPU run | **blocked on user authorization** |
