//! Nested scenes: a scene merged into another one when it is played.
//!
//! A [`SceneInstance`] on a scene names another scene file. Editing keeps
//! the link; [`expand_instances`] bakes it at play time by loading the
//! referenced scene (with its own instances expanded first) and appending
//! its entities under fresh ids. Cycles and depth are bounded, and nothing
//! is silently lost: a reference that cannot be expanded stays in the list
//! and is reported as a warning.

use std::collections::BTreeMap;

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::scene::Scene;
use crate::{Component, ComponentKind, Transform};

/// One scene referenced from another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneInstance {
    /// The referenced scene file, project-relative (for example
    /// `scenes/village.velascene`).
    pub scene: String,
    /// Added to the translation of every root entity of the instance.
    #[serde(default)]
    pub offset: [f32; 3],
}

/// What [`expand_instances`] did, and what it could not do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InstanceExpansion {
    /// How many scenes were merged in.
    pub merged: usize,
    /// How many entities the merges added.
    pub entities: usize,
    /// One line per reference that was refused or failed; the reference is
    /// kept in the scene in that case.
    pub warnings: Vec<String>,
}

/// Bakes the [`SceneInstance`] list of `scene` into entities, recursively.
///
/// Each referenced scene is loaded with `loader`, its own instances are
/// expanded first (so nesting works), and every entity is appended with a
/// fresh id, its parent links preserved, and `offset` added to the
/// translation of its root entities. The host scene keeps its own
/// environment and sky; only entities travel.
///
/// A reference is kept in the list (and reported) when the loader returns
/// `None`, when it would form a cycle, or when `max_depth` is reached. The
/// entities of a scene that hit the depth limit are merged without its
/// remaining instances - the warning says so.
pub fn expand_instances(
    scene: &mut Scene,
    loader: &mut dyn FnMut(&str) -> Option<Scene>,
    max_depth: u32,
) -> InstanceExpansion {
    let mut report = InstanceExpansion::default();
    let mut chain = Vec::new();
    expand_into(scene, loader, max_depth, 0, &mut chain, &mut report);
    report
}

fn expand_into(
    scene: &mut Scene,
    loader: &mut dyn FnMut(&str) -> Option<Scene>,
    max_depth: u32,
    depth: u32,
    chain: &mut Vec<String>,
    report: &mut InstanceExpansion,
) {
    if scene.instances.is_empty() {
        return;
    }
    if depth >= max_depth {
        report.warnings.push(format!(
            "instance depth limit ({max_depth}) reached: {} reference(s) left unexpanded (their scenes are not merged)",
            scene.instances.len()
        ));
        return;
    }
    let instances = std::mem::take(&mut scene.instances);
    let mut kept = Vec::new();
    for instance in instances {
        if chain.iter().any(|entry| entry == &instance.scene) {
            report.warnings.push(format!(
                "instance cycle refused: {} -> {}",
                chain.join(" -> "),
                instance.scene
            ));
            kept.push(instance);
            continue;
        }
        let Some(mut source) = loader(&instance.scene) else {
            report.warnings.push(format!(
                "instance scene '{}' could not be loaded",
                instance.scene
            ));
            kept.push(instance);
            continue;
        };
        chain.push(instance.scene.clone());
        expand_into(&mut source, loader, max_depth, depth + 1, chain, report);
        chain.pop();
        report.entities += append_scene(scene, &source, Vec3::from_array(instance.offset));
        report.merged += 1;
    }
    scene.instances = kept;
}

/// Appends every entity of `source` into `scene` with fresh ids, offsetting
/// each root entity by `offset`. Returns how many entities were added.
fn append_scene(scene: &mut Scene, source: &Scene, offset: Vec3) -> usize {
    let mut remap: BTreeMap<vela_core::EntityId, vela_core::EntityId> = BTreeMap::new();
    for record in source.entities.values() {
        remap.insert(record.id, scene.create_entity(&record.name));
    }
    for record in source.entities.values() {
        let new_id = remap[&record.id];
        let new_parent = record.parent.and_then(|parent| remap.get(&parent).copied());
        let _ = scene.set_parent(new_id, new_parent);
        if let Ok(target) = scene.entity_mut(new_id) {
            target.visible = record.visible;
            target.locked = record.locked;
            target.components = record.components.clone();
        }
        if record.parent.is_none() && offset != Vec3::ZERO {
            match scene.component_mut(new_id, ComponentKind::Transform) {
                Ok(Component::Transform(transform)) => transform.translation += offset,
                _ => {
                    let _ = scene.add_component(
                        new_id,
                        Component::Transform(Transform {
                            translation: offset,
                            ..Transform::default()
                        }),
                    );
                }
            }
        }
    }
    source.entities.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PrimitiveKind;

    fn named_scene(name: &str, entities: usize) -> Scene {
        let mut scene = Scene {
            name: name.to_owned(),
            ..Scene::default()
        };
        for index in 0..entities {
            scene.create_entity(format!("{name} {index}"));
        }
        scene
    }

    /// A loader over a fixed table of scenes.
    fn loader(table: Vec<(&'static str, Scene)>) -> impl FnMut(&str) -> Option<Scene> {
        move |path: &str| {
            table
                .iter()
                .find(|(name, _)| *name == path)
                .map(|(_, scene)| scene.clone())
        }
    }

    #[test]
    fn instances_merge_with_an_offset_and_empty_out() {
        let mut host = Scene::default();
        host.create_entity("Host Root");
        host.instances.push(SceneInstance {
            scene: "scenes/child.velascene".to_owned(),
            offset: [10.0, 0.0, -5.0],
        });
        let child = named_scene("Child", 2);
        let mut load = loader(vec![("scenes/child.velascene", child)]);
        let report = expand_instances(&mut host, &mut load, 8);
        assert_eq!(report.merged, 1);
        assert_eq!(report.entities, 2);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert!(host.instances.is_empty(), "a merged reference is consumed");
        assert_eq!(host.entities.len(), 3);
        // Every child root starts at the offset.
        let roots: Vec<Vec3> = host
            .entities
            .values()
            .filter(|entity| entity.parent.is_none() && entity.name != "Host Root")
            .map(
                |entity| match entity.components.get(&ComponentKind::Transform) {
                    Some(Component::Transform(transform)) => transform.translation,
                    _ => panic!("root without transform"),
                },
            )
            .collect();
        assert_eq!(roots, vec![Vec3::new(10.0, 0.0, -5.0); 2]);
        // Expanding again merges nothing.
        let again = expand_instances(&mut host, &mut load, 8);
        assert_eq!((again.merged, again.entities), (0, 0));
        assert_eq!(host.entities.len(), 3);
    }

    #[test]
    fn nested_instances_expand_recursively() {
        let mut a = Scene {
            name: "A".to_owned(),
            ..Scene::default()
        };
        a.create_entity("A Root");
        a.instances.push(SceneInstance {
            scene: "b.velascene".to_owned(),
            offset: [0.0; 3],
        });
        let mut b = named_scene("B", 1);
        b.instances.push(SceneInstance {
            scene: "c.velascene".to_owned(),
            offset: [0.0; 3],
        });
        let c = named_scene("C", 3);
        let mut load = loader(vec![("b.velascene", b), ("c.velascene", c)]);
        let report = expand_instances(&mut a, &mut load, 8);
        assert_eq!(report.merged, 2, "B and C both merged");
        // Every merge counts: C into B (3) and B with C into A (1 + 3).
        assert_eq!(report.entities, 7);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert_eq!(a.entities.len(), 5);
    }

    #[test]
    fn cycles_are_refused_and_reported() {
        let mut a = named_scene("A", 1);
        a.instances.push(SceneInstance {
            scene: "b.velascene".to_owned(),
            offset: [0.0; 3],
        });
        let mut b = named_scene("B", 1);
        b.instances.push(SceneInstance {
            scene: "b.velascene".to_owned(),
            offset: [0.0; 3],
        });
        let mut load = loader(vec![("b.velascene", b)]);
        let report = expand_instances(&mut a, &mut load, 8);
        assert!(
            report
                .warnings
                .iter()
                .any(|warning| warning.contains("cycle")),
            "{:?}",
            report.warnings
        );
        // B merged once; the cycle did not merge it again.
        assert_eq!(report.merged, 1);
        assert_eq!(a.entities.len(), 2);
    }

    #[test]
    fn a_missing_scene_keeps_its_reference() {
        let mut host = Scene::default();
        host.instances.push(SceneInstance {
            scene: "scenes/gone.velascene".to_owned(),
            offset: [0.0; 3],
        });
        let mut load = loader(vec![]);
        let report = expand_instances(&mut host, &mut load, 8);
        assert_eq!(report.merged, 0);
        assert_eq!(host.instances.len(), 1, "the reference is not lost");
        assert!(
            report.warnings[0].contains("could not be loaded"),
            "{:?}",
            report.warnings
        );
    }

    #[test]
    fn the_depth_limit_bounds_expansion() {
        let mut a = named_scene("A", 1);
        a.instances.push(SceneInstance {
            scene: "b.velascene".to_owned(),
            offset: [0.0; 3],
        });
        let mut b = named_scene("B", 1);
        b.instances.push(SceneInstance {
            scene: "c.velascene".to_owned(),
            offset: [0.0; 3],
        });
        let mut c = named_scene("C", 5);
        c.instances.push(SceneInstance {
            scene: "d.velascene".to_owned(),
            offset: [0.0; 3],
        });
        let d = named_scene("D", 5);
        let mut load = loader(vec![
            ("b.velascene", b),
            ("c.velascene", c),
            ("d.velascene", d),
        ]);
        let report = expand_instances(&mut a, &mut load, 2);
        // B at depth 0, C at depth 1, D at depth 2 is refused.
        assert_eq!(report.merged, 2);
        // C into B (5) then B with C into A (1 + 5); D's five are not merged.
        assert_eq!(report.entities, 11, "D's five entities are not merged");
        assert_eq!(a.entities.len(), 7);
        assert!(
            report
                .warnings
                .iter()
                .any(|warning| warning.contains("depth limit")),
            "{:?}",
            report.warnings
        );
    }

    #[test]
    fn the_children_of_a_merged_root_keep_their_parent() {
        let mut source = Scene::default();
        let root = source.create_entity("Source Root");
        let child = source
            .create_entity_with_parent("Source Child", root)
            .unwrap();
        source
            .add_component(
                child,
                Component::Mesh(crate::MeshComponent {
                    primitive: PrimitiveKind::Sphere,
                    ..crate::MeshComponent::default()
                }),
            )
            .unwrap();
        let mut host = Scene::default();
        host.instances.push(SceneInstance {
            scene: "source.velascene".to_owned(),
            offset: [1.0, 2.0, 3.0],
        });
        let mut load = loader(vec![("source.velascene", source)]);
        let report = expand_instances(&mut host, &mut load, 8);
        assert_eq!(report.entities, 2);
        let merged_root = host
            .entities
            .values()
            .find(|entity| entity.name == "Source Root")
            .unwrap();
        let merged_child = host
            .entities
            .values()
            .find(|entity| entity.name == "Source Child")
            .unwrap();
        assert_eq!(merged_child.parent, Some(merged_root.id));
        assert!(merged_child.components.contains_key(&ComponentKind::Mesh));
    }

    #[test]
    fn the_instance_list_round_trips_and_stays_out_when_empty() {
        let mut scene = Scene::default();
        let empty = serde_json::to_string(&scene).unwrap();
        assert!(!empty.contains("instances"), "empty list is not written");
        scene.instances.push(SceneInstance {
            scene: "scenes/child.velascene".to_owned(),
            offset: [1.0, 2.0, 3.0],
        });
        let json = serde_json::to_string(&scene).unwrap();
        let read: Scene = serde_json::from_str(&json).unwrap();
        assert_eq!(read.instances, scene.instances);
        // An old file without the field loads with no instances.
        let read: Scene = serde_json::from_str(&empty).unwrap();
        assert!(read.instances.is_empty());
    }
}
