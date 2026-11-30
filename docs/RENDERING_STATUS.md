# Rendering status

Status labels: Implemented / Tested / Verified / Not implemented.

| Feature | Status | Evidence |
|---|---|---|
| Cross-platform wgpu 30 renderer, Vulkan/D3D12/GL/Metal policies | Verified | editor + runtime on Vulkan; capability probe |
| Deferred-free forward scene pass, instanced meshes | Verified | forest runtime ~54 FPS |
| Shadow map (single directional light) | Tested | runtime draw-call logs |
| Splatmap terrain blending (4 Unity layers) | Tested | screenshot `nature-forest-fidelity.png` |
| Alpha-cutout foliage, double-sided pipeline | Verified | eight-tree diagnostic |
| Mipmaps, sRGB vs linear data textures | Implemented | renderer.rs |
| HDR Rgba16Float target, bloom, ACES tonemap | Tested (standalone runtime) | `nature-forest-hdr.png` |
| Camera-relative culling, spatial grid, one-time loads | Verified | ~56 FPS at dense forest |
| Ray tracing (BLAS/TLAS, queries, RT shadows/reflections/GI) | **Not implemented** | adapter supports experimental features but device does not enable them |
| IBL, prefiltered env maps, BRDF LUT | Not implemented | — |
| Cascaded shadow maps, SSAO/GTAO, SSR, volumetric fog, DOF, TAA | Not implemented | — |
| Anisotropic filtering, texture streaming | Not implemented | — |
| Quality presets with independent controls | Partially implemented | shadows/resolution/post exist; many controls absent |

Architecture details and measured adapter capabilities: `RENDERING_ARCHITECTURE_AUDIT.md`.
