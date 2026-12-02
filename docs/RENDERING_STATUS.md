# Rendering status

Status labels: Implemented / Tested / Verified / Not implemented.

| Feature | Status | Evidence |
|---|---|---|
| Cross-platform wgpu 30 renderer, Vulkan/D3D12/GL/Metal policies | Verified | editor + runtime on Vulkan; capability probe |
| Deferred-free forward scene pass, instanced meshes | Verified | forest runtime 180 FPS at the 180 FPS target, 8 draw calls |
| Shadow map (single directional light) | Verified | runtime draw-call logs, 4 shadow draw calls, 0.05 ms GPU shadow pass |
| Splatmap terrain blending (4 Unity layers) | Tested | screenshot `nature-forest-fidelity.png` |
| Alpha-cutout foliage, double-sided pipeline | Verified | eight-tree diagnostic |
| Mipmaps, sRGB vs linear data textures | Implemented | renderer.rs |
| HDR Rgba16Float target, bloom, ACES tonemap | Verified | `nature-forest-runtime-first-person.png`, `PERFORMANCE_BENCHMARKS.md` |
| sRGB output encoding on a plain swapchain | Verified | `post.wgsl` encodes gamma; the swapchain applies no transfer function |
| Camera-relative culling, spatial grid, one-time loads | Verified | 787 instances drawn out of 113,703 entities |
| Water: fresnel, depth colour, animated waves, GGX sun, environment reflection, transparency, foam, shadows, shoreline discard | Verified | `scene.wgsl` `shade_water`; screenshot `nature-forest-pond-first-person.png`; the naga shader test compiles the path |
| Water reflects the canopy of the surrounding forest, not only the sky | Verified | `canopy_reflection` in `scene.wgsl`; the tree line in the pond is visible in the screenshot |
| In-engine frame capture from the HDR target (no operating-system screen grab) | Verified | `vela_renderer::capture_texture`, `capture_hdr_texture`, runtime `--screenshot` |
| Shader compilation validated without a GPU | Verified | `crates/vela-renderer/src/shader_validation.rs` |
| Quality presets Low/Medium/High/Ultra/Cinematic plus the legacy alias | Implemented | `GraphicsPreset`; `Balanced` still loads as `Medium` |
| Multisampling | Verified | `SceneRenderer::new(..., sample_count)`; the HDR target is resolved through the sample buffer; the editor runs at 1× |
| GPU timestamp queries | Verified | `crates/vela-renderer/src/timestamps.rs`; 0.74 ms scene pass, 0.05 ms shadow pass at 1280×720 |
| glTF import keeps the material that was authored in the scene when the file has none | Verified | `ImportedPrimitive::material` is optional; the pond water mesh has no material and keeps its authored water material |
| Animation clock with a fine resolution | Verified | the renderer uses a monotonic clock that starts at zero; the wall clock in an `f32` froze every wave |
| A fixed animation time for a reproducible capture | Verified | `SceneRenderer::set_animation_time`, runtime `--animation-time` |
| Foliage wind: the grass and the trees bend with the wind in the vertex shader | Verified | `shaders/wind.wgsl`; a capture at t=0 and t=3 changes 44% of the pixels of the tree line, against 3% with the wind switched off |
| The shadow of a tree follows the wind | Verified | the shadow pass uses the same `wind.wgsl` include as the scene pass |
| The strength of the wind is a project setting | Verified | `RenderSettings::wind_strength`; the editor has a field for it |
| Atmosphere sky: the colour of the sky is computed from the direction of the sun | Verified | `shaders/sky.wgsl` `atmosphere_sky`; the sky, the light and the reflection in the pond share one model |
| Aerial perspective: the distance fog takes the colour of the sky in the direction of the view, and can thin out with the height | Verified | `apply_fog` in `scene.wgsl`; `WorldEnvironment::fog_sky_blend`, `fog_height_falloff`, `fog_base_height` |
| Ray tracing (BLAS/TLAS, queries, RT shadows/reflections/GI) | **Not implemented** | adapter supports experimental features but the device does not enable them |
| IBL, prefiltered env maps, BRDF LUT | Not implemented | — |
| Cascaded shadow maps, SSAO/GTAO, SSR, volumetric fog, DOF, TAA | Not implemented | — |
| Anisotropic filtering, texture streaming | Not implemented | — |
| Wind zones, a wind tree, collision of the branches | Not implemented | the wind is one global direction with one strength |

Architecture details and measured adapter capabilities: `RENDERING_ARCHITECTURE_AUDIT.md`.
