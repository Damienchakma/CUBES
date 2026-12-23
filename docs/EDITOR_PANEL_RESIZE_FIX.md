# Editor side-panel resize persistence fix

Status: **Tested** (unit + full editor suite). Interactive verification in the
running editor is pending GPU permission.

## Reported behaviour

The side panel can be resized, but clicking around the editor slowly returns it
to its original width.

## How the panel size flows

- `drive_panel_size` writes the layout-computed width into egui's persisted
  `PanelState` every frame (except while the pointer is down or on its release
  frame), so the panel is deterministic: the stored width, clamped to the
  window.
- `effective_dock_layout` derives that width from the stored preference,
  clamped for small windows and the viewport floor. It never writes back.
- On pointer release, `record_dragged_panel_size` reads egui's outer width and
  stores it as the new preference.

## Root cause

`record_dragged_panel_size` ran on **every pointer release** - a click anywhere
in the editor releases the pointer - and recorded the current outer width
without checking that a resize had happened. Whenever the layout had clamped
the panel (small window, viewport floor, band minimum), each ordinary click
baked the clamped width into the preferences. The stored width ratcheted down
toward the clamped/display width click by click: the "slow return" the user
saw. The earlier fix had removed the per-frame chrome creep but kept this
release-time write.

## Fix

A pure predicate decides whether a release is a real resize:

```rust
fn is_panel_resize(outer_width: f32, driven_width: f32) -> bool
// finite, at least MIN_PANEL_WIDTH, and more than 2 pt away from the width
// the layout drove this frame
```

`record_dragged_panel_size` now takes the driven width and records only when
`is_panel_resize` holds. A click leaves the panel where the layout put it and
records nothing; a real drag differs from the driven width and persists.

## Tests

- `only_a_real_resize_is_recorded`: equal widths (a click), 1 pt jitter, both
  drag directions, NaN/infinity and a too-small width.
- The existing preference persistence tests (`record_*_width` -> save ->
  reload) still pass.
- `cargo test -p vela-editor`: 226 passed; clippy and fmt clean.

## The bottom panel (same fix, landed)

The bottom dock recorded its response rect every frame. It now uses the same
separator-gated release record as the side panels (axis-aware in
`record_dragged_panel_size`), with the per-frame drive kept so the layout
stays settled.

The move first broke `a_click_in_the_viewport_selects_the_entity_under_it`,
which then selected the Ground. The debugged cause was not an aspect
mismatch in the math - a new round-trip test
(`the_pointer_ray_is_the_inverse_of_the_projection`, three aspect ratios)
proves `pointer_ray` inverts `project_world_point` exactly. The test clicked
the cube's **origin**, which lies on the ground plane: a degenerate boundary
point that the taller viewport tips onto the ground. Clicking an interior
point of the cube (`(0, 0.5, 0)`) is robust at any layout, and the picking
test is green with the bottom-panel change in place.

## Tests

- `only_a_real_resize_is_recorded`: equal widths (a click), 1 pt jitter, both
  drag directions, NaN/infinity and a too-small width.
- `the_pointer_ray_is_the_inverse_of_the_projection`: projection and picking
  agree at three viewport aspects.
- The picking test uses an interior click point now.
- `cargo test -p vela-editor`: 227 passed; clippy and fmt clean.

## Known remaining gaps

- Interactive confirmation (drag, click, switch workspaces, restart) needs the
  editor running, which needs GPU permission.
