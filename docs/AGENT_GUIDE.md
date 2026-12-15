# CUBES agent guide

For external AI agents driving CUBES without opening the editor.
This file is the single source: `cubes agent-guide` prints it verbatim
(`include_str!` in `apps/vela-cli/src/main.rs`), and the MCP resource
`cubes://agent-guide` returns the same text (`crates/vela-mcp/src/server.rs`).

## What CUBES is

CUBES is an original native Rust 3D engine and creation environment (wgpu
renderer, egui editor, standalone runtime, Lua hook) validated on Windows 11
with Vulkan; other platforms are not revalidated for the current tree.
An agent should drive it through the Intent Layer — `create_world`,
`place_village`, `set_mood` — which is deterministic, CPU-only, dry-runnable,
and identical over CLI and MCP (proven byte-identical scenes in
`docs/ai-benchmark/RESULTS.md`, task T2).

## The two front doors

### CLI: `cubes`

The CLI command name is `cubes`; the Cargo-built binary is named `vela`
(`target/debug/vela.exe` on Windows) and presents as `cubes` in help.
Run it directly or via Cargo:

```powershell
cubes agent-guide
cubes inspect-project <project-dir>
cargo run -p vela-cli -- inspect-project <project-dir>
```

### MCP stdio server: `vela-mcp`

One argument — the workspace root that every `project` path must live under
(omitted ⇒ current directory). It speaks MCP JSON-RPC on stdio; protocol
messages go to stdout only. Config shape (`docs/MCP.md`):

```json
{
  "mcpServers": {
    "vela": {
      "command": "/path/to/target/debug/vela-mcp",
      "args": ["/absolute/workspace/root"]
    }
  }
}
```

There is no shell, command-execution, code-execution, or arbitrary-path tool.

## Project and scene layout

```text
<project>/
  project.vela.json        manifest (mainScene defaults to scenes/main.velascene)
  scenes/main.velascene    main scene edited by every tool below
  assets/                  asset files (MCP asset tools are confined here)
  scripts/
  builds/
  .vela/
```

Create one with `cubes new-project <path> "<name>"`; it writes a starter
scene (4 entities: Main Camera, Sun, Player Cube, Ground). All Intent/MCP
write tools load and save that one main scene through the normal scene path.

## Intent Layer ops (shared by CLI and MCP)

The three operations live once in `crates/vela-scene/src/intent.rs`; CLI and
MCP only validate transport input, load/save, and present the summary.
MCP parameter names are camelCase; CLI flags are their kebab-case spellings.
MCP returns the `IntentSummary` as pretty JSON; the CLI prints the op line,
one line per change, and an `Entities: before -> after (...)` tally instead.

### `IntentSummary` and dry-run semantics

Fields (camelCase in JSON): `op`, `dryRun`, `saved`, `applied`,
`entitiesBefore`, `entitiesAfter`, `entitiesCreated`, `entitiesModified`,
`entitiesRemoved`, `changes` (human-readable one-liners), `details`
(op-specific object, see below).

Dry-run (`dryRun: true` / `--dry-run`) is clone-apply-discard: the op runs
on a clone of the scene, the clone is thrown away, the caller's scene and
the scene file are untouched (byte-identical), and the summary reports
exactly what a real run would change (`applied: false`, `saved: false`).
A real run mutates in place, then the caller saves and sets `saved: true`.
Validation happens before any mutation: a rejected call changes nothing.

### `create_world` — MCP `vela_create_world`, CLI `create-world`

Creates or upserts the single `"World Terrain"` entity (a second run
modifies the same entity instead of adding one; re-reciping drops its old
sculpt deltas) and, only if `preset` is given, applies that environment.
The promised mountain height is kept: entity Y scale is derived from the
generated terrain's actual peak, and `details.peakMeters` reports it.

| MCP parameter | CLI flag | Default | Range / rule |
|---|---|---|---|
| `seed` | `--seed` | `1337` | integer ≥ 0 |
| `preset` | `--preset` | none (environment left alone) | must be an existing preset name below, exact ignoring case/whitespace; empty and unknown names rejected (error lists all presets) |
| `terrainSizeMeters` | `--terrain-size-meters` | `200` | finite, 10…5000 |
| `terrainResolution` | `--terrain-resolution` | `48` | integer, 2…256 |
| `terrainIsland` | `--terrain-island` | `true` | boolean; CLI: `--terrain-island=false` for a continent slice |
| `mountainHeightMeters` | `--mountain-height-meters` | `30` | finite, 0…1000 |
| `dryRun` | `--dry-run` | `false` | boolean |

`details`: `seed`, `preset` (canonical or null), `terrainEntityId`,
`terrainCreated`, `terrainSizeMeters`, `terrainResolution`,
`terrainIsland`, `mountainHeightMeters`, `peakMeters`,
`environmentChanged`.

### `place_village` — MCP `vela_place_village`, CLI `place-village`

Places a deterministic village under one `"Village"` root entity. Each
house is a `"Village House NN"` child (body, two sloped roof slabs, ridge,
door, two windows = 7 parts), so a first placement creates
`1 + houseCount × 8` entities. Re-placing replaces the old house subtrees
(reported in `entitiesRemoved`) instead of duplicating. Houses sit at the
sampled terrain height of their centre point, sunk 0.25 m, with no slope
flattening (v1 limit — see Safety). Terrain resolution when
`terrainEntityId` is omitted: `"World Terrain"` if present, else the first
terrain entity, else flat ground at y = 0.

| MCP parameter | CLI flag | Default | Range / rule |
|---|---|---|---|
| `seed` | `--seed` | `1337` | integer ≥ 0 |
| `houseCount` | `--house-count` | `8` | integer, 1…64 |
| `radiusMeters` | `--radius-meters` | `40` | finite, 5…1000 (requested radius) |
| `terrainEntityId` | `--terrain-entity-id` | none (resolved as above) | integer ≥ 1; must exist and be a terrain |
| `centerX` | `--center-x` | none ⇒ terrain centre (or 0) | finite, within ±100000 |
| `centerZ` | `--center-z` | none ⇒ terrain centre (or 0) | finite, within ±100000 |
| `dryRun` | `--dry-run` | `false` | boolean |

Density floor: at 7 m target neighbour spacing the effective radius must
be at least `7 × sqrt(houseCount / π)` metres, or the call is rejected
before mutation (e.g. 64 houses at radius 10 needs ≥ ~31.6 m). The
effective radius is also clamped so the village stays on its terrain
(`details.effectiveRadiusMeters` vs requested `radiusMeters` shows any
clamp); a centre outside the terrain is an error.

`details`: `seed`, `houseCount`, `radiusMeters`, `effectiveRadiusMeters`,
`centerX`, `centerZ`, `terrainEntityId`, `villageEntityId`,
`houseEntityIds`, `houses[]` (`entityId`, `name`, `x`, `z`, `groundY`,
`yaw` per house).

### `set_mood` — MCP `vela_set_mood`, CLI `set-mood`

Applies one artistic environment preset (sky, fog, ambient, exposure) and
nothing else; entity counts never change. `mood` is required and must be
non-empty after trimming. Resolution (`resolve_mood`): exact preset names
match ignoring case, whitespace, and `-`/`_` separators; short aliases map
as `dark fantasy`/`retro dark`/`retro`/`dark` → Retro Dark Fantasy,
`emerald` → Emerald Horizons, `misty` → Misty Mountains,
`ocean`/`oceanic` → Oceanic World, `classic`/`cgi` → Classic CGI,
`dream` → Dreamscape, `alien` → Alien Planet. Unknown names are rejected
with the full preset list. Note the asymmetry: aliases/hyphens work here,
but `create_world`'s `preset` and `vela_apply_preset`'s `preset` require
the exact preset name ignoring only case/whitespace.

| MCP parameter | CLI flag | Default | Range / rule |
|---|---|---|---|
| `mood` | `--mood` | — (required) | non-empty preset name or alias above |
| `dryRun` | `--dry-run` | `false` | boolean |

`details`: `mood` (as supplied, trimmed), `preset` (canonical),
`environmentChanged`, `skyMode`, `fogDensity`, `exposure`.

The 7 presets: **Emerald Horizons**, **Misty Mountains**, **Oceanic World**,
**Classic CGI**, **Dreamscape**, **Alien Planet**, **Retro Dark Fantasy**.

## Validation and confinement rules

- Invalid parameters (out-of-range, non-finite, empty, unknown preset/mood,
  impossible village density, missing/non-terrain `terrainEntityId`) are
  rejected before anything is mutated; the scene file stays unchanged and
  the error message names the limit and the expected values.
- MCP sandbox: the `project` path must canonicalize inside the workspace
  root passed to `vela-mcp`, otherwise `project is outside the MCP workspace
  root`. Project-relative scene/asset paths reject absolute paths, `..`,
  and symlink escapes. Asset reads/instantiation are confined to the
  canonical `assets/` directory; `vela_read_asset` caps files at 65536 bytes
  (UTF-8 only) and `vela_list_assets` returns at most 500 files.
- CLI has no workspace root, but project-relative paths go through the same
  `ProjectPaths` sandbox; `export` additionally requires its output to be
  outside the project directory.
- `vela_create_entity` has no dry-run: it creates and saves immediately.

## All MCP tools

| Tool | Required arguments | Optional / defaults | Purpose |
|---|---|---|---|
| `vela_hardware` | — | — | Host CPU/memory/thermal/graphics probe. **GPU-touching: do not call in CPU-only/headless agent runs.** |
| `vela_project_info` | `project` | — | Manifest plus scene entity counts |
| `vela_list_entities` | `project` | — | Every entity: id, name, parent, visible, component kinds |
| `vela_get_entity` | `project`, `entityId` (≥1) | — | One full entity record |
| `vela_list_assets` | `project` | — | Files under `assets/` (≤500 listed) |
| `vela_read_asset` | `project`, `path` | — | UTF-8 text asset under `assets/`, ≤65536 bytes |
| `vela_create_entity` | `project`, `name` (non-empty) | — | New empty entity, saved immediately |
| `vela_scatter_trees` | `project`, `terrainEntityId` | `count` 1…1000 (24), `seed` (1337), `dryRun` | Two-part trees (trunk + canopy) over a terrain |
| `vela_instantiate_prefab` | `project`, `path` (under `assets/`) | `parentEntityId` (≥1), `offsetX`/`offsetZ` (0), `dryRun` | Prefab scene instanced with fresh ids |
| `vela_erode_terrain` | `project`, `terrainEntityId` | `passes` 1…64 (6), `dryRun` | Thermal erosion stored as sculpt deltas |
| `vela_apply_preset` | `project`, `preset` | `dryRun` | Exact-name preset only (no aliases) |
| `vela_scatter_rocks` | `project`, `terrainEntityId` | `count` 1…2000 (24), `seed` (1337), `dryRun` | Deterministic rocks on a terrain |
| `vela_generate_terrain` | `project` | `name` ("Terrain Island", 1…128 chars), `sizeMeters` 10…5000 (200), `mountainHeightMeters` 0…1000 (30), `seed` (1337), `resolution` 2…256 (48), `island` (true), `dryRun` | Always creates a new named terrain entity (unlike `vela_create_world`, which upserts `"World Terrain"`) |
| `vela_create_world` | `project` | see Intent table | Intent op `create_world` |
| `vela_place_village` | `project` | see Intent table | Intent op `place_village` |
| `vela_set_mood` | `project`, `mood` | `dryRun` | Intent op `set_mood` (aliases allowed) |

Resources: `vela://hardware` (same GPU warning as `vela_hardware`),
`vela://status`, `vela://schema/project`, and `cubes://agent-guide` (this
text). Prompt: `build-scene` (optional `goal`).

## Other CLI commands

| Command | Form | Notes |
|---|---|---|
| `agent-guide` | `cubes agent-guide` | Prints this guide verbatim; exit 0; no project needed |
| `new-project` | `cubes new-project <path> <name>` | Creates the layout above plus a starter scene |
| `inspect-project` | `cubes inspect-project <path>` | Manifest JSON, then scene name, entity count, and per-entity component list |
| `create-world` | `cubes create-world <project> [--seed …] [--dry-run]` | Intent op; see table above |
| `place-village` | `cubes place-village <project> [--seed …] [--dry-run]` | Intent op; see table above |
| `set-mood` | `cubes set-mood <project> --mood <name> [--dry-run]` | Intent op; `--mood` is required by the parser |
| `export` | `cubes export <project> --output <dir>` | Copies project files (skipping top-level `builds/`, `target/`, `.git/` and all symlinks) plus the runtime binary, and writes `export-report.json`. Fails (exit 1, no output created) if the output is inside the project **or if no `vela-runtime` binary sits beside the CLI binary** — a copied CLI without its sibling runtime cannot export. The copied runtime is whatever binary sits there; use the intended build. |
| `render-land` | `cubes render-land <project> --output <png> [--width 1280] [--height 720]` | CPU offline landscape render (terrain + water level + sun/sky/fog from the scene). Needs a scene camera and a terrain entity. No GPU. |
| `render-scene` | `cubes render-scene <project> <output.png> [--width 1280] [--height 720] [--samples 4] [--seed 0] …` | CPU whole-scene render: direct lighting, sampled PBR textures (authored PNGs and glTF maps), one diffuse bounce. `--output` flag form also accepted (flag wins). `--samples` defaults 4 (clamped 1…64; soft-shadow samples capped at 4); `--bounce-samples` defaults to samples, 0 disables bounce; `--camera-position`/`--camera-target` (`"x,y,z"`) must be given together, `--fov-degrees` works alone. Needs a scene camera; unloadable meshes are skipped and unsamplable textures shaded untextured, both with stderr warnings. No GPU. |
| `gen-materials` | `cubes gen-materials <output-dir>` | Pure CPU: writes 16 deterministic 512×512 PNGs (stone/timber/plaster/shingle × albedo/normal/ORM/occlusion) into the directory (created if missing) |
| `hardware` | `cubes hardware [--backend auto]` | CPU/memory/thermal **and graphics-adapter probe (GPU-touching): do not run in CPU-only/headless agent contexts** |

## Safety rules for agents

1. Work on copies: explore in a fresh temp project (or a copy of a real
   one), never edit a repository project in place during exploration.
   The benchmark suite only ever wrote under `%TEMP%`.
2. Assume no GPU and no display: Intent ops, MCP tools (except
   `vela_hardware`), `inspect-project`, `export`, `render-land`,
   `render-scene`, and `gen-materials` are CPU paths. Do not launch the
   editor, the runtime, `cubes hardware`, or `vela_hardware` unless a
   human explicitly asks.
3. Dry-run first (`dryRun: true` / `--dry-run`), read the returned
   summary, then run for real. Dry-runs are free and byte-identical-safe.
4. For MCP, put every project under the workspace root you pass to
   `vela-mcp`; paths outside it are rejected by design.
5. Treat unknown-preset/density errors as guidance, not failure: the
   message lists the valid presets and the numeric limits. Fix the
   request and retry; nothing was mutated.
6. Trust structure, not looks, from Intent placement: village houses are
   flat-coloured primitive cubes seated at their centre-point terrain
   height (sunk 0.25 m, no slope flattening) and their visual quality is
   unverified — counts, hierarchy, and seating are the proven contract.
7. Only advertise verified behaviour. If a parameter is not in this guide
   or the tool schema, check `--help` / the schema instead of guessing.

## Worked example (benchmark task T9)

Create → village → mood → inspect, mixing both front doors
(`docs/ai-benchmark/RESULTS.md` T9; expected total 4 starter + 1 terrain +
1 village root + 5×8 house entities = 46):

```powershell
# 0. Fresh project (outside any repo checkout)
cubes new-project <temp>/t9 "T9"
# 1. Create the world (CLI)
cubes create-world <temp>/t9 --seed 99 --preset "Emerald Horizons" `
  --terrain-size-meters 240 --terrain-resolution 48 --mountain-height-meters 35
# 2. Place the village (MCP tool call, project under the vela-mcp workspace root)
#    vela_place_village { "project": "<temp>/t9", "seed": 9, "houseCount": 5, "radiusMeters": 50 }
# 3. Set the mood by alias (CLI) -> preset 'Oceanic World'
cubes set-mood <temp>/t9 --mood ocean
# 4. Inspect three ways — all agree on 46 entities
cubes inspect-project <temp>/t9
#    vela_project_info  -> entityCount 46
#    vela_list_entities -> 46 entities incl. "Village House 01".."Village House 05"
```

The same create→village→mood→inspect shape with `--dry-run` /
`"dryRun": true` first previews every step without writing a byte (T5).
