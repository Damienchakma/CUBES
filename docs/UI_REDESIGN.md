# CUBES editor UI redesign (Aero Glass chrome + asset browser)

Status: **code complete, CPU-verified** (237 `vela-editor` tests, 40 `vela-core`
tests, `cargo check --workspace`, clippy on `vela-editor` clean apart from one
pre-existing `app.rs` lint). One real 1280×720 capture of an intermediate build
exists; the final build could **not** be re-captured because the machine's GPU
entered a lost state during this work (`nvidia-smi`: "GPU is lost", adapter
enumeration fails). No GPU runs were attempted after that.

## What was actually wrong

Captured at 1280×720 before the change
(`docs/screenshots/baseline_assets_1280x720.png`):

1. **Top bar** was two rows tall (88 pt: menu row + workspace/transport row).
2. **Bottom dock height** had no relation to the workspace height. The stored
   height (367 pt in the local profile) was used verbatim at 720p, leaving the
   centre viewport about 250 pt tall.
3. **Bottom dock chrome consumed the dock.** The dock sat in the centre column
   (between hierarchy and Inspector, ~611 pt wide at 1280×720). Inside it the
   tab row wrapped onto two lines (11 tabs at 14 pt with 10/6 padding + stray
   leading icons), followed by a full-width search row, a full-width import
   row, a separator, and a footer: ~330 of the 367 pt were chrome, ~70 pt was
   left for the asset grid.
4. **Asset browser layout**: a fixed 170 pt "Favorites" tree column whose links
   wrapped into a ragged stack, and 76×86 px cards painted with a hard-coded
   11-character name cut. The one `Favorites` column plus the tiny grid area is
   what read as "icons stacked vertically in an oversized column".
5. **Thumbnails** decoded the full-resolution texture through
   `vela_renderer::decode_texture_file` (including KTX2/HDR) on first sight, for
   every visible image, and cached an unbounded `HashMap<String,
   Option<TextureHandle>>`.
6. **Panel frames** always added 3 pt outer + 12 pt inner margins around a
   bottom panel; egui 0.37 places bottom-panel content at the edge of the
   available rect and then wraps the frame, so the framed bottom dock hung
   below the status bar and hid it.

## Design tokens (`design::tokens`)

One palette/scale is defined in `apps/vela-editor/src/design.rs` and consumed by
`design::apply` and every component below, so egui widgets, dock cards, the top
bar and the asset browser agree.

| Group | Tokens |
| --- | --- |
| Spacing | `SPACE_3 = 6`, `SPACE_4 = 8` (plus the existing `SPACING_*` 4/8/12/18) |
| Radii | `RADIUS_XS = 4`, `RADIUS_SM = 6`, `RADIUS_MD = 8`, `RADIUS_LG = 11`, `RADIUS_PILL = 10` |
| Strokes | `STROKE_HAIRLINE = 1.0`, `STROKE_ACCENT = 1.5` |
| Chrome metrics | `TOP_BAR_HEIGHT = 46`, `STATUS_BAR_HEIGHT = 24`, `DOCK_TAB_HEIGHT = 30`, `PANEL_OUTER_MARGIN = 4`, `PANEL_INNER_MARGIN = 10` |
| Asset browser | `ASSET_CELL_WIDTH = 104`, `ASSET_CELL_HEIGHT = 98`, `ASSET_GAP = 8`, `ASSET_LIST_ROW_HEIGHT = 24` |
| Type | existing Fira roles: caption 11 / small 12 / body 14 / section 13 / panel title 15 / wordmark 16; compact dock tabs 10.5, tab chips 12 |

`tokens::Tokens` (returned by `tokens::dark()` / `tokens::light()` /
`tokens::of(is_dark)`) holds:

- **Dark (deep-sea glass)**: backdrop `rgb(8,15,20)`, glass panel
  `rgb(19,32,41)`, chrome gradient `rgb(26,46,59) → rgb(15,28,38)`, cards
  `rgba(255,255,255,12)`, card hover `rgba(140,214,240,30)`, hairlines
  `rgba(150,214,236,30)` / `rgba(150,214,236,72)`, text `rgb(232,242,246)`,
  muted `rgb(150,172,184)`, accent `rgb(56,168,216)`, accent hover
  `rgb(92,196,238)`, accent text `rgb(128,208,242)`, soft accent
  `rgba(56,168,216,44)`.
- **Light (pale sky glass)**: backdrop `rgb(190,208,219)`, glass panel
  `rgb(240,246,249)`, chrome gradient `rgb(246,251,253) → rgb(213,230,239)`,
  text `rgb(18,36,47)`, accent `rgb(16,128,178)`.

How the tokens are applied:

- `apply()` sets `panel_fill = backdrop` (the root canvas behind the floating
  cards), glass `window_fill`, aqua window/menu strokes, radii, softer control
  padding (9×4, 6 pt item gap, 22 pt interact height).
- `paint_chrome()` paints a vertical glass gradient (egui mesh) with a top
  highlight line, an accent wash under the top edge and a hairline.
- `panel_frame()` draws a dock as a rounded glass card: 4 pt outer gap, 10 pt
  inner margin, 11 pt radius, translucent teal fill, aqua hairline, soft drop
  shadow.
- `dock_host_frame()` + `paint_bottom_glass_card()` are the bottom-dock
  variant: zero host margins so the panel's driven height is what it occupies,
  rounded top corners, flush bottom edge above the status bar, gloss + accent
  lines.
- Components restyled with the tokens: `panel_heading_with_icon` (accent tile +
  title + hairline), `dock_tab_button` / `dock_tab_button_small` (glass chips
  with accent underline; also used for Inspector tabs), `tab_button`,
  `pill_tab_button_tooltipped` (workspace pills), `nav_row_button`,
  `status_pill`, `primary_button` / `primary_icon_button`, `property_section`
  cards, `state_card` (framed empty/loading/error states), `paint_svg_icon_at`.

### Icon painting fix

`design::draw_svg_icon_at` paints through `Ui::put`, which advances the layout
cursor. Inside a custom-painted chip/card whose own allocation already advanced
the cursor, the next sibling was placed on top of the icon (this made the first
chip tab overlap every following tab). `design::paint_svg_icon_at` paints the
same icon texture with `Image::paint_at` and never touches layout; all new
custom-painted widgets use it.

## Layout architecture

- **Top bar — one row, 46 pt** (`menu_bar`): identity (cube + CUBES + project
  name + dirty dot), menus, workspace pills, then the right cluster (transport,
  theme, AI/MCP status, undo/redo). 12 pt buttons, 8 pt horizontal padding,
  6 pt gap.
  `top_bar_metrics` measures every group with the live fonts;
  `top_bar_plan` degrades in order: truncate project name (floor 72 pt) →
  icon-only Play → collapse pills into one `Workspace` menu → overlay toggles
  to icons → hide the workspace strip → hide menus → hide the project label.
  The right cluster and transport always stay visible. Play mode uses the same
  46 pt bar.
- **Glass dock cards**: tool rail (left), Scene hierarchy, Inspector, bottom
  dock and status bar. Left/right panels keep their existing `resizable(true)`
  behaviour; dragging is still persisted by `record_dragged_panel_size`.
- **Bottom dock lives in the centre column** between hierarchy and Inspector
  (egui panel behaviour, unchanged).
- **Viewport-share cap**: the bottom dock may never exceed 40 % of the
  workspace height (`workspace = window height − 46 − 24`):
  `bottom_max_height = clamp(workspace × 0.4, MIN_BOTTOM_HEIGHT,
  MAX_BOTTOM_HEIGHT)`. The stored height is untouched (`bottom_clamped` marks
  it); widening the window restores it. The panel's `.max_size()` is this cap,
  so drags stop at the cap too.
- **Default bottom height** (`vela-core::FixedDockLayout::default`) is now
  270 pt (was 190 pt): at 1080p the dock gets 270 pt; at 720p it is capped to
  260 pt (40 % of 650 pt), which leaves a ~390 pt viewport.
- **Drag recording**: `record_dragged_panel_size` records on pointer release
  only when the panel's size actually differs from what the layout drove this
  frame (`is_panel_resize`, > 2 pt). The previous extra "pointer must be on the
  separator at release" test was removed: a drag that hit the new 40 % cap ends
  with the pointer far from the edge, and the on-separator check silently
  dropped exactly those drags. A plain click never changes the panel size, so
  it still records nothing (the no-ratchet guarantee documented in
  `EDITOR_PANEL_RESIZE_FIX.md` is preserved by the size predicate).
- **Status bar** is a slim 24 pt strip with the chrome gradient's bottom colour,
  visible again because the bottom dock no longer overlaps it.
- **Viewport toolbar** is now two compact glass chips — "Perspective · Lit ·
  Shadows · GI · Snap · Grid" on the left and "Focus · selection · Move/Rotate/
  Scale" right-aligned — instead of one strip that clipped at ~580 pt.
- **Settings**: unchanged. Settings → **AI & Automation** (`SettingsTab::Mcp`)
  stays the single place for MCP / AI configuration.

## Asset browser

`asset_browser()` in `apps/vela-editor/src/ui.rs` was rewritten. It borrows the
scanned cache out of the state (`state.assets.take()`), renders against it, and
applies collected `AssetAction`s after restoring the cache (so it never clones
the file cache per frame).

**Toolbar (one row):** search field (flexes to the leftover width after the
measured widths of the controls; Esc clears), sort combo (`Name A–Z`, `Name
Z–A`, `Size largest first`, `Size smallest first`, `Type`), type-filter combo
(`All`, `Textures`, `Models`, `Audio`, `Scenes`, `Scripts`), `Grid` / `List`
view toggle, Rescan icon button.

**Breadcrumb row:** clickable `res://` + segment chips, "· whole-project
search" hint while searching, item / match count on the right.

**Sidebar** (folder tree + favorites): shown when the browser is ≥ 540 pt wide
(so it is visible at 1280×720: 583 pt body, 168 pt sidebar, 3 grid columns) and
hidden below that, where breadcrumbs are the navigation. Favorites are glass
chips for `res://`, `scenes`, `assets`, `textures`, `models`, `materials`,
`audio`, `sounds`, `scripts` — only those that exist in the project. The tree
lists folders only: chevron toggles expansion, the row navigates (and expands
ancestors). Selecting a favorite or folder fills the breadcrumb and the grid.

**Responsive grid (`asset_grid_view`):** `cols = max(1, floor((available +
8) / (cell + 8)))`, `cell = min(104, available)`. Entries are chunked into
rows and each row is an explicit horizontal run of fixed-width cards, so cards
wrap left-to-right by measured width and can never stack one-per-row. A
1280×720 dock (583 pt body) fits 5 cards; 360 pt fits 3; 300 pt fits 2.

Each **card** (104×98) is a rounded translucent glass tile with hover shadow,
top gloss line, a recessed 62×54 preview well, a thumbnail or kind-tinted SVG
glyph, an uppercase extension badge (`PNG`, `JPG`, `GLB`, `LUA`, …) on the
preview, and a single-line ellipsized name. Folder cards show a folder glyph in
a soft aqua disc, the folder name and "N items". Selected cards get an accent
border and accent-tinted fill. Folders come first, then files.

**List mode** (`asset_list_view`): 24 pt rows with header (`Name`, `Type`,
`Size`, `Modified`); columns drop out as the width shrinks (Modified < 600,
Size < 430, Type < 330). Modified is formatted `YYYY-MM-DD` (UTC) by a small
civil-from-days helper.

**Thumbnails** (`decode_asset_thumbnail`, `EditorState::asset_thumbnail`,
`asset_card_thumbnail`):

- Only PNG / JPEG / WebP (the `image` feature set of the workspace); KTX2, HDR,
  BMP, TGA keep their glyph.
- Refused before decoding: files > 12 MB (`ASSET_THUMBNAIL_SOURCE_MAX_BYTES`),
  headers with an edge > 8192 px, non-files, unreadable data; the decoder's
  allocation limit is capped at 256 MB.
- Decoded with `image::DynamicImage::thumbnail` to at most 72 px
  (`ASSET_THUMBNAIL_PX`) and uploaded as one egui texture.
- Lazy: only decoded when the card intersects the scroll clip rect and the
  per-frame budget (3, `ASSET_THUMBNAIL_DECODES_PER_FRAME`) still has room.
- Cached in `EditorState::asset_thumbnails` (failures cached as `None`), LRU
  bounded by `design::ThumbnailCache` to 96 entries / 72×72×4×96 bytes
  (`ASSET_THUMBNAIL_CACHE_ENTRIES`); evicted keys drop their texture handles.
  Cleared on project open/create.

**Selection:** `asset_selection: BTreeSet<String>` plus `selected_asset` as the
primary (last clicked) entry so existing single-selection commands still work.
`click_asset()` implements plain click (replace), Ctrl/Cmd-click (toggle) and
Shift-click (range through the anchor in the current display order).
`select_asset()` keeps both in sync; clicking empty space clears.

**Context menu:** files — Open, Locate in file manager, Copy `res://` path,
Copy file name, Show in folder, Refresh; folders — Open folder, Locate in file
manager, Copy `res://` path, Refresh.

**Drag and drop:** every card/row calls `dnd_set_drag_payload(path)` with the
project-relative `String` path; existing OS file-drop import and the typed
Import path + Import button (footer, Enter submits) keep working.

**States:**

- No project open → framed card "No project open".
- Project open but no scan yet → spinner + "Indexing project files…" (repaint
  requested).
- Scan failed (`asset_scan_error`, set by `refresh_asset_database`) → error
  card + Retry scan.
- No files in project → "No project files yet".
- Search with no match → "No matching files" + Clear search / Show all types.
- Type filter empty in folder → "No … assets in this folder" + Show all types.
- Empty folder → "This folder is empty" + Go to project root.

**Footer:** `Import` label, path field, `Import` button; on the right the
primary selection name (or "N selected"), an Open button for the selected
asset, and the item count ("N of M files in view").

## Verification

Commands run (CPU only for the final state):

- `cargo test -p vela-editor` → **237 passed, 0 failed** (includes 12 new tests:
  top-bar fit/priority, tab-row mode, 1280×720 tab-strip width measurement,
  bottom-dock 40 % cap, dock splitter drag, asset listing/sorting/filtering,
  whole-project search, grid column wrapping, label formatting, token palette
  ordering, asset multi-select modifiers, bounded thumbnail decoding).
- `cargo test -p vela-core` → **40 passed, 0 failed**.
- `cargo check --workspace` → passes.
- `cargo clippy -p vela-editor --all-targets --no-deps -- -D warnings` → the
  only error is a pre-existing lint in `apps/vela-editor/src/app.rs:1426`
  (`let…else` could be `?`, file untouched by this change). With
  `-A clippy::question_mark` the whole crate (bin + tests) is clean.
  (`cargo clippy -p vela-editor` without `--no-deps` is currently blocked by
  lint errors in `crates/vela-physics`, which another workstream is editing.)
- `rustfmt --edition 2024 --check` on the four changed Rust files → clean.

### Screenshots

- `docs/screenshots/baseline_assets_1280x720.png` — before, 1280×720, captured
  with the hardware adapter.
- `docs/screenshots/ui_redesign_1280x720.png` — **intermediate** build,
  1280×720, hardware adapter gone, captured with `--software` (dx12 software
  WARP). It shows the single-row top glass bar, glass dock cards, the compact
  status bar, the two-chip viewport toolbar, the new asset browser (tab chips,
  measured toolbar with search/sort/filter/Grid/List, FAVORITES + FOLDERS
  sidebar, breadcrumb, folder cards with name + item count, Import footer), and
  a visibly larger viewport. **Known defects visible in this capture** (fixed
  afterwards in code, not re-captured): only seven of the eight bottom tabs fit
  because the icon tab row is 701 pt wide in a 551 pt strip (it overflowed,
  which also widened the dock's content rect and made the sidebar show at
  583 pt with the old 700 pt threshold), and the sort/filter combos clipped at
  the right edge.

### Verified vs unverified (final state)

Verified by automated tests / headless egui frames:

- Top-bar fit decision and breakpoint behaviour.
- Bottom-dock 40 % viewport-share cap at 720p/1080p, stored height untouched,
  splitter drag growth within the cap.
- Tab-strip fit at 1280×720: measured icon row 701 pt, compact 10.5 pt text
  row ≤ 551 pt available → `TextOnly` mode (no wrap, no overflow). The test
  `bottom_tab_strip_fits_the_1280x720_dock_width` measures the real Fira fonts
  in a headless `egui::Context`.
- Asset collection, sorting, type filter, whole-project search, grid column
  formula, formatting, selection modifiers, thumbnail decode limits.
- Whole workspace compiles; all tests pass.

**Not verified after the GPU was lost (final-state visual confirmation):**

- The final rendered look of the 1280×720 / 1920×900 editor: the compact
  text-only tab row, the measured toolbar widths, the sidebar at the 540 pt
  threshold (3 columns + sidebar at 1280×720), the footer widths, and the
  two-chip viewport toolbar were not re-captured.
- Real thumbnail rendering in a running editor (the bounded decoder is unit
  tested on a 160×80 PNG; the texture upload/LRU path is only compile-checked).
- Interactive behaviour in the live app: multi-select clicks, context menus,
  drag payloads, folder navigation, search, list mode, empty/error states,
  resizing docks and restart persistence.
- Light theme under the new tokens.
- 1920×900 / 1600×900 captures (not taken).

## Remaining gaps / follow-ups

- Re-run captures once the GPU is available (1280×720, 1920×900, light theme,
  list mode, a folder with image thumbnails) and check the tab row, toolbar
  and footer widths on screen; tune `ASSET_SIDEBAR_MIN_WIDTH` (540 pt) if the
  3-column grid next to the sidebar feels tight at 1280×720.
- Asset view mode, sort, type filter and selection are in-memory only (not
  persisted in preferences, which would need a schema bump in `vela-core`).
- Drag payloads are emitted (path `String`) but nothing consumes asset drops in
  the viewport/hierarchy yet.
- Thumbnails for KTX2/HDR and other textures still fall back to glyphs.
- `record_dragged_panel_size` now records any release where egui's panel size
  moved > 2 pt from the driven size; this is covered by the drag test and the
  click-safety tests, but was not re-tested interactively.
- The pre-existing clippy lint in `app.rs:1426` and the in-progress
  `vela-physics` clippy errors were left untouched.

## Files changed

- `apps/vela-editor/src/design.rs` — `tokens` module, glass chrome, restyled
  components, `paint_svg_icon_at`, dock-tab chips, `state_card`,
  `dock_host_frame` / `paint_bottom_glass_card`, updated token tests.
- `apps/vela-editor/src/state.rs` — `AssetSort`, `AssetKindFilter`,
  `AssetViewMode`, asset thumbnail limits and `decode_asset_thumbnail`,
  selection/modifier helpers, thumbnail LRU, scan error state, new tests.
- `apps/vela-editor/src/ui.rs` — single-row top bar (`top_bar_metrics`,
  `top_bar_plan`), bottom-dock sizing and host shell, tab-row fit, viewport
  toolbar chips, inspector tabs, rewritten asset browser, tests.
- `crates/vela-core/src/preferences.rs` — default bottom dock height 190 → 270.
- `docs/UI_REDESIGN.md`, `docs/screenshots/ui_redesign_1280x720.png`,
  `docs/screenshots/baseline_assets_1280x720.png`.

## Hardware-GPU verification (after recovery)

Real editor captures on the RTX 3060 Ti (Vulkan) with the final built binary:

- `docs/screenshots/ui_final_1280x720.png` (57 FPS): single-row glass top bar,
  left scene tree, dominant centre viewport, right Inspector, bottom glass asset
  browser with sidebar, breadcrumb, search/sort/filter and horizontal folder
  cards (no vertical icon stacking).
- `docs/screenshots/ui_final_1600x900.png` (52 FPS): the same layout at a
  larger window, showing the asset browser adapting to the wider dock and the
  viewport expanding to the largest practical share.

Interactive list mode, light theme, thumbnail streaming and drag payloads remain
compile/test-verified only; those states still need a hands-on pass.
