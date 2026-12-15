# CUBES hardware audit — HARDWARE

Audit date: 2026-12-15. Three target classes: (1) RTX 3060 Ti dev machine,
(2) i3-M370 + Intel Ironlake integrated, 8 GB DDR3, (3) Raspberry Pi 4/5.
External verification: websearch was unavailable this session (HTTP 402);
Mesa V3D docs were fetched directly. Ironlake API facts below rest on the
in-repo `docs/HARDWARE.md:61-66` plus general knowledge and are marked
**unverified this session** where noted. Code behaviour is traced exactly.

---

## 1. What the engine requires (all targets, before hardware enters it)

- One wgpu 30.0.2 device (`Cargo.toml:61`), stable features only
  (`ExperimentalFeatures::disabled()`, `backend.rs:270`), adapter limits as-is
  (`required_limits: adapter.limits()`, `backend.rs:271`). No downlevel
  fallback ladder: if the adapter can't create the device, startup fails with
  an actionable error (`backend.rs:151-189`).
- Backend selection (`BackendPolicy`, `backend.rs:7-76`): `Auto` enumerates
  **Vulkan | Metal | DX12 | GL** (`:27-32`), picks HighPerformance
  (`:222`), then **rejects CPU/software adapters unless the policy literally
  is Software** (`rejects_software`, `:73-75,249-254`). Explicit
  Vulkan/D3D12/Metal/GL policies restrict enumeration to that one backend
  (`:33-36`). `Software` sets `force_fallback_adapter` (`:224`).
- The GL backend in wgpu 30 requires **desktop OpenGL 3.3+** —
  `docs/HARDWARE.md:61` states this for the locked wgpu; wgpu's GL backend
  targets WebGL2-class feature sets (compute-adjacent bindings, instancing,
  uniform buffers with dynamic offsets — all used here: cascade dynamic
  offsets `renderer.rs:2912-2916`, IBL dynamic-offset uniforms
  `ibl.rs:928,960-1002`). There is no feature-degraded GL path in code.
- Per-frame GPU work the hardware must sustain: opaque+cutout+water scene
  passes, 3 shadow cascade draws (own submit), AO prepass+16-tap search+blur
  at full res, IBL sky rebuild on sky change, HDR targets + post (runtime).
  Texture budget constant: 2 GiB (`renderer.rs:379`) — see §4.

## 2. Target 1 — RTX 3060 Ti dev machine (Windows 11 + Vulkan)

| Item | Value | Source |
|---|---|---|
| GPU | RTX 3060 Ti 8 GiB, Vulkan 1.4, driver 621.01 | `docs/HARDWARE.md:15-18` (measured 2026-11-27) |
| CPU/RAM | Ryzen 5 5600 (6c/12t), ~15.9 GiB | `docs/HARDWARE.md:13-14` |
| wgpu path | Vulkan selected; DX12/GL adapters discovered | `docs/HARDWARE.md:17-19` |
| Software path | WARP via DX12, labelled, windowed launch verified | `docs/HARDWARE.md:19` |
| Runtime numbers in docs | Emerald Horizons 0.77 ms/frame, 78,820 tris (post grid fix); village 1.03 ms; forest (deleted) 6.42–9.20 ms MSAA4 | `docs/OVERNIGHT_PROGRESS.md:116-124,134-135` |

**What `BackendPolicy` does here:** `Auto` → HighPerformance Vulkan adapter
chosen, device created with TIMESTAMP_QUERY if present (`backend.rs:260-279`),
all 9 pipelines build. This is the *only* configuration with recorded runs —
the in-tree numbers above come from project reports, and even they are
stills/frame-times, not soak tests (the standing undiagnosed `0xc0000409`
editor crash, `docs/NEXT_SESSION.md:41-42`, belongs to this very machine).

| Verdict | **Supported (measured, narrowly).** Vulkan-on-3060-Ti only. DX12/GL windowed
renders on this card were "discovered", never run (`docs/HARDWARE.md:140-141`). |

## 3. Target 2 — i3-M370 / i3-370M + Ironlake integrated, 8 GB DDR3

### 3.1 What the hardware actually supports (mark: unverified this session)

Websearch failed (HTTP 402); the Wikipedia fetch confirmed Ironlake = Gen5,
12 EUs, ≤43.2 GFLOPS FP32 (Intel Graphics Technology, Gen5/Westmere section)
but its API table did not extract. From `docs/HARDWARE.md:62-63` and general
knowledge (**unverified externally this session**):

- **OpenGL 2.1** (Intel Windows drivers of that era; Mesa `i965` legacy Gl 2.1).
- **No Vulkan** (predates Vulkan; no ICD exists for Ironlake).
- **No D3D11+** (Ironlake is D3D10.0-class hardware; Windows drivers expose
  D3D10.1/WDDM 1.1 at best).
- Linux alternative: Mesa **Crocus** exposes OpenGL 3.1 on Ironlake-class
  hardware (`docs/HARDWARE.md:62-63`) — still below wgpu's 3.3 floor.
- Memory: DDR3-1066 shared between CPU and iGPU; the iGPU carves from the
  same 8 GB (`docs/HARDWARE.md:56`). No dedicated VRAM.
- Compute: ~43 GFLOPS peak FP32 — roughly **1/150th** of the dev GPU
  (≈34 TFLOPS class). The scene shader alone (GGX + 5-tap shadows + IBL +
  fog + SSR march) is not a plausible 60 FPS workload here at any resolution.

### 3.2 What the current code does on it (traced)

1. `Auto`: enumerates Vulkan/Metal/DX12/GL. On Windows/Ironlake: no Vulkan or
   DX12 adapter; GL adapter may enumerate (OpenGL 2.1 context), but wgpu's GL
   backend requests a 3.3+ core context → `request_adapter`/`request_device`
   fails → `RendererError::Adapter` with discovered-backend list
   (`backend.rs:228-236`) and the app exits before opening a window properly.
   If a software adapter (WARP) is picked first by HighPerformance ordering,
   it is **rejected** by the software guard (`backend.rs:249-254`) unless the
   project/CLI explicitly says `software`.
2. `software` policy: WARP/llvmpipe would be accepted and labelled
   (`docs/HARDWARE.md:19,45-47`) — and then the full pipeline suite
   (HDR Rgba16Float targets, compute-free but heavy fragment work, 2 GiB
   texture budget constant) runs on a dual-core 2010 CPU. It would *start*;
   it would not be playable. No code path reduces passes for software
   adapters (preset `Legacy` exists — `project.rs:179-188` — but nothing
   auto-selects it on `is_software`; ed
...[truncated 5609 chars]