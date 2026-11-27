# Hardware verification

This document separates the **current Windows verification** from the **historical Raspberry Pi
baseline**. Results are not interchangeable across platforms.

## Current verified development machine

Verified on 2026-11-27:

| Component | Detected value |
|---|---|
| OS | Windows 11 Pro, build 26300, x86_64 |
| CPU | AMD Ryzen 5 5600, 6 cores / 12 threads |
| Memory | 17,102,790,656 bytes (about 15.9 GiB) |
| GPU | NVIDIA GeForce RTX 3060 Ti, 8 GiB VRAM |
| Graphics API | Vulkan 1.4; NVIDIA driver 621.01 |
| wgpu adapter | `NVIDIA GeForce RTX 3060 Ti`, vendor `0x10de`, device `0x2489`, Vulkan, discrete GPU |
| wgpu reported APIs | Vulkan, Direct3D 12, and OpenGL adapters were discovered; Vulkan was the selected default and windowed path |
| Explicit software path | Microsoft Basic Render Driver through Direct3D 12 (WARP), explicitly labelled `isSoftware: true`; windowed editor/runtime launch verified |
| C: storage | 1,023,007,518,720 bytes total; about 381.6 GiB free at benchmark time |
| D: storage | 512,092,008,448 bytes total; about 254.5 GiB free at benchmark time |

The Rust toolchain used for validation was stable Rust 1.100.0. The workspace minimum remains
Rust 1.95.

## Hardware tiers

These tiers are engineering targets, not verified support claims. They classify capability and
provide advisory matching quality presets without removing gameplay/authoring features or silently
rewriting project settings.

| Tier | Representative hardware | Memory | Graphics expectation | CUBES status |
|---|---|---|---|---|
| A — Legacy | Older dual-core mobile CPUs such as the requested Intel i3 M370 / commonly named i3-370M; 4–8 GB DDR3; old integrated graphics | 4–8 GB | OpenGL 3.3+ hardware is required by the current wgpu path; software is an explicit fallback | Capability classifier and explicit software path implemented; target hardware remains untested |
| B — Low-end modern | Entry-level modern CPU; 8 GB RAM; integrated graphics; basic Vulkan or supported compatibility API | 8 GB | Vulkan/OpenGL compatibility with conservative budgets | Classifier and advisory Low preset implemented; no target run |
| C — Mainstream | Modern four-core CPU; 16 GB RAM; midrange integrated or discrete GPU | 16 GB | Current Vulkan/D3D12/OpenGL path | Current development machine classifies as C; Vulkan verified |
| D — High-end | Modern multicore CPU; 32 GB+; dedicated GPU; advanced capabilities | 32 GB+ | Higher quality presets and larger budgets | Advisory High preset implemented; current machine does not meet the conservative CPU/RAM threshold |

Tier assignment now uses physical CPU core count when available, logical concurrency as a fallback,
and installed memory rather than device-name strings. The current rules are: Tier A for at most two
physical cores or at most four physical cores with at most 4 GiB RAM; Tier B for the remaining
systems with at most 8 GiB RAM; Tier C for the remaining systems with at most eight physical cores
or at most 16 GiB RAM; Tier D otherwise. Thus a four-core/16-GiB system is Tier C. The renderer
independently reports the selected backend, adapter type, driver details, discovered backends,
limits, and features. `Auto` permits Vulkan, Direct3D 12, Metal, and desktop OpenGL adapters but
refuses to silently select a CPU adapter. `Software` is an explicit project or CLI choice and is
always labelled. If an exact backend cannot initialise, startup returns an actionable error rather
than pretending that hardware acceleration is active. The tier result is advisory; selecting a
matching named quality preset writes/startup-expands concrete shadow/FPS/VSync values, while
`custom` keeps the stored individual values.

The specified legacy target is:

- CPU: user-labelled Intel Core i3 M370, dual-core mobile (the commonly referenced model is
  i3-370M, but the exact machine/CPU has not been confirmed);
- Memory: 8 GB DDR3 1066 MHz;
- Storage: 240 GB SSD;
- Graphics: integrated graphics associated with that CPU.

No graphics API, driver version, or OS version has been recorded for that machine, so no
compatibility claim is made. The locked wgpu 30.0.2 path requires desktop OpenGL 3.3 or newer.
Intel Gen5-era drivers commonly expose OpenGL 2.1, and the expected Linux Crocus path exposes
OpenGL 3.1; neither is sufficient for the current wgpu backend. A native OpenGL 2.1 renderer
would therefore require a separate renderer architecture, not a backend toggle. Godot's official
4.7.2 Compatibility renderer selected OpenGL 3.3 on the development machine, but that does not
establish support on the target.

## Commands run on the current machine

```powershell
& "$env:USERPROFILE\.cargo\bin\cargo.exe" fmt --all -- --check
& "$env:USERPROFILE\.cargo\bin\cargo.exe" check --workspace --all-targets
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test --workspace --no-fail-fast
& "$env:USERPROFILE\.cargo\bin\cargo.exe" clippy --workspace --all-targets -- -D warnings

& "$env:USERPROFILE\.cargo\bin\cargo.exe" run -p vela-cli -- hardware --backend auto
& "$env:USERPROFILE\.cargo\bin\cargo.exe" run -p vela-cli -- hardware --backend opengl
& "$env:USERPROFILE\.cargo\bin\cargo.exe" run -p vela-cli -- hardware --backend d3d12
& "$env:USERPROFILE\.cargo\bin\cargo.exe" run -p vela-cli -- hardware --backend software
& "$env:USERPROFILE\.cargo\bin\cargo.exe" run --release -p vela-bench -- `
  --backend vulkan --instances 512 --frames 300 --warmup 30 `
  --output docs/benchmarks/windows-vulkan.json
```

The editor and runtime were also launched with a real wgpu surface. The runtime selected the RTX
3060 Ti through Vulkan and logged scene draw metrics.

## Probe behaviour

`vela-platform` now uses `sysinfo` for portable CPU, memory, GPU/VRAM, and storage discovery, then
adds platform details:

- Windows: OS build, CPU model/core count, memory, GPU model/vendor/VRAM, runtime graphics-library
  presence, fixed storage volumes, and thermal availability. The Windows driver string is reported
  as unknown because `sysinfo` does not expose a reliable version there. DLL presence is diagnostic
  only; `vela-cli hardware` uses wgpu adapter enumeration to report backends that actually exposed
  an adapter.
- Linux: `/proc`, `/sys`, DRM render node, Vulkan ICD presence, GPU vendor, driver-module metadata,
  and `/sys/class/thermal` details. Without a Vulkan ICD, the probe reports OpenGL ES as the
  preferred available API; with one, it reports Vulkan first and OpenGL ES second.
- Other targets: the portable subset that `sysinfo` can provide.

Thermal telemetry is observational. A missing Windows temperature is reported as unknown, not as a
safe thermal value. The engine never changes clocks, fan settings, or power policy.

## Historical Raspberry Pi 5 baseline

The original implementation was previously verified on:

- Raspberry Pi 5 Model B Rev 1.0;
- Broadcom BCM2712, four Cortex-A76 cores;
- 8 GiB RAM;
- Kali GNU/Linux Rolling 2026.2, kernel `6.12.34+rpt-rpi-2712`;
- `/dev/dri/renderD128`;
- Vulkan through Broadcom V3D 7.1.7.0 / V3DV Mesa;
- wgpu vendor `0x14e4`, device `0x55701c33`.

That baseline covers the original editor/runtime, MCP, glTF geometry, and base-colour texture paths.
The current environment/shadow/input milestone has **not** been rebuilt or benchmarked on that Pi.
The old result is retained only as historical context in
`docs/benchmarks/pi5-vulkan.json`.

## Cross-platform build implications

The runtime uses Gilrs for standardized gamepad input. On Linux/BSD, Gilrs reads evdev devices and
its build requires `pkg-config` plus `libudev` development files. A typical Debian-family setup is:

```bash
sudo apt install libudev-dev pkg-config
```

Raspberry Pi remains buildable in principle, but the current tree has not been cross-compiled for
aarch64 or launched on the Pi after adding Gilrs, the environment pass, shadows, and the input map.

## Not verified on the current tree

- Linux x86_64 or ARM64 build, launch, and benchmark.
- Raspberry Pi build, launch, thermal run, and current benchmark.
- macOS build and launch.
- OpenGL adapter discovery was verified on the RTX 3060 Ti, but no windowed OpenGL render,
  shader/pipeline validation, or OpenGL performance run was completed.
- A physical gamepad or force-feedback controller.
- A second single-board computer.
- Multi-GPU, hybrid graphics, integrated-only, or low-VRAM systems.
- The requested Intel i3 M370 / i3-370M legacy integrated graphics: exact CPU, GPU, driver, API,
  OS, build, launch, and 60 FPS representative-scene run.
- A packaged/installer build on any platform.
