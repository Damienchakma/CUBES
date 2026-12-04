# CUBES rendering roadmap

Current commit: `4dcb5eb` ("render: verify the image based lighting on the GPU and share
the records of the scene").
Status labels: **Implemented** (code exists, compiles, unit-tested) · **Tested** (numerically
or logically verified off-GPU) · **Verified** (verified in the real application on the GPU)
· **Not implemented** · **Blocked** (cannot be built on this machine in its current state).

Every item below states what is true *today*, not what is planned. Nothing in this
document may be read as a completed feature unless the evidence column says so.

---

## 0. Ground rules

- The GPU is not touched until the user authorizes the run. Every run is announced with
  what it does, how long it lasts, what it loads the GPU with, and that no setting is
  changed. See [`GPU_SAFETY_REPORT.md`](GPU_SAFETY_REPORT.md).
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
| Atmospheric sky (Rayleigh + Mie single scattering) | Verified | `shaders/sky.wgsl`; the CPU replica in `tools/sky_probe.py` agrees with the GPU to 0.10 % |
| Aerial perspective (sky-coloured fog, height falloff) | Verified | numeric pixel sampling |
| Animated water (Fresnel, depth, waves, foam, transparency, shadows) | Verified | pond captures |
| Foliage wind (shared by the scene and shadow passes) | Verified | 43.6 % of pixels change between two animation times |
| GPU timestamp queries, in-engine capture | Verified | benchmark reports |
| First-person character controller | Verified | 28 unit tests in `vela-scene/src/character.rs` |
| IBL (environment maps) | **Verified on the GPU** | §2; the four maps match the CPU replica to 0.10 %, 0.29 %, 0.61 % and 0.84 % |
| CSM | **Implemented, unit-tested, GPU-verified** | §2a; three cascades, the near texel went from 1.0 m to 0.045 m, no acne, no detached shadow and no seam |
| GTAO / SSAO | Not implemented | — |
| SSR | Not implemented | — |
| Probe-based or screen-space GI | Not implemented | — |
| Ray tracing (BLAS/TLAS, ray query, DXR) | **Not implemented — reachable, not started** | §4 |
| Local (point/spot) lights | Not implemented | only one directional light is extracted |
| TAA, DOF, volumetric fog | Not implemented | — |

---

## 2. Phase 2 — Image based lighting (implemented and verified on the GPU)

The sky is already a single source of truth for the background, the water reflection
and the fog. IBL turns it into the environment light of the scene.

| Component | Status | Notes |
|---|---|---|
| Shared uniform block | Implemented | `shaders/globals.wgsl` replaces the four duplicated `Globals` structs; a test compares its fields with the Rust struct |
| Cube-map direction table, Hammersley, cosine sampling, GGX importance sampling | Implemented, tested | `shaders/cube.wgsl`; the CPU copy in `ibl.rs` is checked against the shader |
| Sky environment cubemap (64², six faces) | Implemented, verified | `shaders/ibl_sky.wgsl`; the GPU map matches the replica to 0.10 % |
| Diffuse irradiance convolution (32², 64 samples) | Implemented, verified | `shaders/ibl_convolve.wgsl`; 0.29 % |
| Prefiltered specular map (64², 5 mips, 128 samples) | Implemented, verified | one roughness per mip level; 0.61 % over the five mips |
| GGX environment BRDF lookup table (128²) | Implemented, verified, tested | `shaders/ibl_brdf.wgsl`; 0.84 % against the GPU and checked against a CPU integration |
| Scene integration (diffuse + specular) | Implemented, verified | group 3 of the scene bind group |
| Configurable intensity | Implemented | `SkySettings::ibl_intensity`, with an inspector field |
| Rebuild only when the sky changes | Implemented | `ibl::sky_key` hashes the sky and the sun |
| Resource lifetime | Implemented | the textures are held by the map that owns the bind group |
| Fallback | Implemented | at intensity 0 the scene keeps the flat ambient and reads no environment |
| Reading the maps back from the GPU | Implemented, tested | `IblMaps::read_cube_face`, `IblMaps::read_brdf_lut`; the runtime writes them with `--dump-ibl` |
| Numeric verification of the whole chain | Tested | `tools/sky_probe.py` reproduces the maps on the CPU; the GPU is compared with it by `tools/compare_ibl.py`; the report is `reports/ibl-gpu-verification-2026-12-03.txt` |
| **Visual verification on the GPU** | **Done** | the capture of the small test project is in `reports/ibl-pixel-sampling-2026-12-03.txt`: no pure black, no pure white, no clipped patch |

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

### The four defects the GPU runs found

1. **A dynamic offset cannot share the `as_entire_binding()` binding.** The rule is
   `offset + binding_size <= buffer_size`, and `as_entire_binding()` makes the binding
   size the whole buffer. Every dynamic group now has an explicit size, each pass has
   its own stride, and the buffers are sized to their last slot.
2. **The uniform buffers were too small.** They were sized
   `(slots - 1) * stride + structure_size` while `slots * stride` bytes were written.
   The driver reported the overrun exactly.
3. **`cube_direction` did not return a unit vector.** The direction was sqrt(3) times
   too long at the corners of a face, so the three lighting passes sampled the sky in
   the wrong directions. The function normalises now.
4. **The read-back of the half-float textures was wrong for the subnormal values.**
   The exponent of a subnormal half starts at -14 and not at -1, so the values came
   back 8192 times too large. The map on the GPU was never wrong; the measurement was.

Only the third one changed what the player sees: the sky is the same and the lit
ground lost 5 to 13 units of light that it was never supposed to have. The numbers are
in `reports/ibl-pixel-sampling-2026-12-03.txt`.

---

## 2a. Cascaded shadow maps (implemented and verified on the GPU)

The sun of a forest that is a kilometre wide cannot be drawn into one shadow map:
1024 texels over a kilometre is one texel for a metre, and the shadow of a tree is
a blob. The view is now split into slices and every slice has its own map.

| Part | Status | Notes |
|---|---|---|
| Three cascades, each with its own depth map | Implemented, verified | one `Depth32Float` texture with three array layers; 12 shadow draw calls for the forest |
| The split of the view | Implemented, tested | `cascade_splits`; the logarithmic and the even split are mixed **in the logarithm**, so the first cascade ends at 19.8 m and not at 150.7 m |
| The projection of a cascade | Implemented, tested | `cascade_projection`; the matrix is snapped to the texel grid, so a shadow does not crawl when the camera moves |
| The depth of a cascade reaches the whole scene | Implemented, tested | a tree outside the slice still casts its shadow into it |
| The casters of every cascade are culled on their own | Implemented | `cascade_reaches` transforms the world box of an instance into the map of the cascade |
| The fragment picks its cascade by the depth in the view | Implemented | `shadow_visibility` in `shaders/scene.wgsl`; the distance to the camera would not match the slices |
| The two cascades are mixed near their border | Implemented | over a band of a tenth of the range, so there is no hard line |
| The shadow fades out with the distance | Implemented | between 0.8 and 1.0 of `SHADOW_DISTANCE` |
| The margin of the shadow grows with the slope of the surface | Implemented | the size of a texel of the cascade and the slope of the normal |
| The measurement of the shadows | Implemented | `tools/shadow_check.py` for acne, peter-panning and seams; `tools/cascade_report.py` for the arithmetic |

### The numbers of the forest

  the split of the view       0.05 m, 19.83 m, 143.55 m, 900.00 m
  cascade 0   0.05 to 19.83 m    map  46.0 m wide    texel 0.045 m
  cascade 1  19.83 to 143.55 m   map 333.2 m wide    texel 0.325 m
  cascade 2 143.55 to 900.00 m   map 2089.3 m wide   texel 2.040 m

The old single map had a texel of about one metre. The first cascade has one of
0.045 m, which is twenty times finer for the ground around the camera.

### What the GPU run showed

* **No acne.** The energy between neighbouring rows of the picture did not rise:
  7.393 against 7.519 before, and the count of rows that differ by more than eight
  units went from 191,709 to 191,018.
* **No peter-panning.** The reach of a shadow past a bright edge did not grow: 13
  rows against 14.
* **No seam.** The change against the old picture rises smoothly from the top of
  the picture to the bottom, and the largest peak inside a band of rows is 1.2
  times the mean of that band.
* **The environment maps did not move.** The four maps still match the CPU replica
  to 0.11 %, 0.29 %, 0.61 % and 0.84 %.
* **The frame time did not move.** 5.55 ms average against 5.56 ms before, and the
  scene pass stayed at 0.95 ms. The shadow pass went from 0.02 ms to 0.09 ms, for
  three cascades instead of one.

The report is `reports/csm-validation-2026-12-04.txt`.

### What is not there yet

* The shadows were checked **numerically**, not by looking at them.
* The shadow of the **leaves** is the shadow of a card, because the leaves are
  cards. Nothing here says how it looks.
* The third cascade has a texel of 2.04 m, so the shadow of a tree 900 metres away
  is still a blob.
* There is no **soft shadow** parameter and no light that is not the sun.

---

## 3. Phase 4 — Raster rendering quality

Planned order, each item behind its own evidence:

1. **CSM** — **done**, see §2a. Three cascades, stable projection (the cascade
   split snaps to a texel grid so the shadow does not shimmer when the camera
   moves), PCF, distance-based cascade selection, and the same wind displacement
   in the shadow pass as in the scene pass.
2. **Screen-space ambient occlusion** — **done** (a cosine-weighted hemisphere
   search rather than the horizon-based GTAO formulation; the map is verified
   against the exact geometry of a test scene to a mean difference of 0.08 of
   255, see `reports/ao-validation-2026-12-04.txt`). The depth prepass that
   serves the search also writes octahedral normals, the smoothing respects
   depth discontinuities, and the result darkens the ambient and the specular
   environment light but never the sun. What is not there yet: a roughness
   split of the ambient, horizon/specular occlusion, and importance sampling
   of the sky by the camera.
3. **SSR** — screen-space reflections for the water and for the wet ground, with the
   environment map as the fallback when the ray leaves the screen.
4. **Probe-based GI** — a small volume of irradiance probes placed on a grid over the
   terrain, baked from the sky and the shadowed scene. This is the scalable answer to
   global illumination for an outdoor scene and costs one texture fetch per pixel.
5. **Vegetation** — leaf translucency is **done** (the transmitted sun for the
   foliage cards, verified against the capture before it: only the backlit canopy
   cells change, see `reports/leaf-translucency-physics-play-2026-12-04.txt`). Bark
   shading and a distance-based LOD for the grass are still to do.
6. **Anti-aliasing** — TAA once the frame is stable enough for a history buffer.

---

## 4. Phase 6 — Hardware ray tracing: the honest position

**What exists today:** capability *detection* only. `GraphicsCapabilities` reports
`ray_query_supported`, `ray_tracing_pipeline_supported` and
`acceleration_structure_supported` from the adapter's feature set. The device is
created with `wgpu::ExperimentalFeatures::disabled()`, so none of them are enabled.
There is **no** BLAS, no TLAS, no ray query, no ray-tracing pipeline and no
denoiser in the code base. Calling any of that "ray tracing" would be a lie.

**What the hardware can do:** the RTX 3060 Ti (Ampere, `0x2489`) supports ray
queries, ray-tracing pipelines and acceleration structures. The driver is 621.01 and
the Vulkan loader is 1.4.357.0. The GPU is not the limit.

**What the driver does:** the NVIDIA Vulkan ICD **is installed and working**. The
earlier conclusion of this document — that it was missing — was wrong and is
retracted. The driver registers it through the display-driver INF
(`HKR,,VulkanDriverName` → `%13%\nv-vk64.json`), not through the Khronos registry key
that was checked, and it copies its own loader to `System32\vulkan-1.dll`.
`vulkaninfo` reports `apiVersion 1.4.357`, driver 621.01, and **290 device
extensions**, among them `VK_KHR_acceleration_structure`, `VK_KHR_ray_query` and
`VK_KHR_ray_tracing_pipeline`. See [`GPU_SAFETY_REPORT.md`](GPU_SAFETY_REPORT.md) §4.
**No driver change was made and none is needed.**

**What is left to do:** the architecture itself. wgpu 30.0.2 implements its
experimental ray-tracing features for the Vulkan backend, so the path is reachable
through the existing backend; what does not exist is the acceleration structure, the
query, the effect and the denoiser.

**The architecture that will be built once the path is written:**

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

## 5. Phase 8 — Performance

Target: the RTX 3060 Ti at 180 FPS is a goal, not a promise, and stability comes
first. The historical result to reproduce is 1280×720, High preset, vsync off,
600 frames: 180.0 FPS average, 167.2 FPS 1 % low, 0.74 ms GPU scene pass, 8 draw
calls, 631 880 triangles, 25.7 MiB VRAM.

**That result was measured on the Vulkan backend, and the Vulkan backend is working.**
The IBL cycle measured the same scene on Vulkan with the `custom` preset: 180.0 FPS
average, 177.4 FPS 1 % low, 5.65 ms worst frame, 0.99 ms GPU scene pass. The two
runs are not directly comparable, because the preset and the frame count differ.
Every benchmark names its preset, its resolution and its frame count.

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

## 6. Phase 5 — Editor

See [`EDITOR_STATUS.md`](EDITOR_STATUS.md) for the detail. The next items are the
2D/3D/Script workspace switch, the asset browser with thumbnails, the timeline with
real lanes, the breakpoints in the script debugger, and the floating docks.
