# UI component system — CUBES editor

Proposed tokens and component inventory for `apps/vela-editor/src/design.rs`
(+ call sites in `ui.rs`). Every existing component is listed by its current
name with a **Keep / Replace / Redesign** verdict. Nothing here needs a new
UI framework — egui stays; this is naming and converging what exists.

## 1. Colour roles (light / dark / reduced)

Tokens already in `design.rs` (keep values; promote the two app-bar literals
and the selection alpha to named constants):

| Role | Dark | Light | Reduced-effects |
|---|---|---|---|
| Accent | `#129EBE` | `#129EBE` | same |
| Accent muted (active fill) | `#0A6E8C` | `#129EBE` (current light uses raw ACCENT as `accent_fill`, `design.rs:71`) | same as theme |
| Panel | `#122C36` | `#E6F5F8` | same |
| Raised | `#1C4250` | `#FCFEFF` | same |
| Hover | `#266870` | `#C8ECF2` | same |
| Input well | `#0E2630` | `#FFFFFF` | same |
| Border | `#3A7A8C` | `#9CD0DA` | same |
| Text / muted | `#E8F8FA` / `#94C0CA` | `#10323C` / `#527A84` | same |
| App bar | `#0D5C74` → `APP_BAR_DARK` | `#B0E0EA` → `APP_BAR_LIGHT` | flat panel colour, no edge light |
| Warning / Error / Success | `#E8A840` / `#E2606E` / `#48B676` | same three | same |
| Selection fill | accent @ alpha 120 | accent @ alpha 120 | alpha 120 (state, not effect) |
| Viewport chip | `rgba(14,64,80,205)` → token `CHIP_FILL` | panel fill opaque | opaque `RAISED` |

Semantic colours are theme-invariant (already true). Reduced-effects mode
does not exist yet — `apply(context, dark)` (`design.rs:47`) takes one bool;
add an options parameter (see Frutiger doc §7) rather than a third theme.

## 2. Spacing scale (proposed completion of the existing scale)

Existing: `SPACING_XS 4 / SM 8 / MD 12 / LG 18` (`design.rs:12-15`).
Proposed additions, named once and used everywhere:

| Token | Value | Replaces (current literals) |
|---|---|---|
| `SPACING_XS` | 4 | — |
| `SPACING_SM` | 8 | menu/window margins (`design.rs:113-114`) |
| `SPACING_MD` | 12 | — (panel padding today) |
| `SPACING_LG` | 18 | — |
| `SPACING_XL` | 24 | `interact_size.y` (`design.rs:115`) neighbourhood, panel gaps |
| `SPACING_2XL` | 32 | section breathing room in dialogs |
| `GAP_ITEM` | 7 | `item_spacing` (`design.rs:111`) — keep 7, name it |
| `PAD_BUTTON` | (10, 6) | `button_padding` (`design.rs:112`) — keep, name it |
| `ROW_H` | 24 | `interact_size.y` |
| `ICON_BTN` | 26 | `icon_button` size (`design.rs:337`) |
| `TOOL_MIN_W` | 44 | `toolbar_button` min size (`design.rs:226`) |

Rule: no new spacing literal in `ui.rs`/`design.rs` without a token.
Viewport chip margins (10,6) at `ui.rs:3439` become `PAD_BUTTON`-family
tokens.

## 3. Radius and type scales

Radius (two values, see Frutiger doc §5): `RADIUS_CONTROL 8`
(widgets today `design.rs:108`; `icon_button` ground 7 → 8, `design.rs:349`;
viewport chip `ui.rs:3438`), `RADIUS_SURFACE 6` (`panel_frame`
`design.rs:137`; `surface_frame` 4 at `design.rs:157` → 6).
`status_pill` radius = half height (true pill, new).

Type: keep egui `TextStyle`s set in `apply()` — Small 12, Body 14,
Button 14, Heading 19 (`design.rs:117-128`) — and move the hard-coded
overrides onto named roles:

| Role | Size/weight | Today |
|---|---|---|
| Caption | 11, muted | ad-hoc `.small()` calls |
| Small | 12 (`TextStyle::Small`) | — |
| Body/Row | 14 | `panel_heading` 15 strong → Title |
| Title | 15 strong | `design.rs:166` hard-coded |
| Section | 13 strong | `category_header` `design.rs:191` hard-coded |
| Button | 14 (`TextStyle::Button`) | `toolbar_button` 12 → Small-on-button exception documented, or 14 |

## 4. Component inventory

States for every interactive component: **default / hover** (raised fill +
accent stroke, `design.rs:91-93`) **/ active-selected** (accent-muted fill,
`design.rs:94-96`) **/ disabled** (muted text, no fill change) **/ keyboard
focus** (egui default — verify visible; add accent stroke via visuals if
missing). `icon_button` currently has selected/hover/disabled only via
colour; keep.

### App bar — `menu_frame` + `menu_bar` (`ui.rs:68-180`) — Redesign (visual)

Keep structure (identity left, session state right). Changes: promote fills
to tokens, add edge-light line, merge visual language with the toolbar
below (one glass frame, two rows). CUBES wordmark 16 bold accent + Cube
icon + weak "Creative Studio" stays. Dirty indicator `●` WARNING
(`ui.rs:173-176`) stays. Project menu loses New/Open/Save duplicates
(`ui.rs:125-131`).

### Editor toolbar — `editor_toolbar` (`ui.rs:182-313`) — Redesign (visual)

48 px, `panel_frame`. Keep contents; restyle to share app-bar glass.
Transport cluster (Play/Pause/Stop/Theme/MCP, right-aligned `ui.rs:259-310`)
keeps `toolbar_button("MCP")` text exception — document why MCP is text
while neighbours are icons, or give it an icon (new `Icon::Mcp` plug glyph).

### Workspace tabs — `workspace_tabs` (`ui.rs:387-407`) + `tab_button` — Redesign

Five workspaces (Studio/World Lab/Render Lab/Game Studio/AI Studio) as
**pill tabs**: inactive = transparent, muted text; hover = raised fill;
active = accent-muted fill + white text (dark) / accent fill (light).
`tab_button` gains a `variant` (Underline for dock tabs, Pill for
workspaces, Row for settings sidebar). Fix silent no-highlight when docks
are rearranged (`current_workspace` → `None`, `ui.rs:330-342`): show last
workspace dimmed or a "Custom" state — lead picks; silent is the bug.
AI Studio's click side-effect (opens MCP settings, `ui.rs:398-404`) gets a
visible affordance or moves into the panel.

### Tool rail — `tool_rail_panel` (`ui.rs:463-525`) — Keep, deduplicate

52 px left rail, Move/Rotate/Scale/Sculpt + Camera-frame. Verdict: keep
the rail (point-of-work tools are a good Bryce-editor trait), remove the
duplicate transform quartet from `editor_toolbar` **or** remove from rail —
not both. This doc recommends: rail keeps tools (with key hints W/E/R in
tooltips, already present); toolbar keeps undo/redo/transport only.
Lead may invert; record the decision in `ui.rs` comments (current comment
at `ui.rs:458-462` argues the opposite — update it either way).

### Panels — `panel_frame` (`design.rs:134-138`) — Keep + tokenise

Inner margin `SPACING_MD`, radius 6 → `RADIUS_SURFACE`. No fill (inherits
`panel_fill`) — keep; document that choice so nobody "fixes" it blindly.

### Panel heading — `panel_heading` (`design.rs:164-174`) — Keep, tokenise type

Title strong + weak subtitle + separator. Move 15 px to Title role.
Used by hierarchy/inspector/world/assets/settings — good single pattern.

### Section headers — `section` / `property_section` / `category_header` — Consolidate

Three near-identical collapsibles exist: `section` (`design.rs:176-185`,
adds spaces), `property_section` (`design.rs:275-280`, plain), and
`category_header` (`design.rs:189-199`, Godot-style title+rule, currently
unused in the read paths of the World inspector which uses bare labels).
Verdict: keep `property_section` for inspector property groups (stable
`id_salt`, default-open — correct), keep `category_header` for World Lab
major sections (Terrain/Sky/Water/Scatter), delete or deprecate `section`
after migrating Settings pages (`ui.rs:3779+` uses it throughout).
One pattern per altitude: category (page) > property section (group).

### Buttons — `toolbar_button` (`design.rs:216-231`), `command_button` (`ui.rs:409-417`), raw `ui.button` — Consolidate

`toolbar_button`: keep (min 44×24, tooltip, selected state), type 12 → role.
`command_button`: keep (enabled-state aware). Raw `ui.button` calls in
`world_inspector` (`ui.rs:2065,2077,2086`), preset chips and Settings
Apply/Cancel (`ui.rs:3741-3746`) must go through `command_button` or a new
`preset_button` (card variant below) — no bare buttons in panels.

### Sliders & fields — raw egui + `labelled_field` / `property_row` / `color_editor` — Keep patterns, finish rollout

`labelled_field` (`design.rs:201-206`) + helper-text-under-slider (World
inspector pattern, `ui.rs:1927-1969`) is the house slider pattern: keep,
and require the muted one-line explainer for every non-obvious slider.
`property_row` (`design.rs:284-301`, revert-to-default undo icon) is the
best component in the file — keep and extend to World sliders (today only
Exposure uses it, `ui.rs:1993-2003`). `color_editor` (`ui.rs:2105-2128`,
swatch button, drag gesture flags) — move to `design.rs` as `color_field`;
its gesture plumbing (started/stopped → undo checkpointing) is load-bearing.
`search_field` (`design.rs:208-214`) keep everywhere (hierarchy, inspector
filter, assets, settings).

### Hierarchy rows — `hierarchy_row` (`ui.rs:704+`), `hierarchy_panel` — Keep, polish

Depth indent 14 px/depth, `v`/`>` small_button expander (propose chevron
glyph drawn by painter, not text), type icon via clickable `icon_button`
(selects — keep), `selectable_label` name with `#id` tooltip, shift/ctrl
multi-select, double-click rename inline (140 px field), DnD reparent +
context menu. States: selected (selection fill), hover (raised),
drag-over-parent (accent stroke — verify exists in the truncated tail of
the fn; if absent, add). Counts header ("N nodes · M selected",
`ui.rs:537-545`) keep.

### Inspector sections — Object (Transform/Mesh/…) + World — Keep Object, redesign World

Object inspector is the model: `property_filter`, `property_section` per
component, `property_row` with revert. World inspector (`ui.rs:1848-2103`)
redesign onto the same components + preset cards (below) + Bryce ordering
(terrain/sky/water/scatter per the workflow doc). Legacy-sky warning block
(`ui.rs:1856-1868`) keep verbatim behaviour.

### Dialogs — `settings_window` exemplar (`ui.rs:3657-3764`) — Redesign locally

920×640 default, sidebar 22% clamped 140–176 px, `surface_frame` boxes,
Apply/Cancel bottom-right, Reset bottom-left. Fixes: sidebar tabs become
Row-variant (filled selected row, no underline); Apply becomes the single
accent-filled primary button (Aero commit-page pattern); search field
stays on top. Other windows (`project_modal`, `welcome_window`,
`template_window`, `command_palette`, `help_window`, `about_window` —
declared in `show()`, `ui.rs:53-65`) should adopt: panel_heading, token
margins, primary-action-right. Audit each; do not assume they match.

### Gallery cards — `render_gallery` (`ui.rs:2290-2323`) — Redesign (new component)

Today: text rows. Proposed `gallery_card`: thumbnail (load via existing
`image` crate already used for dimensions at `ui.rs:2274`), name, WxH,
KiB, hover = accent stroke, click = open in OS viewer / set as viewport
backdrop (lead picks; simplest first: reveal/open). Grid: flowing rows of
fixed 160×120 thumbs. Empty state already exists — keep copy pattern.

### Progress — (none exists) — New

Needed by async CPU proof (`render_landscape` already reports per-band rows
via `on_row`, `offline.rs:383-387`; the editor passes `&|_|{}` and
`cancel=false`, `state.rs:2745-2746`). Proposed `progress_bar(ui, frac?,
label)`: accent fill on input-well track, radius `RADIUS_CONTROL`, label
muted Small ("Rendering landscape… 42%"), Cancel button wired to the real
`AtomicBool`. Homes: World inspector under the proof button, status bar
while running. Indeterminate state for MCP scatter/terrain generation.

### Status bar — `status_bar` (`ui.rs:3576-3655`) — Keep, pill fix

26 px bottom bar: project, device-lost ERROR (keep — honest failure
state), modified pill, Editing pill, tool name, selection, backend,
FPS pill with 55/30 thresholds. Only change: `status_pill` becomes a real
filled pill (see §4 buttons) and FPS text uses the pill fill tinted by
semantic colour at low alpha.

### Viewport toolbar chip — inline Frame (`ui.rs:3432-3492`) — Redesign (tokenise)

Extract to `design::viewport_chip_frame(dark, reduced)` in `design.rs`:
fill token, accent stroke, radius `RADIUS_CONTROL`, margin (10,6).
Contents keep: Perspective, play state (accent), selection name
(`#8CE0EE` strong or "Nothing selected" muted), Focus `toolbar_button`.
Add slots (disabled until systems exist): vfov readout, shot-bookmark
menu (Bryce doc step 7).

### Icons — `Icon` enum + `paint_icon_shape` (`design.rs:310-523`) — Redesign (filled)

See Frutiger doc §6. Inventory today: Move, Rotate, Scale, Sculpt, Undo,
Redo, Play, Pause, Stop, Theme, Eye, EyeOff, Lock, Unlock, Cube, Camera,
Light, Node, Folder (19). Add: Terrain, Water, Fog, Sky, Scatter, Render,
Mcp. `draw_icon` (16 px row glyphs) keep API, silhouette-only rendering.

### `empty_state` / `separator` / `status_pill` — Keep / Keep / Replace

`empty_state` (`design.rs:259-266`) good — keep, add optional action
button slot (gallery/settings use cases). `separator` (`design.rs:268-272`,
2+line+2) keep but count its 5 px in panel rhythm audits.
`status_pill` (`design.rs:254-257`) **Replace** with true pill:
filled rounded rect, semantic-colour text on tinted fill (alpha ~35),
1 px semantic stroke. Same call sites (`ui.rs:158,3604,3614,3651`).

## 5. What "done" looks like

A worker opening any panel finds: spacing only from tokens, radius 8 or 6,
type only from roles, buttons only via `toolbar_button`/`command_button`/
preset cards, sliders only with explainer text, sections at two altitudes
only, and every state (hover/active/disabled) coming from `apply()` visuals
or the named components — zero one-off `Frame::new().fill(...)` in `ui.rs`.

## Implementation checklist

- [ ] Add tokens: `APP_BAR_DARK/LIGHT`, `CHIP_FILL`, `SPACING_XL/2XL`,
      `GAP_ITEM`, `PAD_BUTTON`, `ROW_H`, `ICON_BTN`, `RADIUS_CONTROL/SURFACE`.
- [ ] `tab_button` variants (Underline/Pill/Row); workspace tabs → Pill;
      settings sidebar → Row; fix no-workspace-highlight case.
- [ ] `status_pill` true pill; FPS/editing/modified call sites unchanged.
- [ ] Deduplicate transform tools (rail vs toolbar) — one home, comment updated.
- [ ] Move `color_editor` → `design::color_field`; extend `property_row`
      revert to all World sliders; explainer text mandatory.
- [ ] Consolidate sections: `property_section` (groups) +
      `category_header` (page sections); migrate Settings off `section`.
- [ ] Extract `viewport_chip_frame` to `design.rs`; tokenise chip colours.
- [ ] `gallery_card` with thumbnails; `progress_bar` + async proof wiring.
- [ ] Dialog pass: settings sidebar Row tabs, accent Apply; audit
      project/welcome/template/command-palette/help/about windows.
- [ ] Filled icon set + 7 new glyphs; chevron expander in hierarchy/assets.
- [ ] Reduced-effects plumbing: `apply()` options parameter (lead approves
      signature), Settings → Appearance toggle.
