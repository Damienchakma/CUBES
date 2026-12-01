# Rendering status

Status labels: Implemented / Tested / Verified / Not implemented.

| Feature | Status | Evidence |
|---|---|---|
| Cross-platform wgpu 30 renderer, Vulkan/D3D12/GL/Metal policies | Verified | editor + runtime on Vulkan; capability probe |
| Deferred-free forward scene pass, instanced meshes | Verified | forest runtime 180 FPS at the 180 FPS target, 7 draw calls |
| Shadow map (single directional light) | Verified | runtime draw-call logs, 4 shadow draw calls |
| Splatmap terrain blending (4 Unity layers) | Tested | screenshot `nature-forest-fidelity.png` |
| Alpha-cutout foliage, double-sided pipeline | Verified | eight-tree diagnostic |
| Mipmaps, sRGB vs linear data textures | Implemented | renderer.rs |
| HDR Rgba16Float target, bloom, ACES tonemap | Verified | `nature-forest-runtime-first-person.png`, `PERFORMANCE_BENCHMARKS.md` |
| sRGB output encoding on a plain swapchain | Verified | `post.wgsl` encodes gamma; the swapchain applies no transfer function |
| Camera-relative culling, spatial grid, one-time loads | Verified | 456 instances drawn out of 113,703 entities |
| Water: fresnel, depth colour, animated waves, GGX sun, environment reflection, transparency, foam, shadows, shoreline discard | Implemented | `scene.wgsl` `shade_water`; validated by the naga shader test |
| In-engine frame capture (no operating-system screen grab) | Verified | `vela_renderer::capture_texture`, runtime `--screenshot` |
| Shader compilation validated without a GPU | Verified | `crates/vela-renderer/src/shader_validation.rs` |
| Quality presets Low/Medium/High/Ultra/Cinematic plus the legacy alias | Implemented | `GraphicsPreset`; `Balanced` still loads as `Medium` |
| GPU timestamp queries | Not implemented | the device does not request `TIMESTAMP_QUERY`; the frame times are CPU side |
| Ray tracing (BLAS/TLAS, queries, RT shadows/reflections/GI) | **Not implemented** | adapter supports experimental features but the device does not enable them |
| IBL, prefiltered env maps, BRDF LUT | Not implemented | — |
| Cascaded shadow maps, SSAO/GTAO, SSR, volumetric fog, DOF, TAA | Not implemented | — |
| Anisotropic filtering, texture streaming | Not implemented | — |
| Foliage wind | Not implemented | — |

Architecture details and measured adapter capabilities: `RENDERING_ARCHITECTURE_AUDIT.md`.
