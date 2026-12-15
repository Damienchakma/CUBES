# Retro dark fantasy art direction — final showcase (§10)

The piece: an ancient crooked stone-and-timber village at night, a tall
weathered tower, warm amber windows and lanterns against deep
blue-violet night, an enormous looming supernatural presence, electric
violet energy, thick fog, unsettled scale, classic retro CGI feel —
painted matte-painting atmosphere meeting early CGI geometry.
Reference principle (own words): matte paintings dissolved distance in
painted haze and suggested detail; early CGI built bold silhouettes and
punched practical lights. Sources:
https://en.wikipedia.org/wiki/Matte_painting ·
https://en.wikipedia.org/wiki/Bryce_(software)

Everything below uses only what CUBES has: primitives
`Cube/Sphere/Plane/Cylinder/Terrain` (`PrimitiveKind`,
`crates/vela-scene/src/components.rs:189-198`), PBR materials with
emissive (`components.rs:200-265`), directional/point/spot lights
(`components.rs:350-380`), particle emitters (`components.rs:475-522`),
height fog + IBL sky + bloom/ACES real-time renderer, and the CPU proof
renderer for terrain studies (it cannot render buildings — see
`RENDERING_ART_DIRECTION.md` §6; showcase stills are real-time captures).

## 1. Composition rules (both playable slice and cinematic)

- **Scale ladder, always in frame together:** foreground roofline/wall
  (bottom third) → village street with lanterns (middle) → tower
  (upper middle, off-centre right) → presence head/shoulders breaking
  the top edge behind/above the tower. The presence must be cropped by
  the frame in the hero shot; a fully-visible monster reads comic.
- **Warm/cool split:** every warm pixel (windows, lanterns) sits in a
  cool blue-violet field. Warm sources: max ~15% of frame area.
- **Horizon low:** camera at ~1.7 m looking slightly up (tilt +6–10°);
  tower and presence own the sky. Never look down on the village in the
  cinematic (down-look is reserved for the playable-map establishing
  shot, and even there keep camera ≤ 12 m).
- **Fog as the matte painting:** mid-distance roofs dissolve; only
  foreground houses are fully detailed. If everything is sharp, nothing
  looms.
- **Rule-of-thirds anchors:** tower on right third vertical; presence
  eyes on upper-left third intersection; brightest lantern lower-left.

## 2. Geometry budget (primitives only)

Hard constraint: **no cone primitive exists.** Spires/roofs taper by
stacking cylinders of decreasing radius or rotated cube slabs — plan
for the stepped silhouette (it suits retro CGI chunkiness anyway).

| Element | Recipe | Count target |
|---|---|---|
| Terrain | 1× `Terrain` island=false continent slice, seed chosen for a valley bowl, res 96, entity scale ≈ 420×85×420 m (unit sheet scale carries size, `components.rs:170-184`); sculpt a flat village shelf + tower knoll with brush/erosion | 1 entity |
| Presence | Cloak: 3 stacked cylinders r 26→19→13 m, h 18 m each, slight overlaps + lean (rotation Z 2°); shoulders: sphere scaled (34,12,20) m; head: sphere r 8 m sunk into shoulders; hood peak: 2 nested rotated cubes; arms: 2 long cylinders angled down-out, ending in sphere "hands" r 4 m. Total height ≈ 85 m over the tower knoll | ~12 entities, 1 material (near-black blue-violet, rough 0.95) |
| Eyes | 2 small spheres r 0.9 m at head front, emissive violet ×6 (see §3) | 2 |
| Tower | Base cylinder r 7 m h 26 m (stone); mid cylinder r 5.5 m h 14 m; belfry cylinder r 4.2 m h 8 m with 4 emissive slit windows; spire: 3 stacked cylinders r 3.2→2.0→0.9 m; crookedness: rotate belfry 3°, spire stack 5° off-axis; broken parapet cubes around belfry | ~18 entities |
| Village houses (×9) | Body cube (crooked: rotation Z ±2–4°, Y varied); steep roof = 2 rotated cube slabs meeting at ridge; chimney thin cube; timber bands: 2–3 thin dark cubes slightly proud of walls; door dark cube inset; 1–3 windows | ~14 prims/house ≈ 126 |
| Village extras | Well: cylinder + 2 posts + roof slabs; cart: cube + 2 cylinder wheels (rotated 90°); fences: thin cubes along street; dead trees: cylinder trunk + 2–3 branch cylinders (no foliage) ×4 | ~30 |
| Props/scatter | Rocks via `scatter_rocks_on_selected_terrain` (grey, desaturated); graveyard slabs near tower (rotated thin cubes, some sunk) | scatter count 24–40 |
| Lantern posts (×6) | Post cylinder h 3.2 m; cross-arm cube; lantern cube 0.35 m emissive amber; cap cube | ~24 |

Totals: ≈ 220 static entities + particles/lights. Well inside the
Emerald Horizons envelope (78,820 tris at 0.77 ms after the grid fix,
`OVERNIGHT_PROGRESS.md`) — primitive scenes are cheap; the budget risk
is lights (§4), not triangles. Build one hero house + tower + presence
as prefabs (`collect_subtree` / Make Prefab exists) and instance
variants with rotation/scale/material tweaks rather than hand-placing
9 unique houses.

Crookedness recipe (applies everywhere): never place a wall at exactly
0°/90° — ±1.5–4° Y jitter, ±1–3° Z lean, roofs asymmetric (one slab 5°
steeper). Timber = dark brown-black thin cubes proud of stone walls;
stone = blue-grey cubes/cylinders, roughness 0.9, slight metallic 0.
Weathering = darker material variant on lower wall cubes + a few
rotated "patch" cubes in a second stone tone. No textures required;
flat primitive colour blocking *is* the retro CGI read.

## 3. Materials and emissives (exact values to author)

`MaterialComponent` fields: `base_color[4]`, `metallic`, `roughness`,
`emissive[3]`, `emissive_factor[3]` (`components.rs:203-222`). The
renderer multiplies emissive by factor and `post.wgsl` blooms above
threshold — emissive_factor is the brightness dial; keep base windows
dim so bloom comes from the factor, not albedo.

| Surface | base_color (linear) | rough | emissive × factor |
|---|---|---|---|
| Stone wall | [0.16,0.17,0.22,1] | 0.92 | — |
| Stone dark (weathered) | [0.09,0.10,0.14,1] | 0.95 | — |
| Timber | [0.10,0.07,0.05,1] | 0.88 | — |
| Roof slate | [0.07,0.08,0.13,1] | 0.85 | — |
| Presence cloak | [0.030,0.028,0.070,1] | 0.97 | faint violet rim only via lights |
| Window amber (lit) | [0.20,0.10,0.02,1] | 0.4 | emissive [1.0,0.52,0.16] × factor 2.6 |
| Window amber (dim) | same | 0.4 | × 1.4 (vary per house — uneven is unsettling) |
| Lantern glass | [0.25,0.14,0.03,1] | 0.3 | [1.0,0.62,0.22] × 3.2 |
| Presence eyes | [0.05,0.02,0.10,1] | 0.2 | [0.55,0.20,1.0] × 6.0 (violet, blooms hard) |
| Energy cracks/arcs | thin cubes on tower/knoll | 0.2 | [0.62,0.30,1.0] × 4.0 |
| Ground terrain mat | dark desaturated green-brown (real-time via material; CPU proof banding will differ — accept) | 0.95 | — |

Electric violet energy, buildable: (a) emissive crack cubes zig-zagging
up the tower and knoll rocks; (b) 2–3 `ParticleEmitterComponent`s on the
knoll/tower top: colour [0.55,0.25,1.0], rate 60/s, lifetime 0.7 s,
speed 3.5 m/s, spread 1.0, gravity_scale −0.6 (rising sparks), size
0.14 m (`components.rs:479-506` defaults are amber motes — override all);
(c) one violet Point light at the tower top pulsing via Lua/script or
animation intensity if the lead confirms light-intensity animation;
(d) a violet Spot from the presence's hand position aimed at the tower
roof for the hero shot only (toggle by shot, not by scene).

## 4. Lights (budget: ≤ 10 dynamic)

`LightComponent { light_type, color, intensity, range, cast_shadow }`
(Directional/Point/Spot). Suggested rig:

- Moon dir-light: colour [0.45,0.52,0.85], intensity 0.55, cast_shadow
  true, from behind-left of tower (rim) — this is also the sky's sun
  (keep `sun_disc_intensity` low so its disc reads as a dim moon).
- Presence rim Spot (violet [0.35,0.18,0.75], intensity 2.2, wide cone
  from upper-left behind presence) — separates silhouette from sky.
- 6 lantern Points: [1.0,0.62,0.25], intensity 1.6, range 9 m, no
  shadows. **Every other window/lantern is emissive-only fakery** —
  this is the perf rule; retro CGI did the same trick.
- Tower-top violet Point (§3c) intensity 2.0 range 30 m.
- Hero-shot key Spot on tower windows (optional, shot-only).

Ambient/IBL from the night preset (§6) must stay low or the fog field
washes out: `ibl_intensity 0.25`, ambient_intensity 0.35.

## 5. Fog, particles, atmosphere

- Fog preset values in §6 (density 0.005, height falloff 0.08): valley
  pooling below ~2 m, tower top and presence head punching out — the
  unsettled-scale trick. Playable slice may need density 0.0035 for
  navigation readability; cinematic uses the full 0.005 (two presets
  or a shot-only tweak — lead's call, document which file ships).
- Ground mist particles: 2 large-spread, slow, long-life emitters at
  village edge, colour pale violet [0.30,0.26,0.48], rate 8/s,
  lifetime 6 s, speed 0.6, size 1.8 m, gravity 0 — soft drifting motes
  that read as mist puffs at capture size. (Particles are small motes
  by design; do not promise volumetric fog sprites.)
- Lantern sparks: amber emitters at 3 hero lanterns, rate 12/s,
  lifetime 0.9 s, speed 1.2, gravity −0.4, size 0.05.
- Energy motes: §3b.

## 6. Proposed "Retro Dark Fantasy" environment preset (exact values)

There is currently **no** such preset in `artistic_presets()`
(`environment.rs:184-331` — Emerald Horizons, Misty Mountains, Oceanic
World, Classic CGI, Dreamscape, Alien Planet). Proposed new entry,
drop-in shaped like the existing ones (`preset_sky` arg order:
mode, top, horizon, bottom, sun, clouds, strength, mie, cloud_brightness,
ibl; `preset_env`: sky, ambient, ambient_intensity, exposure, fog_color,
fog_density, fog_sky_blend, fog_height_falloff):

```rust
(
    "Retro Dark Fantasy",
    preset_env(
        preset_sky(
            SkyMode::Gradient,          // authored night; no pale procedural clouds
            [0.015, 0.020, 0.070],      // top: deep blue-violet zenith
            [0.160, 0.100, 0.280],      // horizon: violet glow band
            [0.020, 0.015, 0.040],      // bottom: near-black ground haze
            2.5,                        // sun_disc_intensity: dim moon disc (warm-tinted by shader — known limit)
            0.65,                       // cloud_coverage: unused by Gradient; kept for mode-switch safety
            8.0,                        // atmosphere_strength: unused by Gradient
            0.85,                       // mie_asymmetry: unused by Gradient
            0.35,                       // cloud_brightness: unused by Gradient
            0.25,                       // ibl_intensity: faint sky light only
        ),
        [0.18, 0.16, 0.32],             // ambient_color: violet-blue fill
        0.35,                           // ambient_intensity
        0.90,                           // exposure (ACES): windows carry the brights
        [0.130, 0.100, 0.240],          // fog_color: authored violet (blend < 1 keeps it violet, not sky-blue)
        0.005,                          // fog_density: thick — ~60% fogged at 150 m
        0.55,                           // fog_sky_blend
        0.08,                           // fog_height_falloff: pools in the valley
    ),
),
```

Caveats the lead must handle:

- `preset_env` hard-codes `fog_base_height: 0.0` (`environment.rs:179`).
  For mist pooling above the village floor, either accept base 0 (terrain
  base) or post-set the field: build the tuple, then mutate
  `fog_base_height = 2.0` before pushing — recommend the small helper
  change inside `artistic_presets()`, with the existing round-trip test
  (`environment.rs:470-508`) automatically covering it (it asserts
  finiteness, distinctness and serde round-trip for every preset).
- Gradient mode ignores the atmosphere/cloud args (listed above so a
  future mode switch doesn't silently change mood). If the lead prefers
  Atmosphere mode for IBL consistency, expect the sky to compute from
  the moon light direction and lose the authored violet horizon — test
  both, pick by capture, record the choice.
- CPU proof of this preset: gradient sky + exp fog only (no height
  falloff/sky blend) — terrain studies only; hero stills from real-time.
- World inspector fog slider range 0…0.1 and falloff 0…0.2
  (`ui.rs:2031-2051`) already cover these values; no UI change needed to
  apply/tweak, preset card (§Bryce doc) will surface it.

## 7. Shot list

Playable slice framing (in-editor cameras, `CameraComponent`
Fixed/FirstPerson, vfov 60 default `components.rs:325`):

- **P1 — Village entrance (spawn):** eye 1.7 m at street mouth, vfov 62,
  looking up-street: lanterns both sides, tower right-third, presence
  head cropped top-centre. This is the first-read frame.
- **P2 — Tower knoll look-back:** from knoll path, village below in fog,
  presence shoulder framing left edge. Teaches scale by contrast.
- **P3 — Graveyard/tower base:** low 1.2 m, energy cracks leading line
  up the tower; violet point light pools on stones.

Cinematic stills (real-time capture, vfov ~40 for compression):

- **C1 Hero:** camera (−38, 6, 62) → target tower mid; presence fills
  top edge, eyes upper-left third; fog density 0.005; lantern points on.
- **C2 Rooftop snake:** along foreground roofline diagonal, tower
  behind, one hero lantern lower-left foreground (bloom halo).
- **C3 Presence reveal:** low angle from village square (0,2,18) up at
  presence hand + violet spot on tower roof; village windows tiny below.
- **C4 Aerial matte:** 60 m up, 35 mm-feel (vfov 38), village island in
  fog sea, tower+presence breaking the top of the fog layer — the
  "painted backdrop" shot; also the CPU-proof-adjacent composition.
- **C5 Energy detail:** close on tower belfry slits + violet cracks +
  rising sparks, presence silhouette blurred by fog behind (no DOF —
  fog does the softening, that's the point).

Acceptance per shot: warm area ≤ ~15%, presence cropped or fog-cut in
C1/C3, tower readable in all, no sky-blue fog (violet authored fog
winning over sky blend), windows bloom without blowing to white
(eyeball at exposure 0.9; if clipped, lower emissive_factor, not exposure).

## 8. Build order for workers

1. Lead adds the §6 preset + test pass (`cargo test -p vela-scene
   artistic_presets` pattern exists at `environment.rs:470`).
2. Terrain: continent slice, res 96, sculpt shelf/knoll, erosion pass.
3. Presence + tower prefabs; hero house prefab ×9 variants; lanterns.
4. Lights per §4 (≤10); emissives per §3; particles per §5.
5. Scatter rocks + graveyard; dead trees.
6. Wire P1–P3 cameras; walk the street in Play; then C1–C5 captures.
7. CPU terrain proof for the record (labelled terrain study); real-time
   captures for the gallery. Keep the Nature Forest provenance rule:
   100% CUBES-generated primitives only, no imported assets (per
   `OVERNIGHT_PROGRESS.md` provenance audit).

## Implementation checklist

- [ ] Lead adds "Retro Dark Fantasy" preset with §6 values (decide
      `fog_base_height` 0 vs 2.0 and Gradient vs Atmosphere by capture).
- [ ] Terrain scene: continent slice res 96, sculpted shelf + knoll;
      verify in CPU proof (terrain study) and real-time.
- [ ] Presence prefab (~12 prims, 85 m) + eye spheres; tower prefab
      (~18 prims, crooked stacked cylinders — no cone primitive).
- [ ] 9 house variants from 1 hero prefab (crook ±2–4°, timber bands,
      emissive windows varied 1.4–2.6×).
- [ ] Light rig ≤ 10 dynamics (§4); all non-hero windows emissive-only.
- [ ] Particles: energy motes (violet), lantern sparks (amber), mist
      motes (pale violet) with §3/§5 values.
- [ ] Playable cameras P1–P3 placed; street walkable at fog 0.0035–0.005.
- [ ] Cinematic captures C1–C5; check warm ≤15%, presence cropped,
      violet fog reads violet, no clipped windows.
- [ ] Gallery: real-time stills + labelled CPU terrain study; no
      imported/provenance-unclear assets in the project.
- [ ] If light pulsing/animation is needed for energy, lead confirms
      whether Lua or AnimationComponent drives intensity — not assumed.
