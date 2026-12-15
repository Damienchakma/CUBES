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
            apply_commands(scene, &name, &context.commands, &mut events);
        }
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
            apply_commands(scene, &binding.script, &context.commands, &mut events);
        }
        events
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
