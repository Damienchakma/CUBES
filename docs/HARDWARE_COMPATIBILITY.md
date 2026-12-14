# Hardware compatibility

Measured on the development machine (RTX 3060 Ti, Vulkan, driver 621.x)
unless stated otherwise. Nothing below for other hardware classes has been
GPU-verified; tiers are capability estimates, not promises.

## Tiers the probe assigns (`vela-platform::classify_hardware_tier`)

Classification uses physical CPU cores and installed RAM only:

| Tier | Rule | Recommended quality (`recommend_quality`) |
|---|---|---|
| Legacy | ≤2 cores, or ≤4 cores with ≤4 GiB | `Legacy` (no shadows/AO/bloom, 512px shadow) |
| LowEnd | ≤8 GiB RAM | `Low` (512px shadows, no AO/bloom) |
| Mainstream | ≤8 cores or ≤16 GiB RAM | `Balanced` (1024px shadows, AO, bloom) |
| HighEnd | everything above | `High` (2048px shadows, AO, bloom) |

Quality profiles themselves live in `vela-core::RenderSettings::apply_preset`
(`Legacy/Low/Balanced/Medium/High/Ultra/Cinematic/Custom`). Presets are
starting points; individual project values remain editable after applying.

## Per-class reality

- **Modern desktop (RTX 3060 Ti class): verified.** Nature Forest at
  1280×720, MSAA 4×, CSM shadows, SSAO, SSR water, vegetation thinning:
  9.20 ms average frame (108.7 FPS) in the authorised 2026-12-15 run.
  Emerald Horizons (original showcase) loads and CPU-renders; GPU frame
  times for it are not yet measured.
- **Older Intel integrated (i3-M370 class): not tested.** The wgpu Vulkan/D3D12
  path may not initialise on such GPUs; there is no compatibility renderer
  yet. The `Legacy` preset bounds the cost *if* a device is available
  (no AO, no bloom, 512px shadows, MSAA off), and the CPU landscape
  renderer (`cubes render-land`) works with no GPU at all.
- **Raspberry Pi 4/5: not tested.** No ARM build has been run. Expected
  constraints: Vulkan availability depends on the Pi OS/driver stack,
  memory bandwidth makes MSAA/AO expensive; the CPU renderer and `Low`
  preset are the realistic paths. Do not claim support until measured.
- **1–4 GiB systems: not tested.** The editor's 113k-entity forest scene is
  ~128 MB JSON and is not a LowEnd workload; small projects plus the
  `Legacy` preset are the intended ceiling there.

## Feature costs (measured where stated)

| Feature | Cost driver | Mitigation in code |
|---|---|---|
| SSAO | full-screen search + blur passes | radius/intensity settings; off in Legacy/Low |
| SSR water | ray-march only in water fragments | confidence fade; sky fallback |
| CSM shadows | 3 cascade depth passes | per-cascade caster lists; 512–4096px by preset |
| Vegetation | instance count at distance | stable-hash density thinning shared editor/runtime |
| MSAA 4× | colour/depth bandwidth | preset-gated (Cinematic / custom); editor resolves |

## Known incompatibilities

- Editor MSAA path (landed 2026-12-15) has not had its first GPU launch
  yet; verify on a free GPU before trusting it on validation-critical work.
- The 2026-12-02 display-loss incident is documented in
  `GPU_SAFETY_REPORT.md`; no setting of the GPU/driver has been changed
  since, intentionally.
