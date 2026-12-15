# Overnight progress — 2026-12-15 forest + editor fix cycle

> Removal note (2026-12-15, later directive): the Nature Forest project was
> deleted entirely — it was converted Unity asset-store content with no
> licence evidence. Historical entries below mentioning it are records of
> work done at the time, not current state. See
> `docs/reports/nature-forest-removal-2026-12-15.txt`. Emerald Horizons is
> the showcase now.

Supervisor cycle: grass LOD, foliage flicker, fog, water SSR, editor UI
redesign, then CPU validation. Full evidence:
`docs/reports/forest-and-editor-fix-cycle-2026-12-15.txt`.

## Implemented (CPU-validated, not GPU-verified)

- Grass: 96-card cap and 12 m cutoff removed in editor and runtime; shared
  stable-hash distance thinning (full to 24 m, ~30% at 100 m, ~9% at 420 m)
  in `vela-renderer`, so no circular pop boundary.
- Flicker: coverage-true alpha mips, derivative-softened cutout in scene and
  AO prepass, alpha-to-coverage on the foliage pipeline (runtime MSAA),
  alpha-tested shadow pass, forest manifest MSAA 4.
- Fog: fixed backwards sky sampling in `apply_fog`, analytic height
  integral, forest density 0.00085 / sky blend 0.35 / falloff 0.055.
- Water: real screen-space reflections (depth ray-march + previous-frame
  colour history, edge/roughness confidence, sky fallback). Procedural
  canopy fake deleted. Not ray tracing.
- Editor: Frutiger Aero tokens, aqua application bar, functional workspace
  tabs, left tool rail, framed viewport toolbar, hierarchy counts.

## Validation actually run (CPU only)

- `cargo fmt --all` clean; `cargo check --workspace --all-targets` Finished.
- `cargo test --workspace`: 375 passed, 0 failed.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- Release editor + runtime compiled (not launched).
- Forest scene re-parsed: 113,703 entities, new fog values, valid JSON.

## GPU tests performed

The authorised two-run validation (2026-12-15) is complete; see
`docs/reports/forest-fix-validation-2026-12-15.txt`. Forest: 9.20 ms avg,
6,550 instances, MSAA 4x. AO Test byte-identical to its validated capture.
No device-lost or driver error. A refused-command list (no shutdown/
reboot/sleep ever, no driver/clock/power changes) now governs all sessions.

## Later commits (continuous session)

- `85e4596` World Lab terrain: deterministic heightfield generator in
  `vela-scene` (`TerrainParams`, island falloff, bilinear sampling),
  `PrimitiveKind::Terrain` + renderer mesh with computed normals, editor
  AddTerrain command/menu/inspector entry. Runtime cull walk moved from a
  hash map to a dense grid array (the 420 m walk was 3.72 ms/frame).
- `35378c3` Audio: new `vela-audio` crate (WAV decode, tested stereo mixer,
  spatial gain/pan, cpal output with silent fallback) wired into the
  runtime through the existing `AudioSource` components.
- MCP: `vela_generate_terrain` tool with range validation, dry-run mode and
  peak height derived from the canonical generator; unit-tested.

## Later commits, continuous session (CPU-side while the user games)

- `b626e92` Editor Play mode now loads and runs the project's Lua scripts
  (same binding rules as the runtime; inputs from the play keys).
- `05e2a35` CLI `export`: validated project copy + sibling runtime +
  `export-report.json`, refusing output inside the project.
- `42dc97a` + `68e5124` + `007d294` Terrain sculpting: per-vertex height
  deltas in the scene format, brush + smooth modes in the editor
  (Shift lowers, Alt smooths, one undo per stroke), shared generator math.
- `39eeb35` Particles: deterministic emitter simulation in `vela-scene`,
  component + inspector fields, runtime instances and editor Play preview.
- `c2519d1` Editor viewport renders at the project's MSAA sample count
  (MSAA colour+depth resolved into the swapchain). Compiles and tests pass;
  first editor launch still owes the visual check.
- `6b7d174` Six artistic environment presets (Emerald Horizons, Misty
  Mountains, Oceanic World, Classic CGI, Dreamscape, Alien Planet) in
  `vela-scene`, applied from the World inspector.
- `66932aa` MCP `vela_apply_preset` with dry-run, alongside the earlier
  `vela_generate_terrain` and `vela_scatter_rocks` tools.
- `ac89beb` Per-entity terrain seed/resolution/island parameters end to end
  (scene fields, renderer mesh variants, inspector, MCP).
- `dc1e5d2` Lua `vela.set_visible`, `vela.destroy`, `vela.play_sound`;
  the runtime refreshes its render cache from the scene change set, so
  script moves/hides/destroys are visible in the game.
- `35378c3`/`5fd9f08` Audio: `vela-audio` crate (WAV, mixer, spatial
  voices, cpal) in the runtime and in editor Play mode.

Every slice above: `cargo clippy -- -D warnings` clean and the full
workspace suite green at each commit (420+ tests).

- `c2519d1` was followed by `d075065` (wide-entity grid bypass fixing a
  16M-triangle overdraw on Emerald Horizons), `debee35` (stamp-array dedup
  + benchmark present-mode fix; forest re-measures 6.42 ms, cull 2.57 ms),
  `f9090eb`+`821f228` (CPU landscape renderer + CLI `render-land` + the
  original Emerald Horizons showcase project + forest provenance audit),
  `6fbcdca` (editor CPU proof render), `8b10110`/`5dffa26` (thermal
  erosion in editor and MCP), `39eeb35` predates this list but sits below,
  `17291e0` (MCP tree scatter), `ad5c458` (prefabs: collect/append in
  `vela-scene`, editor Make Prefab, MCP `vela_instantiate_prefab`), and
  the Renders gallery tab in the editor. A read-only reviewer pass over
  the renderer/audio/runtime changes produced eight majors, all fixed in
  `a731390` (audio >2ch stride, terrain seed-0/key normalization,
  canonical fallback on mesh-cap refusal, offline non-square sampling,
  runtime grid/descendant refresh, scene→physics transform sync, particle
  emitter pruning, hidden-at-load visibility via rebuild).
- The provenance audit found Nature Forest is converted Unity asset-store
  content with no licence evidence anywhere; local `main` was 86 commits
  ahead of origin. It stays local-only for benchmarking. Emerald Horizons
  (100% CUBES-generated primitives) is the distributable showcase and
  loads in Rust, CPU-renders, and measured 0.77 ms/frame on the GPU after
  the grid fix.

## GPU verification while the user slept (2026-12-15 night, short controlled runs)

- Editor launched on Emerald Horizons (MSAA 4× project) and on Nature
  Forest: alive and responding at 25–30 s, clean close, no validation
  errors in captured logs. Visual layout still needs human eyes.
- Emerald Horizons runtime (30 frames): after the grid-overdraw fix,
  0.77 ms average, 78,820 triangles. Before the fix it measured 58.55 ms
  and 16.24M triangles — large terrain bounds were inserted into thousands
  of grid cells and drawn once per cell (see PERFORMANCE_REPORT).
- Nature Forest re-measured after fixing a benchmark present-mode bug
  (surface stayed Fifo): 6.42 ms average, cull 2.57 ms with stamp dedup.
- AO Test capture byte-identical to the validated reference after the
  shadow-alpha change; IBL maps re-dumped and match the CPU replica at
  the same tolerances as 2026-12-04 (prefiltered worst 0.61%, BRDF 0.84%).

Still unverified: editor visual layout, flicker in motion, sculpt/scatter/
particles/audio on screen, Emerald Horizons composition judgement.

## Complete-product mission additions (2026-12-15 night, later directive)

- Nature Forest removed entirely (project, importer tools, screenshots,
  forest-specific reports; see `docs/reports/nature-forest-removal-2026-12-15.txt`).
  Emerald Horizons is the showcase; the Dark Fantasy Village project was
  generated the same night (176 entities, primitives only) and measured
  1.03 ms/frame with its Lua ritual firing in-engine. Five cinematic
  stills were captured with the new `--camera-position/target/fov`
  runtime flags after correcting the village night grade to authored
  Gradient values (Atmosphere mode had rendered bright day sky).
- Design research landed in `docs/design/` (six briefs). Implemented from
  it: AI Studio removed from the workspace tabs (now Settings → AI &\n  Automation; MCP button stays contextual in the toolbar), pill workspace\n  tabs, filled status pills, settings nav rows, gloss top-edge lines,\n  named radius/type tokens, single tool home (rail), reduced-effects mode\n  (Settings → Appearance), gallery thumbnails, Retro Dark Fantasy preset.
- Reviewer pass #2 (renderer/audio/runtime) landed eight majors, fixed in\n  `a731390`. Editor launches clean on Emerald Horizons and on no-project\n  after the UI slice; visual judgement still belongs to the user.

## Remaining / next

1. Launch the editor when the GPU is free; walk every workspace tab, the
   tool rail, sculpting and scatter; verify the MSAA viewport path and the
   Frutiger Aero redesign on screen; fix clipping.
2. Judge foliage flicker in motion (editor Play or runtime free camera).
3. The standing `0xc0000409` editor crash investigation stays open.
4. Terrain per-entity `size_m`/height are still scale-driven (seed,
   resolution and island shape are per-entity since `ac89beb`).
