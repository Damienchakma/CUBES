# CUBES editor — art direction (single source of truth)

> **2026-12-20 - direction change.** The Frutiger Aero language is retired
> for CUBES. The editor is moving to a grounded, professional native-tool
> interface: dark graphite and blue-gray surfaces, one restrained blue
> accent, professional typography and iconography, minimal decoration (no
> gradient chrome, glass cards or glowing panels). Godot's usability and
> layout discipline is the inspiration; CUBES keeps its own identity. The
> reference image supplied on 2026-12-20 is the visual target. Sections
> below that describe Frutiger Aero materials are research history, not
> instructions.

Status: **supersedes** `DESIGN_RESEARCH.md`, `FRUTIGER_AERO_ART_DIRECTION.md`,
`UI_COMPONENT_SYSTEM.md`, `BRYCE_INSPIRED_CREATIVE_WORKFLOW.md`,
`RENDERING_ART_DIRECTION.md` and `RETRO_DARK_FANTASY_ART_DIRECTION.md` as the
editor-UI authority. Those files remain useful research history (Bryce
workflow steps, renderer capability map, Retro Dark Fantasy preset values);
where they conflict with this document, **this document wins**. Machine-
readable values live in `tokens.json` beside this file; behaviour (windows,
docks, panels, DPI) lives in `UI_SPEC.md`. This file governs *what things
must look like and why*.

Basis (read 2026-12-15): `apps/vela-editor/src/design.rs` (661 lines),
`apps/vela-editor/src/ui.rs` (5,120 lines — `show`, `menu_bar`,
`editor_toolbar`, `hierarchy_panel`/`hierarchy_row`, `object_inspector`,
`world_inspector`, `bottom_panel`, `render_gallery`, `asset_browser`,
`console`, `profiler`, `animation_timeline`, `script_editor`,
`viewport_panel`, `status_bar`, `settings_window`, `mcp_settings`,
`command_palette`, welcome/template/help/about/project windows),
`crates/vela-core/src/preferences.rs` (`FixedDockLayout`,
`EditorPreferences`, `McpServerConfig`), `crates/vela-scene/src/components.rs`
(`ComponentKind`), `crates/vela-core/src/project.rs` (`RenderSettings`),
`apps/vela-editor/src/app.rs` (`ui_pixels_per_point`),
`crates/vela-scene/src/environment.rs` (incl. the now-existing
"Retro Dark Fantasy" preset — an earlier brief predates it).

Web research note: `websearch` failed in this pass (HTTP 402 on all queries).
Direct `webfetch` succeeded and was used to verify: Fira Sans + Fira Mono
OFL 1.1 licences and static TTF availability on Google Fonts (METADATA.pb +
OFL.txt fetched), egui_dock 0.23 docs (latest targets egui 0.38 — see
UI_SPEC unverified registry), and resvg/usvg licensing (MIT/Apache-2.0).
Everything else editor-layout related is from prior in-repo research and the
code itself. Unverified claims are flagged inline and collected in Appendix A.

## 0. The defects this spec exists to kill (S1/S2, UI-D1..D9)

The user rejected the current editor UI after reviewing screenshots S1/S2 in
the mission brief. Numbering below follows the brief's symptom list; these
nine defects are the acceptance targets. Every later section names the
defects it fixes.

| ID | Defect (as reported) | Ground truth in code today |
|---|---|---|
| D1 | Three stacked bars across the top (menu bar + toolbar + workspace row read as separate products; project name printed twice) | `menu_bar` 36px (`ui.rs:68`) + `editor_toolbar` 48px (`ui.rs:185`), both `menu_frame` but still two panels; project name at `ui.rs:174` **and** `ui.rs:200` **and** status bar `ui.rs:3543` |
| D2 | Tiny unlabelled rail icons (52px rail, 26px stroke glyphs, meaning only on hover) | `tool_rail_panel` (`ui.rs:419`), `icon_button` 26px (`design.rs:417`), tooltip-only labels |
| D3 | Flat 176-node outliner list, unexplained row icons, `v`/`>` text buttons, always-on eye/lock buttons eating the row | `hierarchy_row` (`ui.rs:660`): type icons only Camera/Light/Mesh/Node (4 of 11 component kinds), `small_button("v"/">")`, two always-visible 26px icon buttons per row, no generated-scene grouping |
| D4 | Empty inspector: "Nothing selected / Choose an object in the scene hierarchy." and nothing else | `object_inspector` empty branch (`ui.rs:867-874`), `design::empty_state` with no action slot |
| D5 | Full-width unmovable settings slab: two boxed columns inside a boxed window, no visible close affordance, anchored so it cannot be put where the user wants it | `settings_window` (`ui.rs:3613`): `Window` with no `.open()` (no title-bar close button), `anchor(CENTER_CENTER)`, nested `surface_frame` boxes for sidebar and content, bare `ui.button("Apply"/"Cancel")` |
| D6 | Text-only renders gallery; CPU renders have no progress and cannot be cancelled | `render_gallery` (`ui.rs:2243`) is thumbnail-capable since a later pass (96×54 `ui.image`) but still a single-column row list with no grid, no queue, no progress; `state.render_landscape_proof()` is synchronous with a no-op progress callback and a hard-coded `cancel=false` |
| D7 | Bare `X` buttons with no label, tooltip or undo affordance | `small_button("X")` removes components (`ui.rs:1783`); window `×` behaviour inconsistent per window |
| D8 | Generic flat grey-tool look: gloss claimed in comments, never drawn; five unnamed radii, spacing literals at call sites | `design.rs:131-133` says "glossy" but fills are flat; `gloss_top_line` exists (`design.rs:38`) yet is painted on only two bars |
| D9 | Same icon set for everything: asset browser maps png→Node, audio→Light, scene→Camera (`asset_icon`, `ui.rs:2432`), so rows explain nothing | 19 glyphs total in `design::Icon`; no terrain/water/sky/material/render/AI icons at all |

A cosmetic refresh is explicitly rejected. The fixes below are structural:
one app bar, grouped outliner, content-filled empty states, a real window
system, a real icon pipeline, and a token system an engineer cannot bypass
accidentally.

---

## 1. Design tokens (summary — `tokens.json` is normative)

Implementation home: `apps/vela-editor/src/design.rs`. Rule: **no colour,
spacing, radius, type size or duration literal anywhere else in
`ui.rs`**. Existing values are kept (hues were right); gaps are marked
*new* and must land in `design.rs` first.

### 1.1 Colour roles

| Role | Dark | Light | Reduced-effects |
|---|---|---|---|
| Accent (identity) | `#129EBE` | `#129EBE` | same |
| Accent muted (active fill, dark) | `#0A6E8C` | `#129EBE` | same |
| Accent text on dark *(new)* | `#57C8E8` | `#129EBE` | same |
| Panel | `#122C36` | `#E6F5F8` | same |
| Raised | `#1C4250` | `#FCFEFF` | same |
| Hover | `#266870` | `#C8ECF2` | same |
| Border | `#3A7A8C` | `#9CD0DA` | same |
| Border strong *(new)* | `#5EA3B8` | `#7FBECD` | same |
| Input well | `#0E2630` | `#FFFFFF` | same |
| Text / muted | `#E8F8FA` / `#94C0CA` | `#10323C` / `#527A84` | same |
| Disabled text / fill *(new)* | `#7FA8B4` / `#16333F` | `#8AA3AB` / `#DDEEF2` | same |
| App bar | `#0D5C74` | `#B0E0EA` | flat (no gradient) |
| Selection fill | accent @120 | accent @120 | accent @70 |
| Warning / Error / Success | `#E8A840` / `#E2606E` / `#48B676` | same | same |
| Viewport chip | `rgba(14,64,80,205)`, text `#F0FCFE`, accent `#8CE0EE`, muted `#A0C8D2` | same glass | opaque `#1C4250` (dark) / `#FCFEFF` (light) |

Rules:
- Accent is the **only** saturated decorative colour on chrome. Semantic
  colours appear only as status (pills, dots, error text) — never as fills
  for panels or buttons.
- Dark is the identity theme (deep ocean glass, never neutral grey). Light
  is pale aqua glass (`#E6F5F8` panel), never plain white/grey.
- `#129EBE` on dark `#122C36` is for ≥14pt semibold text, icons and strokes
  only. Small accent text on dark uses `accentTextOnDark #57C8E8` *(new)*.
  Contrast gate in §7: ≥4.5:1 body text, ≥3:1 large text/UI graphics,
  verified against these pairs before the palette is called done.
- Selection alpha stays ≤120 (70 reduced) so selected rows stay readable.

### 1.2 Spacing, radii, strokes, elevation

Spacing (pt): `xs 4 / sm 8 / md 12 / lg 18 / xl 24 / 2xl 32`, plus named
`gapItem 7`, `padButton (10,6)`, `padChip (10,6)`, `rowHeight 24`. The first
four, `gapItem` and `padButton` exist or are literal-but-consistent in
`design.rs` today (`SPACING_*`, `item_spacing (7,7)`, `button_padding
(10,6)`); `xl/2xl` and the rest are *new* named constants. Panel padding is
`md 12` (`panel_frame`), window margin 10, menu margin 8 — keep.

Radii — exactly three values plus pill: `control 8` (buttons, inputs, icon
buttons, viewport chip), `surface 6` (panels, windows, menus, cards),
`inset 4` (thumbnails, reduced-effects controls — `design.rs` already
flattens control radius to 4 in reduced mode; keep that), `pill =
height/2` (status pills, workspace pills). This kills D8's five unnamed
radii (8/7/6/4/8 at scattered sites).

Strokes: hairline/border 1pt everywhere; focus ring 2pt (see §2); drag
indicator 2pt; separators are 1pt lines counted in panel rhythm.

Elevation (egui cannot blur behind glass — translucency is fill+tint only):

| Tier | Surfaces | Shadow | Border | Fill |
|---|---|---|---|---|
| 1 Docked | hierarchy, inspector, bottom dock, status bar | none | 1px hairline seams | opaque panel |
| 2 Window | floating windows, menus, popovers | offset (6,10), blur 24, alpha ~90 *(new: set `visuals.window_shadow`)* | 1px border token | glass: panel colour @242 (dark) / @245 (light) |
| 3 Overlay | viewport chips, toasts, render progress | offset (0,2), blur 8, alpha ~70 *(new)* | 1px accent/border | strongest glass (chip token) |
| Tooltip | hover text | none | 1px border | opaque input well |

Docked panels are **never** translucent: text must never sit over the
moving 3D view. Glass is for floating/overlay surfaces only. This is the
core Aero translation rule (§2).

### 1.3 Motion

Tokens: `instant 0ms / micro 80ms / standard 120ms / expanded 200ms`,
easing cubic-out (`cubic-bezier(0.2,0.7,0.3,1)`). Honest constraint: egui
`Window`/`Panel` have no open/close transitions and most widgets change
state instantly — that is acceptable and preferred over fake animation.
Animate only: progress bars, spinners, animation playhead, and (where
custom-painted) hover crossfades via `ctx.animate_bool_with_time`.
Reduced-effects: all durations 0. No spring libraries, no window zoom/pop.

### 1.4 Type scale and UI scale

Point sizes never change with UI scale; `app.rs:1635`
`ui_pixels_per_point = os_scale_factor × clamp(user_ui_scale, 0.5, 3.0)`
does the raster scaling (user scale = project `ui_scale` × preference
`ui_scale`, `app.rs:582-591`). Effective pixels = pt × that product.

| Role | pt @100% | @125% | @150% | @200% | Weight | Use |
|---|---|---|---|---|---|---|
| Caption | 11 | 13.8px | 16.5px | 22px | Regular | counts, badges, hints |
| Small | 12 | 15px | 18px | 24px | Regular | secondary labels, status bar |
| Body/Row | 14 | 17.5px | 21px | 28px | Regular | default text, outliner rows |
| Button | 14 | 17.5px | 21px | 28px | Medium | buttons (toolbar buttons currently 12 — migrate to Button role or document Small-on-button exception in `design.rs`) |
| Section | 13 | 16.3px | 19.5px | 26px | SemiBold | property section headers |
| Panel title | 15 | 18.8px | 22.5px | 30px | SemiBold | panel headings |
| Dialog title | 19 | 23.8px | 28.5px | 38px | SemiBold | window/dialog headings only |
| Wordmark | 16 | 20px | 24px | 32px | Bold | CUBES logo text, the single branding exception |

Layout consequence: at 200% on a 1280×720 display the *point* viewport is
640×360. Panels must collapse (UI_SPEC breakpoint rules) instead of
shrinking type below these sizes. Never solve small screens by dropping
below Caption 11.

---

## 2. Frutiger Aero as a language (not a palette)

Frutiger Aero (Vista/7-era Aero glass, Wii-era gloss, Web 2.0 aqua) is
CUBES' house language because it is optimistic, wet-looking, nature-lit
technology — and because `design.rs` already committed to it. It is a set
of *material rules*, not "make it blue". An engineer applies it as follows.

### 2.1 The five language rules

1. **Aero glass frames the work, never replaces it.** Translucent tinted
   glass belongs on window frames, the app bar, menus and viewport
   overlays (tiers 2–3). The client area of docked panels is calm opaque
   fill (tier 1). Vista did exactly this: glass frame, quiet document.
2. **Gloss is edge light, not gradients everywhere.** The era's signature
   is one hard 1px highlight along the top inner edge of every raised
   surface (`design.rs:36-45` `gloss_top_line`: white @90 dark). That line
   plus a slightly lighter raised fill *is* the gloss. The infamous
   mid-control "gel button" split gloss is forbidden.
3. **Aqua discipline.** One saturated accent (`#129EBE`), aqua-tinted
   neutrals in both themes, sun-yellow reserved for warnings. If a surface
   needs colour to explain itself, the design is wrong.
4. **Humanist type, sentence case.** No tracked all-caps eyebrows, no
   condensed/techno faces. Helper text is always muted Small with a plain
   one-line explanation (pattern already in `world_inspector`).
5. **Natural motifs live in the 3D view, not in chrome.** No bubbles,
   lens flares, aurora stock art or wallpaper behind panels. Motifs
   (water, leaves, sky) belong to rendered scenes and to CUBES-generated
   imagery in welcome/templates/gallery only.

### 2.2 Which surfaces get glass, which get flat (normative)

| Surface | Material | Why |
|---|---|---|
| Application bar (single, §UI_SPEC) | Glass gradient (§2.3) + edge light | The one continuous Aero frame around the whole window |
| Floating windows (Settings, dialogs, palette) | Tier-2 glass fill alpha 242/245, 1px border, shadow, edge light on header | Window glass over the editor |
| Menus / popovers / context menus | Tier-2 glass | Same family as windows |
| Viewport chips & overlays | Tier-3 glass, chip token `rgba(14,64,80,205)` | The one legitimate "over the scene" glass; alpha ≥200 kept so text survives bright skies |
| Docked panels (outliner, inspector, bottom dock) | **Flat opaque** panel fill, hairline seams | Text over moving content = unreadable; Aero client areas were calm |
| Buttons/inputs/sliders/rows inside panels | Flat fills + edge light only on raised buttons | Data-entry surfaces stay quiet; gloss is rationed to chrome |
| Status bar | Flat panel fill, filled pills for state | Persistent peripheral vision; no glass, no gradient |
| Tooltips | Opaque input well | Must read over anything |

### 2.3 Exact recipes per component state

egui `Button`/widget fills are flat; two-stop gradients therefore require
a small custom painter: allocate the widget rect, paint two horizontal
rects (top half / bottom half, optionally a 3-stop 25/50/25 blend) clipped
to the rounded rect, then draw text/stroke. Stop-to-stop luminance ratio
must stay ≤1.12 so text contrast never depends on gradient position.
Tokens encode every stop (`tokens.json → glass.buttonGradient`).

**Application bar** (only full-width gradient in the product):
dark `#106A86 → #0D5C74`, light `#C4EAF2 → #B0E0EA`, 1px accent bottom
border, edge-light line at top (dark white@90 / light white@170).
Reduced: flat app-bar colour, no edge light.

**Buttons** (raised, custom-painted or flat fallback):

| State | Dark | Light | Edge light | Text |
|---|---|---|---|---|
| Rest | `#1F6E8C→#155E7A` (fallback flat `#1C4250`) | `#FFFFFF→#E6F5F8` | yes | text token |
| Hover | `#2A7E9E→#1B6E8C` | `#FFFFFF→#C8ECF2` | yes | text token |
| Pressed | `#0E4A63→#155E7A` (inverted) | `#C8ECF2→#E6F5F8` | no | text token |
| Selected/active | flat `#0A6E8C` | flat `#129EBE` | yes | white (dark) / white on accent (light) |
| Disabled | flat `#16333F` | flat `#DDEEF2` | no | disabledText |
| Focus (keyboard) | any of the above **+ 2px `#129EBE` ring, 1px outside rect, radius+1** | same | as state | as state |

**Primary button** (exactly one per surface — Apply, Play, Create):
rest `#17A9CC→#0F8CAE`, hover `#22BCE0→#129EBE`, pressed `#0B7B9C→#0F8CAE`,
disabled flat `#9CD0DA` with muted text, white text otherwise, SemiBold.
Primary is a *role*, not a colour sprinkled by hand.

**Inputs / sliders / combo boxes:** flat input-well fill always. No
gradient, no gloss, ever. Hover: border→borderStrong. Focus: 2px accent
ring. Disabled: disabledFill + disabledText. Slider track = input well,
filled portion = accentMuted (dark) / accent (light), thumb = raised fill
+ 1px border + edge light.

**Rows (outliner/asset lists):** rest transparent; hover raised fill;
selected accent @120 (70 reduced) + 1px accent stroke inset; drag-over
target: 2px accent line on the insertion edge (not a whole-row outline);
disabled/hidden: mutedText name, italic for hidden entities.

**Tabs:** workspace pills — inactive transparent + text token, hover
raised, active flat accentMuted/accent + white SemiBold text, radius =
pill. Dock tabs (Inspector Object/World, bottom dock) keep the existing
underline `tab_button` (`design.rs:272`) — underline is correct *inside*
a panel header and wrong for top-level navigation (D1/D5). Settings
sidebar uses filled `nav_row_button` (`design.rs:293`, already correct —
keep, never underline).

**Status pills:** true filled pills (already implemented,
`design.rs:309`: semantic colour text on same-colour @46 fill, 1px
semantic stroke, radius half-height). Palette stays semantic-only.

**Viewport chip:** existing tokens, radius 8, padding (10,6), 1px accent
stroke, edge light added on top edge. Reduced: opaque raised fill.

Forbidden everywhere: gradients on text/inputs/sliders/tabs; fake blur
behind panels (egui cannot do it — do not approximate with stacked
translucent frames); shadows heavier than tier definitions; nature
photography/bubbles/flare in chrome; copying Vista artwork, Segoe UI, or
Microsoft copy verbatim. Principles only, all CUBES art original.

---

## 3. Typography

**Decision: Fira Sans** (proportional) with **Fira Mono** (monospace).

- Why: both are humanist sans faces in the Frutiger/Meta lineage — open
  apertures, calligraphic stroke endings, the airy proportions Segoe UI
  carried in the Aero era — without Segoe's proprietary licence or
  Frutiger's Linotype licence. Fira Sans was designed for Mozilla's
  Firefox OS by Carrois Apostrophe; it reads as technology-and-nature
  optimism, not as a developer-tool grotesque. Rejected: Inter and
  Source Sans 3 (excellent, but neo-grotesque/neutral — they would make
  CUBES look like every other 2020s dev tool, defeating D8), Open Sans
  (humanist and OFL, acceptable fallback if Fira proves problematic, but
  blander), and any system-font dependency (Segoe UI is Windows-only and
  non-redistributable as an embedded asset).
- Licence (verified 2026-12-15 by fetching both OFL texts from the
  google/fonts GitHub repo): SIL Open Font License 1.1, Mozilla
  Foundation/Telefonica S.A. (Fira Sans, ©2012–2015) and Mozilla
  Corporation/Telefonica S.A. (Fira Mono, ©2012–2013). OFL permits
  embedding/bundling with the copyright notice and licence text included;
  fonts must not be sold standalone and must stay under OFL.
- Legal sourcing path (exact): download the **static** TTFs from
  `https://github.com/google/fonts/tree/main/ofl/firasans`
  (`FiraSans-Regular.ttf`, `-Medium`, `-SemiBold`, `-Bold`, `-Italic`)
  and `.../ofl/firamono` (`FiraMono-Regular.ttf`, `-Bold`) — static
  instances, **not** the variable fonts used by some other families
  (egui's text rasteriser handles static weights reliably; variable-font
  instance selection is unverified — Appendix A). Place them in
  `apps/vela-editor/assets/fonts/`, copy each family's `OFL.txt` beside
  them, credit both in the About window and any NOTICE file, and embed
  with `include_bytes!`. Keep egui's bundled default fonts appended as
  fallback families for emoji/symbols/CJK.
- Weight implementation: egui does not synthesize bold. Register each
  static weight as its own font family (`FiraSans`, `FiraSans-Medium`,
  `FiraSans-SemiBold`, `FiraSans-Bold`, `FiraMono`, `FiraMono-Bold`) and
  select through a `design::text(size, weight)` helper / `FontId`
  constructors. `RichText::strong()` alone is **not** sufficient once a
  custom family is registered — audit call sites (`panel_heading`,
  `category_header`, wordmark) during implementation.
- Sizes/weights per scale: §1.4 table. Sentence case everywhere. Numbers
  (FPS, coordinates, sizes) use Fira Mono or right-aligned tabular
  figures; Fira Sans has proportional figures by default, so numeric
  columns must not jitter — use Monospace family for those readouts.

---

## 4. Iconography

### 4.1 Style specification (one original, single-author set)

- **Grid:** 24×24 viewBox; artwork inside the 2..22 safe area on all
  sides; optical overshoot allowed only for circles/arcs (±0.5).
- **Construction:** stroke 2.0px at 24 (round caps/joins) *and* filled
  silhouette forms — primary shapes are filled, with at most one
  secondary detail either knocked out (transparent) or drawn at 55%
  fill-opacity. At 16px (outliner rows) only the silhouette survives:
  dense icons (terrain, scatter, particles, splat) get a simplified
  `-16` redraw variant rather than a shrunk 24.
- **Geometry language:** 2px radius minimum on filled corners; diagonals
  at 45° increments where possible; no detail smaller than 2px at 24.
- **Colour rules:** icons are single-channel alpha masks (white source,
  tinted at draw time). Rest = text token; hover = text token on raised
  ground; selected/active = accent-tinted ground + accent or white glyph;
  disabled = disabledText at 60% alpha; status icons take their semantic
  colour. Multicolour only inside asset-browser category tiles (e.g. a
  thumbnail's own pixels), never in chrome glyphs.
- **Grounds:** icon buttons 26px box, glyph optical size 20px, corner
  radius = control 8. Row glyphs 16px, no ground. Mini row actions
  (eye/lock) 20px box.
- **Authorship:** one author, drawn for CUBES (editor domain, not OS
  chrome). No tracing or adapting Lucide/Feather/Vista/GTK assets — the
  *idea* of a 24px stroke set is generic; every path must be original.
  Existing `design.rs:391` comment already sets this precedent ("Nothing
  here is copied from Godot" — extend the rule to all sets).

### 4.2 Required icon list (120, grouped — stable string IDs)

IDs are `<group>-<name>`; the `Icon` enum (or a new `IconId` newtype)
must use these exact IDs so tooltips, palette search and tests can rely
on them. Existing `design::Icon` variants migrate per §4.4.

- **Transport (10):** `transport-play`, `transport-pause`, `transport-stop`,
  `transport-step-forward`, `transport-step-back`, `transport-restart`,
  `transport-loop`, `transport-record`, `transport-fast-forward`,
  `transport-slow-motion`
- **Tools (12):** `tool-select`, `tool-box-select`, `tool-move`,
  `tool-rotate`, `tool-scale`, `tool-sculpt`, `tool-brush-raise`,
  `tool-brush-lower`, `tool-brush-smooth`, `tool-brush-flatten`,
  `tool-brush-terrace`, `tool-erode`
- **Terrain / water / sky / vegetation (16):** `terrain-mountain`,
  `terrain-island`, `terrain-seed` (dice), `terrain-slope`,
  `water-wave`, `water-level`, `water-drop`, `sky-sun`, `sky-moon`,
  `sky-cloud`, `sky-stars`, `fog-haze`, `vegetation-tree`,
  `vegetation-pine`, `vegetation-grass`, `scatter-dots`
- **Materials (10):** `material-stone`, `material-timber`,
  `material-plaster`, `material-shingle`, `material-metal`,
  `material-roughness`, `material-normal`, `material-emissive`,
  `material-splat`, `material-layers`
- **Camera (10):** `camera-view`, `camera-focus`, `camera-bookmark`,
  `camera-add-shot`, `camera-film`, `camera-orbit`, `camera-fly`,
  `camera-pan`, `camera-first-person`, `camera-fixed`
- **Render (10):** `render-still`, `render-queue`, `render-progress`,
  `render-cancel`, `render-gallery`, `render-open-external`,
  `render-reveal`, `render-snapshot`, `render-timer`, `render-quality`
- **Game / entity kinds (12):** `entity-empty`, `entity-cube`,
  `entity-sphere`, `entity-plane`, `entity-cylinder`, `entity-terrain`,
  `entity-camera`, `entity-light`, `entity-audio`, `entity-script`,
  `entity-particles`, `entity-physics`
- **AI & settings (12):** `ai-server`, `ai-plug`, `ai-trust`,
  `ai-power`, `ai-activity`, `ai-link`, `ai-unlink`, `settings-gear`,
  `settings-layout`, `settings-display`, `settings-input`,
  `settings-reset-layout`
- **File ops (14):** `file-new`, `file-open`, `file-save`, `file-save-as`,
  `file-close`, `file-import`, `file-export`, `folder`,
  `folder-open`, `prefab-box`, `prefab-instance`, `undo`, `redo`,
  `asset-rescan`
- **Status & common (14):** `eye`, `eye-off`, `lock`, `unlock`, `search`,
  `filter`, `rename`, `duplicate`, `delete`, `more`, `chevron-right`,
  `chevron-down`, `plus`, `close`

Plus four structural glyphs outside the count (drawn, not authored as
SVG): group (stacked squares), prefab-instance badge, drag-grip (6 dots),
sort-arrow. Total authored SVG set: 120.

### 4.3 Implementation path — decision

egui has no SVG renderer. Options evaluated:

| Option | Verdict |
|---|---|
| A. Hand-drawn painter shapes (today's `paint_icon_shape`) | Zero deps, themeable, crisp at any size. But 120 icons × match arms in `design.rs` (already 200 lines for 19) is unmaintainable and each icon costs a code review cycle. Keep only as interim for the existing 19 and fail-safe fallback. |
| B. Embedded PNGs rasterised **at build time** from authored SVG via resvg/usvg | **ADOPTED.** Source of truth stays human-editable SVG (`assets/icons/<id>.svg`); build.rs rasterises white alpha-mask PNGs (ladder 24/48/96px) into `OUT_DIR`; textures upload lazily once, cached, tinted per state. resvg+usvg are MIT/Apache-2.0 (verified on the resvg repo, 2026-12-15), pure Rust, no system libs. The `image` crate is already a workspace dependency (`Cargo.toml`, used by `list_render_files`) for PNG decode. |
| C. Parse SVG paths to painter shapes at runtime | Rejected for v1: path flattening + non-convex fill tessellation through epaint is unverified on 0.37 (Appendix A) and duplicates what resvg already does correctly. Revisit only if build-time rasterisation proves too slow. |
| D. Icon font | Rejected: no open humanist-matched icon font; font fallback/emoji mixing would break the single-author rule. |

Mechanics of B (normative for the implementer):
1. `apps/vela-editor/build.rs` with `[build-dependencies] resvg, usvg`
   (+ `tiny-skia` arrives transitively via resvg). For each
   `assets/icons/*.svg`: parse with usvg (options: fontdb empty — icons
   contain **no text**, enforced by a build-time assertion), render white
   on transparent at 24/48/96, write PNGs to `OUT_DIR/icons/`, emit a
   generated `icons_generated.rs` mapping ID → size-ladder byte slices
   via `include_bytes!`.
2. Runtime: `design::icon_texture(ctx, id, display_px)` picks the
   smallest ladder size ≥ display px × pixels_per_point, uploads once
   with `ctx.load_texture`, caches in a `Mutex<HashMap>` or `EditorState`
   field (textures are GPU resources; eviction = clear-on-theme-change
   is unnecessary because masks are colourless).
3. Tinting: draw with `egui::Image::new((tex.id(), size)).tint(color)`.
   **Unverified on egui 0.37** — `Image::tint` exists in recent egui but
   the exact 0.37 signature must be confirmed at implementation; fallback
   is a colour-keyed mask cache (tint baked into `ColorImage` per colour,
   bounded: text/accent/muted/disabled/semantic = ≤8 variants per icon).
   Either way icons stay themeable. Do not ship untinted baked-colour PNGs.
4. Phase order: (i) upgrade existing 19 painter glyphs to filled style;
   (ii) land build.rs + the 120 SVGs; (iii) replace `paint_icon_shape`
   call sites; (iv) delete painter icons except structural fallbacks.
   Cost acknowledgement (unverified estimates): resvg/usvg/tiny-skia add
   cold-build time (tens of seconds) and ~0.5–1 MB embedded PNGs for
   120×3 masks. Acceptable for an editor binary; gate on build-time
   measurement during implementation.

### 4.4 Migration from today's 19 glyphs

`Move→tool-move, Rotate→tool-rotate, Scale→tool-scale, Sculpt→tool-sculpt`
(split into brush variants at call sites), `Undo→undo, Redo→redo,
Play→transport-play, Pause→transport-pause, Stop→transport-stop,
Theme→settings-display, Eye→eye, EyeOff→eye-off, Lock→lock,
Unlock→unlock, Cube→entity-cube, Camera→entity-camera,
Light→entity-light, Node→entity-empty, Folder→folder`. The `Icon` enum
is replaced by string IDs (or an enum generated from the same list);
`draw_icon`/`icon_button` signatures keep working during migration.

---

## 5. Do / Don't gallery (described — capture targets for §7 evidence)

Each failure below is drawn from S1/S2 (D1–D9). "Do" is the normative
replacement; the evidence screenshots in UI_SPEC §12 must show the Do,
never the Don't.

**D1 — Three stacked bars. DON'T:** menu bar, then a second bar repeating
the project name, then pill tabs — 84pt+ of chrome before any work, and the
project name printed three times (menu bar right, toolbar left, status
bar). **DO:** one 52pt app bar (§UI_SPEC): identity+project once, menus,
workspace pills centred, transport right. Project name appears exactly
once in chrome (app bar) plus once as quiet status text.

**D2 — Tiny unlabelled rail icons. DON'T:** a 52px rail of 26px stroke
glyphs whose meaning exists only in a hover tooltip. **DO:** labelled
rail in Beginner mode (`icon + text`, 72px, §UI_SPEC); icon-only in Pro
mode at 26px box / 20px glyph with filled shapes and tooltip **plus
shortcut shown in the tooltip** (`Move (W)`). Unlabelled is a Pro-mode
privilege, never the default first-run state.

**D3 — Flat 176-node list with unexplained row icons. DON'T:** hundreds
of top-level rows (generated scatter, village parts) with four interchangeable
glyphs, `v`/`>` text buttons, and two permanent 26px eye/lock buttons
consuming a quarter of every row. **DO:** semantic groups (`Terrain`,
`Scatter — Rocks (24)`, `Village`, `Lights`) with a group glyph + count
chip, per-component-kind type icons (§UI_SPEC outliner table), painter
chevrons, and an eye/lock column that paints only on hover/selected/
hidden/locked. A 176-node scene reads as ~6 groups at first glance.

**D4 — Empty inspector. DON'T:** two centred lines ("Nothing selected")
and 600px of void. **DO:** a scene-summary card (counts by kind,
environment preset, project name) + quick-action buttons that run only
existing commands (Add Terrain, Add Camera, Add Light, Open World tab,
Play). Empty states are onboarding surfaces, not error messages.

**D5 — Full-width unmovable settings slab. DON'T:** a window anchored to
screen centre filling the width, boxed sidebar inside boxed content inside
a boxed window, no close button, bare Apply/Cancel text buttons. **DO:**
the Settings pilot in UI_SPEC §4: movable/resizable window with persisted
geometry, filled-row category nav (no nested boxes), flat content with
hairline divider, header Close + footer Reset/Cancel/Apply-primary,
Esc = Cancel, modified-draft indicator on Apply.

**D6 — Text-only gallery + silent CPU renders. DON'T:** a scrolling list
of filenames as the "gallery" of a landscape tool; a Render button that
freezes the UI synchronously with no progress and no cancel. **DO:**
thumbnail grid cards (name, dimensions, size, hover stroke) from the
existing `gallery_texture` cache, and a render queue with per-item
progress + Cancel wired to the renderer's existing cancel flag
(UI_SPEC §9).

**D7 — Bare X buttons. DON'T:** `small_button("X")` deleting a component
(`ui.rs:1783`), title-bar `×` as the only way out of a dialog. **DO:**
every destructive/close action pairs its icon with a text label or an
explicit tooltip naming the consequence: `Remove component` (icon+text
in a Components list), window header `Close` pill + title-bar × (≥28px
hit area) + Esc. A bare `×`/`X` glyph may exist only as a *secondary*
affordance next to a labelled action.

**D8 — Claimed gloss, flat reality. DON'T:** comments promising "glossy
aqua" over flat fills, five unnamed radii, literals at call sites.
**DO:** edge-light lines actually painted on app bar/buttons/chip
(§2.3), three named radii + pill, every value from `tokens.json` via
`design.rs`. If the code doesn't paint it, the comment doesn't claim it.

**D9 — One icon for everything. DON'T:** `asset_icon` mapping audio→Light
and scene→Camera so the asset list explains nothing. **DO:** the 120-icon
set (§4.2): images get an image glyph, audio gets `entity-audio`,
Lua gets `entity-script`, scenes get `prefab-box`, materials get their
material glyphs. Row icons in the outliner follow the component-kind
priority table in UI_SPEC.

Also DON'T (era traps, from prior research): gel-button split gloss;
rainbow/vertical gradients on text; nature wallpaper behind panels;
all-caps tracked labels; icon-only mystery meat without tooltips in
Beginner mode; sharp-corner grey-on-grey "modern dev tool" drift that
abandons the aqua identity; copying Vista/7 icon art or Segoe UI.

---

## 6. 3D art direction (the scenes CUBES renders)

UI chrome is only half the product. These rules govern what the viewport
and renders must look like; renderer facts are from the prior briefs,
re-verified against `sky.wgsl`, `scene.wgsl`, `offline.rs` and
`environment.rs` where noted.

### 6.1 Palette and lighting rig

- **One warm key + one cool fill, maximum.** Sky saturation carries the
  colour; surfaces sit 10–20% desaturated relative to sky. Warm pixels
  (windows, lanterns) ≤ ~15% of frame area in night scenes.
- **Night showcase rig (Retro Dark Fantasy preset, now in
  `environment.rs:338` — values verified):** Gradient sky top
  `[0.015,0.020,0.070]`, horizon `[0.160,0.100,0.280]`, bottom
  `[0.020,0.015,0.040]`; fog colour `[0.130,0.100,0.240]`, density
  `0.005`, sky-blend `0.55`, height-falloff `0.08`, base-height `2.0`;
  ambient `[0.18,0.16,0.32]` @0.35; IBL 0.25; exposure 0.90.
- **Moon key:** directional light colour ≈ `[0.45,0.52,0.85]`, intensity
  ~0.55, shadows on, from behind-left for rim. Known limit (documented
  in-shader): the sky sun disc is fixed warm tint `(1.0,0.92,0.76)` in
  all modes, so a low `sun_disc_intensity` (2.5 in the preset) reads as a
  *dim warm moon*, never a cool one. Do not promise a blue moon disc.
- **Emissive practicals do the blooming, not albedo.** Lit window amber
  ×1.4–2.6 (varied per house), lantern glass ×~3.2, presence eyes violet
  ×6, energy cracks ×4 (full table in the superseded dark-fantasy brief
  §3 — still valid values). Bloom threshold in `post.wgsl` must stay
  above lit-snow values or peaks glow: check at Classic CGI exposure
  1.25 with snow albedo `[0.92,0.94,0.97]` before calling the preset done.
- **Light budget:** ≤10 dynamic lights in showcase scenes. Only hero
  lanterns (≤6 points, no shadows) are real lights; every other window
  is emissive-only fakery. Triangles are cheap (primitive scenes);
  lights are the budget.
- **Daylight presets:** Emerald Horizons is the reference envelope
  (fog ~0.0006, exposure ~1.0–1.25 across presets). Preset cards in the
  World inspector must preview top/horizon/fog swatches before applying
  (UI_SPEC) — a sky you cannot preview is mood you cannot aim.

### 6.2 Fog and atmosphere

- Real-time height fog (`scene.wgsl apply_fog`, sky-blend, height
  integral) is the matte-painting tool: density scaled for distance,
  falloff pooling fog in valleys below a base height, fog colour always
  authored near horizon colour. Sky-blend 0.35–0.6 for landscapes;
  ≤0.25 (i.e. keep authored fog colour dominant) when fog colour *is*
  the mood — night violet fog must read violet, not sky-blue.
- CPU proof (`offline.rs`) is plain exponential fog to `fog_color` only
  (`offline.rs:365-368`) — no height falloff, no sky blend. The
  Emerald/Misty distinction largely disappears in proofs. Until the
  offline job grows height-fog fields (a `vela-scene` change, lead's
  call), CPU renders are labelled **"terrain study"** in the gallery
  and never used as evidence for fog mood.
- Water: real-time SSR (screen-space, previous-frame history, sky
  fallback) — reflections need the reflected object **on screen**; say
  so in the Water section help text. CPU water mirrors sky only. No
  underwater volumetrics beyond depth tint.

### 6.3 Sky banding fix (dithering — normative recipe)

Gradient skies band visibly at 8-bit output (smooth pow-0.55 blends are
the worst offenders). Fix, in order of preference:

1. **Post-tonemap ordered dither in `post.wgsl`:** after ACES + sRGB
   encoding, add `(hash(frag_coord) − 0.5) × (1.5/255)` per channel,
   where `hash` is a sine-free integer hash of `@builtin(position).xy`
   (the pattern already used by `hash_2d` in `sky.wgsl:37`), amplitude
   ≤2/255 so dither is invisible in stills but breaks contour lines.
   Apply before writing the swapchain surface; if MSAA resolve happens
   after, dither post-resolve in the presenting pass.
2. **CPU proof parity:** same hash (integer, deterministic per pixel)
   added in `offline.rs` after gamma, amplitude 1.5/255.
3. Acceptance: PNG capture of Classic CGI and Retro Dark Fantasy skies
   shows no contour bands at 100% zoom on a mid-grey gradient region;
   dither grain invisible at arm's length. If HDR output is ever
   targeted, dither moves before quantisation — same amplitude rule.

Sky honesty rules to state in-panel (from prior briefs, still true):
Procedural mode's clouds ignore `cloud_coverage/brightness` and are
always pale (never at night); Gradient has no clouds; Atmosphere ignores
authored top/horizon. Stars require a new `SkySettings` field with serde
default — lead decision, not a silent schema change.

### 6.4 Materials (procedural recipes, shader level)

Real-time materials are PBR + optional 4-layer splat (`components.rs`);
CPU proof uses height/slope bands (`offline.rs:216-236`: grass→meadow by
local height 0.1–0.55, rock by slope 0.35–0.75, snow only `local ≥0.9`
and low slope). Direction: **generate splat/map assets deterministically
from `TerrainParams`** (recipe-not-blob, extends the existing philosophy)
rather than forking the terrain shader; procedural WGSL functions below
are the texture-*generation* recipes and, where a material is shader-only
(buildings), the `scene.wgsl` equivalents keyed by world position.
All noise is value noise (seeded, sine-free hash as in `sky.wgsl`).

| Material | Recipe (parameters) | Roughness / notes |
|---|---|---|
| Stone | Quantised height strata: `band = fract(worldY/1.4m)` darkened 12% at band edges + cellular value-noise patches (scale 0.35/m) splitting albedo ±10%; block joints via voronoi-edge darkening at 0.8/m cells, joint width 0.04m | 0.92, metallic 0 |
| Timber | Plank grain: stripes along local X `sin((x + noise*0.15)*38)` modulated ±12%, plank gaps every 0.28m darkened 35%, knots = noise threshold pits | 0.88 |
| Plaster | Low-frequency value noise 0.5/m albedo ±8%, fine noise 4/m ±3%, darker at wall base (worldY<0.4m gradient −15%) for damp | 0.95 |
| Shingle | Rows: `fract(worldY/0.22m)`, alternate row offset 0.5 shingle; per-shingle hash tint ±15%, row shadow line bottom 15% of each row −30% | 0.85 |

Terrain auto-splat rules: layer masks from §6.4 bands reusing the
`offline.rs` local-height formula (so proof and game agree on the
snowline); slope from heightfield normals; shore band = depth<0.3m →
wet darkening. Splat painter UI comes **after** auto-generation (Bryce
brief step 5 order stands). In-panel honesty: "CPU proof ignores splat
layers — terrain study only" until the offline renderer reads them.

### 6.5 Scale and composition (showcase)

- Scale ladder in hero frames: foreground roofline/wall (bottom third)
  → village street + lanterns (middle) → tower (upper-middle, off-centre)
  → presence head/shoulders **cropped by the top edge**. A fully visible
  monster reads comic; fog-cropped or frame-cropped reads looming.
- Horizon low: camera ~1.7m looking up 6–10° for cinematic; playable
  establishing shots ≤12m, never looking down on the village.
- Rule-of-thirds anchors: tower on right vertical, presence eyes at
  upper-left intersection, brightest lantern lower-left.
- Crookedness: nothing at exactly 0°/90° — ±1.5–4° yaw jitter, ±1–3°
  lean, asymmetric roofs (one slab ~5° steeper). No cone primitive
  exists: spires/roofs are stacked cylinders / rotated slabs — plan for
  the stepped silhouette (it suits retro CGI chunkiness).
- Detail gradient: modelled foreground, suggested distance. If
  everything is sharp, nothing looms.

### 6.6 Hero-shot rules

- **Real-time captures for anything with buildings/props/particles;
  CPU proof = terrain study only** (it renders one terrain sheet, no
  buildings). Gallery naming must say so (`proof-YYYYMMDD-HHMMSS.png`
  vs `shot-c1-hero.png`).
- Cinematic vfov ~38–40 (compression), playable 60–62.
- Per-shot acceptance (from dark-fantasy brief §7, still valid): warm
  area ≤~15%; presence cropped or fog-cut in hero shots; tower readable
  in all; violet fog reads violet (not sky-blue); windows bloom without
  clipping to white — if clipped, lower emissive factor, not exposure.
- Every shipped still: capture settings recorded in the gallery card
  tooltip (preset, exposure, fog density, path) so a still is
  reproducible, not folklore.

---

## 7. Scoring rubric (gate: ≥4 on every line, evidence attached)

Score each line 0–5 from the UI_SPEC §12 screenshot matrix. **Ship gate:
every line ≥4.** A 3 anywhere blocks the redesign milestone regardless
of averages. Score honestly: 4 means "a professional reviewer would not
flag this line"; 5 means "reference quality for this product class".

| Line | 0–2 (failing) | 3 (mediocre) | 4 (gate) | 5 (reference) |
|---|---|---|---|---|
| **Hierarchy** | Bars compete; eye doesn't know where to start | One bar, but primary actions buried | One app bar; primary action per surface obvious in <1s; project named once | Hierarchy survives 200% scale and Beginner/Pro switch untouched; glance test passes at arm's length |
| **Identity** | Generic dev-tool grey; could be any editor | Aqua accents on a generic layout | Frutiger Aero readable in chrome *and* 3D defaults: glass tiers, edge light, aqua discipline, humanist type | Identity unmistakable in a cropped screenshot with the wordmark hidden; no other editor looks like this |
| **Consistency** | Same action drawn 3 ways (underline/filled/bare) | Mostly consistent, orphan literals remain | Tokens enforced: radii 8/6/4/pill only, one button system, one slider pattern, tab styles correct per altitude | grep for colour/size literals outside `design.rs` returns nothing; new panels impossible to draw wrong |
| **Density / legibility** | Walls of text or empty voids; 11px mud at 100% | Readable but cramped or sparse per panel | Row 24pt, Body 14, captions only for counts; dense panels (outliner 176 nodes) group-scanned in seconds | Density adapts: Beginner spacious, Pro compact, both legible at 200% on 1280×720 |
| **Polish** | Flat fills claiming gloss; misaligned edges | Edge light present, details uneven | Glass/button/gradient recipes (§2.3) uniformly applied; focus rings visible; pills truly pill-shaped | Pixel-clean at 200%; hover/pressed/disabled/focus indistinguishable from a shipped 2007-era pro app — in a good way |
| **Professional feel** | Looks like a weekend demo | Functional but apologetic | Window system behaves (move/resize/persist/Esc); no bare X; no silent state loss (custom workspace label) | Feels inevitable: every window remembers itself, every panel earns its pixels, nothing surprises |
| **Beginner clarity** | Icon soup, unexplained terms | Labels exist but empty states still dead-end | Labelled rail default; empty inspector teaches; 3-minute tour uses real commands; terms explained inline | A first-time user builds a terrain world in 3 minutes without opening help; Pro power one toggle away, never one mystery away |
| **Performance** | UI rebuilds heavy models per frame; icons re-rasterised | Caches exist but unbounded | Icon textures cached/lazy; outliner capped+grouped; gallery texture cache bounded; UI CPU time visible in Profiler and <1ms class on reference scenes | Profiler proves it: UI time stays flat from 176 to 100k nodes; memory column honest |

Evidence rule: attach the §12 matrix captures + this table scored per
capture set. "≥4 everywhere" is claimed only with filenames cited.

---

## Appendix A — Unverified claims registry (must probe at implementation)

1. `egui::Image::tint` availability/signature on egui 0.37.0 (icon path B
   fallback defined in §4.3).
2. egui 0.37 `Window` anchored-window drag behaviour and close-button
   rendering when `.open(bool)` is passed (Settings pilot assumes:
   anchored windows can be dragged off-anchor; `.open()` shows the ×).
   UI_SPEC is written to not depend on anchor semantics (persisted
   `default_pos` instead) — verify anyway.
3. `egui_dock` version compatible with egui 0.37 (docs.rs latest 0.23
   references egui 0.38). Adoption is deferred; do not add it without a
   pinned-version spike.
4. Variable-font handling in egui's rasteriser if Fira variable TTFs were
   ever substituted (we specify static instances to avoid this).
5. Contrast ratios quoted as gates (§1.1) must be measured with a WCAG
   tool against the final hex pairs; `accentTextOnDark #57C8E8` is
   proposed, not measured.
6. Build-time/binary-size estimates for resvg/usvg (§4.3) are estimates.
7. `hash_2d` dither amplitude (§6.3) needs a capture A/B at implementation;
   1.5/255 is the starting value, not a measured optimum.
8. Sky-mode honesty notes (§6.3) and preset values (§6.1) are from prior
   briefs + `environment.rs` spot-checks, not a fresh shader audit.

## Implementation checklist (order matters)

- [ ] Land token constants in `design.rs` (incl. *new* values in
      `tokens.json`); delete/replace literals at call sites (D8).
- [ ] Bundle Fira Sans/Mono (static TTFs + OFL texts + About credit);
      register weight families; migrate hard-coded sizes (15/13/12/16)
      onto §1.4 roles.
- [ ] Single 52pt app bar; delete second toolbar panel; project name once
      (D1). Status bar per UI_SPEC §6.
- [ ] Settings pilot window system (UI_SPEC §4) **before** any other
      window work (D5, D7).
- [ ] Icon pipeline: filled painter interim → build.rs rasterisation →
      120 SVG set (D2, D3, D9).
- [ ] Outliner grouping + hover eye/lock + type icons (D3); inspector
      empty-state scene summary (D4).
- [ ] Sky dither (§6.3); gallery grid + render queue (D6); material
      recipes (§6.4) via auto-splat generation.
- [ ] Score against §7 with UI_SPEC §12 evidence; gate ≥4 everywhere.

## Appendix B — Probe log (dated implementation probes)

- 2026-12-15 — `egui::Image::tint` on egui 0.37.0: **present**. Registry
  source `egui-0.37.0/src/widgets/image.rs:228`:
  `pub fn tint(mut self, tint: impl Into<Color32>) -> Self` ("Multiply
  image color with this. Default is WHITE (no tint)."). Resolves
  Appendix A item 1 for icon path B (§4.3): draw tinted with
  `Image::tint(color)`; the colour-keyed mask cache fallback is not
  required unless a later slice finds a tinting shortfall.
