# Engine roadmap

The engine side of CUBES. The rendering side has its own document,
`RENDERING_ROADMAP.md`. Both are driven from the same repository and the same
milestones.

Status labels: **Implemented** / **Compiled** / **Unit-tested** / **Integration-tested** /
**Runtime-tested** / **Visually verified** / **Not implemented**.

## 0. The audit of 2026-12-03

The engine was audited before anything was written, because the plan depends on what
is actually there. The audit is in `ENGINE_STATUS.md` §0 with file and line evidence.
The short version:

> **Verified update (2026-12-21).** This assessment aged: the repository was checked
> against it. Prefabs and nested scene instances now exist (`vela-scene::prefab`,
> `vela-scene::instances`, expanded by the runtime on every scene switch), scene
> switching exists in the runtime, `vela-assets` now does dependency tracking whose
> content changes propagate to importers, compares importer versions (`import_status`,
> reported by `vela inspect-project`) and has an `AsyncLoader` completion queue, audio
> and scripting crates exist, `vela export` packages a project with the runtime, and
> worker threads exist outside the MCP client. Still open from the list below: the
> binary/streaming scene format, the shared editor/runtime asset cache with unloading,
> per-asset import settings, and the `vela-ecs` handle table adoption.

- The scene is a **128 MB JSON document** with 113,703 entity records, loaded with a
  single `serde_json::from_slice`. There are no prefabs, no scene instances, no
  nested scenes and no scene transitions.
- `crates/vela-ecs` exists, has proper generational handles, and **has no dependents
  at all**. It is the one piece of the right architecture that is already written.
- `crates/vela-assets` is a directory scanner and a file copier. Its own doc comment
  claims "asynchronous asset import and dependency tracking"; neither is true.
- `PhysicsComponent` declares body types and collider shapes that nothing simulates.
  The whole "solver" is gravity plus a hard-coded floor at `y = -1`.
- There is **no audio subsystem at all** — no audio crate in any `Cargo.toml`.
  `AudioSourceComponent` is data that nothing reads.
- The Lua API surface is four functions. Scripts cannot touch the world. The
  "sandbox" still exposes the full `io` and `os` libraries, so `os.execute` is
  callable from a gameplay script.
- **There are no exporters, no packaging and no `cubes build`.** A game cannot be
  shipped from this engine as it stands.
- Everything is single-threaded. The only `thread::spawn` in the workspace is the
  MCP client.

## 1. The order of the work

The order is chosen by dependency, not by excitement. Each step makes the next one
possible.

| # | Step | Why it is here |
|---|---|---|
| **E1** | **Scripting: real API and a real sandbox** | The scripting layer is the extension point of a game engine and it is currently a stub with a security hole. Everything else a designer wants to automate goes through it. |
| **E2** | **Scene architecture: prefabs, scene instances, nested scenes** | The 128 MB JSON is the root cause of the load time, the editor stall, the undo cost and the inability to reuse content. Nothing else scales until this is addressed. |
| **E3** | **Resource system: stable handles, cache, dependency tracking, async loading, unloading** | The asset crate claims to be this and is not. Everything the editor and the runtime load goes through it. |
| **E4** | **Physics: a real solver** | A game engine without collision is a viewer. The data model exists; the simulation does not. |
| **E5** | **Audio subsystem** | A game without sound is not a game. Nothing exists, so this is a green field. |
| **E6** | **Import, export and packaging** | Without an exporter a game cannot leave the editor. This is the difference between a demo and an engine. |
| **E7** | **Animation: skinning, blending, state machines** | Transform-only keyframes are not enough to animate a character. |
| **E8** | **Threading and scheduling** | A job system, background importing and a readback worker. Decided by measurement, not by guesswork. |
| **E9** | **Editor workflows on top of the new engine systems** | The editor gets its power from the engine systems, not from the panels around them. |

## 2. What each step contains

### E1 — Scripting

- [x] A sandbox that cannot reach the operating system: no `os.execute`, no
      `io.open`, no `load`/`loadfile`/`dofile`, no module loading.
- [x] An instruction budget and a memory budget per script call, so a runaway script
      cannot hang the game.
- [x] One Lua state per script file, not one global state, so two scripts that both
      define `on_update` no longer silently overwrite each other.
- [x] `ScriptComponent` honoured: the runtime calls the script of an entity that has
      one, and only those.
- [x] The per-frame dispatch must not walk the whole scene. The list of scripted
      entities is built once and kept up to date.
- [x] The API a script gets: entity and component access, input, transform and the
      log. **Still missing:** timers, signals, entity handles that can be passed to
      another script, resource access and physics queries.
- [x] Errors that name the script, the line and the entity.

### E2 — Scene architecture

- [x] A prefab: a subtree that is stored once and instanced many times.
  (`vela-scene::prefab` - collect, append, tested)
- [x] A scene instance: another scene referenced from this one.
  (`vela-scene::instances` - expanded by the runtime at play time, tested)
- [ ] Nested scenes and a runtime scene manager with transitions.
  (nested scenes merge at play time and the runtime switches scenes;
  no transitions yet)
- [x] A compact binary scene format for large scenes, with the JSON format still
      readable and still the source of truth for small scenes.
      (a `.velab` container: tagged binary over the scene's JSON value with a
      string table - `Scene::save`/`load` by extension and magic; JSON stays
      the streaming path)
- [x] Streaming: a scene can be loaded in parts instead of in one blocking parse.
      (`BackgroundSceneLoad`: a worker parses and the entities drain into a
      display scene; Scene::load_streaming exposes the callback directly)

### E3 — Resource system

- [ ] A handle table with stable identifiers and generations.
- [ ] One cache, shared by the editor and the runtime, keyed by the asset identifier
      that already exists in `vela-assets`.
- [ ] Asynchronous loading with a completion queue the main loop drains.
  (`AsyncLoader<T>` in vela-assets; the editor's main loop is not wired yet)
- [x] Dependency tracking that actually triggers a re-import.
  (a changed dependency propagates to its importers in `FileSystemCache::diff`)
- [ ] Unloading when the last user goes away, with the GPU memory actually released.
- [x] An import version that is compared, so a change of importer re-imports.
  (`import_status`, reported by `inspect-project` and the editor scan)
- [x] Per-asset import settings instead of an empty map.
  (`ImportSettings` in the sidecar params, `vela import --param`)
- [x] Validation that actually decodes the file, so a broken PNG is reported.
      (imports decode textures, check the KTX2 identifier, parse glTF JSON)

### E4 — Physics

The crate `vela-physics` exists since 2026-12-04. The old "solver" was gravity and a
floor that was always at the same height; it is gone.

- [x] A fixed timestep with an accumulator. The world runs on a sixtieth of a second
      and the number of steps depends on the length of the frame, not on the frame
      rate. `PhysicsWorld::advance`.
- [x] Collision shapes that are used: box, sphere, capsule. The shapes of the scene
      are reused, so a body and a `PhysicsComponent` always mean the same thing.
- [x] Layers and masks. Two bodies have to accept each other in both directions.
- [x] Triggers that raise events. `EventKind::TriggerEnter` and `TriggerExit`.
- [x] Raycasts as engine APIs, not editor-only helpers. `PhysicsWorld::raycast`,
      `PhysicsWorld::overlaps`.
- [x] A broad phase in a uniform grid, so that the forest with a hundred thousand
      meshes does not cost a hundred thousand tests.
- [x] Impulse solver with friction, restitution and a threshold under which a
      landing does not bounce.
- [x] Bodies that stand still fall asleep, and a body that is hit hard enough wakes
      them up.
- [x] The runtime builds the world from the scene and writes the bodies back into
      it. A scene that declares no floor gets one at the old height, so the old
      behaviour keeps working.
- [x] Interpolation between the two states of the fixed timestep.
      (vela-physics records the previous state per step and exposes
      interpolated_transform; the render-side use is pending a GPU session)
- [x] Shape casts, not only raycasts.
      (PhysicsWorld::sphere_cast: exact for sphere cores, conservative
      advancement for boxes)
- [x] Joints and constraints.
      (vela-physics::joint, used by the ragdolls)
- [ ] Debug drawing of the shapes, the contacts and the velocities in the editor.
- [x] The editor's Play mode drives the same world as the runtime. `ScenePhysics`
  in `crates/vela-physics/src/scene_bridge.rs` builds the world from the scene,
  steps it and writes the moving transforms back; the runtime and the editor's
  Play mode both use it, and the editor throws it away when Play ends or the
  scene is replaced.
- [x] The terrain collision and the first-person controller keep working.
      (runtime tests: terrain grounding samples the slope under the
      player, a character stays grounded on a sloped terrain surface;
      vela-scene character tests cover slopes, flat ground and water) The
      first-person controller has its own heightmap collision and has not been
      touched; whether it should become a body of the world is still open.

### E5 — Audio

- [x] A mixer with buses, master volume and per-bus volume.
      (vela-audio: per-bus gain, a voice's bus)
- [ ] Sound effects and music, with a decoder for WAV and OGG.
      (WAV is decoded, mixed and played through cpal with spatial
      gain/pan; OGG needs a decoder dependency - a user decision)
- [x] 2D and 3D playback, with distance attenuation and a listener.
      (vela-audio: spatial gain/pan against the camera listener)
- [ ] The `AudioSource` component drives it, and the editor can set it up.
      (the runtime resolves AudioSource entities and registers their
      decoded clips; the editor's setup is unverified this session)
- [x] Scripting access to the audio system.
      (ela.play_sound)

### E6 — Import, export and packaging

- [ ] Decoders for OBJ, KTX2, HDR and the audio formats.
      (OBJ, KTX2, HDR and WAV decode; OGG does not)
- [x] Exporters for glTF, meshes and textures.
      (Wavefront OBJ and glTF 2.0 are written: `write_obj`, `write_gltf`;
      textures re-encode through `vela export-texture`)
- [x] `cubes build` that writes a `builds/` folder with the runtime, the assets and
      the configuration, so a game can be shipped.
      (as `vela export`: validates the project, copies its files and the
      runtime binary to an output outside the project)
- [x] The runtime must not need the editor crates.
      (vela-runtime depends on neither vela-editor nor its modules; it
      links egui for its HUD overlay)

### E7 — Animation

- [x] Skeletal skinning, with joints and weights in the vertex format.
      (skin_mesh skins the snapshot)
- [ ] Imported model animations.
      (skeletal clips import onto skeletons; object/node TRS channels now
      import as Animation clips and are attached on import - playback
      through the editor/runtime is unverified without a GPU session)
- [x] Blending between clips and an animation state machine.
      (AnimationStateMachine, lend_poses)
- [x] Events on the timeline, and root motion.
      (AnimationEvent, oot_motion_enabled/oot_motion on the skeleton)

### E8 — Threading

- [x] A job system with a worker pool, decided by measurement.
      (AsyncLoader<T>: bounded workers and a drained completion queue)
- [ ] Background importing and resource loading.
- [ ] A readback worker for the timestamp queries, so the main loop does not block.
- [x] No shared mutable state without a reason.
      (audited: every Mutex/atomic is a cross-thread bridge, a
      cancellation flag or an interior-mutability cache; no static mut,
      lazy_static or thread_local anywhere)

### E9 — Editor

- [x] The hierarchy stops rebuilding a 113,703-entry index every frame.
- [x] Undo and redo stop cloning the whole scene per step. The records are shared
      until they are written to, so a copy of the forest scene went from 193 ms to
      15.6 ms and a history of 64 copies from 988 ms and 4218 MiB to 624 MiB.
- [x] The asset browser shows real thumbnails.
      (ui.rs decodes and caches egui thumbnails through the shared
      texture decoder, so KTX2 and HDR preview too)
- [ ] A 2D workspace and a script workspace, next to the 3D one.
- [ ] The debugger shows the runtime logs, the stack traces and the live variables.
- [ ] The viewport gets an orthographic mode, snapping, and a local/world toggle.
      (translation/rotation snapping exists)

### E10 — The cost of a frame

The work that is proportional to the size of the scene is the thing that makes the
editor and the runtime feel slow on a big scene. It is tracked here because it cuts
across the other steps.

- [x] The hierarchy index is built once and kept until the hierarchy changes.
- [x] The script dispatch visits only the entities that carry a script component.
- [x] The cull cache holds the world-space bounds and is rebuilt only for the
      entities that changed. A child moves with its parent, so the index of the
      hierarchy gives everything below a changed entity.
- [x] The camera and the light of the scene are resolved once and only again when
      an entity that has one of them is written to.
- [x] The renderer writes the instance buffer only when its bytes change.
- [x] A copy of the scene shares the records until they are written to.
- [x] The editor tests every cull candidate against the camera on every frame. The
      frustum test itself is 225 µs for 113,700 candidates; the way around it is a
      spatial index, which the runtime already has and the editor does not.
      **Done.** `apps/vela-editor/src/cull.rs` holds a 32 m grid over the bounds of
      the meshes. The reach follows the zoom, the selected entities are always drawn,
      and the wide meshes — the ground of the forest — are drawn from everywhere.
      Measured on the forest: the search costs **0.146 ms** against **0.930 ms** for
      the walk over the whole list, a **6.4×** saving, and it examines 39,073 of the
      113,700 bounds instead of all of them.

## 3. Rules for this workstream

1. **The engine must not become dependent on any single showcase project.**
   (The asset-store forest that once served as the integration test was
   removed 2026-12-15; Emerald Horizons is the original showcase now.)
   Every feature is first proved on a small scene.
2. **Nothing is claimed before it is tested.** A compile is not a feature.
3. **The formats stay compatible.** `project.vela.json`, `*.velascene` and `vela://`
   keep working. New fields are optional or defaulted.
4. **Every fixed bug gets a regression test.**
5. **The two workstreams advance together.** A cycle that only touches graphics or
   only touches the engine is an incomplete cycle.
