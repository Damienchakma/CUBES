//! Ragdolls: a skeleton simulated as bodies and joints.
//!
//! Every joint of a skeleton becomes a sphere body at the joint's world
//! position, connected to its parent's body by a distance joint holding the
//! bone's length. The bodies collide with the world but not with each other
//! (they share a collision layer whose mask excludes that layer), so a
//! falling character does not explode into itself.
//!
//! The pose comes back by aiming every bone at its child body: the rotation
//! that turns the bind direction into the simulated one is applied to the
//! joint's bind rotation, and the result is converted to the joint's local
//! space. The skinned mesh then follows through the ordinary joint palette -
//! the ragdoll needs no renderer support at all.
//!
//! Everything here works on a [`PhysicsWorld`] and plain data, so it is
//! testable without a graphics device.

use crate::{Body, BodyId, Joint, JointKind, PhysicsWorld, Shape};
use glam::{Mat4, Quat, Vec3};
use vela_scene::{BodyType, Skeleton, Transform};

/// The collision layer of ragdoll bodies.
pub const RAGDOLL_LAYER: u8 = 2;
/// The mask of ragdoll bodies: the world (the default layer 1) only.
pub const RAGDOLL_MASK: u8 = 1;

/// A skeleton driven by the physics world.
pub struct Ragdoll {
    /// The body of each skeleton joint, when it has one.
    bodies: Vec<Option<BodyId>>,
    /// The joints added to the world, for removal.
    constraints: Vec<usize>,
}

impl Ragdoll {
    /// Builds a ragdoll from a skeleton and its current pose, placed by the
    /// entity's world matrix. `None` when the skeleton has no joint with a
    /// usable position.
    pub fn spawn(
        world: &mut PhysicsWorld,
        skeleton: &Skeleton,
        pose: &[Transform],
        entity_world: Mat4,
    ) -> Option<Self> {
        if skeleton.joints.is_empty() {
            return None;
        }
        let joint_world = skeleton.world_matrices(pose);
        let mut bodies: Vec<Option<BodyId>> = vec![None; skeleton.joints.len()];
        let mut placed = 0;
        for (index, joint) in skeleton.joints.iter().enumerate() {
            let position = entity_world.transform_point3(joint_world[index].w_axis.truncate());
            if !position.is_finite() {
                continue;
            }
            // The bone is as long as the gap to its parent; a root has no
            // bone and gets a small body.
            let bone_length = joint
                .parent
                .and_then(|parent| joint_world.get(parent))
                .map(|parent| {
                    (joint_world[index].w_axis.truncate() - parent.w_axis.truncate()).length()
                })
                .filter(|length| length.is_finite())
                .unwrap_or(0.5);
            let radius = (bone_length * 0.3).clamp(0.05, 0.5);
            let mut body = Body::new(0, Shape::Sphere { radius });
            body.body_type = BodyType::Dynamic;
            body.position = position;
            body.mass = (bone_length.max(0.2) * 0.6).max(0.1);
            body.friction = 0.8;
            body.restitution = 0.05;
            body.layer = RAGDOLL_LAYER;
            body.mask = RAGDOLL_MASK;
            bodies[index] = Some(world.add(body));
            placed += 1;
        }
        if placed == 0 {
            return None;
        }
        let mut constraints = Vec::new();
        for (index, joint) in skeleton.joints.iter().enumerate() {
            let Some(parent) = joint.parent else {
                continue;
            };
            let (Some(child_body), Some(parent_body)) = (bodies[index], bodies[parent]) else {
                continue;
            };
            let rest = (joint_world[index].w_axis.truncate()
                - joint_world[parent].w_axis.truncate())
            .length()
                * entity_world.x_axis.length();
            if !(rest.is_finite() && rest > 1e-4) {
                continue;
            }
            constraints.push(world.add_joint(Joint::new(
                parent_body,
                child_body,
                JointKind::Distance { length: rest },
            )));
        }
        Some(Self {
            bodies,
            constraints,
        })
    }

    /// The number of bodies in the ragdoll.
    pub fn body_count(&self) -> usize {
        self.bodies.iter().filter(|body| body.is_some()).count()
    }

    /// The body of one skeleton joint.
    pub fn body(&self, joint: usize) -> Option<BodyId> {
        self.bodies.get(joint).copied().flatten()
    }

    /// Removes the ragdoll's bodies and joints from the world.
    pub fn despawn(self, world: &mut PhysicsWorld) {
        for index in self.constraints.into_iter().rev() {
            world.remove_joint(index);
        }
        for body in self.bodies.into_iter().flatten() {
            world.remove(body);
        }
    }

    /// Rebuilds a skeleton pose from the simulated bodies, in the entity's
    /// local space. The bones aim at their child bodies; joints without a
    /// body keep their base transform.
    pub fn pose(
        &self,
        world: &PhysicsWorld,
        skeleton: &Skeleton,
        base: &[Transform],
        entity_world: Mat4,
    ) -> Vec<Transform> {
        let mut pose = base.to_vec();
        let inverse = entity_world.inverse();
        if !inverse.is_finite() {
            return pose;
        }
        let position_of = |index: usize| -> Option<Vec3> {
            let body = self.bodies.get(index).copied().flatten()?;
            let body = world.body(body)?;
            let position = inverse.transform_point3(body.position);
            position.is_finite().then_some(position)
        };
        // The bind world rotations and directions the aim is relative to.
        let bind_world = skeleton.world_matrices(base);
        let mut world_rotations: Vec<Quat> = bind_world
            .iter()
            .map(|matrix| matrix.to_scale_rotation_translation().1)
            .collect();
        for (index, joint) in skeleton.joints.iter().enumerate() {
            let Some(parent) = joint.parent else {
                // A root follows its body's place, keeping its rotation.
                if let Some(position) = position_of(index) {
                    pose[index].translation = position;
                }
                continue;
            };
            let (Some(position), Some(parent_position)) = (position_of(index), position_of(parent))
            else {
                continue;
            };
            let direction = position - parent_position;
            let rest_direction =
                bind_world[index].w_axis.truncate() - bind_world[parent].w_axis.truncate();
            if direction.length_squared() < 1e-10 || rest_direction.length_squared() < 1e-10 {
                continue;
            }
            let aim = Quat::from_rotation_arc(rest_direction.normalize(), direction.normalize());
            if aim.is_finite() {
                world_rotations[index] = aim * world_rotations[index];
            }
        }
        // Local rotations, once every world rotation is final.
        for (index, joint) in skeleton.joints.iter().enumerate() {
            let Some(parent) = joint.parent else {
                continue;
            };
            if self.bodies.get(index).copied().flatten().is_none() {
                continue;
            }
            let local = world_rotations[parent].inverse() * world_rotations[index];
            if local.is_finite() {
                pose[index].rotation = local.normalize();
            }
        }
        pose
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain() -> (Skeleton, Vec<Transform>) {
        // Three joints in a line, 1 m apart.
        let skeleton = Skeleton {
            joints: (0..3)
                .map(|index| vela_scene::Joint {
                    name: format!("joint{index}"),
                    // `then_some(index - 1)` would evaluate the subtraction
                    // for 0 too and overflow.
                    parent: if index == 0 { None } else { Some(index - 1) },
                    rest_local: Transform {
                        translation: Vec3::new(0.0, if index == 0 { 0.0 } else { 1.0 }, 0.0),
                        ..Transform::default()
                    },
                    inverse_bind: Mat4::IDENTITY,
                })
                .collect(),
        };
        let pose = skeleton.rest_pose();
        (skeleton, pose)
    }

    #[test]
    fn a_ragdoll_falls_and_keeps_its_bone_lengths() {
        let (skeleton, pose) = chain();
        let mut world = PhysicsWorld::new(Vec3::new(0.0, -9.81, 0.0));
        // A floor so the ragdoll lands instead of falling forever.
        let mut floor = Body::new(
            0,
            Shape::Box {
                half_extents: Vec3::new(50.0, 0.5, 50.0),
            },
        );
        floor.body_type = BodyType::Static;
        floor.position = Vec3::new(0.0, -0.5, 0.0);
        world.add(floor);

        let ragdoll = Ragdoll::spawn(&mut world, &skeleton, &pose, Mat4::IDENTITY).expect("spawns");
        assert_eq!(ragdoll.body_count(), 3);
        for _ in 0..180 {
            world.advance(crate::FIXED_DELTA);
        }
        // The chain started standing (tip at y = 2) and toppled onto the
        // floor: the tip is low and the root-to-tip direction is flat.
        let root = world.body(ragdoll.body(0).unwrap()).unwrap().position;
        let tip = world.body(ragdoll.body(2).unwrap()).unwrap().position;
        assert!(tip.y < 1.2, "the chain did not topple: {tip:?}");
        let direction = (tip - root).normalize_or_zero();
        assert!(
            direction.y.abs() < 0.7,
            "the chain is still standing: {direction:?}"
        );

        // The distance joints held the bones: the bodies are about a metre
        // apart still (they lean, so this is a generous bound).
        let positions: Vec<Vec3> = (0..3)
            .map(|index| world.body(ragdoll.body(index).unwrap()).unwrap().position)
            .collect();
        for pair in positions.windows(2) {
            let length = (pair[1] - pair[0]).length();
            assert!((length - 1.0).abs() < 0.2, "bone stretched to {length}");
        }

        // The pose comes back finite and unit-quaternion.
        let posed = ragdoll.pose(&world, &skeleton, &pose, Mat4::IDENTITY);
        assert_eq!(posed.len(), 3);
        for transform in &posed {
            assert!(transform.rotation.is_finite());
            assert!((transform.rotation.length() - 1.0).abs() < 1e-4);
            assert!(transform.translation.is_finite());
        }
        // The posed root sits where its simulated body is.
        let root_body = world.body(ragdoll.body(0).unwrap()).unwrap().position;
        assert!((posed[0].translation - root_body).length() < 1e-3);
        ragdoll.despawn(&mut world);
        assert_eq!(world.joints().len(), 0);
    }

    #[test]
    fn an_empty_skeleton_spawns_nothing() {
        let skeleton = Skeleton::default();
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        assert!(Ragdoll::spawn(&mut world, &skeleton, &[], Mat4::IDENTITY).is_none());
    }
}
