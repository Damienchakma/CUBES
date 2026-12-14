//! Prefabs: reusable subtrees saved as their own scene files.
//!
//! A prefab is just a scene whose root entity is the prefab root. Making
//! one copies a subtree out with remapped ids; instantiating one copies it
//! into another scene with fresh ids, so any number of instances can share
//! the same source. Instances are baked copies (the link back to the source
//! is the file the user chose), which keeps loading simple and makes the
//! editor/runtime behaviour identical everywhere.

use std::collections::BTreeMap;

use glam::Vec3;
use vela_core::EntityId;

use crate::scene::Scene;
use crate::{Component, ComponentKind};

/// Copies the subtree rooted at `root` into a standalone scene.
///
/// Ids are remapped to a dense 1..=n range preserving the source order;
/// the root's parent link is dropped. Returns `None` when `root` is not in
/// the scene.
pub fn collect_subtree(scene: &Scene, root: EntityId) -> Option<Scene> {
    if !scene.entities.contains_key(&root) {
        return None;
    }
    // Breadth-first collection so parents always precede children.
    let mut order: Vec<EntityId> = Vec::new();
    let mut queue = vec![root];
    let mut seen = std::collections::HashSet::new();
    seen.insert(root);
    while let Some(id) = queue.first().copied().filter(|_| !queue.is_empty()) {
        queue.remove(0);
        order.push(id);
        for entity in scene.entities.values() {
            if entity.parent == Some(id) && seen.insert(entity.id) {
                queue.push(entity.id);
            }
        }
    }
    let mut remap: BTreeMap<EntityId, EntityId> = BTreeMap::new();
    for (index, old_id) in order.iter().enumerate() {
        remap.insert(*old_id, EntityId(index as u64 + 1));
    }
    let mut prefab = Scene {
        name: scene
            .entity(root)
            .map(|entity| entity.name.clone())
            .unwrap_or_default(),
        ..Scene::default()
    };
    for old_id in &order {
        let record = &scene.entities[old_id];
        let new_id = remap[old_id];
        prefab.create_entity(&record.name);
        // create_entity allocated ids sequentially from 1, which is exactly
        // the remap; assert the correspondence by construction order.
        debug_assert_eq!(new_id.raw(), prefab.next_entity_id - 1);
        let parent = record.parent.and_then(|parent| remap.get(&parent).copied());
        let _ = prefab.set_parent(new_id, parent);
        let cloned = record.clone();
        if let Ok(target) = prefab.entity_mut(new_id) {
            target.visible = cloned.visible;
            target.locked = cloned.locked;
            target.components = cloned.components.clone();
        }
    }
    Some(prefab)
}

/// Appends every entity of `prefab` into `scene` under `parent`, assigning
/// fresh ids and offsetting the prefab root's local translation by
/// `offset`. Returns the new root entity id.
pub fn append_prefab(
    scene: &mut Scene,
    prefab: &Scene,
    parent: Option<EntityId>,
    offset: Vec3,
) -> Option<EntityId> {
    let prefab_root = prefab
        .entities
        .values()
        .find(|entity| entity.parent.is_none())
        .map(|entity| entity.id)?;
    // Parent-before-child order (breadth-first), same walk as collect.
    let mut order: Vec<EntityId> = Vec::new();
    let mut queue = vec![prefab_root];
    let mut seen = std::collections::HashSet::new();
    seen.insert(prefab_root);
    while !queue.is_empty() {
        let id = queue.remove(0);
        order.push(id);
        for entity in prefab.entities.values() {
            if entity.parent == Some(id) && seen.insert(entity.id) {
                queue.push(entity.id);
            }
        }
    }
    let mut remap: BTreeMap<EntityId, EntityId> = BTreeMap::new();
    for old_id in &order {
        let record = &prefab.entities[old_id];
        let new_id = scene.create_entity(&record.name);
        remap.insert(*old_id, new_id);
    }
    let mut new_root = None;
    for old_id in &order {
        let record = &prefab.entities[old_id];
        let new_id = remap[old_id];
        if *old_id == prefab_root {
            new_root = Some(new_id);
        }
        let new_parent = record
            .parent
            .and_then(|old_parent| remap.get(&old_parent).copied())
            .or(if *old_id == prefab_root { parent } else { None });
        let _ = scene.set_parent(new_id, new_parent);
        if let Ok(target) = scene.entity_mut(new_id) {
            target.visible = record.visible;
            target.locked = record.locked;
            target.components = record.components.clone();
        }
        if *old_id == prefab_root
            && offset != Vec3::ZERO
            && let Ok(Component::Transform(transform)) =
                scene.component_mut(new_id, ComponentKind::Transform)
        {
            transform.translation += offset;
        }
    }
    new_root
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MeshComponent, PrimitiveKind};

    fn demo_scene() -> (Scene, EntityId, EntityId) {
        let mut scene = Scene::default();
        let root = scene.create_entity("Tree");
        let trunk = scene.create_entity_with_parent("Trunk", root).unwrap();
        scene
            .add_component(
                trunk,
                Component::Mesh(MeshComponent {
                    primitive: PrimitiveKind::Cylinder,
                    ..MeshComponent::default()
                }),
            )
            .unwrap();
        let canopy = scene.create_entity_with_parent("Canopy", root).unwrap();
        scene
            .add_component(
                canopy,
                Component::Mesh(MeshComponent {
                    primitive: PrimitiveKind::Sphere,
                    ..MeshComponent::default()
                }),
            )
            .unwrap();
        let other = scene.create_entity("Unrelated");
        (scene, root, other)
    }

    #[test]
    fn collect_subtree_copies_only_the_subtree_with_fresh_ids() {
        let (scene, root, other) = demo_scene();
        let prefab = collect_subtree(&scene, root).expect("root exists");
        assert_eq!(prefab.entities.len(), 3);
        assert!(!prefab.entities.contains_key(&other));
        let prefab_root = prefab
            .entities
            .values()
            .find(|entity| entity.parent.is_none())
            .expect("one root");
        assert_eq!(prefab_root.name, "Tree");
        let children: Vec<_> = prefab
            .entities
            .values()
            .filter(|entity| entity.parent == Some(prefab_root.id))
            .collect();
        assert_eq!(children.len(), 2);
        // The original scene is untouched.
        assert_eq!(scene.entities.len(), 4);
        assert!(collect_subtree(&scene, EntityId(9999)).is_none());
    }

    #[test]
    fn append_prefab_remaps_ids_and_offsets_the_root() {
        let (scene, root, _) = demo_scene();
        let prefab = collect_subtree(&scene, root).unwrap();
        let mut target = Scene::default();
        let host = target.create_entity("Host");
        let new_root = append_prefab(&mut target, &prefab, Some(host), Vec3::new(5.0, 0.0, -2.0))
            .expect("append works");
        assert_ne!(new_root, host);
        let root_record = target.entity(new_root).unwrap();
        assert_eq!(root_record.parent, Some(host));
        let Component::Transform(transform) = target
            .component(new_root, ComponentKind::Transform)
            .unwrap()
        else {
            panic!("root has no transform");
        };
        assert_eq!(transform.translation, Vec3::new(5.0, 0.0, -2.0));
        // Children kept their parent link inside the instance.
        let children = target
            .entities
            .values()
            .filter(|entity| entity.parent == Some(new_root))
            .count();
        assert_eq!(children, 2);
        // A second instantiation gets fresh ids again.
        let second = append_prefab(&mut target, &prefab, None, Vec3::ZERO).unwrap();
        assert_ne!(second, new_root);
        assert_eq!(target.entities.len(), 1 + 3 + 3);
    }
}
