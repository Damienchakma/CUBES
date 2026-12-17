# Research-to-implementation traceability (Qwen handbook, 2026-12-17)

The handbook is a general Rust-engine plan. It does not know CUBES' current
architecture, and several of its recommendations would mean replacing
verified systems (Bevy ECS, Rapier, a new deferred pipeline). Per the
directive's own rules ("do not replace existing systems merely because a
different library exists", "preserve working engine systems"), each
recommendation is mapped to what CUBES actually has.

Status labels: Missing / Placeholder / Partial / Implemented / Tested /
Runtime-verified / Visually-verified.

| Handbook recommendation | CUBES today | Status | Owner | Decision / next step |
|---|---|---|---|---|
| Bevy ECS as the engine core | Custom `vela-scene` fat-enum scene + transform hierarchy; `vela-ecs` dead | Partial | Lead | Do NOT migrate to Bevy (see ADR 0001). Delete-or-wire `vela-ecs`; keep the data-oriented snapshot path for rendering. |
| winit + hybrid fixed/variable timestep | winit hosts; fixed-step physics in runtime | Implemented | Runtime | Keep; document the timestep split. |
| Serde persistence, binary formats | JSON `*.velascene` + `project.vela.json` | Implemented | Lead | Keep JSON for the competition; binary format is a post-freeze option. |
| wgpu RHI with tiered backends | wgpu with explicit backend policies; Vulkan verified | Runtime-verified | Renderer | Keep. OpenGL 2.1 legacy tier is a documented post-competition spike (hardware cannot run wgpu today). |
| Deferred/forward renderer | Forward+ renderer with PBR, CSM, IBL, SSAO, SSR, fog, sky, water, bloom, dither | Visually-verified (village) | Renderer | Keep; no rewrite. Add missing pieces (LOD, terrain detail) incrementally. |
| Chunked terrain + clipmap/quadtree LOD | Single-sheet heightfield + sculpt deltas; no chunking/LOD/streaming | Partial | Terrain | This is the next major engineering pillar. Contract first (storage, regions, LOD), then implementation. |
| 12+ PBR terrain layers, triplanar, macro/micro variation | One painted terrain material with shader-side slope/height bands; no texture layers | Partial | Terrain | Planned; needs a material/texture pipeline and licensed CC0 texture sets. |
| Splines for roads/rivers | None (stream carved via height deltas) | Missing | Terrain | Planned in the Terrain Maker contract. |
| L-systems/grammar tree generation + species presets | Primitive tree builders (trunk + spheres) in the showcase generator | Partial | Forest | Real procedural tree meshes are a core upcoming task; no cone primitive exists yet. |
| Ecosystem simulation for vegetation | None; uniform rejection scatter | Missing | Forest | Planned: slope/height/water/canopy fitness maps. |
| GPU instancing + mesh LOD + impostors | CPU culling + per-instance draws; no mesh LOD/impostors | Partial | Renderer/Forest | LOD/impostors are a high-priority renderer task. |
| Rapier physics | Own fixed-step solver + capsule controller, unit-tested | Tested | Physics | Benchmark before replacing (ADR 0001). |
| Skeletal animation, state machines, IK | One active transform clip; no skinning/IK/morphs | Missing | Runtime | Major missing pillar; glTF animation import needed. |
| egui editor with docking | egui editor, fixed resizable panels, persisted sizes | Implemented | UI | Docking engine (egui_dock/egui_tiles) is not vendored offline; evaluate when available. |
| Frutiger Aero design language | Dark flat theme with tokens | Partial | UI | Token-driven restyle is incremental; must keep readability and all interactions. |
| Typed tool-calling AI (Planner-Actor-Critic) | Intent layer + MCP + CLI + agent guide, dry-run, undo | Implemented | AI | Extend operation coverage; the planner/critic loop is Partial (no VLM critique in-tree). |
| VLM visual critique loop | None in the engine | Missing | AI | Bounded later; objective metrics first (deterministic analysis). |
| Asset library providers (Poly Haven, ambientCG) | Asset browser lists local files only | Missing | Assets | Provider abstraction + licence tracking planned; network downloads need licence records. |
| Performance profiling and budgets | Runtime benchmark logs (CPU/GPU ms), editor FPS | Implemented | Perf | Add regression budgets to CI-style checks. |

## Research-to-code rule

A handbook item only becomes "done" when the row moves up the status ladder
with an artefact (test, capture, log) recorded in
`docs/reports/CUBES_FEATURE_VERIFICATION.md`.
