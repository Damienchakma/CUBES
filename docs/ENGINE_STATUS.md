# Engine status

The engine side of CUBES. The rendering side has `RENDERING_STATUS.md`.

Status labels: **Implemented** / **Compiled** / **Unit-tested** / **Integration-tested** /
**Runtime-tested** / **Visually verified** / **Not implemented**.

## 0. The audit of 2026-12-03

Everything below was read in the source, with file and line evidence. It is the
baseline this document is measured against.

### 0.1 The scene and the entities

| Area | Status | Evidence |
|---|---|---|
| Entity storage | Implemented, but a plain map | `vela-scene/src/scene.rs:24-34` — `BTreeMap<EntityId, EntityRecord>`; every component access is a map lookup |
| Component model | Implemented, closed | `vela-scene/src/components.rs:61-72` — one fat `Component` enum with ten variants; adding a type is a breaking change |
| Creation and destruction | Implemented | `scene.rs:192-240`; identifiers are monotonic and never reused, so references stay valid |
| Hierarchy | Implemented, good | `scene.rs:289-377` — reparenting with cycle rejection, `reparent_many` is atomic |
| The `vela-ecs` crate | **Implemented but unused** | `vela-ecs/src/lib.rs:49-53,150-169` — generational handles, `despawn` bumps a generation; **no crate depends on it** |
| Prefabs | **Not implemented** | no prefab type exists; `AssetKind` is Texture/Model/Audio/Scene/Script |
| Scene instances, nested scenes | **Not implemented** | `vela-runtime/src/main.rs:318-322` loads exactly one scene |
| Scene transitions | **Not implemented** | no `load_scene`, no transition |
| `.velascene` format | Implemented, JSON | `scene.rs:404-422`; schema version 1; the forest scene is **127,901,258 bytes** for 113,703 entities, parsed in one `serde_json::from_slice` |

### 0.2 Resources

| Area | Status | Evidence |
|---|---|---|
| Asset identifier | Implemented, editor only | `vela-assets/src/filesystem.rs:24-46` — `AssetUid` is a SHA-256 of the project-relative path |
| Runtime resource cache | **Not implemented** | `vela-renderer/src/renderer.rs:66-83` — resources are keyed by plain `String` path |
| Asynchronous loading | **Not implemented** | `vela-assets` has no `async fn`, no thread and no channel; its doc comment at `vela-assets/src/lib.rs:1` claims otherwise |
| Dependency tracking | Partial | `vela-assets/src/filesystem.rs:345-373` scans dependencies; **nothing consumes the result** — `dependency_changed` is computed and dropped |
| Unloading | **Not implemented** | `renderer.rs:1157,1245,1256` are refusal limits, not an unload path |
| Versioning | Partial | `importer_version` is written at `vela-assets/src/lib.rs:147` and never compared |
| Import settings | **Not implemented** | `vela-assets/src/lib.rs:154` — an empty map |
| Validation | **Not implemented** | `vela-assets/src/lib.rs:71-96` checks the file extension and the bytes, never decodes |
| Hot reload | **Not implemented** | no file watcher dependency; a manual rescan button only |
| What "import" does | Copy | `vela-assets/src/lib.rs:99-127` copies the file; no conversion to an engine format |

### 0.3 The work that costs a frame

| Location | What | When |
|---|---|---|
| `apps/vela-editor/src/ui.rs:422` | rebuilds a 113,703-entry child index | **every frame** |
| `apps/vela-editor/src/ui.rs:567` | the same rebuild again | every click |
| `apps/vela-editor/src/app.rs:1120` | walks every cull candidate, with a recursive `world_transform` and a full material clone per candidate | **every frame** |
| `apps/vela-editor/src/app.rs:1071` | rebuilds the cull cache | when the entity count changes — the key ignores transforms, so the bounds go stale after a move |
| `apps/vela-runtime/src/main.rs:1138-1145` | **113,703 Lua calls every frame** when any script defines `on_update` | **every frame** |
| `crates/vela-renderer/src/renderer.rs:1717-1719` | uploads the whole visible instance set, **twice** (scene pass and shadow pass) | **every frame** |
| `crates/vela-renderer/src/renderer.rs:1445` | hashes a nine-field material struct per visible instance | every frame |
| `apps/vela-editor/src/state.rs:1099-1105` | undo checkpoint clones the **whole scene** | every edit, 64 deep |

### 0.4 Physics

> **This section is the audit of 2026-12-03 and is kept as it was.** The physics was
> written after it; see §2 for what changed.

| Area | Status | Evidence |
|---|---|---|
| Component | Implemented, inert | `vela-scene/src/components.rs:337-377`; `mass` is never read, `is_trigger` is never simulated |
| The simulation | **Not implemented** | `vela-runtime/src/main.rs:1147-1170` — gravity, then a clamp against a floor at `y = -1`; only the vertical half extent is used |
| Character controller | Implemented, kinematic | `vela-scene/src/character.rs:194-355` — real acceleration, friction, jump buffer, coyote time, ground snapping, step-up, buoyancy; the ground is a heightmap, not a collider |
| Collision shapes | Declared only | `components.rs:371-377` — Box, Sphere, Capsule are never used for resolution |
| Layers and masks | **Not implemented** | — |
| Triggers | **Not implemented** | the flag exists, the events do not |
| Raycasts | Editor only | `apps/vela-editor/src/state.rs:1280-1345` — analytic ray against visual bounds, not a physics query |
| Joints | **Not implemented** | — |
| Fixed timestep | **Not implemented** | `main.rs:754-756` uses the wall clock; the character controller clamps the delta instead |
| Interpolation | **Not implemented** | — |
| Debug drawing | **Not implemented** | only the selection outline |

### 0.5 Animation

| Area | Status | Evidence |
|---|---|---|
| Clips, tracks, keyframes | Implemented | `vela-scene/src/animation.rs:100-215` |
| What can be animated | Transform only | `animation.rs:19-26` — Position, Rotation, Scale |
| Interpolation | Implemented | `animation.rs:54-62` — Step, Linear, Smooth; no curves |
| Loop modes | Implemented | `animation.rs:77-85` |
| The editor timeline | Implemented, shallow | `apps/vela-editor/src/ui.rs:2136-2379` — clips, playhead, ruler, keyframe markers, add and delete; no dragging, no curve display |
| Skeletal skinning | **Not implemented** | `vela-renderer/src/gltf.rs:79` — "Skins, morph targets and animations are still not imported"; the vertex has no joints |
| Blending | **Not implemented** | `AnimationComponent.active` is an index, so exactly one clip plays |
| State machines, events, root motion | **Not implemented** | — |

### 0.6 Audio

**Implemented 2026-12-15 (runtime + editor Play); not yet listened to.**
`crates/vela-audio` decodes WAV (PCM 8/16/32, float32), mixes stereo voices
in `Mixer`, applies spatial gain/pan from the camera listener, and outputs
through cpal with a silent fallback when no device exists. The runtime
resolves every `AudioSource` at cache build and syncs voices per frame;
editor Play mode binds the same engine in `set_play_mode` and syncs in
`step_play_physics`. Unit tests cover decode, resampling, mixing, looping,
clamping, spatial gains and editor bind/drop lifecycle (with a silent WAV).
Still missing: mp3/ogg decoding, streaming playback, buses/mixer UI, and
the `.import` sidecar claim noted in the original audit below.

### 0.7 Scripting

| Area | Status | Evidence |
|---|---|---|
| Implementation | Implemented | `vela-scripting/src/lib.rs:3` — mlua 0.12.3, Lua 5.4, vendored C |
| The API a script gets | **Almost nothing** | `vela-scripting/src/lib.rs:31-55` — `execute`, `has_function`, `call_start`, `call_update(entity_id, delta)`; no entity, component, input, physics, timer, signal or resource access |
| Isolation | **Not implemented** | `apps/vela-runtime/src/main.rs:1729-1758` loads every `.lua` into one global state, so two scripts that both define `on_update` silently overwrite each other |
| `ScriptComponent` | **Not implemented** | the component exists at `components.rs:379-384` and the runtime never reads it |
| The sandbox | **Weak** | `StdLib::ALL_SAFE` excludes only `debug` and `ffi`; the full `io` and `os` libraries are loaded, so `os.execute` and `io.open` are callable from a gameplay script |

### 0.8 Input

The most complete subsystem in the engine.

| Area | Status | Evidence |
|---|---|---|
| Actions, bindings, maps | Implemented | `vela-input/src/lib.rs:271-431` |
| Rebinding with conflict detection | Implemented | `vela-input/src/lib.rs:547-631`; the editor has a capture UI at `apps/vela-editor/src/state.rs:643-681` |
| Dead zones | Partial | radial, but only for gamepad axes (`vela-input/src/lib.rs:927-935`); `action_delta` applies none |
| Gamepads | Implemented, runtime only | `apps/vela-runtime/src/main.rs:1599-1654` (gilrs); the editor has no gamepad path |
| Input contexts | **Not implemented** | one global state and one global map |
| The editor play mode | Bypasses the map | `apps/vela-editor/src/app.rs:1321-1331` reads raw egui keys |

### 0.9 Import and export

| Format | Status |
|---|---|
| glTF 2.0 / GLB | Implemented — `vela-renderer/src/gltf.rs:80-120`, PBR maps included |
| PNG / JPEG / WEBP | Implemented — `vela-renderer/src/renderer.rs:1308` |
| OBJ, FBX | **Not implemented** — classified at `vela-assets/src/filesystem.rs:332`, no parser |
| KTX2 | **Not implemented** — classified, no decoder, and the renderer only accepts decoded RGBA8 |
| HDR | **Not implemented** — `HDR_FORMAT` is an internal render target, not a file format |
| WAV, OGG, MP3, FLAC | **Not implemented** — classified, no decoder, no subsystem |
| Exporters | **None at all** |
| Packaging | **Missing** — `vela-core/src/project.rs:316-318` creates `builds/` and nothing ever writes into it |
| The CLI | Three subcommands — `vela-cli/src/main.rs:22-38`: `hardware`, `new-project`, `inspect-project`. No `run`, `build`, `export`, `import` or `pack` |

### 0.10 The editor

| Subsystem | Status | Gap |
|---|---|---|
| Viewport | Implemented | 3D only; gizmos are real (`ui.rs:2712-2760`); no orthographic mode, no snapping, no local/world toggle |
| Hierarchy | Implemented, good | drag-drop reparent, rename, visibility, lock, search; rebuilds the whole index every frame |
| Inspector | Implemented | typed property registry at `apps/vela-editor/src/properties.rs:15-77`; no signals, no custom widgets |
| Asset browser | Implemented, icons only | `ui.rs:1678-1839`; four generic icons, no thumbnails, no preview, no drag and drop |
| Animation editor | Implemented, shallow | `ui.rs:2136-2379` |
| Debugger | An error list | `ui.rs:1923-2049`; no breakpoints, no watches, no stack traces |
| 2D / 3D / Script workspaces | **Not implemented** | the script editor is a dock tab |
| Undo / redo | Implemented, expensive | `state.rs:485-486` — `Vec<Scene>`, a deep clone of the whole scene per step, 64 deep |
| Command palette | Implemented, good | 60 commands, `apps/vela-editor/src/commands.rs:12-60` |
| Docking | Fixed panels | egui `Panel` calls; resizable and persisted, not floatable or detachable |

### 0.11 Threading

**Effectively single-threaded.** The only `thread::spawn` in the workspace is the MCP
client (`vela-mcp/src/client.rs:71`). No job system, no worker pool, no asynchronous
asset loading, no physics thread. The frame pacing sleeps on the main thread
(`apps/vela-runtime/src/main.rs:545-561`) and the device is created with
`pollster::block_on`.

## 1. The five deficiencies that matter most

1. **No scene or resource runtime architecture.** 128 MB JSON, no prefabs, no
   instancing, no nested scenes, no runtime asset cache, and the one crate with the
   right design (`vela-ecs`) is orphaned.
2. **No real physics.** `PhysicsComponent` declares a world that does not exist.
3. **No scripting engine API, and a sandbox that leaks `os.execute`.**
4. **No import, export or packaging pipeline.** A game cannot be shipped.
5. **Single-threaded, with per-frame work proportional to the whole scene** — and no
   audio subsystem at all.

## 2. What has changed since the audit

| Change | Status | Evidence |
|---|---|---|
| The editor stops drawing when the graphics device is lost | Implemented, unit-tested | `vela-renderer/src/backend.rs` — the device-lost callback and the uncaptured-error handler; the editor shows it in the status bar |
| The editor draws at the frame rate of the project | Implemented | `apps/vela-editor/src/app.rs` — `frame_interval`; the event loop waits for the next frame |
| The culling uses a unit direction | Implemented, unit-tested | `vela-renderer/src/culling.rs` — six tests, including one that the answer does not depend on the length of the direction |
| **Every script runs in its own Lua state** | Implemented, unit-tested | `vela-scripting/src/lib.rs` — `ScriptInstance`; a script can no longer overwrite the globals of another one |
| **The sandbox cannot reach the operating system** | Implemented, unit-tested | the `io` and `os` libraries are never loaded, `dofile`/`load`/`loadfile`/`print` are removed; six tests try to run a program, open a file, load a string and load a module |
| **A runaway script is stopped** | Implemented, unit-tested | an instruction budget of 250,000 per call and a memory budget of 32 MiB; the hook that enforces it is tested with an endless loop |
| **The scripts have an API** | Implemented, unit-tested | `vela.get`, `vela.set`, `vela.transform`, `vela.set_transform`, `vela.move`, `vela.input`, `vela.log`; the names and the shapes of the components are the ones of the scene file |
| **The script component is honoured** | Implemented, unit-tested | `vela-scripting/src/scene_bridge.rs` — `SceneScripts::bind` finds the entities that carry a script component; the runtime calls only those |
| **The per-frame dispatch no longer walks the whole scene** | Implemented, unit-tested | the old code made 113,703 Lua calls every frame; it now visits only the bound entities, and none when no entity asks for a script |
| **A script can change its entity** | Implemented, unit-tested | the bridge writes the changes back into the scene through the same names and shapes the scene file uses |
| **The hierarchy of the scene is not walked every frame** | Implemented, unit-tested | `apps/vela-editor/src/hierarchy.rs` — the child index is built once and kept until the hierarchy changes; the scene carries a revision and an identity for that |
| **`--benchmark-hidden` hides the window** | Implemented, unit-tested | the flag was parsed and thrown away; `window_visibility` now reaches `WindowAttributes::with_visible` |
| **A copy of the scene does not copy the records** | Implemented, unit-tested | `crates/vela-scene/src/scene.rs` — the entities are held behind `Arc` and copied only when they are written to; the file format is unchanged (`serde`'s `rc` feature writes an `Arc` as the record itself); measured on the forest scene: a copy went from 193 ms to 15.6 ms, a history of 64 copies from 988 ms and 4218 MiB to 624 MiB, and a write after 64 copies from a full copy to 25.2 µs |
| **The scene says which entities changed** | Implemented, unit-tested | `Scene::changed_entities` and `Scene::take_changed_entities`; the list is emptied when it is read, and it never grows past 8192 entries: when it is full the tools are told to look at every entity instead |
| **The cull cache is only rebuilt for the entities that changed** | Implemented, unit-tested | `apps/vela-editor/src/app.rs` — `CullCache` holds the bounds in a list with a table that says where the bounds of an entity are, so one changed entity costs one lookup; a child moves with its parent, so the index of the hierarchy gives everything below a changed entity |
| **The camera and the light of the scene are not looked for every frame** | Implemented, unit-tested | the walk of 113,703 entities took 923 µs; it only happens again when an entity that has a camera or a light was written to |
| **The renderer only writes the instance buffer when its bytes change** | Implemented, unit-tested | `UploadState` and `hash_bytes` in `crates/vela-renderer/src/renderer.rs`; the buffer was written twice per frame, once for the scene pass and once for the shadow pass |
| **The physics is a real solver** | Implemented, unit-tested | `crates/vela-physics` — a fixed timestep with an accumulator, box, sphere and capsule shapes, layers and masks, triggers with events, raycasts, a broad phase in a uniform grid, an impulse solver with friction and restitution, and sleeping bodies; 18 tests |
| **The runtime runs the solver and writes the bodies back into the scene** | Implemented, unit-tested | `apps/vela-runtime/src/main.rs` — `build_physics_world` and `update_physics`; the old floor at `y = -1` is only used when the scene declares no body that stands still |
| **The editor does not test every mesh against the camera** | Implemented, unit-tested | `apps/vela-editor/src/cull.rs` — a 32 m grid over the bounds of the meshes; the reach follows the zoom, the selected entities are always drawn and the wide meshes — the ground of the forest — are drawn from everywhere; measured on the forest: 0.146 ms for the search against 0.930 ms for the walk over the whole list, 6.4× faster, and 39,073 of the 113,700 bounds are examined instead of all of them |
| **The emissive colour of a material reaches the shader in full** | Implemented, unit-tested, GPU-verified | `RenderInstance.emissive_color: [f32; 3]` and instance attribute 14; the old form carried only `material.emissive[0]`, so the editor's emissive picker was wrong for green and blue; the glTF-style map term (`emissive_factor.rgb * emissive_map.rgb`) is unchanged |
| **The editor's Play mode drives the same physics world as the runtime** | Implemented, unit-tested | `crates/vela-physics/src/scene_bridge.rs` — `ScenePhysics` builds the world from the scene, steps it and writes the moving transforms back through the change tracking of the scene; the runtime steps the same bridge, and the editor builds it when Play starts, steps it while Playing and throws it away when Play ends or the scene is replaced; 6 bridge tests, 4 editor tests |

## 3. What is still missing

The five deficiencies of §1 stand, with one part of each addressed:

1. **No scene or resource runtime architecture.** The 128 MB JSON, the missing
   prefabs and the missing resource cache are untouched. The hierarchy index is a
   step towards it, not the architecture itself.
2. **No real physics.** Addressed. The crate `vela-physics` simulates the bodies
   that carry a physics component, and the runtime drives it. What is still
   missing: the joints, the shape casts, the interpolation between the two states
   of the fixed timestep, the debug drawing and the editor's Play mode using the
   same world as the runtime.
3. **The scripting API exists and the sandbox holds.** What is missing is the
   rest of the surface: timers, signals, entity and component handles that can
   be passed around, resource access and physics queries.
4. **No import, export or packaging.** Untouched.
5. **Single-threaded, with per-frame work proportional to the whole scene.**
   All five known hot spots are fixed: the hierarchy walk, the script dispatch, the
   culling, the instance upload and the editor's own cull walk. The editor now
   looks at the cells of a grid around the camera instead of at the whole scene —
   0.146 ms for 113,700 meshes instead of 0.930 ms. What is left is the work that
   no longer scales with the scene: the remaining per-frame cost is the number of
   meshes that are actually on screen, and that is the size of the picture.

