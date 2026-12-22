# Tropical Jungle - performance plan

Target: comfortable frame rates on the RTX 3060 Ti at High, with weaker
hardware still usable. GPU permission is suspended, so nothing below is
measured on hardware yet.

## Current cost profile (CPU-side evidence)

- 196,872 triangles rendered in the latest offline capture (320x180).
- 5,297 entities, 3,556 textured material samples (the foliage cards share
  four generated textures).
- The offline render takes ~7 s at 320x180 - cheap compared to the forest
  (5.9 M triangles), because primitives and four small cutout textures
  dominate.

## Budgets and tactics (to measure when GPU returns)

- Keep alpha-cutout overdraw in check: large overlapping cards are the
  expensive part of foliage. Prefer slightly smaller, more numerous cards
  only where it improves the silhouette.
- Use LOD/impostors for distant palms and broadleaf trees (renderer
  supports both).
- Cap shadow casters: fronds and understory cards do not cast shadows
  (already the case for most).
- Instance repeated cards by texture and mesh key (the renderer batches
  by asset key).

## Measurement plan

1. CPU: keep offline renders bounded (320x180, 1-4 spp).
2. GPU (when permitted): `--benchmark-hidden` frame times at High/Medium/
   Low on the RTX 3060 Ti, recording average and 1% low, no driver or
   clock changes.
3. Compare against the 60 FPS target and record results in this file.

No FPS figure is claimed until it is measured.
