# Editor UX audit (current tree)

## Layout and dock management
- Single-row 46 pt glass top bar with measured fit/degradation
  (`design.rs`, `ui.rs`), left tool rail + outliner, dominant centre viewport,
  right Inspector with Object/World/History tabs, bottom dock (Assets, Console,
  Profiler, Animation, Script, Debugger, Renders, Terrain).
- `design::tokens` defines dark/light palettes, radii, spacing, chrome and
  asset-card metrics; dock cards use translucent fills, subtle borders and
  rounded corners. Bottom dock is capped at 40 % of workspace height so the
  viewport stays dominant; widths/heights persist via `crate::preferences`.
- Verified hardware-GPU captures after the redesign:
  `docs/screenshots/ui_final_1280x720.png` (57 FPS) and
  `docs/screenshots/ui_final_1600x900.png` (52 FPS) on `IBL Test` (Vulkan).
  Both show the single-row bar, glass cards, status bar and horizontal asset
  cards (no vertical icon stacking).

## Asset browser
- Responsive grid/list modes, folder sidebar, breadcrumbs, search across the
  whole project, sort (`AssetSort`), type filter (`AssetKindFilter`), multi-select
  with Ctrl/Shift, context menus, lazy bounded thumbnail decode (PNG/JPEG/WebP,
  12 MB / 8192 px input limits, 72 px output, 96-entry LRU), empty/loading/error
  states, import footer, and a drag payload.
- Root cause of the original vertical icon stacking: custom SVG icons were
  painted in a way that moved egui's layout cursor, combined with an unbounded
  dock width; fixed by `paint_svg_icon_at` (does not advance the cursor),
  measured horizontal wrapping, and dock width constraints.

## Verified behaviour and remaining gaps
- 240 editor unit tests pass (`cargo test -p vela-editor`), including tests for
  top-bar fit, tab-row fit at 1280×720, 40 % dock cap, splitter drag, asset
  listing/sort/filter/search, grid-column wrapping, selection modifiers,
  bounded thumbnail decode and persistence of the asset view mode.
- Verified visually: 1280×720 and 1600×900 hardware-GPU captures
  (`docs/screenshots/ui_final_1280x720.png`, `ui_final_1600x900.png`).
- **Hardware-GPU verification (2026-12-28, fresh release build, `Tropical Jungle`,
  offscreen `--capture` runs):** light theme (`darkTheme=false`), list mode
  (`assetViewMode=list`) and grid mode were A/B captured at 1280×720, 1600×900
  and 1920×1080. Light theme raises the mean frame luminance from ~56 to ~178
  (top bar ~228); list vs grid changes 26,020 pixels inside the bottom dock
  (full-width columnar rows vs four side-by-side cards). The single-row 46/47 pt
  top bar, fixed hierarchy (343 px) and inspector (~317 px), and bottom dock
  (271 px at 720p — under the 40 % cap; 292 px at 900p/1080p) hold at all three
  resolutions with no clipped or stacked controls.
- Added `--asset-dir <res:// folder>` to the editor CLI (with parser unit test)
  so a capture can open a specific asset folder. `editor_thumb_f12.png` opens
  `assets/imported/polyhaven/models/fern_02/textures` in grid mode for 12
  frames: 1,356 saturated preview-well pixels (>40 chroma) from the decoded JPG
  thumbnails vs 98 in the root folder (folder glyph only), confirming bounded
  thumbnail streaming on the RTX 3060 Ti (47.3 °C, 945 MiB).
- View mode, sort and kind filter persist per user in
  `EditorPreferences::layout` (validated and clamped on load; migration-safe
  for older schema-3 files), and the viewport is a hover-only drop target that
  consumes asset browser drag payloads to place glTF/GLB models or open scenes.
  Unit tests: `asset_browser_view_sort_and_filter_are_persisted`,
  `dragging_a_model_asset_onto_the_viewport_places_it_in_the_scene`.
- **Still not verified interactively on hardware:** the live egui drag gesture
  itself (a Windows desktop focus-contention prevented reliable double-click /
  drag input into the editor window during automated OS-input tests), DPI
  changes, and thumbnail streaming past the first decode budget frame on a
  folder with hundreds of images. These are the remaining UX follow-ups.
