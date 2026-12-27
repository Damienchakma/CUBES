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
- 237 editor unit tests pass (`cargo test -p vela-editor`), including tests for
  top-bar fit, tab-row fit at 1280×720, 40 % dock cap, splitter drag, asset
  listing/sort/filter/search, grid-column wrapping, selection modifiers and
  bounded thumbnail decode.
- Verified visually: 1280×720 and 1600×900 hardware-GPU captures.
- Not yet verified interactively on hardware: list mode toggle, light theme,
  thumbnail streaming on a large asset folder, drag payload consumption (drop
  payloads are produced but not yet consumed by the viewport), and DPI changes.
- Highest-priority UX follow-up: consume asset drag payloads for placement and
  persist view mode / sort / filter in preferences.
