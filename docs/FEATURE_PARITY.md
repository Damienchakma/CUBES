# Godot feature parity matrix

Status: **Not started / In progress / Implemented / Tested / Verified**.
See `RECONSTRUCTION_FEATURE_MATRIX.md` for the older detailed evidence table.

| Area | CUBES | Godot reference | Status |
|---|---|---|---|
| Editor shell/docks/palette/shortcuts | fixed docks, palette, command registry | editor dock manager, command palette | Verified |
| Scene tree/hierarchy/reparent | multi-select, rename, reparent, lock | scene tree editor | Verified |
| Inspector/typed properties | descriptor get/set/default/validate, revert | editor inspector | Verified |
| FileSystem/import | UID cache, `.import`, dependencies, folder tree | EditorFileSystem | Tested |
| Viewport/gizmos/navigation | orbit/pan/fly, gizmos, world overlay | spatial editor | Verified |
| Output/profiler | filters, search, CPU timing | editor log/debugger | Tested |
| Animation player/timeline/keyframes | clip model, tracks, keyframes, three interpolations, sampler and player; timeline and script tabs in the editor | AnimationPlayer | Verified |
| Skeleton/rigging | none | Skeleton3D | Not started |
| Real physics | toy integrator + shared character controller with terrain collision, buoyancy and swimming | RigidBody/CharacterBody | In progress |
| Script editor/diagnostics/debugger | Lua runtime, editor tab with diagnostics from `vela-scripting::diagnose`, no debugger | GDScript editor | In progress |
| Navigation mesh/terrain tools | none | NavigationRegion3D | Not started |
| Particles | none | GPUParticles3D | Not started |
| Export presets/packaging | none | EditorExportPlatform | Not started |
| HDR/post | bloom+ACES in runtime, sRGB output encoding | rendering server | Verified |
| Water | depth-baked surface, fresnel, six travelling waves, GGX sun, environment reflection with a forest canopy, transparency, foam, shadows, shoreline discard | WaterBody/ShaderMaterial | Verified |
| Ray tracing | capability reporting only | raytracing in Godot 4.3+ | Not implemented |
| GPU timing | hardware timestamp queries for the scene and the shadow pass | profiler GPU timings | Verified |
| Foliage wind | a global wind that bends the grass and the trees in the vertex shader, with the shadow pass following it; the strength is a project setting | Wind, Environment | Verified |
| Time of day and a physical sky | none; the sky colours are authored per scene | DirectionalLight3D, sky shader | Not started |

The intent is original Rust implementations with equivalent workflows, not a Godot clone.
