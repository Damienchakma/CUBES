//! The bridge between the scene of the engine and the physics world.
//!
//! The world of the runtime and the world of the editor's play mode have to be
//! the same world: the bodies, the floor, the timestep and the write-back of
//! the transforms. The bridge holds both, so the two callers cannot drift
//! apart.
//!
//! One scene that carries physics components becomes one [`ScenePhysics`]. The
//! bodies are built from the components, the world is stepped by [`step`],
//! and the transforms of the moving bodies are written back into the scene.
//! The write-back goes through `Scene::component_mut`, so the scene marks the
//! entities that moved as changed and whoever tracks the scene sees them.

use crate::{Body, BodyId, PhysicsEvent, PhysicsWorld, Shape};
use glam::Vec3;
use vela_core::EntityId;
use vela_scene::{BodyType, Component, ComponentKind, Scene};

/// The height of the floor that a scene gets when it declares no floor of its
/// own, in metres.
///
/// A scene without a body that stands still would let everything fall forever,
/// so the bridge gives it a floor to land on.
pub const DEFAULT_FLOOR_Y: f32 = -1.0;

/// The physics world of one scene, and the bodies that belong to its entities.
pub struct ScenePhysics {
    world: PhysicsWorld,
    entities: Vec<(EntityId, BodyId)>,
}

impl ScenePhysics {
    /// Builds the physics world of a scene.
    ///
    /// Every entity that carries a physics component becomes a body. A scene
    /// that declares no body that stands still gets a floor at
    /// [`DEFAULT_FLOOR_Y`], so that the behaviour of the runtime — things fall
    /// down and land on a floor — keeps working.
    pub fn bind(scene: &Scene) -> Self {
        let mut bridge = Self {
            world: PhysicsWorld::default(),
            entities: Vec::new(),
        };
        let mut has_static = false;
        for entity in scene.entities.values() {
            let Some(Component::Physics(physics)) = entity.components.get(&ComponentKind::Physics)
            else {
                continue;
            };
            let mut body = Body::new(0, Shape::from_collider(&physics.collider));
            body.body_type = physics.body_type;
            body.mass = physics.mass.max(0.0);
            body.friction = physics.friction.clamp(0.0, 1.0);
            body.restitution = physics.restitution.clamp(0.0, 1.0);
            body.is_trigger = physics.is_trigger;
            body.layer = physics.layer;
            body.mask = physics.mask;
            if let Some(Component::Transform(transform)) =
                entity.components.get(&ComponentKind::Transform)
            {
                body.position = transform.translation;
                body.rotation = transform.rotation;
            }
            if physics.body_type == BodyType::Static {
                has_static = true;
            }
            let id = bridge.world.add(body);
            bridge.entities.push((entity.id, id));
        }
        if !has_static {
            let mut floor = Body::new(
                0,
                Shape::Box {
                    half_extents: Vec3::new(500.0, 0.5, 500.0),
                },
            );
            floor.body_type = BodyType::Static;
            floor.position = Vec3::new(0.0, DEFAULT_FLOOR_Y - 0.5, 0.0);
            bridge.world.add(floor);
        }
        bridge
    }

    /// The world, for the queries of a caller: raycasts, overlaps, bodies.
    pub fn world(&self) -> &PhysicsWorld {
        &self.world
    }

    /// The entity of every body that came from the scene.
    pub fn entities(&self) -> &[(EntityId, BodyId)] {
        &self.entities
    }

    /// Advances the world and writes the moving bodies back into the scene.
    ///
    /// The write-back marks the entities as changed, so the tracking of the
    /// scene sees them. Static bodies are left alone: the scene owns them and
    /// the world only reads their place. The list that comes back holds the
    /// entities whose transform changed, in the order of the bodies. A body
    /// whose transform did not change is not reported, so a scene at rest
    /// marks nothing.
    pub fn step(&mut self, delta: f32, scene: &mut Scene) -> Vec<EntityId> {
        let mut moved = Vec::new();
        if self.entities.is_empty() {
            return moved;
        }
        // External writes win once: scripts, animation and the editor move
        // transforms directly, so pull them into the bodies (with velocity
        // zeroed on teleport) before advancing — otherwise the solver would
        // silently overwrite a script's teleport with the body's old path.
        let written: Vec<(EntityId, glam::Vec3, glam::Quat)> = self
            .entities
            .iter()
            .filter_map(|(entity, _)| {
                let transform = scene
                    .entity(*entity)
                    .ok()?
                    .components
                    .get(&ComponentKind::Transform)?;
                let Component::Transform(transform) = transform else {
                    return None;
                };
                Some((*entity, transform.translation, transform.rotation))
            })
            .collect();
        for (entity, position, rotation) in written {
            let Some(body_id) = self
                .entities
                .iter()
                .find(|(candidate, _)| *candidate == entity)
                .map(|(_, body_id)| *body_id)
            else {
                continue;
            };
            if let Some(body) = self.world.body_mut(body_id)
                && (body.position != position || body.rotation != rotation)
            {
                body.position = position;
                body.rotation = rotation;
                body.linear_velocity = glam::Vec3::ZERO;
                body.angular_velocity = glam::Vec3::ZERO;
                body.sleeping = false;
                body.still_time = 0.0;
            }
        }
        self.world.advance(delta);
        for (entity, body_id) in self.entities.clone() {
            let Some(body) = self.world.body(body_id) else {
                continue;
            };
            if body.body_type == BodyType::Static {
                continue;
            }
            let position = body.position;
            let rotation = body.rotation;
            let Ok(Component::Transform(transform)) =
                scene.component_mut(entity, ComponentKind::Transform)
            else {
                continue;
            };
            if transform.translation == position && transform.rotation == rotation {
                continue;
            }
            transform.translation = position;
            transform.rotation = rotation;
            moved.push(entity);
        }
        moved
    }

    /// The events that the world collected: triggers and contacts.
    pub fn take_events(&mut self) -> Vec<PhysicsEvent> {
        self.world.take_events()
    }

    /// How many bodies the world holds, the ones of the scene included.
    pub fn len(&self) -> usize {
        self.world.len()
    }

    /// Whether the world holds no body at all.
    pub fn is_empty(&self) -> bool {
        self.world.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vela_scene::{ColliderShape, PhysicsComponent, Transform};

    fn crate_at(y: f32) -> (Scene, EntityId) {
        let mut scene = Scene::default();
        let id = scene.create_entity("Crate");
        let _ = scene.add_component(
            id,
            Component::Transform(Transform {
                translation: Vec3::new(0.0, y, 0.0),
                ..Default::default()
            }),
        );
        let _ = scene.add_component(
            id,
            Component::Physics(PhysicsComponent {
                collider: ColliderShape::Box {
                    half_extents: [0.5, 0.5, 0.5],
                },
                ..Default::default()
            }),
        );
        (scene, id)
    }

    fn static_floor() -> PhysicsComponent {
        PhysicsComponent {
            body_type: BodyType::Static,
            collider: ColliderShape::Box {
                half_extents: [20.0, 0.5, 20.0],
            },
            ..Default::default()
        }
    }

    #[test]
    fn every_physics_entity_gets_a_body() {
        let (mut scene, _) = crate_at(2.0);
        let ground = scene.create_entity("Ground");
        let _ = scene.add_component(ground, Component::Physics(static_floor()));
        let bridge = ScenePhysics::bind(&scene);
        assert_eq!(bridge.entities().len(), 2, "one body per physics entity");
        assert_eq!(
            bridge.len(),
            2,
            "no floor is invented when the scene has one"
        );
    }

    #[test]
    fn a_scene_without_a_floor_gets_one() {
        let (scene, _) = crate_at(2.0);
        let bridge = ScenePhysics::bind(&scene);
        assert_eq!(bridge.entities().len(), 1);
        assert_eq!(bridge.len(), 2, "the invented floor is in the world");
        let floor = bridge
            .world()
            .bodies()
            .find(|body| body.body_type == BodyType::Static)
            .expect("the world has to hold the invented floor");
        assert!((floor.position.y - (DEFAULT_FLOOR_Y - 0.5)).abs() < 1e-4);
    }

    #[test]
    fn a_scene_with_a_floor_gets_no_invented_one() {
        let mut scene = Scene::default();
        let ground = scene.create_entity("Ground");
        let _ = scene.add_component(ground, Component::Physics(static_floor()));
        let bridge = ScenePhysics::bind(&scene);
        assert_eq!(bridge.len(), 1, "the floor of the scene is the only body");
    }

    #[test]
    fn the_write_back_moves_the_scene_and_marks_the_entity() {
        let (mut scene, id) = crate_at(2.0);
        let mut bridge = ScenePhysics::bind(&scene);
        scene.take_changed_entities();
        let moved = bridge.step(1.0, &mut scene);
        assert_eq!(moved, vec![id], "the crate is the only body that moved");
        let Ok(Component::Transform(transform)) = scene.component(id, ComponentKind::Transform)
        else {
            panic!("the crate keeps its transform");
        };
        assert!(
            transform.translation.y < 2.0,
            "the crate fell: it is at {:?}",
            transform.translation
        );
        let changed = scene.take_changed_entities();
        assert!(
            changed.ids.contains(&id),
            "the moved entity has to be marked as changed"
        );
    }

    #[test]
    fn a_world_without_a_moving_body_marks_nothing() {
        let mut scene = Scene::default();
        let ground = scene.create_entity("Ground");
        let _ = scene.add_component(ground, Component::Physics(static_floor()));
        let mut bridge = ScenePhysics::bind(&scene);
        scene.take_changed_entities();
        let moved = bridge.step(1.0 / 60.0, &mut scene);
        assert!(moved.is_empty(), "a static body never moves");
        assert!(scene.take_changed_entities().is_empty());
    }

    #[test]
    fn a_scene_without_physics_steps_without_work() {
        let scene = Scene::default();
        let mut bridge = ScenePhysics::bind(&scene);
        let mut scene = scene;
        // A scene without a body gets the invented floor, so the world is not
        // empty — but nothing in it belongs to the scene.
        assert_eq!(bridge.len(), 1, "only the invented floor is in the world");
        assert!(bridge.entities().is_empty(), "no body came from the scene");
        assert!(bridge.step(1.0 / 60.0, &mut scene).is_empty());
        assert!(scene.take_changed_entities().is_empty());
    }
}
