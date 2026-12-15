# CUBES AI benchmark — TASKS 5.1 results

Question: can an AI/user agent actually drive CUBES through its Intent Layer
(CLI subcommands + MCP tools) end-to-end — create a world, place a village,
set a mood, inspect the result, reject nonsense — without a human in the
editor? Every task below was executed for real against the built binaries.
Nothing here is paper analysis.

**Headline: 10/10 tasks passed**, twice in a row (two full harness runs,
identical outcomes and identical scene hashes). The passes are structural —
correct operations, correct files, correct rejections. Quality limits found
along the way are listed under Findings, not buried.

Honesty rules applied (per `docs/competition/PLAN.md`, "verified only"):
only claims with a run behind them; timings are single-run wall times on one
machine; anything not looked at (visual quality — no editor/GPU was launched
in this slice) is marked unverified, not implied.

## Method

- **Harness:** [`run_benchmark.py`](run_benchmark.py) (this directory).
  One fresh project per task under a new temp dir; the MCP server is the real
  `vela-mcp.exe` over stdio JSON-RPC (`initialize` → `tools/call`, same
  handshake as `crates/vela-mcp/tests/intent.rs`); CLI tasks run the real
  `vela.exe` binary as a subprocess. Per task it records the exact
  command/tool call, exit code or RPC error, wall time, and evidence
  (scene SHA-256 before/after, entity counts, parsed scene fields, output
  excerpts) into `benchmark-results.json` in the run dir.
- **Machine (CPU only, GPU untouched):** `DESKTOP-4NDR99B`, Windows 11,
  AMD Ryzen 5 5600 (PROCESSOR_IDENTIFIER: "AMD64 Family 25 Model 33
  Stepping 2 AuthenticAMD"), Python 3.13.17 harness, rustc/cargo 1.100.0.
  No editor, runtime, or `hardware` probe was launched; the runtime binary
  was only *copied* (T10). The MCP tools `vela_hardware` / `vela://hardware`
  were never called.
- **Binaries (built for this run from HEAD):**
  `cargo build -p vela-cli -p vela-mcp` (14.25 s), then
  `cargo build -p vela-runtime` (7.13 s) so the T10 export ships a HEAD
  runtime instead of a stale one (see Finding F2).
  - Git commit: `d2843f5b401c41e64dd0f5957d5ec5861687b3b2`
    ("game: playable slice core…", 2026-12-16 00:34 +0600)
  - `target/debug/vela.exe` (CLI; help name `cubes`) — 21,978,112 bytes,
    SHA-256 `9c9ea425563414ba5febd02fe58262a6d201f0cda772c18505b92babafab620c`
  - `target/debug/vela-mcp.exe` — 8,111,104 bytes,
    SHA-256 `5bc0a80b1230b404dea3caa62e7bbd60aec2699532d507895d664ee42b461c98`
  - `target/debug/vela-runtime.exe` (T10 only, copied never run) —
    56,798,208 bytes, SHA-256
    `25ea78673030ea362de9ae251512f76916e276130f1c925dfbca37e6e72e9c13`
- **Final quoted run:** harness run at 2026-12-15T18:37:45Z–18:37:48Z into
  `%TEMP%\cubes-ai-benchmark-20261216-003745\` (kept for inspection at time
  of writing; the harness recreates an equivalent one on every run). An
  earlier identical run (`…-003717`, T10 with the pre-existing release
  runtime) also passed 10/10; scene SHA-256 values for T1/T2/T4/T9 were
  byte-identical across the two runs.
- **Wall time** = the scored operation(s) only (MCP call round-trip for MCP
  tasks; CLI process run for CLI tasks; all three dry-runs summed for T5;
  the whole create→village→mood→inspect pipeline for T9; the with-runtime
  export for T10). Fresh-project setup (`new-project`, ~0.1 s) is excluded
  except inside T9's pipeline steps, which are also itemised separately.
- **Workspace:** the MCP server was started once with workspace root
  `<workdir>\workspace`; all MCP projects sat inside it except T7's
  deliberately outside project. This slice never wrote to the repo's
  `projects/` (all benchmark projects are temp copies). Note: during the
  run window, unrelated concurrent edits appeared under
  `projects/Dark Fantasy Village/` + `tools/make_dark_fantasy.py`
  (mtimes 00:37–00:38 +0600) from another session working in the same
  checkout — not from this benchmark, which only reads `target/` binaries
  and writes under `%TEMP%` plus this directory.

## Results

| Task | Transport | Outcome | Wall | Verdict | Key evidence |
|---|---|---|---|---|---|
| T1 Create world (preset+seed) | CLI | exit 0 | 0.077 s | PASS | Terrain entity 5 created, seed 42, preset Emerald Horizons applied; 4→5 entities |
| T2 Create world (preset+seed) | MCP `vela_create_world` | result, `saved:true` | 0.004 s | PASS | Same summary as T1; scene byte-identical to T1 |
| T3 Place village on terrain | MCP `vela_place_village` | result | 0.009 s | PASS | 4 houses × 7 parts under `Village`; 5→38 entities; `terrainEntityId:5` |
| T4 Set mood by alias | CLI `--mood dark-fantasy` | exit 0 | 0.077 s | PASS | Resolved to Retro Dark Fantasy; fogDensity 0→0.005, exposure 1.0→0.9 |
| T5 Dry-run writes no bytes | CLI ×3 | exit 0 ×3 | 0.233 s | PASS | Scene SHA-256 unchanged after all three dry-runs |
| T6 Bad preset rejected | CLI | exit 1 | 0.077 s | PASS | `unknown artistic preset 'No Such Place'` + full preset list; file unchanged |
| T7 Outside-workspace path | MCP `vela_project_info` | RPC error −32602 | 0.001 s | PASS | `project is outside the MCP workspace root` |
| T8 Over-dense village | MCP `vela_place_village` | RPC error −32602 | 0.002 s | PASS | `radiusMeters 10.0 is too small for 64 houses… minimum radius is 31.6 m`; file unchanged |
| T9 Full pipeline + inspect | CLI+MCP+CLI | all steps ok | 0.237 s | PASS | CLI inspect, MCP `entityCount`, MCP list all agree: 46 entities |
| T10 Export project | CLI (copied binary) | exit 1 without runtime, exit 0 with | 0.097 s | PASS | Report: 2 files, 12,084 bytes + `vela-runtime.exe`; exported scene hash = source |

For rejection tasks (T6–T8), rejection **is** the pass criterion; each also
asserted the scene file was byte-unchanged. There were no FAILs, so there
was nothing to re-run as a flake check; instead the whole suite was run
twice end-to-end with identical results and hashes (see Method).

### Per-task evidence (final run, excerpts verbatim)

**T1 — CLI create-world.** Command:
`vela.exe create-world <proj> --seed 42 --preset "Emerald Horizons" --terrain-size-meters 200 --terrain-resolution 32 --mountain-height-meters 25`
Output: `Created terrain 'World Terrain' (entity 5): seed=42, resolution=32, island=true, size=200.0 m, peak=25.0 m` and
`Applied artistic preset 'Emerald Horizons' … (sky atmosphere, fog density 0.0006, exposure 1.10)`.
Scene check: entity `World Terrain` primitive `terrain`, `terrainSeed 42`,
`terrainResolution 32`; environment exposure 1.1, fogDensity 0.0006.

**T2 — MCP `vela_create_world`** with the same parameters
(`seed 42, preset "Emerald Horizons", terrainSizeMeters 200,
terrainResolution 32, terrainIsland true, mountainHeightMeters 25`).
Summary JSON: `terrainCreated:true, preset:"Emerald Horizons",
terrainEntityId:5, peakMeters:25.0, saved:true`.
**Determinism:** the resulting `scenes/main.velascene` SHA-256
(`be15b383…b24e7e`) is byte-identical to the CLI-produced T1 scene — CLI and
MCP mean the same thing by the same parameters, down to the file bytes.

**T3 — MCP `vela_place_village`** (`seed 5, houseCount 4, radiusMeters 40,
terrainEntityId 5`, precondition `vela_create_world seed=11`). Village root
entity 6; houses at ids 7/15/23/31, each with exactly 7 children (body, two
roof slabs, ridge, door, two windows); 5→38 entities. Reported `groundY`
per house: 14.61, 8.89, 14.89, 14.09 (terrain peak 20 m) — houses do sit on
the generated surface height at their centre point.

**T4 — CLI set-mood by alias.** `vela.exe set-mood <proj> --mood dark-fantasy`
→ `Set mood 'dark-fantasy' (preset 'Retro Dark Fantasy'): sky gradient,
fog density 0.0050, … exposure 0.90`. Scene environment before/after:
exposure 1.0→0.9, fogDensity 0→0.005. Alias resolution works from the CLI,
not just MCP.

**T5 — Dry-run correctness (CLI).** On a world-created project, scene
SHA-256 `f691e7d8…458c0cf0` was identical after each of:
`create-world --seed 777 --preset "Misty Mountains" --dry-run`
(reports `Updated terrain … seed=777 … 5 -> 5 (0 created, 1 modified)`),
`place-village --house-count 3 --dry-run` (reports `5 -> 30 (25 created)`),
`set-mood --mood retro --dry-run`. All three print
`(dry-run, no changes saved)`, exit 0, and leave zero bytes changed while
still reporting the would-be change — exactly the contract the doc-comments
promise.

**T6 — Bad preset (CLI).** `create-world --preset "No Such Place"` → exit 1,
stderr: `Error: unknown artistic preset 'No Such Place'; expected one of:
Emerald Horizons, Misty Mountains, Oceanic World, Classic CGI, Dreamscape,
Alien Planet, Retro Dark Fantasy`. Scene file unchanged. The error is
self-documenting: an agent that guesses a preset name gets the full list.

**T7 — Outside workspace (MCP).** Server rooted at `<workdir>\workspace`;
`vela_project_info` on `<workdir>\outside-workspace\OutsideProj` → JSON-RPC
error `{"code":-32602,"message":"project is outside the MCP workspace
root"}`. Sandbox holds for the intent tools' project resolution too.

**T8 — Over-dense village (MCP).** `vela_place_village {houseCount:64,
radiusMeters:10}` → error −32602:
`radiusMeters 10.0 is too small for 64 houses at a 7 m spacing; minimum
radius is 31.6 m (increase radiusMeters or reduce houseCount)`.
Scene SHA-256 unchanged — validated before any mutation.

**T9 — Full pipeline.** Fresh project → CLI `create-world --seed 99
--preset "Emerald Horizons" --terrain-size-meters 240
--terrain-resolution 48 --mountain-height-meters 35` (0.079 s) → MCP
`vela_place_village {seed:9, houseCount:5, radiusMeters:50}` (0.006 s) →
CLI `set-mood --mood ocean` → `preset 'Oceanic World'` (0.088 s) → inspect
three ways: CLI `inspect-project` says 46 entities (0.078 s), MCP
`vela_project_info` `entityCount:46` (0.003 s), MCP `vela_list_entities`
lists 46 including `Village House 01…05`. Expected count 4 starter + 1
terrain + 1 village root + 5×8 = **46** — all four sources agree.

**T10 — Export (CLI, temp copies).** A copy of `vela.exe` in a temp `bin/`
with **no** sibling runtime: `export <proj> --output <out>` → exit 1,
`Error: runtime binary not found at …\bin\vela-runtime.exe (export expects
it beside the cubes tool)`, and the output directory was **not** created.
After copying the HEAD-built `vela-runtime.exe` beside it: exit 0,
`Exported 2 files (0.0 MiB) plus vela-runtime.exe to …\export-ok`
(report JSON: `files:2, bytes:12084, runtimeFile:"vela-runtime.exe",
skippedLinks:0`); output contains `project.vela.json`,
`scenes/main.velascene` (SHA-256 identical to source) and the runtime.
Note the exported runtime in this run is the *debug* build copied verbatim —
a shippable export should use a release runtime; mechanics identical.

## Findings (limits discovered, stated plainly)

- **F1 — Village houses are structurally correct but visually primitive,
  and their look is unverified.** Every one of the 28 parts in T3 is
  primitive `cube` with `asset:null` — body, sloped roof slabs, ridge,
  door, emissive windows; no meshes, textures, or materials beyond flat
  colours. Houses are sunk 0.25 m with no slope flattening (documented v1
  behaviour in `crates/vela-scene/src/intent.rs`), placed at the terrain
  height of their centre point only. On the T9 terrain the five houses'
  `groundY` ranged 21.8–29.2 m. Whether they *look* like a village was not
  checked — no editor/GPU launch was permitted in this slice — so no visual
  claim is made. An AI agent can rely on the counts/hierarchy/surface
  seating; it cannot rely on the result looking good.
- **F2 — Export has a sharp sibling-runtime edge.** Copying the CLI binary
  anywhere without `vela-runtime.exe` beside it makes `export` fail (exit 1,
  no output created — fail-safe, but a trap for copied-binary distribution;
  the CLI help does say "the runtime binary that sits beside this tool").
  Also found and fixed in-method: the pre-existing `target/release` runtime
  predated HEAD (HEAD itself changes the runtime), so the first harness run
  exported a stale runtime while still "passing" mechanically. The runtime
  was rebuilt from HEAD and the suite re-run; quote only the re-run for T10.
  Lesson baked into the harness defaults: `--runtime` must be passed
  explicitly for a from-HEAD claim.
- **F3 — No failures, no flakes observed.** Two full runs: 10/10 both times,
  scene hashes stable across runs (T1/T2/T4/T9). Existing unit/integration
  suites corroborate: `cargo test -p vela-mcp --test intent` 1/1,
  `cargo test -p vela-cli` 8/8, `cargo test -p vela-scene intent` 11/11
  (all run CPU-only for this report).
- **F4 — Timings are operation latencies, not throughput.** MCP calls took
  1–9 ms against a warm server already speaking stdio; CLI invocations
  ~77 ms are dominated by process start. They show the intent ops are fast
  and synchronous; they are not a performance benchmark and say nothing
  about editor/GPU performance.

## What this does and does not prove

Proves: the Intent Layer works identically via CLI and MCP (byte-identical
scenes), dry-runs are side-effect-free, invalid inputs (bad preset,
outside-workspace path, impossible density) are rejected before mutation
with actionable messages, a multi-step create→village→mood→inspect pipeline
keeps CLI and MCP counts in agreement, and project export works given its
sibling-runtime precondition. Does not prove: anything visual (no scene was
rendered here), editor/runtime performance, or that an exported game plays
(the exported runtime was copied, never launched — GPU/editor/runtime
launches were out of scope for this slice).

## Reproduce

```powershell
cd C:\Users\damie\CUBES
cargo build -p vela-cli -p vela-mcp
cargo build -p vela-runtime
python docs\ai-benchmark\run_benchmark.py --runtime target\debug\vela-runtime.exe
```

The harness prints one `PASS`/`FAIL` line per task and writes
`benchmark-results.json` (full evidence incl. hashes) into its temp run
dir; exit code 0 iff 10/10. `--workdir`, `--cli`, `--mcp`, `--repo` can
override defaults; by default everything is created under
`%TEMP%\cubes-ai-benchmark-<timestamp>\` and the repo's `projects/` is
never written.

Supporting suites (CPU-only, run for this report):
`cargo test -p vela-mcp --test intent` (1 passed),
`cargo test -p vela-cli` (8 passed),
`cargo test -p vela-scene intent` (11 passed).
