# Emerald Horizons forest — visual iterations

Captures are runtime screenshots (`vela-runtime --benchmark-hidden
--benchmark-frames 3 --screenshot ... --animation-time 5`) copied to
`docs/evidence/emerald-forest/`. Scores are the agent's own judgement out
of 5; independent human review is owed.

| # | Capture | Change | Composition | Lighting | Materials | Atmosphere | Verdict |
|---|---|---|---|---|---|---|---|
| 1 | v1.png | First build: 92 trees, 120 ferns, 260 grass, camera at z=168 eye 4.2 m | 2 | 2 | 2 | 3 | Murky and flat: near-black foreground, canopy blobs floating, no clearing read |
| 2 | v2.png | Camera raised to 6.5 m at z=120; exposure 1.25; fog 0.00035; more trees | 2 | 2.5 | 2 | 2.5 | Still read as blobs over dark ground; camera too far from the stand |
| 3 | v3.png | Camera inside the stand at z=80, eye 2.2 m; spruce heights 12–22 m | 3 | 3 | 2.5 | 3 | Reads as a forest now (trunks frame the view, canopy overhead, depth haze), but sparse and blobby: big empty bright middle, canopy spheres float, dark ground |

## Known defects to fix in iterations 4–5

1. Canopies read as separate floating spheres: overlap the tiers more and
   pull them toward the trunk.
2. The middle of the frame is an empty bright band: add midground trees and
   lower canopies to close the horizon, or lower the camera target.
3. Ground is nearly black: lighten the terrain base and raise ambient
   slightly, add more understory near the camera.
4. Understory is invisible at this distance: cluster ferns/grass around the
   camera and the clearing edge.
5. No water or clearing feature yet; consider a small pond or a shaft of
   light in the clearing.

| 4 | v4.png | Overlapping canopy tiers, wider crowns, brighter ground, pond + stone path + timber cabin in the clearing (1551 -> 1667 entities) | 3 | 3 | 3 | 3.5 | Layered canopy and a real sunlit clearing now read; the cabin is still too small to identify at ~200 m and the ground stays dark |

## After iteration 4

Still owed for the hero bar: a closer focal framing (the cabin needs to read),
ground texture/colour variation, understory density near the camera, and
aerial/ground bookmarks. Independent review is owed.

| 5 | v5.png | Closer camera (z=60, eye 2.6 m), clearing moved to z=-12 r=24, 80/50/28 trees, carved stream channel with 13 water surfaces (terrainDeltas), 8x4.2x6.5 m cabin, brighter exposure/ambient | 3.5 | 3.5 | 3 | 4 | Best read so far: layered trunks and canopy, sunlit opening, dark near frame. Still short of the hero bar: the cabin does not read at this distance, the stream is not obvious from the hero view, and ground detail is thin. |

Iteration 5 camera (scene Main Camera): position [0.0, 19.72, 60.0] (ground 17.12 + 2.6 m), target [18.0, 10.0, -12.0], FOV 55.

Bookmark views requested by the overnight order (3 ground, 2 aerial) are NOT captured yet - the hero was captured and reviewed; the bookmark captures remain the next forest step.

| 6 | v6.png | Clearing/cabin moved to z=20 (about 50 m from the camera), stream re-anchored to the pond, canopy denser | 3.5 | 3.5 | 3 | 4 | Dense layered stand with a bright opening; the cabin STILL does not read as a structure at this distance in the capture, so the focal-point requirement is not met yet. Next: enlarge/move the cabin nearer the path end or frame it against the opening, and verify against the actual capture. |

## Status after iteration 6

The forest reads well as a dense stand; the cabin focal point is not yet readable.
Camera bookmarks (3 ground + 2 aerial) are not captured yet. Independent review
is owed. All captures are runtime screenshots of the real engine (debug build).

## V7 TOTAL REBUILD (2026-12-17) - new baseline, not an iteration

The V6 map was retired per the V7 directive: its scene is archived at
docs/evidence/archive/emerald-horizons-v6-main.velascene (and in git), and
the showcase was regenerated from a clean specification:

- New terrain: seed 20270117, resolution 192, 640 m, Y-scale 140, base
  dark forest soil [0.22,0.24,0.15].
- New stand: 110 spruces, 70 broadleaves, 40 birches on a fresh scatter
  seed; clearing at (0,-10) r 26; camera on the south ridge at (0,~24.7,60).
- New lighting baseline: higher neutral sun [1.0,0.95,0.88] at intensity
  3.2, natural blue-grey sky [0.22,0.42,0.68]/[0.72,0.80,0.86], ambient
  [0.62,0.70,0.74] at 0.50, exposure 1.0, fog [0.70,0.78,0.82] at 0.00045.
  The previous orange cast and over-saturated green are gone from the spec.
- Capture v7.png: natural sky reads through the canopy, layered green
  depth, trunks frame the view. Terrain relief is still weak from this
  camera and the architectural focal point is not readable.

Accepted? NO. This is a baseline. The V7 directive's remaining requirements
(terrain geometry/LOD + real material library, believable tree meshes, a
continuous stream, a detailed lodge, the editor visual redesign) are engine
features, not scene tweaks, and are tracked in docs/TASKS.md / the roadmap.
