# RayEngine path tracing - research for CUBES

Date: 2026-12-20. Source: `https://github.com/juggrnaute/rayengine`, cloned
with submodules into a temporary directory outside CUBES
(`%TEMP%/opencode/rayengine-research`). This report is the inspection and the
integration plan the directive asks for; nothing from RayEngine is copied into
CUBES.

## What RayEngine is

A C++ path-traced game engine (CMake, DirectX 12 through NVIDIA's NVRHI and
Donut, HLSL shaders built with ShaderMake). Its README describes it as
"a free path-traced game engine for small teams and artists, with film-like
light that runs on ray-tracing GPUs".

## Its path tracer, as inspected

- `shaders/PathTrace.hlsl` - the compute path tracer, and
  `shaders/PathTraceDxr.hlsl` - the same light paths in a DXR ray-tracing
  pipeline: one hit group per surface shader, chosen per geometry by the
  shader table, with a compact `[raypayload]` `SurfacePayload` carrying the
  hit's geometry, shading data and material response.
- Supporting shader systems: `Brdf.hlsli` (surface model), `LightTree.h` and
  `LightPick.h` (importance sampling of many lights), `Atmosphere.h` and
  `Sun.hlsli` (sky and sun), `FogAccumulate/FogIntegrate` (volumetrics),
  `DenoiserParameters.h` (the denoiser), `SceneAccess.hlsli` (BVH access),
  plus per-material surface shaders.
- The design is documented in `docs/path-tracing.md`: an up-front per-pixel
  cost, then good scaling with content; layers a ray crosses (foliage, glass,
  water) and bounce count are the main costs.
- Requires hardware ray tracing **and a Shader Model 6.10 driver** (matrix
  operations for its own denoiser, shader execution reordering, opacity
  micromaps). For NVIDIA the README lists only a developer driver, 635.05.

## Licensing

- `LICENSE` is Apache-2.0, with a `NOTICE` file.
- **Discrepancy to resolve before any integration:** `THIRD_PARTY.md` states
  "RayEngine's own code has no license yet (the choice is pending)". A
  pending licence on the engine's own code means its path tracer cannot be
  reused safely until that is clarified by its authors, whatever the
  LICENSE file says.
- Submodules are permissively licensed (MIT, zlib, public-domain style) but
  are separate projects, not part of what CUBES would need.

## Hardware fit (RTX 3060 Ti)

- The RTX 3060 Ti has ray-tracing hardware, but the installed NVIDIA driver
  is 621.47 (Game Ready). RayEngine needs Shader Model 6.10, which NVIDIA
  ships only in the developer driver 635.05. **RayEngine cannot run on this
  machine as configured**, and changing the driver is out of bounds (the
  hardware rules forbid replacing drivers).
- CUBES itself targets Vulkan through wgpu; RayEngine is DirectX 12 + NVRHI.
  Nothing in its renderer is directly reusable in CUBES's architecture.

## Verdict

A direct integration is **infeasible**: different language and API, a
pending licence on RayEngine's own code, and a driver requirement this
machine cannot meet without changing its GPU configuration.

## The CUBES-native alternative (recommended)

Bring the *capability* to CUBES with CUBES's own code, keeping the realtime
renderer intact:

1. **Offline path tracer first** (Render Lab): extend
   `vela-scene`'s CPU renderer from its one-bounce diffuse GI to a real
   multi-bounce path tracer - cosine-weighted importance sampling, Russian
   roulette, next-event estimation against the snapshot's point/spot/
   directional lights, specular BRDF sampling for reflections and
   refraction, and a progressive accumulation buffer. It already has the
   BVH, materials, textures and light data, so this is a bounded, testable
   step and gives Render Lab physically based finals.
2. **GPU compute tracer later**: build a TLAS/BLAS over the snapshot
   geometry and trace with `VK_KHR_ray_query` through wgpu (the 3060 Ti
   supports it), reusing the same BRDF code; denoise with a simple
   spatial filter. This is a large project and stays a roadmap item.
3. **Editor surface**: Render Lab already queues jobs; add quality settings
   (samples, bounces, resolution) to its panel when (1) lands.

Step 1 is the next concrete task; it needs no new dependency and no driver
change.
