# Proposal 0001 - Chunked terrain storage and LOD contract

Status: storage layer accepted and implemented; LOD renderer pending.
Owner: lead. Related: `docs/architecture/RESEARCH_TRACEABILITY.md` (chunked
terrain row), `docs/roadmap/CUBES_FEATURE_IMPLEMENTATION_PLAN.md`.

## Problem

Terrain today is one heightfield per entity (`MeshComponent` with terrain
seed/resolution/island + `terrainDeltas`). The whole sheet is generated and
uploaded as one mesh: no streaming, no LOD, and memory grows with the world.
The mission's Terrain Maker needs sparse, chunked, streamable storage with
LOD rendering and persistent edits.

## Storage contract (IMPLEMENTED, `crates/vela-scene/src/terrain_regions.rs`)

- A world is `TerrainStorage`: sparse `BTreeMap<TerrainRegionCoord,
  TerrainRegion>` plus the grid scale (`vertex_spacing_m`,
  `height_scale_m`, `translation_y`) matching the existing entity-transform
  convention `world_y = translation_y + height * height_scale_m`.
- A region is a square of `TERRAIN_REGION_CELLS = 64` cells: 65x65 vertices,
  row-major, 16-bit normalised heights (0..=1, quantisation step 1/65535).
  Neighbouring regions share their border vertices; sampling is bilinear on
  the GLOBAL vertex grid, so chunk borders are seamless by construction.
- Regions are created only when a vertex is written (sparse memory).
- Persistence: one `terrain/{x}_{z}.velaterrain` file per region
  (magic `CUBTR1`, version, coord, cells, LE u16 heights) plus
  `terrain-meta.json` for the grid scale. Files are addressed from
  `.velascene` through `vela://` once the scene component lands.
- Corruption is an error, never silently flattened terrain.

Tests: sparse allocation, bilinear sampling, cross-region continuity,
16-bit round-trip error, directory round-trip, corruption rejection.

## LOD contract (proposed, not implemented)

- Quadtree of chunks derived from regions (region = leaf storage; a chunk
  groups N x N regions). LOD selected by screen-space error: distance /
  chunk radius against a target vertex density (e.g. 1 vertex / 2 m at
  LOD0, doubling per level), with hysteresis and a max level.
- Crack prevention: skirts on chunk edges first (simple, robust); geomorph
  (vertex morph toward the coarser parent) later if skirts show.
- Frustum cull per chunk; distance cull at the project `view_distance`.
- Each chunk builds its mesh from region vertices; edits mark the chunk and
  its neighbours dirty.
- Render path: new `terrain_chunk` instances in the host cull step, a
  dedicated terrain pipeline with the existing PBR/CSM inputs, and the
  existing material-paint uniforms. No rewrite of the scene pass.

## Material layers (proposed)

Per-vertex control map in the region file (e.g. 4 weights packed in 4 u8),
blended in the fragment shader with height/slope masks; textures from the
project asset pipeline with licence records. Up to 16 layers initially.

## Editor tooling (proposed)

Brushes operate on `TerrainStorage` vertices through one undoable stroke
transaction; the existing sculpt/paint brushes are ported rather than
duplicated. Splines (road/river) sample the same storage and write a
carve+mask stroke.

## Staged delivery

1. Storage + persistence + tests. **DONE** (this slice).
2. Scene component referencing region files (`vela://`) + save/load. **DONE**
   (`TerrainComponent` in `components.rs`, `vela://` resolution in
   `vela_core::ProjectPaths`, load/save in `terrain_regions.rs`, editor
   inspector section).
3. Quadtree LOD mesh generation + skirts, render pipeline.
   - **DONE (realtime slice):** per-region LOD selection with hysteresis,
     frustum/distance culling, chunk meshes with edge skirts, and camera-driven
     streaming in both the editor viewport and the runtime through
     `vela_renderer::TerrainChunkStreamer` (asset-mesh path, bounded residency,
     reload on external edits, runtime character collision). Verified with a
     captured runtime frame (16 chunks at mixed LOD, 126k triangles).
   - **DONE (hierarchical):** the selection is a real quadtree from 16x16
     region roots: a fully populated square merges into one coarser node
     once it is past its merge boundary, with the same hysteresis. Verified
     in a runtime frame: 16 leaves before, 10 nodes after (12 instances,
     7,950 triangles at 1.5 km).
   - Remaining: editor brushes writing back through `TerrainComponent`
     (done for sculpt/smooth) and material-layer painting.
   - **DONE (offline):** the full-scene CPU renderer expands `Terrain`
     components into the same quadtree LOD chunks through
     `SnapshotMeshProvider::terrain_chunks` (implemented by the project mesh
     provider from region storage); verified by rendering the demo project in
     the CLI (7,950 triangles, matching the realtime frame). 
4. Editor brushes on storage with undo. **DONE (sculpt/smooth):** the
   editor caches region storage per `vela://` source, ray-marches it for
   brush hits, raises/lowers/smooths through `TerrainStorage::{sculpt,
   smooth}`, streams the live copy in the viewport (revision-keyed), and
   keeps terrain strokes in lockstep with the scene undo history (saved to
   the region files on stroke end, restored on undo/redo). Material-layer
   painting is still item 5.
5. Material layers and splines.
