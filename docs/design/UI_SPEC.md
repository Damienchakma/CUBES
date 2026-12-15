# CUBES editor — UI specification

Status: **normative behaviour spec** companion to `ART_DIRECTION.md`
(looks/tokens) and `tokens.json` (values). Where this file says "token",
ART_DIRECTION/tokens.json decide the value; this file decides layout,
interaction and persistence. Code anchors are `file:line` as read
2026-12-15; they are starting points for the implementer, not contracts
that behaviour must stay where it is.

Web research note: `websearch` failed this pass (HTTP 402). `webfetch`
verified egui_dock 0.23 documentation (latest targets egui 0.38 — see
§1.4) and resvg licensing. Editor-layout precedents (Unreal/Unity/Godot/
Blender/Bryce) are applied from prior in-repo research
(`DESIGN_RESEARCH.md`, `BRYCE_INSPIRED_CREATIVE_WORKFLOW.md`) and marked
as precedent, not as freshly verified fact.

---

## 1. Window and dock system (egui 0.37, no new framework)

### 1.1 The three surface kinds

| Kind | egui vehicle | Examples | Movable | Resizable | Persisted |
|---|---|---|---|---|---|
| Docked panel | `egui::Panel::left/right/bottom/top` (existing) | Outliner, Inspector, bottom dock, status bar | No (docked) | Yes (panel resize) | Widths/height/tabs in `FixedDockLayout` (existing) |
| Floating window | `egui::Window` | Settings, command palette, dialogs, welcome | **Yes — always** | Yes, except content-sized micro-dialogs | Geometry per window ID (§1.3) |
| Overlay | `egui::Area` / frame inside CentralPanel | Viewport chips, play controls (`ui.rs:3088` `Area` precedent) | Fixed to viewport anchors | No | No (derived from viewport rect) |

Floating panels-as-windows ("pop out the inspector") are **phase 2**
(§1.5). V1 ships movable/resizable *windows* correctly; docked panels
stay docked in their slots with tabbed content. That is the Unreal/
Blender shape (fixed dock regions, tabbed panels) without pretending
egui 0.37 gives us free-form docking.

### 1.2 Window rules (every `egui::Window` in the editor)

1. **Movable by title bar, always.** No `anchor()`-pinned windows except
   the command palette (§11). Anchoring is what made Settings feel like
   a slab bolted to the screen (D5). Initial position is computed once
   (§1.3), then the window belongs to the user.
2. **Resizable** with a real minimum size; content scrolls internally
   instead of overflowing. `min_size` is in points and is part of the
   spec per window (§1.3 table).
3. **Closable three ways, always:** title-bar × (via `.open(&mut bool)`,
   ≥28pt hit area), a labelled footer/header **Close** or **Cancel**
   button (kills bare-X D7), and **Esc** (§1.6 stack). A window whose
   only exit is × is a spec violation.
4. **Sized to content, capped by screen:** width = `min(preferred,
   92% of screen width)`, height = `min(content, 86% of screen height)`,
   enforced per frame from `ctx.screen_rect()` — this is what keeps
   dialogs usable at 200% scale on 1280×720 (§2).
5. **Draft semantics stay explicit:** Settings edits a draft clone
   (`state.rs:949,977` `apply_settings`/`cancel_settings` — keep this
   model). Closing via ×/Esc/Cancel **discards** the draft, exactly as
   `response.is_none() → cancel_settings()` does today (`ui.rs:3713`),
   but the footer shows an "Unsaved changes" indicator while the draft
   differs from applied preferences, so discard is never silent.
6. **One primary action, bottom-right** (Aero commit-page pattern):
   primary-filled button (ART_DIRECTION §2.3), secondary buttons to its
   left, destructive/reset actions bottom-left, visually separated.
7. **Modal vs non-modal is declared, not implied.** True modals (new
   project, unsaved-changes confirm, reset confirm) dim the editor
   behind them (backdrop token) and block editor input. Settings,
   palette, help/about/welcome/template windows are non-modal and must
   never dim.

Window inventory with normative geometry:

| Window | Mode | Default size (pt) | Min (pt) | Max width | Close semantics |
|---|---|---|---|---|---|
| Editor Settings | non-modal, movable | 880×600 | 640×420 | 92% screen | Cancel (discard draft) |
| Command palette | non-modal, top-centre anchored (§11) | 560 wide, content height (max 360 list) | — | 92% | Close (no draft) |
| New/Open project | **modal** | 480 wide, content | 420×auto | 92% | Cancel |
| Welcome | non-modal | 440 wide (existing) | — | 92% | Close |
| Templates | non-modal | 440→560 wide (needs room for cards, §10) | 440 | 92% | Close |
| Quick Start / About | non-modal | 460 / 360 wide (existing) | — | 92% | Close |
| Confirm (generic) | **modal** | 420 wide, content | 360 | 92% | Cancel; destructive action labelled with its verb |

All windows today already use `Window::new(...).collapsible(false)` —
keep `collapsible(false)` (title-bar collapse chevrons waste the one
drag surface we have) and add the missing `.open()` binding. Note the
current Settings window has **no** `.open()` call: it renders no
title-bar close button at all and exits only via Cancel or programmatic
close (D5/D7 root cause).

### 1.3 Persisted geometry format

`EditorPreferences` (schema v2 today, `preferences.rs:224`) gains, with
serde defaults so old files load unchanged (the `FixedDockLayout`
migration pattern at `preferences.rs:247-254,514-537` is the template;
bump `CURRENT_SCHEMA_VERSION` 2→3 and reset only the new layout fields
on future versions, mirroring `future_fixed_dock_version_resets_only_the_layout`):

```jsonc
// in EditorPreferences (camelCase, all #[serde(default)])
"windowGeometry": {                      // windowId -> rect in POINTS
  "editorSettings": { "pos": [x, y], "size": [w, h] },
  "welcome":        { "pos": [x, y], "size": [w, h] }
},
"workspaceLayouts": {                    // per-workspace dock state
  "studio":     { "schemaVersion": 1, "hierarchyWidth": 270, "inspectorWidth": 320,
                  "bottomHeight": 190, "bottomTab": "assets", "inspectorTab": "object",
                  "showHierarchy": true, "showInspector": true, "showBottomPanel": true },
  "worldLab":   { "...": "..." }, "renderLab": { "...": "..." }, "gameStudio": { "...": "..." }
},
"expandedByProject": {                   // outliner collapse state, §5
  "C:/projects/demo/main.velascene": [101, 102, 118]
}
```

- Positions/sizes are **points in the egui coordinate space at save
  time**, clamped on load into the current `screen_rect` (a window saved
  on a 4K monitor must not reopen off-screen on a laptop). Clamp rule:
  size → `[min, 92%×86% of screen]`; pos → keep ≥48pt of the title bar
  on-screen.
- Save triggers: existing `record_hierarchy_width` etc.
  (`state.rs:892-920`) + `save_preferences_if_dirty` — extend the same
  dirty flag to window geometry (record on drag/resize end:
  `response.drag_ended()` / window `inner_response` rect change).
- `FixedDockLayout` stays the per-workspace value type (extract
  visibility booleans into it at implementation; today they live as
  separate `show_*` fields — the workspace-layout map should own them
  per workspace, with the top-level fields becoming the *active*
  workspace's working copy).

### 1.4 Docked panels and `egui_dock` — decision

Keep `egui::Panel` docks. `egui_dock` was evaluated (docs.rs: latest
0.23.0 documents egui 0.38 linkage; a 0.37-compatible pin is
**unverified**, Appendix A of ART_DIRECTION). Adopting it now would
mean a version-skew spike plus reworking every panel into a `TabViewer`
for a feature (free-form docking/pop-out) that is phase 2. Decision:
**no `egui_dock` in v1.** Revisit only with a pinned egui-0.37-compatible
version, a throwaway spike branch, and the "Custom" workspace state
(§3) already working — freeform docking without honest workspace naming
reproduces today's silent `current_workspace() -> None` bug
(`ui.rs:300-311`) at larger scale.

Manual dock rearrangement in v1 = resize panels, show/hide panels,
switch tabs, switch workspaces. If the resulting arrangement matches no
workspace, the workspace pill area shows a `Custom` pill (§3) — never
silent no-highlight.

### 1.5 Phase-2 pop-out (designed now, built later)

Each docked panel header gets a `Pop out` action that re-hosts the same
content function inside a tier-2 `egui::Window` at persisted geometry.
Precondition (do the refactor in v1 whenever a panel is touched):
panel content functions must take `&mut Ui` only and not assume Panel
context — `hierarchy_panel`/`inspector_panel`/`bottom_panel` already
nearly satisfy this; the status bar and app bar never pop out. Viewport
never pops out (single GPU surface).

### 1.6 Esc dismissal stack

Exactly one layer consumes Esc per press, innermost first:
`context menu (egui native) → inline rename (existing, ui.rs:691) →
command palette → modal confirm → Settings (Cancel) → pop-out window
(phase 2) → play-mode pointer capture release (existing behaviour)`.
Implement by checking `consume_key(Escape)` in that order inside
`show()` and returning early; never let two layers close in one press.
Test: open Settings from palette-open state is impossible (palette
closes first) — assert in the screenshot matrix (§13) by capturing
palette-over-Settings dismissal order.

### 1.7 Reset layout

New command `ResetLayout` — "Reset Workspace Layout" (category Editor;
View menu + palette + Settings→Interface). Effect: active workspace
layout := its factory default (§10), window geometry cleared,
outliner expansion cleared for the open scene, console log line
`Layout reset (Studio)` + status-bar transient text. Does **not** touch
theme, scale, projects, or MCP servers. Undoable? No — layout is
preference state, not scene state; the confirm modal is the safety net
(single modal use of "Reset layout?" with Reset/Cancel).

---

## 2. DPI / scale behaviour

### 2.1 Formula (existing, keep)

`app.rs:589-591,1635-1641`: `pixels_per_point = window.scale_factor() ×
clamp(project.ui_scale × preferences.ui_scale, 0.5, 3.0)`, applied only
when changed (no per-frame thrash, and `set_pixels_per_point` must not
be called while egui wants pointer input mid-drag — existing guard
stays). All layout numbers in these specs are **points**; the OS +
user scale product converts to pixels. Font sizes never change (§1.4
ART_DIRECTION).

Consequences engineers must internalise:
- 1280×720 @200% ⇒ 640×360pt workspace. Widgets do not get simpler;
  *panels collapse* (§2.2). A screenshot at this cell must still show
  Play, Close, Apply and the selected object's name.
- 2560×1440 @100% ⇒ 2560×1440pt. Panels must not stretch absurdly:
  inspector max width 480pt effective (today's prefs clamp is 960 —
  keep the storage clamp, add a *display* clamp so ultra-wide screens
  don't produce a 900pt inspector).

### 2.2 Panel-collapse breakpoints (in points, evaluated per frame)

Derived visibility (never overwrites stored user prefs — compute
`effective_show_*` from stored prefs ∧ width rules; restore stored
state when width recovers):

| Available width | Rule |
|---|---|
| ≥1280pt | Everything as stored |
| 900–1280pt | Bottom dock collapsed to stored height but capped at 160pt; hierarchy min-width 232pt enforced |
| 640–900pt | Hierarchy hidden by default (effective), inspector shown; outliner reachable via View menu / floating toggle button in app bar |
| <640pt | **Minimal mode:** viewport + app bar + status bar only; inspector and bottom dock become toggle overlays (tier-3 `Area` panels anchored right/bottom) opened from app-bar buttons; Settings/palette clamp to 92% screen |

Height: if available height <480pt, bottom dock defaults hidden
(effective) regardless of stored state.

### 2.3 Test matrix

Full matrix = resolutions {1280×720, 1920×1080, 2560×1440} × OS/user
scale {100%, 125%, 150%, 200%} = 12 cells. In practice: drive scale via
user `ui_scale` (0.5–3.0 supported) at fixed window sizes; OS DPI is
multiplicative-identical in egui points, so user-scale cells are valid
proxies (state this in evidence filenames). Tier-A captures (§13) run
all 12 for Studio-default and Settings-Appearance; Tier-B spot cells
for every other surface. Fail criteria per cell: clipped primary
actions, text overlap, window positioned off-screen, unreadable
(<Caption) text, scrollbar-less overflow.

---

## 3. Application chrome: ONE app bar

Delete `editor_toolbar` (`ui.rs:185`) as a panel. Its contents migrate
into the single bar. `menu_bar` (`ui.rs:68`) grows from 36pt to the
token height **52pt** and keeps the `menu_frame` identity (plus the
§2.3 gradient/edge-light from ART_DIRECTION).

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ [cube] CUBES │ project-name ● │ File Edit Project View Debug Help │           │
│                                        ( Studio │ World Lab │ Render Lab │   │
│                                          Game Studio )  [Custom]│             │
│                                  ↩ ↪ │ [ai-plug ●] [display] │ [▶ Play][⏸][■]│
└──────────────────────────────────────────────────────────────────────────────┘
```

Normative order (left→right), each item once (D1):
1. Cube mark (wordmark icon, accent) + `CUBES` 16pt Bold + weak
   `Creative Studio` (keep, `ui.rs:76-83`).
2. Primary divider.
3. Project name (strong, truncating) + dirty `●` WARNING with tooltip
   "Unsaved changes" (keep `ui.rs:169-178`). **This is the only
   project-name occurrence in top chrome.**
4. Menus File/Edit/Project/View/Debug/Help with contents restricted to
   existing `CommandId`s (§11 inventory):
   - File: New, Open, Open recent ▸, Save, ─, Editor Settings, Close Editor
   - Edit: Command Palette, ─, Undo, Redo, ─, Rename, Duplicate, Delete, Focus
   - Project: Basic 3D Starter (existing `ui.rs:132`), ─, Reset World to Daylight
   - View: Toggle Hierarchy/Inspector/Bottom/Status, ─, Select Assets/Console/
     Profiler/Animation/Script/Debugger/Renders tabs, ─, Reset Workspace Layout *(new)*
   - Debug: Start/Pause/Resume/Stop Play (existing — move out of Debug
     into transport? Keep menu entries; transport cluster is the primary
     surface), ─, AI & Automation Settings
   - Help: Welcome, Quick Start, About
   Menu items show shortcuts via existing `shortcut_hint` (`ui.rs:401`).
   Project menu must never regain New/Open/Save duplicates (fixed once
   at `ui.rs:130-133` — keep it fixed).
5. Workspace pills, centred: Studio / World Lab / Render Lab /
   Game Studio (`pill_tab_button`, min-width 76pt existing). State
   honesty (fixes the silent-`None` bug, `ui.rs:300`): if the current
   arrangement matches no workspace, show a fifth pill `Custom`
   (muted, tooltip "Arrangement doesn't match a workspace — Reset
   Workspace Layout to restore"). At <900pt width pills collapse to a
   single `Workspace ▾` menu button (same commands).
6. Right cluster: Undo/Redo icon buttons (with shortcut tooltips,
   disabled via `commands::is_enabled` — keep `ui.rs:210-227` logic);
   AI/MCP icon button (`ai-plug`) with status dot (success=connected,
   warning=configured-not-connected, muted=none configured) opening
   Settings→AI (replaces the lone text `MCP` button, `ui.rs:230`);
   theme toggle (`settings-display`, keep `ui.rs:237-249`).
7. Transport cluster (bordered group, right edge): **Play is the
   primary button** (icon+`Play` label in Beginner mode, icon-only +
   `Play preview (F6)` tooltip in Pro), Pause/Resume toggle icon, Stop
   icon. Disabled states from `is_enabled(PlayStop)` etc. In Play mode
   the bar collapses to: identity, mode pill `Playing/Paused`, Stop
   (primary), Pause/Resume — play-mode viewport keeps its overlay
   controls (`ui.rs:3083`) as secondary.

Left tool rail stays (point-of-work tools, `ui.rs:419`) but no longer
duplicates anything in the bar: Move/Rotate/Scale/Sculpt + Frame
Camera, exactly one home each (the toolbar duplicates were already
removed in a prior pass — `ui.rs:207-208` comment; keep that decision).
Rail width 52pt Pro / 72pt Beginner-with-labels (§10). Rail icons are
26pt boxes with 20pt glyphs from the new icon set (ART_DIRECTION §4).

### 3.1 Status bar (26pt, existing panel `ui.rs:3532` — contents normative)

Left→right: mode pill (`Editing/Playing/Paused`, ACCENT) → tool name →
selection (`Name` accent, or `3 nodes selected`, or muted `Nothing
selected`) → dirty pill `modified` (WARNING, only when dirty) → centre
render-queue indicator (hidden when idle; while a CPU render runs:
`Rendering proof… 42% [Cancel]` with progress bar, §9) → right:
quality profile (`{preset} · {backend}`, e.g. `High · Vulkan`, tooltip
= adapter name from `GraphicsStatus`, `state.rs:354`) → FPS pill
(existing thresholds: ≥55 SUCCESS, ≥30 WARNING, else ERROR,
`ui.rs:3600-3607`) → memory **only if a real source exists**:
`PerformanceStats` (`state.rs:338`) has no memory field today — do not
fake it. Spec: add `process_memory_kib` to the stats producer
(platform API) and show `512 MB`; until that lands, show backend text
only (existing behaviour). Device-lost state (ERROR `graphics device
lost` + reason tooltip, `ui.rs:3544-3558`) overrides the left segment
and survives every redesign — honest failure beats decoration.
Project name does **not** appear here (app bar owns it, D1).

---

## 4. Settings window — pilot layout (exact)

This window is the window-system proof. Build it first; every other
window copies it. Replaces `settings_window` (`ui.rs:3613`) in place,
keeping the draft/apply model (`state.rs:944-1048`: `settings_draft`,
`render_draft`, `apply_settings`, `cancel_settings`,
`reset_settings_draft`).

**Window:** `Window::new("Editor Settings").open(&mut settings_open)
.collapsible(false).resizable(true).default_size([880,600])
.min_size([640,420]).max_size(screen×[0.92,0.86])` + persisted
`pos/size` from `windowGeometry.editorSettings` (§1.3); no anchor.
Title bar drag moves it; × closes (= Cancel semantics); Esc = Cancel.

**Inside (top→bottom):**
1. Header (44pt): `panel_heading("Editor settings", "Personal preferences
   and project configuration")` (existing copy) on the left; right:
   modified-draft indicator (WARNING dot + `Unsaved changes`, hidden
   when clean) and search field (existing `settings_search`, width
   220pt). No nested frame.
2. Body (flex): sidebar **200pt fixed** (not 22% — percent sidebar is
   what made the slab stretch), flat (tier-1 fill), hairline right
   border. Rows: `nav_row_button` extended with leading icon:
   `settings-display` Appearance · `settings-layout` Interface ·
   `render-quality` Project · `settings-input` Input Map ·
   `ai-plug` AI & Automation (with status dot when ≥1 server connected).
   Selected row = filled accent (existing `design.rs:293` behaviour —
   underline tabs here were D5-adjacent and are banned by
   ART_DIRECTION §2.3).
   Content: flat, padding `md`, internal `ScrollArea` filling
   remaining height (delete the hard-coded `max_height(480)` —
   `ui.rs:3732` pattern in every tab). Sections use
   `property_section`/`category_header` (one altitude rule:
   category = page group, property section = control group) with
   muted one-line explainers under every non-obvious control
   (existing copy pattern in `interface_settings` — keep the words,
   they are good).
3. Footer (48pt, hairline top border): left `Reset preferences`
   (secondary; two-step inline confirm: first click arms
   `Reset? Click again`, second click resets the draft via existing
   `reset_settings_draft`); right-aligned cluster: `Cancel`
   (secondary) + `Apply` (**primary**, disabled when draft == applied
   and no render draft diff — no fake-enabled primary).

**Per-tab content (grouped, existing fields only unless marked NEW):**
- *Appearance:* Theme [Dark theme ✓, Reduced effects ✓ + explainer];
  Display [UI scale slider+numeric 0.5–3.0× (existing) + preset chips
  100/125/150/200% *(new buttons, set the same field)*]; note text:
  "Project UI scale combines with this setting."
- *Interface:* Panels [Show hierarchy/inspector/bottom/status ✓×4];
  **Beginner mode** toggle *(NEW pref `beginner_mode: bool`, default
  true on first run — §10)* with explainer; Layout [Reset Workspace
  Layout button (§1.7)]; Play-mode camera [look sensitivity slider
  (existing, °/px formatter), invert Y ✓, capture explainer ✓].
- *Project:* Graphics [backend combo, quality preset combo with
  cost-ordered presets from `RenderSettings` (`project.rs`:
  Legacy/Low/Balanced/Medium/High/Ultra/Cinematic/Custom) + explainer
  "applies on restart" where existing `GraphicsStatus` says so];
  Output [width/height, window width/height, target FPS, vsync];
  Quality detail [MSAA, shadows+resolution, exposure, bloom+threshold+
  intensity, wind strength, ambient occlusion+radius]; UI [project
  ui_scale]. Fields marked reserved/not-applied in
  `project.rs` (`internal_render_scale`, `dynamic_resolution_scale`)
  render **disabled with explainer**, never as live-looking controls.
- *Input Map:* existing binding editor (`ui.rs:4123-4507`) unchanged in
  behaviour; add `Reset bindings` secondary button *(NEW, resets draft
  input map to defaults)* if not already present.
- *AI & Automation:* §12.

Search behaviour (existing `setting_visible`, `ui.rs:3722`): typing a
query filters sections across **all** tabs and shows a results header
(`3 settings match "fog"`); clicking a result activates its tab and
scrolls to the section. (Cross-tab jump is *new*; within-tab filtering
exists today and stays as the fallback.)

Pilot acceptance: window opens centred 880×600 @100%, drags, resizes to
640×420 minimum, closes via ×/Esc/Cancel discarding a tweaked draft
(with indicator shown before close), Apply persists and survives
restart **including position/size**, and at 1280×720@200% it fits
92%×86% with footer buttons reachable. Screenshot set in §13.

---

## 5. Outliner (Scene tree) specification

Replaces `hierarchy_panel`/`hierarchy_row` (`ui.rs:483-796`) in place.
Existing assets to keep (do not regress): `HierarchyIndex` rebuild-on-
change (113k-entity forest comment, `ui.rs:588-600`), async-free row
cap of 200 with "Showing 200 of N" footer, search keeping ancestors
(`mark_matching_branches`), shift/ctrl selection semantics
(`state.rs:1149-1190`), double-click rename, DnD reparent payload.

### 5.1 Grouping (kills the flat 176-node list, D3)

Generated content must never land as hundreds of root rows. Convention
(no schema change): a **group** is a plain entity with only a Transform,
no renderable/special components, and ≥1 child; the UI renders it with
the group glyph + a child-count chip (`Scatter — Rocks · 24`). Commands
that generate (`AddTerrain`, `ScatterTerrainRocks/Trees`
`state.rs:2295,2414`, `MakePrefab`, template builders, MCP twins) must
create/reuse a named group parent:
`Terrain`, `Scatter — Rocks`, `Scatter — Trees`, `Village`, `Props`,
`Lights`, `Cameras`, `Water`, `Particles`, `Prefab: <name>`.
`AddEmpty` is the manual group creator (label it `Group (empty parent)`
in the Add menu).

**Group by operation** (panel-header `more` menu + commands
`GroupByPrefix`/`GroupByType` *(NEW)*): takes the current selection (or
all roots when nothing is selected), creates groups, reparents in one
undo checkpoint, logs counts. Prefix rule: split name on first
`[_\-/ ]`, token = group key (`Rock_03`→`Rock`, `Tree_Pine_2`→`Tree`);
names without a separator fall to the type rule. Type rule: dominant
component kind by the §5.2 priority. **Ungroup** lifts children to the
group's parent and deletes the empty group (one checkpoint). This is
also the one-click retrofit for existing saved scenes.

### 5.2 Row anatomy (24pt)

`[indent 16/depth] [chevron 16, painted] [type icon 16] [name, truncating]
[count chip if group/collapsed] ......... [eye 20][lock 20]`

- Chevron: painter-drawn `chevron-right/down` (no more `"v"/">"`
  `small_button` text glyphs). Leaf rows get 16pt spacer. Collapsed
  parents show chip `24`.
- Type icon by priority (first match wins), tooltip = kind label +
  `#id` (existing tooltip format `ui.rs:715-719` kept):
  Camera→`entity-camera` › Light→`entity-light` › AudioSource→
  `entity-audio` › WaterVolume→`water-wave` › Animation→
  `transport-loop` › Particles→`entity-particles` › Script→
  `entity-script` › Physics→`entity-physics` › Material-only→
  `material-layers` › Mesh→primitive glyph (`entity-cube/sphere/plane/
  cylinder`, Terrain→`entity-terrain`) › group-like→group glyph ›
  else `entity-empty`. (Today only 4 of these exist — D9.)
- Eye/lock column: fixed 44pt right gutter, but glyphs paint **only**
  when row hovered/selected, or entity hidden (eye-off paints muted),
  or locked (lock paints at 60% — a safety signal, always visible).
  20pt mini buttons (existing 26pt `icon_button` per row is banned).
  Clicking toggles that entity only (today eye/lock act on the *whole
  selection* via `set_selection_flags` — spec keeps selection-wide
  behaviour when the clicked row is in the selection, single-entity
  otherwise; document in tooltip).
- Name: Body 14; hidden = muted+italic; locked = muted. Tooltip:
  `Type · #id · full name when truncated`.
- States: selected accent@120 (ART_DIRECTION §2.3), hover raised,
  drag-over parent = accent-filled row tint, valid drop-between = 2pt
  accent line at insertion edge (reparent-above/below deferred; drop
  **on** row = reparent under, drop on root row = move to root —
  existing semantics kept, line shows the actual target).

### 5.3 Interactions

- Click select; Ctrl/Cmd+click toggle; Shift+click range over
  *visible* rows (existing); **Ctrl+A selects all visible rows** while
  the panel has focus *(NEW local shortcut, §11)*.
- Double-click or F2 rename inline (existing 140pt field → min 160pt,
  Enter commits/Escape cancels — existing, keep). Rename is the only
  text field allowed to steal focus from the viewport.
- Drag selected rows onto a parent (existing DnD payload switches to
  new icon IDs; payload type stays `Vec<EntityId>`).
- Context menu (existing items + new group ops): Rename (F2) /
  Duplicate / **Group ▸** (By prefix, By type, Ungroup) / Move to root /
  ─ / Delete. All `menu_command` routing, shortcuts shown.
- Header: `Scene` title + `N nodes · M selected` (existing) /
  search field with clear-× + match count (`3 matches`, hidden at 0) /
  primary **Add** button (icon+text menu of existing Add commands +
  Group) / overflow `more` menu (Group by…, Expand all, Collapse all).
  Expand/Collapse all are view-only (no scene mutation, no undo).
- Footer button row (Rename/Duplicate/Delete/Focus, `ui.rs:561-566`)
  is **deleted** — those actions live in context menu + Edit menu +
  shortcuts. The reclaimed 24pt goes to rows. (Beginner mode keeps a
  slim icon+label action strip? No — Beginner guidance lives in the
  empty-state card and tour, §10; a permanent button row teaches
  nothing the context menu doesn't.)
- Collapse state persists per scene (§1.3 `expandedByProject`, cap
  4096 ids/project, 64 projects; prune ids no longer in scene on load).
  Searching temporarily expands ancestors (existing behaviour) without
  mutating stored state; clearing search restores it.
- Performance contract: rows drawn ≤200/frame (existing cap) — with
  grouping, generated scenes are ~10 visible rows by default anyway.
  Prefab thumbnails: phase 2 (prefab entities show `prefab-box` +
  name until a thumbnail cache exists; do not fake thumbnails).

---

## 6. Inspector specification

### 6.1 Layout (both tabs)

Header: panel title = selection name (Object tab) with type subtitle +
kind icon; multi-select banner `N nodes selected — editing the primary
node (mixed values marked)` (existing copy pattern `ui.rs:882-891`,
`mixed_label` kept). Flags row: `#id`, Visible ✓, Locked ✓ (existing).
Name field inline (existing `ui.rs:901`). Property filter (existing
`property_filter`). Body scrolls; sections are `property_section`s with
stable IDs (existing pattern) containing `property_row`s with revert
(existing `design.rs:365` — the best component in the file; extend its
use to every row, including World sliders that today use bare
`egui::Slider`).

### 6.2 Empty state (kills D4) — scene summary card

When nothing is selected (Object tab) or always at the top of World tab
lead-in, show a **summary card** (`surface_frame`, tier-1 flat):
- Title `Nothing selected` + one-line explainer (keep existing copy).
- Counts grid (Caption labels, Body numerals, Fira Mono): Entities,
  Meshes, Terrains, Lights, Cameras, Particles — computed from
  `scene.entities` component kinds (cheap; cache per scene epoch,
  `state.scene_epoch()` exists).
- Environment line: active preset name if recognisable
  (`artistic_presets()` match) else `Custom sky`, + `Open World tab`
  text button.
- Quick actions (icon+label buttons, existing commands only): Add
  Terrain Island, Add Camera, Add Light, Add Cube, Play (F6). Disabled
  states via `is_enabled` where applicable.
This card also serves first-run onboarding (§10).

### 6.3 Sections per component kind

`property_section` per present component, filterable by
`section_matches` (existing). Fields below are the `PropertyKey`s in
`properties.rs` as read; Script/AudioSource/Animation have **no**
editor sections today (they appear only as bare labels with an `X`
remove button at `ui.rs:1773-1786` — D7) — their rows are specified
from their component structs; the implementer adds `PropertyKey`
variants + descriptors following the existing pattern, and must not
invent fields that aren't in the structs.

| Section | Rows (control → unit) | Notes |
|---|---|---|
| Transform | Position (vec3 → m), Rotation (vec3 → °), Scale (vec3 → ×) | existing; drag = one checkpoint (`transform_drag_started` pattern kept) |
| Mesh | Primitive (combo), Asset (text+validate), Visible ✓, Cast shadow ✓; if Terrain: Seed (int + dice button `terrain-seed` *NEW wiring to existing rng*), Resolution (int 2–256), Island ✓, Size/Height note rows writing entity scale (existing caveat — surface it, don't hide it), [Scatter rocks] [Scatter trees] [Erode terrain] action buttons (existing commands) | terrain rows exist (`ui.rs:1029+`) |
| Material | Base colour (`color_editor` → moved to `design::color_field` per prior brief), Metallic (slider+numeric 0–1), Roughness (0–1), Emissive colour+factor, Water surface ✓, Alpha cutout ✓?, textures: Base/Normal/MetallicRoughness/Occlusion (asset text fields + validity) | `?` = confirm field exists in struct before wiring |
| Light | Type (combo), Colour, Intensity (slider+numeric, ×), Range (m), Cast shadow ✓ | existing section `ui.rs:1303` |
| Camera | Controller (combo), Vertical FOV (°), Near/Far (m) if present | existing `ui.rs:1350` |
| Physics | Body type, Mass (kg), Friction, Restitution, Is trigger ✓, Collider, Layer/Mask | existing `ui.rs:1396`; Beginner mode: section collapsed by default |
| Water | Centre X/Z (m), Radius (m), Level (m) + explainer "Level is relative to entity/world origin; reflections need reflected content on screen (SSR)" | existing keys `Water*`; section at `ui.rs:1555` |
| Particles | Enabled ✓, Colour, Rate (/s), Lifetime (s), Speed (m/s), Spread, Gravity scale, Size (m) *(confirm fields)* | existing `ui.rs:1646`; collapsed in Beginner |
| Script | Script path (text, validated) + [Open in Script tab] button | *NEW section* (fixes label-only today) |
| AudioSource | Asset (text), Volume (slider+numeric 0–1), Play on start ✓ *(confirm fields)* | *NEW section* |
| Animation | Clip summary (name, duration, tracks count) + [Open Animation tab] | *NEW summary section*; editing lives in bottom timeline (§9) |
| Components footer | Kind list with **labelled** `Remove` icon+text buttons (Transform non-removable, tooltip explains), Add-component combo (existing kinds + Animation) | replaces bare `X` (D7) |

World tab (inspector `World`): `category_header` groups in Bryce order —
**Sky & Light** (preset cards first — see below, then mode combo,
per-mode colours, sun disc, clouds/atmosphere fields gated by mode as
today `ui.rs:1832+`) → **Fog** (colour, density, sky-blend, height
falloff, base height) → **Terrain & Water** actions mirror (selected
terrain seed/resolution, water level/radius helpers; ***no duplicated
state*** — these rows edit the same entities/properties as Object tab)
→ **Scatter** (count+seed fields feeding existing
`ScatterTerrainRocks/Trees` — today counts are literals (24) in
`commands.rs`; adding count/seed prefs is *NEW wiring*, command
signatures already accept count/seed in `state.rs:2295,2414`). Legacy-
sky warning block (`ui.rs:1856-1868`) kept verbatim.

**Preset cards** (replaces bare preset buttons, D-adjacent): horizontal
scroll row of cards 120×72pt: 3-stop gradient swatch sampled from
top/horizon/fog colours, preset name Caption, active card accent ring +
`Active` chip. Clicking applies immediately (existing
`artistic_presets` values; Retro Dark Fantasy included). Tooltip:
exposure + fog density numbers.

### 6.4 Slider + numeric pattern (house standard)

`design::slider_numeric_row(ui, label, value, range, fmt, unit, modified,
revert_tooltip)`: label 112pt weak → slider (flex, ≥120pt) → numeric
`DragValue` 72pt Fira Mono right-aligned with unit suffix muted
(`m`, `°`, `×`, `s`, `/s`, `kg`) → revert icon iff modified (existing
`property_row` contract). Continuous gestures checkpoint once on
drag-start (existing `gesture_started/stopped` pattern in
`world_inspector` — formalise it here, don't reinvent per slider).
Explainer: muted Small line under the row for every non-obvious field
("Fog density — higher = shorter view distance", etc.). Vector3 rows
keep `vector3_editor` (X/Y/Z `DragValue`s, axis label colours tokenised
from `ui.rs:3346-3348`: X `#E85660`, Y `#68D670`, Z `#5696F0` — move to
tokens, they are gizmo colours shared with §8).

---

## 7. Asset browser specification

Existing: directory tree (`draw_asset_directory`, `ui.rs:2334`),
search, import path+field, rescan, deps count, `not imported` warning,
selection + Open. Keep all of it; restructure presentation:

- Header row: search (existing) · **View toggle** (list `entity-empty`-style
  rows icon / grid icon — `material-layers` vs `render-gallery` glyphs)
  · Rescan (icon+text) · Import primary-adjacent button opening the
  import row (existing path field + `ImportAsset`; native file dialog
  is out of scope — egui has none built in, do not add rfd in v1).
- **List mode** (default): tree as today, chevrons painted (§5 style),
  folder rows with `folder` glyph, file rows with correct kind glyph
  (fixes `asset_icon` D9: png/jpg/webp→`render-still`, gltf/glb/obj/fbx→
  `entity-cube`, wav/ogg/mp3/flac→`entity-audio`, lua→`entity-script`,
  scene→`prefab-box`, material→`material-layers`, else `file-close`→
  generic `entity-empty`). Selected row = accent@120 (today a hard-coded
  blue `rgba(84,148,255,38)` at `ui.rs:2412` — tokenise to selection).
  Meta right-aligned Caption: `{n} deps`, `not imported` WARNING.
- **Grid mode:** flowing cards ≥112pt wide: image files show thumbnail
  (existing `gallery_texture` cache, bounded 64 — keep bound, evict
  LRU-ish by clear-on-overflow as today), others show 48pt kind glyph;
  name Caption below (truncate+tooltip full path).
- **Preview pane:** selecting a file shows a 96pt preview (image) or
  glyph + metadata block under the header strip: path, dimensions/KiB
  (images), dependency count, import validity. Double-click opens
  (existing); single click selects+previews.
- **Drag to viewport:** file rows/cards carry DnD payload `String`
  (path). Viewport accepts: egui DnD drop **and** OS file drops
  (`dropped_files` in raw input — verify 0.37 field name, Appendix A)
  → `ImportAsset(path)` then spawn at viewport centre ground height if
  the asset is a model/scene (existing spawn paths; images/materials
  import without spawning). Drop cursor feedback: accent outline on
  viewport while a valid payload hovers.
- Empty states (existing copy kept): no project → `Open a project and
  press Rescan`; empty project → import hint. Both get an action button
  slot (`design::empty_state` gains optional action — ART_DIRECTION D4
  pattern).
- Footer: `{n} files` + selected path + Open (existing `ui.rs:2322+`).

---

## 8. Viewport specification

Existing core stays: picking (`pick_entity_with_modifiers`), gizmo drag
(`apply_gizmo_drag`), Godot-style orbit/pan/zoom + WASD fly when hovered
(`ui.rs:3306-3340`), sculpt strokes, overlay gizmo painting. Spec adds
the missing chrome around it.

### 8.1 Overlay layout

```
┌─ viewport ───────────────────────────────────────────────────┐
│ [Perspective ▾][Shaded▾]  Editing · <selection>      [⟳][snap]│
│                                        [tools: move/rotate/   │
│                                         scale/sculpt group]   │
│  axes helper (BL)                       view cube (BR)         │
│                                              [bookmarks ▾]    │
└──────────────────────────────────────────────────────────────┘
```

- **Top-left chip** (extends existing `ui.rs:3395` chip; tokens
  unchanged): camera mode menu (`Perspective` ▾ — Orthographic/Top/
  Front/Right entries *disabled with tooltip "planned"* until the
  editor camera supports them; only ship working entries enabled),
  shading menu (`Shaded` ▾: Shaded / Wireframe / Shaded+Wireframe —
  Wireframe entries disabled until renderer pass exists; be honest),
  mode label, selection name (existing). All menus are egui menus over
  tier-3 glass.
- **Top-right tool group** (tier-3 chip): the four transform tools as
  labelled icon buttons (Beginner: text+icon; Pro: icon+tooltip+shortcut)
  — this duplicates the rail **by design**? No: spec decision — the
  viewport group carries *viewport-local* toggles only (Gizmo show/
  hide, Local/Global space *[disabled until implemented]*, Snap toggle
  + step menu 0.25/0.5/1m/1°), and tools keep their single home in the
  rail. Snapping wires into `apply_gizmo_drag` delta quantisation
  (`state.rs:2007`) — *NEW wiring*, toggle persisted in prefs.
- **Camera bookmarks:** chip menu `camera-bookmark`: list named shots
  (position/target/vfov stored in prefs `cameraBookmarks`, *NEW*),
  `Save current view…` (inline name field), entries jump the editor
  camera. No scene-format change (editor prefs only — Bryce brief
  step 7 order preserved).
- **View cube (bottom-right, 72pt):** painter-projected unit cube using
  camera basis (`state.editor_camera()` / `CameraBasis`,
  `state.rs:188`): project cube corners through inverse rotation
  (orthographic), shade 3 visible faces (normal·(0.5,0.7,0.5) light),
  face labels Top/Front/Right Caption. Hover tooltip: `View cube —
  click a face to snap (planned)`; click-to-snap is phase-2 (v1
  non-interactive — do not half-implement picking).
- **Axes helper (bottom-left, 64pt):** X/Y/Z lines from centre using
  the same basis projection, colours = gizmo tokens (§6.4), labels at
  tips. Non-interactive.
- **Selection feedback (today: renderer emissive tint):** v1 keeps
  emissive tint **plus** the egui gizmo (existing) and a projected
  bounding-box outline painted with `world_to_screen` (`ui.rs:3452`)
  over the selection bounds when ≤8 entities selected (1px accent
  stroke, dashed feel via segmented draw — plain is fine, egui has no
  dash without manual segments; segments are cheap: 12 edges × 6
  dashes). Phase 2: stencil/overlay outline pass in the renderer
  (`overlay.wgsl` exists) replacing tint. Acceptance: selection reads
  at 100m in the forest scene without boosting emissive globally.

### 8.2 Play-mode viewport

Existing full-screen viewport + tier-3 control area (`ui.rs:3083`):
Play/Pause/Stop labelled buttons, mode pill, `Esc exits pointer lock`
hint while captured. No other chrome (no panels) — keep.

---

## 9. Bottom dock specifications

Tabs (existing `BottomDockTab`: Assets/Console/Profiler/Animation/
Script/Debugger/Renders) keep underline `tab_button` style (correct at
this altitude) + overflow `▾` when width <640pt. Each tab:

**Console** (existing `ui.rs:2448` — extend): level toggle chips with
counts (keep), search (keep), Clear (keep). Rows: time (Fira Mono
Caption), level chip (semantic colour), message, `×N` coalesce count
(keep). **Clickable:** messages matching `path:line` select the asset
and open Script tab at line (best-effort; line jump in the multiline
`TextEdit` is phase-2 — v1 opens the file and logs the line); messages
naming an entity (future log metadata) select it. Clicking selects the
row (copyable); context menu: Copy message, Copy all visible. Errors
stay ERROR-coloured; empty state copy kept. `stick_to_bottom` kept;
auto-scroll pauses while scrolled up (egui behaviour — verify, else
track).

**Profiler** (existing `ui.rs:2669`, from `PerformanceStats`
`state.rs:338` + `frame_history`): upgrade the 54pt line graph:
16.7ms budget dashed line (WARNING @50%), avg/peak/**p95** labels
(compute p95 from history; today avg+peak only), sample count, axis
Caption `ms over last N frames`. Grid below unchanged (FPS, frame time,
UI/render/overlay CPU, draw calls, shadow draws, triangles, instances,
adapter). Add **Pause graph** toggle (freezes display, recording
continues; label says so). UI CPU time is the outliner/icon budget
watchdog (ART_DIRECTION §7 performance line) — colour it WARNING when
>2ms sustained (simple threshold, tooltip explains).

**Animation** (existing `ui.rs:2743`): keep clip combo, transport
(Play/Pause labelled icon buttons replacing bare text buttons), ruler
scrubber + per-track diamonds (existing painter). Track rows: property
name, interpolation combo, key count (existing). Add-key row kept.
Empty states kept (+ Add Animation component button already exists —
upgrade to labelled primary). Playhead time readout in Fira Mono.

**Script editor** (existing `ui.rs:2989`): file combo + Open, Check,
Save, modified indicator (keep). Diagnostics list below editor
(click → phase 2 line jump, same caveat as Console). Undo in editor is
egui `TextEdit` native (verify Ctrl+Z doesn't leak to editor undo —
known egui footgun: check `egui_wants_keyboard_input` guard in
`commands::handle_shortcuts`; SHORTCUT WORKER must audit). Line numbers:
phase-2 custom gutter painter; v1 shows a mono font + soft-wrap off.

**Debugger** (existing `ui.rs:2530`): unchanged in v1 except tokenised
colours + empty-state action slot. *(No new debugger features in this
spec — it was not in the defect list.)*

**Renders + render queue** (kills D6): two regions — queue strip (top,
height 0 when empty) and gallery grid (fills rest).
- **Queue model** *(NEW)*: `RenderQueue { items: VecDeque<RenderJob> }`,
  `RenderJob { id, label, kind: ProofCpu, progress: f32 /*0..1, 1.0=done*/,
  state: Queued|Running|Done|Failed(String)|Cancelled, output: Option<PathBuf>,
  cancel: Arc<AtomicBool> }`. CPU proof today is synchronous
  (`state.rs:2786 render_landscape_proof`, callback no-op, cancel
  hard-coded false — Bryce brief step 8). Spec: run on a worker thread,
  wire the renderer's existing `on_row` callback (band rows,
  `offline.rs`) to `progress`, wire `cancel` to the UI Cancel button,
  name outputs `proof-YYYYMMDD-HHMMSS.png` (timestamped, never
  overwrite). One Running job at a time in v1 (queue waits). Status bar
  mirrors the running job (§3.1). Completion → Console Info log +
  gallery refresh + job row becomes a card action.
- **Gallery:** grid of cards (thumb 160×120 crop via `ui.image` +
  `TextureHandle` cache `state.rs:2660`, name, `WxH · KiB` Caption,
  kind chip `terrain study` for CPU proofs vs `shot` for real-time
  captures). Hover: accent stroke. Click: select (preview strip:
  larger thumb + full metadata incl. path). Double-click: open in OS
  viewer (platform `Command` — Windows `cmd /C start`, others `xdg-open`/
  `open`; failure logs to Console, never panics). Context menu: Open,
  Reveal in folder, Copy path. Empty state: existing copy + button
  `Render terrain proof` (runs the queue; disabled without project/
  terrain with tooltip saying why).
- Honesty label (ART_DIRECTION §6.6): CPU proof card chip reads
  `terrain study — CPU proof` until the offline renderer grows props.

---

## 10. Workspaces

A workspace = persisted dock arrangement (§1.3), **not** a separate
product (existing `apply_workspace` model `ui.rs:313` kept). Switching
applies the stored layout for that workspace (or its factory default
below). Manual changes after switching are recorded into that
workspace's slot continuously (so `Custom` appears only when the user
changes *tab selection/visibility* away from the named arrangement —
define match as: visibility flags + inspector tab + bottom tab all
equal; widths may differ freely without becoming Custom. This is the
precise fix for the silent-`None` bug).

Factory layouts (existing defaults `ui.rs:317-345` are the starting
point; changes marked):

### Studio (default General editor)
```
┌ app bar ──────────────────────────────────────────────────────┐
│ rail │ Outliner │        Viewport (3D)        │ Inspector    │
│      │ (Scene)  │                             │ (Object)     │
│      ├──────────┴─────────────────────────────┴──────────────┤
│      │ Bottom dock (Assets)                                   │
├ status bar ────────────────────────────────────────────────────┤
```
Primary above fold: Add▸, Play, selection gizmo. Beginner: rail
labelled, inspector filter on. Pro: rail icons, bottom dock any tab.

### World Lab (Bryce steps 1–6)
```
│ rail │ Outliner │        Viewport           │ Inspector: WORLD│
│      │          │   (terrain + sky live)    │  preset cards ▲ │
│      │          │                           │  Terrain/Sky/   │
│      │          │                           │  Water/Scatter  │
│      ├──────────┴────────────────────────────┴─── Assets ────┤
```
Primary above fold: preset cards, terrain seed+dice, sculpt brushes
(rail + section), scatter counts. Beginner: guided card order
(1 Terrain → 2 Sky → 3 Water → 4 Scatter) as section subtitles,
advanced fog fields collapsed. Pro: all exposed. Inspector **World**
tab groups (ART_DIRECTION/UI §6.3): Sky&Light → Fog → Terrain&Water →
Scatter. Bottom = Assets (existing).

### Render Lab (Bryce steps 7–8)
```
│ rail │  Viewport maximised                  │ Inspector: WORLD│
│      │  (no outliner)                       │  camera/fog/    │
│      │                                      │  exposure       │
│      ├──────────────────────────────────────┴── Renders ─────┤
```
(primary viewport real estate; outliner hidden — existing `ui.rs:331`).
Primary above fold: camera bookmarks + vfov in viewport chip,
`Render terrain proof` button (queue §9), gallery. Beginner: shot
recipe chips (`Vista 24mm`, `Still 48mm` set vfov — new vfov preset
buttons *(wiring only, values are plain f32)*). Pro: exposure/bloom
fields surfaced. Bottom = Renders (existing).

### Game Studio (play, debug, script)
```
│ rail │ Outliner │        Viewport (Play)    │ Inspector: OBJECT│
│      │          │                           │                  │
│      ├──────────┴────────────────────────────┴── Script ──────┤
```
Primary above fold: Play/Stop transport (app bar), Script tab with
Check/Save, Console errors badge on bottom-dock tab when `LogLevel::Error`
count >0 *(new badge pill on Console tab label, WARNING colour)*.
Beginner: Script tab shows file-open helper card when no script open
(existing combo copy kept). Pro: Debugger tab one click away.
Bottom = Script (existing).

Density rule (all workspaces): Beginner hides *parameters*, never
*places*. Every hidden control remains findable via the property
filter (search reveals Beginner-hidden rows with an `Advanced` chip)
or the command palette. Pro reveals all; Beginner labels primary
icon-only controls with text. The toggle is one pref
(`beginner_mode`) + app-bar quick toggle in the theme cluster
(tooltip `Beginner mode`, icon `settings-display` long-press? No —
dedicated labelled toggle lives in Settings→Interface; app bar gets
only the theme button. Keep the bar uncluttered.)

### 10.1 Beginner mode vs Pro mode, and the first-run tour

One pref: `beginner_mode: bool` (NEW, `EditorPreferences`, default
**true on first run**, toggled in Settings→Interface; app bar keeps
only the theme button — no second toggle to hunt for). Persisted with
preferences; survives restart. Beginner hides *parameters*, never
*places* (§10 density rule): every hidden control is revealable by
typing its name in the relevant filter (row appears with an `Advanced`
chip) or via the command palette.

| Surface | Beginner (default first run) | Pro |
|---|---|---|
| Tool rail | 72pt, icon **+ text label** under glyph | 52pt, icon-only, tooltip shows shortcut (`Move (W)`) |
| App-bar transport | Play shows `▶ Play` text; others icon-only | All icon-only |
| Inspector sections | Physics, Particles, advanced Fog (sky-blend/falloff/base) collapsed by default; explainers always on | All expanded; explainers shortened to tooltips |
| World Lab | Numbered guide subtitles on section headers (1 Terrain → 2 Sky → 3 Water → 4 Scatter); preset cards first | Plain headers, sliders first |
| Outliner | Groups expanded one level; eye/lock visible on hover (same as Pro) | Identical (grouping is not a mode feature) |
| Empty states | Summary card + quick actions emphasised (§6.2) | Same card, collapsed to a single quiet line + counts |
| Settings | Same pages; `Advanced` sections collapsed | All expanded |
| Tooltips | Verbose (what + shortcut + consequence) | Short (action + shortcut) |

**First-run 3-minute tour** (produces a small world; every step uses
only commands/interactions that exist today — no tour-only commands):
launched from Welcome → `Learn CUBES` (today: `QuickStart`, `ui.rs:4882`)
and restarted anytime via Help → Quick Start. UI: non-modal tier-3 card
anchored bottom-left over the viewport (never covers the gizmo):
step title, one-sentence instruction, progress `Step n of 8`, `Skip
tour` text button. **Next never advances** — the step completes only
when its predicate becomes true (checked after each
`commands::execute` and each frame for manual predicates); Esc skips
the whole tour (one press, no confirm). Completion sets
`tour_completed` (pref, NEW) and logs `Tour complete — press F6
anytime to play`. Predicates are pure `fn(&EditorState) -> bool` over
existing state:

| # | Instruction | Existing action | Predicate |
|---|---|---|---|
| 1 | Start from the Basic 3D Starter | Welcome → Start From Template → Use Basic 3D Starter (`Basic3DStarter`) | starter scene entities present (Player Cube / Main Camera) |
| 2 | Orbit: right-drag in the viewport, scroll to zoom | manual (existing nav `ui.rs:3306`) | camera pos/target moved > ε from step-start snapshot |
| 3 | Click Player Cube in the Scene tree | manual select (`select_only`) | `selected.is_some()` |
| 4 | Press W, drag the red X arrow | Move tool + gizmo (`TransformMove`, `apply_gizmo_drag`) | selected entity translation changed from step-start |
| 5 | Add ▸ Terrain island | `AddTerrain` | a Terrain mesh entity exists |
| 6 | Open the World tab, click Emerald Horizons | `InspectorWorld` + preset card (§6.3) | environment equals the Emerald preset (compare by preset-name match helper) |
| 7 | Press F6 to play, F8 to stop | `PlayStart` / `PlayStop` | play reached Playing once, then returned to Editing |
| 8 | Save with Ctrl+S | `SaveScene` | `!dirty` |

If the user already did a step before starting the tour (e.g. terrain
exists), its predicate is simply true and the card auto-advances —
the tour must never demand busywork. Tour state is session-only
(current step in `EditorState`, not persisted); abandoning mid-tour
and relaunching restarts at step 1 with predicates re-evaluated.

---

## 11. Keyboard shortcuts and command palette

### 11.1 Locked existing map (do not remap silently)

From `commands.rs` `COMMANDS` table (read 2026-12-15) — these are the
contract; the palette/menus/tooltips must keep showing them via
`context.format_shortcut` (`ui.rs:401`):

| Shortcut | Command | | Shortcut | Command |
|---|---|---|---|---|
| Ctrl/Cmd+K | Command Palette | | F2 | Rename Selected |
| Ctrl/Cmd+S | Save Scene | | W / E / R | Move / Rotate / Scale tools |
| Ctrl/Cmd+Z | Undo | | Ctrl+1..5 | Assets/Console/Profiler/Animation/Script tabs |
| Ctrl/Cmd+Y, Ctrl+Shift+Z | Redo | | Ctrl+R | Rescan Project Files |
| Delete | Delete Selected | | F6 / F8 | Start Play / Stop Play |
| F | Focus Selected | | Esc | dismissal stack (§1.6) |

Viewport WASD/QE fly (hover-gated, `ui.rs:3323`) coexists with W/E/R
tools: fly keys act only when the viewport is hovered and no gizmo
drag/text field owns input (existing guards — keep, and audit E =
Rotate vs E = fly-up conflict: today fly wins on hover, tool shortcut
wins elsewhere; document in both tooltips).

### 11.2 Proposed additions (NEW CommandSpecs, same table pattern)

| Shortcut | Command | Why |
|---|---|---|
| Ctrl/Cmd+D | Duplicate Selected | universal expectation; currently shortcut-less |
| Ctrl+A (outliner focus) | Select visible rows | §5.3 (panel-local, not global) |
| Ctrl+Alt+1..4 | Select Studio/World Lab/Render Lab/Game Studio | workspace switching parity with dock tabs *(NEW commands)* |
| Ctrl+, | Editor Settings | platform convention *(NEW shortcut on existing command)* |

Rules: every command gets `title + category + is_enabled` (existing
`CommandSpec` shape) — palette completeness is then automatic.
Conflict detection: when input bindings are customised
(Settings→Input), palette/menu hints must reflect the *effective*
binding or stop claiming one. Text-field ownership: shortcuts never
fire while `egui_wants_keyboard_input()` except Undo/Redo text editing
(egui native) and Esc (§1.6) — audit `handle_shortcuts` once against
this rule.

### 11.3 Command palette behaviour (upgrade of `ui.rs:4720`)

Keep the working core (fuzzy `palette_commands`, disabled-skip arrow
navigation with existing test at `ui.rs:5034`, Enter execute, Esc close,
focus-on-open). Fix presentation (today category/id render as stray
underlines under each button, `ui.rs:4824-4834`):
- Window: anchored top-centre (y ≈ 12% of screen), width
  `min(600, 92% screen)`, non-resizable, tier-2 glass. No anchored
  centre (palettes hang from the top — Spotlight/VS Code precedent).
- Row (single line): [icon] Title ......... Category (muted Caption,
  right) Shortcut (mono, right). Disabled rows: muted + tooltip with
  the disable reason (`is_enabled` reason string — *NEW*: extend
  `CommandSpec` with `disabled_reason: fn(&state)->Option<&str>` or
  accept generic "Not available now"; generic is v1-acceptable,
  specific is preferred).
- Groups: `Recent` (last 5 executed, session-scoped) above category
  groups; empty query shows Recent + all categories scrollable (max
  height 360pt existing, internal scroll).
- Search matches title, category and ID substring (fuzzy-lite: current
  substring filter kept; subsequence fuzzy is phase-2 polish).

---

## 12. AI & Automation settings page

Replaces the contents of `mcp_settings` (`ui.rs:4509`) presentation;
behaviour and safety model are **kept exactly** (`McpServerConfig`
validation `preferences.rs:179-219`: trust-before-enable, env *names*
only, values never stored; only stdio transport today).

**Layout:** two columns ≥720pt, stacked list-over-detail below.
- **Left: server list** (280pt): one row per server — status dot
  (semantic: SUCCESS connected / WARNING ready / muted disabled /
  ERROR error) + name + transport Caption + status word
  (`connected | connecting… | ready | disabled | error`). Selected row
  accent@120. Footer: `+ New server` button. Empty state: explainer
  card — "AI servers are local programs CUBES can drive over MCP.
  Nothing runs until you trust and enable a server here." + New button.
- **Right: detail** for the selected/new server:
  1. Header: Name field; status pill (same vocabulary as list).
  2. **Trust card** (the safety core, must read as a decision, not a
     checkbox): title `Trust this server`, body: "Trusting lets CUBES
     run this local program and pass it the environment variables you
     list below. Only trust software you wrote or verified." Switch:
     `I trust this server` (existing field). 
  3. **Enable switch** `Enabled` — disabled with hint `Trust the server
     first` until trusted (mirrors `validate()`); explainer: "Enabled
     servers connect when you press Connect (or Test). Configuration
     applies when you press the window's Apply."
  4. Fields (existing): Command, Arguments (one per line, code font),
     Environment variable names (one per line; values never stored —
     persistent Caption under the field), Working directory (absolute
     path validation message inline ERROR).
  5. Transport row: `stdio` (label + tooltip "Only stdio is supported
     today" — keep honest).
  6. Actions: **Test connection** *(primary on this page)* =
     Connect → handshake → show capability counts → stays connected,
     with progress text `Connecting…` → `Connected — N tools` ;
     `Disconnect` when connected; `Remove server` (secondary,
     bottom-left of detail, two-step confirm inline).
  7. Capabilities block (when connected): counts + first 12 tool names
     (existing `ui.rs:4670-4684`, cap kept).
  8. Activity log tail (existing last-8 `mcp_log`, mono Caption).
  9. Validation errors inline under the offending field (existing
     `mcp_validation` ERROR label — move from page-bottom to field).
  - Draft honesty: if the detail differs from the applied config, show
    Caption `Unsaved — press Apply in the window footer` (Settings
    draft model §4). `Save server configuration` button (existing
    `ui.rs:4689`) is **removed** — it becomes redundant when the window
    Apply is the single commit path; to avoid behaviour loss, the
    detail fields write into the draft on change and Apply validates
    all servers (invalid → Settings stays open, errors shown, draft
    kept — same outcome as today's save-error path).

**Contextual AI entry points (no persistent AI panel in main UI — by
design, extending the existing comment at `ui.rs:351`):**
1. App-bar `ai-plug` button + status dot (§3) → opens Settings at this tab.
2. Debug menu `Open AI & Automation Settings` (existing command).
3. Command palette: same command (searchable "AI", "MCP", "server").
4. Status-bar: nothing (dot lives on the app-bar button).
5. World/Studio empty states may offer `Open AI & Automation` **only**
   when zero servers are configured (first-run discoverability), never
   as a standing panel or chat surface. Any future in-context AI
   actions (entity "describe", terrain-from-prompt via MCP tools) must
   land as commands in the palette first, panels last.

---

## 13. Screenshot acceptance matrix

Evidence root: `docs/evidence/ui/<YYYY-MM-DD>/` (create at capture time;
not part of this spec's file set). Filename pattern:
`<w>x<h>@<scale>_<surface>_<variant>.png`, e.g.
`1920x1080@100_studio-default.png`,
`1280x720@200_settings-appearance.png`.
Capture at real window sizes (resize the OS window), not by cropping.

**Tier A — full 12-cell matrix** (3 resolutions × 4 scales, §2.3):
`studio-default` (176-node generated scene open), `settings-appearance`.

**Tier B — every other surface at 1920×1080@100% + 1280×720@150%:**

| # | Surface | Must-show |
|---|---|---|
| 1 | studio-empty-inspector | §6.2 summary card + quick actions |
| 2 | worldlab-presets | preset cards row, active ring |
| 3 | worldlab-scatter | grouped outliner (Scatter group + chip) |
| 4 | renderlab-gallery | thumbnail grid + queue strip mid-render (progress visible) |
| 5 | gamestudio-script | script editor + diagnostics |
| 6 | settings-ai | §12 trust card, enable-switch gating visible |
| 7 | command-palette | grouped rows, shortcut column, disabled row muted |
| 8 | context-menu-outliner | Group submenu + Rename (F2) |
| 9 | console-errors | level chips, ERROR row, clickable affordance |
| 10 | modal-new-project | dimmed backdrop, centred, ≤92% width |
| 11 | play-mode | transport only, pointer-lock hint |

**Tier C — interaction proofs** (1920×1080@100%): Settings dragged
off-centre + resized small; outliner hover showing eye/lock; Beginner
vs Pro same workspace pair (`*_beginner`, `*_pro`).

Scoring: score ART_DIRECTION §7 rubric per tier set; attach score sheet
(`scores.md` in the evidence folder) citing filenames. **Gate: ≥4 on
all 8 lines** before the redesign is called done. Known-fail captures
(e.g. a cell where a primary action clips) are filed with the rubric
line they fail — never silently re-shot until pretty.

---

## Appendix — implementer probes (verify before relying)

1. egui 0.37 `Window::anchor` drag-off behaviour (assumed avoidable by
   using persisted `default_pos` — §1.2/§1.3 don't depend on it).
2. `egui::Image::tint` on 0.37 (ART_DIRECTION §4.3 fallback defined).
3. Raw-input file-drop field name/API for §7 drag-to-viewport.
4. `TextEdit` undo interplay with editor Ctrl+Z (§9 script editor).
5. `egui_dock` 0.37-compatible pin (deferred §1.4).
6. Exact `RenderSettings` reserved-field behaviour at runtime
   (`project.rs` comments say not applied — Settings shows them
   disabled per §4; re-check at implementation).
7. `ComponentKind::Animation` add-path (timeline button today,
   `ui.rs:2758`) vs Add-component combo (absent today) — §6.3 unifies.
