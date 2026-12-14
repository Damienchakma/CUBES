# Rendering status

Status labels: Implemented / Tested / Verified / Not implemented.

| Feature | Status | Evidence |
|---|---|---|
| Cross-platform wgpu 30 renderer, Vulkan/D3D12/GL/Metal policies | Verified | editor + runtime on Vulkan; capability probe |
| Deferred-free forward scene pass, instanced meshes | Verified | forest runtime 180 FPS at the 180 FPS target, 8 draw calls |
| Shadow map (single directional light) | Verified | runtime draw-call logs, 4 shadow draw calls, 0.05 ms GPU shadow pass |
| Cascaded shadow map: three maps, split along the view, texel snapping, distance fade | Implemented, unit-tested, GPU-verified | `crates/vela-renderer/src/shadow.rs` (3 cascades, `cascade_splits`, `cascade_projection`, `cascade_reaches`); the forest runs 12 shadow draw calls and 0.09 ms of GPU shadow time; the near texel went from 1.0 m to 0.045 m; the report `reports/csm-validation-2026-12-04.txt` shows no acne (the energy between neighbouring rows did not rise: 7.393 against 7.519), no peter-panning (the reach of a shadow past a bright edge did not grow) and no seam (the change per band of rows is smooth) |
| The split of the cascades is mixed in the logarithm | Implemented, unit-tested | `cascade_splits` in `crates/vela-renderer/src/shadow.rs`; mixing the plain metres pulled the first cascade out to 150.7 m, the logarithm puts it at 19.8 m; `tools/cascade_report.py` repeats the arithmetic on the scene file |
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
| Leaf translucency: the sun that passes through a leaf glows through the back of the foliage | Implemented, GPU-verified | `shaders/scene.wgsl` adds a transmitted term for the swaying (vegetation) surfaces, tinted by the leaf colour and cut off by the shadow visibility; the forest capture against the run before it changes only the left canopy cells (4–9 sRGB units, the sun comes from the left), the sky, the right half and the ground stay 0.0, and the image of the scene without vegetation is the same to the last unit; `reports/leaf-translucency-physics-play-2026-12-04.txt` |
| The shadow of a tree follows the wind | Verified | the shadow pass uses the same `wind.wgsl` include as the scene pass |
| The strength of the wind is a project setting | Verified | `RenderSettings::wind_strength`; the editor has a field for it |
| Atmosphere sky: the colour of the sky is computed from the direction of the sun | Verified | `shaders/sky.wgsl` `atmosphere_sky`; the sky, the light and the reflection in the pond share one model |
| Aerial perspective: the distance fog takes the colour of the sky in the direction of the view, and can thin out with the height | Verified | `apply_fog` in `scene.wgsl`; `WorldEnvironment::fog_sky_blend`, `fog_height_falloff`, `fog_base_height` |
| Ray tracing (BLAS/TLAS, queries, RT shadows/reflections/GI) | **Not implemented — reachable, not started** | the device advertises `VK_KHR_acceleration_structure`, `VK_KHR_ray_query` and `VK_KHR_ray_tracing_pipeline` (290 device extensions), so wgpu's experimental path is reachable on this machine; **no ray-tracing code exists yet**, the engine keeps `ExperimentalFeatures::disabled()`, and every ray-tracing feature stays off until it is written and the user authorises its validation; see `GPU_SAFETY_REPORT.md` §4 and `RENDERING_ROADMAP.md` §4 |
| Image based lighting: the sky cube map, the diffuse irradiance, the prefiltered specular map, the environment BRDF lookup table | Implemented, GPU-verified | `crates/vela-renderer/src/ibl.rs`, `shaders/ibl_sky.wgsl`, `shaders/ibl_convolve.wgsl`, `shaders/ibl_brdf.wgsl`; the CPU replica in `tools/sky_probe.py` reproduces the maps; the four maps were read back from the GPU and match the replica to 0.10 % (sky), 0.29 % (irradiance), 0.61 % (prefiltered) and 0.84 % (BRDF); the report is `reports/ibl-gpu-verification-2026-12-03.txt` |
| The scene shader lights the surfaces with the environment | Implemented, GPU-verified | `shaders/scene.wgsl` reads the irradiance, the prefiltered map and the lookup table; the same report gives the light on the ground, the bark, the grass and a metal; the light that falls on the ground comes from the right directions, which the pixel comparison of `reports/ibl-pixel-sampling-2026-12-03.txt` shows |
| The environment maps are bound with a dynamic offset that stays inside the buffer | Implemented, unit-tested, GPU-verified | `crates/vela-renderer/src/ibl.rs`; the first GPU run rejected the old binding (`offset 64 would overrun the buffer`); the buffers were then sized `(slots-1)*stride + structure_size` while `slots*stride` bytes were written, which the second GPU run reported (`Copy at offset 0 for 384 bytes would end up overrunning the bounds of the Destination buffer of size 352`); both are fixed and four regression tests hold the last slot of every uniform buffer inside it and keep `as_entire_binding` out of the module |
| The directions of the cube map are unit vectors | Implemented, unit-tested, GPU-verified | `shaders/cube.wgsl` `cube_direction` now normalises; before the fix the direction was sqrt(3) times too long at the corners of a face, so the three lighting passes sampled the sky in the wrong directions; two regression tests in `crates/vela-renderer/src/ibl.rs` hold the length of the six faces; the effect on the image is in `reports/ibl-pixel-sampling-2026-12-03.txt` |
| The environment maps can be read back from the GPU | Implemented, unit-tested, GPU-verified | `IblMaps::read_cube_face`, `IblMaps::read_brdf_lut`; the runtime writes them with `--dump-ibl`; the half-float conversion was wrong for the subnormal values (8192 times too large) and is fixed by `half_to_f32_bits`, which has a test |
| The environment light has a strength that can be set in the inspector | Implemented | `SkySettings::ibl_intensity`; the editor has a field for it |
| The environment maps are only rebuilt when the sky changes | Implemented | `ibl::sky_key` hashes the sky and the sun; `crates/vela-renderer/src/ibl.rs` |
| The instance buffer is only written when its bytes change | Implemented, unit-tested | `UploadState` and `hash_bytes` in `crates/vela-renderer/src/renderer.rs`; the renderer wrote the whole visible instance buffer twice per frame, which is 787 instances for the forest |
| The ground below the horizon is not blown out to white | Tested, GPU-verified | the ground is an albedo and is no longer scaled with the strength of the atmosphere; `tools/sky_probe.py`: linear `(0.085, 0.060, 0.057)`, sRGB `(103, 82, 79)` against `(249, 244, 244)` before the fix; the capture of the test project has no pure white and no pure black |
| The lower half of the environment no longer contaminates the irradiance | Tested | the side irradiance is `(0.206, 0.294, 0.372)` against `(0.277, 0.388, 0.523)` upwards; before the fix the side was five times the top |
| The uniforms of the renderer cannot drift between the shader and the code | Implemented | `shaders/globals.wgsl` is shared by every pass; a test compares its fields with the Rust struct |
| Cascaded shadow maps, SSAO/GTAO, SSR, volumetric fog, DOF, TAA | Cascaded shadow maps and screen-space ambient occlusion **done**; the rest not implemented | the report `reports/csm-validation-2026-12-04.txt`; SSR, probe GI, volumetric fog, DOF and TAA are still to do |
| Screen-space ambient occlusion: depth prepass with octahedral normals, cosine-weighted hemisphere search, bilateral smoothing, applied to the ambient and the specular IBL | Implemented, unit-tested, GPU-verified | `crates/vela-renderer/src/ao.rs`, `shaders/ao.wgsl`, `shaders/ao_blur.wgsl`; the map against the exact geometry (`tools/ao_replica.py`): mean difference -0.08 of 255, worst 12.7, 95.6 % within four units; the sky is exactly 255, the floor at the foot of a box is 76.9 units darker than the open floor; the report is `reports/ao-validation-2026-12-04.txt` |
| The search reads the depth of a pixel with the middle of that pixel | Implemented, GPU-verified | `shaders/ao.wgsl` reconstructs the sampled surface from `(pixel + 0.5) / size`; the old form mixed a continuous uv with a rounded pixel's depth, which at a grazing angle moved the surface by metres and darkened every open ground to 221 of 255 |
| The emissive colour of a material reaches the shader in full | Implemented, unit-tested, GPU-verified | `RenderInstance.emissive_color: [f32; 3]` and instance attribute 14; the old form carried only the red channel, so the editor's emissive picker was wrong for green and blue; the glTF-style map term is unchanged |
| Anisotropic filtering, texture streaming | Not implemented | — |
| Wind zones, a wind tree, collision of the branches | Not implemented | the wind is one global direction with one strength |
| The graphics device is watched: a lost device stops the editor and the runtime | Implemented | `GpuContext::is_device_lost`; the callback is registered in `backend.rs`; the editor shows it in the status bar |
| The editor draws at the frame rate of the project instead of as fast as it can | Implemented | `EditorApp::frame_interval`; the event loop waits for the next frame |

Architecture details and measured adapter capabilities: `RENDERING_ARCHITECTURE_AUDIT.md`.


## 2026-12-15 forest + editor fix cycle (supersedes the rows above where they conflict)

| Feature | Status | Evidence |
|---|---|---|
| Vegetation distance thinning shared by editor and runtime | Implemented, unit-tested, **not GPU-verified** | `keep_vegetation`/`vegetation_density` in `crates/vela-renderer/src/culling.rs`; full density to 24 m, `(24/d)^0.85` with 5% floor (30% at 100 m, 9% at 420 m), stable SplitMix64 hash of the entity id; the 96-card cap and 12 m cutoff are deleted in both apps; `reports/forest-and-editor-fix-cycle-2026-12-15.txt` |
| Foliage flicker: coverage-true alpha mips, derivative-softened cutout, alpha-to-coverage on the foliage pipeline, alpha-tested shadow pass | Implemented, unit-tested, **not GPU-verified** | `mip_levels` no longer boosts alpha per level (new coverage test); `scene.wgsl`/`shadow.wgsl` soften the cutout by `fwidth`; the shadow pipeline gained the material group and a discard fragment; the forest manifest is MSAA 4 (the editor still renders at 1 sample straight to the swapchain) |
| Fog: horizon-direction haze colour, analytic height integral, clear-day forest values | Implemented, scene values updated, **not GPU-verified** | the old code sampled the sky towards the camera (zenith washout when looking down); `apply_fog` now integrates density along the ray and samples the clamped horizon; forest density 0.00085, sky blend 0.35, falloff 0.055 |
| Water screen-space reflections against the prepass depth with previous-frame colour | Implemented, **not GPU-verified**; not ray tracing | `ssr_march`/`screen_space_reflection` in `scene.wgsl`; history texture owned by the renderer (`copy_ssr_history`); the procedural canopy reflection is deleted; off-screen reflections fall back to the sky by design |
| Editor Frutiger Aero redesign: aqua identity bar, workspace tabs, tool rail, viewport toolbar | Implemented, compiles, **not visually verified** | `apps/vela-editor/src/design.rs`, `ui.rs`; no editor launch this cycle |

### Authorised GPU validation, 2026-12-15 (runtime only, two runs)

`reports/forest-fix-validation-2026-12-15.txt`. Nature Forest at 1280x720,
120 warm-up + 120 measured frames: 9.20 ms average (108.7 FPS), 1% low
10.16 ms, worst 10.82 ms, CPU 8.39 ms (cull 3.72), GPU scene 4.06 ms, shadow
0.12 ms, 6,550 instances (was 787), 677,984 triangles, MSAA 4x. AO Test is
byte-identical to its 2026-12-04 validated capture. No device-lost or
driver error in either log; read-only `nvidia-smi` before/after stayed at
41-42 C idle on the after readings. Pixel bands confirm the grass
population and the pond reflection source changed and the sky did not;
still captures cannot judge temporal flicker, and the editor redesign was
not part of this authorisation, so those two remain visually unverified.
