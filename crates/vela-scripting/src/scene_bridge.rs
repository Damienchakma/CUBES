//! The bridge between the scripts and the scene.
//!
//! The scripts themselves never touch the scene. They are given a snapshot of one
//! entity and they return the changes they want to make. This module does the
//! translation in both directions:
//!
//! - it finds the entities that carry a script component and binds them to the
//!   script they name, so the per-frame dispatch walks a short list instead of
//!   the whole scene;
//! - it turns the components of an entity into the tables a script reads, using
//!   the same names and the same shapes as the scene file;
//! - it writes the changes a script asked for back into the scene.

use std::collections::BTreeMap;

use serde_json::Value as Json;
use vela_core::EntityId;
use vela_scene::{Component, ComponentKind, Scene};

use crate::{ScriptCommand, ScriptContext, ScriptDiagnostic, ScriptError, ScriptHost};

/// One entity that runs a script.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Binding {
    entity: EntityId,
    script: String,
}

/// What happened while the scripts ran.
#[derive(Clone, Debug, PartialEq)]
pub enum ScriptEvent {
    /// A line a script wrote to the log of the engine.
    Log(String),
    /// A script asked for a clip to be played once at an entity.
    /// `position` is the entity's world position captured when the command
    /// was applied, so a same-batch move/destroy cannot retarget the sound.
    PlaySound {
        entity: EntityId,
        clip: String,
        volume: f32,
        spatial: bool,
        position: [f32; 3],
    },
    /// A problem in a script.
    Diagnostic {
        /// The entity the script belongs to; zero when the script has none.
        entity: EntityId,
        /// The name of the script.
        script: String,
        /// What went wrong.
        diagnostic: ScriptDiagnostic,
    },
    /// A script saved a value: the host persists it.
    SaveValue { key: String, value: Json },
    /// A script erased a saved value: the host persists the removal.
    EraseValue { key: String },
    /// A script asked to load another scene of the project.
    LoadScene { path: String },
    /// A script asked to switch the save data to a named slot.
    SelectSaveSlot { slot: String },
    /// A script asked to stop or resume the world step.
    SetPaused { paused: bool },
    /// A script asked to show or hide the mouse cursor.
    SetCursorVisible { visible: bool },
    /// A script asked to instantiate a prefab at a position.
    SpawnPrefab { path: String, position: [f32; 3] },
    /// A script asked to ragdoll an entity.
    StartRagdoll { entity: EntityId },
}

/// The result of binding the scripts to a scene.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BindReport {
    /// The number of entities that now run a script.
    pub bound: usize,
    /// The scripts an entity asked for that do not exist.
    pub missing: Vec<(EntityId, String)>,
}

/// The scripts of a project, bound to the entities of a scene.
#[derive(Default)]
pub struct SceneScripts {
    host: ScriptHost,
    bindings: Vec<Binding>,
    /// The player feet position the host last reported, for
    /// `vela.player_position()`. Hosts that never set it fall back to the
    /// camera position passed to `update`.
    player_position: Option<[f32; 3]>,
    /// The latest HUD objective line a script set (`""` = nothing shown).
    objective_text: String,
    /// The latest HUD hint line a script set.
    hint_text: String,
    /// The game's saved values, shared with the scripts and persisted by
    /// the host from the save events.
    save_data: BTreeMap<String, Json>,
}

impl SceneScripts {
    /// Creates an empty set of scripts.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a script.
    ///
    /// The name is usually the file name of the script, for example `player.lua`.
    pub fn add_script(&mut self, name: impl Into<String>, source: &str) -> Result<(), ScriptError> {
        self.host.add(name, source)
    }

    /// The scripts of the project.
    pub fn host(&self) -> &ScriptHost {
        &self.host
    }

    /// The number of entities that run a script.
    pub fn bound_count(&self) -> usize {
        self.bindings.len()
    }

    /// Reports the player feet position for `vela.player_position()`.
    ///
    /// The runtime calls this every frame with its character position
    /// before `update`. A host without a player (the editor's free camera)
    /// simply never calls it and scripts see the camera position instead.
    pub fn set_player_position(&mut self, position: Option<[f32; 3]>) {
        self.player_position = position;
    }

    /// The HUD objective line the scripts last set, empty when none did.
    pub fn objective_text(&self) -> &str {
        &self.objective_text
    }

    /// The HUD hint line the scripts last set, empty when none did.
    pub fn hint_text(&self) -> &str {
        &self.hint_text
    }

    /// Replaces the game's saved values that scripts read with `vela.load`.
    /// The host calls this once with the save file it loaded.
    pub fn set_save_data(&mut self, data: BTreeMap<String, Json>) {
        self.save_data = data;
    }

    /// The saved values after the latest script writes. The host persists
    /// this (or applies the save events) when it changes.
    pub fn save_data(&self) -> &BTreeMap<String, Json> {
        &self.save_data
    }

    /// Stores the HUD lines of one applied command batch (last write wins).
    fn store_hud_text(&mut self, commands: &[ScriptCommand]) {
        for command in commands {
            match command {
                ScriptCommand::SetObjectiveText { text } => {
                    self.objective_text = text.clone();
                }
                ScriptCommand::SetHintText { text } => self.hint_text = text.clone(),
                _ => {}
            }
        }
    }

    /// Finds the entities that carry a script component and binds them.
    ///
    /// The path of the component is matched against the file name of the scripts,
    /// so `scripts/player.lua` finds the script that was added as `player.lua`. The
    /// comparison ignores case, because the path is written by hand.
    pub fn bind(&mut self, scene: &Scene) -> BindReport {
        let mut bindings = Vec::new();
        let mut missing = Vec::new();
        for (id, record) in &scene.entities {
            let Some(Component::Script(script)) = record.components.get(&ComponentKind::Script)
            else {
                continue;
            };
            if !script.enabled {
                continue;
            }
            let key = script_key(&script.path);
            if !self.host.contains(&key) {
                missing.push((*id, script.path.clone()));
                continue;
            }
            bindings.push(Binding {
                entity: *id,
                script: key,
            });
        }
        let report = BindReport {
            bound: bindings.len(),
            missing,
        };
        self.bindings = bindings;
        report
    }

    /// Calls `on_start` on every script.
    ///
    /// A script that is bound to entities starts with the first of them, so it can
    /// set the entity up. A script that no entity uses still starts, with an empty
    /// context, so a project-wide script keeps working.
    pub fn start(&mut self, scene: &mut Scene) -> Vec<ScriptEvent> {
        let mut events = Vec::new();
        let mut pending_saves: Vec<(String, Option<Json>)> = Vec::new();
        let names: Vec<String> = self
            .host
            .scripts()
            .map(|s| s.name().to_lowercase())
            .collect();
        for name in names {
            let entity = self
                .bindings
                .iter()
                .find(|binding| binding.script == name)
                .map(|binding| binding.entity)
                .unwrap_or(EntityId(0));
            let mut context = ScriptContext {
                entity,
                player_position: self.player_position,
                positions: world_positions(scene),
                save: self.save_data.clone(),
                ..ScriptContext::default()
            };
            fill_context(&mut context, scene, entity);
            let Some(script) = self.host.get(&name) else {
                continue;
            };
            if let Err(error) = script.call_start(&mut context) {
                events.push(ScriptEvent::Diagnostic {
                    entity,
                    script: name,
                    diagnostic: crate::runtime_diagnostic(&error),
                });
                continue;
            }
            self.store_hud_text(&context.commands);
            collect_save_commands(&context.commands, &mut pending_saves);
            apply_commands(scene, &name, &context.commands, &mut events);
        }
        self.apply_saves(pending_saves, &mut events);
        events
    }

    /// Calls `on_update` on every entity that runs a script.
    ///
    /// Only the entities that carry a script component are visited, so the cost of
    /// the dispatch does not grow with the size of the scene.
    pub fn update(
        &mut self,
        scene: &mut Scene,
        delta: f32,
        elapsed: f32,
        inputs: &BTreeMap<String, f32>,
        camera_position: Option<[f32; 3]>,
    ) -> Vec<ScriptEvent> {
        let mut events = Vec::new();
        // One world-position snapshot per dispatch, shared by every script
        // this frame: `vela.entity_position` reads it. Building it walks
        // every entity once per frame while scripts run — the price of
        // cross-entity reads, and zero when no script is bound.
        let positions = world_positions(scene);
        let player_position = self.player_position.or(camera_position);
        // HUD lines are collected during the dispatch (the loop borrows
        // `self.bindings`) and stored on `self` once it finishes.
        let mut pending_objective: Option<String> = None;
        let mut pending_hint: Option<String> = None;
        let mut pending_saves: Vec<(String, Option<Json>)> = Vec::new();
        for binding in &self.bindings {
            // A script may have destroyed its own entity last frame; a dead
            // binding must not keep running against an empty context.
            if scene.entity(binding.entity).is_err() {
                continue;
            }
            let Some(script) = self.host.get(&binding.script) else {
                continue;
            };
            let mut context = ScriptContext {
                entity: binding.entity,
                delta,
                elapsed,
                inputs: inputs.clone(),
                camera_position,
                player_position,
                positions: positions.clone(),
                save: self.save_data.clone(),
                ..ScriptContext::default()
            };
            fill_context(&mut context, scene, binding.entity);
            if let Err(error) = script.call_update(&mut context) {
                events.push(ScriptEvent::Diagnostic {
                    entity: binding.entity,
                    script: binding.script.clone(),
                    diagnostic: crate::runtime_diagnostic(&error),
                });
                continue;
            }
            for command in &context.commands {
                match command {
                    ScriptCommand::SetObjectiveText { text } => {
                        pending_objective = Some(text.clone());
                    }
                    ScriptCommand::SetHintText { text } => {
                        pending_hint = Some(text.clone());
                    }
                    _ => {}
                }
            }
            collect_save_commands(&context.commands, &mut pending_saves);
            apply_commands(scene, &binding.script, &context.commands, &mut events);
        }
        if let Some(text) = pending_objective {
            self.objective_text = text;
        }
        if let Some(text) = pending_hint {
            self.hint_text = text;
        }
        self.apply_saves(pending_saves, &mut events);
        events
    }

    /// Keeps the scripts' copy of the saved values in step with their writes
    /// and tells the host what to persist.
    fn apply_saves(&mut self, pending: Vec<(String, Option<Json>)>, events: &mut Vec<ScriptEvent>) {
        for (key, value) in pending {
            match value {
                Some(value) => {
                    self.save_data.insert(key.clone(), value.clone());
                    events.push(ScriptEvent::SaveValue { key, value });
                }
                None => {
                    self.save_data.remove(&key);
                    events.push(ScriptEvent::EraseValue { key });
                }
            }
        }
    }
}

/// Collects the save writes of one script call.
fn collect_save_commands(commands: &[ScriptCommand], pending: &mut Vec<(String, Option<Json>)>) {
    for command in commands {
        match command {
            ScriptCommand::SaveValue { key, value } => {
                pending.push((key.clone(), Some(value.clone())));
            }
            ScriptCommand::EraseValue { key } => pending.push((key.clone(), None)),
            _ => {}
        }
    }
}

/// The key a path of a script component is matched by.
///
/// The last part of the path is the file name of the script. The comparison
/// ignores case and the separator, so `scripts\\Player.lua` and `scripts/player.lua`
/// find the same script.
fn script_key(path: &str) -> String {
    let trimmed = path.trim();
    let last = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed).trim();
    last.to_lowercase()
}

/// The world position of every entity that has a transform, keyed by raw
/// entity id. Entities whose world transform cannot be resolved are left
/// out, so `vela.entity_position` answers nil for them.
fn world_positions(scene: &Scene) -> BTreeMap<u64, [f32; 3]> {
    let mut positions = BTreeMap::new();
    for id in scene.entities.keys() {
        if let Ok(world) = scene.world_transform(*id) {
            positions.insert(id.raw(), world.w_axis.truncate().to_array());
        }
    }
    positions
}

/// Fills the context with the components of the entity.
///
/// The components are named and shaped exactly as the scene file writes them, so
/// a script can read a field it knows from the file.
fn fill_context(context: &mut ScriptContext, scene: &Scene, entity: EntityId) {
    let Ok(record) = scene.entity(entity) else {
        return;
    };
    for component in record.components.values() {
        let Ok(value) = serde_json::to_value(component) else {
            continue;
        };
        let Some(kind) = value.get("type").and_then(Json::as_str) else {
            continue;
        };
        let properties = value.get("properties").cloned().unwrap_or(Json::Null);
        context.components.insert(kind.to_lowercase(), properties);
    }
}

/// Writes the changes a script asked for into the scene.
fn apply_commands(
    scene: &mut Scene,
    script: &str,
    commands: &[ScriptCommand],
    events: &mut Vec<ScriptEvent>,
) {
    for command in commands {
        match command {
            ScriptCommand::Log(message) => events.push(ScriptEvent::Log(message.clone())),
            ScriptCommand::PlaySound {
                entity,
                clip,
                volume,
                spatial,
            } => events.push(ScriptEvent::PlaySound {
                entity: *entity,
                clip: clip.clone(),
                volume: *volume,
                spatial: *spatial,
                position: scene
                    .world_transform(*entity)
                    .map(|model| model.w_axis.truncate().to_array())
                    .unwrap_or_default(),
            }),
            ScriptCommand::SetVisible { entity, visible } => {
                if let Err(error) = set_visible(scene, *entity, *visible) {
                    events.push(diagnostic_event(script, *entity, error));
                }
            }
            ScriptCommand::Destroy { entity } => {
                if let Err(error) = scene
                    .delete_entity(*entity)
                    .map_err(|_| format!("the entity {entity} does not exist"))
                {
                    events.push(diagnostic_event(script, *entity, error));
                }
            }
            // HUD lines are stored by the caller (`update`/`start`), which
            // owns the script set; applying them needs no scene write. Save
            // writes are collected the same way.
            ScriptCommand::SetObjectiveText { .. }
            | ScriptCommand::SetHintText { .. }
            | ScriptCommand::SaveValue { .. }
            | ScriptCommand::EraseValue { .. } => {}
            ScriptCommand::SetLightIntensity { entity, value } => {
                if let Err(error) = set_light_intensity(scene, *entity, *value) {
                    events.push(diagnostic_event(script, *entity, error));
                }
            }
            ScriptCommand::SetEmissive { entity, emissive } => {
                if let Err(error) = set_emissive(scene, *entity, *emissive) {
                    events.push(diagnostic_event(script, *entity, error));
                }
            }
            ScriptCommand::SetAnimationParameter {
                entity,
                name,
                value,
            } => {
                if let Err(error) = set_animation_parameter(scene, *entity, name, *value) {
                    events.push(diagnostic_event(script, *entity, error));
                }
            }
            ScriptCommand::LoadScene { path } => {
                events.push(ScriptEvent::LoadScene { path: path.clone() });
            }
            ScriptCommand::SelectSaveSlot { slot } => {
                events.push(ScriptEvent::SelectSaveSlot { slot: slot.clone() });
            }
            ScriptCommand::SetPaused { paused } => {
                events.push(ScriptEvent::SetPaused { paused: *paused });
            }
            ScriptCommand::SetCursorVisible { visible } => {
                events.push(ScriptEvent::SetCursorVisible { visible: *visible });
            }
            ScriptCommand::SpawnPrefab { path, position } => {
                events.push(ScriptEvent::SpawnPrefab {
                    path: path.clone(),
                    position: *position,
                });
            }
            ScriptCommand::StartRagdoll { entity } => {
                events.push(ScriptEvent::StartRagdoll { entity: *entity });
            }
            ScriptCommand::SetComponent {
                entity,
                component,
                fields,
            } => {
                if let Err(error) = set_component(scene, *entity, component, fields) {
                    events.push(ScriptEvent::Diagnostic {
                        entity: *entity,
                        script: script.to_owned(),
                        diagnostic: ScriptDiagnostic {
                            line: 0,
                            message: error,
                            severity: crate::DiagnosticSeverity::Error,
                        },
                    });
                }
            }
        }
    }
}

fn diagnostic_event(script: &str, entity: EntityId, message: String) -> ScriptEvent {
    ScriptEvent::Diagnostic {
        entity,
        script: script.to_owned(),
        diagnostic: ScriptDiagnostic {
            line: 0,
            message,
            severity: crate::DiagnosticSeverity::Error,
        },
    }
}

fn set_visible(scene: &mut Scene, entity: EntityId, visible: bool) -> Result<(), String> {
    let record = scene
        .entity_mut(entity)
        .map_err(|_| format!("the entity {entity} does not exist"))?;
    record.visible = visible;
    Ok(())
}

/// Sets the intensity of the light on an entity.
fn set_light_intensity(scene: &mut Scene, entity: EntityId, value: f32) -> Result<(), String> {
    let Ok(Component::Light(light)) = scene.component_mut(entity, ComponentKind::Light) else {
        return Err(format!("the entity {entity} has no light"));
    };
    light.intensity = if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    };
    Ok(())
}

/// Sets the emissive colour of the material on an entity.
fn set_emissive(scene: &mut Scene, entity: EntityId, emissive: [f32; 3]) -> Result<(), String> {
    let Ok(Component::Material(material)) = scene.component_mut(entity, ComponentKind::Material)
    else {
        return Err(format!("the entity {entity} has no material"));
    };
    material.emissive = [
        sane_emissive(emissive[0]),
        sane_emissive(emissive[1]),
        sane_emissive(emissive[2]),
    ];
    Ok(())
}

fn sane_emissive(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

/// Sets one parameter of an entity's animation state machine.
fn set_animation_parameter(
    scene: &mut Scene,
    entity: EntityId,
    name: &str,
    value: f32,
) -> Result<(), String> {
    let Ok(Component::SkeletalAnimation(animation)) =
        scene.component_mut(entity, ComponentKind::SkeletalAnimation)
    else {
        return Err(format!("the entity {entity} has no skeletal animation"));
    };
    let Some(machine) = animation.state_machine.as_mut() else {
        return Err(format!(
            "the entity {entity} has no animation state machine"
        ));
    };
    machine.set_parameter(name, if value.is_finite() { value } else { 0.0 });
    Ok(())
}

/// Replaces the fields of one component of an entity.
fn set_component(
    scene: &mut Scene,
    entity: EntityId,
    component: &str,
    fields: &Json,
) -> Result<(), String> {
    let record = scene
        .entity_mut(entity)
        .map_err(|_| format!("the entity {entity} does not exist"))?;
    let Some((kind, current)) = record
        .components
        .iter_mut()
        .find(|(kind, _)| component_kind_name(**kind).eq_ignore_ascii_case(component))
    else {
        return Err(format!(
            "the entity {entity} has no component called {component}"
        ));
    };
    let mut value = serde_json::to_value(&*current)
        .map_err(|error| format!("the component could not be read: {error}"))?;
    if let Some(object) = value.as_object_mut() {
        object.insert("properties".to_owned(), fields.clone());
    }
    let updated: Component = serde_json::from_value(value)
        .map_err(|error| format!("the component could not be changed: {error}"))?;
    *current = updated;
    let _ = kind;
    Ok(())
}

/// The name a component is known by in the scene file.
fn component_kind_name(kind: ComponentKind) -> String {
    match kind {
        ComponentKind::Transform => "transform",
        ComponentKind::Mesh => "mesh",
        ComponentKind::Material => "material",
        ComponentKind::Camera => "camera",
        ComponentKind::Light => "light",
        ComponentKind::Physics => "physics",
        ComponentKind::Script => "script",
        ComponentKind::AudioSource => "audioSource",
        ComponentKind::WaterVolume => "waterVolume",
        ComponentKind::Animation => "animation",
        ComponentKind::Particles => "particles",
        ComponentKind::Terrain => "terrain",
        ComponentKind::SkeletalAnimation => "skeletalAnimation",
        ComponentKind::UiElement => "uiElement",
        ComponentKind::Joint => "joint",
        ComponentKind::Spline => "spline",
        ComponentKind::MorphWeights => "morphWeights",
        ComponentKind::Instances => "instances",
        ComponentKind::Ragdoll => "ragdoll",
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mlua::LuaSerdeExt;
    use serde_json::json;

    fn scene_with_script(path: &str, enabled: bool) -> (Scene, EntityId) {
        let mut scene = Scene::default();
        let id = scene.create_entity("Player");
        scene
            .add_component(
                id,
                Component::Script(vela_scene::ScriptComponent {
                    path: path.to_owned(),
                    enabled,
                }),
            )
            .expect("the component could be added");
        let Component::Transform(transform) = scene
            .component_mut(id, ComponentKind::Transform)
            .expect("the transform is there")
        else {
            panic!("the component is not a transform");
        };
        transform.translation = glam::Vec3::new(1.0, 2.0, 3.0);
        (scene, id)
    }

    #[test]
    fn a_script_is_bound_to_the_entity_that_asks_for_it() {
        let (scene, id) = scene_with_script("scripts/player.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script("player.lua", "function on_update() end")
            .unwrap();
        let report = scripts.bind(&scene);
        assert_eq!(report.bound, 1);
        assert_eq!(report.missing, Vec::new());
        assert_eq!(scripts.bound_count(), 1);
        let _ = id;
    }

    #[test]
    fn a_disabled_script_is_not_bound() {
        let (scene, _id) = scene_with_script("player.lua", false);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script("player.lua", "function on_update() end")
            .unwrap();
        assert_eq!(scripts.bind(&scene).bound, 0);
    }

    #[test]
    fn a_script_that_does_not_exist_is_reported() {
        let (scene, id) = scene_with_script("scripts/missing.lua", true);
        let mut scripts = SceneScripts::new();
        let report = scripts.bind(&scene);
        assert_eq!(report.bound, 0);
        assert_eq!(report.missing, vec![(id, "scripts/missing.lua".to_owned())]);
    }

    #[test]
    fn the_path_of_a_script_is_matched_by_its_file_name() {
        let (scene, _id) = scene_with_script("scripts\\Sub\\Player.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script("player.lua", "function on_update() end")
            .unwrap();
        assert_eq!(scripts.bind(&scene).bound, 1);
    }

    #[test]
    fn only_the_entities_with_a_script_are_visited() {
        let (mut scene, id) = scene_with_script("player.lua", true);
        // The scene has other entities that do not run a script.
        for name in ["Rock", "Tree", "Bush"] {
            scene.create_entity(name);
        }
        let mut scripts = SceneScripts::new();
        scripts
            .add_script(
                "player.lua",
                "function on_update() vela.set_transform(9.0, 9.0, 9.0) end",
            )
            .unwrap();
        scripts.bind(&scene);
        let events = scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        assert!(events.is_empty(), "the script failed: {events:?}");
        let transform = scene
            .component(id, ComponentKind::Transform)
            .expect("the transform is there");
        let Component::Transform(transform) = transform else {
            panic!("the component is not a transform");
        };
        assert_eq!(transform.translation, glam::Vec3::new(9.0, 9.0, 9.0));
        // The other entities did not move.
        let other = scene.entities.keys().find(|other| **other != id).unwrap();
        let transform = scene
            .component(*other, ComponentKind::Transform)
            .expect("the transform is there");
        let Component::Transform(transform) = transform else {
            panic!("the component is not a transform");
        };
        assert_eq!(transform.translation, glam::Vec3::ZERO);
    }

    #[test]
    fn a_script_sees_the_transform_of_its_entity() {
        let (mut scene, _id) = scene_with_script("player.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script(
                "player.lua",
                "function on_update()\n\
                 _G.x = vela.transform().x\n\
                 _G.y = vela.transform().y\n\
                 _G.z = vela.transform().z\n\
                 end",
            )
            .unwrap();
        scripts.bind(&scene);
        scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        let script = scripts.host().get("player.lua").unwrap();
        assert_eq!(script.global("x"), Some(mlua::Value::Number(1.0)));
        assert_eq!(script.global("y"), Some(mlua::Value::Number(2.0)));
        assert_eq!(script.global("z"), Some(mlua::Value::Number(3.0)));
    }

    #[test]
    fn a_script_reads_a_component_of_its_entity() {
        let (mut scene, id) = scene_with_script("player.lua", true);
        scene
            .add_component(
                id,
                Component::Light(vela_scene::LightComponent {
                    intensity: 2.0,
                    ..Default::default()
                }),
            )
            .expect("the light could be added");
        let mut scripts = SceneScripts::new();
        scripts
            .add_script(
                "player.lua",
                "function on_update() _G.intensity = vela.get('light').intensity end",
            )
            .unwrap();
        scripts.bind(&scene);
        scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        let script = scripts.host().get("player.lua").unwrap();
        assert_eq!(script.global("intensity"), Some(mlua::Value::Number(2.0)));
    }

    #[test]
    fn a_script_changes_a_component_of_its_entity() {
        let (mut scene, id) = scene_with_script("player.lua", true);
        scene
            .add_component(
                id,
                Component::Light(vela_scene::LightComponent {
                    intensity: 2.0,
                    ..Default::default()
                }),
            )
            .expect("the light could be added");
        let mut scripts = SceneScripts::new();
        scripts
            .add_script(
                "player.lua",
                "function on_update()\n\
                 local light = vela.get('light')\n\
                 light.intensity = 7.5\n\
                 vela.set('light', light)\n\
                 end",
            )
            .unwrap();
        scripts.bind(&scene);
        scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        let component = scene.component(id, ComponentKind::Light).unwrap();
        let Component::Light(light) = component else {
            panic!("the component is not a light");
        };
        assert_eq!(light.intensity, 7.5);
    }

    #[test]
    fn a_script_reads_an_input_action() {
        let (mut scene, _id) = scene_with_script("player.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script(
                "player.lua",
                "function on_update() _G.speed = vela.input('move_forward') end",
            )
            .unwrap();
        scripts.bind(&scene);
        let inputs = BTreeMap::from([("move_forward".to_owned(), 0.5)]);
        scripts.update(&mut scene, 0.016, 0.016, &inputs, None);
        let script = scripts.host().get("player.lua").unwrap();
        assert_eq!(script.global("speed"), Some(mlua::Value::Number(0.5)));
    }

    #[test]
    fn a_script_writes_to_the_log_of_the_engine() {
        let (mut scene, _id) = scene_with_script("player.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script("player.lua", "function on_update() vela.log('hello') end")
            .unwrap();
        scripts.bind(&scene);
        let events = scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        assert_eq!(events, vec![ScriptEvent::Log("hello".to_owned())]);
    }

    #[test]
    fn a_failing_script_is_reported_and_does_not_stop_the_others() {
        let (mut scene, _id) = scene_with_script("player.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script("player.lua", "function on_update() error('boom') end")
            .unwrap();
        scripts
            .add_script("other.lua", "function on_update() end")
            .unwrap();
        scripts.bind(&scene);
        let events = scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        assert_eq!(events.len(), 1);
        let ScriptEvent::Diagnostic { diagnostic, .. } = &events[0] else {
            panic!("the event is not a diagnostic: {events:?}");
        };
        assert!(diagnostic.message.contains("boom"));
    }

    #[test]
    fn the_start_of_a_script_runs_once() {
        let (mut scene, _id) = scene_with_script("player.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script("player.lua", "function on_start() vela.log('started') end")
            .unwrap();
        scripts.bind(&scene);
        let events = scripts.start(&mut scene);
        assert_eq!(events, vec![ScriptEvent::Log("started".to_owned())]);
    }

    #[test]
    fn a_script_without_an_entity_still_starts() {
        let mut scene = Scene::default();
        let mut scripts = SceneScripts::new();
        scripts
            .add_script("global.lua", "function on_start() vela.log('started') end")
            .unwrap();
        scripts.bind(&scene);
        let events = scripts.start(&mut scene);
        assert_eq!(events, vec![ScriptEvent::Log("started".to_owned())]);
    }

    #[test]
    fn the_fields_of_a_component_keep_their_shape() {
        let (mut scene, id) = scene_with_script("player.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script(
                "player.lua",
                "function on_update()\n\
                 _G.fields = vela.get('transform')\n\
                 end",
            )
            .unwrap();
        scripts.bind(&scene);
        scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        let script = scripts.host().get("player.lua").unwrap();
        let Some(mlua::Value::Table(fields)) = script.global("fields") else {
            panic!("the script did not read the transform");
        };
        // The translation is an array of three numbers, the way the scene file
        // writes it.
        let lua = mlua::Lua::new();
        let translation: Vec<f64> = lua
            .from_value(fields.get::<mlua::Value>("translation").unwrap())
            .expect("the translation is an array");
        assert_eq!(translation, vec![1.0, 2.0, 3.0]);
        let _ = id;
    }

    #[test]
    fn a_change_to_a_component_that_is_not_there_is_reported() {
        let (mut scene, _id) = scene_with_script("player.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script(
                "player.lua",
                "function on_update() vela.set('light', {}) end",
            )
            .unwrap();
        scripts.bind(&scene);
        let events = scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        assert_eq!(events.len(), 1);
        let ScriptEvent::Diagnostic { diagnostic, .. } = &events[0] else {
            panic!("the event is not a diagnostic: {events:?}");
        };
        assert!(diagnostic.message.contains("light"));
    }

    #[test]
    fn a_script_can_read_the_camera_position() {
        let (mut scene, _id) = scene_with_script("player.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script(
                "player.lua",
                "function on_update()\n\
                 local cam = vela.camera_position()\n\
                 _G.cam_x = cam and cam.x or -1\n\
                 end",
            )
            .unwrap();
        scripts.bind(&scene);
        scripts.update(
            &mut scene,
            0.016,
            0.016,
            &BTreeMap::new(),
            Some([7.0, 8.0, 9.0]),
        );
        {
            let script = scripts.host().get("player.lua").unwrap();
            assert_eq!(script.global("cam_x"), Some(mlua::Value::Number(7.0)));
        }
        // Without a camera feed the getter returns nil, not a zero vector.
        scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        let script = scripts.host().get("player.lua").unwrap();
        assert_eq!(script.global("cam_x"), Some(mlua::Value::Number(-1.0)));
    }

    #[test]
    fn a_script_can_hide_and_show_its_entity() {
        let (mut scene, id) = scene_with_script("player.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script(
                "player.lua",
                "function on_update() vela.set_visible(false) end",
            )
            .unwrap();
        scripts.bind(&scene);
        scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        assert!(!scene.entity(id).unwrap().visible);
        assert!(scene.changed_entities.contains(&id));
    }

    #[test]
    fn a_script_can_destroy_itself_and_stops_running() {
        let (mut scene, id) = scene_with_script("player.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script(
                "player.lua",
                "function on_update() vela.log('once'); vela.destroy() end",
            )
            .unwrap();
        scripts.bind(&scene);
        let events = scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        assert_eq!(events, vec![ScriptEvent::Log("once".to_owned())]);
        assert!(scene.entity(id).is_err(), "the entity must be gone");
        let events = scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        assert!(
            events.is_empty(),
            "a destroyed entity's script must not rerun"
        );
    }

    #[test]
    fn a_script_can_ask_for_a_sound() {
        let (mut scene, id) = scene_with_script("player.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script(
                "player.lua",
                "function on_update() vela.play_sound('assets/ding.wav', 0.7, true) end",
            )
            .unwrap();
        scripts.bind(&scene);
        let events = scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        assert_eq!(
            events,
            vec![ScriptEvent::PlaySound {
                entity: id,
                clip: "assets/ding.wav".to_owned(),
                volume: 0.7,
                spatial: true,
                position: [1.0, 2.0, 3.0],
            }]
        );
    }

    #[test]
    fn a_script_reads_another_entitys_world_position_and_the_player() {
        let (mut scene, _id) = scene_with_script("player.lua", true);
        let lantern = scene.create_entity("Lantern");
        let Component::Transform(transform) = scene
            .component_mut(lantern, ComponentKind::Transform)
            .unwrap()
        else {
            panic!("the component is not a transform");
        };
        transform.translation = glam::Vec3::new(30.0, 2.0, -40.0);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script(
                "player.lua",
                "function on_update()\n\
                 local l = vela.entity_position(__LANTERN__)\n\
                 _G.lx = l.x\n\
                 _G.lz = l.z\n\
                 local p = vela.player_position()\n\
                 _G.px = p.x\n\
                 end"
                .replace("__LANTERN__", &lantern.raw().to_string())
                .as_str(),
            )
            .unwrap();
        scripts.bind(&scene);
        scripts.set_player_position(Some([1.0, 0.0, 2.0]));
        scripts.update(
            &mut scene,
            0.016,
            0.016,
            &BTreeMap::new(),
            Some([9.0, 9.0, 9.0]),
        );
        let script = scripts.host().get("player.lua").unwrap();
        assert_eq!(script.global("lx"), Some(mlua::Value::Number(30.0)));
        assert_eq!(script.global("lz"), Some(mlua::Value::Number(-40.0)));
        assert_eq!(
            script.global("px"),
            Some(mlua::Value::Number(1.0)),
            "the reported player feed wins over the camera fallback"
        );
    }

    #[test]
    fn a_script_sets_the_objective_and_hint_text() {
        let (mut scene, _id) = scene_with_script("player.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script(
                "player.lua",
                "function on_start()\n\
                 vela.set_objective_text('Walk to the village square')\n\
                 vela.set_hint_text('')\n\
                 end\n\
                 function on_update() vela.set_hint_text('Press E') end",
            )
            .unwrap();
        scripts.bind(&scene);
        scripts.start(&mut scene);
        assert_eq!(scripts.objective_text(), "Walk to the village square");
        assert_eq!(scripts.hint_text(), "");
        scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        assert_eq!(scripts.hint_text(), "Press E");
    }

    #[test]
    fn a_script_asks_for_another_scene() {
        let (mut scene, _id) = scene_with_script("go.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script(
                "go.lua",
                "function on_update() vela.load_scene('scenes/level2.velascene') end",
            )
            .unwrap();
        scripts.bind(&scene);
        let events = scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        assert!(
            events.iter().any(|event| matches!(
                event,
                ScriptEvent::LoadScene { path } if path == "scenes/level2.velascene"
            )),
            "{events:?}"
        );
    }

    #[test]
    fn a_script_saves_a_value_that_the_next_call_loads() {
        let (mut scene, _id) = scene_with_script("player.lua", true);
        let mut scripts = SceneScripts::new();
        scripts
            .add_script(
                "player.lua",
                "function on_start()\n\
                 vela.save('runs', (vela.load('runs') or 0) + 1)\n\
                 end\n\
                 function on_update() vela.log(tostring(vela.load('runs'))) end",
            )
            .unwrap();
        scripts.bind(&scene);
        // The host loaded a previous run.
        let mut saved = BTreeMap::new();
        saved.insert("runs".to_owned(), serde_json::json!(4));
        scripts.set_save_data(saved);
        let events = scripts.start(&mut scene);
        assert!(
            events
                .iter()
                .any(|event| matches!(event, ScriptEvent::SaveValue { key, .. } if key == "runs")),
            "{events:?}"
        );
        assert_eq!(scripts.save_data().get("runs"), Some(&serde_json::json!(5)));
        // The next dispatch already reads the saved value back.
        let events = scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        assert!(
            events
                .iter()
                .any(|event| matches!(event, ScriptEvent::Log(message) if message == "5")),
            "{events:?}"
        );
    }

    #[test]
    fn a_script_lights_another_entity_and_brightens_its_material() {
        let (mut scene, _id) = scene_with_script("player.lua", true);
        let lantern_light = scene.create_entity("Lantern Light");
        scene
            .add_component(
                lantern_light,
                Component::Light(vela_scene::LightComponent {
                    intensity: 0.0,
                    ..Default::default()
                }),
            )
            .expect("the light could be added");
        let orb = scene.create_entity("Lantern Orb");
        scene
            .add_component(
                orb,
                Component::Material(vela_scene::MaterialComponent {
                    emissive: [0.1, 0.1, 0.1],
                    ..Default::default()
                }),
            )
            .expect("the material could be added");
        let mut scripts = SceneScripts::new();
        let source = format!(
            "function on_update()\n\
             vela.set_light_intensity({}, 14.0)\n\
             vela.set_emissive({}, 6.0, 3.4, 1.0)\n\
             end",
            lantern_light.raw(),
            orb.raw()
        );
        scripts.add_script("player.lua", &source).unwrap();
        scripts.bind(&scene);
        let events = scripts.update(&mut scene, 0.016, 0.016, &BTreeMap::new(), None);
        assert!(events.is_empty(), "the script failed: {events:?}");
        let Component::Light(light) = scene
            .component(lantern_light, ComponentKind::Light)
            .unwrap()
        else {
            panic!("the component is not a light");
        };
        assert_eq!(light.intensity, 14.0);
        let Component::Material(material) = scene.component(orb, ComponentKind::Material).unwrap()
        else {
            panic!("the component is not a material");
        };
        assert_eq!(material.emissive, [6.0, 3.4, 1.0]);
    }

    #[test]
    fn the_objective_chain_runs_end_to_end_on_a_fixture_scene() {
        // A miniature of the village objective script (same bindings, same
        // stage machine and texts) driven against a fixture scene: walk to
        // the square, light three lanterns with the interact action, watch
        // the eye brighten, return to the door.
        let (mut scene, _id) = scene_with_script("objective.lua", true);
        let mut lanterns = Vec::new();
        for index in 0..3 {
            let x = index as f32 * 10.0;
            let orb = scene.create_entity("Orb");
            let Component::Transform(transform) =
                scene.component_mut(orb, ComponentKind::Transform).unwrap()
            else {
                panic!("the component is not a transform");
            };
            transform.translation = glam::Vec3::new(x, 2.0, 0.0);
            scene
                .add_component(
                    orb,
                    Component::Material(vela_scene::MaterialComponent {
                        emissive: [0.1, 0.1, 0.1],
                        ..Default::default()
                    }),
                )
                .expect("the material could be added");
            let light = scene.create_entity("Light");
            scene
                .add_component(
                    light,
                    Component::Light(vela_scene::LightComponent {
                        intensity: 0.0,
                        ..Default::default()
                    }),
                )
                .expect("the light could be added");
            lanterns.push((orb, light));
        }
        let eye = scene.create_entity("Eye");
        scene
            .add_component(
                eye,
                Component::Material(vela_scene::MaterialComponent {
                    emissive: [1.6, 0.65, 3.4],
                    ..Default::default()
                }),
            )
            .expect("the material could be added");

        let lantern_rows = lanterns
            .iter()
            .map(|(orb, light)| format!("{{ orb = {}, light = {} }}", orb.raw(), light.raw()))
            .collect::<Vec<_>>()
            .join(", ");
        let source = format!(
            "local LANTERNS = {{ {lantern_rows} }}\n\
             local stage = 'square'\n\
             local lit = 0\n\
             local flags = {{ false, false, false }}\n\
             local function hud(o, h) vela.set_objective_text(o); vela.set_hint_text(h) end\n\
             local function dist(px, pz, tx, tz) return math.sqrt((px-tx)^2 + (pz-tz)^2) end\n\
             function on_start() hud('Walk to the village square', '') end\n\
             function on_update()\n\
               local p = vela.player_position()\n\
               if p == nil then return end\n\
               if stage == 'square' then\n\
                 hud('Walk to the village square', '')\n\
                 if dist(p.x, p.z, 0, 0) < 6.0 then stage = 'lanterns' end\n\
               elseif stage == 'lanterns' then\n\
                 local near = nil\n\
                 for i, l in ipairs(LANTERNS) do\n\
                   if not flags[i] then\n\
                     local o = vela.entity_position(l.orb)\n\
                     if o ~= nil and dist(p.x, p.z, o.x, o.z) < 3.0 then near = i; break end\n\
                   end\n\
                 end\n\
                 if near ~= nil and vela.key_pressed('interact') then\n\
                   flags[near] = true; lit = lit + 1\n\
                   vela.set_light_intensity(LANTERNS[near].light, 14.0)\n\
                   vela.set_emissive(LANTERNS[near].orb, 6.0, 3.4, 1.0)\n\
                   vela.play_sound('assets/audio/bell_chime.wav', 0.8, false)\n\
                 end\n\
                 if lit >= 3 then\n\
                   vela.set_emissive({eye}, 4.8, 1.95, 10.2)\n\
                   stage = 'return'\n\
                 else\n\
                   hud(string.format('Light the lanterns %d/3', lit), near ~= nil and 'Press E' or '')\n\
                 end\n\
               elseif stage == 'return' then\n\
                 hud('Return to the tower door', '')\n\
                 if dist(p.x, p.z, 30, 30) < 4.0 then\n\
                   stage = 'done'\n\
                   hud('The village wakes. (Demo complete)', '')\n\
                 end\n\
               end\n\
             end",
            eye = eye.raw()
        );
        let mut scripts = SceneScripts::new();
        scripts.add_script("objective.lua", &source).unwrap();
        scripts.bind(&scene);
        scripts.start(&mut scene);
        assert_eq!(scripts.objective_text(), "Walk to the village square");

        let no_keys = BTreeMap::new();
        let interact = BTreeMap::from([("interact".to_owned(), 1.0)]);
        let step = |scene: &mut Scene,
                    scripts: &mut SceneScripts,
                    player: [f32; 3],
                    inputs: &BTreeMap<String, f32>| {
            scripts.set_player_position(Some(player));
            let events = scripts.update(scene, 0.016, 0.016, inputs, None);
            assert!(
                events
                    .iter()
                    .all(|event| !matches!(event, ScriptEvent::Diagnostic { .. })),
                "the script failed: {events:?}"
            );
        };

        // Far away: still stage one. At the square: stage two opens.
        step(&mut scene, &mut scripts, [100.0, 0.0, 100.0], &no_keys);
        assert_eq!(scripts.objective_text(), "Walk to the village square");
        step(&mut scene, &mut scripts, [0.0, 0.0, 0.0], &no_keys);
        // The stage flips this frame; its text is set on the next one.
        step(&mut scene, &mut scripts, [0.0, 0.0, 0.0], &no_keys);
        assert_eq!(scripts.objective_text(), "Light the lanterns 0/3");
        assert_eq!(scripts.hint_text(), "Press E");

        // Light all three lanterns; each needs its own press beside it.
        for (index, (orb, light)) in lanterns.iter().enumerate() {
            let x = index as f32 * 10.0;
            step(&mut scene, &mut scripts, [x, 0.0, 0.0], &interact);
            let Component::Light(component) =
                scene.component(*light, ComponentKind::Light).unwrap()
            else {
                panic!("the component is not a light");
            };
            assert_eq!(component.intensity, 14.0, "lantern {index} lit");
            let Component::Material(material) =
                scene.component(*orb, ComponentKind::Material).unwrap()
            else {
                panic!("the component is not a material");
            };
            assert_eq!(material.emissive, [6.0, 3.4, 1.0]);
            if index < 2 {
                assert_eq!(
                    scripts.objective_text(),
                    format!("Light the lanterns {}/3", index + 1)
                );
            }
        }
        // The third light brightens the eye this frame; the return text
        // follows on the next one, as in the generated script.
        step(&mut scene, &mut scripts, [20.0, 0.0, 0.0], &no_keys);
        assert_eq!(scripts.objective_text(), "Return to the tower door");
        let Component::Material(eye_material) =
            scene.component(eye, ComponentKind::Material).unwrap()
        else {
            panic!("the component is not a material");
        };
        assert_eq!(eye_material.emissive, [4.8, 1.95, 10.2]);

        step(&mut scene, &mut scripts, [30.0, 0.0, 30.0], &no_keys);
        assert_eq!(
            scripts.objective_text(),
            "The village wakes. (Demo complete)"
        );
    }

    #[test]
    fn the_generated_village_objective_script_compiles() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../projects/Dark Fantasy Village/scripts/objective.lua");
        let source = std::fs::read_to_string(&path)
            .expect("the generated objective.lua is present (run tools/make_dark_fantasy.py)");
        let diagnostics = crate::diagnose(&source);
        assert!(
            diagnostics.is_empty(),
            "objective.lua must compile: {diagnostics:?}"
        );
        // And it must run against an empty scene without erroring on start.
        let mut scripts = SceneScripts::new();
        scripts.add_script("objective.lua", &source).unwrap();
        let mut scene = Scene::default();
        let events = scripts.start(&mut scene);
        assert!(
            events
                .iter()
                .all(|event| !matches!(event, ScriptEvent::Diagnostic { .. })),
            "on_start failed: {events:?}"
        );
        assert_eq!(scripts.objective_text(), "Walk to the village square");
    }

    #[test]
    fn the_names_of_the_components_match_the_scene_file() {
        assert_eq!(component_kind_name(ComponentKind::Transform), "transform");
        assert_eq!(
            component_kind_name(ComponentKind::AudioSource),
            "audioSource"
        );
        assert_eq!(
            component_kind_name(ComponentKind::WaterVolume),
            "waterVolume"
        );
        assert_eq!(component_kind_name(ComponentKind::Script), "script");
        assert_eq!(component_kind_name(ComponentKind::Terrain), "terrain");
    }

    #[test]
    fn a_scene_file_round_trips_through_the_script() {
        // The properties of a component are the same in the scene file and in the
        // table a script reads.
        let component = Component::Light(vela_scene::LightComponent {
            intensity: 3.0,
            ..Default::default()
        });
        let value = serde_json::to_value(&component).unwrap();
        assert_eq!(value["type"], json!("light"));
        assert!(value["properties"]["intensity"].is_number());
    }
}
