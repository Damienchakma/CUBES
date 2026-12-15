# Rendering art direction — the artistic renderer

What CUBES renders should look like a finished landscape painting built
from a real scene: atmospheric depth, authored sky, reflective water,
height/slope material banding, dramatic sunset colour. This doc maps
each desire to the capability that exists today (with file references)
and names the gap + next step. Renderer inventory:
`crates/vela-renderer/src/shaders/` — `scene.wgsl` (main pass, fog, water
SSR), `sky.wgsl` (4 sky modes), `post.wgsl` (exposure + threshold bloom +
ACES), `ibl_sky/ibl_convolve/ibl_brdf/octahedral.wgsl` (image-based
lighting from the sky), `ao/ao_blur/ao_common.wgsl` (SSAO),
`shadow.wgsl`, `wind.wgsl` (foliage sway), `overlay.wgsl`, `cube.wgsl`
(cubemap capture), `environment.wgsl`, `globals.wgsl`. CPU path:
`crates/vela-scene/src/offline.rs`.

## 1. Atmospheric perspective

Desired: distance dissolves into sky colour; nearer ridges stay
saturated; valley haze pools below a height.

Exists (real-time): height fog with sky-blend in `apply_fog`
(`scene.wgsl:686-737`): analytic height integral, fog colour mixed with
the sky sampled in the view direction (y clamped −0.02…0.18 so the fog
follows the horizon sky), params from `WorldEnvironment.fog_*`
(`environment.rs:97-107`). Forest tuning (density 0.00085, sky blend
0.35, falloff 0.055) is recorded in `docs/OVERNIGHT_PROGRESS.md`.
Preset densities span 0.0006 (Emerald) → 0.0022 (Misty Mountains).

Exists (CPU): plain exponential mix toward `fog_color` only
(`offline.rs:365-368`) — no height falloff, no sky blend. The Misty/
Emerald distinction largely disappears in CPU proofs.

Gaps/next steps:

- CPU: add height fog (density scaled by exp(−falloff·(y−base))) using
  existing `OfflineRenderJob` fields — the job struct has only
  `fog_color/fog_density` today (`offline.rs:51-52`); extending it is a
  `vela-scene` change the lead must approve (landscape proofs are the
  Render Lab's marketing stills; they must not lie about fog).
- Art rule: fog colour should always be authored near the horizon colour
  (every preset does this); sky-blend 0.35–0.6 for landscapes, ≤0.25
  when the fog colour itself is the mood (night showcase, §6 of the
  dark-fantasy doc).

## 2. Sky and clouds

Desired: Bryce-style dramatic skies — sunset gradients, sun halo,
cloud decks, stars/moon at night (showcase).

Exists (real-time, `sky.wgsl` modes via `environment_params.y`):
Solid 0; Gradient 1 (`sky_gradient`, horizon→top pow-0.55 blend);
Procedural 2 (gradient + value-noise cloud plane `cloud_coverage()`
projected on a plane above camera, mixed toward fixed pale
`(0.9,0.94,1.0)` at 42% × horizon factor); Atmosphere 3
(`atmosphere_sky`: analytic single-scattering Rayleigh+Mie, Kasten-Young
air mass, sun-tinted scattering, clouds lit toward sun via
`atmosphere_params` x/w = coverage/brightness). Sun disc + halo added in
`sky_color` with warm fixed tint `(1.0,0.92,0.76)` scaled by
`sun_disc_intensity`. Water and fog sample the same `sky_dome` (sans
disc), keeping reflections consistent. IBL bakes this sky to cubemap
maps (`ibl_*.wgsl`), intensity via `sky.ibl_intensity`.
Exposure/tonemapping in `post.wgsl`: exposure × (HDR + 12-tap threshold
bloom × intensity) → ACES → sRGB-ish output; scene `ToneMappingMode`
(Linear/Reinhard/Aces) selects the curve.

Honest limits to document in-panel:

- Procedural mode ignores `cloud_coverage`/`cloud_brightness` (those
  feed only Atmosphere, `sky.wgsl:174-182` vs `99-106`); its clouds are
  always pale — never use Procedural for night (see dark-fantasy doc).
- Gradient mode has no clouds at all (good for night, bad for storms).
- Atmosphere ignores authored top/horizon (computed); only bottom
  (ground tint, dimmed ×0.25) is authored (World inspector shows only
  Ground + sliders in this mode, `ui.rs:1919-1955` — correct).
- Sun disc tint is fixed warm white in all modes — a "moon" via low
  `sun_disc_intensity` still reads warm; acceptable, note it.
- No stars, no second light, no time-of-day animation in the sky itself.

Next steps (ordered, cheapest first): (1) preset cards showing each sky;
(2) CPU proof: support Gradient faithfully (it already approximates:
`sky_color` in `offline.rs:176-188` is gradient + pow-180 sun glow — add
Procedural's noise clouds only if a preset needs them in proofs);
(3) stars as a sky-shader feature only when the night showcase needs
them — a hash-based star term in `sky_dome` gated by a new
`SkySettings` field is a scene-format change: lead decision, serde-default
required like `ibl_intensity` was (`environment.rs:411-415` test pattern).

## 3. Reflective water

Desired: lakes/mirrors that reflect sky, terrain and lit windows.

Exists: real-time SSR in `scene.wgsl` (~`415-593`): depth ray-march
against the scene + previous-frame colour history, edge/roughness
confidence fade, sky fallback when samples miss — "the honest limit of
SSR" is in the shader's own comments; a `WaterVolumeComponent` scopes
the body (centre/radius/level) and `MaterialComponent.water` enables the
animated Fresnel/depth-colour shading. CPU: `shade_water`
(`offline.rs:260-270`) mirrors the ray into the (gradient) sky with
Schlick-ish Fresnel — sky only, no reflected terrain (stated in code).

Gaps/next steps: SSR needs reflected content on-screen (say so in the
water section help text); CPU proofs will under-reflect villages
(night showcase: accept sky-mirror, or add one planar reflection bounce
of the terrain silhouette — a `vela-scene` offline enhancement, lead's
call); no underwater fog/scatter beyond depth tint in the main shader.

## 4. Procedural strata / snow materials

Desired: rock strata bands, snow above a height, scree on slopes —
Bryce material-by-height/slope look.

Exists (CPU): `terrain_albedo` (`offline.rs:216-236`): grass
`[0.16,0.34,0.12]` → meadow `[0.30,0.42,0.16]` by local height 0.1–0.55,
rock `[0.36,0.33,0.30]` by slope 0.35–0.75 and near-peak, snow
`[0.92,0.94,0.97]` only `local ≥ 0.9` and low slope. Deterministic and
seed-stable — good proof behaviour.
Exists (real-time): authored PBR incl. 4-layer splat maps
(`components.rs:232-240`); terrain mesh from the same heightfield with
computed normals. No height/slope procedural banding in the real-time
terrain material was found in the read paths — real-time terrain look
depends on assigned material/splat assets.

Gaps/next steps: (1) splat auto-generation from height/slope (Bryce doc
step 5) so real-time matches the CPU banding philosophy; (2) strata =
quantised height bands in the auto-splat generator, not a shader fork;
(3) snowline should follow `mountain_height_m`/scale consistently —
`local` normalisation in `offline.rs:220-222` is the reference formula;
reuse it in the generator so proof and game agree.

## 5. Dramatic sunsets and retro CGI colour

Desired: saturated sunset skies, warm horizon against teal/violet
zenith, filmic rolloff, gentle bloom on sun and practicals.

Exists: Atmosphere mode produces sunsets physically (low sun →
reddened transmittance, Mie halo around sun for haze glow);
`Classic CGI` preset (Gradient, horizon `[0.98,0.82,0.60]`, sun 10,
exposure 1.25) is the authored-graphic route; `Dreamscape`/`Alien Planet`
push saturation further. `post.wgsl` ACES + threshold bloom gives the
filmic finish; `exposure` in presets spans 1.0–1.25.
CPU proof applies its own ACES approximation + gamma 1/2.2
(`offline.rs:372-376`) regardless of `ToneMappingMode` — Linear/
Reinhard scenes will proof differently than they play. Document or fix:
cheapest correct fix is passing tone mode into `OfflineRenderJob`
(lead-owned `vela-scene` change).

Art rules: one warm key (sun) + one cool fill (sky IBL/ambient) maximum;
saturation lives in sky/fog, surfaces stay 10–20% desaturated relative
to sky; bloom threshold must stay above lit-snow values or peaks glow
(check `post.wgsl` defaults at integration; snow `[0.92,0.94,0.97]`
albedo under exposure 1.25 + sun 8–12 can cross it).

## 6. Capability map (one-glance)

| Desire | Real-time | CPU proof | Gap owner |
|---|---|---|---|
| Height fog + sky blend | Yes (`scene.wgsl apply_fog`) | No (exp only) | `vela-scene` offline |
| Physical atmosphere sky | Yes (mode 3) | No (gradient approx) | Accept/document |
| Noise clouds | Yes (modes 2–3) | No | Document; proofs use Gradient presets |
| Water reflection | SSR + sky fallback | Sky mirror only | Document on-screen rule |
| Height/slope materials | Via splat assets | Built-in bands | Auto-splat generator |
| Snow caps | Via assets | Built-in (local ≥ 0.9) | Same generator |
| Bloom/ACES/exposure | Yes (`post.wgsl`) | ACES approx fixed | Pass tone mode to job |
| Props/buildings/particles | Yes | No (terrain only) | Structural; showcase stills = real-time captures |
| Shadows | Shadow pass + AO | 1-bounce horizon march (1.0/0.35) | Accept (stated in `offline.rs`) |

Key consequence for the showcase: the CPU proof can art-direct terrain,
sky gradient, fog and water — it **cannot** art-direct the village,
tower, presence, lanterns or particles. Those stills must come from the
real-time renderer (editor/runtime captures), with CPU proofs used for
terrain/sky studies only. The dark-fantasy doc's shot list assumes this.

## Implementation checklist

- [ ] Extend `OfflineRenderJob` with fog height params + tone mode
      (lead approves `vela-scene` change; serde n/a — runtime struct).
- [ ] CPU `shade_water`: keep sky-mirror; add optional terrain-silhouette
      reflection only if lead schedules it.
- [ ] Splat auto-generator (height/slope/strata/snow) reusing
      `offline.rs:216-236` band formulas; real-time terrain materials
      reference its output.
- [ ] In-panel honesty notes: SSR on-screen rule; CPU proof limits
      (terrain-only, gradient sky, exp fog until fixed).
- [ ] Bloom check: lit snow under Classic CGI exposure — tune threshold
      in `post.wgsl` params, capture before/after.
- [ ] Stars: only via lead-approved `SkySettings` field with serde
      default + round-trip test following the `ibl_intensity` pattern.
- [ ] Preset cards (swatches) in World inspector so sky/fog choices are
      visible before applying (links to Bryce doc step 3).
- [ ] Capture discipline: showcase stills from real-time path; CPU proofs
      labelled "terrain study" in gallery naming.
