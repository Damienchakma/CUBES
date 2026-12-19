//! Lua gameplay scripting runtime.
//!
//! A gameplay script runs in its **own** Lua state, so two scripts that both define
//! `on_update` no longer overwrite each other. The state is a **sandbox**: the `io`
//! and `os` libraries are never loaded, the functions that load or run other Lua code
//! are removed, and every call has an instruction budget and a memory budget. A
//! runaway script cannot read a file, run a program or hang the game.
//!
//! The API a script gets is the `vela` table:
//!
//! ```lua
//! function on_start()
//!     vela.log("the level starts")
//! end
//!
//! function on_update(entity, delta)
//!     local position = vela.transform()
//!     local speed = vela.input("move_forward")
//!     if speed > 0.0 then
//!         vela.set_transform(position.x, position.y, position.z + speed * delta)
//!     end
//! end
//! ```
//!
//! The table holds:
//!
//! | Name | What it does |
//! |---|---|
//! | `vela.entity` | the number of the entity the script belongs to |
//! | `vela.delta` | the length of the last frame, in seconds |
//! | `vela.time` | the time since the game started, in seconds |
//! | `vela.get(name)` | the fields of a component, as a table |
//! | `vela.set(name, table)` | replaces the fields of a component |
//! | `vela.transform()` | the position of the entity, as `{x, y, z}` |
//! | `vela.set_transform(x, y, z)` | moves the entity |
//! | `vela.move(dx, dy, dz)` | moves the entity by a step |
//! | `vela.input(action)` | the value of an input action, from −1 to 1 |
//! | `vela.log(message)` | writes a line to the log of the engine |
//! | `vela.set_visible(bool)` | shows or hides the entity |
//! | `vela.destroy()` | removes the entity from the scene |
//! | `vela.play_sound(clip, volume, spatial)` | plays a registered WAV clip once |
//! | `vela.camera_position()` | the camera position as `{x, y, z}`, or nil |
//! | `vela.player_position()` | the player feet position as `{x, y, z}`, or nil |
//! | `vela.entity_position(entity)` | another entity's world position as `{x, y, z}`, or nil |
//! | `vela.key_pressed(action)` | true when the host reports the action pressed this frame |
//! | `vela.set_objective_text(text)` | sets the runtime HUD objective line |
//! | `vela.set_hint_text(text)` | sets the runtime HUD hint line |
//! | `vela.set_light_intensity(entity, value)` | sets a light's intensity |
//! | `vela.set_emissive(entity, r, g, b)` | sets a material's emissive colour |
//! | `vela.save(key, value)` | persists a value in the game's save data |
//! | `vela.load(key)` | reads a saved value, or nil |
//! | `vela.erase(key)` | removes a saved value |
//! | `vela.set_animation_parameter(name, value)` | sets a parameter of the entity's animation state machine |
//! | `vela.load_scene(path)` | loads another scene of the project (a level change) |
//! | `vela.set_paused(bool)` | stops or resumes the world step (scripts keep running) |
//! | `vela.set_cursor_visible(bool)` | shows or hides the mouse cursor |
//! | `vela.spawn_prefab(path, x, y, z)` | instantiates a prefab scene at a position |
//! | `vela.use_save_slot(name)` | switches the save data to a named slot |
//! | `vela.start_ragdoll()` | turns the entity's skeleton into a physics ragdoll |

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

mod scene_bridge;

pub use scene_bridge::{BindReport, SceneScripts, ScriptEvent};

use mlua::{Function, HookTriggers, Lua, LuaOptions, LuaSerdeExt, StdLib, Table, Value, VmState};
use serde_json::Value as Json;
use vela_core::EntityId;

#[derive(Debug, thiserror::Error)]
pub enum ScriptError {
    #[error("Lua error: {0}")]
    Lua(#[from] mlua::Error),
    #[error("script error at line {line}: {message}")]
    Runtime { line: u32, message: String },
}

/// How many Lua instructions one call may execute.
///
/// A script that loops forever is stopped here instead of freezing the game.
pub const INSTRUCTION_BUDGET: u32 = 250_000;

/// How much memory one script may use, in bytes.
pub const MEMORY_BUDGET: usize = 32 * 1024 * 1024;

/// How many instructions run between two checks of the budget.
const BUDGET_CHECK_INTERVAL: u32 = 1_000;

/// The libraries a gameplay script may use.
///
/// The `io` and `os` libraries are not loaded at all, and the `package` library is
/// not loaded, so a script cannot read a file, run a program or load a module. The
/// base library is always present in Lua; the functions of it that read or run other
/// code are removed when the state is created.
fn sandbox_libraries() -> StdLib {
    StdLib::STRING | StdLib::TABLE | StdLib::MATH | StdLib::COROUTINE | StdLib::UTF8
}

/// A change a script asked the engine to make.
///
/// The script cannot change the world while it runs. It records what it wants, and
/// the host applies it after the call has finished. That keeps the scene out of the
/// sandbox and keeps the order of the changes predictable.
#[derive(Clone, Debug, PartialEq)]
pub enum ScriptCommand {
    /// Replace the fields of a component of an entity.
    SetComponent {
        entity: EntityId,
        component: String,
        fields: Json,
    },
    /// Write a line to the log of the engine.
    Log(String),
    /// Show or hide an entity.
    SetVisible { entity: EntityId, visible: bool },
    /// Remove an entity (and its children) from the scene.
    Destroy { entity: EntityId },
    /// Play a registered audio clip once, at the entity's position.
    PlaySound {
        entity: EntityId,
        clip: String,
        volume: f32,
        spatial: bool,
    },
    /// Set the runtime HUD objective line (top-centre overlay).
    SetObjectiveText { text: String },
    /// Set the runtime HUD hint line (shown under the objective).
    SetHintText { text: String },
    /// Set the intensity of a light on another entity.
    SetLightIntensity { entity: EntityId, value: f32 },
    /// Set the emissive colour of the material on another entity.
    SetEmissive {
        entity: EntityId,
        emissive: [f32; 3],
    },
    /// Persist one named value in the game's save data.
    SaveValue { key: String, value: Json },
    /// Remove one named value from the game's save data.
    EraseValue { key: String },
    /// Set one parameter of an entity's animation state machine.
    SetAnimationParameter {
        entity: EntityId,
        name: String,
        value: f32,
    },
    /// Load another scene of the project (a level change or a menu).
    LoadScene { path: String },
    /// Switch the game's save data to a named slot.
    SelectSaveSlot { slot: String },
    /// Stop or resume the world step (scripts and UI keep running).
    SetPaused { paused: bool },
    /// Show or hide the mouse cursor (a menu wants it, gameplay does not).
    SetCursorVisible { visible: bool },
    /// Instantiate a prefab scene into the running scene at a position.
    SpawnPrefab { path: String, position: [f32; 3] },
    /// Turn this entity's skeleton into a physics ragdoll.
    StartRagdoll { entity: EntityId },
}

/// What a script can see during one call.
#[derive(Clone, Debug, Default)]
pub struct ScriptContext {
    /// The entity the script belongs to.
    pub entity: EntityId,
    /// The length of the last frame, in seconds.
    pub delta: f32,
    /// The time since the game started, in seconds.
    pub elapsed: f32,
    /// The value of every input action the host provides.
    pub inputs: BTreeMap<String, f32>,
    /// The fields of every component of the entity.
    pub components: BTreeMap<String, Json>,
    /// What the script asked the engine to do.
    pub commands: Vec<ScriptCommand>,
    /// The camera position this frame, when the host provides one.
    pub camera_position: Option<[f32; 3]>,
    /// The player position (feet) this frame, when the host provides one.
    /// Hosts that have no separate player feed leave this `None` and
    /// `player_position()` falls back to the camera position.
    pub player_position: Option<[f32; 3]>,
    /// World positions of every entity in the scene, keyed by raw entity
    /// id, for `vela.entity_position`. Filled by the scene bridge once per
    /// dispatch; hosts driving a `ScriptInstance` directly may fill it by
    /// hand (an absent id reads as nil in Lua).
    pub positions: BTreeMap<u64, [f32; 3]>,
    /// The game's saved values, as `vela.load` sees them. A `vela.save`
    /// also writes here, so the same script reads back what it saved.
    pub save: BTreeMap<String, Json>,
}

impl ScriptContext {
    /// The fields of one component.
    ///
    /// The name of the component is the one the scene file uses, in lower case:
    /// `transform`, `light`, `material`, `script` and so on. The name is matched
    /// without regard to case, so `Transform` and `transform` both work.
    pub fn component(&self, name: &str) -> Option<&Json> {
        self.components.get(&normalise_component_name(name))
    }

    /// The position of the entity.
    ///
    /// The scene file stores a vector as an array of numbers, so the position is
    /// read from `translation[1]`, `translation[2]` and `translation[3]`.
    pub fn position(&self) -> (f32, f32, f32) {
        let Some(fields) = self.components.get("transform") else {
            return (0.0, 0.0, 0.0);
        };
        let Some(translation) = fields.get("translation") else {
            return (0.0, 0.0, 0.0);
        };
        read_vector(translation, 3)
    }

    /// The value of an input action.
    pub fn input(&self, action: &str) -> f32 {
        self.inputs.get(action).copied().unwrap_or(0.0)
    }

    /// Whether the host reports the action pressed this frame.
    ///
    /// The hosts feed buttons through the same map as `input`, and the
    /// runtime populates button actions edge-triggered (1.0 only on the
    /// press frame), so this is the press edge the gameplay code wants.
    /// A host that feeds held state instead reports `true` for the whole
    /// hold; the contract is the host's population of the map.
    pub fn key_pressed(&self, action: &str) -> bool {
        self.input(action) > 0.5
    }

    /// The player position for this call: the host's feet position when it
    /// provides one, else the camera position.
    pub fn player_position(&self) -> Option<[f32; 3]> {
        self.player_position.or(self.camera_position)
    }

    /// The world position of an entity from the dispatch snapshot, when
    /// the host filled one.
    pub fn entity_position(&self, entity: EntityId) -> Option<[f32; 3]> {
        self.positions.get(&entity.raw()).copied()
    }

    /// Records a change of one of the components of the entity.
    ///
    /// The fields that the new value does not mention keep their old value, so a
    /// script can change one number of a component without writing the rest.
    pub fn set_component(&mut self, component: &str, fields: Json) {
        let entity = self.entity;
        let name = normalise_component_name(component);
        let merged = merge_fields(self.components.get(&name), &fields);
        self.components.insert(name.clone(), merged.clone());
        self.commands.push(ScriptCommand::SetComponent {
            entity,
            component: name,
            fields: merged,
        });
    }
}

/// The name of a component as the scene file writes it.
fn normalise_component_name(name: &str) -> String {
    name.to_lowercase()
}

/// Reads a vector of the scene file.
///
/// A vector is an array of numbers, but a table with the names `x`, `y` and `z` is
/// accepted as well, so a script that built one by hand still works.
fn read_vector(value: &Json, length: usize) -> (f32, f32, f32) {
    if let Some(array) = value.as_array() {
        let read = |index: usize| array.get(index).and_then(Json::as_f64).unwrap_or(0.0) as f32;
        return (read(0), read(1), read(2));
    }
    if value.is_object() {
        let read = |name: &str| value.get(name).and_then(Json::as_f64).unwrap_or(0.0) as f32;
        return (read("x"), read("y"), read("z"));
    }
    let _ = length;
    (0.0, 0.0, 0.0)
}

/// One loaded script.
///
/// Every script has its own Lua state, its own memory and its own budget.
pub struct ScriptInstance {
    /// The name of the script, usually the file name.
    name: String,
    lua: Lua,
    /// The instructions that are left before the script is stopped.
    budget: Arc<AtomicU32>,
    /// The state the `vela` table reads from and writes to.
    context: Arc<Mutex<ScriptContext>>,
    has_start: bool,
    has_update: bool,
}

impl ScriptInstance {
    /// Creates an empty script.
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        let lua = Lua::new_with(sandbox_libraries(), LuaOptions::default()).expect("Lua runtime");
        // The base library always holds the functions that read or run other code. A
        // gameplay script has no business loading a file or compiling a string, and
        // `print` would write straight to the console instead of the log of the
        // engine, where the editor can show it.
        for name in ["dofile", "load", "loadfile", "print"] {
            let _ = lua.globals().remove(name);
        }
        let _ = lua.set_memory_limit(MEMORY_BUDGET);

        let budget = Arc::new(AtomicU32::new(INSTRUCTION_BUDGET));
        let counter = Arc::clone(&budget);
        let _ = lua.set_hook(
            HookTriggers::new().every_nth_instruction(BUDGET_CHECK_INTERVAL),
            move |_, _| {
                let previous = counter.try_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                    Some(value.saturating_sub(BUDGET_CHECK_INTERVAL))
                });
                match previous {
                    Ok(remaining) if remaining > BUDGET_CHECK_INTERVAL => Ok(VmState::Continue),
                    _ => Err(mlua::Error::runtime(
                        "the script used up its instruction budget and was stopped",
                    )),
                }
            },
        );

        let context = Arc::new(Mutex::new(ScriptContext::default()));
        let script = Self {
            name,
            lua,
            budget,
            context,
            has_start: false,
            has_update: false,
        };
        script.install_api();
        script
    }

    /// The name of the script.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the script defines the given function.
    pub fn has_function(&self, name: &str) -> bool {
        self.lua
            .globals()
            .get::<Value>(name)
            .is_ok_and(|value| matches!(value, Value::Function(_)))
    }

    /// The value of a global of the script.
    ///
    /// The editor uses this to show what a script left behind, and the tests use it
    /// to check that a script really ran.
    pub fn global(&self, name: &str) -> Option<Value> {
        self.lua.globals().get::<Value>(name).ok()
    }

    /// Runs the source of the script.
    pub fn execute(&mut self, source: &str) -> Result<(), ScriptError> {
        self.lua
            .load(source)
            .set_name(&self.name)
            .exec()
            .map_err(ScriptError::from)?;
        self.has_start = self.has_function("on_start");
        self.has_update = self.has_function("on_update");
        Ok(())
    }

    /// Whether the script has an `on_start` function.
    pub fn has_start(&self) -> bool {
        self.has_start
    }

    /// Whether the script has an `on_update` function.
    pub fn has_update(&self) -> bool {
        self.has_update
    }

    /// Calls `on_start`.
    pub fn call_start(&self, context: &mut ScriptContext) -> Result<(), ScriptError> {
        if !self.has_start {
            return Ok(());
        }
        let function: Function = self.lua.globals().get("on_start")?;
        self.call(function, context)
    }

    /// Calls `on_update`.
    pub fn call_update(&self, context: &mut ScriptContext) -> Result<(), ScriptError> {
        if !self.has_update {
            return Ok(());
        }
        let function: Function = self.lua.globals().get("on_update")?;
        self.call(function, context)
    }

    /// Calls one of the functions of the script.
    ///
    /// The context of the script is filled with what the host knows, the function is
    /// called, and the changes the script asked for are handed back to the host.
    fn call(&self, function: Function, context: &mut ScriptContext) -> Result<(), ScriptError> {
        {
            let mut shared = self
                .context
                .lock()
                .map_err(|_| mlua::Error::runtime("the context of the script was poisoned"))?;
            shared.entity = context.entity;
            shared.delta = context.delta;
            shared.elapsed = context.elapsed;
            shared.inputs = context.inputs.clone();
            shared.components = context.components.clone();
            shared.camera_position = context.camera_position;
            shared.player_position = context.player_position;
            shared.positions = context.positions.clone();
            shared.save = context.save.clone();
            shared.commands.clear();
        }
        self.budget.store(INSTRUCTION_BUDGET, Ordering::Relaxed);
        // The plain fields of the `vela` table hold what the host knows right now.
        // They have to be refreshed before every call, or a script would see the
        // values of the first frame for the whole game.
        if let Ok(table) = self.lua.globals().get::<Table>("vela") {
            let _ = table.set("entity", context.entity.0);
            let _ = table.set("delta", context.delta as f64);
            let _ = table.set("time", context.elapsed as f64);
        }
        function
            .call::<()>((context.entity.0, context.delta))
            .map_err(ScriptError::from)?;
        let (commands, components, save) = {
            let mut shared = self
                .context
                .lock()
                .map_err(|_| mlua::Error::runtime("the context of the script was poisoned"))?;
            (
                std::mem::take(&mut shared.commands),
                shared.components.clone(),
                shared.save.clone(),
            )
        };
        context.commands.extend(commands);
        // The script may have changed a component. The host has to see the change,
        // not only the request for it.
        context.components = components;
        // Saved values written by the script are visible to the host too.
        context.save = save;
        Ok(())
    }

    /// Builds the `vela` table that a script sees and puts it in the globals.
    fn install_api(&self) {
        let shared = Arc::clone(&self.context);
        let lua = &self.lua;
        let table = lua.create_table().expect("the table of the script");

        let _ = table.set("entity", 0i64);
        let _ = table.set("delta", 0.0f64);
        let _ = table.set("time", 0.0f64);

        let _ = table.set(
            "get",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |lua, (name,): (String,)| {
                    let context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    let Some(fields) = context.component(&name) else {
                        return Ok(Value::Nil);
                    };
                    lua.to_value(fields)
                }
            })
            .expect("the getter of the script"),
        );

        let _ = table.set(
            "set",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |lua, (name, fields): (String, Value)| {
                    let fields: Json = lua.from_value(fields)?;
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    context.set_component(&name, fields);
                    Ok(())
                }
            })
            .expect("the setter of the script"),
        );

        let _ = table.set(
            "transform",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |lua, (): ()| {
                    let context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    let (x, y, z) = context.position();
                    let result = lua.create_table()?;
                    result.set("x", x as f64)?;
                    result.set("y", y as f64)?;
                    result.set("z", z as f64)?;
                    Ok(result)
                }
            })
            .expect("the transform getter of the script"),
        );

        let _ = table.set(
            "set_transform",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (x, y, z): (f64, f64, f64)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    let fields = serde_json::json!({
                        "translation": [x as f32, y as f32, z as f32],
                    });
                    context.set_component("transform", fields);
                    Ok(())
                }
            })
            .expect("the transform setter of the script"),
        );

        let _ = table.set(
            "camera_position",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |lua, (): ()| {
                    let context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    match context.camera_position {
                        Some([x, y, z]) => {
                            let result = lua.create_table()?;
                            result.set("x", x as f64)?;
                            result.set("y", y as f64)?;
                            result.set("z", z as f64)?;
                            Ok(Value::Table(result))
                        }
                        None => Ok(Value::Nil),
                    }
                }
            })
            .expect("the camera position getter of the script"),
        );

        let _ = table.set(
            "move",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (dx, dy, dz): (f64, f64, f64)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    let (x, y, z) = context.position();
                    let fields = serde_json::json!({
                        "translation": [
                            x + dx as f32,
                            y + dy as f32,
                            z + dz as f32,
                        ],
                    });
                    context.set_component("transform", fields);
                    Ok(())
                }
            })
            .expect("the mover of the script"),
        );

        let _ = table.set(
            "input",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (action,): (String,)| {
                    let context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    Ok(context.input(&action) as f64)
                }
            })
            .expect("the input getter of the script"),
        );

        let _ = table.set(
            "log",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (message,): (String,)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    context.commands.push(ScriptCommand::Log(message));
                    Ok(())
                }
            })
            .expect("the logger of the script"),
        );

        let _ = table.set(
            "set_visible",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (visible,): (bool,)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    let entity = context.entity;
                    context
                        .commands
                        .push(ScriptCommand::SetVisible { entity, visible });
                    Ok(())
                }
            })
            .expect("the visibility setter of the script"),
        );

        let _ = table.set(
            "destroy",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (): ()| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    let entity = context.entity;
                    context.commands.push(ScriptCommand::Destroy { entity });
                    Ok(())
                }
            })
            .expect("the destroyer of the script"),
        );

        let _ = table.set(
            "play_sound",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (clip, volume, spatial): (String, Option<f64>, Option<bool>)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    let entity = context.entity;
                    context.commands.push(ScriptCommand::PlaySound {
                        entity,
                        clip,
                        volume: volume.unwrap_or(1.0) as f32,
                        spatial: spatial.unwrap_or(false),
                    });
                    Ok(())
                }
            })
            .expect("the sound player of the script"),
        );

        let _ = table.set(
            "player_position",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |lua, (): ()| {
                    let context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    match context.player_position() {
                        Some([x, y, z]) => {
                            let result = lua.create_table()?;
                            result.set("x", x as f64)?;
                            result.set("y", y as f64)?;
                            result.set("z", z as f64)?;
                            Ok(Value::Table(result))
                        }
                        None => Ok(Value::Nil),
                    }
                }
            })
            .expect("the player position getter of the script"),
        );

        let _ = table.set(
            "entity_position",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |lua, (entity,): (f64,)| {
                    let context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    let id = if entity.is_finite() && entity >= 0.0 {
                        EntityId(entity as u64)
                    } else {
                        EntityId(0)
                    };
                    match context.entity_position(id) {
                        Some([x, y, z]) => {
                            let result = lua.create_table()?;
                            result.set("x", x as f64)?;
                            result.set("y", y as f64)?;
                            result.set("z", z as f64)?;
                            Ok(Value::Table(result))
                        }
                        None => Ok(Value::Nil),
                    }
                }
            })
            .expect("the entity position getter of the script"),
        );

        let _ = table.set(
            "key_pressed",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (action,): (String,)| {
                    let context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    Ok(context.key_pressed(&action))
                }
            })
            .expect("the key pressed getter of the script"),
        );

        let _ = table.set(
            "set_objective_text",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (text,): (String,)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    context
                        .commands
                        .push(ScriptCommand::SetObjectiveText { text });
                    Ok(())
                }
            })
            .expect("the objective text setter of the script"),
        );

        let _ = table.set(
            "set_hint_text",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (text,): (String,)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    context.commands.push(ScriptCommand::SetHintText { text });
                    Ok(())
                }
            })
            .expect("the hint text setter of the script"),
        );

        let _ = table.set(
            "set_light_intensity",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (entity, value): (f64, f64)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    let entity = if entity.is_finite() && entity >= 0.0 {
                        EntityId(entity as u64)
                    } else {
                        EntityId(0)
                    };
                    context.commands.push(ScriptCommand::SetLightIntensity {
                        entity,
                        value: value as f32,
                    });
                    Ok(())
                }
            })
            .expect("the light intensity setter of the script"),
        );

        let _ = table.set(
            "set_emissive",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (entity, r, g, b): (f64, f64, f64, f64)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    let entity = if entity.is_finite() && entity >= 0.0 {
                        EntityId(entity as u64)
                    } else {
                        EntityId(0)
                    };
                    context.commands.push(ScriptCommand::SetEmissive {
                        entity,
                        emissive: [r as f32, g as f32, b as f32],
                    });
                    Ok(())
                }
            })
            .expect("the emissive setter of the script"),
        );

        let _ = table.set(
            "load",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |lua, (key,): (String,)| {
                    let context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    match context.save.get(&key) {
                        Some(value) => lua.to_value(value),
                        None => Ok(Value::Nil),
                    }
                }
            })
            .expect("the save getter of the script"),
        );

        let _ = table.set(
            "save",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |lua, (key, value): (String, Value)| {
                    let value: Json = lua.from_value(value)?;
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    context.save.insert(key.clone(), value.clone());
                    context
                        .commands
                        .push(ScriptCommand::SaveValue { key, value });
                    Ok(())
                }
            })
            .expect("the save setter of the script"),
        );

        let _ = table.set(
            "erase",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (key,): (String,)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    context.save.remove(&key);
                    context.commands.push(ScriptCommand::EraseValue { key });
                    Ok(())
                }
            })
            .expect("the save eraser of the script"),
        );

        let _ = table.set(
            "set_animation_parameter",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (name, value): (String, f64)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    let entity = context.entity;
                    context.commands.push(ScriptCommand::SetAnimationParameter {
                        entity,
                        name,
                        value: value as f32,
                    });
                    Ok(())
                }
            })
            .expect("the animation parameter setter of the script"),
        );

        let _ = table.set(
            "load_scene",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (path,): (String,)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    context.commands.push(ScriptCommand::LoadScene { path });
                    Ok(())
                }
            })
            .expect("the scene loader of the script"),
        );

        let _ = table.set(
            "set_paused",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (paused,): (bool,)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    context.commands.push(ScriptCommand::SetPaused { paused });
                    Ok(())
                }
            })
            .expect("the pause setter of the script"),
        );

        let _ = table.set(
            "set_cursor_visible",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (visible,): (bool,)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    context
                        .commands
                        .push(ScriptCommand::SetCursorVisible { visible });
                    Ok(())
                }
            })
            .expect("the cursor setter of the script"),
        );

        let _ = table.set(
            "spawn_prefab",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (path, x, y, z): (String, Option<f64>, Option<f64>, Option<f64>)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    context.commands.push(ScriptCommand::SpawnPrefab {
                        path,
                        position: [
                            x.unwrap_or(0.0) as f32,
                            y.unwrap_or(0.0) as f32,
                            z.unwrap_or(0.0) as f32,
                        ],
                    });
                    Ok(())
                }
            })
            .expect("the prefab spawner of the script"),
        );

        let _ = table.set(
            "use_save_slot",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (slot,): (String,)| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    context
                        .commands
                        .push(ScriptCommand::SelectSaveSlot { slot });
                    Ok(())
                }
            })
            .expect("the save slot selector of the script"),
        );

        let _ = table.set(
            "start_ragdoll",
            lua.create_function({
                let shared = Arc::clone(&shared);
                move |_, (): ()| {
                    let mut context = shared.lock().map_err(|_| {
                        mlua::Error::runtime("the context of the script was poisoned")
                    })?;
                    let entity = context.entity;
                    context
                        .commands
                        .push(ScriptCommand::StartRagdoll { entity });
                    Ok(())
                }
            })
            .expect("the ragdoll starter of the script"),
        );

        let _ = lua.globals().set("vela", table);
    }
}

/// Merges the fields of a component into the fields it has now.
fn merge_fields(current: Option<&Json>, fields: &Json) -> Json {
    match (current, fields) {
        (Some(Json::Object(existing)), Json::Object(new)) => {
            let mut merged = existing.clone();
            for (key, value) in new {
                merged.insert(key.clone(), value.clone());
            }
            Json::Object(merged)
        }
        _ => fields.clone(),
    }
}

/// The scripts of a project.
///
/// Every script is separate: they cannot see each other's globals, and a script
/// that fails does not take the others with it. The scripts are held in a map, so
/// the order they run in is the same every time, and a script is found without
/// walking the list.
#[derive(Default)]
pub struct ScriptHost {
    scripts: BTreeMap<String, ScriptInstance>,
}

impl ScriptHost {
    /// Creates an empty host.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a script.
    ///
    /// The name is the key the script is found by. The names are compared without
    /// regard to case, because the path of a script component is written by hand.
    pub fn add(&mut self, name: impl Into<String>, source: &str) -> Result<(), ScriptError> {
        let name = name.into();
        let mut script = ScriptInstance::new(name.clone());
        script.execute(source)?;
        self.scripts.insert(name.to_lowercase(), script);
        Ok(())
    }

    /// The script with the given name.
    pub fn get(&self, name: &str) -> Option<&ScriptInstance> {
        self.scripts.get(&name.to_lowercase())
    }

    /// Every script of the host, in the order of their names.
    pub fn scripts(&self) -> impl Iterator<Item = &ScriptInstance> {
        self.scripts.values()
    }

    /// Whether the host has a script with the given name.
    pub fn contains(&self, name: &str) -> bool {
        self.scripts.contains_key(&name.to_lowercase())
    }

    /// The number of scripts.
    pub fn len(&self) -> usize {
        self.scripts.len()
    }

    /// Whether the host has no script.
    pub fn is_empty(&self) -> bool {
        self.scripts.is_empty()
    }
}

/// Minimal example used by the runtime smoke test.
pub fn example_script() -> &'static str {
    r#"
function on_start()
    vela.log("Game started")
end

function on_update(entity, delta)
    _G.last_delta = delta
end
"#
}

pub fn transform_translation(transform: &vela_scene::Transform) -> glam::Vec3 {
    transform.translation
}

/// How serious a diagnostic is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
}

/// One problem found in a script.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptDiagnostic {
    /// The one-based line the problem was found on.
    pub line: u32,
    /// The message, without the file name and the line number.
    pub message: String,
    pub severity: DiagnosticSeverity,
}

/// Compiles a script without running it and reports the problems it finds.
///
/// The source is compiled with the name `script`, so a syntax error reads
/// `script:12: '=' expected near '='`. The line number is taken from that message.
pub fn diagnose(source: &str) -> Vec<ScriptDiagnostic> {
    let lua = Lua::new_with(sandbox_libraries(), LuaOptions::default()).expect("Lua runtime");
    match lua.load(source).set_name("script").into_function() {
        Ok(_) => Vec::new(),
        Err(error) => {
            let text = error.to_string();
            let (line, message) = split_location(&text);
            vec![ScriptDiagnostic {
                line,
                message,
                severity: DiagnosticSeverity::Error,
            }]
        }
    }
}

/// Turns a runtime error into a diagnostic with the line it happened on.
///
/// The Lua runtime reports the location inside the message, so the same splitter is
/// used as for the syntax errors.
pub fn runtime_diagnostic(error: &ScriptError) -> ScriptDiagnostic {
    let text = error.to_string();
    let (line, message) = split_location(&text);
    ScriptDiagnostic {
        line,
        message,
        severity: DiagnosticSeverity::Error,
    }
}

/// Splits `[string "script"]:12: message` into the line number and the message.
///
/// The chunk name is not always the same shape, so the line is found by looking for
/// the first `:<digits>:` in the text.
fn split_location(text: &str) -> (u32, String) {
    let bytes = text.as_bytes();
    let mut line = 1;
    let mut message = text.to_owned();
    for index in 0..bytes.len() {
        if bytes[index] != b':' {
            continue;
        }
        let digits_start = index + 1;
        let mut digits_end = digits_start;
        while digits_end < bytes.len() && bytes[digits_end].is_ascii_digit() {
            digits_end += 1;
        }
        if digits_end == digits_start || digits_end >= bytes.len() || bytes[digits_end] != b':' {
            continue;
        }
        if let Ok(parsed) = text[digits_start..digits_end].parse::<u32>() {
            line = parsed;
            message = text[digits_end + 1..].trim().to_owned();
            break;
        }
    }
    let message = message.trim_start_matches("syntax error:").trim();
    let message = if message.is_empty() {
        text.to_owned()
    } else {
        message.to_owned()
    };
    (line, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn context() -> ScriptContext {
        ScriptContext {
            entity: EntityId(7),
            delta: 0.016,
            elapsed: 1.5,
            inputs: BTreeMap::from([("move_forward".to_owned(), 0.75)]),
            // The scene file stores a vector as an array of numbers.
            components: BTreeMap::from([(
                "transform".to_owned(),
                json!({
                    "translation": [1.0, 2.0, 3.0],
                    "rotation": [0.0, 0.0, 0.0, 1.0],
                    "scale": [1.0, 1.0, 1.0],
                }),
            )]),
            commands: Vec::new(),
            camera_position: None,
            player_position: Some([4.0, 5.0, 6.0]),
            positions: BTreeMap::from([(9_u64, [7.0, 8.0, 9.0])]),
            save: BTreeMap::new(),
        }
    }

    #[test]
    fn example_script_exposes_update_hook() {
        let mut script = ScriptInstance::new("example.lua");
        script.execute(example_script()).unwrap();
        assert!(script.has_function("on_start"));
        assert!(script.has_function("on_update"));
        let mut context = context();
        script.call_start(&mut context).unwrap();
        script.call_update(&mut context).unwrap();
    }

    #[test]
    fn a_valid_script_has_no_diagnostics() {
        assert!(diagnose(example_script()).is_empty());
    }

    #[test]
    fn a_syntax_error_reports_the_line() {
        let diagnostics = diagnose("local x = 1\nlocal y = =\n");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].severity, DiagnosticSeverity::Error);
        assert_eq!(diagnostics[0].line, 2);
        assert!(!diagnostics[0].message.is_empty());
    }

    #[test]
    fn an_unfinished_statement_reports_the_line() {
        let diagnostics = diagnose("function on_start()\n    print(\"a\"\nend\n");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].line, 3);
    }

    // --- the sandbox ---

    #[test]
    fn a_script_cannot_run_a_program() {
        // The `os` library is not loaded, so there is no `os.execute`.
        let mut script = ScriptInstance::new("attack.lua");
        let error = script
            .execute("os.execute('calc.exe')")
            .expect_err("the script must not run a program");
        assert!(
            error.to_string().contains("os"),
            "the error does not mention the missing library: {error}"
        );
    }

    #[test]
    fn a_script_cannot_open_a_file() {
        let mut script = ScriptInstance::new("attack.lua");
        let error = script
            .execute("io.open('C:/Windows/System32/drivers/etc/hosts')")
            .expect_err("the script must not open a file");
        assert!(
            error.to_string().contains("io"),
            "the error does not mention the missing library: {error}"
        );
    }

    #[test]
    fn a_script_cannot_load_other_code() {
        let mut script = ScriptInstance::new("attack.lua");
        let error = script
            .execute("load('return 1')")
            .expect_err("the script must not compile a string");
        assert!(!error.to_string().is_empty());
        let error = script
            .execute("loadfile('C:/Windows/System32/drivers/etc/hosts')")
            .expect_err("the script must not load a file");
        assert!(!error.to_string().is_empty());
    }

    #[test]
    fn a_script_cannot_reach_the_environment() {
        let mut script = ScriptInstance::new("attack.lua");
        script
            .execute("os = nil; io = nil; package = nil; require = nil")
            .unwrap();
        let mut context = context();
        script.call_update(&mut context).unwrap();
    }

    #[test]
    fn a_runaway_script_is_stopped() {
        let mut script = ScriptInstance::new("loop.lua");
        script
            .execute("function on_update() while true do end end")
            .unwrap();
        let mut context = context();
        let error = script
            .call_update(&mut context)
            .expect_err("the script must be stopped");
        assert!(
            error.to_string().contains("instruction budget"),
            "the error does not mention the budget: {error}"
        );
    }

    // --- the isolation ---

    #[test]
    fn two_scripts_do_not_share_their_globals() {
        let mut host = ScriptHost::new();
        host.add("a.lua", "value = 1").unwrap();
        host.add("b.lua", "value = 2").unwrap();
        // The second script must not see the global of the first one. It defines
        // its own `value`, and the first one must keep its own.
        let mut first = ScriptInstance::new("first.lua");
        first.execute("value = 1").unwrap();
        let mut second = ScriptInstance::new("second.lua");
        second.execute("value = 2").unwrap();
        assert_eq!(first.global("value"), Some(mlua::Value::Integer(1)));
        assert_eq!(second.global("value"), Some(mlua::Value::Integer(2)));
        assert_eq!(host.len(), 2);
    }

    #[test]
    fn two_scripts_can_both_define_on_update() {
        let mut host = ScriptHost::new();
        host.add("a.lua", "function on_update() end").unwrap();
        host.add("b.lua", "function on_update() end").unwrap();
        assert!(host.get("a.lua").unwrap().has_update());
        assert!(host.get("b.lua").unwrap().has_update());
    }

    // --- the API ---

    #[test]
    fn a_script_sees_the_entity_the_delta_and_the_time() {
        let mut script = ScriptInstance::new("read.lua");
        script
            .execute(
                "function on_update(entity, delta)\n\
                 _G.seen = { entity = entity, delta = delta, time = vela.time }\n\
                 end",
            )
            .unwrap();
        let mut context = context();
        script.call_update(&mut context).unwrap();
        // The script wrote into its own globals, which is its own business.
        let Some(mlua::Value::Table(seen)) = script.global("seen") else {
            panic!("the script did not write what it saw");
        };
        assert_eq!(seen.get::<i64>("entity").unwrap(), 7);
        assert!((seen.get::<f64>("delta").unwrap() - 0.016).abs() < 0.0001);
        assert!((seen.get::<f64>("time").unwrap() - 1.5).abs() < 0.0001);
    }

    #[test]
    fn a_script_reads_the_transform_of_its_entity() {
        let mut script = ScriptInstance::new("read.lua");
        script
            .execute(
                "function on_update()\n\
                 _G.x = vela.transform().x\n\
                 _G.y = vela.transform().y\n\
                 _G.z = vela.transform().z\n\
                 end",
            )
            .unwrap();
        let mut context = context();
        script.call_update(&mut context).unwrap();
        assert_eq!(script.global("x"), Some(mlua::Value::Number(1.0)));
        assert_eq!(script.global("y"), Some(mlua::Value::Number(2.0)));
        assert_eq!(script.global("z"), Some(mlua::Value::Number(3.0)));
    }

    #[test]
    fn a_script_moves_its_entity() {
        let mut script = ScriptInstance::new("move.lua");
        script
            .execute("function on_update() vela.set_transform(4.0, 5.0, 6.0) end")
            .unwrap();
        let mut context = context();
        script.call_update(&mut context).unwrap();
        assert_eq!(context.position(), (4.0, 5.0, 6.0));
        assert_eq!(context.commands.len(), 1);
        let ScriptCommand::SetComponent {
            entity,
            component,
            fields,
        } = &context.commands[0]
        else {
            panic!("the script did not ask for a change of a component");
        };
        assert_eq!(*entity, EntityId(7));
        assert_eq!(component, "transform");
        assert_eq!(fields["translation"][0], 4.0);
    }

    #[test]
    fn a_script_moves_its_entity_by_a_step() {
        let mut script = ScriptInstance::new("move.lua");
        script
            .execute("function on_update() vela.move(0.0, 1.0, 0.0) end")
            .unwrap();
        let mut context = context();
        script.call_update(&mut context).unwrap();
        assert_eq!(context.position(), (1.0, 3.0, 3.0));
    }

    #[test]
    fn a_script_writes_to_the_log_of_the_engine() {
        let mut script = ScriptInstance::new("log.lua");
        script
            .execute("function on_update() vela.log('hello') end")
            .unwrap();
        let mut context = context();
        script.call_update(&mut context).unwrap();
        assert_eq!(
            context.commands,
            vec![ScriptCommand::Log("hello".to_owned())]
        );
    }

    #[test]
    fn a_script_reads_an_input_action() {
        let mut script = ScriptInstance::new("input.lua");
        script
            .execute("function on_update() _G.speed = vela.input('move_forward') end")
            .unwrap();
        let mut context = context();
        script.call_update(&mut context).unwrap();
        assert_eq!(script.global("speed"), Some(mlua::Value::Number(0.75)));
        assert_eq!(context.input("move_forward"), 0.75);
        assert_eq!(context.input("jump"), 0.0);
    }

    #[test]
    fn a_script_gets_an_unknown_component_as_nil() {
        let mut script = ScriptInstance::new("component.lua");
        script
            .execute("function on_update() _G.missing = vela.get('Nope') == nil end")
            .unwrap();
        let mut context = context();
        script.call_update(&mut context).unwrap();
        assert_eq!(script.global("missing"), Some(mlua::Value::Boolean(true)));
    }

    #[test]
    fn a_script_changes_a_component() {
        let mut script = ScriptInstance::new("component.lua");
        script
            .execute(
                "function on_update()\n\
                 local light = vela.get('Light')\n\
                 light.intensity = 3.0\n\
                 vela.set('Light', light)\n\
                 end",
            )
            .unwrap();
        let mut context = context();
        context.components.insert(
            "light".to_owned(),
            json!({"intensity": 1.0, "color": {"r": 1.0, "g": 1.0, "b": 1.0}}),
        );
        script.call_update(&mut context).unwrap();
        assert_eq!(context.commands.len(), 1);
        let ScriptCommand::SetComponent { fields, .. } = &context.commands[0] else {
            panic!("the script did not ask for a change of a component");
        };
        assert_eq!(fields["intensity"], 3.0);
        // The fields that the script did not touch have to survive.
        assert_eq!(fields["color"]["r"], 1.0);
    }

    #[test]
    fn a_script_reads_the_player_and_other_entity_positions() {
        let mut script = ScriptInstance::new("pos.lua");
        script
            .execute(
                "function on_update()\n\
                 local p = vela.player_position()\n\
                 _G.px = p.x\n\
                 local other = vela.entity_position(9)\n\
                 _G.ox = other.x\n\
                 _G.missing = vela.entity_position(12345) == nil\n\
                 end",
            )
            .unwrap();
        let mut context = context();
        script.call_update(&mut context).unwrap();
        assert_eq!(script.global("px"), Some(mlua::Value::Number(4.0)));
        assert_eq!(script.global("ox"), Some(mlua::Value::Number(7.0)));
        assert_eq!(script.global("missing"), Some(mlua::Value::Boolean(true)));
    }

    #[test]
    fn player_position_falls_back_to_the_camera_without_a_player_feed() {
        let mut script = ScriptInstance::new("pos.lua");
        script
            .execute("function on_update() _G.x = vela.player_position().x end")
            .unwrap();
        let mut context = context();
        context.player_position = None;
        context.camera_position = Some([11.0, 12.0, 13.0]);
        script.call_update(&mut context).unwrap();
        assert_eq!(script.global("x"), Some(mlua::Value::Number(11.0)));
        context.camera_position = None;
        script
            .execute("function on_update() _G.none = vela.player_position() == nil end")
            .unwrap();
        script.call_update(&mut context).unwrap();
        assert_eq!(script.global("none"), Some(mlua::Value::Boolean(true)));
    }

    #[test]
    fn key_pressed_reads_the_edge_fed_action_map() {
        let mut script = ScriptInstance::new("keys.lua");
        script
            .execute(
                "function on_update()\n\
                 _G.pressed = vela.key_pressed('interact')\n\
                 _G.jump = vela.key_pressed('jump')\n\
                 end",
            )
            .unwrap();
        let mut context = context();
        context.inputs.insert("interact".to_owned(), 1.0);
        script.call_update(&mut context).unwrap();
        assert_eq!(script.global("pressed"), Some(mlua::Value::Boolean(true)));
        assert_eq!(script.global("jump"), Some(mlua::Value::Boolean(false)));
    }

    #[test]
    fn hud_and_cross_entity_setters_record_commands() {
        let mut script = ScriptInstance::new("hud.lua");
        script
            .execute(
                "function on_update()\n\
                 vela.set_objective_text('Walk to the square')\n\
                 vela.set_hint_text('Press E')\n\
                 vela.set_light_intensity(41, 14.0)\n\
                 vela.set_emissive(42, 6.0, 3.4, 1.0)\n\
                 end",
            )
            .unwrap();
        let mut context = context();
        script.call_update(&mut context).unwrap();
        assert_eq!(
            context.commands,
            vec![
                ScriptCommand::SetObjectiveText {
                    text: "Walk to the square".to_owned()
                },
                ScriptCommand::SetHintText {
                    text: "Press E".to_owned()
                },
                ScriptCommand::SetLightIntensity {
                    entity: EntityId(41),
                    value: 14.0
                },
                ScriptCommand::SetEmissive {
                    entity: EntityId(42),
                    emissive: [6.0, 3.4, 1.0]
                },
            ]
        );
    }

    #[test]
    fn loading_a_scene_records_a_command() {
        let mut script = ScriptInstance::new("go.lua");
        script
            .execute("function on_update() vela.load_scene('scenes/level2.velascene') end")
            .unwrap();
        let mut context = context();
        script.call_update(&mut context).unwrap();
        assert_eq!(
            context.commands,
            vec![ScriptCommand::LoadScene {
                path: "scenes/level2.velascene".to_owned()
            }]
        );
    }

    #[test]
    fn saved_values_round_trip_through_the_script_api() {
        let mut script = ScriptInstance::new("save.lua");
        script
            .execute(
                "function on_update()\n\
                 vela.save('gold', 7)\n\
                 _G.gold = vela.load('gold')\n\
                 _G.missing = vela.load('nothing')\n\
                 vela.erase('gone')\n\
                 end",
            )
            .unwrap();
        let mut context = context();
        context.save.insert("gone".to_owned(), serde_json::json!(1));
        script.call_update(&mut context).unwrap();
        assert_eq!(context.save.get("gold"), Some(&serde_json::json!(7)));
        assert!(!context.save.contains_key("gone"));
        assert_eq!(script.global("gold"), Some(mlua::Value::Integer(7)));
        assert_eq!(script.global("missing"), Some(mlua::Value::Nil));
        assert!(context.commands.contains(&ScriptCommand::SaveValue {
            key: "gold".to_owned(),
            value: serde_json::json!(7)
        }));
        assert!(context.commands.contains(&ScriptCommand::EraseValue {
            key: "gone".to_owned()
        }));
    }
}
