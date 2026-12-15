# Ownership

One owner per path. Only the lead merges to `main`. Shared files
(`Cargo.toml`, scene schema, public crate APIs, `docs/design/tokens.json`)
change only via a proposal in `docs/proposals/<id>.md` approved by the lead.

| Path | Owner |
|---|---|
| `Cargo.toml`, `Cargo.lock`, workspace membership | Lead |
| `crates/vela-core` (project, preferences, profiles) | Lead |
| `crates/vela-scene` (scene format, terrain, particles, offline) | Lead + World Lab agent |
| `crates/vela-renderer` | Renderer agent |
| `crates/vela-physics` | Lead (Game Engine consults) |
| `crates/vela-audio` | Game Engine agent |
| `crates/vela-scripting` | Game Engine agent |
| `crates/vela-mcp`, `apps/vela-cli` | AI/MCP/CLI agent |
| `apps/vela-editor` | UI/UX agent (lead merges) |
| `apps/vela-runtime` | Game Engine agent |
| `crates/vela-assets`, `crates/vela-platform`, `crates/vela-ecs`, `crates/vela-input` | Lead |
| `projects/Emerald Horizons`, `tools/make_showcase_world.py` | World Lab / Showcase |
| `projects/Dark Fantasy Village`, `tools/make_dark_fantasy.py` | Showcase agent (content only, no engine code) |
| `docs/design/` | Design Research Director |
| `docs/audit/`, `docs/evidence/`, `docs/reports/` | QA agent (lead integrates) |
| `docs/competition/` | Lead + AI/MCP agent |
| `docs/TASKS.md`, `docs/PROGRESS.md`, `docs/EVIDENCE.md`, `docs/NEXT_SESSION.md` | Lead |

Workers edit only owned paths. Cross-owner needs go through the lead with a
short proposal file. No worker runs cargo concurrently with another build;
the lead serializes integration builds.
