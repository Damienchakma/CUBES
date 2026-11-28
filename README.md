# CUBES

CUBES is an original native Rust 3D engine and creation environment. It includes a wgpu renderer,
an egui editor, a standalone runtime, a reusable action-mapped input system, scene/project
serialization, a Lua scripting hook, a sandboxed MCP server, and a repeatable GPU benchmark.

> **Development status:** active and incomplete. The current tree is validated on Windows 11 with
> Vulkan. The command-palette/fixed-dock slice still awaits its recorded Windows acceptance pass.
> Linux, macOS, Raspberry Pi, and ARM64 builds of the current tree have not been revalidated. See
> [STATUS.md](docs/STATUS.md) before relying on a feature.

The primary development environment is now Windows. Raspberry Pi support remains a target, but the
older Pi screenshots and benchmark in this repository are historical evidence and are not results
from the current renderer/input milestone.

## Quick start

On Windows, install a clickable desktop app with:

```powershell
powershell -ExecutionPolicy Bypass -File desktop/install-desktop-app.ps1
```

This creates a **CUBES Editor** shortcut on the Desktop and Start menu. To open a project directly,
run the installer with `-ProjectPath C:\path\to\project`.

For development builds:

```bash
cargo run -p vela-cli -- new-project ./my-game "My Game"
cargo run -p vela-cli -- inspect-project ./my-game
cargo run -p vela-editor -- --project ./my-game
cargo run -p vela-runtime -- ./my-game
```

Probe the host and graphics adapter:

```bash
cargo run -p vela-cli -- hardware --backend auto
```

Run the repeatable offscreen benchmark:

```bash
cargo run --release -p vela-bench -- \
  --backend vulkan --instances 512 --frames 300 --warmup 30 \
  --output docs/benchmarks/local-vulkan.json
```

On Windows, Cargo is normally available after opening a new terminal. If it is not on `PATH`, use
`& "$env:USERPROFILE\.cargo\bin\cargo.exe"` in PowerShell.

## Editor and runtime

The editor renders a scene-owned procedural world environment, supports Object and World
inspectors, and separates edit mode from a minimal play view. Its global actions share a central
command registry with a searchable Ctrl/Cmd+K palette, while fixed-dock geometry and active tabs
persist per user. The Godot-familiar shell has a separate menu strip and toolbar, a scene tree with
multi-selection, F2 rename, and drag-to-reparent, plus W/E/R transform and F6/F8 play shortcuts.
The Inspector uses typed property descriptors with filtering, collapsible sections, and per-property
revert actions. The World inspector controls sky, ambient light, exposure, tone mapping, and fog;
the Object inspector can disable shadows on a directional light. The runtime uses the scene camera
and can drive a first-person camera through named actions:

- `WASD` — move
- Mouse — look
- Arrow keys or right stick — look
- Left stick — move
- `Space` or gamepad South — `jump` action (mapped for future character movement; not yet consumed)
- `Shift` or gamepad East — sprint
- `E` or gamepad West — `interact` action (mapped but not yet consumed)
- `Escape` or gamepad Start — release the cursor

Bindings are stored in `project.vela.json` under `inputMap`; legacy projects receive the default map
when opened. Keyboard bindings use exact canonical physical-key identifiers, and invalid or
conflicting bindings are rejected when a project is loaded. A physical gamepad was not available
during the current verification pass, so gamepad support is implemented and compiled but not
hardware-verified.

## Workspace layout

- `apps/vela-cli` — hardware probe, project creation, and project inspection.
- `apps/vela-editor` — native editor with hierarchy, inspectors, assets, console, profiler, gizmos,
  procedural environment controls, command palette, persisted fixed docks, and play mode.
- `apps/vela-runtime` — standalone player with scene camera, action-mapped first-person controls,
  Lua hooks, simple dynamics, and live render metrics.
- `crates/vela-core` — project format, atomic JSON writes, canonical sandbox checks.
- `crates/vela-input` — serializable actions, canonical keyboard names, conflict checks, aggregate
  edge/held state, keyboard/mouse/gamepad state, and radial analog deadzones.
- `crates/vela-scene` — serializable scene graph, camera controller mode, and world environment.
- `crates/vela-ecs` — compact type-specific ECS with generation reuse.
- `crates/vela-platform` — cross-platform CPU, memory, GPU/VRAM, storage, and thermal probe.
- `crates/vela-renderer` — wgpu adapter selection, environment/sky, directional shadows, instanced
  meshes, glTF geometry import, textures, camera, and WGSL lighting.
- `crates/vela-assets` — asset classification, checksum, and project-directory copy.
- `crates/vela-scripting` — embedded Lua 5.4 runtime.
- `crates/vela-mcp` — rmcp stdio server with tools, resources, prompts, and project sandboxing.
- `benchmarks/vela-bench` — deterministic offscreen GPU throughput benchmark.

glTF/GLB geometry and base-colour textures are decoded by `vela-renderer`. Skins, animation tracks,
normal/ORM maps, and advanced PBR maps are not yet used.

## Project files

```text
my-game/
  project.vela.json
  scenes/main.velascene
  assets/
  scripts/
  builds/
  .vela/
```

`render.uiScale` is applied to the editor immediately, including after opening or creating a
project. `render.backend`, `render.shadowsEnabled`, and `render.shadowResolution` are applied by the
editor/runtime (backend and shadow-map resource changes require a restart). `render.preset` is a
startup macro: named presets expand to concrete shadow/FPS/VSync values, while `custom` keeps the
stored individual values. The detected hardware tier is advisory and does not rewrite a project.
`render.targetFps` and `render.vsync` are applied by the standalone runtime; the editor currently
uses FIFO presentation and has no editor frame cap. Internal render scale, dynamic resolution,
output resolution, and MSAA remain serialized reserved fields until their renderer paths exist.

## Vela compatibility

CUBES is a user-facing rename. Existing `project.vela.json`, `*.velascene`, `vela://` MCP resources,
`vela_*` tools, `vela-*` Rust crate names, and legacy project files remain supported. The new
`inputMap` project field is optional, so existing projects load without migration.

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Feature status](docs/STATUS.md)
- [Roadmap](docs/ROADMAP.md)
- [Testing](docs/TESTING.md)
- [Hardware verification](docs/HARDWARE.md)
- [Benchmarks](docs/BENCHMARKS.md)
- [Changelog](docs/CHANGELOG.md)
- [Dependencies](docs/DEPENDENCIES.md)
- [Tutorial](docs/TUTORIAL.md)
- [MCP interface](docs/MCP.md)
- [Product identity](docs/CUBES_PRODUCT_IDENTITY.md)
- [Godot research](docs/GODOT_RESEARCH.md)
- [Godot feature matrix](docs/GODOT_FEATURE_MATRIX.md)
- [Godot compatibility boundary](docs/GODOT_COMPATIBILITY.md)
- [Third-party notices](docs/THIRD_PARTY_NOTICES.md)
- [Upstream code tracking](docs/UPSTREAM_CODE_TRACKING.md)
- [Product assessment](docs/CUBES_ASSESSMENT.md)

CUBES is in active development. Read [STATUS.md](docs/STATUS.md) before relying on a feature.
