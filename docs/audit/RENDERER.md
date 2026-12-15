# CUBES renderer audit — RENDERER

Audit date: 2026-12-15. Scope: `crates/vela-renderer` (9,438 LOC, 16 WGSL
files) and how the editor/runtime drive it. All line refs verified against
source. Companion: CODEBASE.md (claims table), HARDWARE.md (backends).

---

## 1. Architecture: frames, passes, bind groups, formats

### 1.1 One `SceneRenderer`, two very different hosts

`SceneRenderer::new(device, queue, color_format, depth_format, shadow_size,
sample_count)` builds **9 pipelines** once (`renderer.rs:537-1599`):
scene (opaque, back-face cull), cutout/foliage (double-sided, optional A2C),
water (transparent, no depth write), environment/sky, grid, overlay,
shadow (depth-only + alpha-test fragment), AO prepass ×2 (opaque/cutout).
Sample count is normalised to 1/2/4 (`renderer.rs:548-552`).

- **Runtime host** (`apps/vela-runtime/src/main.rs:476-483,871-1003`): scene
  pass targets `HDR_FORMAT = Rgba16Float` (`post.rs:5`), optionally via an
  MSAA HDR intermediate (`post.rs:158-175`), then `PostProcessor` does
  exposure + 8-tap bloom + ACES + gamma to the swapchain. The scene shader is
  told `target_is_hdr` and skips its own tonemap (`renderer.rs:2175-2183` →
  `render_params.x = -1` → `scene.wgsl:300-302,907-908`).
- **Editor host** (`apps/vela-editor/src/app.rs:311-318,700-766`): scene pass
  targets the swapchain format directly (Bgra8Unorm preferred,
  `app.rs:253-268`); the scene shader tonemaps Linear/Reinhard/ACES and applies
  `pow(c, 1/2.2)` gamma itself (`scene.wgsl:297-319,906-911`). **No bloom, no
  post pass in the editor viewport** — what you preview is not what the runtime
  ships when `bloom=true`. Editor MSAA (when `msaaSamples>1`): scene draws to
  an MSAA colour texture + MSAA depth and resolves to the swapchain view
  (`app.rs:732-766`); the egui pass is always 1× (`app.rs:333`).

### 1.2 Per-frame order (both hosts)

1. **`prepare()`** (`renderer.rs:2033-2368`) — CPU-side: batch instances by
   `BatchKey{mesh, maps, double_sided, water}` (`renderer.rs:298-303`), expand
   shadow-caster bounds, build 3 cascades, upload instance buffers (hash-gated,
   §4), write `Globals` uniforms, rebuild IBL if sky key changed
   (`renderer.rs:2329-2339`). **Shadows render here on their own encoder with
   their own `queue.submit`** (`renderer.rs:2870,2940`) — i.e. an extra submit
   and a full pipe drain between shadow and scene passes every frame. This is
   the single ugliest structural cost in the frame (see §7).
2. **AO prepass + search + blur** — only if `ambientOcclusion.enabled`
   (runtime `main.rs:929-934`; editor `app.rs:709-727`, scissored to the
   viewport rect). Prepass draws depth+octahedral normals for all non-water
   batches (`renderer.rs:2379-2472`), using the *same* vertex shader (wind
   included) + derivative cutout. Search: 16 cosine-weighted hemisphere taps
   (`ao.rs:59-64`, `ao.wgsl:66-123`). Blur: bilateral depth-aware
   (`ao_blur.wgsl`). **AO targets are sized to the full surface, single-sample,
   recreated on resize** (`renderer.rs:2479-2539`) — even when the scene is
   MSAA 4×. The prepass pipelines are hardcoded 1× (`renderer.rs:1291,1332`).
3. **Scene pass** (`draw_scene`, `renderer.rs:2692-2765`): environment/sky
   fullscreen first (`:2698-2699`), optional grid (editor edit mode), then
   batches in upload order — **water sorted last** (`renderer.rs:2776-2778`,
   key `(water, mesh_label, maps)`), opaque/cutout/water pipeline picked per
   batch (`:2732-2738`), then overlay lines. No explicit draw-order guarantee
   between transparent particles/motes and water (particles are opaque cubes).
4. **SSR history copy**: runtime copies full HDR target; editor copies the
   viewport rectangle of the swapchain *before* the egui pass so UI never
   reflects (`renderer.rs:2644-2689`; runtime `main.rs:964-969`, editor
   `app.rs:772-777`). One frame of lag, by admission (`renderer.rs:415-421`).
5. **Post** (runtime only): fullscreen triangle, 8-tap bloom at 3-texel steps,
   ACES, gamma (`post.wgsl:40-65`; params `post.rs:206-226`).
6. Editor-only: egui render pass over the resolved swapchain (`app.rs:804-826`).

Timestamps: scene+shadow GPU times via `TIMESTAMP_QUERY` when the device
supports it (`renderer.rs:1591-1595`, `timestamps.rs`); runtime averages them
(`main.rs:1010-1016`). Bench/editor don't consume them the same way — fine.

### 1.3 Bind groups (scene shader)

| Group | Contents | Evidence |
|---|---|---|
| 0 | `Globals` uniform (656 B: 5×mat4 + 21×vec4; layout pinned by test) | `renderer.rs:36-109,3301-3306`; `globals.wgsl` |
| 1 | 10 material bindings: baseColor+samp, normal, ORM, AO, emissive, splat, layer1-3 | `scene.wgsl:38-47`; `renderer.rs:626-727` |
| 2 | 3 CSM depth maps (one array texture, 3 layers) + comparison sampler | `scene.wgsl:48-51`; `renderer.rs:731-772,988-1041` |
| 3 | IBL: irradiance cube, prefilter cube, BRDF LUT, sampler | `scene.wgsl:53-56`; `ibl.rs:373-415` |
| 4 | AO blurred + sampler, **SSR prepass depth + prev-frame colour + sampler** (piggybacked) | `scene.wgsl:58-65`; `ao.rs:284-337,486-518` |

Shadow pass groups: 0 globals, 1 cascade matrix (dynamic offset, 64 B slots),
2 material textures for alpha test (`renderer.rs:811-822`; `shadow.wgsl:31-36`).
AO prepass layout is groups 0–1 only (`renderer.rs:1261-1265`).

### 1.4 Formats summary

HDR `Rgba16Float` (`post.rs:5`); shadow `Depth32Float` ×3 layers
(`renderer.rs:998`); AO depth `Depth32Float`, normals `Rgba8Unorm`, occlusion
`R8Unorm` (`ao.rs:67-73`); IBL cubes `Rgba16Float`, BRDF `Rg16Float`
(`ibl.rs:37-39`); materials `Rgba8UnormSrgb` (colour/emissive) vs `Rgba8Unorm`
(data) (`renderer.rs:2972-2976`); editor/runtime swapchain Bgra8Unorm→Rgba8Unorm
fallback, plain UNORM (no sRGB view — gamma is manual, `post.wgsl:60-64`).

## 2. Materials, lighting, shadows, reflections

**Lighting model:** single directional light + flat ambient + IBL, Cook-Torrance
GGX (`distribution_ggx`/`geometry_schlick`, `scene.wgsl:114-125,806-823`).
`f0 = mix(0.04, baseColor, metallic)` (`scene.wgsl:797`). Specular IBL uses
split-sum with roughness-mip prefilter + BRDF LUT and a Benfica-style specular
occlusion term (`scene.wgsl:856-892`). Emissive = `emissiveFactor × emissiveMap
+ baseColor × emissiveColor` (`scene.wgsl:893-899`) — note the second term is
multiplied by albedo, which is why runtime particles must abuse
`emissive_factor` with a near-black base (CODEBASE.md #3).

**Only one light type renders.** `scene_directional_light` returns the first
Directional entity and skips Point/Spot (`scene_adapter.rs:101-116`); the
shader has exactly one `light_direction/light_color` pair. Point/Spot
components, `range` included, are inert. Any "window glow" must be faked with
emissive materials (Dark Fantasy Village does exactly this: 42 emissive mats,
0 point lights).

**Shadows:** 3-cascade CSM, `Depth32Float` array, log/even-mixed splits
(`shadow.rs:9,69-84`), texel-snapped ortho fit against scene bounds
(`shadow.rs:177-266`), per-cascade caster lists via `cascade_reaches`
(`shadow.rs:273-295`), 5-tap PCF-ish compare with slope-scaled normal bias
(`scene.wgsl:136-199`), cross-cascade blend bands (`scene.wgsl:207-295`),
300 m reach with 20% fade-out (`renderer.rs:34`; `scene.wgsl:289-293`).
Shadow map size from project (256–4096, clamped `renderer.rs:546`), default
1024 in both showcases — at village scale that is coarse; see §7.

**Reflections:** (a) IBL sky reflection for everything (prefiltered cube);
(b) water-only SSR (§1.2.4) for scene geometry, sky fallback otherwise.
SSR limits, bluntly: 44 march steps + 4 refine, 28 m (rough) to 70 m (smooth)
reach (`scene.wgsl:434-438`); confidence fades to 0 at screen edges, with
roughness, and at grazing (`scene.wgsl:527-553`); **dead unless AO is on**
(`renderer.rs:2309-2313`); reads *last frame's* colour, so fast camera moves
smear reflections for a frame. It is a legitimate SSR, not ray tracing —
`docs/RENDERING_STATUS.md:65` says so correctly.

## 3. Sky, fog, water, vegetation, post

**Sky** (`sky.wgsl`): 4 modes — Solid / Gradient / Procedural (gradient +
projected-plane fbm clouds, `sky.wgsl:88-106`) / Atmosphere (analytic
single-scatter Rayleigh+Mie with Kasten-Young air mass, `sky.wgsl:112-184`) —
plus sun disc+halo (`:224-230`). The same `sky_color()` feeds background,
water reflection and fog haze, which is the right idea.
**Dither exists but only in one place:** the background pass adds interleaved
gradient-noise dither in display space (`environment.wgsl:45-79`, amplitude
`1.5/255 × exposure`). The post pass has **no dither** (`post.wgsl:58-64` —
ACES then gamma, done), fog haze sampling has none (`scene.wgsl:720-739`),
and the runtime screenshot path replys tonemap on CPU with none either
(`main.rs:1263-1277`). So the HDR→8-bit runtime path — the shipped look —
banding-mitigates only the sky background pixels. Smooth purple gradients
through fog/post can still band. This directly matches the demo defect.

**Fog:** exponential height fog with analytic along-ray density integral and
horizon-clamped sky-blend colour (`scene.wgsl:689-740`) — the 2026-12-15 fix
is real code, not just a report claim.

**Water:** depth carried in `uv.y` (second UV = metres above bed);
6-wave directional swell + ripple normal perturbation (`scene.wgsl:335-378,
554-606`); Schlick F0=0.02 (`:585-587`); body colour by depth, shoreline foam
noise, GGX sun spec clamped at 6.0 (`:647-649`); alpha from depth 0.36–0.94
(`:669-671`); pipeline is alpha-blended, depth-write off, double-sided
(`renderer.rs:1366-1386`). Water receives shadows (`:652-653`). No refraction,
no reflection of off-screen geometry (SSR/sky only).

**Vegetation:** wind is a vertex-shader bend, `bend = heightFraction²`, global
direction + per-instance phase + slow swell (`wind.wgsl:22-44`), shared
verbatim with the shadow pass (`shadow.wgsl:49-55`) so shadows track — good.
**But classification is by asset filename substring** (`wind.rs:12-25`:
contains "grass" → 0.09 m; "tree/bush/fern" → 0.35 m; else 0). Primitive
scatter trees and all showcase primitives have `asset = None` ⇒ wind 0
(editor `app.rs:1400-1411`, runtime `main.rs:1832-1841`). Leaf translucency
(backlit glow, `scene.wgsl:67-79,824-839`) is gated on `wind > 0` — so it
cannot fire on any primitive foliage either. Splat blending is a hard-coded
Unity convention: `uv = worldXZ/1000 + 0.5`, layer0 = 1−ΣRGB
(`scene.wgsl:786-795`) — fixed 1 km tiling, no per-material scale.

**Post:** exposure × (HDR + bloom) → ACES → gamma (`post.wgsl:58-64`). Bloom
is an 8-tap single-scale blur at offset 3 texels with luminance threshold
(`post.wgsl:24-56`) — cheap, and at 1280×720 it produces a tight halo, not a
soft glow; there is no mip chain, no downsample. Threshold default 1.15
(`project.rs:285-287`); Dark Fantasy Village sets threshold 0.8 / intensity
0.6 (manifest) — emissive windows *should* bloom, but emissive magnitude in
the scene files is ≤ ~1.0 linear × albedo, so most window pixels sit near or
below threshold after ACES… in the editor they don't bloom at all (§1.1).

## 4. GPU resource management

Budgets are hard caps with loud refusal, no eviction (`renderer.rs:364-379`):

- `MAX_UNIQUE_MESHES = 4096`, `MAX_UNIQUE_TEXTURES = 8192`,
  `MAX_TEXTURE_VRAM_BYTES = 2 GiB` (comment: "leaves headroom… on an 8 GB
  card" — calibrated for the dev RTX 3060 Ti, see HARDWARE.md for why this
  number is wrong elsewhere).
- Meshes: `HashMap<MeshKey, MeshGpu>` insert-once (`renderer.rs:1730-1750`);
  terrain variants keyed by (seed,res, island, delta-hash) (`:215-235,1758-1799`),
  refusal falls back to canonical terrain. **Never unloaded.** A sculpt-heavy
  session leaks one mesh variant per distinct delta-hash forever.
- Textures: accounting is `w×h×4 × 4/3` added on upload, **never decremented**
  (`renderer.rs:1880-1905`); `material_bind_groups` likewise only grows
  (`:1953-2020`). There is no unload path anywhere (grep confirms no removal
  from `textures`/`meshes` maps).
- Instance uploads: `UploadState{hash, bytes}` FNV-1a over the whole instance
  byte buffer; write only on change/resize (`renderer.rs:313-354,2767-2807`),
  one state for scene + one per cascade. Overlay lines use the same trick
  (`:1691-1724`). This is why a static camera is nearly free CPU-side — and why
  *any* moving instance (wind instances are fine, they're shader-side; but
  physics/animation writes) re-uploads the full buffer. Buffer growth is
  next-pow2, never shrinks.
- AO/SSR targets: full-surface single-sample textures recreated on resize
  (`renderer.rs:2479-2539`); SSR history sized with AO targets, `ready=false`
  on size change → one frame of sky fallback. IBL maps rebuilt only on sky-key
  change (`ibl.rs:1083-1100`; `renderer.rs:2329-2339`), sizes tiny (sky 64²,
  irradiance 32², prefilter 64²×5 mips, BRDF 128² — `ibl.rs:21-30`).

## 5. Known artefacts from the code (not from vibes)

1. **Flat primitives are flat by construction.** Cube = 6 quads with per-face
   normals (`mesh.rs:47-120`), sphere 16×10, cylinder 16-seg (`mesh.rs:201-282`).
   With no textures (both showcases: 0 textured materials, counted in files),
   a "house" is a flat-shaded box whose only detail is silhouette + AO + shadow.
   Normal mapping exists (`scene.wgsl:745-756`, derivative tangents) but
   nothing in the showcases feeds it.
2. **Banded purple sky.** Gradient mode is `pow(height, 0.55)` mixes of three
   colours (`sky.wgsl:73-81`); the village preset is Gradient with top
   `[0.015,0.02,0.07]` → horizon `[0.16,0.10,0.28]`
   (`environment.rs:338-361`) — a very dark, smooth purple ramp. Background
   dither exists (§3) but fog blends toward `sky_dome` without dither and the
   runtime post adds none, so large smooth areas still quantise visibly at
   8-bit UNORM. The dither amplitude also scales with exposure (`max(x,0.05)`)
   — at dark exposures it is ~10× weaker exactly where banding is worst.
3. **Temporal instability sources, ranked:**
   a. SSR previous-frame sampling — 1-frame lag + edge fade swimming
      (`scene.wgsl:538-551`); camera cuts pop reflections to sky for a frame.
   b. AO per-pixel static noise, 16 samples, bilateral blur only
      (`ao.wgsl:59,66-123`) — no temporal reprojection; fine grain shimmers
      under camera motion, especially at the village's AO radius 2.0 m.
   c. Cascade transitions: splits track the camera each frame; blend bands
      soften but/texel-snapped maps still re-project when crossing snap cells
      (`shadow.rs:232-237`; `scene.wgsl:229-275`).
   d. Alpha cutout: mitigated (coverage mips + `fwidth` softening + A2C when
      MSAA) but at MSAA 1× (both test projects, editor default projects) the
      derivative term is all there is (`scene.wgsl:774-783`).
   e. Vegetation thinning flips individual cards at distance thresholds
      (`culling.rs:79-82`) — gradual by design, still visible motion pop.
   f. Wind phase is absolute-time based (`wind.wgsl:36-40`) — shadows and
      geometry agree because they share the include, but any pause/step of
      `time_seconds` (editor timeline scrubbing) moves trees discontinuously.
4. **Shadow readability at demo scale:** 1024² map over up to 300 m reach
   (`renderer.rs:34`) ⇒ far-cascade texels are metre-scale; near texel is
   fine only within the first split (~20–40 m). Village roofs at 30–80 m sit
   in cascade 2/3 — soft blobs, compounded by the 80%-distance fade.
5. **Editor ≠ runtime look:** no bloom/post in editor (§1.1); editor scene
   shader gamma path vs runtime post ACES path can differ in hue/darkness.
   Judging the demo from the editor viewport is misleading.

## 6. CPU path (`offline.rs`)

`render_landscape` (`crates/vela-scene/src/offline.rs:383-437`): sphere-trace
the heightfield with bracket refinement (`:272-321`), finite-difference
normals (`:161-173`), 1-bounce horizon sun visibility (0.35 floor,
`:192-214`), procedural height/slope albedo (`:216-236`), exponential fog,
sky-mirror water (`:260-270`), ACES-ish + gamma (`:372-376`). Hard limits:
**one terrain, no meshes/props/trees/lights beyond the sun pair, water_level
single plane, pixel budget 64 Mpx / 16,384²** (`:388-393`). It is a landscape
proofer that shares the generator with the GPU path — valuable, honest about
its limits in its own module doc (`offline.rs:1-11`) — and useless for judging
the village composition. CLI `render-land` defaults 1280×720 unthreaded,
row-at-a-time with a cancel flag whose CLI caller never sets it
(`vela-cli/main.rs:169-176`).

## 7. Phased improvement plan

Tied to the competition demo (Dark Fantasy Village: flat primitives, banded
purple sky, invisible window glow/bloom, unreadable shadows). Keep / refactor /
replace per item; justification states the demo defect it fixes.

### Phase 0 — before any competition capture (days, no new systems)
- **Keep + fix (config):** raise village shadow resolution 1024 → 2048 and
  shorten effective shadow reach for the capture camera; emissive windows
  need linear HDR ≫ threshold — raise emissive colour values (they're
  multiplied by dark albedo today, `scene.wgsl:898-899`) so bloom threshold
  0.8 actually fires in the *runtime* path, and judge stills from runtime
  `--screenshot`, never the editor viewport. *Justification: unreadable
  shadows + invisible glow are currently config+path problems, not missing
  features.*
- **Keep + fix (shader, small):** move dither into `post.wgsl` (unconditional,
  ≥1.5/255 in display space, exposure-independent floor) and reuse it for the
  fog-tinted sky pixels; raise background dither floor from
  `max(exposure, 0.05)` to a constant. *Justification: banded purple sky is
  the single most visible demo defect; the fix is ~10 lines where banding
  actually occurs (post), not only where it doesn't (background).*
- **Keep (no change):** CSM/texel snapping, AO pipeline, IBL, fog integral,
  wind-in-shadow. These are sound; don't refactor them under deadline.

### Phase 1 — make the demo look authored (1–2 weeks)
- **Replace (content path, not engine):** give the village real materials —
  a stone/wood albedo+normal set on the primitive meshes (the pipeline already
  consumes base/normal/ORM/occlusion, `scene.wgsl:38-47`) and bevelled/
  subdivided house geometry via glTF instead of raw cubes. *Justification:
  flat-shaded untextured boxes are the "unfinished" tell; the renderer is not
  the blocker, the assets are.* If glTF is too slow to author, add procedural
  detail to the cube/sphere generators (bevel + triplanar-ish value noise in
  shader) as a stopgap — explicitly labelled a stopgap.
- **Refactor (small, targeted):** decouple SSR from the AO toggle — give SSR
  its own depth (the scene depth texture already exists in both hosts) so
  `ao_params.w` no longer silently disables reflections
  (`renderer.rs:2305-2313`). *Justification: a preset that turns off AO
  (Legacy/Low, `project.rs:179-198`) currently also turns off water
  reflections with no UI signal.*
- **Refactor:** classify vegetation wind/translucency by a scene component
  flag (e.g. `ParticleEmitter`-style `sway` field or material flag), not by
  asset-name substring (`wind.rs:12-25`). *Justification: every primitive/
  scatter tree is currently static and non-translucent; the village cannot
  use the feature at all.*

### Phase 2 — structural renderer debt (post-competition)
- **Refactor (highest value):** fold the shadow pass into the frame encoder
  in `prepare`'s callers (runtime/editor submit one encoder). Today
  `render_shadow_maps` does its own submit (`renderer.rs:2940`), forcing a
  drain. Also upload shadow+scene instance buffers from one sorted pass.
  *Justification: measured shadow times are small but the submit+wait is a
  fixed frame tax on every GPU, worst on the Pi (HARDWARE.md).*
- **Replace (post):** single-scale 8-tap bloom → 2-level downsampled bloom
  with soft threshold. *Justification: current bloom is a tight halo; window
  glow needs radius, and the cost driver is full-res taps (`post.wgsl:45-56`).*
- **Replace (resources):** insert-once-forever caches → budgeted caches with
  eviction (meshes/textures/bind-groups), VRAM budget derived from adapter
  limits + device type instead of a constant 2 GiB (`renderer.rs:379`).
  *Justification: sculpting leaks variants by design today; the constant
  budget is actively dangerous on shared-memory hardware.*
- **Keep:** everything in §7 Phase 0/1 "keep" items, the offline proofer,
  timestamp queries, and the hash-gated instance upload. **Delete:**
  `vela-ecs` or wire it in — dead weight in the workspace either way.
