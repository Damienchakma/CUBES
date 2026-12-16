# Render distance investigation — disappearing objects (P0/P1)

Date: 2026-12-16. Scope: editor + runtime visibility cutoffs in CUBES.
Line numbers below are **pre-fix** unless marked “now” (post-fix). The fix
is config-first: two new `RenderSettings` fields; no far-plane inflation
anywhere except tying the editor orbit camera’s existing hardcoded far
plane to the setting (see §3).

## Verdict

Objects vanished at a short distance because **three different hardcoded
distance cutoffs** were in force, none of them a project setting:

| Host / system | Pre-fix cutoff | Behaviour |
|---|---|---|
| Editor viewport | **160 m** at the default orbit zoom (grows to 420 m only at max zoom 100) | Everything past the reach is culled from the viewport (selected entities excepted). |
| Runtime (opaque objects) | **420 m** hard constant | Objects past 420 m are never submitted; a per-object cliff, not a fade. |
| Vegetation (both hosts) | 420 m cap + gradual thinning inside it | By design; kept. Distant cards thin out instead of ending at a ring. |

The village Presence heads sit ≈276 m (West) and ≈255 m (East) from the
spawn camera, so they were **culled in the editor at default zoom but
visible in the runtime** — exactly the reported editor/runtime
disagreement. The runtime cliff is proven by the captures in §2: whole
village at 200 m, presences gone at 500 m, empty terrain at 900 m.

Not visibility systems (traced and cleared): shadow distance (300 m
default — shadows fade, objects remain), camera far planes (1500 m in the
projects — objects were already culled long before clipping), SSR march
range (28–70 m reflection reach — reflections only), fog (colour blend
only), AO radius (occlusion search only).

## 1. Every distance system, traced

### 1.1 Editor reach — `reach_for_zoom` (the 160 m bug)

- `apps/vela-editor/src/cull.rs:61` `reach_for_zoom(zoom)` interpolated
  160 m (`REACH_AT_DEFAULT_ZOOM`, zoom 10) → 420 m (`MAXIMUM_REACH`,
  zoom 100).
- Default orbit distance is 10 m (`apps/vela-editor/src/state.rs:285`,
  `:1408`), so the **default editor reach was 160 m**.
- Used at `apps/vela-editor/src/app.rs:1570` (`let reach =
  reach_for_zoom(zoom)`), feeding `CullCache::nearby_slots(camera.position,
  reach)` (`app.rs:1585`) and the per-instance `is_visible` test
  (`app.rs:1655`). Selected entities bypass the reach (`app.rs:1616ff`,
  “always drawn”) — which is why a picked object stayed visible while its
  neighbours vanished.
- Secondary cap: the edit-mode orbit camera (`state.editor_camera()`,
  `state.rs:2521ff`) has a hardcoded `far: 500.0, near: 0.05`. Even a
  long reach would have been GPU-clipped at 500 m in edit mode.
- Consequence for the village: from the spawn framing, both Presence
  heads (255–276 m away, bounding radii far smaller than the overshoot)
  fall outside 160 m + radius and are culled in the editor, while the
  runtime (420 m) draws them.

### 1.2 Runtime draw distance (the 420 m cliff)

- `apps/vela-runtime/src/main.rs:2978` `const DRAW_DISTANCE: f32 = 420.0`.
- Grid reach followed it: `grid_cell_radius(DRAW_DISTANCE)` (`main.rs:2674`,
  fn at `:2984`) walked a square of 32 m cells around the camera.
- Per-instance test at `main.rs:2754`: `is_visible(..., max_distance)`
  with `max_distance = DRAW_DISTANCE` for opaque objects (`:2752`) and
  `GRASS_DISTANCE` for grass (`:2750`).
- Terrain entities are always appended separately (`main.rs:2808ff`), so
  past 420 m the world degrades to “terrain only” — the recognisable
  symptom in the 500 m/900 m before-captures.

### 1.3 Vegetation thinning (gradual — kept, now configurable)

- `crates/vela-renderer/src/culling.rs:29` `GRASS_DISTANCE = 420.0`;
  `VEGETATION_FULL_DISTANCE = 24.0` (`:37`); density curve
  `(24/d)^0.85` with a 5% floor (`vegetation_density`, `:51`);
  threshold-stable hash thinning (`keep_vegetation`, `:79`, SplitMix64
  over the entity id). A card kept at 300 m is kept at every nearer
  distance: cards leave the population one by one. No cliff.
- Called from the runtime (`main.rs:2759`) and the editor
  (`app.rs:1666`). The renderer’s `prepare`
  (`crates/vela-renderer/src/renderer.rs:2244`) performs **no culling at
  all** — hosts pass it an already-culled instance list, so there was no
  renderer-side cutoff to thread a parameter through; the two host call
  sites are the whole surface.
- `GRASS_DISTANCE` remains exported as the documented default value;
  hosts now read the cap from settings (§3).

### 1.4 Shadow distance (separate — do not confuse)

- `crates/vela-core/src/project.rs:122` `shadow_distance` (serde default
  300 m, clamp 30–1000 at `:284`); renderer fallback constant
  `SHADOW_DISTANCE = 300.0` (`renderer.rs:39`); consumed as
  `shadow_far = camera.far.min(self.shadow_distance)` (`renderer.rs:2299`),
  split into cascades (`shadow.rs:69`). Village manifest sets 200 m.
- Beyond the reach, surfaces are simply **lit** (shadows fade over the
  last fifth). Objects never disappear because of this setting.

### 1.5 Camera far planes

- Scene cameras: village `far: 1500.0, near: 0.1`
  (`projects/Dark Fantasy Village/scenes/main.velascene:39`; Canyon and
  Coastal Island identical). Renderer `Camera::default()` far 500
  (`crates/vela-renderer/src/camera.rs:27`); component default far 500
  (`crates/vela-scene/src/components.rs:356`).
- Editor orbit camera: far 500 / near 0.05 (§1.1).
- The far plane only ever clipped at 500/1500 m — the 160/420 m culls hit
  long before it. It remains an independent cap after the fix (§5).

### 1.6 SSR march range (reflections only)

- `crates/vela-renderer/src/shaders/scene.wgsl:560`:
  `max_distance = mix(70.0, 28.0, roughness)`, 44 steps (`ssr_march`,
  `:555`). Bounds how far a **reflection ray** marches through the depth
  buffer; misses fall back to sky. Never affects visibility.

### 1.7 Fog and AO radius (visual only)

- Fog: `WorldEnvironment.fog_*` (`crates/vela-scene/src/environment.rs:97ff`;
  village density 0.005), applied as a colour blend in
  `scene.wgsl:819 apply_fog`. It can hide distance visually; it culls
  nothing.
- AO: `ambient_occlusion_radius` (default 1 m, clamp 0.05–100,
  `project.rs:148`) bounds the occlusion search in `ao.wgsl`. Same
  non-culling category.

## 2. Capture evidence (runtime, hidden)

Project: Dark Fantasy Village. Same target `(0,15,-90)` (between the
village and the Presence heads) at camera distances ≈60/200/500/900 m
along the same view ray, scene-camera FOV preserved, `--animation-time 5`.
Command shape (per shot):

```
vela-runtime.exe "projects\Dark Fantasy Village" --benchmark-hidden \
  --benchmark-frames 3 --screenshot dist-<d>.png \
  --camera-position <x,y,z> --camera-target 0,15,-90 --animation-time 5
```

Each run ≤7 s wall including load (120 warm-up + 3 measured frames,
debug build). Full ladder in `%TEMP%\render-distance\{before,after}\`;
the 500 m and 900 m before/after pairs are in `docs/evidence/render-distance/`.

### Before (hardcoded 420 m runtime / 160 m editor)

| Distance | Instances submitted | Frame (avg, 3 measured) | What is visible |
|---|---|---|---|
| 60 m | 156 | 5.14 ms / 194.6 FPS | Tower fills frame; presences behind |
| 200 m | 339 | 6.82 ms / 146.7 FPS | Whole village + both Presence heads |
| 500 m | 154 | 5.53 ms / 180.8 FPS | **Presences and most houses gone**; terrain + a few near-side (southern) houses within 420 m of the camera remain |
| 900 m | 28 | 5.28 ms / 189.5 FPS | **Empty terrain slab only** (terrain is always submitted) |

Instance counts are from the benchmark log (`instances:` line); they show
the cliff is per-object distance, not all-or-nothing: at 500 m the
southern houses (~330 m from that camera) still draw, everything past
420 m does not.

### After (same poses, `view_distance` default 2000 m)

| Distance | Instances submitted | Frame (avg, 3 measured) | What is visible |
|---|---|---|---|
| 60 m | 156 | 5.57 ms / 179.5 FPS | Identical to before (all within either cutoff) |
| 200 m | 338 | 6.75 ms / 148.1 FPS | Identical framing, whole village + presences |
| 500 m | 335 | 6.29 ms / 159.1 FPS | **Village + both presences persist** |
| 900 m | 332 | 5.59 ms / 178.8 FPS | **Village + both presences persist** (small in frame; presences ~1000 m away, inside the scene camera’s 1500 m far plane) |

Perf note: at 900 m the whole village costs 332 instances and the frame
stays ~5.6 ms in the debug build — the added cost of deleting the cliff
is negligible at village scale because the cone + grid cull still bounds
submitted instances. (3 measured frames: indicative only.) No LOD meshes
exist yet, so distant objects draw at full detail to `view_distance`;
on a 114k-entity forest this will matter more — see §5.

### Editor (reasoned, not captured)

The editor has no hidden/screenshot mode to capture cheaply, and the code
path is deterministic: default orbit distance 10 m → pre-fix reach
160 m; Presence heads at 255–276 m from spawn are outside reach + radius
in edit mode unless selected, while the runtime drew them to 420 m. That
is the reported symptom exactly. Post-fix the editor uses the same rule
as the runtime (§3), so no separate editor capture was needed to prove
the mechanism; a visual editor pass remains owed (standing rule).

## 3. Fix (config-first)

### Settings schema — `crates/vela-core/src/project.rs`

| Field | Serde default | Clamp (`validate`) | Meaning |
|---|---|---|---|
| `view_distance` (now `:136`) | 2000.0 | 100–10000 | Opaque-object draw cutoff for editor + runtime; grid reach follows it. Not the far plane, not shadows. |
| `foliage_distance` (now `:147`) | 420.0 | 50–5000 | Far end of the vegetation thinning range (grass still thins gradually inside it). |

Both follow the `shadow_distance` pattern exactly: serde-default
function, `Default` impl, `finite_scale` + clamp in `validate`, so old
manifests load unchanged (pinned by new tests, §4).

**Presets** (`apply_preset`): `view_distance` is deliberately
preset-owned because cull cost grows with the disc area —
Legacy/Low **600 m** (just past the old 420 m cutoff; the grid walk stays
short on weak tiers), Balanced/Medium/High/Ultra/Cinematic **2000 m**.
`foliage_distance` is owned by **no** preset (like `shadow_distance`):
every preset keeps the historical 420 m thinning cap; editing it in the
UI flips the preset to Custom, which is how the far field is extended.
Custom always keeps the stored values for both.

### Editor — `apps/vela-editor/src/{cull.rs,app.rs}`

- `reach_for_zoom` and its four constants are gone. New
  `editor_reach(camera_far, view_distance)` (`cull.rs:50`): the view
  distance capped by the camera far plane, NaN-safe on either side.
  Zoom no longer appears — it only moves the camera.
- `render_instances` (`app.rs:1591`) computes the reach from the
  project’s effective settings; grass cap is now
  `foliage_distance.min(reach)` (`app.rs:1671`) instead of
  `GRASS_DISTANCE.min(reach)`. Selected entities are still always
  drawn, unchanged.
- The orbit camera’s hardcoded 500 m far plane (`state.rs`) would have
  capped the new reach at 500 m in edit mode, so the draw path in
  `app.rs` now raises the edit-mode camera far plane to at least the
  view distance. Play mode keeps the scene camera’s authored far plane,
  which still caps the reach via the same `min()`.

### Runtime — `apps/vela-runtime/src/main.rs`

- `DRAW_DISTANCE` constant deleted. `render_instances` derives
  `draw_distance`/`foliage_distance` from `self.render` through
  `clamped_distance` (`main.rs:2984`, now `:2676`); the grid cell radius
  follows `draw_distance`, so grid and cutoff cannot drift apart.
  Grass: `foliage_distance.min(draw_distance)` (`main.rs:2754`).
- The scene camera’s authored far plane is untouched: in practice the
  runtime reaches `min(scene far, view_distance)` (village: 1500 m).

### UI — `apps/vela-editor/src/ui.rs` (Project graphics section only)

“View distance” (100–10000 m) and “Foliage distance” (50–5000 m)
`DragValue` fields next to “Shadow distance” (`ui.rs:7752`, `:7769`),
same pattern: editing flips the preset to Custom; the section’s
existing restart note covers the runtime picking the values up.

### Depth precision

Both hosts use `Depth24Plus` (`vela-runtime/main.rs:583`,
`vela-editor/app.rs:319`); there is no reversed-Z anywhere (projections
are `rh::proj::directx::*` in `camera.rs:38ff`, depth cleared to 1.0, and
SSR/AO reconstruct world position from that depth). Reversed-Z would
touch the projection, clear value, and both reconstruction paths — not a
trivial or safe single slice, so it was deliberately not done here.
Why the 2000 m default is safe-enough without it: standard perspective
depth concentrates precision near the near plane, which is where
overlapping authored geometry actually competes; at near 0.1 m / far
2000 m (ratio 2×10⁴) a 24-bit buffer keeps centimetre-class precision
through the village-scale ranges that matter, and no z-fighting was
observed in the 500 m/900 m after-captures (scene far 1500 m there).
The risk grows with the ratio: the 10000 m clamp (and the editor’s
0.05 m orbit near plane) is author opt-in territory where distant
coplanar surfaces may shimmer — the clamp exists for huge authored
worlds, not as a recommendation.

## 4. Verification (actual output)

Scoped `cargo fmt --check` on the four touched packages: clean after
formatting one joined line in the runtime (whitespace only; captures
predate it and are unaffected semantically).

`cargo test -p vela-core -p vela-renderer -p vela-runtime -p vela-editor`:

```
core:     30 passed (baseline 27; +3: defaults/clamps/preset table)
editor:  203 passed (baseline ~203; reach test rewritten 1-for-1)
renderer:119 passed (baseline ~119)
runtime:  33 passed (baseline 32; +1 clamped_distance/grid test)
EXIT=0
```

New/updated tests: `a_manifest_without_view_or_foliage_distance_still_loads`,
`view_and_foliage_distances_are_clamped_to_sane_ranges`,
`named_presets_set_view_distance_but_keep_the_foliage_cap` (core),
`the_editor_reach_is_the_view_distance_capped_by_the_camera_far_plane`
(editor, incl. the 2000 m `cell_radius` search-reach case),
`the_draw_and_foliage_distances_are_clamped_before_culling` (runtime).

Clippy `-D warnings`: clean (exit 0) on lib/bin targets for all four
crates, and clean with `--all-targets` for renderer/runtime/editor.
One pre-existing `--all-targets` failure remains in
`crates/vela-core/src/preferences.rs:957` (`field_reassign_with_default`
in a test) — that file is not part of this change (see diff file list);
fixing it was out of scope.

Before/after runtime ladder recaptured after the fix from the same poses
(§2): presences and village persist at 500 m and 900 m; 60 m/200 m
unchanged (156/338 vs 156/339 instances).

## 5. Residual limits

- **No LOD meshes yet.** Everything inside `view_distance` draws at full
  detail. Fine for the village (332 instances whole-scene); on the
  1 km / 114k-entity forest the submitted count inside a 2000 m disc is
  bounded only by the grid + cone cull. The Legacy/Low 600 m preset and
  the foliage cap are the current cost controls; LOD/impostors are the
  real answer later.
- **Scene far plane still caps the runtime** (`min(far, view_distance)`):
  projects authored with far 500 keep clipping at 500 m no matter the
  view distance. Raising a scene camera’s far is now the author’s
  explicit choice, not something this fix does silently.
- **Editor grid walk at 2000 m reach** visits up to 129² hash-map cells
  per frame (`cell_radius(2000) = 64`). The village grid has 57 cells so
  this is invisible there; a forest-scale editor scene may want the
  runtime’s dense-array walk. Follow-up, not a blocker.
- **Foliage still thins from 420 m by design.** “Objects persist to
  2000 m” does not mean grass does: beyond the foliage cap there are no
  cards at all, and inside it they are density-thinned (5% floor). The
  before/after captures are the village, which has no grass-card
  population to compare; the thinning curve itself is unchanged and
  unit-tested.
- Depth precision at extreme settings (§3) and the visual editor pass
  remain owed.
