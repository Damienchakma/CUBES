# CUBES editor reconstruction — persistent progress

This document is the durable handoff for the editor reconstruction. Work is subsystem by subsystem.
A subsystem is only **Complete** when its real workflow has been exercised, not merely compiled.

## Direction and constraints

- Godot 4.7.2-stable (commit `ed1daf0bf001b61586d9930840f2f1394092c079`) is the functional and UX
  reference. Its source checkout lives outside this repository at
  `C:\Users\damie\ReferenceEngines\Godot\godot-source`.
- CUBES stays an original native Rust engine: winit + wgpu + egui, `vela-*` crates,
  `project.vela.json`, `*.velascene`, `vela://` resources, `vela_*` MCP tools, sandboxing and
  atomic writes. Existing projects and preferences must keep loading with safe defaults.
- Godot's MIT licence permits reuse, modification and translation subject to notice preservation.
  The implementation policy is now to inspect actual source files, verify each file's licence and
  dependencies, and choose direct C++ reuse, C++/Rust FFI, or Rust translation per subsystem based
  on engineering merit. The fastest maintainable path is preferred over artificial reinvention.
- Assets, fonts, icons and themes are audited separately; never assume they share Godot's MIT
  licence. Every reused, modified or translated upstream item is recorded in
  [UPSTREAM_CODE_TRACKING.md](UPSTREAM_CODE_TRACKING.md) with attribution and required notices.
- Every tool must have a real underlying system. No decorative buttons or synthetic capabilities.

## Required state vocabulary

`Not researched` → `Researched` → `Architecture designed` → `Implemented` → `Integrated` →
`Tested` → `Complete`. See [RECONSTRUCTION_FEATURE_MATRIX.md](RECONSTRUCTION_FEATURE_MATRIX.md).

## Current baseline (2026-11-28)

- Local commits after `6079e9f`: `29a62b7` (command registry/palette/fixed docks), `5921f40`
  (Godot-familiar scene-tree interactions), `c953737` (original vector icons), `8aee643`
  (descriptor-driven inspector), `82eba1f` (multi-node editing/gizmos), `cc57712` (viewport origin
  and presentation-mode fix). Nothing has been pushed.
- Last full validation: `cargo fmt --all -- --check`, `cargo check --workspace --all-targets`,
  `cargo test --workspace --no-fail-fast` (141 tests), `cargo clippy --workspace --all-targets --
  -D warnings`, `git diff --check`, and local Markdown links all pass.
- Live Windows check: the viewport renders inside its egui rectangle after the wgpu origin fix;
  the menu strip and toolbar no longer overlap.

## Session log

### 2026-11-28 — audit phase started

- Launched two read-only audits: (1) CUBES editor subsystem-by-subsystem implementation status,
  (2) Godot 4.7.2 source architecture for editor shell/docking, scene tree, inspector, filesystem,
  bottom docks, plus licence/third-party audit.
- Created this progress document and the state-based feature matrix.
- No source changes in this phase yet; no feature marked Complete from this session.

## Next action

1. Merge audit findings into the feature matrix with exact evidence paths.
2. Choose the first rebuild subsystem: FileSystem/asset browser and resource model, because it is a
   prerequisite for professional asset workflows, bottom docks, import metadata, and drag/drop.
3. Implement its foundation end-to-end, add automated tests, run the editor with a real project,
   then update this document and the matrix with the observed state.

## Validation checklist for every subsystem

- [ ] Research notes cite Godot source paths and licence status.
- [ ] CUBES audit cites current files/functions and gaps.
- [ ] Architecture written in CUBES terms (ownership, crates, formats).
- [ ] Implementation uses real data and real workflows.
- [ ] Automated tests cover state transitions and failure cases.
- [ ] Live editor workflow exercised on Windows; result recorded honestly.
- [ ] Documentation and matrix updated in the same commit.
