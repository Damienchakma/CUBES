//! The index of the hierarchy of the scene.
//!
//! The forest scene has 113,703 entities. Building the child index of that tree
//! every frame cost more than the rest of the editor put together, so the index
//! is built once and kept until the hierarchy of the scene changes.
//!
//! The scene carries a number that changes whenever an entity is created, deleted
//! or moved. The index remembers that number and is rebuilt when it changes.

use std::collections::HashMap;

use vela_core::EntityId;
use vela_scene::Scene;

/// The children of every node of the tree, and the names the search uses.
#[derive(Clone, Debug, Default)]
pub struct HierarchyIndex {
    /// The scene the index was built from.
    scene_id: u64,
    /// The revision of the scene the index was built from.
    revision: u64,
    /// The number of entities of the scene the index was built from.
    entity_count: usize,
    /// The children of every node, in the order the entities were created.
    children: HashMap<Option<EntityId>, Vec<EntityId>>,
    /// The lower-case name of every node, so the search does not lower-case the
    /// name of 113,703 entities every frame.
    names: HashMap<EntityId, String>,
}

impl HierarchyIndex {
    /// Builds the index of a scene.
    pub fn build(scene: &Scene) -> Self {
        let mut children: HashMap<Option<EntityId>, Vec<EntityId>> = HashMap::new();
        let mut names = HashMap::with_capacity(scene.entities.len());
        for entity in scene.entities.values() {
            children.entry(entity.parent).or_default().push(entity.id);
            names.insert(entity.id, entity.name.to_ascii_lowercase());
        }
        Self {
            scene_id: scene.scene_id,
            revision: scene.hierarchy_revision,
            entity_count: scene.entities.len(),
            children,
            names,
        }
    }

    /// Whether the index was built from the given scene.
    ///
    /// The identity of the scene catches the case where one scene is replaced by
    /// another, the revision catches a change of the tree, and the count catches
    /// an entity that was added or removed.
    pub fn matches(&self, scene: &Scene) -> bool {
        self.scene_id == scene.scene_id
            && self.revision == scene.hierarchy_revision
            && self.entity_count == scene.entities.len()
    }

    /// The children of a node.
    pub fn children(&self, parent: Option<EntityId>) -> &[EntityId] {
        self.children
            .get(&parent)
            .map(|ids| ids.as_slice())
            .unwrap_or(&[])
    }

    /// Whether a node has children.
    pub fn has_children(&self, id: EntityId) -> bool {
        self.children.contains_key(&Some(id))
    }

    /// The node and everything below it.
    ///
    /// The place of a child in the world is the place of its parent multiplied by
    /// its own transform, so a change of a parent moves every child below it. A
    /// tool that keeps the world-space bounds of the meshes has to rebuild the
    /// bounds of all of them.
    pub fn with_descendants(&self, id: EntityId) -> Vec<EntityId> {
        let mut all = vec![id];
        let mut next = 0;
        while next < all.len() {
            let current = all[next];
            next += 1;
            all.extend_from_slice(self.children(Some(current)));
        }
        all
    }

    /// The lower-case name of a node.
    pub fn name(&self, id: EntityId) -> &str {
        self.names.get(&id).map(|name| name.as_str()).unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vela_scene::Component;

    fn scene_with_tree() -> Scene {
        let mut scene = Scene::default();
        let root = scene.create_entity("Root");
        let child = scene
            .create_entity_with_parent("Child", root)
            .expect("child");
        scene
            .create_entity_with_parent("Grandchild", child)
            .expect("grandchild");
        scene.create_entity("Other root");
        scene
    }

    #[test]
    fn the_index_holds_the_children_of_every_node() {
        let scene = scene_with_tree();
        let index = HierarchyIndex::build(&scene);
        assert_eq!(index.names.len(), 4);
        assert_eq!(index.children(None).len(), 2);
        let root = scene.entities.keys().next().copied().unwrap();
        assert_eq!(index.children(Some(root)).len(), 1);
        assert!(index.has_children(root));
    }

    #[test]
    fn the_index_holds_a_node_and_everything_below_it() {
        // A child moves with its parent, so the world-space bounds of everything
        // below a moved node have to be rebuilt.
        let mut scene = scene_with_tree();
        let index = HierarchyIndex::build(&scene);
        let root = scene.entities.keys().next().copied().unwrap();
        let all = index.with_descendants(root);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0], root);
        assert!(all.contains(&scene.entities.keys().nth(1).copied().unwrap()));

        // A node without children only holds itself.
        let alone = scene.create_entity("Alone");
        let index = HierarchyIndex::build(&scene);
        assert_eq!(index.with_descendants(alone), vec![alone]);
    }

    #[test]
    fn the_index_is_the_same_after_it_is_built_again() {
        let scene = scene_with_tree();
        let first = HierarchyIndex::build(&scene);
        let second = HierarchyIndex::build(&scene);
        assert!(first.matches(&scene));
        assert!(second.matches(&scene));
        assert_eq!(first.children(None), second.children(None));
    }

    #[test]
    fn the_index_does_not_match_after_a_node_is_added() {
        let mut scene = scene_with_tree();
        let index = HierarchyIndex::build(&scene);
        scene.create_entity("New");
        assert!(!index.matches(&scene));
    }

    #[test]
    fn the_index_does_not_match_after_a_node_is_moved() {
        let mut scene = scene_with_tree();
        let index = HierarchyIndex::build(&scene);
        // The two roots are moved under each other. The roots have no children of
        // their own that could make a cycle.
        let roots: Vec<EntityId> = scene
            .entities
            .values()
            .filter(|entity| entity.parent.is_none())
            .map(|entity| entity.id)
            .collect();
        assert_eq!(roots.len(), 2);
        scene
            .set_parent(roots[0], Some(roots[1]))
            .expect("reparent");
        assert!(!index.matches(&scene));
    }

    #[test]
    fn the_index_does_not_match_after_a_node_is_deleted() {
        let mut scene = scene_with_tree();
        let index = HierarchyIndex::build(&scene);
        let root = scene.entities.keys().next().copied().unwrap();
        scene.delete_entity(root).expect("delete");
        assert!(!index.matches(&scene));
    }

    #[test]
    fn the_index_does_not_match_after_the_scene_is_replaced() {
        let scene = scene_with_tree();
        let index = HierarchyIndex::build(&scene);
        // Another scene with the same number of entities and the same revision is
        // a different tree, so the index of the first one must not be used.
        let mut other = Scene::default();
        for name in ["A", "B", "C", "D"] {
            other.create_entity(name);
        }
        assert_eq!(other.entities.len(), scene.entities.len());
        assert_ne!(other.scene_id, scene.scene_id);
        assert!(!index.matches(&other));
    }

    #[test]
    fn a_copy_of_a_scene_keeps_the_index_valid() {
        // A copy is the same scene, so the index still belongs to it.
        let scene = scene_with_tree();
        let index = HierarchyIndex::build(&scene);
        let copy = scene.clone();
        assert_eq!(copy.scene_id, scene.scene_id);
        assert!(index.matches(&copy));
        // A change in the copy is not a change in the original.
        let mut copy = copy;
        copy.create_entity("New");
        assert!(!index.matches(&copy));
        assert!(index.matches(&scene));
    }

    #[test]
    fn the_names_are_lower_case() {
        let scene = scene_with_tree();
        let index = HierarchyIndex::build(&scene);
        for id in scene.entities.keys() {
            assert_eq!(index.name(*id), index.name(*id).to_ascii_lowercase());
        }
    }

    #[test]
    fn the_index_survives_a_change_of_a_component() {
        // A component is not part of the hierarchy, so the index stays valid.
        let mut scene = scene_with_tree();
        let index = HierarchyIndex::build(&scene);
        let id = scene.entities.keys().next().copied().unwrap();
        scene
            .add_component(
                id,
                Component::Script(vela_scene::ScriptComponent {
                    path: "player.lua".to_owned(),
                    enabled: true,
                }),
            )
            .expect("component");
        assert!(index.matches(&scene));
    }
}
