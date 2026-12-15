# Design research — CUBES

Status: research for the lead to integrate. Grounded in the code as read on
2026-12-15 (`apps/vela-editor/src/design.rs`, `apps/vela-editor/src/ui.rs`,
`crates/vela-scene/src/environment.rs`, `crates/vela-scene/src/offline.rs`,
`crates/vela-scene/src/components.rs`, `crates/vela-renderer/src/shaders/`).
Reference summaries are in my own words; sources are cited as URLs at the end.
No proprietary text or assets are reproduced.

## 1. What the references actually look like

### 1.1 Frutiger Aero / Windows Aero (mid-2000s to early 2010s)

The style named after the Frutiger typeface and Windows Aero: optimistic
technology-and-nature imagery, glossy translucency, skeuomorphic controls,
bright saturated blues/greens/yellows, and rounded, light-caught surfaces.
Representative colours sampled from Vista/7-era screenshots (treat as ±10%
ranges, not eyedropper-exact):

| Role | Representative hex | Where it appears |
|---|---|---|
| Aero glass tint (default) | `#79B5D6`–`#A8D8F0` | Window frames, taskbar glass over wallpaper |
| Deep glass shadow | `#1B4F72`–`#2E6E9E` | Title-bar text shadow, button lower edge |
| Taskbar/button gloss top | `#FFFFFF` at ~45% over tint | The hard horizontal highlight band |
| Button gloss base | `#7DB9E8`–`#4A90C4` | Vista command buttons, Start orb |
| Sky/aqua saturated | `#0090D8`–`#29B6E8` | Bliss-like skies, Wii/PS3-era UI accents |
| Leaf/grass green | `#7AC74F`–`#A4D65E` | Nature imagery, XP/Vista wallpaper hills |
| Sun yellow | `#FFD94D`–`#FFC21C` | Lens-flare/aurora accents, highlights |
| Text on glass | `#1A1A1A` with white glow/shadow | Title text over translucent frames |

Layout patterns: one continuous glass frame around the whole window (not
stacked bars), large icon-rich taskbar buttons that glow with the dominant
colour of their icon on hover, live thumbnails, command-link lists in
wizards (icon + bold title + one-line description per choice), and dialogs
whose primary action sits bottom-right. Typography: Segoe UI (humanist,
11–12 px at 96 dpi default grew from 8 pt to 9 pt in Vista) — never
all-caps tracked labels, never condensed/techno faces. Icons: 48 px master
artwork, 3-D rendered with a top gloss band and soft floor shadow, drawn
down to 16 px by the artist (KDE Crystal/Carbon sets of the era show the
same convention).

CUBES mapping: `design.rs` already chose the right accent family —
`ACCENT #129EBE` (18,158,190) is a believable Aero aqua and darker than the
sky blues above, which is correct for a tool people stare at for hours.
`menu_frame(dark)` (`#0D5C74` dark / `#B0E0EA` light) is the one place the
old glass-chrome idea survives literally.

### 1.2 Bryce 3D landscape workflow (1994–2010)

Bryce specialised in fractal landscapes: generate terrain from a fractal
heightfield, sculpt it in a terrain editor, assign procedural materials
driven by height/slope/noise, pick a sky from a Sky Lab (cloud types, sun
position), add water planes, scatter instanced objects (Tree Lab, later
Instancing Lab), light it, place a camera, render. Its signature look:
saturated procedural skies with dramatic sunset gradients, crisp
height-banded terrain colour, reflective water planes, and atmospheric
haze separating ridge layers. Its interface lesson is the workflow order
itself — terrain first, sky second, camera last — because sky and light
decide how the terrain reads.

CUBES mapping: this is already the shape of World Lab. `TerrainParams`
(`crates/vela-scene/src/terrain.rs:13`) is the fractal generator (seeded
value noise, 4 octaves, optional island falloff), sculpting
(`apply_brush`/`apply_smooth`, thermal erosion) and scatter
(`scatter_placements`) exist, and `artistic_presets()` in
`environment.rs:184` is the embryonic Sky Lab. Details in
`BRYCE_INSPIRED_CREATIVE_WORKFLOW.md`.

### 1.3 Retro dark-fantasy CGI / matte painting

Pre-digital matte painting combined a painted background/foreground element
with live action; 1980s–90s digital mattes kept the painted, suggestive
treatment while adding CGI elements. The retro-CGI fantasy read comes from:
painted atmospheric perspective (distant forms dissolved in blue-violet
haze), simplified hard-edged geometry with hand-placed highlights, warm
practical lights punched against a cool night, oversized silhouettes
against the sky, and slightly over-saturated film colour. Detail is
suggested in the distance and modelled in the foreground — the reverse of
the usual "detail everywhere" instinct.

CUBES mapping: the CPU proof renderer (`offline.rs`) is literally a
matte-painting machine — one terrain sheet, sky gradient, height fog,
reflective water — and the real-time renderer adds bloom
(`post.wgsl`: exposure + threshold bloom + ACES), height fog with
sky-blend, SSR water and an analytic atmosphere sky. The dark-fantasy
showcase is buildable from primitives plus emissives; see
`RETRO_DARK_FANTASY_ART_DIRECTION.md`.

## 2. What the current CUBES UI gets wrong vs these references

Gap list, each item tied to a specific file location. Severity is about
visual coherence, not function — the editor works; it just doesn't yet
look like the product its comments describe.

1. **Gloss is claimed, never drawn.** `design.rs:100-101` says controls are
   "glossy", `design.rs:334` calls `icon_button` "glossy aqua", but every
   surface is a flat `Frame` fill (`panel_frame`, `surface_frame`) with no
   highlight band, gradient, or translucency anywhere. Aero's entire
   identity was that top-edge light band. Either draw it (cheap: a 1–2 px
   translucent white line at the top of raised surfaces) or stop claiming
   it. See `FRUTIGER_AERO_ART_DIRECTION.md` §3 for where it's allowed.
2. **Two stacked top bars.** `menu_bar` is 36 px (`ui.rs:69-71`) and
   `editor_toolbar` another 48 px directly beneath it (`panel_frame()`,
   `ui.rs:185-188`) — 84 px of chrome before any work. Aero/Vista used one
   glass frame. Merge or visually unify: the toolbar panel uses the plain
   panel fill while the menu bar uses `menu_frame`, so the seam reads as
   two products.
3. **Workspace tabs are text underlines, not Aero tabs.**
   `design::tab_button` (`design.rs:235-252`) is a `selectable_label` with
   a 2 px painter underline. `workspace_tabs` (`ui.rs:387-407`) therefore
   renders five bare words. Nothing shows these are the product's primary
   navigation, nothing glows, and the active state is invisible at small
   sizes. Worse, when the user rearranges docks by hand,
   `current_workspace` (`ui.rs:330-342`) returns `None` and **no** tab
   highlights — silent loss of orientation.
4. **The same underline tab pattern is reused where it is wrong.**
   `settings_window` renders its five settings categories as vertical
   `tab_button`s (`ui.rs:3694-3704`) — a 2 px underline under a left-aligned
   list item reads as a stray strikethrough. Vertical nav needs a filled
   selected row, not an underline.
5. **Tool duplication: toolbar and rail show the same four tools.**
   `editor_toolbar` (`ui.rs:203-238`) and `tool_rail_panel`
   (`ui.rs:463-525`) both render Move/Rotate/Scale/Sculpt calling identical
   commands. The rail comment says this is deliberate ("next to the
   hierarchy"), but visually two identical tool wells with no labels
   cheapens both. Keep one home, or differentiate (rail = tools with
   keyboard hints, toolbar = tools + undo/redo/play grouped as transport).
6. **`status_pill` is not a pill.** `design.rs:254-257` is a frameless
   `Button` with small coloured text — no background, no stroke, no
   rounding. It is used for Editing/Playing state, FPS and "modified"
   (`ui.rs:158-166`, `3604-3615`, `3651`). The name promises a filled
   capsule; the FPS traffic-light colours deserve one.
7. **Radius scale is improvised per call site.** Widget corner radius 8
   (`design.rs:108`), `panel_frame` 6 (`design.rs:137`), `surface_frame`
   4 (`design.rs:157`), `icon_button` fill 7 (`design.rs:349`), viewport
   chip 8 inline (`ui.rs:3438`). Five values, none named. Aero had exactly
   two radii in spirit: pill-soft for controls, small for window glass.
8. **Spacing scale stops at 18 px, then everything is hard-coded.**
   Only `SPACING_XS/SM/MD/LG` (4/8/12/18, `design.rs:12-15`) exist;
   `item_spacing` 7, `button_padding` (10,6), margins 8/10,
   `interact_size.y` 24, icon buttons 26 px, toolbar buttons 44×24 are all
   literals in `apply()`/`icon_button`/`toolbar_button`. Panel rhythm
   will drift with every new panel until a fuller scale is named.
9. **Type sizes bypass the type scale.** `apply()` sets Small 12 / Body 14
   / Button 14 / Heading 19 (`design.rs:117-128`), but
   `panel_heading` hard-codes 15 px strong (`design.rs:166`),
   `category_header` 13 px (`design.rs:191`), `toolbar_button` 12 px
   (`design.rs:225`), menu CUBES label 16 px (`ui.rs:77`). Font is egui's
   default proportional — no humanist face is bundled, so the Frutiger/
   Segoe character is asserted in comments only.
10. **World inspector doesn't use the component system it sits next to.**
    `world_inspector` (`ui.rs:1848-2103`) uses bare `ui.label("Sky")`,
    `ui.separator()`, raw `egui::Slider`/`ComboBox` and plain
    `ui.button(name)` preset chips (`ui.rs:2062-2090`), while the Object
    inspector uses `property_section`/`property_row` with revert buttons.
    The most artistic panel in the editor is the least designed: preset
    buttons have no thumbnails, no active-preset indication, no grouping.
11. **Icons are 1.4 px line drawings, not Aero icons.**
    `paint_icon_shape` (`design.rs:366-523`) strokes every glyph with one
    1.4 px line. Era-correct direction is filled, shaded glyphs; the
    current set reads as a wireframe/dev-tool set (deliberately original —
    it must stay original — but it can be filled and two-tone without
    copying anyone). Also only ~17 icons exist; World Lab has no
    terrain/water/fog/preset glyphs at all.
12. **The Renders "gallery" is a text list.** `render_gallery`
    (`ui.rs:2290-2323`) lists folder-icon rows with name/dimensions/KiB.
    For a product whose Render Lab promise is landscape artwork, the
    gallery should show thumbnails; it currently proves renders exist
    without letting anyone judge them.
13. **There is no reduced-effects mode.** `design::apply(context, dark)`
    takes a single bool; light theme is the de-facto flat look (the
    `menu_frame` comment at `design.rs:140-142` even says the identity
    colour "survives the reduced-effects look"), but no preference,
    token, or branch implements reduced effects. Settings → Appearance
    offers only Dark theme + UI scale (`ui.rs:3774-3798`).
14. **Duplicate menu entries.** File and Project menus both expose
    New/Open/Save (`ui.rs:80-131`). Aero-era command hygiene (one home
    per command) would cut Project to project-level actions only.
15. **Viewport chip colours are one-off literals.**
    `ui.rs:3435-3439` hard-codes fill `rgba(14,64,80,205)`, `#F0FCFE`,
    `#8CE0EE`, `#A0C8D2` instead of using tokens — it will drift from
    `menu_frame` the first time either is tuned.

## 3. Decisions this research locks in

- Keep `ACCENT #129EBE` and the dark/light token split in `design.rs`;
  fix shapes (radius/spacing/type tokens), not hues.
- Gloss returns as **edge light only** (top highlight line + slightly
  lighter raised fill), never gradients on text or inputs — see the
  Frutiger Aero doc for the allowed/forbidden table.
- One radius pair (controls 8, surfaces 6), completed spacing scale
  4/8/12/18/24/32, type scale mapped to the existing `TextStyle`s with
  `panel_heading`/`toolbar_button` moved onto it.
- `tab_button` gets a pill variant for workspace tabs; settings sidebar
  gets a filled-row variant. `status_pill` becomes an actual pill.
- World Lab is the design's centrepiece: preset chips become preview
  cards, and the Bryce workflow doc sequences the panels to match how
  landscapes are actually made (terrain → sky → water → scatter → camera
  → render).

## Sources

- Frutiger Aero aesthetic, history and traits:
  https://en.wikipedia.org/wiki/Frutiger_Aero
- Windows Aero design language (glass, Segoe UI, icons, notifications):
  https://en.wikipedia.org/wiki/Windows_Aero
- Bryce software history and Labs (Sky/Tree/Instancing):
  https://en.wikipedia.org/wiki/Bryce_(software)
- Matte painting practice and the painted-to-digital transition:
  https://en.wikipedia.org/wiki/Matte_painting

## Implementation checklist

- [ ] Lead decides gloss = edge-light only, and records it in `design.rs`
      module docs (replace the "glossy" claims at lines 100/334 with the
      actual rule or the actual implementation).
- [ ] Merge or visually unify the 36 px menu bar + 48 px editor toolbar
      into one chrome treatment sharing `menu_frame`.
- [ ] Add named radius tokens (`RADIUS_CONTROL 8`, `RADIUS_SURFACE 6`) and
      replace literals at `design.rs:108/137/157/349`, `ui.rs:3438`.
- [ ] Add `status_pill` real pill fill/stroke; apply `tab_button` pill
      variant to `workspace_tabs`; filled-row variant for settings sidebar.
- [ ] Move `panel_heading` (15), `category_header` (13),
      `toolbar_button` (12) onto `TextStyle` tokens.
- [ ] Tokenise viewport chip colours (`ui.rs:3435-3474`) into `design.rs`.
- [ ] Remove New/Open/Save duplication from the Project menu (`ui.rs:125-131`).
- [ ] Decide tool-rail vs toolbar duplication (keep one home) per
      `UI_COMPONENT_SYSTEM.md`.
- [ ] Add thumbnails to `render_gallery` rows.
- [ ] Research note: `OVERNIGHT_PROGRESS.md`/`NEXT_SESSION.md` both flag
      "editor visual layout still needs human eyes" — walk every workspace
      on screen before/after this redesign; the `0xc0000409` crash
      investigation stays open and untouched by design work.
