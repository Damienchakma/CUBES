# GPU visual pass — 2026-12-16 (first actual-screen captures)

Health: RTX 3060 Ti detected, driver 621.47, 38.6 °C idle, 1.17/8 GiB.
No power/driver/settings changes made. Release runtime rebuilt from
HEAD `028d112` tree (includes ColliderShape fix, point/spot lights).

## emerald-runtime.png (Emerald Horizons, default camera, 78,820 tris)
- Renders correctly (Vulkan, shadows, fog) but the default camera is
  low and far: composition is flat, ground washed pale by fog +
  terrain paint, mountains are white fog silhouettes, horizon has a
  dark sea band. Sky gradient smooth (no obvious banding).
- Verdict: functional, not a hero shot. Needs an establishing camera.

## village-hero.png (Dark Fantasy Village, cam (0,7,60)→(5,14,-60), 55°, 39,040 tris, 279 inst, 16 textures/21.3 MiB)
What works: procedural textures clearly visible (stone voronoi walls,
shingle roofs, timber), amber windows glow, fog/atmosphere reads,
tower centred between the two Presence heads, sky gradient smooth.

Defects (visual gate < 4/5 until fixed):
1. Presence heads: black spheres with flat pink discs — eyes are
   small offset dots, halos slice through the sphere like caps.
   Needs symmetric eye placement on the front surface + halo ring
   oriented facing the village, behind/around the head.
2. Houses look floaty: foundation skirts vanish into near-black
   ground; downhill sides hover. Ground/street is featureless dark
   purple (terrain paint invisible at this exposure).
3. Foreground roof (bottom centre) crops the frame — camera too
   close to a roofline. Street-level hero would compose better.
4. Lantern pools are faint pinpricks (point intensity 14 reads weak
   at this exposure/distance); centre street light pool barely reads.
5. Tower windows tiny; spire finial pink dot competes with eyes.

Rough scores (0–5): composition 3.5, lighting 3, materials 3.5,
architecture 2.5, atmosphere 4, originality 4, renderer demo 3.

## Runtime bench bug found
`--benchmark-hidden` hangs forever (CPU spin, 0% GPU): hidden window
never receives redraws, benchmark frame counter never advances.
Visible mode works. Fix owed: request redraws in benchmark mode or
don't hide the window during benchmarks/screenshots.

## Iteration 1 (same day, village-hero-2..6 + final)
- Presence rebuilt: symmetric proud eyes + 16-segment halo rings
  clear of silhouettes. Foundations sampled from terrain corners
  (old tops were buried at every house). Lanterns 20, windows 11,
  moon +25%, ambient +20%. Scene camera locked to the verified
  hero pose (-6,9,66) -> (6,12,-55), 42 deg FOV (hero-final.png
  from the default camera matches the override capture).
- Remaining nits: moor ground very dark/flat in foreground; halo
  segmentation visible (reads as retro-CGI styling); tower windows
  small. Gate scores now ~ composition 4, lighting 3.5,
  materials 3.5–4, architecture 3.5, atmosphere 4.5, originality 4.5.
- EDITOR BUG (P0): `vela-editor --project <path>` hangs blank-white
  before first frame (starter scene without --project renders
  fine; reproduced Emerald + Village). Diagnosis launched.

## Daytime captures (emerald-establishing + 3 templates)
- Emerald establishing: mountain terrain sheets FLOAT with visible
  edges above a harsh dark sea band; ground washed pale by fog +
  terrain paint. Needs sheet overlap/sea rim fix + fog/exposure down.
- Coastal: reads clearly (sand island, pier, palms, sparkle water)
  but distant/pale-pink sand, sea disc edge line in foreground.
- Canyon: beige-on-beige washout; stepped buttes + grey river ribbon
  barely separate. Worst of the four — saturation/fog/exposure fix.
- Alpine: snow paint + pale base + fog = everything white; cabins/
  pines/tarn present but tiny. Base colour must deepen so snow only
  lands on high flat faces.
- Common cause: daytime presets too foggy/bright with pale authored
  bases. Calibration iteration launched (generators only).

## Editor matrix (fresh profile, maximized 1936x1048)
- Studio/worldlab/renderlab/gamestudio captures: single app bar,
  workspace pills switch layouts; World Lab inspector shows
  Beginner guide + preset pills + Sky gradient fields; Render Lab
  column shows camera position/target/FOV + Vista/Stills chips,
  atmosphere picker, proof size chips, queue button, honest
  terrain-only captions; Game Studio auto-opens Script dock.
- Inspector with Main Camera selected: Transform units + revert
  icons, Camera controller/FOV/Near/Far slider+numeric rows,
  Components footer (Transform cannot be removed, Camera Remove).
  Empty state: scene summary card (328 entities, env line, quick
  actions to existing commands only).
- Command Palette (Ctrl+K): centered, searchable, category+shortcut
  hints (Editor Settings listed). Settings window: nav rows with
  icons, Appearance (theme, reduced effects, UI scale chips),
  AI & Automation (trust/enable, env-name-only storage, transport
  stdio), footer Reset/Cancel/Apply, × close — pilot spec met.
- Outliner (default layout): 328 nodes, filter, Add/Make prefab/
  Group, type icons per row, hover eye/lock. NOTE: persisted user
  layout from older sessions can hide the outliner (Reset Layout
  in View/Settings->Interface restores defaults).
- Editor viewport grade differs from runtime (no bloom/post in
  editor — known task 2.6); village windows read dim in editor.

## Gameplay (windowed runtime, .NET CreateNoWindow launch)
- Spawn view: HUD banner "Walk to the village square" (Lua
  objective text), stone house + Presence + tower motes particles.
- Walk (W 6s, scancode-injected): view advances toward tower,
  dead tree foreground — movement + grounding work live.
- Runtime windowed now paints (present-mode fix verified live);
  console-window launches obscure the view (use CreateNoWindow).
- Full chain (square → E lanterns → ending) not yet driven by
  automation; needs a human/recorded playthrough with mouse-look.

## Offline parity (offline-village.png, CPU render-scene)
- 960x540, samples 4 + 4 bounce, 21 s release CPU: framing matches
  realtime hero (scene camera), 220 textured materials sampled,
  tower stone texture reads BETTER than realtime (bounce/ambient).
- Differences: visible per-pixel grain at 4 samples (denoise/more
  samples for finals), thinner fog, greener ground cast, lantern
  pool stronger. Qualitative parity is real; numeric comparison
  test still owed (task 2.2 remainder).

## Small-window defects (editor-small-window.png, 1100x650 physical)
- App bar right cluster OVERLAPS workspace pills; Game Studio pill
  clipped off-edge (estimate-based pill spacer under-measures).
- Viewport squeezed to a sliver; inspector mostly off-screen;
  bottom dock below fold. §2.2 panel-collapse breakpoints were
  deferred in the app-bar slice — fix launched (measured fit +
  breakpoint clamping without mutating persisted widths).

## Next captures owed
- Emerald establishing shot (elevated camera override).
- Village street-level + rooftop + close-up material shots after
  art iteration; editor viewport (parity + UI screenshot matrix).
- Templates (Coastal/Canyon/Alpine) runtime loads.
- Gameplay: HUD + lantern interaction + audio (audible check by user).
