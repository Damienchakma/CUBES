# CUBES codebase audit — CODEBASE

Audit date: 2026-12-15. Method: read code + `docs/OVERNIGHT_PROGRESS.md`,
`docs/NEXT_SESSION.md`, `docs/RENDERING_STATUS.md`, `docs/ENGINE_STATUS.md`,
`docs/reports/*`; every claim below is checked against source with `file:line`.
No build was run for this audit (per task constraints); "works" means "the code
path exists end-to-end and is unit-tested", not "I launched it".

---

## 1. Crate map

Workspace members (`Cargo.toml:3-19`). Dependency direction is bottom-up:
`vela-core`/`vela-input` at the bottom, `vela-scene` above them, leaf features
(physics/scripting/renderer/mcp) above scene, apps on top. There are **no cycles**
and no app→app edges except editor→mcp.

| Crate | Purpose | Key public types | Depends on |
|---|---|---|---|
| `crates/vela-core` | Project format, IDs, atomic JSON, sandbox path checks, editor preferences | `Project`, `ProjectManifest`, `RenderSettings`, `ProjectPaths`, `EntityId/SceneId/AssetId`, `EditorPreferences`, `GraphicsBackend/GraphicsPreset` (`crates/vela-core/src/lib.rs:9-18`) | `vela-input`, serde, thiserror |
| `crates/vela-input` | Serializable action map, canonical key names, conflict checks, keyboard/mouse/gamepad state | `InputMap`, `InputState`, `KeyboardKey`, `ActionKind` (single `lib.rs`, 1,168 LOC) | glam, serde |
| `crates/vela-ecs` | Archetype-free ECS with generational handles | `World`, `Entity` (`crates/vela-ecs/src/lib.rs:10,49`) | — (none) |
| `crates/vela-scene` | Scene graph, components, environment, terrain gen/sculpt/scatter, particles sim, prefabs, offline CPU landscape, character controller, animation sampling | `Scene`, `EntityRecord`, `Component` (11 kinds), `WorldEnvironment`, `TerrainParams`, `ParticleSystem/ParticleWorld`, `collect_subtree/append_prefab`, `render_landscape` (`crates/vela-scene/src/lib.rs:13-38`) | `vela-core`, glam, serde(rc) |
| `crates/vela-physics` | Fixed-step impulse solver (box/sphere/capsule, layers/masks, triggers, raycast), scene bridge | `ScenePhysics`, `World`, `Body` (`crates/vela-physics/src/scene_bridge.rs`, `lib.rs`) | `vela-core`, `vela-scene`, glam |
| `crates/vela-platform` | CPU/memory/GPU/storage/thermal probe + hardware tier classifier | `probe()`, `HardwareReport`, `HardwareTier`, `classify_hardware_tier` (`crates/vela-platform/src/lib.rs:136,546`) | sysinfo, serde |
| `crates/vela-renderer` | wgpu device/adapter selection, WGSL scene pipeline, CSM shadows, AO, IBL, SSR, water, post, glTF import, culling, wind | `GpuContext`, `BackendPolicy`, `SceneRenderer`, `RenderInstance`, `PostProcessor`, `IblMaps` (`crates/vela-renderer/src/lib.rs:21-54`) | `vela-core`, `vela-scene`, wgpu 30, gltf, image |
| `crates/vela-assets` | Asset classification, SHA-256 uid, validation, project copy | `AssetUid`, import/copy helpers (`crates/vela-assets/src/lib.rs`, `filesystem.rs`) | serde, sha2 |
| `crates/vela-audio` | WAV decode, stereo mixer, spatial gain/pan, cpal output with silent fallback | `AudioEngine`, `Mixer`, `decode_wav`, `spatial_gains`, `Listener` (`crates/vela-audio/src/lib.rs:60,284,464`) | `vela-core` (EntityId), cpal |
| `crates/vela-scripting` | Embedded Lua 5.4 (mlua), per-script isolated states, instruction/memory budgets, scene bridge | `SceneScripts`, `ScriptInstance`, `vela.*` API (`crates/vela-scripting/src/lib.rs`, `scene_bridge.rs`) | `vela-core`, `vela-scene`, mlua |
| `crates/vela-mcp` | rmcp stdio MCP server (tools/resources/prompts) + editor-side client sessions | `VelaMcpServer` (`crates/vela-mcp/src/server.rs:26`), `McpSession` (`client.rs`); binary `vela-mcp` (`src/bin/vela-mcp.rs:6-25`) | `vela-core`, `vela-platform`, `vela-scene`, rmcp, tokio |
| `apps/vela-cli` (bin `cubes`) | CLI: hardware probe, new-project, inspect, export, render-land | `Cli/Command` (`apps/vela-cli/src/main.rs:9-57`) | core, platform, renderer, scene |
| `apps/vela-editor` (bin `vela-editor`) | egui editor: hierarchy, inspector, viewport, play mode, MCP client | `EditorApp`, `EditorState`, command registry (`apps/vela-editor/src/main.rs:6-13`, `app.rs:150`) | everything (core, input, scene, renderer, physics, scripting, audio, assets, mcp, platform) |
| `apps/vela-runtime` (bin `vela-runtime`) | Standalone player: scene camera/FPS controller, physics, scripts, audio, particles, HDR+post, benchmark/screenshot modes | `RuntimeSession` (`apps/vela-runtime/src/main.rs:198`) | core, input, scene, renderer, physics, scripting, audio |
| `benchmarks/vela-bench` (bin `vela-bench`) | Deterministic offscreen GPU throughput bench (synthetic primitives, MSAA 1×) | `main` (`benchmarks/vela-bench/src/main.rs:22`) | platform, renderer, scene |

**Harsh fact:** `vela-ecs` is dead code. No crate depends on it — it is not even
in `[workspace.dependencies]` (`Cargo.toml:27-37` lists 10 path deps, no
`vela-ecs`), and no member `Cargo.toml` references it. The living data model is
the `vela-scene` fat-enum `Component` map (§3). `docs/ENGINE_STATUS.md:21` said
the same on 2026-12-03; it is still true. The crate compiles (2 tests) and is
shipped in the workspace for nothing.

Dependency-direction smell worth knowing: `vela-scene` (data) is depended on by
`vela-renderer` (GPU) and `vela-mcp` (tooling), and `vela-core` depends on
`vela-input` only so the manifest can embed `InputMap`
(`crates/vela-core/src/project.rs:6,23`). The editor is the only crate that
depends on everything, which is why it is 18,248 LOC.

## 2. UI toolkit, editor structure, DPI

- **Toolkit:** egui **0.37.0** (`Cargo.toml:43`), `egui-wgpu 0.37.0`,
  `egui-winit 0.37.0` (`Cargo.toml:44-45`). Windowing/rendering glue is winit
  0.30.12 (`Cargo.toml:62`) + wgpu 30.0.2 (`Cargo.toml:61`).
- **Shell:** one immediate-mode root (`apps/vela-editor/src/ui.rs:31-66`):
  top menu bar (exact 36 px, `ui.rs:69-71`), toolbar (exact 48 px, `ui.rs:189`),
  left tool rail (exact 52 px, `ui.rs:420-421`), hierarchy panel
  (`ui.rs:483`, min width `FixedDockLayout::MIN_PANEL_WIDTH`), inspector panel
  (`ui.rs:819`), bottom dock panel with tabs
  Assets/Console/Profiler/Animation/Script/Debugger/Renders (`ui.rs:2098`;
  tab commands `apps/vela-editor/src/commands.rs:47-53`), status bar, central
  viewport (`ui.rs:3157`) and play-mode viewport (`ui.rs:3083`). Panels are
  fixed docks (egui `Panel`), resizable + persisted in
  `EditorPreferences`/`FixedDockLayout` (`crates/vela-core/src/lib.rs:12-15`),
  **not** floatable/detachable.
- **State:** one god-object `EditorState` (`apps/vela-editor/src/state.rs`) owns
  the `Scene`, selection (`selected` + `selected_ids`), undo history
  (checkpoint = clone of the whole `Scene`, cheap only because records are
  `Arc`-shared, `crates/vela-scene/src/scene.rs:67-76`), play-mode physics/
  scripts/audio/particles sub-state (`state.rs:496-508`), MCP sessions,
  preferences. `EditorApp` (`app.rs:150-192`) owns window/surface/GPU/renderer/
  egui contexts and per-frame cull caches. Undo is per-action checkpointing,
  not command objects with inverses — sculpt/scatter/erode each checkpoint once
  per stroke/batch (`state.rs:2383,2435,2533`).
- **Commands:** central registry of **56** `CommandId`s with stable string ids,
  categories, enable predicates and shortcuts
  (`apps/vela-editor/src/commands.rs:11-67,316-749`); Ctrl/Cmd+K palette
  (`ui.rs:4720`); execution is a single match (`commands.rs:794-1075`) that
  mostly mutates `EditorState`. This part is genuinely well-built and tested
  (registry exhaustiveness/shortcut-uniqueness tests, `commands.rs:1231-1250`).
- **Properties:** typed descriptor registry (`apps/vela-editor/src/properties.rs`)
  drives the inspector incl. particle fields (`properties.rs:670-685`).
- **DPI/scaling — as implemented** (this works; credit where due):
  `pixels_per_point = window.scale_factor() × clamp(project.uiScale × prefs.uiScale, 0.5, 3.0)`
  — set at startup (`app.rs:339-341`) and re-applied **every frame** if changed
  (`app.rs:582-592`), helper `ui_pixels_per_point` (`app.rs:1635-1642`, NaN-safe,
  unit-tested `app.rs:1717-1721`). Project `uiScale` clamped in
  `RenderSettings::validate` (`project.rs:265`); per-user scale in
  `EditorPreferences` (`crates/vela-core/src/preferences.rs:230,346-349`).
  DPI scaling of *text* is solved. What is **not** solved is layout at small
  windows (see claims table): the window minimum is 960×600 logical
  (`app.rs:232`), menus/rails are exact-size, and there is no tested
  small-window pass (`docs/NEXT_SESSION.md:26-29` admits it is the top
  unverified surface).

## 3. Scene format and data model; editor/runtime separation

- **Format:** one JSON file per scene (`*.velascene`, schema v1,
  `crates/vela-scene/src/scene.rs:10`), written atomically via tmp+rename
  (`crates/vela-core/src/project.rs:529-546`). Whole-file `serde_json` load
  (`scene.rs:565-575`) — no streaming, no binary format. A 113k-entity forest
  scene was ~128 MB of JSON (`docs/ENGINE_STATUS.md:25`); current showcase
  scenes are small (Dark Fantasy Village 176 entities, Emerald Horizons 100 —
  counted directly in the scene files for this audit).
- **Shapes:**
  ```text
  Scene { schemaVersion, name, entities: { "<EntityId>": EntityRecord },
          nextEntityId, environment?, extensions{flatten} }   scene.rs:62-123
  EntityRecord { id, name, parent?, visible, locked,
                 components: { "<kind>": {type, properties} } } scene.rs:51-60, components.rs:62-76
  ```
  Runtime-only hints (`hierarchyRevision`, `sceneId`, `contentRevision`,
  `changedEntities`, `changedAll`) are `skip_serializing`
  (`scene.rs:86-119`) — tools get incremental change lists capped at 8,192
  ids (`scene.rs:17,303-313`). Records are `Arc<EntityRecord>` so undo clones
  are cheap (`scene.rs:76,388-392`); serde `rc` feature makes the file format
  unchanged.
- **Components (11, closed enum):** Transform, Mesh, Material, Camera, Light,
  Physics, Script, AudioSource, WaterVolume, Animation, Particles
  (`components.rs:6-18,64-76`). Adding a 12th kind is a breaking change to the
  enum, every matcher, and the editor property registry. Key payloads:
  `MeshComponent{asset?, primitive, visible, castShadow, terrainSeed?,
  terrainResolution?, terrainIsland?, terrainDeltas[]}` (`components.rs:130-153`);
  `MaterialComponent` carries base/ORM/normal/occlusion/emissive/splat+3 layers,
  `water`, `alphaCutout/threshold` (`components.rs:202-241`);
  `PrimitiveKind = Cube|Sphere|Plane|Cylinder|Terrain` (`components.rs:189-198`);
  `ParticleEmitterComponent` (`components.rs:479-491`); `PhysicsComponent` with
  layer/mask (`components.rs:384-402`); `LightComponent` Directional/Point/Spot
  (`components.rs:352-380`) — but only Directional is ever rendered
  (`crates/vela-renderer/src/scene_adapter.rs:101-116`).
- **Project format:** `project.vela.json` (`ProjectManifest`, `project.rs:14-27`)
  with `render` settings (backend/preset/MSAA/shadows/bloom/AO/wind…,
  `project.rs:92-142`). Presets are startup macros expanding to concrete values
  (`project.rs:177-246`); `internalRenderScale`/`dynamicResolutionScale` are
  serialized but **never applied** (`project.rs:103,113` — say so in the file,
  to the authors' credit).
- **Separation:** editor and runtime consume the *same* `Scene`/`Project`
  types. Editor mutates and autosaves (`app.rs:1539-1555`); runtime builds a
  read-mostly cache at load (`build_instance_cache`, `main.rs:1707`) and patches
  it from the scene change-set when scripts/physics move things
  (`refresh_changed_instances`, `main.rs:1507-1544`). MCP server bypasses both:
  it loads/saves scene files directly per tool call (`server.rs`). There is no
  separate runtime-optimized scene representation — runtime cost is paid in
  cache-build walks and per-frame grid culling instead.

## 4. Test coverage (counted, not quoted)

`#[test]` counts per crate (PowerShell `Select-String` over all `.rs`, this audit):

| Crate/app | files | `#[test]` | LOC |
|---|---|---|---|
| vela-core | 6 | 19 | 1,640 |
| vela-input | 1 | 11 | 1,168 |
| vela-ecs | 1 | 2 | 206 |
| vela-scene | 10 | 76 | 5,182 |
| vela-physics | 4 | 24 | 2,079 |
| vela-platform | 1 | 3 | 655 |
| vela-renderer | 17 | 81 | 9,438 |
| vela-assets | 2 | 9 | 1,103 |
| vela-audio | 1 | 8 | 859 |
| vela-scripting | 2 | 40 | 1,837 |
| vela-mcp | 6 | 12 | 1,892 |
| vela-cli | 1 | 3 | 622 |
| vela-editor | 10 | 125 | 18,248 |
| vela-runtime | 2 | 18 | 3,251 |
| vela-bench | 1 | 0 | 311 |
| **Total** | | **431** | |

Note: `docs/OVERNIGHT_PROGRESS.md:33,87` claims 375 then "420+"; the tree now
contains 431 `#[test]` attributes. Treat doc counts as stale by construction.

**What is genuinely tested:** scene hierarchy/reparent atomicity + COW copy
semantics + serde round-trips (`scene.rs:578-947`); terrain determinism/brush/
smooth/erode/scatter (`terrain.rs:412-629`); particle determinism/cap
(`particles.rs:222-310`); prefab collect/append (`prefab.rs:133-218`); offline
CPU renderer determinism/cancel (`offline.rs:439-527`); culling incl. vegetation
thinning stats (`culling.rs:110-246`); CSM splits/projection/snapping
(`shadow.rs:297-550`); AO octahedral round-trip (`ao.rs:580-669`); renderer
upload-hash + globals layout pinning (`renderer.rs:3148-3307`); WAV decode/
mixer/spatial (`vela-audio/lib.rs:685-859`); editor command registry, sculpt
stroke-undo, scatter batches, prefab save, play-audio bind/drop lifecycle
(`state.rs` tests incl. `:4394-4498,5552-5761`); CLI export copy/refusal guards
(`vela-cli/main.rs:471-622`); MCP terrain/scatter/preset validation
(`server.rs:1184+`).

**What is NOT tested (the expensive parts):**
- No GPU/visual regression tests in-tree. Shader validation is naga compile-only
  (`crates/vela-renderer/src/shader_validation.rs`), run as `#[cfg(test)]`.
  All "verified" renderer claims rest on manual captures in `docs/reports/`
  (many referencing the since-deleted forest project).
- Editor UI layout/rendering: `ui.rs` (5,000+ LOC) has palette/shortcut tests
  but no layout, clipping, or golden-image tests. Small-window behaviour is
  entirely unverified (`docs/NEXT_SESSION.md:26-29`).
- Runtime/editor frame loops end-to-end (window, present, resize, device-lost)
  — only extracted helpers are tested (arg parsing, grid radius, present mode).
- Audio *audibility*: mixer math is tested; the actual cpal device path is
  exercised only with a silent WAV (`lib.rs:830-845`) and the docs admit
  "not yet listened to" (`docs/ENGINE_STATUS.md:89`).
- Gamepad input on hardware (README: "implemented and compiled but not
  hardware-verified"), any non-Windows build, Vulkan/D3D12/GL/Metal backends
  other than the dev machine's Vulkan.
- `vela-bench`: zero tests. `vela-ecs`: 2 tests for unused code.

## 5. What actually happens when you run each entry point (code trace)

### Editor — `vela-editor [--project <path>] [--play]`
`main` → `run()` sets `ControlFlow::Poll`, parses `--project` (joins space-split
paths) / `--play` (`apps/vela-editor/src/main.rs:29-43,76-101`) →
`EditorApplication::resumed` builds `EditorApp` (`app.rs:45-62`): load prefs →
open project if given → window 1280×720 (min 960×600) → wgpu instance with
project backend policy → surface (Bgra8Unorm preferred, `COPY_SRC` usage for
SSR history, `app.rs:269-280`) → `GpuContext` → depth (+MSAA colour if
`msaaSamples>1`) → `SceneRenderer` → egui state/renderer → `pixels_per_point`
(`app.rs:214-409`). Per frame (`draw`, `app.rs:556-853`): bail if device lost →
play step (physics/scripts/demo) → animation timeline → autosave → MCP poll →
DPI apply → `ui::show` (panels) → take scene changes → acquire surface →
load GLB assets once (grouped by asset, `app.rs:855-906`) + authored textures
once (`app.rs:1001-1062`) → cull via grid cache → `prepare` (shadows) → AO
prepass/search/blur into editor encoder if enabled → scene pass into MSAA
colour (resolve to swapchain) or direct → `copy_ssr_history` viewport rect →
egui UI pass → submit+present. Editor renders **direct-to-swapchain**: the
scene shader tonemaps (`scene.wgsl:906-911`); there is no bloom/post in the
editor viewport. Frame pacing sleeps to project `targetFps` (`app.rs:542-554`).

### Runtime — `vela-runtime [project] [--benchmark…]`
`main` (`main.rs:2650-2667`) → `RuntimeSession::new` (`main.rs:393-628`):
`Project::open` → `effective_values` (preset expansion) → load main scene →
load+bind Lua scripts (per-script states, sandbox warnings non-fatal,
`main.rs:2571-2611`) → window (project window size, hidden if benchmark-hidden)
→ `GpuContext` → surface → `SceneRenderer` on **HDR_FORMAT** → `PostProcessor`
→ `ScenePhysics::bind` → scripts `on_start` → optional `assets/terrain_height.png`
ground heightmap (`main.rs:578-585`, a Unity-era leftover path) → build instance
cache + spatial grid (`main.rs:1707-1949`) → resolve camera/light → audio clips
decoded at cache build (`main.rs:1739-1775`). Per frame (`draw`, `main.rs:830-1062`):
`step` (gamepad poll → FPS camera+character → animations → scripts → physics →
cache refresh) → `sync_audio` → `update_particles` → ensure meshes/textures →
ensure HDR post target (recreated on resize) → cull via dense grid → `prepare`
(shadows; separate encoder submit inside renderer) → AO passes → scene pass to
HDR (MSAA resolve if configured) → `copy_ssr_history` → post pass (bloom+ACES+
gamma) to swapchain → timestamps → submit/present; 2-secondly FPS report logs;
benchmark mode exits process after N frames, optionally writing screenshot/
IBL/AO dumps (`main.rs:1064-1120`). Device-lost stops the loop with an error
(`main.rs:160-170`).

### CLI — `cubes <hardware|new-project|inspect-project|export|render-land>`
Five subcommands (`apps/vela-cli/src/main.rs:21-72`): `hardware` probes CPU/
memory via `vela-platform` + wgpu adapter via `GpuContext::create(policy)`
prints JSON (`main.rs:75-111`); `new-project` creates dirs+manifest+starter
scene (`main.rs:113-125`); `inspect-project` prints manifest + entity list
(`main.rs:127-154`); `export` validates scene loads, refuses output inside the
project, requires `vela-runtime[.exe]` **beside the CLI binary**, copies the
tree (skipping top-level `builds/target/.git`, never following symlinks) +
runtime + `export-report.json` (`main.rs:304-427`); `render-land` runs the CPU
offline landscape for the terrain under the scene camera and saves PNG via
`image` (`main.rs:156-195,201-293`). No `run/build/import/pack` subcommands.

### MCP server — `vela-mcp [workspace_root]`
Tokio main, rmcp stdio (`crates/vela-mcp/src/bin/vela-mcp.rs:6-25`). Tools
(12, `server.rs:88-236`): `vela_hardware`, `vela_project_info`,
`vela_list_entities`, `vela_get_entity`, `vela_list_assets`, `vela_read_asset`
(≤64 KiB UTF-8, `server.rs:22-23,340-347`), `vela_create_entity`,
`vela_scatter_trees` (≤1000), `vela_instantiate_prefab`, `vela_erode_terrain`
(≤64 passes), `vela_apply_preset`, `vela_scatter_rocks` (≤2000),
`vela_generate_terrain` — mutating tools support `dryRun` and save via
`Scene::save`. Sandbox: project canonical path must be under workspace root
(`server.rs:41-58`); prefab/asset paths must stay under `assets/`
(`server.rs:444-456`). Resources `vela://hardware|status|schema/project`
(`server.rs:692-735`); one prompt `build-scene`. The editor connects as a
*client* to external servers (`McpSession`, `app.rs:1460-1537`); the editor does
not host this server in-process.

### Benchmark — `vela-bench`
Offscreen `Rgba8Unorm` target, 1024px shadows, **MSAA 1× hardcoded**
(`vela-bench/src/main.rs:48-49`), synthetic coloured primitives only
(`main.rs:229-264`), CPU-encode + `device.poll` timing (`main.rs:78-94`).

## 6. Claims vs reality

Verdicts: **works-unverified** = complete code path + unit tests, never seen
running; **partial** = works within stated limits the docs underplay;
**broken/missing** = absent or contradicted by code. "Claim" quotes
`docs/OVERNIGHT_PROGRESS.md` (OP) / `docs/NEXT_SESSION.md` (NS).

| # | Feature | Claim (docs) | Reality in code (file:line) | Verdict |
|---|---|---|---|---|
| 1 | Terrain sculpting | OP:65-67 brush+smooth, Shift/Alt, one undo/stroke, "CPU-tested" | Real: tool `TransformTool::Sculpt` (`state.rs:120-123`); ray-march hit vs effective heightfield (`state.rs:2563-2608`); `apply_brush` raised-cosine / `apply_smooth` neighbour-blend (`terrain.rs:265-352`); deltas persisted per-entity `terrainDeltas` (`components.rs:147-152`), applied in mesh gen (`mesh.rs:148-150`) and renderer variants keyed by FNV hash (`renderer.rs:153-185`); one checkpoint per stroke (`state.rs:2383`). Unit-tested (`state.rs:5584+`). Never visually verified (OP:126-127, NS:43-49 "none GPU-verified"). Brush radius/strength are hardcoded (0.12/0.5, `state.rs:2641-2650`). | **works-unverified** |
| 2 | Rock/tree scatter | OP:96 tree scatter, OP:56-57 `vela_generate_terrain`, NS:44-48 seeded rock scatter done | Deterministic `scatter_placements` ≤2000 (`terrain.rs:195-243`), shared by editor (`state.rs:2295,2414`) and MCP (`server.rs:921-985,1042-1137`). BUT trees are 2 primitives each — cylinder trunk + sphere canopy, flat colours (`state.rs:2451-2507`) — and rocks are squashed spheres (`server.rs:954-982`). 1000 trees = 2000 extra entities baked into the JSON. Scatter ignores sculpt deltas (samples generated heights only via `generate_heightfield`, `terrain.rs:204` — rocks float/bury on sculpted terrain). | **partial** (placement real; looks are placeholder primitives) |
| 3 | Particles | OP:68-69 deterministic emitter sim, runtime instances + editor Play preview | Sim real: rate-accumulated spawn, seeded SplitMix, cap 4096/emitter (`particles.rs:75-76,127-154`), gravity/spread (`particles.rs:156-189`). Rendering is **instanced cubes through the normal mesh path** — "no dedicated pipeline yet" (`particles.rs:6-8`); runtime pushes one `RenderInstance{Cube}` per particle with fade smuggled via `emissive_factor` because shader emissive is `base_color × emissive_color` (`main.rs:2344-2367`; `scene.wgsl:898-899`). Editor Play mirrors it (`state.rs:1778-1828`). No soft sprites, no depth write control, no texture. Both showcase projects carry 2 emitters (scene count this audit). | **partial** (simulation real, presentation is glowing cubes) |
| 4 | Prefabs | OP:96-97 collect/append, editor Make Prefab, MCP instantiate | `collect_subtree`/`append_prefab` bake copies with remapped dense ids (`prefab.rs:23-131`); editor saves to `assets/prefabs/*.velascene` (`state.rs:2812-2841`); MCP `vela_instantiate_prefab` sandboxed to `assets/` (`server.rs:422-484`). **No link back**: instances never see source edits, no overrides, no nested-prefab semantics — the module doc admits "baked copies" (`prefab.rs:6-8`). Calling this "prefabs" oversells a subtree copy-paste-to-file. | **partial** |
| 5 | Audio audible | OP:53-55/83-84 `vela-audio` wired into runtime + Play; NS:35-37 "done" | Engine real: WAV-only decode PCM8/16/32+float32, 1–2 ch (`vela-audio/lib.rs:60-152`), linear resample (`:155-178`), stereo mixer with transient voices (`:284-459`), spatial gain/pan (`:211-250`), cpal F32/I16/U16 out with silent fallback (`:475-548`). Runtime decodes at cache build + per-frame `sync_audio` (`main.rs:2195-2224`); editor Play binds/syncs (`state.rs:1579-1877`). **Never listened to** — docs concede it (OP:126-127; `ENGINE_STATUS.md:89-96`); tests use zero-signal clips (`lib.rs:830-845`). MP3/OGG/flac/streaming/buses absent. Whole clips held in RAM (`lib.rs:10-11`). | **works-unverified** (audibility unproven; formats narrow) |
| 6 | Temporal stability (flicker) | OP:19-21 coverage mips + derivative cutout + A2C + alpha shadow, forest MSAA4; NS:33-34 "judge flicker in motion" still open | Mitigations real: true-coverage mips no alpha boost (`renderer.rs:3049-3058`, test `:3188-3222`); derivative-softened cutout in scene+AO prepass+shadow (`scene.wgsl:774-783,922-935`; `shadow.wgsl:69-80`); A2C only on cutout pipeline when MSAA>1 (`renderer.rs:562-566`). Remaining churn sources by construction: AO noise is static per-pixel with no temporal accumulation (`ao.wgsl:58-63`); SSR samples **previous frame** colour (admitted swim risk `renderer.rs:415-421`); cascade splits move with camera (blend bands only, `scene.wgsl:217-275`); vegetation thinning flips cards as distance changes (`culling.rs:79-82`). Docs themselves: stills "cannot judge temporal flicker" (`RENDERING_STATUS.md:76-78`). | **partial-engineered, unverified** — nobody has watched it move |
| 7 | Small-window clipping | NS:26-29 "fix clipping at small window sizes… top unverified surface"; OP:145-147 same | Window floor is 960×600 logical (`app.rs:232`); below that the OS won't shrink it, so "small window" already means ≥960. Inside: exact-size bars/rails (`ui.rs:70,189,421`), min-size docks (`ui.rs:487,823,2102`), settings window min 520×380 (`ui.rs:3628`). Panels scroll (`ui.rs:531,853`) so content shouldn't vanish, but there is **no layout test and no recorded small-window pass**; OP:145-147 lists it as remaining work #1. | **broken-unknown** (unverified; floor hides the worst cases rather than fixing layout) |
| 8 | Editor MSAA | OP:70-72 project sample count in editor viewport; NS:30-32 "still needs first launch" | Implemented *after* those docs were written: editor creates MSAA colour+depth from `msaa_samples` (1/2/4) and resolves into swapchain (`app.rs:283-318,732-736,764-766`); resize recreates both (`app.rs:421-446`); egui UI pass stays 1× (`app.rs:333`) correctly. `docs/RENDERING_STATUS.md:23,63` still says "editor runs at 1×" — **stale, contradicted by code**. No recorded editor launch with validation-error check (OP:113-115 claims launches "clean" on two projects but "visual layout still needs human eyes"). | **works-unverified** (docs lag code) |
| 9 | SSR reflections | OP:24-26 "real screen-space reflections (depth ray-march + previous-frame colour…); not ray tracing" | Real SSR: 44-step march + 4-step binary refine vs AO-prepass depth, edge/roughness/grazing confidence, sky fallback (`scene.wgsl:429-551`); history owned by renderer, copied post-scene (`renderer.rs:2637-2689`). Hard limits the claim underplays: **gated on AO being enabled** — `ssr_available` needs AO targets at full size and `ao_params.w` is 0 when AO off (`renderer.rs:2305-2313,2627-2635`), so disabling AO silently kills reflections; max march 28–70 m (`scene.wgsl:434`); off-screen = sky (honest, `scene.wgsl:426-428`); one frame of lag/swim by design. Marked "not GPU-verified" in `RENDERING_STATUS.md:65`. | **partial** (real SSR, AO-coupled, short range) |
| 10 | CPU renderer | OP:92-93 CPU landscape renderer + CLI `render-land`; `6fbcdca` editor proof render | `render_landscape` (`offline.rs:383-437`): single-terrain raymarch, sky gradient+sun glow (`:176-188`), horizon-march sun visibility floored at 0.35 (`:192-214`), height-band albedo grass/meadow/rock/snow (`:216-236`), water = sky-mirror Fresnel only, no terrain reflection (admitted `:261-264`), exp height fog, ACES+gamma (`:372-376`). Budget: ≤16,384² and ≤64 Mpx (`offline.rs:388-393`). Renders **no props, no trees, no scene meshes** — terrain + water plane only. Entry points: CLI `render-land` (`vela-cli/main.rs:156-195`), editor 640×360 proof (`state.rs:2786-2807`). Deterministic, tested (`offline.rs:463-527`). | **partial** (honest landscape proofer; not a CPU scene renderer) |
| 11 | Export runnable | OP:63-64 CLI `export`: validated copy + sibling runtime + report | `export_project` (`vela-cli/main.rs:365-427`): opens project, loads scene (fails export if unloadable), refuses output inside project (`:386-388`), requires runtime exe **beside the CLI binary** (`sibling_runtime`, `:317-327,389-394`), copies tree minus `builds/target/.git`, never follows symlinks (`:439-469`), writes `export-report.json`. Gaps: no packaging of a *specific* runtime build (whatever sits next to `cubes`), no .vela association/installer, output is "run the exe with the folder as cwd or arg" — runtime defaults project path to cwd (`main.rs:2658-2659`). Unit-tested with a fake runtime (`main.rs:574-621`); never run from a clean exported folder per docs. | **partial** (copy+guard real; "runnable" depends on operator keeping exe+folder together) |

### Cross-cutting harsh findings

1. **Showcase projects prove almost nothing about the content pipeline.**
   Direct count this audit: Dark Fantasy Village = 176 entities, **0 asset
   meshes, 0 textured materials**, 172 primitive meshes (103 cube/39 sphere/
   29 cylinder/1 terrain), 1 directional light, 42 emissive materials, 2 particle
   emitters. Emerald Horizons = 100 entities, **0 asset meshes, 0 textured
   materials**, 96 primitives, 1 light, 2 emitters. Both are flat-colour
   primitive scenes by construction — see RENDERER.md §5.
2. **Point/Spot lights are dead ends.** `LightType::Point/Spot` exist in the
   format (`components.rs:373-380`) and editor, but `scene_directional_light`
   skips them (`scene_adapter.rs:108-110`) and the shader has one directional
   term only. A village lit by point-light windows glows via *emissive
   material*, not lights (§ RENDERER consequences).
3. **Wind/translucency only trigger on asset filenames.** `vegetation_wind`
   matches substrings in the GLB path (`wind.rs:12-25`); primitive trees/rocks
   (asset = `None`) get wind 0 in editor (`app.rs:1400-1411`) and runtime
   (`main.rs:1832-1841`), and leaf translucency is gated on `wind > 0`
   (`scene.wgsl:830`). All scatter/primitive vegetation is static and opaque.
4. **`vela-ecs` + zero bench tests** mean two workspace members exist only on
   paper (§1, §4).
5. **Docs drift:** `RENDERING_STATUS.md:23,63` (editor MSAA), test counts
   (OP:33 vs 431 actual), and `ENGINE_STATUS.md §0` (kept as a dated audit —
   honest, but a reader must use §2 to know what changed) all lag the tree.
