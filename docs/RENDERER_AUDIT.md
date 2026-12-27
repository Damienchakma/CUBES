# Renderer audit (measured against the current tree)

## Architecture
- `crates/vela-renderer`: wgpu 30 backend (`backend.rs`), camera (`camera.rs`),
  culling (`culling.rs`), shadows (`shadow.rs`), IBL (`ibl.rs`), post (`post.rs`),
  terrain streaming (`terrain_stream.rs`), AO (`ao.rs`), wind (`wind.rs`),
  glTF/FBX/OBJ/model loaders, instance batches (`instance_batch.rs`), and the
  main `SceneRenderer` in `renderer.rs` with WGSL shaders in `shaders/`.
- Frame flow: hosts build `Vec<RenderInstance>` with coarse cone/distance
  culling and grid bucketing; `SceneRenderer::prepare` interns materials,
  expands `Instances` batches with per-instance frustum and cascade culling,
  builds 3 shadow cascades, and uploads dirty instance vertex ranges;
  `draw_scene` draws depth prepass, shadow maps, main PBR pass and post.
- Safety limits in `renderer.rs`: `MAX_UNIQUE_MESHES = 4096`,
  `MAX_UNIQUE_TEXTURES = 8192`, `MAX_TEXTURE_VRAM_BYTES` (2 GB).

## What works (verified)
- PBR metallic-roughness with ORM (`G` roughness, `B` metallic), normal maps,
  base-colour/alpha-cutout textures, double-sided cutout batches, terrain splat
  painting, foliage wind and leaf translucency, animated water with depth-based
  blending + SSR + Fresnel, HDRI/gradient/procedural/atmosphere skies, 3-cascade
  directional shadows, point/spot lights, SSAO, ACES/Reinhard/Linear tone
  mapping, bloom, offscreen HDR/RGBA capture.
- Leaf translucency now activates for **both** swaying vegetation and alpha-cutout
  foliage cards (`input.wind > 0 || input.material.w > 0` in `scene.wgsl`), with
  `LEAF_TRANSLUCENCY = 0.55`, sharpness `1.8`.
- HDRI sky mode restores a Mie-like solar halo/disc from the scene's directional
  sun (`environment.wgsl`, `sky.wgsl`), keeping sky, fog and water consistent.

## Known architectural limits
- One directional light; the original Pine Forest's `sun_secondary` is folded
  into ambient colour by the adapter.
- HDRI sky and IBL share one LDR-converted equirectangular texture (the source
  8K EXR is not decoded by `vela-renderer`), so HDR sun radiance is clipped.
- No volumetric fog; scene fog is exponential height fog with sky blend. The
  Pine Forest's separate compositor `fog` view layer is approximated.
- No GPU-driven/compute culling or per-cascade mesh LOD: batch expansion and
  shadow culling run on the CPU (`InstanceBatch` XZ grid + planes).
- Full-fidelity original forest (6.68 B triangles in frame) exceeds bounded
  GPU command stability on the RTX 3060 Ti; `render.instanceDistance` provides
  a documented, configurable draw range without modifying scene data.

## Measured GPU costs (RTX 3060 Ti, 1280×720, bounded 40 m Pine Forest)
| Pass | Time | Triangles |
|---|---|---|
| Scene | 212.8 ms | 523.8 M (75,276 instances) |
| Shadows (3 cascades, 1024 px, 90 m) | 514.0 ms | — |
| Full frame (1 frame) | 892 ms (1.1 FPS) | — |

Unbounded full-fidelity reference: 7.29 B triangles, 300,731 instances,
GPU scene 2,391 ms, shadow 6,771 ms, 1,595 ms average (0.6 FPS).
