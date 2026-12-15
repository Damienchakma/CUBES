# Frutiger Aero art direction — CUBES editor

Scope: the editor chrome only. This is CUBES' house style because
`design.rs` already committed to it ("the aqua of the Frutiger Aero era",
`design.rs:17-19`). This doc turns that comment into enforceable rules.
All hex values below are the **current** `design.rs` tokens unless marked
"proposed". Sources summarised in my own words:
https://en.wikipedia.org/wiki/Frutiger_Aero and
https://en.wikipedia.org/wiki/Windows_Aero

## 1. What Frutiger Aero is (the brief in one paragraph)

Mid-2000s to early-2010s interface style (Windows Vista/7 Aero, Wii-era
consoles, Web 2.0 gloss): translucent glass framed over bright nature
photography, saturated cyan/blue/green/yellow, skeuomorphic controls that
look like lit physical objects, one hard gloss highlight along the top of
every raised surface, rounded corners everywhere, humanist type (Segoe
UI), and rendered 3-D icons with a floor shadow. The feeling is optimism:
technology that looks clean, wet and alive. It died with flat design in
2012–13; CUBES revives it deliberately as identity, so it must be applied
with restraint — a professional creative tool, not a screensaver.

## 2. Palette

Current tokens (keep — hues are right, shapes are the problem):

| Token | Hex | RGB | Role |
|---|---|---|---|
| `ACCENT` | `#129EBE` | 18,158,190 | Identity aqua: active tab, selection stroke, hover stroke, CUBES wordmark |
| `ACCENT_MUTED` | `#0A6E8C` | 10,110,140 | Active widget fill in dark theme |
| `WARNING` | `#E8A840` | 232,168,64 | Dirty dot, modified pill, FPS < 55 |
| `ERROR` | `#E2606E` | 226,96,110 | Device-lost, FPS < 30, field errors |
| `SUCCESS` | `#48B676` | 72,182,118 | FPS ≥ 55 |
| Dark panel | `#122C36` | 18,44,54 | Panel/window fill, dark |
| Dark raised | `#1C4250` | 28,66,80 | Buttons, inactive widgets |
| Dark hover | `#266870` | 38,88,104 | Hovered widgets |
| Dark border | `#3A7A8C` | 58,122,140 | 1 px panel/widget borders |
| Dark input | `#0E2630` | 14,38,48 | Text fields, tree wells (`extreme_bg_color`) |
| Dark text / muted | `#E8F8FA` / `#94C0CA` | 232,248,250 / 148,192,202 | Primary / secondary text |
| Light panel | `#E6F5F8` | 230,245,248 | Panel fill, light |
| Light raised | `#FCFEFF` | 252,254,255 | Raised surfaces, light |
| Light hover / border | `#C8ECF2` / `#9CD0DA` | 200,236,242 / 156,208,218 | Hover fill / borders, light |
| Light text / muted | `#10323C` / `#527A84` | 16,50,60 / 82,122,132 | Primary / secondary text, light |
| App bar (dark/light) | `#0D5C74` / `#B0E0EA` | 13,92,116 / 176,224,234 | `menu_frame` fills — **proposed: promote to named tokens** `APP_BAR_DARK/LIGHT` |

Rules:

- `ACCENT #129EBE` is the only saturated colour allowed on chrome.
  Warning/error/success are semantic only — never decorative.
- Dark theme is the default (`state.rs:634 dark_theme: true`) and the
  identity theme: deep ocean glass, not neutral grey. Light theme is the
  "pale glass" variant; it must keep the same accent and borders, never
  drift to plain white/grey (`LIGHT_PANEL #E6F5F8` is correctly aqua-tinted).
- Selection fill is accent at alpha 120 (`design.rs:97`); keep alpha ≤ 120
  so selected rows stay readable over any panel.

## 3. Surface and material rules (glass, gloss, gradients)

Aero materials, translated to what egui `Frame` can honestly do:

**Allowed**

- Flat glass fills from the palette above (what exists today).
- **Edge light**: a 1 px line at the top inner edge of raised surfaces and
  the app bar, white at ~18–25% alpha in dark theme, white at ~60% in
  light theme. This is the gloss band. It is the *only* gloss CUBES draws.
- 1 px borders in border tokens; hover adds `ACCENT` stroke
  (already in `apply()`, `design.rs:93`).
- Translucency **only** for floating-over-viewport chrome: the viewport
  toolbar chip (`ui.rs:3435-3439`, fill alpha 205) is the one legitimate
  Aero-glass element. Keep alpha ≥ 200 so text contrast survives bright
  skies.
- Subtle vertical two-stop gradient on the app bar only (`menu_frame`),
  top stop one step lighter. egui has no gradient fill for `Frame`; if
  implemented, paint it manually via `Painter` rects clipped to the frame
  rect — do not fake it with stacked frames.

**Forbidden**

- Gradients on buttons, inputs, sliders, tabs or text (unreadable, and
  every 2007 Web-2.0 sin lives here).
- Drop shadows heavier than egui's window shadow; no fake blur behind
  glass (egui cannot blur behind a panel — translucent fills only).
- Gloss band across the *middle* of a control (the infamous "gel button"
  split). Edge light goes at the top edge only.
- Saturated accent fills on large areas: active-widget fill uses
  `ACCENT_MUTED` in dark theme for exactly this reason. Keep it.
- Nature photography, bubbles, lens flare or aurora stock art anywhere in
  chrome. The era loved imagery; a tool at 100% zoom for 8 hours cannot.
  (Welcome/template windows are the only place imagery is permissible,
  and only CUBES-generated renders.)

**Where gloss applies** (in priority order): app bar (`menu_frame`) →
viewport chip → raised buttons (`toolbar_button`, `icon_button` selected
state) → `surface_frame` boxes in Settings. Panels themselves stay flat —
Aero window glass was the frame, the client area was calm.

## 4. Typography

Current reality (`design.rs:117-128`): egui default proportional at
Small 12 / Body 14 / Button 14 / Heading 19, with hard-coded overrides
(heading 15 strong in `panel_heading`, 13 in `category_header`, 12 in
`toolbar_button`, 16 for the CUBES wordmark).

Direction:

- Bundle or select a humanist sans with Segoe-like proportions if
  licensing allows at integration time; until then the default face is
  acceptable but sizes must come from tokens (see
  `UI_COMPONENT_SYSTEM.md` §3 for the scale). Do not embed a proprietary
  font.
- Scale: Caption 11, Small 12, Body 14, Title 15 (panel headings),
  Display 19 (dialog titles only). CUBES wordmark: 16 bold accent — keep
  as the single branding exception.
- Sentence case everywhere; no tracked all-caps labels (the era didn't,
  and egui default rendering makes them muddy at 12 px).
- Helper text is always muted token at Small size (pattern already used
  in `world_inspector` and hierarchy counts — keep and formalise).
- Numbers in status/FPS/coordinates: tabular figures if the chosen face
  has them; otherwise right-flush is enough.

## 5. Shape language

Two radii, named (currently five unnamed values — see gap list in
`DESIGN_RESEARCH.md`):

- `RADIUS_CONTROL = 8` — buttons, inputs, icon buttons, viewport chip
  (today: widgets 8 at `design.rs:108`, chip 8 at `ui.rs:3438`,
  `icon_button` fill 7 rounded to 8).
- `RADIUS_SURFACE = 6` — panels, `surface_frame` boxes, menus, dialogs
  (today: `panel_frame` 6 at `design.rs:137`; `surface_frame` 4 at
  `design.rs:157` should move to 6 or be justified as "inset" tier).

Everything else square: separators are 1 px lines, tree indent steps are
14 px (`ui.rs:707`), no pill shapes except `status_pill` (radius = half
height) and workspace tabs (pill variant, radius 8 full).

## 6. Iconography direction

Current: original 1.4 px stroked line glyphs (`paint_icon_shape`,
`design.rs:366-523`), 26 px buttons, 16 px row glyphs via `draw_icon`.
Direction (must stay 100% original shapes — no tracing era icon sets):

- Move from stroke-only to **filled two-tone**: main silhouette filled in
  text/accent colour, one inner detail knocked out or stroked. At 16 px a
  filled glyph survives; a 1.4 px stroke does not.
- Selected state keeps the accent-tinted rounded ground
  (`design.rs:346-351`) — that part is already Aero-correct.
- New World Lab glyphs needed (add to `Icon` enum): Terrain (mountain
  profile), Water (waves), Fog/haze (stacked bars fading), Preset/Sky
  (half-sun over horizon), Scatter (dots over ground line), Render
  (frame + corner marks). Reuse the viewport chip and preset cards as
  their homes.
- One stroke weight per size tier only: buttons ≥ 26 px may carry a
  1.4 px detail stroke; 16 px row glyphs are silhouette-only.
- Every icon keeps a tooltip (existing convention in `icon_button`,
  `toolbar_button`) — Aero's live-thumbnail/hover-glow idea translated:
  hover = accent stroke + raised fill, already the widget behaviour.

## 7. Reduced-effects mode (proposed, not yet implemented)

There is no such mode today: `apply(context, dark)` takes one bool and
light theme doubles as the flat look (`design.rs:140-142` comment).
Proposed contract for whichever worker implements it:

- Preference: "Reduce effects" checkbox in Settings → Appearance
  (next to Dark theme, `ui.rs:3778-3784`), persisted in
  `EditorPreferences`, passed into `design::apply` as an options struct
  so the signature grows once: `apply(ctx, theme: ThemeChoice)` where
  `ThemeChoice { dark, reduced_effects }` or similar — lead's call.
- Reduced effects rules: no edge-light lines, no translucency (viewport
  chip becomes opaque panel fill), no gradients, borders stay, radii
  stay (shape is not an "effect"), selection alpha unchanged. Identity
  accent survives (per the existing `menu_frame` comment's promise).
- Default: off in dark theme, on implicitly in light theme until the
  preference exists — i.e. light theme keeps today's flat look.
- Honour OS reduce-motion/transparency settings later if the platform
  crate exposes them; do not block the manual toggle on that.

## 8. Do / Don't (with era examples)

Do:

- App bar as one glass strip with edge light, like a Vista title bar
  fused with its taskbar — CUBES' two stacked bars (`ui.rs:68-71`,
  `182-188`) should read as one frame.
- Hover glow in accent (Vista taskbar buttons lit with their icon's
  dominant colour; CUBES equivalent: accent stroke, `design.rs:93`).
- Command-link rows for choices: icon + bold title + muted one-liner
  (Aero wizards). Apply to preset buttons and template picker.
- Filled pill for state (FPS, Editing/Playing) like Vista notification
  chips.

Don't:

- Gel-button split gloss, rainbow gradients, or glass text (2006 called).
- Nature wallpapers behind panels (Bliss belongs to the desktop, not to
  a 10-hour editing session).
- Icon-only mystery meat without tooltips (accessibility and discoverability).
- All-caps 9 px labels, letter-spaced eyebrows, or any flat-design
  intrusion (sharp corners, grey-on-grey) that breaks the aqua identity.
- Copying Vista/7 icon artwork, Segoe UI, or Microsoft phrasing tone
  verbatim — principles only, all CUBES art original (the existing
  `design.rs:310` comment sets this precedent).

## Implementation checklist

- [ ] Promote `menu_frame` colours to named tokens; add edge-light line
      to `menu_frame` and viewport chip (top inner edge only).
- [ ] Introduce `RADIUS_CONTROL 8` / `RADIUS_SURFACE 6`; replace literals
      (`design.rs:108/137/157/349`, `ui.rs:3438`); move `surface_frame`
      4 → 6 or document as inset tier.
- [ ] Icon pass: filled two-tone glyphs at 26 px, silhouette-only at
      16 px; add Terrain/Water/Fog/Sky/Scatter/Render icons.
- [ ] Add "Reduce effects" preference + `apply()` options; wire Settings
      → Appearance checkbox; reduced mode kills edge light + translucency.
- [ ] Unify menu bar + editor toolbar chrome (one glass frame language).
- [ ] `status_pill` becomes a true filled pill (see UI_COMPONENT_SYSTEM).
- [ ] Bundle/license-check a humanist sans; until then, tokenise sizes
      (15/13/12 overrides in `design.rs:166/191/225`).
- [ ] Audit welcome/template windows: imagery only if CUBES-generated.
