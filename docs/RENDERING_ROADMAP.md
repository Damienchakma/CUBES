# CUBES rendering roadmap

Current commit: `c11bf21` (plus the uncommitted IBL work described in §2).
Status labels: **Implemented** (code exists, compiles, unit-tested) · **Tested** (numerically
or logically verified off-GPU) · **Verified** (verified in the real application on the GPU)
· **Not implemented** · **Blocked** (cannot be built on this machine in its current state).

Every item below states what is true *today*, not what is planned. Nothing in this
document may be read as a completed feature unless the evidence column says so.

---

## 0. Ground rules

- The GPU is not touched until the user authorizes the first controlled run. See
  [`GPU_SAFETY_REPORT.md`](GPU_SAFETY_REPORT.md).
- No GPU configuration is ever changed by the agent.
- Every rendering feature needs three kinds of evidence before it is called done:
  it compiles, it passes the naga shader validation and the unit tests, **and** it is
  visible in the real application. Compilation alone is not evidence.
- The ray-tracing path is an explicit opt-in and stays **off** on this device until
  the user authorizes it.

---

## 1. Current state of the pipeline

| Stage | Status | Evidence |
|---|---|---|
| Forward scene pass, instanced meshes, spatial culling | Verified | 8 draw calls, 787 instances of 113 703 entities, 1280×720 High preset |
| Metallic-roughness PBR, normal mapping, splat terrain | Verified | forest screenshots |
| HDR target, ACES, exposure, sRGB output, bloom | Verified | `PERFORMANCE_BENCHMARKS.md` |
| Directional sun + shadow map + PCF | Verified | 4 shadow draw calls, 0.05 ms GPU shadow pass |
| Atmospheric sky (Rayleigh + Mie single scattering) | Implemented, numeric-verified | `shaders/sky.wgsl`, CPU replica in `tools/sky_probe.py` |
| Aerial perspective (sky-coloured fog, height falloff) | Verified | numeric pixel sampling |
| Animated water (Fresnel, depth, waves, foam, transparency, shadows) | Verified | pond captures |
| Foliage wind (shared by the scene and shadow passes) | Verified | 43.6 % of pixels change between two animation times |
| GPU timestamp queries, in-engine capture | Verified | benchmark reports |
| First-person character controller | Verified | 28 unit tests in `vela-scene/src/character.rs` |
| IBL (environment maps) | **In progress** | §2 |
| CSM | Not implemented | — |
| GTAO / SSAO | Not implemented | — |
| SSR | Not implemented | — |
| Probe-based or screen-space GI | Not implemented | — |
| Ray tracing (BLAS/TLAS, ray query, DXR) | **Not implemented — blocked** | §4 |
| Local (point/spot) lights | Not implemented | only one directional light is extracted |
| TAA, DOF, volumetric fog | Not implemented | — |

---

## 2. Phase 2 — Image based lighting (implemented, numeric-verified, not yet seen on the GPU)

The sky is already a single source of truth for the background, the water reflection
and the fog. IBL turns it into the environment light of the scene.

| Component | Status | Notes |
|---|---|---|
| Shared uniform block | Implemented | `shaders/globals.wgsl` replaces the four duplicated `Globals` structs; a test compares its fields with the Rust struct |
| Cube-map direction table, Hammersley, cosine sampling, GGX importance sampling | Implemented, tested | `shaders/cube.wgsl`; the CPU copy in `ibl.rs` is checked against the shader |
| Sky environment cubemap (64², six faces) | Implemented | `shaders/ibl_sky.wgsl` |
| Diffuse irradiance convolution (32², 64 samples) | Implemented | `shaders/ibl_convolve.wgsl` |
| Prefiltered specular map (64², 5 mips, 128 samples) | Implemented | one roughness per mip level |
| GGX environment BRDF lookup table (128²) | Implemented, tested | `shaders/ibl_brdf.wgsl`; the split-sum values are checked against a CPU integration |
| Scene integration (diffuse + specular) | Implemented | group 3 of the scene bind group |
| Configurable intensity | Implemented | `SkySettings::ibl_intensity`, with an inspector field |
| Rebuild only when the sky changes | Implemented | `ibl::sky_key` hashes the sky and the sun |
| Resource lifetime | Implemented | the textures are held by the map that owns the bind group |
| Fallback | Implemented | at intensity 0 the scene keeps the flat ambient and reads no environment |
| Numeric verification of the whole chain | Tested | `tools/sky_probe.py` reproduces the maps on the CPU; the report is `reports/ibl-numeric-verification-2026-12-02.txt` |
| **Visual verification on the GPU** | **Not done** | blocked behind the authorisation of the first controlled run |

### The numbers the CPU replica produces

At the strength of 26 of the forest project:

| Quantity | Linear value |
|---|---|
| The zenith of the sky | `(0.097, 0.171, 0.283)` |
| The horizon of the sky | `(1.349, 1.500, 1.261)` |
| The ground below the horizon | `(0.085, 0.060, 0.057)` |
| The irradiance of an upward normal | `(0.2772, 0.3883, 0.5231)` |
| The irradiance of a sideways normal | `(0.2061, 0.2943, 0.3715)` |
| The irradiance of a downward normal | `(0.0850, 0.0598, 0.0567)` |
| The light on the ground (albedo 0.34/0.28/0.20, roughness 0.85) | ambient `(0.204, 0.184, 0.151)`, specular `(0.034, 0.040, 0.044)` |
| The light on a metal (albedo 0.8, roughness 0.25) | ambient `(0.481, 0.527, 0.621)`, specular `(0.447, 0.541, 0.526)` |

For comparison, the direct sun on the same ground is `0.245` for the red channel, so
the sky contributes about a quarter of the light of the sun on a horizontal surface.
That is the number to check against the first picture: if the scene looks flat and
grey, the strength of the environment is the first thing to turn.

### The two atmosphere defects found while building this

Both were found numerically, with a CPU replica of the shader model
(`tools/sky_probe.py`), not by looking at the screen:

1. **The ground below the horizon was overexposed to white.** The shader computed
   `ground = bottom_color × strength × 0.25`, which multiplies a *surface albedo* by
   the atmosphere strength. At the forest's strength of 26 the ground became
   `(2.21, 1.56, 1.47)` linear — pure white after the tone mapper — and, worse, it
   polluted the lower hemisphere of the irradiance map (the sideways irradiance was
   1.22 against 0.245 for the upward one).
2. **`smoothstep(0.02, -0.06, y)` has descending edges.** WGSL leaves the result of
   `smoothstep` undefined when `low >= high`. It happens to work on the current
   drivers, which is exactly why it must not stay. A test now reads every
   `smoothstep` of every shader and fails when the edges are in the wrong order.

Both are fixed in `shaders/sky.wgsl`. The ground now reads `(0.085, 0.060, 0.057)`
linear, and the sideways irradiance is below the upward one instead of five times
above it.

---

## 3. Phase 3 — Raster rendering quality

Planned order, each item behind its own evidence:

1. **CSM** — three or four cascades, stable projection (the cascade split snaps to a
   texel grid so the shadow does not shimmer when the camera moves), PCF with a
   Poisson kernel, distance-based cascade selection, and the same wind displacement
   in the shadow pass as in the scene pass.
2. **GTAO** — horizon-based ambient occlusion from the depth buffer, with a bilateral
   blur that respects the depth discontinuities, applied to the indirect light only.
3. **SSR** — screen-space reflections for the water and for the wet ground, with the
   environment map as the fallback when the ray leaves the screen.
4. **Probe-based GI** — a small volume of irradiance probes placed on a grid over the
   terrain, baked from the sky and the shadowed scene. This is the scalable answer to
   global illumination for an outdoor scene and costs one texture fetch per pixel.
5. **Vegetation** — leaf translucency (the sun seen through a leaf), bark shading,
   and a distance-based LOD for the grass.
6. **Anti-aliasing** — TAA once the frame is stable enough for a history buffer.

---

## 4. Phase 4 — Hardware ray tracing: the honest position

**What exists today:** capability *detection* only. `GraphicsCapabilities` reports
`ray_query_supported`, `ray_tracing_pipeline_supported` and
`acceleration_structure_supported` from the adapter's feature set. The device is
created with `wgpu::ExperimentalFeatures::disabled()`, so none of them are enabled.
There is **no** BLAS, no TLAS, no ray query, no ray-tracing pipeline and no
denoiser in the code base. Calling any of that "ray tracing" would be a lie.

**What the hardware can do:** the RTX 3060 Ti (Ampere, `0x2489`) supports ray
queries, ray-tracing pipelines and acceleration structures. The driver is 621.01 and
the Vulkan loader is 1.4.357.0. The GPU is not the limit.

**What blocks it:** the NVIDIA Vulkan ICD is not installed (see
[`GPU_SAFETY_REPORT.md`](GPU_SAFETY_REPORT.md) §4). `wgpu` 30.0.2 implements its
experimental ray-tracing features **for the Vulkan backend only**, so without a
registered Vulkan ICD there is no way to reach the hardware through wgpu.

**The decision that is needed from the user:**

| Option | What it means | Cost |
|---|---|---|
| A | Restore the NVIDIA Vulkan component through the driver's own installer | A driver-level change; needs explicit permission |
| B | Implement DXR through a native Direct3D 12 path beside wgpu | A second graphics backend; large |
| C | Ship the raster pipeline and document the ray-tracing path as blocked | Nothing |

**The architecture that will be built once the path is open** (so that the work is
not wasted whichever option is chosen):

- `ibl` → the sky cubemap feeds the same environment that the ray-traced reflections
  would use as their fallback.
- **Ray-traced shadows**: a shadow ray per pixel against the BLAS, with a
  visibility cache and a temporal accumulation. The raster CSM stays as the
  fallback and as the far cascade.
- **Ray-traced reflections**: one reflection ray per pixel with a roughness-driven
  cone, a binary search against the depth buffer, and a fallback to the prefiltered
  environment map when the ray misses.
- **Ray-traced diffuse GI**: one diffuse ray per pixel against the TLAS, resolved by
  the same temporal accumulation and denoiser.
- **Denoising**: a variance-guided à-trous filter over the ray-traced buffers, with
  the raster result as the guide.

Every one of those has to be **behind an explicit opt-in** that is off by default and
off on this device until the user authorizes it.

---

## 5. Phase 5 — Performance

Target: the RTX 3060 Ti at 180 FPS is a goal, not a promise, and stability comes
first. The historical result to reproduce is 1280×720, High preset, vsync off,
600 frames: 180.0 FPS average, 167.2 FPS 1 % low, 0.74 ms GPU scene pass, 8 draw
calls, 631 880 triangles, 25.7 MiB VRAM.

**That result was measured on the Vulkan backend. The Vulkan ICD is no longer
installed, so the engine will now run on Direct3D 12 and the number is not directly
comparable.** Both backends must be benchmarked separately and labelled.

The benchmark matrix for the authorized run:

| # | Configuration | Resolution | Frames |
|---|---|---|---|
| 1 | Raster High (DX12 and Vulkan if available) | 1280×720 | 600 |
| 2 | Raster Ultra | 1280×720 | 600 |
| 3 | RT shadows | 1280×720 | 300 |
| 4 | RT reflections | 1280×720 | 300 |
| 5 | RT shadows + reflections + GI | 1280×720 | 300 |

Each run reports the average, the 1 % low, the CPU frame time with its breakdown,
the GPU frame time from the timestamp queries, the VRAM, the draw calls, the
triangles, the GPU temperature and the duration of the run.

---

## 6. Phase 6 — Editor

See [`EDITOR_STATUS.md`](EDITOR_STATUS.md) for the detail. The next items are the
2D/3D/Script workspace switch, the asset browser with thumbnails, the timeline with
real lanes, the breakpoints in the script debugger, and the floating docks.
