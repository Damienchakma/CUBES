# Tropical Jungle - implementation audit

What CUBES already supports, what the jungle uses, and what is missing.

## Reused engine systems (no rewrite needed)

| Need | System | State |
|---|---|---|
| Terrain | Region/chunked terrain, `world_template_common.make_spec` | Used (560 m, res 192, non-island) |
| Terrain material | Splat layers + slope/height painting (`terrain_paint`) | Used |
| Foliage | Alpha-cutout cards, wind sway, cutout in the offline tracer | Used (3,556 textured materials sampled, 0 ignored) |
| Trees / plants | Scene entities of primitives, grouped per plant | Used |
| Instancing / LOD | Asset-mesh keys, LOD selection, impostors | Available; the jungle is primitive-based for now |
| Lighting | Directional sun with shadows, HDRI/atmosphere sky | Used (atmosphere sky, warm sun) |
| Atmosphere | Height fog, fog color/density | Used (humid haze) |
| Verification | CPU offline scene renderer (`vela render-scene`) | Used each iteration |
| Scene IO | JSON scene, streaming reader, binary container | Scene saved as JSON |

## Missing functionality found

- **Canopy density**: the procedural crowns are individual cards; a real
  canopy needs layered frond tiers with larger crowns and many more
  cards. Tracked as the main visual gap.
- **Vines**: no liana system; the current segments read as floating sticks
  against the sky. Needs attachment to trunks/canopy.
- **Tropical CC0 models**: Poly Haven's catalog is thin for tropical
  plants (only `anthurium_botany_01` fits; `fern_02` already ships).
  Procedural content and individually verified OpenGameArt assets are the
  available routes.

## Verified CPU-side this checkpoint

```
determinism check: PASS (two builds, equal canonical hashes)
vela inspect-project: Scene 'Tropical Jungle' contains 5297 entities
render-scene: 320x180, 196,872 triangles, 3,556 textured materials, 0 ignored
```

The renderer quality, the editor workflow and RTX 3060 Ti performance are
**UNVERIFIED** while GPU permission is suspended.
