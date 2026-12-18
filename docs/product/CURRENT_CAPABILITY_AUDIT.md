# CUBES current capability audit — lead architect (read-only)

Audit date: 2026-12-16. Tree: `main` @ `9793ee1d278023dd13eab5a5860bd09227ac02bb`
("evidence: Jan 3 slide deck"). The requesting prompt's `028d112` is stale:
64 commits are dated 2026-12-15..16 in `git log`. Working tree was clean
except an untracked `projects/Dark Fantasy Village/.vela/` directory. No build
was run for this audit (per task constraints); "verified" below means code
path exists in the current tree **and** is backed by unit tests appropriate
to the subsystem **and**, for anything visible, by a dated capture/log in
`docs/evidence/gpu-pass-2026-12-16/` or an in-repo GPU report. Claims in
`docs/STATUS.md` (baseline 2026-11-28) and `docs/ENGINE_STATUS.md` §0
(2026-12-03) were treated as historical, not current — both contradict the
code in places (see row J1).

Sources read: `docs/audit/{CODEBASE,RENDERER,HARDWARE}.md` (2026-12-15),
`docs/TASKS.md`, `docs/PROGRESS.md` (tail), `docs/evidence/gpu-pass-2026-12-16/FINDINGS.md`,
`docs/ENGINE_STATUS.md`, `docs/RENDERING_STATUS.md`, `docs/STATUS.md`,
then source spot-checks per row (`rg`, targeted reads). **Concurrent-edit
caveat:** during this audit another session left uncommitted edits in
`apps/vela-editor/src/{app.rs,cull.rs,ui.rs}`,
`apps/vela-runtime/src/main.rs`, `crates/vela-core/src/project.rs`, and
`crates/vela-renderer/src/culling.rs` (in-flight `view_distance` /
`foliage_distance` work). Line numbers below cite the tree as first read;
lines after the insertion points in those six files may have shifted by
tens of lines. Diff themes were re-checked and no classification changes.
Test counts were
counted, not quoted: **661 `#[test]` attributes** in `crates/ apps/
benchmarks/` (Python regex count, 2026-12-16) — versus 431 claimed
2026-12-15 and 163 in the Nov-28 STATUS baseline. Pass/fail was **not**
re-run by this audit; green-suite statements are the repo's own
TASKS/PROGRESS records.

## Classes (exactly one per row)

1. **Fully implemented + verified** — end-to-end in current tree, tested,
   and seen working (live capture/log, or thorough unit tests for CPU math).
2. **Implemented not integrated** — real code/tests, but not wired into the
   editor/runtime/CLI/showcase path a user touches.
3. **Partial** — works within limits the docs underplay, or implemented and
   unit-tested but never visually/live verified.
4. **Prototype** — exists to prove an idea; not a usable feature.
5. **Planned** — designed/scheduled, not built.
6. **Broken** — contradicted by current code or fails as claimed.
7. **Missing** — absent; no code path.

A button, a serialized field, or a shader branch nobody can reach from the
UI does not count as a feature.

## Summary counts (140 rows)

| Class | Count |
|---|---:|
| 1 Fully implemented + verified | 66 |
| 2 Implemented not integrated | 3 |
| 3 Partial | 32 |
| 4 Prototype | 1 |
| 5 Planned | 2 |
| 6 Broken | 1 |
| 7 Missing | 35 |
| **Total** | **140** |

Per section: A 8 · B 26 · C 28 · D 12 · E 12 · F 10 · G 15 · H 8 · I 20 · J 1.

---

## A. Architecture and scene data (8 rows: 1×4, 2×1, 3×1, 7×2)

| ID | Capability | Class | Evidence | Limit / note |
|---|---|---|---|---|
| A1 | Workspace crate layering (core/input bottom, scene above, features, apps; no cycles) | 1 | `Cargo.toml:3-37`; per-crate deps traced in `docs/audit/CODEBASE.md` §1 | Editor depends on everything (by design); `vela-scene` (data) is depended on by renderer and MCP |
| A2 | `vela-ecs` generational ECS (`World`, `Entity`) | 2 | `crates/vela-ecs/src/lib.rs:10,49`; member only at `Cargo.toml:6`, absent from `[workspace.dependencies]` `Cargo.toml:27-37`; `rg vela-ecs crates apps benchmarks` hits only its own `Cargo.toml:2` | **Zero dependents. Dead code shipped in the workspace** (2 tests test nothing used) |
| A3 | Scene-data model: 11-kind closed `Component` enum, `Arc<EntityRecord>`, hierarchy/reparent, change tracking | 1 | `crates/vela-scene/src/components.rs:6-18,64-76`; `scene.rs` hierarchy/COW/changes tests (18 tests in file) | Closed enum: a 12th kind breaks every matcher (see A6) |
| A4 | Prefabs (collect subtree, save, instantiate) | 3 | `crates/vela-scene/src/prefab.rs:23,74`; editor/MCP paths in CODEBASE §6 #4 | **Baked copies** (`prefab.rs:6` admits no link back): no source-edit propagation, no overrides |
| A5 | Nested scenes / scene instances / transitions | 7 | Editor and MCP load exactly the manifest main scene (`apps/vela-editor/src/state.rs:3277-3281`, `crates/vela-mcp/src/server.rs:71-77`); `rg "load_scene\|nested scene"` over crates/apps: no hits | One scene per project, full stop |
| A6 | Custom/scriptable component types | 7 | `components.rs:54` rejects unknown component types; kind set fixed at 11 (`components.rs:6-18`) | No user-defined components; gameplay extensibility is Lua-over-component-JSON only |
| A7 | Input core: action map, canonical keys, conflict detection, radial deadzones, keyboard/mouse/gamepad state | 1 | `crates/vela-input/src/lib.rs:346,668,794-885`; 11 tests | Physical gamepad never exercised (see I20) |
| A8 | Asset identity/classification/copy (SHA-256 uid, kind by extension, project copy) | 1 | `crates/vela-assets/src/lib.rs:82-86,134-140`; `filesystem.rs` tests | Import is a copy, not a conversion; no async load/watch (see I6) |

## B. Realtime renderer (26 rows: 1×16, 3×6, 7×4)

| ID | Capability | Class | Evidence | Limit / note |
|---|---|---|---|---|
| B1 | PBR shading: Cook-Torrance GGX, Schlick geometry, metallic/roughness factors | 1 | `crates/vela-renderer/src/shaders/scene.wgsl:178-247,938-955` | — |
| B2 | Texture slots: base colour, ORM, occlusion, emissive (factors × maps) | 1 | `components.rs:208-222`; `scene.wgsl:893-895`; village scene counted: **220 of 304 materials textured**, textures visible `docs/evidence/gpu-pass-2026-12-16/FINDINGS.md:15-17` | Other 4 projects still 0 textured (appendix) |
| B3 | Normal mapping (derivative tangents, no vertex tangents) | 3 | `scene.wgsl:45,875-885`; offline mirror tested | **Normal green-channel orientation visual check still owed** (`docs/TASKS.md:43`); procedural normal sets never isolated in a capture |
| B4 | IBL: irradiance cube + prefiltered specular + BRDF LUT, rebuilt on sky-key change | 1 | `crates/vela-renderer/src/ibl.rs:355-518`; GPU replica match 0.10–0.84% `docs/RENDERING_STATUS.md:35-39` | Sky-only IBL; no probes/HDRI files |
| B5 | Directional light + 3-cascade CSM (log splits, texel snapping, blend bands) | 1 | `shadow.rs:69,177,324-411`; `docs/RENDERING_STATUS.md:10` CSM validation report | One directional light only, by design |
| B6 | Point lights: nearest-12 combined budget, Globals-packed, inverse-square | 1 | `scene_adapter.rs:41,137-179,332`; `globals.wgsl:93`; village counted: 9 point + 1 directional; lantern pools read in `FINDINGS.md:42-52` | **No point shadows** (light leak through walls accepted v1) |
| B7 | Spot lights: cone schema (`spotInnerCos/OuterCos`), combined 12-budget, WGSL cone | 3 | `scene_adapter.rs:380-450,706-844` tests; `globals.wgsl:104`; inspector keys `properties.rs:402,409` | **Never visually verified; 0 spot lights in any of the 5 projects** (counted) |
| B8 | Per-project shadow distance + resolution (setter honoured editor+runtime) | 1 | `crates/vela-core/src/project.rs:121-122,284-296`; village manifest `shadowDistance 200`, `shadowResolution 2048` (`projects/Dark Fantasy Village/project.vela.json:20-21`) | Far-cascade texels still metre-scale at 200–300 m |
| B9 | SSAO: depth+octahedral-normal prepass, 16 hemisphere taps, bilateral blur | 1 | `ao.rs:64,218-579`; replica mean diff −0.08/255 `RENDERING_STATUS.md:47`; AO byte-identical Dec-15 run `:68-78` | Static per-pixel noise, no temporal accumulation (shimmer risk, unjudged in motion) |
| B10 | SSR water reflections (44-step march vs prepass depth, previous-frame colour) | 3 | `scene.wgsl:555,639-694`; AO-decoupled depth-only prepass landed Dec-15 (`renderer.rs:3777`, TASKS 2.4) | **Visual AO-off check still owed**; 28–70 m reach, 1-frame lag, off-screen = sky |
| B11 | Bloom (threshold + intensity, 8-tap single-scale) in runtime post | 1 | `post.rs`/`post.wgsl` (audit RENDERER §3.5); village emissives raised above threshold and glow in `FINDINGS.md:15-17,42-52` | Single-scale tight halo, no mip chain — works, looks cheap |
| B12 | HDR target (`Rgba16Float`) + exposure/ACES/gamma post in runtime | 1 | Runtime host trace CODEBASE §5; every Dec-16 runtime capture | — |
| B13 | Editor HDR/post parity | 3 | `apps/vela-editor/src/app.rs:137-151,335-359,951-1007`; GPU A/B + capture `editor-parity-after.png` (commit `f288220`) | **Only when project `bloom=true`**; bloom-off projects keep the direct shader-tonemap path, so editor ≠ runtime grade there by construction |
| B14 | Exponential height fog, analytic along-ray integral, horizon sky blend | 1 | `scene.wgsl:819-867`; fog/atmosphere reads in all Dec-16 captures | Bright/daytime presets still wash out (templates v2+, `FINDINGS.md:57-69`) |
| B15 | Sky modes: Solid / Gradient / Procedural (fbm clouds) / Atmosphere (Rayleigh+Mie) + sun | 1 | `sky.wgsl` (audit RENDERER §3); `RENDERING_STATUS.md:32` atmosphere verified | — |
| B16 | Display-space dither (post pass, exposure-independent floor) | 1 | `post.wgsl:73-76`; `environment.wgsl:69-77`; "sky gradient smooth (no obvious banding)" `FINDINGS.md:11,17` | CPU screenshot tonemap path has no dither (audit RENDERER §3) |
| B17 | Water surface: wave swell, Fresnel, depth colour/alpha, foam, sun spec, receives shadows | 3 | `scene.wgsl:684-804`; Coastal/Emerald captures `FINDINGS.md:57-67` | **No refraction, no off-screen reflection** (SSR/sky only); depth is carried in `uv.y` convention |
| B18 | Particles presentation | 3 | Sim real: `particles.rs:76,134-138` cap 4096/emitter; rendering = instanced emissive **cubes** (`apps/vela-runtime/src/main.rs:2770-2787`) | No sprites/textures/soft edges/deep-write control; "glowing cubes" is the look |
| B19 | Instanced mesh rendering, batched by mesh/material/water key | 1 | `renderer.rs:2728` instanced draws; Emerald 78,820 tris / village 279 instances draw metrics `FINDINGS.md:7,14` | Upload hash-gated (good); any moving instance re-uploads whole buffer |
| B20 | CPU culling: view-cone + max-distance + spatial grid (editor and runtime share rules) | 1 | `culling.rs:90-108`; runtime dense grid `apps/vela-runtime/src/main.rs:344-351,2286-2300`; editor cull cache | Cone test, not true frustum planes — over-draws at screen edges; wide entities bypass grid |
| B21 | Mesh/geometry LOD (screen-size dependent geometry swaps) | 7 | No LOD selection anywhere; only density thinning (B22) and distance cull. Terrain resolution fixed per recipe (`terrain.rs:50`) | A 1 km forest-class scene has no geometry falloff strategy |
| B22 | Vegetation distance thinning (stable per-id hash, `(24/d)^0.85`, 5% floor, 420 m cap) | 1 | `culling.rs:29-82`; shared editor+runtime call sites (`app.rs:1666`, runtime `main.rs:2759`) | Gradual card pop-in is by design; visible in motion (unjudged) |
| B23 | MSAA 1×/2×/4× in editor and runtime | 1 | `app.rs:178-184,323-348,493-501`; village manifest `msaaSamples: 4` (`project.vela.json:18`) with editor captures `editor-village-fixed.png` | `RENDERING_STATUS.md:23` still claims editor 1× — stale (see J1) |
| B24 | Anisotropic filtering, texture streaming, GPU texture compression (KTX2/Basis) | 7 | `rg -i "anisotrop\|streaming\|ktx2"` in renderer: no implementation hits; `RENDERING_STATUS.md:50` | KTX2 classified (`vela-assets/src/lib.rs:82`) but undecodable |
| B25 | GPU resource eviction/unload (meshes, textures, bind groups) | 7 | Insert-once-forever caches; refusals at caps `renderer.rs:473,2093-2095`; `rg "meshes.remove\|textures.remove\|evict\|unload"` in `renderer.rs`: no hits | Sculpt session leaks one terrain variant per delta-hash; 2 GiB budget is a constant (see I17) |
| B26 | Internal render scale / dynamic resolution | 7 | Fields exist and validate (`project.rs:104,274-275`) but are **disabled in UI as "Reserved"** (`ui.rs:7935-7952`); no consumer in apps/renderer (`rg` hits only the UI fields) | Honest placeholder; honestly labelled, still not a feature |

## C. Editor (28 rows: 1×16, 3×8, 4×1, 5×1, 7×2)

| ID | Capability | Class | Evidence | Limit / note |
|---|---|---|---|---|
| C1 | Single 52pt app bar + 4 workspaces (Studio/World Lab/Render Lab/Game Studio) + 120-icon SVG set | 1 | Captures `editor-{gamestudio,worldlab,renderlab}.png` `FINDINGS.md:71-77`; 120/120 icons commit `9bad133` (TASKS 1.7) | Icon legibility pass still owed on a few glyphs (TASKS 1.7) |
| C2 | Floating windows: movable/resizable/closable (×, labelled Cancel, Esc stack), persisted point geometry clamped to screen | 1 | `ui.rs:6737-6865` (`floating_window`, `store_window_geometry`); `preferences.rs:172,276`; settings/welcome captures | Modals never record geometry (by spec) |
| C3 | Fixed docks with resizable splitters, persisted widths/tabs | 1 | `FixedDockLayout` `preferences.rs:111,153`; panel max/min logic `ui.rs:1530-1537` | Fixed only — see C4 |
| C4 | Detachable/floating docks (true docking, undock to second monitor) | 5 | `egui_dock` pin deferred in `docs/TASKS.md:20` (interface freeze note); CODEBASE §2: panels are egui `Panel`, "not floatable/detachable" | Planned post-competition at earliest |
| C5 | Reset Layout recovery (clears geometry + docks only, confirm modal) | 1 | `CommandId::ResetLayout` `commands.rs:108`; needed because persisted old layout hides the outliner (`FINDINGS.md:89-91`) | Recovery exists; the trap that needs it is undiscoverable UI (see gap 9) |
| C6 | Outliner grouping: Group by name-prefix / by type, Ungroup, one undo checkpoint | 1 | `state.rs:4862,5043`; tests `state.rs:6889-7055`; village houses grouped under scale-free roots (commit `7e9b2c9`, 298 entities) | Drop-between insertion line deferred (TASKS 1.9) |
| C7 | Persisted outliner expansion per project (`expandedByProject`), pruned | 1 | `preferences.rs:278,406`; `state.rs:4789-4846` | — |
| C8 | Inspector typed property registry (descriptor-driven filter/sections/revert) | 1 | `properties.rs:168,176,1928-1951` exhaustiveness tests; `editor-inspector-camera.png` | — |
| C9 | Inspector §6.3 rebuild: slider+numeric rows, light colour/range/spot cosines, material emissive/water/cutout/sway/terrain-paint, camera near/far, script/audio sections | 1 | Commit `028d112`; keys/setters `properties.rs:785-798,951-986,1284-1391`; live capture `FINDINGS.md:78-80` | Spot sliders landed in code (contra TASKS 2.11 "owed"); visual cone check separate (B7) |
| C10 | Inspector §6.3 deferred fields: splat/layer texture pickers, audio play-on-start field, full World-tab group rebuild | 7 | Explicit deferred list `docs/TASKS.md:32` (task 1.14); `properties.rs:2026` comment admits splat rows absent | Can't author splat (D5/D6) or audio autostart from the inspector |
| C11 | Asset browser (Files dock): directory tree, filter, Rescan, import by typed path, Open | 3 | `ui.rs:5255-5301` | **No thumbnails/preview for assets, import is a text-path field** (`ui.rs:5263`); file-drop into viewport works (G2) but the browser itself is a list |
| C12 | Command palette (Ctrl/Cmd+K) over central registry: stable string ids, categories, enable predicates, shortcut-conflict tests | 1 | `commands.rs:13-128` (58 `CommandId`s), palette capture `editor-palette.png` `FINDINGS.md:83-84` | — |
| C13 | First-run tour: 8 steps, predicate-gated Next, skip/resume via Help, persisted completion | 3 | `state.rs:110-195,2319-2460`, tests `state.rs:9144+`; **live-driven only through step 4 of 8** (commit `6a37eeb`); steps 5–8 unit-tested only | Human beginner session still owed (task 5.2) |
| C14 | Beginner-mode consumption (labelled rail, collapsed advanced sections, World guide line, quiet empty state) | 3 | Commit `31ba8b8` (TASKS 1.13); internal walkthrough `docs/evidence/BEGINNER_WALKTHROUGH.md` | Walkthrough is internal, **not a real-beginner verification** (labelled as such) |
| C15 | DPI scaling: `pixels_per_point = window scale × clamp(project × user uiScale)` every frame | 1 | `app.rs:391,725-727,1953-1959`, test `app.rs:2129-2132` | Verified on the dev display class only |
| C16 | Small-window responsive layout: measured app-bar fit (tiered degradation) + §2.2 dock breakpoints without mutating persisted widths | 3 | `ui.rs:808-819` `app_bar_fit`, `:1361` `effective_dock_layout`, tests `ui.rs:9832-9889`; fixed + lead-verified at 1100×650 (`editor-small-fixed.png`, commit `e426764`) | **Residual known bug**: resize-transition frames can record oversize panel widths (`docs/TASKS.md:37`); <640pt minimal mode never live-driven |
| C17 | Viewport picking: empty-click deselects (click, not drag; not after gizmo) | 1 | `state.rs:2590-2597` (None → clear); `ui.rs:6514-6519` target rule + tests `ui.rs:9787-9788`; manual pass `docs/STATUS.md:46-52` | — |
| C18 | Viewport picking modifiers: Ctrl/Cmd toggle, Shift extend | 1 | `state.rs:2599-2622` `pick_entity_with_modifiers` | Tree has its own range logic (separate path, tested) |
| C19 | Esc-to-deselect in edit mode | 7 | `rg Escape apps/vela-editor/src`: edit-mode Esc is consumed by rename/palette/modal/window stack (`ui.rs:1895,6999-7008,8656`); the only other hit releases the play mouse (`app.rs:579`). No `clear_selection` on Esc anywhere | Pressing Esc with a selection and no window open does nothing to the selection |
| C20 | Gizmo priority: gizmo drag (and sculpt stroke) suppress click-pick on release | 1 | `ui.rs:6221-6263` press order + `gizmo_was_active` suppression; `ui.rs:6453-6482` handle proximity | Sculpt is tried *before* gizmo on terrain (`ui.rs:6224-6227`) — correct but surprising |
| C21 | Locked/hidden rules: hidden or locked entities unpickable; locked protected from inspector/gizmo edits | 1 | `state.rs:2630-2632` skip `!visible \|\| locked`; locked-edit protection test `state.rs:7320-7359` | Lock/visibility flags themselves stay editable (by design) |
| C22 | Transform gizmos W/E/R (move/rotate/scale, multi-selection) | 3 | Commands `commands.rs:100-102`; drag math + tests `state.rs:7270-7744`; live move verified historically (`STATUS.md:48-50`) | Rotate/scale not live-verified on the Dec-16 tree |
| C23 | Terrain sculpt tools in editor: plain=raise, Shift=lower, Alt=smooth; erode command | 3 | `ui.rs:6209-6225`; `state.rs:3583-3618,3831-3874,3736-3753` | **Brush radius (0.12) and per-frame amount are hardcoded** (`state.rs:3859-3868`, `ui.rs:6216`); no brush settings UI, no visual verification capture of a sculpt stroke |
| C24 | Animation timeline UI: clip add/remove/select, play/pause, playhead scrub, add/delete keys | 3 | `ui.rs:5731-5791,5895-5975`; state tests `state.rs:6522-6550` | Scrub-only ruler (`ui.rs:5968-5975`); **no keyframe dragging, no curve editing** observed in the panel code |
| C25 | Editor Play mode: physics + scripts + audio + particles + animation + demo character | 3 | Binds at `state.rs:2212-2237,2790,2846`; steps `2902,2989,3081,3096-3118`; bind/drop test `state.rs:6289` | Editor passes **camera** position as the script "player" feed (`state.rs:2911-2920`); only the runtime sets a real player position (`main.rs:1633`). Full playthrough never recorded from editor |
| C26 | Undo/redo (whole-scene checkpoint per action/stroke/batch, 64-deep) | 1 | `commands.rs:84-85`; per-stroke checkpoint `state.rs:3596`; sculpt/scatter/group tests | Clone cost is mitigated by `Arc` records, not free; stacks are session-only (I5) |
| C27 | Settings window: draft/Apply/Cancel, Appearance, Input Map, AI & Automation (env-name-only secrets, trust/enable) | 1 | `ui.rs:7105+`; captures `editor-settings.png`, `editor-settings-ai.png` (`FINDINGS.md:84-87`) | — |
| C28 | "Debugger" dock | 4 | `ui.rs:5518-5563`: error/problem counts + Run/Check script buttons over diagnostic lists | **It is an error-count panel.** No breakpoints, stepping, watches, or stack traces — the name oversells it |

## D. Terrain and vegetation (12 rows: 1×3, 2×1, 3×3, 7×5)

| ID | Capability | Class | Evidence | Limit / note |
|---|---|---|---|---|
| D1 | Deterministic terrain generator (seeded value noise + ridged term, island falloff, seed/resolution/size/height recipe) | 1 | `terrain.rs:13-64,117-140`; determinism tests `terrain.rs:419-448`; all 5 project templates load/render (`FINDINGS.md:57-69`) | Recipe replays identically everywhere — a genuine strength |
| D2 | Brush math: raised-cosine raise/lower, neighbour-blend smooth, persisted `terrainDeltas` | 1 | `terrain.rs:265,306`; tests `terrain.rs:533-577`; deltas wired into mesh gen + renderer variants (CODEBASE §6 #1) | Editor exposure is C23 (hardcoded size) |
| D3 | Thermal erosion passes over deltas (editor command + MCP ≤64 passes) | 1 | `terrain.rs:360`; test `terrain.rs:582-601` (peak softens, material lands downhill, flat untouched); `state.rs:3736-3753`; MCP `server.rs:208-219` | Data-plane verified by test; no before/after visual capture exists |
| D4 | Terrain paint bands (height/slope smoothstep: valley/meadow/rock/snow) in realtime shader, mirroring offline albedo | 3 | `components.rs:245-258` `terrain_paint`; `crates/vela-renderer/src/terrain_paint.rs` (10 tests); flagged on Emerald (5) + village moor (1) | **Snowline multiplier is a known v1 limit** (bright authored peaks tint instead of whitening, TASKS 3.2); visual check owed |
| D5 | Splatmap compositing in realtime shader (`splat_texture` R/G/B layers over implicit layer0) | 2 | `scene.wgsl:916-919` (fixed `worldXZ/1000 + 0.5` convention); upload + instance flag wired (`renderer.rs:2349`, runtime `main.rs:1989-1994`, editor `app.rs:1744-1750`) | **Not integrated**: no inspector rows (`properties.rs:2026`), no paint tool, 0 uses in all 5 projects (counted), offline snapshot explicitly does not sample splat (`snapshot.rs:430-432,838-893`) |
| D6 | Layer painting authoring (paint splat weights/layers onto terrain in editor) | 7 | No paint tool in editor state/ui (sculpt is height-only, C23); no layer-texture fields in inspector (C10) | The 4-layer Unity-style terrain workflow does not exist |
| D7 | Splines (roads, rivers, paths as engine curves) | 7 | `rg -i "spline" crates apps`: zero implementation hits; canyon river is 38 generator-authored plane segments with poke-through audited in metres (commit `600d038`) | Rivers/roads are baked segment soup from Python generators, terrain humps still spot through (`FINDINGS.md` canyon notes) |
| D8 | Biomes | 7 | `rg -i "biome" crates apps`: zero hits; "templates" are generator presets + environment presets | No biome rules, masks, or per-biome scatter/paint rules |
| D9 | Terrain chunking / streaming / seamless multi-tile terrain | 7 | Single-sheet model, resolution clamped 2–512 (`terrain.rs:50`); Emerald manually places 5 sheets that visibly float with edges (`FINDINGS.md:58-60`) | Large worlds = hand-overlapped sheets; no tile streaming exists |
| D10 | Terrain LOD / clipmaps / geomorphing | 7 | Fixed-resolution mesh per recipe; only vegetation thinning (B22) scales with distance | See B21 |
| D11 | Deterministic scatter (trees/rocks placements, seed-shared editor/MCP/runtime) | 3 | `terrain.rs:195-243` caps 2000; editor caps trees 1000 (`state.rs:3647`), rocks 2000 (`state.rs:3528`); MCP caps match (`server.rs:184,242`) | **Placements sample generated heights only** (`terrain.rs:204`) — ignores sculpt deltas, so scatter on sculpted terrain floats/buries; trees are 2 primitives (trunk+canopy sphere), rocks squashed spheres (`state.rs:3622-3627`) |
| D12 | Vegetation sway + leaf translucency at runtime | 3 | Material `sway` flag first, filename heuristic fallback (`wind.rs:42-55`, adapter `scene_adapter.rs:437-445`); translucency gated on wind reaching shader (`scene.wgsl:946,972-974`) | Code complete and unit-tested both directions (`wind.rs:124-195`); **visual check owed** (canopy shear on solid spheres flagged in TASKS 2.5) |

## E. Physics, character, animation (12 rows: 1×3, 3×2, 7×7)

| ID | Capability | Class | Evidence | Limit / note |
|---|---|---|---|---|
| E1 | Rigid-body solver: box/sphere/capsule, fixed-step accumulator, impulse+friction+restitution, sleeping, layers/masks, triggers with events, raycast, overlap query, grid broadphase | 1 | `crates/vela-physics/src/body.rs:19-36,65-134`; `lib.rs:629,680,777`; trigger/raycast/sleep tests `lib.rs:1005-1194`; 36 physics tests total | CPU-side math verified by test suite; this is a real solver, not the old `y=-1` floor clamp |
| E2 | Scene bridge: bind/step/write-back in **world** space via `Scene::world_transform` (parented bodies) | 1 | `scene_bridge.rs:106-196`; parented/nested/rotated tests `scene_bridge.rs:490-830`; village grouped houses adopted with world transforms matching flat layout to 3.6e-6 (TASKS 3.6) | Scaled parents do **not** resize colliders (documented in bridge; generators stay scale-free) |
| E3 | Capsule character resolver (horizontal push-out) | 3 | `lib.rs:680-706` + tests `1142-1194`; used by runtime every substep (`main.rs:992`) | **Static bodies only, horizontal only** by its own docstring: no step-up, slope resolution, or dynamic-body interaction |
| E4 | Runtime character controller (gravity, jump buffer, coyote, ground snap; terrain-height grounding from effective heightfield) | 3 | `character.rs:25-45,194-311`; runtime wiring `main.rs:948-1000` with effective-heightfield sampler `main.rs:272-286`; live walk verified (`FINDINGS.md:95-101`) | **Full objective chain never driven start→finish** (`FINDINGS.md:102-103`); feel/tuning unverified |
| E5 | Ragdoll | 7 | `rg -i ragdoll crates apps`: zero hits | Absent (requires joints + skinning, both missing) |
| E6 | Joints/constraints (hinge, spring, breakable…) | 7 | `rg -i "joint\|constraint" crates/vela-physics/src`: zero hits (exit 1) | Absent |
| E7 | Transform animation: clips/tracks/keyframes, Position/Rotation/Scale, Step/Linear/Smooth, Loop/PingPong/Once, sampler + player | 1 | `animation.rs:19-26,54-62,346-390`; 14 tests in file; runtime advances it (`main.rs:2106`), editor timeline previews it (`state.rs:5414-5446`) | Transform-only by design — see E8–E12 for everything it is not |
| E8 | Animation blending, state machines, events, root motion | 7 | `animation.rs:200-241`: exactly one `active` clip index plays; no blend/state/event types in the module | One clip at a time, hard switches |
| E9 | Skeletal skinning (joints/weights) | 7 | Vertex is position/normal/uv only (`mesh.rs:5-9`); `gltf.rs:79` "Skins … are still not imported" | No skinned mesh can render, period |
| E10 | IK (two-bone, FABRIK, aim…) | 7 | `rg -i "inverse kinemat\|\\bik\\b"` over scene/renderer: no implementation | Absent |
| E11 | glTF skeletal animation import/playback | 7 | `gltf.rs:79` "animations are still not imported" | Imported characters are static baked primitives |
| E12 | Morph targets / blend shapes | 7 | `gltf.rs:79` "morph targets … not imported" | Absent |

## F. Scripting and audio (10 rows: 1×4, 3×4, 7×2)

| ID | Capability | Class | Evidence | Limit / note |
|---|---|---|---|---|
| F1 | Lua 5.4 sandbox: per-script isolated states, `io`/`os` never loaded, instruction + memory budgets, `load`/`print` removed | 1 | `lib.rs:88` sandbox, `420` API install; escape/runaway/isolation tests `lib.rs:1010-1103` (49 scripting tests) | — |
| F2 | Lua API surface: `vela.entity/time/delta`, `get/set` component JSON, `transform/set_transform/move`, `input`, `key_pressed`, `log`, `set_visible`, `destroy`, `play_sound`, `camera_position`, `player_position`, `entity_position`, `set_objective_text`, `set_hint_text`, `set_light_intensity`, `set_emissive` | 3 | Binding table `crates/vela-scripting/src/lib.rs:29-49`; village objective chain compile-tested (TASKS 4.1) | No timers/signals/physics queries/resource handles; chain end-to-end unplayed (E4) |
| F3 | Scripting in editor Play (bind on Play, step with inputs+elapsed, events → log/audio) | 3 | `state.rs:2846-2895,2902-2970`; bind/step/drop tests `state.rs:6358-6376` | Player feed is the editor camera, not a character (C25) — scripts behave differently in editor vs runtime |
| F4 | Scripting in runtime (bound entities only, `on_start`/`on_update`, per-entity dispatch) | 1 | `main.rs:3051` loader; live: HUD objective banner renders, Lua motes fire at 60 FPS (`FINDINGS.md:95-101`, PROGRESS gameplay entry) | — |
| F5 | WAV decode: PCM 8/16/32 + IEEE float32, mono/stereo, linear resample to device rate | 1 | `vela-audio/src/lib.rs:9,60-178`; decode tests in 8-test suite | Whole clips held in RAM (no streaming, F10) |
| F6 | Stereo mixer + spatial gain/pan + looping voices (CPU math) | 1 | `lib.rs:211-250` spatial, `:284-459` mixer, loop wrap `:439`; tests `lib.rs:777-784` (loops+clamps), `:792-810` (pan law) | Math verified; audibility is F7 |
| F7 | Audible output through a real device (editor Play + runtime) | 3 | cpal F32/I16/U16 out with silent fallback `lib.rs:464-548` (warn at `:533,541`); tests drive the **silent** path (`lib.rs:830-855`) | **Audibility has never been verified.** Docs concede it (`ENGINE_STATUS.md:89`); Dec-16 gameplay entry still lists "audio (audible check by user)" owed (`FINDINGS.md:127`) |
| F8 | Village ambient audio assets wired: looping wind `AudioSource`, bell one-shot via `play_sound` | 3 | Assets on disk: `wind_loop.wav` (1,675,844 B), `bell_chime.wav` in `projects/Dark Fantasy Village/assets/audio/`; looping source generated at `tools/make_dark_fantasy.py:1286-1287`; loop path in mixer (F6) | **Loop-click and audibility verification owed** (TASKS 4.2) |
| F9 | MP3/OGG/FLAC decode | 7 | Extensions classify as Audio (`vela-assets/src/lib.rs:84`, `filesystem.rs:333`) but the only decoder is `decode_wav` (`lib.rs:60`) | Dropping an .ogg imports a file that can never play |
| F10 | Audio streaming, buses, mixer UI | 7 | `ENGINE_STATUS.md:97` still accurate; no bus/strip types in `vela-audio` (single `Mixer`, `lib.rs:284`) | One flat stereo mix, whole-clip RAM |

## G. Import/export, MCP, CLI, Intent Layer (15 rows: 1×8, 3×4, 7×3)

| ID | Capability | Class | Evidence | Limit / note |
|---|---|---|---|---|
| G1 | glTF/GLB static import: node transforms baked, per-primitive PBR material (base/normal/ORM/occlusion/emissive maps decoded) | 3 | `gltf.rs:15-32,75-81,130+`; 4 tests in `gltf.rs` | **Depth is static-only** (E9/E11/E12) and **unproven on the current tree**: counted **0 asset meshes in all 5 projects** (appendix); no Dec-16 capture renders an imported model |
| G2 | Editor drop/import of models incl. `.gltf` sidecars | 3 | `state.rs:5837-5899` per-file drop loop; only `glb/gltf` become scene instances (`state.rs:5861-5883`) | Single-file copy: external `.bin`/texture sidecars are not auto-imported; physical Explorer drag never reached winit in tests (`STATUS.md:120`) |
| G3 | OBJ/FBX renderable import | 7 | Classified as Model (`filesystem.rs:332`) then refused with "only glTF/GLB models can be scene instances yet" (`state.rs:5878-5882`); no parser in tree | The two most common amateur formats are dead ends |
| G4 | Raster texture import PNG/JPEG/WebP with sRGB-vs-linear roles + mipmaps | 1 | `Cargo.toml:50` image features png/jpeg/webp; village 16 textures / 21.3 MiB in capture (`FINDINGS.md:14`) | — |
| G5 | KTX2/HDR/Basis texture import | 7 | KTX2 classified (`lib.rs:82`) with no decoder; HDR is only an internal target format (`post.rs`) | — |
| G6 | Model export (write glTF/OBJ/FBX) | 7 | No exporter in crates/apps; CLI `export` is a project copy (G7) | One-way pipeline |
| G7 | CLI project export: validated copy + sibling runtime + `export-report.json`, refuses output inside project | 3 | `main.rs:44-51,974-997` (`sibling_runtime` = exe beside `cubes`), `1035+` impl, tests `1245-1287` | **Sibling-runtime trap**: whatever `vela-runtime.exe` happens to sit next to the CLI is shipped; vintage mismatch already bit once (stale CLI failing DFV load, PROGRESS packaging entry). The submission zip (I7) bypasses this entirely |
| G8 | MCP server: 16 tools (hardware/project/entities/assets read + create/scatter/erode/prefab/preset/generate/intent writes) | 1 | `server.rs:119-316` tool list, handlers `:326+`; stdio lifecycle test `crates/vela-mcp/tests/stdio.rs`; AI benchmark 10/10 twice, byte-identical (TASKS 5.1) | Mutations load/save the scene file per call; no editor-history integration |
| G9 | MCP resources (`vela://hardware`, `vela://status`, `vela://schema/project`, `cubes://agent-guide`) + `build-scene` prompt | 1 | `server.rs:850-889,906-936` | — |
| G10 | MCP sandbox: project canonical path under workspace root, assets confined to `assets/`, 64 KiB read cap | 1 | `server.rs:23-24,47-64,422-424` | Sandbox is real; editor-side trust gating is separate (G11) |
| G11 | Editor MCP client sessions (stdio config, trust/enable, status dot, env-name-only secrets) | 3 | `crates/vela-mcp/src/client.rs`; settings capture `editor-settings-ai.png` (`FINDINGS.md:84-87`); lifecycle integration test (Nov baseline, `STATUS.md:36`) | **No live external-server session recorded on the Dec-16 tree** — settings surface verified, session behaviour inherited |
| G12 | Intent Layer semantic ops shared by MCP+CLI: `create_world`, `place_village`, `set_mood` | 1 | `crates/vela-scene/src/intent.rs` (11 tests); MCP `server.rs:754-827`; CLI flags `main.rs:106-169`; executed in AI benchmark (G8) | `place_village` output is grouped primitives — quality is content-limited, op itself verified |
| G13 | Dry-run for every mutating MCP tool and intent CLI op (clone preview, no save) | 1 | `server.rs:466-499` pattern per tool (also 512,576,622,659,718,779,807,823); CLI `--dry-run` `main.rs:124,146,167`; benchmark dry-run tasks pass (TASKS 5.1) | — |
| G14 | Agent guide single-source (`docs/AGENT_GUIDE.md` via `include_str!`) + drift parity test scanning server tool names | 1 | `apps/vela-cli/src/main.rs:13`; `server.rs:29,889`; TASKS 1.16 (commit `f8dc050`) | — |
| G15 | CLI surface: 11 subcommands (`hardware`, `new-project`, `inspect-project`, `export`, `render-land`, `render-scene`, `create-world`, `place-village`, `gen-materials`, `set-mood`, `agent-guide`) | 1 | `apps/vela-cli/src/main.rs:27-172`; 11 tests incl. flag-parse tests `:1633+` | Export traps counted at G7, renderers at H1/H2 |

## H. Offline (CPU) renderer (8 rows: 1×5, 2×1, 7×2)

| ID | Capability | Class | Evidence | Limit / note |
|---|---|---|---|---|
| H1 | Terrain-only landscape renderer (`render_landscape`: sphere-traced heightfield, sky/sun, height-band albedo, sky-mirror water, fog) | 1 | `offline.rs:388-437`; CLI `render-land` `main.rs:488-503`; deterministic tests | Honestly scoped: terrain+sky+water only, no props |
| H2 | Full-scene snapshot builder (scene → triangles/materials/lights/environment, terrain-mesh dedup) | 1 | `snapshot.rs:444-473,692`; village smoke 39,904 tris / 220 textured materials (TASKS 2.1) | Splat maps deliberately not carried (`snapshot.rs:430-432`) |
| H3 | BVH acceleration over snapshot triangles | 1 | `snapshot.rs:1173,1384`; brute-force equivalence tests `snapshot.rs:1566-1713` | — |
| H4 | Offline PBR texture sampling (albedo/normal/ORM/occlusion/emissive, UVs, Repeat wrap, sRGB roles mirroring realtime) | 1 | Stage 2 commit `7f64441`; `snapshot.rs:162-208`; test `main.rs:1868` samples village textures; offline capture `offline-village.png` (`FINDINGS.md:105-112`) | Bilinear CPU sampling only |
| H5 | One diffuse bounce (direct + single cosine-weighted bounce; `bounce_samples=0` disables) | 1 | `offline.rs:479-484,1256-1269`; village proof at 4 spp + 4 bounce, framing matches realtime hero (`FINDINGS.md:106-108`) | Explicitly **not** a path tracer — no second bounce, no specular transport (`offline.rs:1269`) |
| H6 | Multi-bounce GI, specular transport, denoising | 7 | Absent by design (`offline.rs:479,1269`); visible per-pixel grain at 4 spp in `offline-village.png` (`FINDINGS.md:109-110`) | Finals need "more samples" patience or a denoiser that does not exist |
| H7 | Full-scene offline render **from the editor UI queue** (Render Lab) | 2 | Capability exists in lib+CLI (`render_scene` `offline.rs:1452`, CLI `render-scene` `main.rs:666`); editor queue still calls `render_landscape` (`state.rs:1125`) and its own caption says "the offline renderer draws terrain, sky and water only" (`state.rs:4008`) | Render Lab gallery/queue is real (threaded, cancellable, thumbnails) but renders the old terrain-only proof |
| H8 | Numeric realtime-vs-offline parity test | 7 | Owed explicitly: `docs/TASKS.md:53` (task 2.2 remainder), `FINDINGS.md:111-112` "qualitative parity is real; numeric comparison test still owed" | Snapshot parity is unit-tested CPU-side; GPU numerics never compared |

## I. Save/load, packaging, diagnostics, hardware (20 rows: 1×7, 3×4, 5×1, 7×8)

| ID | Capability | Class | Evidence | Limit / note |
|---|---|---|---|---|
| I1 | Scene JSON save/load, atomic write (tmp+rename), schema-versioned, serde round-trips | 1 | `write_json_atomic` `project.rs:548`; `scene.rs:557-575`; all 5 projects + editor/runtime load them daily | Whole-file JSON: no streaming/binary format (113k-entity forest was ~128 MB, historical) |
| I2 | Project manifest load/save (atomic JSON, sandboxed project paths) | 1 | `project.rs:519-528`; path sandbox in `vela-core` (CODEBASE §1) | — |
| I3 | Editor preferences persistence with serde-default migrations (docks, window geometry, `expandedByProject`, `tour_completed`) | 1 | `preferences.rs:264-313,820-975` round-trip + legacy-default tests | Persisted layout is also a trap (C5) |
| I4 | Autosave (edit mode, dirty open project, preference-gated interval) | 1 | `app.rs:1841-1852,1914+`; gating tests `app.rs:2158-2199` | Autosaves the scene; play-mode state is not autosaved |
| I5 | Save slots / versioned saves / persistent undo across restart | 7 | Single main-scene file model (`state.rs:3277-3281`); undo stacks cleared on project open (`state.rs:3299-3300`); no slot/version types found | One accidental overwrite from losing the only copy (autosave mitigates, does not replace) |
| I6 | Asset hot-reload / file watching | 7 | Manual Rescan button only (`ui.rs:5258`); no watcher dependency in workspace deps (`Cargo.toml:39-62`); `rg "async fn\|watch\|notify"` in `vela-assets`: no hits | External edits need a manual rescan |
| I7 | Deterministic submission packaging (`tools/package_submission.py`: sorted entries, fixed 1980 timestamps, checksums, RUN-FIRST) | 1 | `package_submission.py:15-16,47,403`; byte-identical reruns `b05f86ff…`, clean-extract checksum pass, debug CLI inspect PASS ×5 projects (PROGRESS packaging entry); early freeze rehearsal: both extracted binaries launch clean (commit `ce94dba`); `dist/CUBES-InnovArt2027-Windows.zip` (17,788,119 B) present | Mechanism verified; **final freeze package not yet built** (I8) |
| I8 | Freeze-tag final submission rebuild + repackage (Dec-30 gate) | 5 | Owed in `docs/TASKS.md:87` (task 5.3: "freeze-tag release rebuild + repackage (G3/G4)") | Scheduled; every content change since the rehearsal (e.g. canyon river) makes the current zip stale for freeze |
| I9 | Windows desktop installer (release editor install + Desktop/Start shortcuts) | 3 | `desktop/install-desktop-app.ps1`; historically verified launch (`STATUS.md:59`, Nov baseline) | Not re-verified on the Dec-16 tree; Linux launcher points at a **debug** binary (`desktop/README.md`) |
| I10 | Signed Windows installer / macOS app / Linux package | 7 | No signing/notarization anywhere (`rg signtool\|notariz` over tools/desktop/apps: no hits); `STATUS.md:161` | Unsigned binaries + SmartScreen friction for judges |
| I11 | CI build/test pipeline | 7 | No `.github/` directory in repo root (checked); no CI config in tools | All validation is local-machine, by hand |
| I12 | Panic hook → persistent log (editor + runtime): payload/location/backtrace to `%LOCALAPPDATA%\CUBES\logs\<app>-panic.log`, chains previous hook, same `panic=abort` exit | 1 | `apps/vela-editor/src/main.rs:21-23,107-158`; runtime twin `main.rs:3131+`; **live-fire verified**: release runtime panic → `0xC0000409` + log file with payload/backtrace (commit `41e252f`, PROGRESS entry) | Closes the silent-crash gap that hid the Nov crashes (`docs/evidence/crash-0xc0000409-investigation.md`) |
| I13 | Crash diagnostics for CLI / MCP server / bench; symbolication | 7 | `rg install_panic_log`: editor and runtime mains only; release profile strips symbols (`Cargo.toml:64-69` `strip = "symbols"`, `panic = "abort"`) | A panicking `cubes` CLI or MCP server still dies silently; backtraces are address-only |
| I14 | GPU device-lost handling (stop drawing, surface status, no spin) | 3 | `is_device_lost` path (`RENDERING_STATUS.md:52`); real device-lost incident Dec-15 (`docs/reports/gpu-lost-2026-12-15.txt`, referenced TASKS 2.8) | Detected and stopped; no recovery/reinit path, no soak evidence |
| I15 | RTX 3060 Ti / Windows 11 / Vulkan (the only current-tree measured config) | 1 | Driver 621.47 healthy, all Dec-16 captures (`FINDINGS.md:3-5`); editor+runtime+bench run on it | Narrowly supported — and only this |
| I16 | Intel Ironlake / i3-M370-class native support | 7 | Audit `docs/audit/HARDWARE.md:65-93`: GL 2.1 (Mesa Crocus 3.1) vs wgpu GL 3.3 floor; Auto policy rejects software adapters (`backend.rs:250`); `STATUS.md:165-166` "no build, launch, compatibility, or 60 FPS result measured" | **Unsupported by construction.** Explicit `--software` WARP would start but run the full pipeline suite on a 2010 dual-core — not playable, and nothing auto-selects a reduced preset. (The audit file itself is truncated mid-sentence at line 93–94 — Pi verdicts must come from I17's sources) |
| I17 | Raspberry Pi 4/5 current tree | 7 | `STATUS.md:127,139` "current tree was not rebuilt on Pi/ARM64"; historical Pi 5 evidence is Nov baseline (`STATUS.md:130-139`); 2 GiB texture budget constant (`renderer.rs:473`) is unsafe on shared-memory hardware | Never claim Pi support for HEAD |
| I18 | DX12 / GL / Metal windowed rendering | 3 | Backend policies exist (`backend.rs:73-75,221-224`); adapters *discovered* on the dev card; WARP software launch verified historically (Nov) | `STATUS.md:162-163`: "no … windowed OpenGL/D3D12, or non-Vulkan rendering verification result" for the current tree |
| I19 | Linux / macOS current-tree build + run | 7 | `README.md:9-14` "Linux, macOS, Raspberry Pi, and ARM64 builds of the current tree have not been revalidated" | Code is portable in intent only |
| I20 | Physical gamepad on hardware | 3 | gilrs wired in runtime input (`Cargo.toml:48`; input state `lib.rs:710-882`) | `README.md:76-78`: "implemented and compiled but not hardware-verified" — still true |

## J. Documentation accuracy (1 row: 6×1)

| ID | Capability | Class | Evidence | Limit / note |
|---|---|---|---|---|
| J1 | User-facing status docs match the current tree | 6 | `README.md:100-101` "normal/ORM maps … not yet used" vs `gltf.rs:23-28` + `scene.wgsl:884`; `README.md:120-122` editor FIFO/no-frame-cap vs present-mode fix (commit `0a89b2c`, `app.rs`); `STATUS.md:8,25` Nov-28 baseline / 163 tests vs 661 counted; `RENDERING_STATUS.md:23` editor-1× vs B23; `ENGINE_STATUS.md:22` "Prefabs: Not implemented" (Dec-03 §0) vs A4 | **Broken**: a judge or newcomer reading README/STATUS first will believe several false negatives (and miss real limits). The Dec-15 audits + TASKS board are the accurate layer; the front docs were never refreshed |

---

## Top 10 gaps by user impact (Jan-2 deadline: freeze Dec-30, hard submit Jan-2 20:00 Dhaka)

1. **The playable slice has never been played start→finish, and audio has never been heard.** Spawn + walk + HUD are live-verified, but square → E lanterns → Presence → ending was never driven end-to-end (`FINDINGS.md:102-103`), and wind-loop/bell audibility + loop-click are still owed checks (F7/F8, TASKS 4.1/4.2). This is the core demo claim; record one clean human playthrough before freeze, or cut the claim to what the captures prove.
2. **Human-only submission gates are still TODO.** Devpost field capture, Google Form link, Discord organizer answers, and the Dec-22 AI/third-party disclosure lock (TASKS 0.9/0.10) block submission regardless of code state. Nothing technical de-risks this; start it now.
3. **The freeze package does not exist yet.** The packaging *mechanism* is verified (I7) and an early rehearsal passed, but the zip in `dist/` predates later content (canyon river, templates). A Dec-30 rebuild + repackage + clean-extract rehearsal (I8) is the difference between a submission and a stale demo.
4. **Render Lab in the UI still renders terrain-only proofs.** The threaded queue/gallery/cancel machinery is real, but it calls the old `render_landscape` (H7) while the full-scene offline renderer exists only in the CLI. Offline finals also grain at 4 spp with no denoiser (H6) and no numeric parity test (H8). Either wire `render_scene` into the queue or label the workspace honestly in the demo.
5. **There is no skeletal animation at all.** No skinning, IK, glTF animation import, joints, or ragdoll (E5–E12) — and every showcase model is primitives (0 asset meshes, appendix). Any demo sentence implying characters/models animate is false; the transform-clip timeline (E7) is the ceiling.
6. **The import pipeline is a static-glTF cul-de-sac.** OBJ/FBX classify then refuse (G3), `.gltf` sidecars don't travel with a drop (G2), KTX2/HDR undecodable (G5), no model export (G6), and the current tree's glTF path has no live proof (G1). A judge dropping their own FBX or animated GLB hits a wall in the first minute.
7. **Terrain does not scale.** No chunking/streaming, LOD, biomes, or splines (D7–D10); scatter ignores sculpt deltas so it floats/buries on sculpted ground (D11); sculpt brush size/strength are hardcoded (C23); sheet edges visibly float in Emerald (D9). Large-world and sculpt-then-scatter workflows break on contact.
8. **Exactly one GPU config is verified.** RTX 3060 Ti + Vulkan + Windows (I15). Ironlake unsupported by construction (I16), Pi current tree untested with an unsafe 2 GiB texture constant (I17), DX12/GL/Metal windowed / Linux / macOS / gamepad all unverified (I18–I20). The submission RUN-FIRST mitigates this honestly — keep that honesty in every claim.
9. **First-run experience is half-proven on a human.** Tour steps 1–4 live-verified, 5–8 unit-only (C13); no real-beginner timing (C14, TASKS 5.2 DOING); small-window fix has a known resize-transition residual (C16); a persisted old layout can hide the outliner with recovery buried in a menu (C5). Judges' first 10 minutes are the least-tested surface that matters.
10. **Editor authoring gaps a creator hits immediately:** Esc does not deselect (C19); asset browser imports by typed path with no thumbnails/preview (C11); no splat/layer painting (D6) and textures stretch per-face because `uvScale` is still TODO (TASKS 1.10) — visible on village walls; "Debugger" is an error list (C28); `cubes export` ships whatever runtime sits beside the CLI (G7). None blocks the demo; all block the "creation environment" story.

## Real strengths to protect (do not refactor under deadline)

- **Deterministic data pipeline:** terrain recipes, procedural material sets, village/template generators all replay byte-identical with hashes (D1, TASKS 1.3/3.x); scene JSON is atomic, `Arc`-shared, change-tracked (A3, I1). This is why the AI benchmark and packaging reruns are byte-identical.
- **Realtime renderer core:** GGX PBR + CSM + IBL + SSAO + analytic fog + water + post dither, with layout-pinned uniforms, shader validation tests, and Dec-16 GPU captures proving the village look (B1–B16). The Dec-15 audit's Phase-0/1 fixes (post dither, point lights, SSR decoupling, sway flag, shadow distance, editor HDR parity) all landed and are in-tree.
- **Physics + character slice:** a real fixed-step impulse solver with a world-transform scene bridge (E1/E2) and a coyote/buffer character controller grounded on the effective heightfield with capsule push-out (E4) — small, but genuinely a game slice, live-walk-verified.
- **Lua sandbox:** per-script isolation, no `io`/`os`, budgets, and an objective/HUD/light API the village script actually uses (F1/F2/F4). The security posture is better than most jam engines document.
- **Intent/MCP/CLI parity with dry-run and a drift-proof agent guide** (G12–G14), executed 10/10 twice byte-identical in the AI benchmark. This is the differentiator the competition differentiation actually rests on.
- **Editor architecture:** descriptor-driven inspector + 58-command registry with conflict tests (C8/C12), persisted windows/docks/expansion (C2/C3/C7), measured-fit small-window handling (C16), 203 editor tests. The shell is in better shape than the features inside some panels.
- **Offline snapshot/BVH renderer:** brute-force-tested BVH, texture sampling mirroring realtime roles, honest 1-bounce naming, village parity capture (H2–H5). Rare for a project this size.
- **Crash diagnostics that actually fired:** panic hook live-fire verified with exit code + log file (I12) — the silent `0xc0000409` era is over for editor/runtime.

## Dead, duplicate, and stale systems

- **`vela-ecs` — dead.** Workspace member with zero dependents (A2). Delete or wire post-freeze (already tracked as TASKS 2.7); shipping it invites exactly the "which ECS do I use?" confusion an auditor/judge will have.
- **`vela-bench` — alive but thin:** 0 tests, synthetic primitives, MSAA 1× hardcoded; adequate as a smoke benchmark, not evidence for scene performance (`benchmarks/vela-bench/src/main.rs`).
- **Two offline renderers:** `render_landscape` (terrain-only, H1) and `render_scene` (full-scene, H2–H5) coexist; editor queue uses the old one (H7). Not duplication to delete today — the landscape path is the Render Lab proof — but the UI/CLI split must be resolved or labelled.
- **Two "exports":** CLI sibling-runtime project export (G7, trap-prone) vs `package_submission.py` zip (I7, verified). The submission path is the good one; the CLI one should not be demoed as "ship your game" without the sibling caveat.
- **Legacy `vela-*` naming** (crates, `.velascene`, `vela://`, `vela_*` tools): intentional backward compatibility (`README.md:124-128`), not dead — but every new surface should use CUBES names (already the pattern for `cubes://agent-guide`).
- **Stale docs (J1):** `STATUS.md` (Nov-28), `ENGINE_STATUS.md` §0 (Dec-03 baseline, kept deliberately but prefabs/physics/scripting rows now false), `RENDERING_STATUS.md:23`, `README.md:100-101,120-122`. Also `docs/audit/HARDWARE.md` is **physically truncated** mid-sentence at line 93 (the Pi section never landed in that file) — cite `STATUS.md`/`HARDWARE_COMPATIBILITY.md` for Pi/Ironlake verdicts, as this audit does.
- **Honest placeholders, not features:** internal render scale / dynamic resolution fields (B26, disabled "Reserved" in UI), splat compositing without authoring (D5), the Debugger name (C28), `internalRenderScale` project field. All are labelled in-code; none should appear in submission copy as capabilities.
- **Deleted, correctly:** Nature Forest project (provenance: no licence evidence, commit `8b8dd32`) — historical numbers in reports reference it; do not resurrect paths in docs.

## What changed since the Dec-15 audits (so nobody re-litigates settled items)

Verified fixed/integrated Dec-15→16: point lights (B6) and spot-light schema+shader (B7); SSR decoupled from AO toggle (B10); material `sway` flag replacing filename-only wind (D12); post-pass display dither with constant floor (B16); per-project shadow distance (B8); village procedural textures (220/304 materials, B2); editor HDR/post parity for bloom projects (B13); inspector §6.3 rebuild (C9); outliner grouping + persisted expansion (C6/C7); floating windows + Reset Layout (C2/C5); small-window measured fit (C16); panic hook live-fire (I12); editor `--project` blank-window and runtime `--benchmark-hidden` hang root-caused and fixed (commits `0a89b2c`, `ee1c819`, `bf384d2`); offline full-scene CLI renderer (H2–H5); grouped village parenting via world-transform bridge (E2); gameplay walk + HUD live (E4/F4). Remaining Dec-15 audit items not done: cache eviction (B25), 2-level bloom, shadow-submit folding, `vela-ecs` deletion (TASKS 2.7, post-competition).

## Could not verify from source (this audit)

- **Any test pass/fail.** No cargo build/test was run (task constraint). Suite-green claims are TASKS/PROGRESS records; counts are attribute counts (661), not runs.
- **Audio audibility, gamepad hardware, loop clicks** — no device evidence exists in-repo (F7, I20).
- **Temporal quality** (flicker, SSR swim, AO shimmer, thinning pop, sway shear): stills and the assembled mp4s exist in `docs/evidence/`, but this audit did not frame-diff video; motion claims remain unjudged, as the docs themselves admit.
- **Isolated visuals:** normal-map orientation (B3), spot cones (B7), SSR with AO off (B10), terrain snowline (D4), sculpt-stroke look (C23), tour steps 5–8 live (C13), editor Play character feel (C25) — no captures isolating these were found.
- **Full objective-chain playthrough** — needs a human-driven session with mouse-look (E4).
- **Live MCP editor session** to an external server on this tree (G11) — settings surface captured, session inherited from Nov tests.
- **Non-dev-machine anything:** Ironlake/Pi/Linux/macOS/DX12/GL/Metal/gamepad (I16–I20) — absence of evidence is the finding.
- **External Ironlake API facts** (GL 2.1 etc.) rest on in-repo docs; the Dec-15 audit flagged its own websearch outage (HTTP 402) and this audit did not re-verify externally.

## Appendix: project scene counts (counted 2026-12-16 from `scenes/main.velascene`)

| Project | Entities | Meshes by primitive | Asset meshes | Materials (textured) | Lights |
|---|---:|---|---:|---:|---|
| Dark Fantasy Village | 328 | terrain 1, cube 216, sphere 53, cylinder 34 | 0 | 304 (220) | directional 1, point 9, spot 0 |
| Emerald Horizons | 100 | terrain 5, sphere 90, cylinder 1 | 0 | 96 (0) | directional 1 |
| Coastal Island | 125 | terrain 1, cube 46, sphere 41, cylinder 17 | 0 | 105 (0) | directional 1 |
| Canyon | 129 | terrain 1, plane 38, cube 41, sphere 16, cylinder 15 | 0 | 111 (0) | directional 1 |
| Alpine | 108 | terrain 1, cube 24, sphere 50, cylinder 13 | 0 | 88 (0) | directional 1 |

Test-attribute counts by crate (Python regex over `*.rs`): vela-editor 203,
vela-scene 127, vela-renderer 119, vela-scripting 49, vela-physics 36,
vela-runtime 32, vela-core 27, vela-assets 16, vela-mcp 14, vela-input 11,
vela-cli 11, vela-audio 8, vela-platform 3, vela-ecs 2, vela-bench 0.
Total 661.

## Delta 2026-12-18 (later engine session)

The rows above are the 2026-12-16 baseline. These capabilities changed since,
each backed by committed, tested code (see PROGRESS.md and git log):

| Old row | Now | Evidence |
|---|---|---|
| A3 11-kind component enum | 17 kinds: Terrain, SkeletalAnimation, UiElement, Joint, Spline, MorphWeights added | `crates/vela-scene/src/components.rs` |
| A5 no nested scenes | Runtime scene transitions from scripts (`vela.load_scene`); multi-scene projects still missing | `e838157` |
| B21 no mesh LOD | Asset LOD variants (vertex clustering) selected by distance | `a17b29c` |
| B25 no GPU eviction | Terrain chunk residency budget; asset meshes/textures dropped on project or scene change | `6b4c371`, `2fdf15c` |
| D6 no layer painting | Region layer weights (v2 format), paint brush, generated splat texture, splat/layer inspector rows | `cdb1906`, `7887968`, `5bd21a6` |
| D7 no splines | Spline data + sampling/resampling, ribbon rendering, inspector, spline-to-terrain roads/rivers | `adb24a6`, `8079815` |
| D9/D10 no terrain chunking/LOD | Sparse region storage over `vela://`, quadtree LOD with skirts, streaming in editor and runtime, offline support | `dd8c50a`..`9e20b35` |
| E5/E6 no ragdoll or joints | Physics joints (ball/hinge/spring/distance) + `JointComponent`; ragdoll still missing | `1698780` |
| E8-E12 no skeletal animation | glTF skin/clip import, GPU skinning, clip blending, state machine, IK, events, morph targets (GPU + offline); root motion and ragdoll still missing | `1860ac5`..`8d4b793` |
| F10 no audio buses | Named mix buses and a per-source bus field; streaming still missing | `77c4f94` |
| G3 OBJ/FBX refused | OBJ import and export (`cubes terrain-export`); FBX still missing | `2bf307e`, `e52f4fe` |
| I6 no hot reload | Polling hot reload of textures, meshes and open scripts (editor and runtime) | `f504832` |
| - (new) | In-game UI elements (text/panel/button/bar/image) drawn by the runtime HUD, with pause/cursor control for menus | `40aefe6`, `c0a4d34`, `5122ff1` |
| - (new) | Persistent game save data (`vela.save/load/erase`, `.vela/save.json`) | `b431fd6` |
| - (new) | Prefab spawning from scripts | `6bcc6e8` |

Still missing at this date: multi-scene projects, FBX/KTX2/HDR import, point-light
shadows, impostors, morph-target LODs, root motion, ragdoll, audio streaming and
non-WAV formats, game-UI focus navigation, verified Linux/macOS/Pi support, CI,
signed installers, and a comprehensive final audit.
