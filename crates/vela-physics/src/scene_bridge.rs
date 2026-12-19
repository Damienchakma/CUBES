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
//!
//! Bodies live in **world space**, exactly where the renderer draws the
//! entity: the bridge reads `Scene::world_transform` — the same composition
//! of parent and local transforms the renderer and the snapshot use — and
//! decomposes it into a position and a rotation for the body. A collider
//! parented under a translated or turned group therefore lands on the
//! rendered part, not at its house-relative local place. The physics world
//! represents a body's turn directly (`Body::rotation` turns the box axes,
//! the capsule chain and the ray tests), so a rotated parent gives a
//! rotated oriented body, never an axis-aligned approximation.
//!
//! The scale component of the decomposed world matrix is deliberately
//! discarded, as it always was for an entity's own scale: collider shapes
//! are authored in world metres (the half extents are half the entity's
//! world size), while a mesh entity's scale is how the renderer sizes the
//! primitive. Folding scale into the shape would size every generated
//! collider twice over. A scaled parent still moves a child's centre (the
//! world matrix carries it), but it does not resize the child's collider;
//! generators keep parents scale-free ([1, 1, 1]) by convention.

use crate::{Body, BodyId, PhysicsEvent, PhysicsWorld, Shape};
use glam::{Mat4, Quat, Vec3};
use vela_core::EntityId;
use vela_scene::{BodyType, Component, ComponentKind, Scene};

/// How far a parented body's world position may sit from the position the
/// scene reports and still count as the same place: one millimetre, squared.
///
/// Writing a moving body back converts through the inverse of its parent's
/// world matrix and reading it back composes the matrices again, so the
/// round trip is exact only up to float noise. Without this tolerance a
/// parented dynamic body would look teleported on every step and have its
/// velocity zeroed by the pull-in below. Unparented entities keep the old
/// exact comparison.
const PARENTED_POSITION_TOLERANCE_SQ: f32 = 1e-6;

/// The rotation counterpart of [`PARENTED_POSITION_TOLERANCE_SQ`], as the
/// largest component difference between two quaternions that still counts
/// as the same turn.
const PARENTED_ROTATION_TOLERANCE: f32 = 1e-4;

/// The position and rotation of an entity in world space, from
/// `Scene::world_transform` with the scale component discarded (see the
/// module note on scale). `None` when the entity or an ancestor is missing.
fn world_position_rotation(scene: &Scene, entity: EntityId) -> Option<(Vec3, Quat)> {
    let world = scene.world_transform(entity).ok()?;
    let (_, rotation, translation) = world.to_scale_rotation_translation();
    Some((translation, rotation))
}

/// The inverse of [`world_position_rotation`]: the local translation and
/// rotation a body at the given world place needs under a parent with the
/// given world matrix. This mirrors the runtime character controller's
/// conversion (`world_to_local_transform` in `vela-runtime`), so a moving
/// parented body is written back in the same parent-local space its
/// transform is authored in, instead of having world coordinates stamped
/// into its local fields.
fn local_position_rotation(
    parent_world: Mat4,
    world_position: Vec3,
    world_rotation: Quat,
) -> (Vec3, Quat) {
    let world = Mat4::from_rotation_translation(world_rotation, world_position);
    let local = parent_world.inverse() * world;
    let (_, rotation, translation) = local.to_scale_rotation_translation();
    (translation, rotation)
}

/// Whether two places are the same. Unparented entities compare exactly, as
/// they always have; parented ones allow the round-trip tolerance above.
fn same_place(
    first_position: Vec3,
    first_rotation: Quat,
    second_position: Vec3,
    second_rotation: Quat,
    parented: bool,
) -> bool {
    if parented {
        (first_position - second_position).length_squared() <= PARENTED_POSITION_TOLERANCE_SQ
            && first_rotation.abs_diff_eq(second_rotation, PARENTED_ROTATION_TOLERANCE)
    } else {
        first_position == second_position && first_rotation == second_rotation
    }
}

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
    /// Every entity that carries a physics component becomes a body, placed
    /// at its **world** transform (`Scene::world_transform`, the renderer's
    /// composition), so a collider under a moved or turned group lands on
    /// the part the renderer draws. The shape's extents come from the
    /// collider alone — they are authored in world metres and the transform
    /// scale is not folded in (see the module note). A scene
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
            if let Some((position, rotation)) = world_position_rotation(scene, entity.id) {
                body.position = position;
                body.rotation = rotation;
            } else if let Some(Component::Transform(transform)) =
                entity.components.get(&ComponentKind::Transform)
            {
                // No resolvable world transform (a missing ancestor): fall
                // back to the entity's own local place, as before.
                body.position = transform.translation;
                body.rotation = transform.rotation;
            }
            if physics.body_type == BodyType::Static {
                has_static = true;
            }
            let id = bridge.world.add(body);
            bridge.entities.push((entity.id, id));
        }
        // Joints between the bodies, once every body exists. A joint whose
        // target has no body (or is the entity itself) is ignored.
        for entity in scene.entities.values() {
            let Some(Component::Joint(joint)) = entity.components.get(&ComponentKind::Joint) else {
                continue;
            };
            let (Some(first), Some(second)) =
                (bridge.body_of(entity.id), bridge.body_of(joint.target))
            else {
                continue;
            };
            if first == second {
                continue;
            }
            let kind = match joint.joint_type {
                vela_scene::JointType::Ball => crate::JointKind::Ball,
                vela_scene::JointType::Hinge => crate::JointKind::Hinge {
                    axis: Vec3::from_array(joint.axis).normalize_or_zero(),
                },
                vela_scene::JointType::Spring => crate::JointKind::Spring {
                    stiffness: joint.stiffness.max(0.0),
                    damping: joint.damping.clamp(0.0, 1.0),
                },
                vela_scene::JointType::Distance => crate::JointKind::Distance {
                    length: joint.length.max(0.0),
                },
            };
            let mut constraint = crate::Joint::new(first, second, kind);
            constraint.first_anchor = Vec3::from_array(joint.anchor);
            constraint.second_anchor = Vec3::from_array(joint.target_anchor);
            bridge.world.add_joint(constraint);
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

    /// The body of one scene entity, when it has one.
    fn body_of(&self, entity: EntityId) -> Option<BodyId> {
        self.entities
            .iter()
            .find(|(candidate, _)| *candidate == entity)
            .map(|(_, body)| *body)
    }

    /// The entity of every body that came from the scene.
    pub fn entities(&self) -> &[(EntityId, BodyId)] {
        &self.entities
    }

    /// The world, for a system that adds or removes bodies at runtime (a
    /// ragdoll, a spawned object).
    pub fn world_mut(&mut self) -> &mut PhysicsWorld {
        &mut self.world
    }

    /// Advances the world and writes the moving bodies back into the scene.
    ///
    /// Both directions speak world space: external writes are read through
    /// `Scene::world_transform` (so moving a parent moves its bodies), and a
    /// moving body's world place is converted back into its parent's space
    /// before it is written into the entity's local transform — the same
    /// conversion the runtime character controller makes. The write-back
    /// marks the entities as changed, so the tracking of the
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
        // The read is the entity's world transform, not its local fields:
        // a script (or the editor) moving a parent group moves the bodies
        // under it too, and a body whose entity never moved still matches
        // its world place instead of being teleported back to local
        // coordinates on every step.
        let written: Vec<(EntityId, Vec3, Quat, bool)> = self
            .entities
            .iter()
            .filter_map(|(entity, _)| {
                let (position, rotation) = world_position_rotation(scene, *entity)?;
                let parented = scene.entity(*entity).ok()?.parent.is_some();
                Some((*entity, position, rotation, parented))
            })
            .collect();
        for (entity, position, rotation, parented) in written {
            let Some(body_id) = self
                .entities
                .iter()
                .find(|(candidate, _)| *candidate == entity)
                .map(|(_, body_id)| *body_id)
            else {
                continue;
            };
            if let Some(body) = self.world.body_mut(body_id)
                && !same_place(body.position, body.rotation, position, rotation, parented)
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
            // The body's place is world space; the entity's transform is
            // parent-local. Convert through the parent's world matrix so a
            // parented body keeps its local fields (and its authored scale,
            // which the write-back never touches) instead of being stamped
            // with world coordinates.
            let parent = scene.entity(entity).ok().and_then(|record| record.parent);
            let (local_position, local_rotation, parented) = match parent {
                Some(parent) => {
                    let Ok(parent_world) = scene.world_transform(parent) else {
                        continue;
                    };
                    let (local_position, local_rotation) =
                        local_position_rotation(parent_world, position, rotation);
                    if !local_position.is_finite() || !local_rotation.is_finite() {
                        // A singular parent world has no inverse to convert
                        // through; leave the entity where it is.
                        continue;
                    }
                    (local_position, local_rotation, true)
                }
                None => (position, rotation, false),
            };
            let Ok(Component::Transform(current)) =
                scene.component(entity, ComponentKind::Transform)
            else {
                continue;
            };
            let current = *current;
            if same_place(
                current.translation,
                current.rotation,
                local_position,
                local_rotation,
                parented,
            ) {
                continue;
            }
            let Ok(Component::Transform(transform)) =
                scene.component_mut(entity, ComponentKind::Transform)
            else {
                continue;
            };
            transform.translation = local_position;
            transform.rotation = local_rotation;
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

    fn set_transform(
        scene: &mut Scene,
        id: EntityId,
        translation: Vec3,
        rotation: Quat,
        scale: Vec3,
    ) {
        let _ = scene.add_component(
            id,
            Component::Transform(Transform {
                translation,
                rotation,
                scale,
            }),
        );
    }

    fn add_box(scene: &mut Scene, id: EntityId, half_extents: [f32; 3], body_type: BodyType) {
        let _ = scene.add_component(
            id,
            Component::Physics(PhysicsComponent {
                body_type,
                collider: ColliderShape::Box { half_extents },
                ..Default::default()
            }),
        );
    }

    fn body_of(bridge: &ScenePhysics, entity: EntityId) -> &Body {
        let body_id = bridge
            .entities()
            .iter()
            .find(|(candidate, _)| *candidate == entity)
            .map(|(_, body_id)| *body_id)
            .expect("the entity has a body");
        bridge
            .world()
            .body(body_id)
            .expect("the body is in the world")
    }

    fn local_transform(scene: &Scene, id: EntityId) -> Transform {
        let Ok(Component::Transform(transform)) = scene.component(id, ComponentKind::Transform)
        else {
            panic!("the entity keeps its transform");
        };
        *transform
    }

    fn yaw(turns: f32) -> Quat {
        Quat::from_rotation_y(turns)
    }

    #[test]
    fn a_parented_child_body_sits_at_the_world_transform() {
        let mut scene = Scene::default();
        let group = scene.create_entity("House group");
        set_transform(
            &mut scene,
            group,
            Vec3::new(10.0, 1.0, 5.0),
            yaw(std::f32::consts::FRAC_PI_2),
            Vec3::ONE,
        );
        let wall = scene.create_entity_with_parent("Wall", group).unwrap();
        set_transform(
            &mut scene,
            wall,
            Vec3::new(2.0, 0.0, 0.0),
            Quat::IDENTITY,
            Vec3::ONE,
        );
        add_box(&mut scene, wall, [1.0, 2.0, 3.0], BodyType::Static);

        let bridge = ScenePhysics::bind(&scene);
        let body = body_of(&bridge, wall);
        // Group at (10, 1, 5) turned 90 degrees about Y carries the child's
        // local (2, 0, 0) to world (10, 1, 3) — not the local place itself.
        assert!(
            body.position.abs_diff_eq(Vec3::new(10.0, 1.0, 3.0), 1e-4),
            "body at {:?}",
            body.position
        );
        assert!(
            body.rotation
                .abs_diff_eq(yaw(std::f32::consts::FRAC_PI_2), 1e-4),
            "body rotation {:?}",
            body.rotation
        );
        // Extents are authored in metres and travel unscaled; the turn puts
        // the local Z extent (3 m) along world X and local X (1 m) along
        // world Z, like the rendered wall.
        assert_eq!(
            body.shape,
            Shape::Box {
                half_extents: Vec3::new(1.0, 2.0, 3.0)
            }
        );
        assert!((body.rotation * Vec3::Z).abs_diff_eq(Vec3::X, 1e-4));
        assert!((body.rotation * Vec3::X).abs_diff_eq(Vec3::NEG_Z, 1e-4));
    }

    #[test]
    fn a_child_two_groups_deep_sits_at_the_nested_world_transform() {
        let mut scene = Scene::default();
        let outer = scene.create_entity("Outer group");
        set_transform(
            &mut scene,
            outer,
            Vec3::new(10.0, 2.0, 0.0),
            yaw(std::f32::consts::FRAC_PI_2),
            Vec3::ONE,
        );
        let inner = scene
            .create_entity_with_parent("Inner group", outer)
            .unwrap();
        set_transform(
            &mut scene,
            inner,
            Vec3::X,
            yaw(std::f32::consts::FRAC_PI_2),
            Vec3::ONE,
        );
        let leaf = scene.create_entity_with_parent("Leaf", inner).unwrap();
        set_transform(&mut scene, leaf, Vec3::X, Quat::IDENTITY, Vec3::ONE);
        add_box(&mut scene, leaf, [0.5, 0.5, 0.5], BodyType::Static);

        let bridge = ScenePhysics::bind(&scene);
        let body = body_of(&bridge, leaf);
        // Inner group ends at world (10, 2, -1) turned 180 degrees; the
        // leaf's local +X is world -X from there: (9, 2, -1).
        assert!(
            body.position.abs_diff_eq(Vec3::new(9.0, 2.0, -1.0), 1e-4),
            "body at {:?}",
            body.position
        );
        assert!(
            body.rotation.abs_diff_eq(yaw(std::f32::consts::PI), 1e-4),
            "body rotation {:?}",
            body.rotation
        );
    }

    #[test]
    fn parented_capsule_and_sphere_bodies_follow_the_group() {
        let mut scene = Scene::default();
        let group = scene.create_entity("Group");
        let pitch = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        set_transform(
            &mut scene,
            group,
            Vec3::new(5.0, 5.0, 0.0),
            pitch,
            Vec3::ONE,
        );
        let capsule = scene.create_entity_with_parent("Capsule", group).unwrap();
        set_transform(
            &mut scene,
            capsule,
            Vec3::new(0.0, 2.0, 0.0),
            Quat::IDENTITY,
            Vec3::ONE,
        );
        let _ = scene.add_component(
            capsule,
            Component::Physics(PhysicsComponent {
                collider: ColliderShape::Capsule {
                    radius: 0.3,
                    half_height: 0.6,
                },
                ..Default::default()
            }),
        );
        let ball = scene.create_entity_with_parent("Ball", group).unwrap();
        set_transform(&mut scene, ball, Vec3::X, Quat::IDENTITY, Vec3::ONE);
        let _ = scene.add_component(
            ball,
            Component::Physics(PhysicsComponent {
                collider: ColliderShape::Sphere { radius: 0.4 },
                ..Default::default()
            }),
        );

        let bridge = ScenePhysics::bind(&scene);
        let capsule_body = body_of(&bridge, capsule);
        // The group's 90-degree pitch about X carries local +Y to world +Z.
        assert!(
            capsule_body
                .position
                .abs_diff_eq(Vec3::new(5.0, 5.0, 2.0), 1e-4),
            "capsule at {:?}",
            capsule_body.position
        );
        assert_eq!(
            capsule_body.shape,
            Shape::Capsule {
                radius: 0.3,
                half_height: 0.6
            }
        );
        assert!(
            (capsule_body.rotation * Vec3::Y).abs_diff_eq(Vec3::Z, 1e-4),
            "capsule axis {:?}",
            capsule_body.rotation * Vec3::Y
        );
        let ball_body = body_of(&bridge, ball);
        assert!(
            ball_body
                .position
                .abs_diff_eq(Vec3::new(6.0, 5.0, 0.0), 1e-4),
            "ball at {:?}",
            ball_body.position
        );
        assert_eq!(ball_body.shape, Shape::Sphere { radius: 0.4 });
    }

    #[test]
    fn a_scaled_parent_moves_the_centre_but_not_the_collider_extents() {
        // Pinned divergence, deliberately: collider shapes are authored in
        // world metres and the transform scale never travels into the shape
        // (see the module note), so a scaled parent carries the child's
        // centre through the world matrix but does not resize its collider.
        // Generators keep parents scale-free, so this is the documented edge
        // case, not the village path.
        let mut scene = Scene::default();
        let group = scene.create_entity("Scaled group");
        set_transform(
            &mut scene,
            group,
            Vec3::new(10.0, 0.0, 0.0),
            Quat::IDENTITY,
            Vec3::splat(2.0),
        );
        let child = scene.create_entity_with_parent("Child", group).unwrap();
        set_transform(&mut scene, child, Vec3::X, Quat::IDENTITY, Vec3::ONE);
        add_box(&mut scene, child, [0.5, 1.0, 1.5], BodyType::Static);

        let bridge = ScenePhysics::bind(&scene);
        let body = body_of(&bridge, child);
        assert!(
            body.position.abs_diff_eq(Vec3::new(12.0, 0.0, 0.0), 1e-4),
            "body at {:?}",
            body.position
        );
        assert_eq!(
            body.shape,
            Shape::Box {
                half_extents: Vec3::new(0.5, 1.0, 1.5)
            },
            "the parent scale does not resize the authored collider"
        );
    }

    #[test]
    fn an_unparented_scaled_entity_keeps_its_authored_collider() {
        // The pre-existing unparented behaviour, pinned: position and
        // rotation come from the transform, scale never enters the shape,
        // so generated scenes keep byte-identical bodies.
        let mut scene = Scene::default();
        let entity = scene.create_entity("Sized");
        let turned = yaw(std::f32::consts::FRAC_PI_2);
        set_transform(
            &mut scene,
            entity,
            Vec3::new(3.0, 4.0, 5.0),
            turned,
            Vec3::new(2.0, 3.0, 4.0),
        );
        add_box(&mut scene, entity, [0.5, 1.0, 1.5], BodyType::Dynamic);

        let bridge = ScenePhysics::bind(&scene);
        let body = body_of(&bridge, entity);
        assert_eq!(body.position, Vec3::new(3.0, 4.0, 5.0));
        assert!(
            body.rotation.abs_diff_eq(turned, 1e-4),
            "body rotation {:?}",
            body.rotation
        );
        assert_eq!(
            body.shape,
            Shape::Box {
                half_extents: Vec3::new(0.5, 1.0, 1.5)
            }
        );
    }

    #[test]
    fn stepping_a_parented_static_body_keeps_it_at_the_world_place() {
        let mut scene = Scene::default();
        let group = scene.create_entity("House group");
        set_transform(
            &mut scene,
            group,
            Vec3::new(10.0, 1.0, 5.0),
            yaw(std::f32::consts::FRAC_PI_2),
            Vec3::ONE,
        );
        let wall = scene.create_entity_with_parent("Wall", group).unwrap();
        set_transform(
            &mut scene,
            wall,
            Vec3::new(2.0, 0.0, 0.0),
            Quat::IDENTITY,
            Vec3::ONE,
        );
        add_box(&mut scene, wall, [1.0, 2.0, 3.0], BodyType::Static);
        let mut bridge = ScenePhysics::bind(&scene);

        // The pull-in at the head of step must compare world place with
        // world place: reading the local (2, 0, 0) would teleport the body
        // back to the group origin on the very first step.
        scene.take_changed_entities();
        let moved = bridge.step(1.0 / 60.0, &mut scene);
        assert!(moved.is_empty(), "a static body never moves");
        assert!(scene.take_changed_entities().is_empty());
        let body = body_of(&bridge, wall);
        assert!(
            body.position.abs_diff_eq(Vec3::new(10.0, 1.0, 3.0), 1e-4),
            "body at {:?}",
            body.position
        );
        assert_eq!(
            local_transform(&scene, wall).translation,
            Vec3::new(2.0, 0.0, 0.0)
        );

        // Moving the group afterwards is an external write: the next step
        // pulls the static body to the group's new world place.
        let Ok(Component::Transform(group_transform)) =
            scene.component_mut(group, ComponentKind::Transform)
        else {
            panic!("the group keeps its transform");
        };
        group_transform.translation = Vec3::new(20.0, 1.0, 5.0);
        let moved = bridge.step(1.0 / 60.0, &mut scene);
        assert!(moved.is_empty(), "a static body is never written back");
        let body = body_of(&bridge, wall);
        assert!(
            body.position.abs_diff_eq(Vec3::new(20.0, 1.0, 3.0), 1e-4),
            "body at {:?}",
            body.position
        );
        assert_eq!(
            local_transform(&scene, wall).translation,
            Vec3::new(2.0, 0.0, 0.0)
        );
    }

    #[test]
    fn a_parented_dynamic_body_falls_in_world_and_writes_back_local() {
        let mut scene = Scene::default();
        let group = scene.create_entity("House group");
        set_transform(
            &mut scene,
            group,
            Vec3::new(10.0, 0.0, 0.0),
            yaw(std::f32::consts::FRAC_PI_2),
            Vec3::ONE,
        );
        let crate_entity = scene.create_entity_with_parent("Crate", group).unwrap();
        set_transform(
            &mut scene,
            crate_entity,
            Vec3::new(0.0, 3.0, 0.0),
            Quat::IDENTITY,
            Vec3::ONE,
        );
        add_box(&mut scene, crate_entity, [0.5, 0.5, 0.5], BodyType::Dynamic);
        // A floor centred under the fall line (top at y = -1, like the
        // invented one): the solver's contact point for the invented
        // 500 m floor sits at its centre arm, which tips a crate falling
        // 10 m from it — pre-existing solver behaviour, not this bridge.
        let floor = scene.create_entity("Floor");
        set_transform(
            &mut scene,
            floor,
            Vec3::new(10.0, -1.5, 0.0),
            Quat::IDENTITY,
            Vec3::ONE,
        );
        add_box(&mut scene, floor, [20.0, 0.5, 20.0], BodyType::Static);
        let mut bridge = ScenePhysics::bind(&scene);
        assert!(
            body_of(&bridge, crate_entity)
                .position
                .abs_diff_eq(Vec3::new(10.0, 3.0, 0.0), 1e-4),
            "the crate starts at its world place"
        );

        // Two seconds of small steps: enough to land on the floor
        // (top at y = -1, so the crate rests near y = -0.5) several times
        // over — a pull-in that misread the local place would zero the
        // crate's velocity every step and it would never get there.
        for _ in 0..120 {
            bridge.step(1.0 / 60.0, &mut scene);
        }
        let body = body_of(&bridge, crate_entity);
        assert!(
            (body.position.x - 10.0).abs() < 1e-3 && body.position.z.abs() < 1e-3,
            "the crate fell straight down in world space: {:?}",
            body.position
        );
        assert!(
            body.position.y > -0.7 && body.position.y < -0.3,
            "the crate landed on the floor: {}",
            body.position.y
        );
        // The write-back converted back into the group's space: falling
        // along world -Y is local -Y here, so the local x/z stay at zero
        // instead of taking the group's world offset (10, 0, 0).
        let local = local_transform(&scene, crate_entity);
        assert!(
            local.translation.x.abs() < 1e-3 && local.translation.z.abs() < 1e-3,
            "local place {:?}",
            local.translation
        );
        assert!(
            (local.translation.y - body.position.y).abs() < 1e-2,
            "local y {} vs world y {}",
            local.translation.y,
            body.position.y
        );
    }

    #[test]
    fn a_rotated_parented_wall_blocks_the_capsule_at_its_world_place() {
        let mut scene = Scene::default();
        let group = scene.create_entity("House group");
        set_transform(
            &mut scene,
            group,
            Vec3::new(2.0, 1.0, 0.0),
            yaw(std::f32::consts::FRAC_PI_2),
            Vec3::ONE,
        );
        let wall = scene.create_entity_with_parent("Wall", group).unwrap();
        set_transform(&mut scene, wall, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE);
        // Wide in local X, thin in local Z; the group's 90-degree turn puts
        // the thin axis along world X: the wall face is at x = 1.75.
        add_box(&mut scene, wall, [2.0, 1.0, 0.25], BodyType::Static);
        let bridge = ScenePhysics::bind(&scene);

        let (feet, normal) =
            bridge
                .world()
                .resolve_capsule_horizontal(Vec3::new(1.6, 0.0, 0.0), 0.35, 1.8);
        let normal = normal.expect("the wall contact resolves");
        assert!((feet.x - 1.4).abs() < 1e-3, "feet at {}", feet.x);
        assert!(
            normal.x < -0.99,
            "normal points back at the player: {normal:?}"
        );
    }

    #[test]
    fn a_joint_component_binds_a_joint_between_two_bodies() {
        let mut scene = Scene::default();
        let anchor = scene.create_entity("Anchor");
        set_transform(
            &mut scene,
            anchor,
            Vec3::new(0.0, 4.0, 0.0),
            Quat::IDENTITY,
            Vec3::ONE,
        );
        add_box(&mut scene, anchor, [0.2, 0.2, 0.2], BodyType::Static);
        let hanging = scene.create_entity("Hanging");
        set_transform(
            &mut scene,
            hanging,
            Vec3::new(3.0, 4.0, 0.0),
            Quat::IDENTITY,
            Vec3::ONE,
        );
        add_box(&mut scene, hanging, [0.25, 0.25, 0.25], BodyType::Dynamic);
        scene
            .add_component(
                hanging,
                Component::Joint(vela_scene::JointComponent {
                    target: anchor,
                    joint_type: vela_scene::JointType::Distance,
                    length: 2.0,
                    ..vela_scene::JointComponent::default()
                }),
            )
            .unwrap();

        let mut bridge = ScenePhysics::bind(&scene);
        assert_eq!(bridge.world().joints().len(), 1);
        for _ in 0..180 {
            bridge.step(1.0 / 60.0, &mut scene);
        }
        let body = body_of(&bridge, hanging);
        let distance = (body.position - Vec3::new(0.0, 4.0, 0.0)).length();
        assert!(
            (distance - 2.0).abs() < 0.3,
            "the joint did not hold: {distance} m"
        );
    }
}
