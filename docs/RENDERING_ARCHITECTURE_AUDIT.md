# Rendering architecture audit — 2026-11-30

Measured on Windows 11, Ryzen 5 5600, RTX 3060 Ti. Godot 4.7.2 remains the editor/workflow
reference; this document concerns the rendering engine only.

## Current API and device state
- Rust crate `vela-renderer`, wgpu 30.0.2, WGSL shaders via `include_str!`.
- Backend policy supports Auto/Vulkan/OpenGL/D3D12/Metal/software. The development machine uses
  Vulkan on the RTX 3060 Ti; OpenGL 2.x/3.x is a fallback on older hardware and cannot use
  advanced features.
- Before this cycle the device was created with `required_features = Features::empty()`, so no
  optional GPU capability was enabled even when the adapter exposed it.
- Measured adapter capabilities (`examples/probe_rt.rs`):
  - `EXPERIMENTAL_RAY_QUERY` — supported
  - `EXPERIMENTAL_RAY_TRACING_PIPELINES` — supported
  - `ACCELERATION_STRUCTURE_BINDING_ARRAY`, `EXTENDED_ACCELERATION_STRUCTURE_VERTEX_FORMATS` — supported
  - `max_acceleration_structures_per_shader_stage` = 524,288
  - `TIMESTAMP_QUERY` — adapter-dependent, not currently enabled by the editor
- wgpu 30 exposes acceleration-structure creation and ray-query WGSL without an extra Cargo feature
  flag, but the APIs are marked experimental and require device features to be requested.

## Current render passes (`renderer.rs`)
1. Shadow render pass — one 2048² depth texture, one directional light, instanced mesh draw.
2. Main scene pass — fullscreen environment/gradient triangle, instanced scene meshes, grid lines,
   alpha-cutout foliage via a second double-sided pipeline, world-space overlay lines.
3. egui pass (editor only) — rendered into the same swapchain texture after the scene.
- Render targets: the scene is rasterized directly to the swapchain with an 8-bit UNORM sRGB
  format. There is no HDR render target, G-buffer, or post-processing pass yet.
- Instance data is uploaded per frame to a storage/vertex buffer; materials are batched by mesh and
  texture-set key. Culling and spatial indexing live in the apps, not the renderer.
- Depth: Depth24Plus (editor) / Depth24Plus (runtime), one depth buffer per window, no MSAA in
  practice (`msaa_samples` is currently a settings field with limited effect).
- Texture pipeline: CPU-generated mip chains, sRGB for colour maps, linear for data maps,
  alpha-coverage-preserving mips for cutout foliage, one bind group per material (10 bindings).

## Current bottlenecks
- Forest runtime: ~56 FPS at the original camera, ~1.8k visible instances / 47k triangles.
  CPU work per frame is dominated by building `RenderInstance` values (string clones) and per-frame
  app-side culling; GPU is not saturated at these counts. Scene JSON load is ~20 s for 114k entities.
- No GPU timing or 1% low measurements yet; `PerformanceStats` holds only frame time and counters.
- Shadow pass renders all visible shadow casters; no cascades, contact-hardening or PCSS.

## Practical ray-tracing plan (staged, honest)
1. Request optional RT features when available; keep raster path unchanged. **Done this cycle.**
2. Report capability flags in the editor so unsupported hardware is clearly identified. **Done.**
3. Add HDR render target + tonemap/bloom post pass (benefits every backend). **Next.**
4. Build static BLAS/TLAS for terrain and large opaque meshes only; ray queries for soft shadows and
   roughness-aware reflections; denoise temporally. Vegetation stays rasterized with alpha cutout.
5. Quality presets map to: raster-only, RT reflections, RT shadows, combined, cinematic.
   Unsupported presets must show as unavailable rather than silently pretending.

The ray-tracing work is intentionally incremental: wgpu's RT support is experimental, and a hybrid
raster + selective-query architecture is the only realistic way to keep 60 FPS on this hardware.
