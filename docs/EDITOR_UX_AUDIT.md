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
- **Correction to earlier capture notes (2026-12-29):** the earlier layout
  captures predate the fixes below. Their measured hierarchy width (~343 px at
  1280×720) was not the stored 270 pt dock; it was the result of content
  overflow and the dock-width ratchet fixed below. Those captures need to be
  retaken once the GPU is available again (see blocked note at the end).
- **In-process egui event-injection verification (2026-12-29, 248 editor
  tests).** The live UI (`ui::show`) is now driven by synthetic `egui::RawInput`
  pointer/keyboard/time events in-process, with asset cards addressed by
  stable widget ids (`ui::asset_card_id`) and the window modelled the way
  egui-winit reports it (native scale on the viewport, zoom owned by the
  editor, physical window converted to points). New tests:
  - `live_asset_cards_sense_drags_and_payloads_reach_the_viewport` — moves,
    presses, drags across the dock gap and releases a real `assets/hero.glb`
    card over the viewport; asserts the `String` payload is carried mid-drag
    and the model entity is placed and selected.
  - `double_clicking_a_folder_then_a_model_opens_them_through_the_live_ui` —
    single click only selects; the second click enters `assets`, lists its
    real files; enters nested `assets/textures`; double-clicks the model card
    in grid and in list mode to place it.
  - `dpi_and_ui_scale_changes_keep_hit_testing_and_layout_in_points` — starts
    at 1280×720 logical on a 150 % monitor (1920×1080 physical), changes DPI
    to 200 % (2560×1440), to 125 % (1600×900), then editor UI zoom 1.5 at
    125 % (1.875 px/pt, 1280×720 logical at 2400×1350 physical); every frame
    has the right pixels-per-point and full 1280×720-point layout, and
    double-clicking cards still opens/navigates at the fractional scale.
  - `clicks_and_modified_inspector_rows_never_resize_the_docks` — opens the
    model through the live UI, asserts stored `(hierarchy, inspector, bottom)`
    stay `(270, 320, 270)` and the viewport rectangle stays exactly unchanged
    (x 342–960 at 1280×720) across selection changes, grid/list switches and
    clicks.
  - `dragging_the_hierarchy_splitter_persists_the_new_width` — drags the real
    hierarchy resize edge +48 pt: width persists, viewport follows, a
    following plain click leaves the dragged width alone.
  - `asset_browser_resolves_nested_folders_through_the_directory_tree` —
    nested folder lookup and root fallback.
  - `injected_gesture_events_run_double_click_and_drag_sequences`,
    `the_ui_gesture_argument_parses` — stage machines and CLI parsing for
    automated captures.

### Root causes found and fixed by the live tests
1. **Live asset drag-and-drop was dead.** Cards were created with
   `Sense::click()`. `Response::dnd_set_drag_payload` only publishes a payload
   when `drag_started()` is true, and click-only widgets never report a drag
   start, so the browser never carried a payload. Cards now use
   `Sense::click_and_drag()` through one `asset_card_slot` helper with stable
   `("asset_card", path)` ids. The direct `drop_asset_onto_viewport` unit test
   could not catch this because it bypassed the egui gesture.
2. **Folder navigation always showed the project root.** `FileSystemCache::scan`
   stores only the root in `cache.directories` and nests children under
   `DirectoryCache::dirs`, while `collect_asset_entries` looked the folder path
   up directly in `cache.directories`, missed, and fell back to the root. The
   breadcrumb updated while the grid still listed root folders. Added
   `find_asset_directory` (tree walk) for folder listing and the Favourites
   presence check. The old `sample_asset_cache` fixture built a flat map and
   masked the mismatch; the new test uses the nested shape.
3. **DPI scaling was applied twice.** egui 0.37 computes pixels-per-point as
   `zoom_factor * native_pixels_per_point`. The editor called
   `Context::set_pixels_per_point(window.scale_factor * ui_scale)`, which
   egui turns into `zoom = pixels_per_point / old_native`; the new native
   factor from egui-winit then multiplied it again. On a 150 % display the
   first frame used 2.25 px/pt instead of 1.5, and every DPI change produced
   one double-scaled frame. Replaced with `sync_ui_scale`, which sets only
   the zoom factor (project UI scale × preference scale, clamped 0.5–3.0) and
   leaves monitor DPI to egui-winit. Covered by
   `dpi_changes_do_not_double_apply_the_scale_factor` (1.5 on the first frame
   at 150 %, 2.0 after 150→200 %, 1.25 after 200→125 %, 1.875 at UI zoom 1.5
   on 125 %).
4. **Inspector rows overflowed the 320 pt dock** and egui widened the panel
   off-screen (inner width 289 → 311.9 after Transform → 344.9 after Mesh;
   panel 320 → 375.9):
   - `design::property_row` let the widget take the whole remaining width and
     only then appended the 26 pt revert icon, so every *modified* row
     overflowed by 26 + 7 = 33 pt. It now reserves the icon slot before
     bounding the widget UI.
   - `vector3_editor` (X/Y/Z labels + three `DragValue`s at 9 pt padding, 7 pt
     gaps) overflowed long rows such as Position/Emissive factor. It now uses
     compact 2 pt padding/spacing inside a scope.
   - `slider_numeric_row` gave the `Slider` only 67.9 pt for "Alpha
     threshold", but a `Slider` always asks for `spacing.slider_width` (100 pt)
     regardless of its container, and the old 48 pt floor ignored the revert
     icon reserve. Each row now sets `ui.spacing_mut().slider_width` to its
     exact flex remainder and shrinks the label column in steps (112 → 88 →
     64 pt, truncated when narrow). After fixes every row fits 289 pt and the
     Inspector stays exactly 320 pt.
5. **Hierarchy search row overflowed by 7–8 pt every frame.** The filter
   `TextEdit` took the full available width and the close button was appended
   after it. `Panel::show` expanded its stored outer rect (270 → 277), and on
   pointer-down/released frames the old drive skipped, letting it grow another
   7 pt per frame; pointer release then recorded the inflated width. The field
   now reserves the clear button (when shown), the close button and spacing.
6. **Dock widths ratcheted on every click.** `drive_panel_size` skipped
   whenever any pointer button was down or had just been released, not only
   during a panel-resize drag, and `record_dragged_panel_size` treated any
   outer-rect difference as a user resize. Content-driven overflows were
   therefore recorded as new widths: hierarchy 270 → 291 → 305 → 326 → 340 →
   361 and inspector 320 → 356, making rows jump under the cursor between the
   two clicks of a double-click (list-row double-click failed). Drive now
   skips only when the panel's own resize-handle id is dragged
   (`ctx.is_being_dragged(resize_id)`), and `finish_panel` pins the stored
   outer rect back to the layout-driven size on every non-drag frame while
   recording only on the resize handle's `drag_stopped()` frame. Real drags
   persist (both bottom and hierarchy splitter tests pass); plain clicks never
   resize.
7. **Bottom dock content overflowed the 720p dock.** The asset-browser toolbar
   reserved label-text estimates for its two combo boxes (underestimating
   `ComboBox::width(136/96)` by ~58 pt), pushing List/rescan past the right
   edge; and the sidebar's fixed FAVOURITES header plus a minimum-height
   folder-tree scroll area exceeded the ~125 pt body height, pushing the
   footer and bottom panel frame down (panel top drifted 443 → 474 → 500 px
   in successive frames, shrinking the visible dock and moving the viewport
   bottom by 26 px). The toolbar now reserves the real control widths and the
   sidebar has one scroll region for favourites + folder tree. Asset-browser
   content stays within 590 pt width and bottom_panel state stays at its
   driven 260 pt height.

### Automated capture hook for the next hardware run
`vela-editor --ui-gesture <double-click|drag>:<res folder or file>` injects
that pointer gesture into the editor's own `egui::RawInput` after the named
asset card has been painted, using the same stable card ids and the viewport
rect; it never synthesizes OS input, so desktop focus cannot block it. It logs
`injected ui gesture ... complete` when the release frame has settled.
Planned bounded captures after the GPU is available again (Tropical Jungle,
`boulder_01_1k.gltf`):
- 1280×720 physical, `--ui-scale 1.0`, `--capture-frames 16`,
  `--ui-gesture drag:...` (1280×720 logical points).
- 1600×900 physical, `--ui-scale 1.25`, same (1280×720 logical points at
  1.25 px/pt).
- 1920×1080 physical, `--ui-scale 1.5`, same (1280×720 logical points at
  1.5 px/pt).
- 1280×720 and 1920×1080 physical, `--ui-scale 1.0`,
  `--ui-gesture double-click:assets/imported/polyhaven/models/boulder_01`
  (folder enter; `--asset-dir assets/imported/polyhaven/models`).

### Hardware verification blocked (2026-12-29): GPU lost
After the first test capture (`editor_live_drag_1280x720.png`, taken before
the folder-tree/toolbar/panel fixes; it showed the breadcrumb at `boulder_01`
while the grid still listed root folders, which exposed root cause 2, and its
gesture did not complete), the RTX 3060 Ti became unavailable during the next
bounded run. `nvidia-smi` reported: `Unable to determine the device handle for
GPU0: 0000:0A:00.0: GPU is lost. Reboot the system to recover this GPU` and
`No devices were found`; wgpu only saw the Microsoft Basic Render Driver and
the non-software editor refused to start. The blocked error-dialog process was
terminated. In line with the safety rules no further GPU workloads were run
and no GPU, driver, clock, display or Windows configuration was touched. Last
successful telemetry before the loss was 36.72 °C, 581 MiB, 48 % utilisation
during the 1280×720 capture. The three resolution/DPI captures and the
double-click capture listed above remain **unverified on hardware** until the
machine is rebooted; the 248 editor tests (CPU-only, software/egui in-process)
are the current verification evidence.
