# GPU Safety Policy

This document is binding for every agent and every automated process that touches this
machine. The hardware is the user's personal machine, not a disposable test rig. A GPU
reset costs the user a reboot and interrupts everything they are doing.

## Absolute prohibitions

Never, under any circumstance, do any of the following:

- modify GPU driver settings, versions, or installation state,
- modify GPU firmware, VBIOS, VROM, or signed firmware blobs,
- change GPU voltage, clock, power limit, fan curve, or performance state,
- write to or create the `TDRDelay` / `TDRLevel` / `HwSchMode` registry values,
- enable or disable Windows Hardware Accelerated GPU Scheduling,
- change PCIe power management, ASPM, link speed, or Resizable BAR settings,
- change any BIOS or UEFI setting, including above 4G decoding and ReBAR,
- run a stress test, benchmark that intentionally saturates the GPU, or an unbounded loop
  that submits work as fast as the GPU accepts it,
- send display-reset hotkeys (`Win+Ctrl+Shift+B`, `Ctrl+Alt+Del` display reset paths) or
  otherwise attempt to reset the display driver,
- capture the screen from outside the process (`ImageGrab`, `PrintWindow`, desktop
  screenshots, screen recording tools) while a Vulkan or Direct3D swapchain is presenting,
- run a build whose known-buggy behaviour could cause runaway resource allocation.

## Why the hotkey is prohibited

On 2026-12-01 the GPU entered a lost state after a driver TDR. Attempting recovery with
the Windows built-in display-reset hotkey (`Win+Ctrl+Shift+B`) blanked the user's screen
and the GPU did not recover. The user had to reboot the machine manually to restore video
output. That reboot is user time lost to an agent mistake.

The correct response to a lost GPU is:

1. stop all GPU work immediately,
2. continue with CPU-only work (compilation, tests, documentation, code review),
3. report the state to the user and let them decide when to reboot,
4. never attempt an automatic recovery that can take the display down.

## Why the screen must never be captured from outside

Later on the same day a second TDR (`LiveKernelEvent 0x141`, 16:44:47) was triggered by
an operating-system level screen grab. The grab forces a copy of the desktop surface
while the Vulkan swapchain is presenting, and that combination is enough to make the
driver reset an otherwise healthy GPU.

Screenshots are therefore taken inside the renderer, never from outside the process.
`vela_renderer::capture_texture` copies the rendered texture into a staging buffer and
maps it on the same device, which is the path the GPU already uses to present. The
runtime's `--screenshot` flag uses it. Any future capture path must do the same.

The HDR path is `vela_renderer::capture_hdr_texture`: the HDR target of the post
processor carries `COPY_SRC`, the readback decodes `Rgba16Float` and the runtime applies
the exposure, the tone mapping and the gamma itself. That is still a readback on the
device that owns the swapchain, not an operating-system screen grab.

The "white screen" seen on 2026-12-01 was this: the capture showed the OpenCode window,
which was in the foreground, instead of the forest. The forest was rendering correctly.

## Root cause of the 2026-12-01 TDR

The runtime at commit `0520408` imported the forest's GLB assets once per *entity*
instead of once per *asset*. The forest scene has roughly 114,000 mesh entities that
reference a small number of unique GLB files. The buggy path therefore performed on the
order of 114,000 mesh uploads and queued around one million duplicate texture uploads.
That exhausted device memory and the driver reset the GPU.

The fix is in `apps/vela-runtime/src/main.rs` and `apps/vela-editor/src/app.rs`: entities
are grouped by asset, each unique GLB is imported exactly once, and the resulting material
is applied to every entity that references it.

## Permanent safeguards now in the code

`crates/vela-renderer/src/renderer.rs` enforces hard limits that convert the historical
failure mode into a logged, recoverable error long before the driver is pressured:

| Limit | Value | Purpose |
| --- | --- | --- |
| `MAX_UNIQUE_MESHES` | 4096 | Stops runaway per-entity mesh uploads. |
| `MAX_UNIQUE_TEXTURES` | 8192 | Stops runaway duplicate texture uploads. |
| `MAX_TEXTURE_VRAM_BYTES` | 2 GiB | Stops texture allocations from exhausting VRAM. |

`load_asset_mesh` is now idempotent and returns `false` when a limit is hit. Both the
editor and the runtime surface that as an error in the output log instead of silently
continuing.

The runtime also reports its resource usage every two seconds:

```
runtime gpu resources: 8 unique meshes, 21 unique textures, 48.3 MiB texture VRAM
```

If that line ever shows a count in the thousands, stop and fix the import path before
running the project again.

## Read-only monitoring

Use `nvidia-smi` for monitoring only. The queries used in this project are all read-only:

```powershell
nvidia-smi --query-gpu=name,temperature.gpu,utilization.gpu,memory.used,memory.total --format=csv,noheader
nvidia-smi --query-compute-apps=pid,process_name,used_memory --format=csv,noheader
```

Do not pass any flag that changes device state. Do not use `nvidia-smi -r` (reset),
`-pl` (power limit), `-lgc` / `-lmc` (clock locks), or `--lock-gpu-clocks`.

## Running the project safely

- Build with `cargo build --release` before running. Debug builds are far slower and will
  make a frame-time measurement meaningless.
- Keep each run short and controlled. Long unattended runs are how a fault turns into a
  GPU reset.
- Watch temperature during the first seconds of a run. Above roughly 85 °C, stop.
- Never run a build from an older commit that is known to contain the import bug. Use
  `git log --oneline` and check whether the fix is present before running anything.
- If the runtime log shows `runtime gpu resources:` with implausibly large counts, kill
  the process immediately with `Stop-Process`.

## Incident log

### 2026-12-01 — GPU lost, user reboot required

- **Symptom:** `nvidia-smi` reported `Unable to determine the device handle for GPU0:
  0000:0A:00.0: GPU is lost. Reboot the system to recover this GPU`. The runtime failed
  with `the selected Microsoft Basic Render Driver adapter is software-only`.
- **Cause:** the pre-fix runtime was executed as a comparison build. Its per-entity asset
  import path triggered `LiveKernelEvent 0x141` (`Tdr:6_IMAGE_nvlddmkm.sys_Ampere`) at
  15:31:33 local time.
- **Aggravating factor:** the agent then sent `Win+Ctrl+Shift+B` to attempt a driver
  reset. This produced `LiveKernelEvent 0x1A8 (KEYBD_HOTKEY)` and a black screen. The GPU
  did not recover and the user had to reboot the machine.
- **Outcome:** the user restored the machine. The import fix was already merged and the
  renderer safety limits were added in response. No GPU settings, drivers, firmware or
  registry values were modified at any point.
- **Lesson:** never run a known-buggy build on the user's hardware, and never attempt an
  automatic display reset that can take the screen down.

### 2026-12-01 — second TDR caused by an operating-system screen grab

- **Symptom:** a second `LiveKernelEvent 0x141` (`Tdr:6_IMAGE_nvlddmkm.sys_Ampere`) at
  16:44:47, followed by `LKD_0x1B8_NV_Blackscr...` at 16:45:09. The GPU was lost again.
- **Cause:** the agent captured the desktop with an operating-system screen grab while the
  runtime was presenting through a Vulkan swapchain. The grab, not the renderer, was the
  trigger. The renderer itself was on the fixed import path and reported single-digit
  mesh and texture counts.
- **Outcome:** the machine was left in a state where the GPU had to be recovered by a
  reboot. No GPU settings, drivers, firmware or registry values were modified.
- **Lesson:** screenshots are taken inside the renderer, never from outside the process.
  The in-engine capture path (`vela_renderer::capture_texture`) is the only approved way.

### Standing rules after both incidents

1. Never run a build older than `3c275a5` on this machine. That commit contains the
   import fix and the renderer resource limits.
2. Never capture the screen from outside a process that owns a swapchain. The in-engine
   readback is the only approved capture path.
3. Never send a display-reset hotkey, in any form, for any reason.
4. Keep every run short and controlled. The benchmark mode disables the frame limiter on
   purpose, so it runs for a fixed number of frames and then exits.
5. Check `nvidia-smi` before and after every run, read-only.
6. Keep the number of images that enter a conversation small. The provider rejects a
   request with more than eight images and the patched OpenCode binary enforces a
   smaller budget, but the safe habit is to sample the pixels of a screenshot with a
   script instead of reading the image into the prompt.

## Measuring a render change without a screen grab

A rendering change is measured with numbers, not with an operating-system screen grab.
The runtime has two tools for that:

- `--animation-time SECONDS` fixes the clock of the shaders, so two captures of the
  same scene are comparable.
- `--screenshot PATH` writes the frame with the GPU readback of the renderer, which is
  the only approved capture path.

A controlled experiment with those two gives a number that cannot be argued with. The
wind, for instance, was measured by capturing the same two frames with the wind on and
with the wind off and counting the pixels that changed:

| Region | Wind on | Wind off |
|---|---:|---:|
| Tree line | 43.6% | 10.0% |
| Left trees | 43.8% | 2.9% |
| Ground (terrain) | 0.3% | 0.0% |

The counting is done by a script that reads the PNG files directly. The images
themselves do not have to enter the conversation, which also keeps the request inside
the image budget of the provider.
