# Upstream code tracking

## Purpose

CUBES is an independent product with its own identity, project format and overall architecture. This
document records external references, verified licences, and **every** upstream file that is reused,
modified, adapted, or translated into Rust. Reuse is permitted where the licence and engineering
analysis support it; it is not prohibited merely because CUBES is a Rust engine.

A reference belongs in this document when it can influence implementation. Any direct copying,
adaptation, generated asset use, FFI integration, or vendored source must be recorded explicitly with
its licence, exact upstream revision, imported files, and local modifications.

## Reuse and translation policy

For each candidate subsystem:

1. Inspect the actual Godot source files, not only screenshots or summaries.
2. Verify the root licence **and** the specific file/directory notice and dependencies.
3. Choose a path: direct C++ reuse, a C++/Rust FFI boundary, or a Rust translation. Record why.
4. Prefer direct reuse where it is technically practical, legally permitted and maintainable.
5. Prefer Rust translation where it gives a real ownership, integration or portability advantage.
6. Preserve required copyright and licence text verbatim in the imported file or notice bundle.
7. Record every reused, modified or translated upstream item in the decision table below.
8. Audit bundled assets, fonts, icons and themes separately; never assume they share Godot's MIT
   licence.
9. Do not import a subsystem blindly: understand its Godot-specific assumptions and dependencies
   first.

The fastest maintainable path is preferred over artificial reinvention. Independence is preserved
by the product identity, formats and architecture, not by refusing verified open-source reuse.

## Engine and product references

| Reference | Exact revision | Local location outside CUBES | Purpose | Verified | Code/assets copied into CUBES |
|---|---|---|---|---|---|
| Godot Engine | `4.7.2-stable` / `ed1daf0bf001b61586d9930840f2f1394092c079` | `C:\Users\damie\ReferenceEngines\Godot\godot-source` | Editor UX, project/import/rendering architecture, compatibility lessons | 2026-11-27; clean source checkout; Windows x86_64 binary/source inspection | None |
| Godot Engine binary | `4.7.2.stable.official.ed1daf0bf` | `C:\Users\damie\ReferenceEngines\Godot\bin\Godot_v4.7.2-stable_win64.exe` | Live editor inspection | 2026-11-27; official release checksum checked | None |
| Godot logo | Godot `4.7.2-stable` file-specific terms / CC-BY-4.0 | Godot source reference only | Visual-identity boundary | 2026-11-27 license review | None; not used in CUBES |

Godot's MIT license text and attribution are reproduced in
[GODOT_COMPARISON.md](GODOT_COMPARISON.md). The attribution is retained because source was studied;
it is not a claim that Godot code is part of CUBES. Godot licensing is file-specific, so a future
import must be checked against both the root license and the target file's entry in
`COPYRIGHT.txt`. The separately licensed Godot logo was not copied or used.

## Reuse decision log

Each row is filled when a subsystem is studied. `Decision` is one of `reuse`, `FFI`, `translate`,
`reference-only` or `rejected`, with a short engineering reason. `Attribution` points to the notice
file or imported header block that preserves the required licence text.

| Subsystem / upstream path | Licence verified | Decision | Attribution | Status |
|---|---|---|---|---|
| Editor shell / `editor/docks/editor_dock_manager.*` | MIT: `LICENSE.txt:1-20`, `COPYRIGHT.txt:42-46`, per-file headers 1-29 | Rust translation of dock state machine and config schema; reference-only for widget tree. No stable C ABI; `libeditor` depends on `EditorNode`, `Variant`, `Callable`, generated headers | [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) MIT block | Researched |
| Scene tree / `editor/docks/scene_tree_dock.*`, `editor/scene/scene_tree_editor.*` | MIT: per-file headers + catch-all | Rust translation of `NodeCache`, selection/filter, rename/reparent transactions; reference-only for `Tree` widgets | MIT block; icons MIT if reused | Researched |
| Inspector / `editor/inspector/editor_inspector.*`, `editor_properties.*`, `editor_property_name_processor.*` | MIT: per-file headers + catch-all; name tables are Godot-authored MIT data | Rust translation of descriptor tree, plugin protocol, filter, revert and name processing; reference-only for widgets | MIT block; add "Property-name tables derived from Godot Engine" if tables ported | Researched |
| FileSystem / `editor/docks/filesystem_dock.*`, `editor/file_system/editor_file_system.*`, `core/io/resource_loader.*` | MIT: per-file headers + catch-all | Rust translation of cache/diff/dependency/import-metadata model; reference-only for loader/importer framework | MIT block; font notices only if Godot fonts bundled | Partially implemented — `crates/vela-assets/src/filesystem.rs` translates the directory cache, `.import` sidecar format and dependency scan |
| Output/Debugger/Profiler / `editor/editor_log.*`, `editor/debugger/*` | MIT: per-file headers + catch-all | Rust translation of log coalescing/filter, message router, remote-object façade and profiler ring buffer; reference-only for transport and rendering | MIT block; ENet/Wslay notices only if linked | Researched |

Root MIT code may be translated with notice preservation. Fonts and third-party C libraries are
not covered by Godot's MIT grant and require their own notices
([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)). Direct C++ reuse and FFI into `libeditor` were
evaluated and rejected for these subsystems on engineering grounds: no stable C ABI, heavy
`Node`/`Variant`/`Callable`/singleton coupling, generated headers and full-engine build
requirements — not because reuse was forbidden.

## Reference integrity and copy audit

Recorded on 2026-11-27:

| Artifact | SHA-256 |
|---|---|
| `Godot_v4.7.2-stable_win64.exe` | `AB1824F85BFD8E0E4128182C000C4003A3E042245B2967848D089B2A04B22424` |
| `Godot_v4.7.2-stable_win64.exe.zip` | `731980F9608D61333E5BAF54A2EF17210ACC7A538446C0CB9969F002ACA1E953` |

The official Windows binary reported `4.7.2.stable.official.ed1daf0bf`. The source checkout was at
the pinned commit and clean when inspected.

At audit time, 100 non-ignored CUBES files were compared by SHA-256 with 13,989 tracked Godot
files, with zero exact file intersections. Non-comment, source-like lines of at least 45 normalized
characters also had zero intersections. The audit found no Godot copyright/license headers and no
Godot class identifiers in CUBES source.

Those checks support the recorded status of "none copied." Exact-file and exact-line checks cannot
exclude independently rewritten, partial, or conceptual similarity, so the boundary still depends
on source review and the import checklist below.

## Dependency references

Rust dependencies are resolved from crates.io and recorded exactly in `Cargo.lock`. They are not
vendored into the repository. The workspace manifest and [DEPENDENCIES.md](DEPENDENCIES.md) list
the direct dependency set; [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) records license and
notice expectations.

| Category | Tracked by | Update rule |
|---|---|---|
| Direct Rust crates | Root `Cargo.toml` and `Cargo.lock` | Change the explicit workspace version, run the complete validation suite, and update dependency/notice documentation |
| Transitive Rust crates | `Cargo.lock` | Review the resolved graph and license implications when the direct dependency graph changes |
| Vendored Lua | `mlua` `vendored` feature selected in `Cargo.toml` | Review the upstream Lua license and mlua build notices when the version changes |
| Godot reference | This document | Re-pin only after checksum, live inspection, and the research refresh procedure are complete |
| Third-party art/audio/fonts | Asset manifest or project-specific source record | Record source, license, attribution, checksum, and whether the file is copied or merely linked |

## CUBES source provenance

### Original implementation

The following areas are original CUBES implementation and are not derived from Godot source:

- `apps/vela-editor` — editor shell, design system, hierarchy, inspectors, settings, MCP client UI;
- `apps/vela-runtime` — runtime loop, action-mapped first-person controller, Lua lifecycle;
- `crates/vela-core` — Vela project manifest, atomic JSON writes, sandbox paths;
- `crates/vela-input` — action map, canonical bindings, runtime input aggregation;
- `crates/vela-scene` — Vela scene graph and world environment;
- `crates/vela-ecs` — compact component storage;
- `crates/vela-platform` — hardware, storage, thermal, and capability reporting;
- `crates/vela-renderer` — wgpu context, scene adapter, environment, shadows, meshes, textures;
- `crates/vela-assets` — asset classification, checksum, project-local copy;
- `crates/vela-scripting` — Lua runtime integration;
- `crates/vela-mcp` — stdio MCP server, tools, resources, prompts, and sandboxing;
- `crates/vela-bench` and `benchmarks/vela-bench` — deterministic throughput harness.

### Research-only source paths

These Godot paths were read during the pinned study. They are cited to make the research auditable;
they are not build inputs:

- `editor/editor_node.*`
- `editor/docks/editor_dock_manager.*`
- `editor/docks/editor_dock.*`
- `editor/docks/scene_tree_dock.*`
- `editor/docks/inspector_dock.*`
- `editor/docks/filesystem_dock.*`
- `editor/settings/editor_command_palette.*`
- `editor/project_manager/project_manager.*`
- `core/config/project_settings.*`
- `servers/rendering/rendering_server.*`
- `servers/rendering/rendering_device.*`
- `drivers/gles3/**`
- `main/main.cpp`

The detailed observations are in [GODOT_RESEARCH.md](GODOT_RESEARCH.md).

## Review checklist for future imports

Before adding external code, assets, fonts, audio, models, or documentation:

1. **Identify the exact source.** Record URL, project, version/tag, commit, and file checksum.
2. **Read the license.** Confirm permitted use, attribution, source-disclosure, and notice-file
   obligations; check the target file's own header because upstream licensing can be file-specific.
3. **Choose and justify the integration path.** Direct reuse, FFI, or Rust translation; record the
   engineering and licence reasoning in the decision table. Never rely on "it is Rust" as the only
   reason to reject reuse.
4. **Keep the boundary narrow.** Import only files needed for the feature and preserve their license
   headers.
5. **Record provenance.** Add the source to this document and to third-party notices.
6. **Verify isolation.** Re-run file-hash, source-line, header, and identifier comparisons, then add
   tests that distinguish imported behavior from CUBES-owned behavior.
7. **Run the complete suite.** Record platform and validation limits honestly.

## Refresh procedure

1. Select an official Godot release tag and record its exact commit.
2. Verify that the source checkout is at that tag/commit and is clean.
3. Obtain the official Windows archive and binary.
4. Verify the archive checksum against official release metadata and record local SHA-256 values.
5. Record the binary version string.
6. Inspect the checkout read-only and update the listed research paths.
7. Re-run exact-file, source-line, header, and identifier comparisons against CUBES.
8. Re-check `LICENSE.txt`, `COPYRIGHT.txt`, and any target file's individual license.
9. If anything is imported, record its exact upstream revision, imported files, local modifications,
   license, notices, and checksum.

## Prohibited shortcuts

- Do not paste Godot C++ into a Rust crate and call it an independent implementation.
- Do not copy Godot editor icons, themes, screenshots, sample projects, documentation prose, or test
  fixtures into CUBES.
- Do not use "Godot-compatible" as a substitute for a tested interoperability contract.
- Do not remove third-party notices when updating or vendoring dependencies.
- Do not commit generated binaries, downloaded reference engines, or secrets into this repository.

## Current conclusion

As of 2026-11-27, no Godot source or substantial Godot asset has been copied into CUBES. The project
uses Godot only as a documented, pinned product/architecture reference. CUBES's Rust code, Vela
formats, visual design, renderer, editor workflows, and integration surfaces remain original.
