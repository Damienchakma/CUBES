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
