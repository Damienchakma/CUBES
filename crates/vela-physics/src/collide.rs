//! The narrow phase of the physics: the tests that say whether two shapes touch.
//!
//! Every shape is broken into **cores**. A core is either a point with a radius
//! (a sphere, or one link of a capsule) or a box with half extents. The tests
//! between the cores are exact:
//!
//! * point against point is the test of two spheres,
//! * point against box is the test of a sphere against an oriented box,
//! * box against box is the separating axis test of two oriented boxes.
//!
//! A capsule is a short chain of points along its axis. The chain is dense
//! enough that the gap between two links is a fraction of the radius, so a
//! sphere cannot slip through the middle of a capsule.
//!
//! The **contact point** matters as much as the normal. It is the place where
//! the two shapes meet, and the solver uses the distance from it to the centre
//! of a body as the arm of a lever. A point on the far corner of a large floor
//! would give the solver a lever that is many metres long, and the body would
//! barely be pushed at all. So the contact point is always the middle of the
//! two places where the shapes come closest.

use glam::{Quat, Vec3};

use crate::body::Body;

/// One piece of the geometry of a body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Core {
    /// A point with a radius around it.
    Point { local: Vec3, radius: f32 },
    /// A box centred on the local origin.
    Box { half_extents: Vec3 },
}

impl Core {
    /// The radius that surrounds the core.
    pub fn radius(&self) -> f32 {
        match self {
            Self::Point { radius, .. } => *radius,
            Self::Box { .. } => 0.0,
        }
    }

    /// The centre of the core in the local frame of the body.
    pub fn local_centre(&self) -> Vec3 {
        match self {
            Self::Point { local, .. } => *local,
            Self::Box { .. } => Vec3::ZERO,
        }
    }

    /// The furthest point of the core from its centre, in the local frame.
    ///
    /// The value is a little larger than the true radius for a box, so that the
    /// broad phase never throws away a pair that touches.
    pub fn bounding_radius(&self) -> f32 {
        match self {
            Self::Point { radius, .. } => *radius,
            Self::Box { half_extents } => half_extents.length(),
        }
    }
}

/// One contact between two bodies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    /// The normal of the contact, pointing from the first body to the second.
    pub normal: Vec3,
    /// How deep the two shapes are in one another, in metres.
    pub depth: f32,
    /// The point where the two shapes touch.
    pub point: Vec3,
}

/// The cores of a body, in the local frame of the body.
///
/// A capsule is broken into a chain of points. The links are half a radius
/// apart, so the dent between two of them is a small fraction of the radius.
pub fn cores(shape: &crate::body::Shape) -> Vec<Core> {
    match shape {
        crate::body::Shape::Box { half_extents } => vec![Core::Box {
            half_extents: *half_extents,
        }],
        crate::body::Shape::Sphere { radius } => vec![Core::Point {
            local: Vec3::ZERO,
            radius: *radius,
        }],
        crate::body::Shape::Capsule {
            radius,
            half_height,
        } => {
            // The links are half a radius apart. The chain reaches from the
            // bottom of the cylinder to the top.
            let half_height = half_height.max(0.0);
            let links = ((half_height * 2.0) / (radius * 0.5)).floor().max(0.0) as usize + 1;
            let step = if links > 1 {
                half_height * 2.0 / (links as f32 - 1.0)
            } else {
                0.0
            };
            (0..links)
                .map(|index| {
                    let offset = -half_height + step * index as f32;
                    Core::Point {
                        local: Vec3::new(0.0, offset, 0.0),
                        radius: *radius,
                    }
                })
                .collect()
        }
    }
}

/// The tests of two cores.
///
/// The first core belongs to the first body and the second to the other one.
/// The normal of the contact points from the first to the second.
pub fn collide_cores(
    first: &Core,
    first_position: Vec3,
    first_rotation: Quat,
    second: &Core,
    second_position: Vec3,
    second_rotation: Quat,
) -> Option<Contact> {
    match (first, second) {
        (Core::Point { radius, .. }, Core::Point { radius: other, .. }) => {
            let radius = *radius;
            let other = *other;
            let offset = second_position - first_position;
            let distance = offset.length();
            let reach = radius + other;
            if distance >= reach {
                return None;
            }
            let normal = if distance > 1e-6 {
                offset / distance
            } else {
                Vec3::Y
            };
            // The place where the two surfaces meet is in the middle of the
            // two points of the surface.
            let first_surface = first_position + normal * radius;
            let second_surface = second_position - normal * other;
            Some(Contact {
                normal,
                depth: reach - distance,
                point: (first_surface + second_surface) * 0.5,
            })
        }
        (Core::Point { radius, .. }, Core::Box { half_extents }) => {
            let radius = *radius;
            let local = second_rotation.inverse() * (first_position - second_position);
            let closest = local.clamp(-*half_extents, *half_extents);
            let delta = local - closest;
            let distance = delta.length();
            let box_point = second_position + second_rotation * closest;
            if distance > 1e-6 {
                if distance >= radius {
                    return None;
                }
                // The direction from the centre of the sphere to the box.
                let to_box = -(second_rotation * (delta / distance));
                let sphere_point = first_position + to_box * radius;
                Some(Contact {
                    // The normal points from the sphere to the box.
                    normal: to_box,
                    depth: radius - distance,
                    point: (box_point + sphere_point) * 0.5,
                })
            } else {
                // The centre of the sphere is inside the box. The way out is
                // through the nearest face.
                let mut best = 0.0;
                let mut outward = Vec3::X;
                for axis in 0..3 {
                    let extent = half_extents[axis];
                    let distance_to_face = extent - local[axis].abs();
                    if distance_to_face > best {
                        best = distance_to_face;
                        outward = Vec3::ZERO;
                        outward[axis] = if local[axis] >= 0.0 { 1.0 } else { -1.0 };
                    }
                }
                let outward_world = second_rotation * outward;
                let face_point = second_position + second_rotation * (local - outward * best);
                let sphere_point = first_position + outward_world * radius;
                Some(Contact {
                    // The sphere has to move out of the box, so the normal
                    // points the other way.
                    normal: -outward_world,
                    depth: radius + best,
                    point: (face_point + sphere_point) * 0.5,
                })
            }
        }
        (Core::Box { .. }, Core::Point { .. }) => {
            let contact = collide_cores(
                second,
                second_position,
                second_rotation,
                first,
                first_position,
                first_rotation,
            )?;
            Some(Contact {
                normal: -contact.normal,
                depth: contact.depth,
                point: contact.point,
            })
        }
        (
            Core::Box { half_extents },
            Core::Box {
                half_extents: other,
            },
        ) => collide_boxes(
            first_position,
            first_rotation,
            *half_extents,
            second_position,
            second_rotation,
            *other,
        ),
    }
}

/// The separating axis test of two oriented boxes.
///
/// The normal of the contact points from the first box to the second one.
fn collide_boxes(
    first_position: Vec3,
    first_rotation: Quat,
    first_half: Vec3,
    second_position: Vec3,
    second_rotation: Quat,
    second_half: Vec3,
) -> Option<Contact> {
    let first_axes = [
        first_rotation * Vec3::X,
        first_rotation * Vec3::Y,
        first_rotation * Vec3::Z,
    ];
    let second_axes = [
        second_rotation * Vec3::X,
        second_rotation * Vec3::Y,
        second_rotation * Vec3::Z,
    ];
    let offset = second_position - first_position;

    // The fifteen axes of the test: the six faces of the two boxes and the nine
    // edges that cross.
    let mut axes: Vec<Vec3> = Vec::with_capacity(15);
    axes.extend(first_axes.iter().copied());
    axes.extend(second_axes.iter().copied());
    for first_axis in &first_axes {
        for second_axis in &second_axes {
            let cross = first_axis.cross(*second_axis);
            if cross.length_squared() > 1e-8 {
                axes.push(cross.normalize());
            }
        }
    }

    // The axis with the smallest overlap is the direction of the contact. The
    // face axes are preferred, because a contact on an edge gives a normal
    // that turns while the boxes move.
    let mut smallest = f32::MAX;
    let mut depth = 0.0;
    let mut normal = Vec3::ZERO;
    for axis in axes {
        let projection = offset.dot(axis);
        let first_reach = first_half.x * axis.dot(first_axes[0]).abs()
            + first_half.y * axis.dot(first_axes[1]).abs()
            + first_half.z * axis.dot(first_axes[2]).abs();
        let second_reach = second_half.x * axis.dot(second_axes[0]).abs()
            + second_half.y * axis.dot(second_axes[1]).abs()
            + second_half.z * axis.dot(second_axes[2]).abs();
        let overlap = first_reach + second_reach - projection.abs();
        if overlap <= 0.0 {
            // The boxes are apart on this axis, so they do not touch.
            return None;
        }
        let is_face = first_axes.iter().any(|a| a.abs_diff_eq(axis, 1e-4))
            || second_axes.iter().any(|a| a.abs_diff_eq(axis, 1e-4));
        let biased = if is_face { overlap * 0.95 } else { overlap };
        if biased < smallest {
            smallest = biased;
            depth = overlap;
            // The normal points from the first box to the second one.
            normal = if projection > 0.0 { axis } else { -axis };
        }
    }
    if smallest == f32::MAX {
        return None;
    }
    // The contact is in the middle of the two places where the boxes come
    // closest. Both places are on the faces that touch, so the contact is never
    // out on the far corner of a large box.
    let first_face =
        closest_point_on_box(second_position, first_position, first_rotation, first_half);
    let second_face = closest_point_on_box(
        first_position,
        second_position,
        second_rotation,
        second_half,
    );
    Some(Contact {
        normal,
        depth,
        point: (first_face + second_face) * 0.5,
    })
}

/// The place on a box that is nearest to a point in the world.
fn closest_point_on_box(point: Vec3, centre: Vec3, rotation: Quat, half: Vec3) -> Vec3 {
    let local = rotation.inverse() * (point - centre);
    let clamped = local.clamp(-half, half);
    centre + rotation * clamped
}

/// Whether two bodies can touch at all.
///
/// The layers of the two bodies have to allow it in both directions.
pub fn layers_allow(first: &Body, second: &Body) -> bool {
    if first.is_trigger || second.is_trigger {
        return true;
    }
    first.layer & second.mask != 0 && second.layer & first.mask != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::Shape;

    fn box_at(position: Vec3, half: Vec3) -> (Vec3, Quat, Vec3) {
        (position, Quat::IDENTITY, half)
    }

    #[test]
    fn two_spheres_that_are_apart_do_not_touch() {
        let first = Core::Point {
            local: Vec3::ZERO,
            radius: 0.5,
        };
        let second = Core::Point {
            local: Vec3::ZERO,
            radius: 0.5,
        };
        assert!(
            collide_cores(
                &first,
                Vec3::ZERO,
                Quat::IDENTITY,
                &second,
                Vec3::new(2.0, 0.0, 0.0),
                Quat::IDENTITY
            )
            .is_none()
        );
    }

    #[test]
    fn two_spheres_that_overlap_touch() {
        let first = Core::Point {
            local: Vec3::ZERO,
            radius: 0.5,
        };
        let second = Core::Point {
            local: Vec3::ZERO,
            radius: 0.5,
        };
        let contact = collide_cores(
            &first,
            Vec3::ZERO,
            Quat::IDENTITY,
            &second,
            Vec3::new(0.8, 0.0, 0.0),
            Quat::IDENTITY,
        )
        .expect("the spheres touch");
        assert!(
            (contact.depth - 0.2).abs() < 1e-4,
            "depth {}",
            contact.depth
        );
        assert!(contact.normal.x > 0.99, "normal {:?}", contact.normal);
        // The contact is between the two centres.
        assert!(
            (contact.point.x - 0.4).abs() < 1e-4,
            "point {:?}",
            contact.point
        );
    }

    #[test]
    fn a_sphere_on_the_top_of_a_box_touches_it() {
        let sphere = Core::Point {
            local: Vec3::ZERO,
            radius: 0.5,
        };
        let b = box_at(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
        let contact = collide_cores(
            &sphere,
            Vec3::new(0.0, 1.4, 0.0),
            Quat::IDENTITY,
            &Core::Box { half_extents: b.2 },
            b.0,
            b.1,
        )
        .expect("the sphere touches the box");
        assert!(
            (contact.depth - 0.1).abs() < 1e-4,
            "depth {}",
            contact.depth
        );
        // The normal points from the sphere to the box, so it points down.
        assert!(contact.normal.y < -0.99, "normal {:?}", contact.normal);
        // The contact is between the two surfaces.
        assert!(
            (contact.point.y - 0.95).abs() < 1e-4,
            "point {:?}",
            contact.point
        );
    }

    #[test]
    fn a_sphere_beside_a_box_does_not_touch_it() {
        let sphere = Core::Point {
            local: Vec3::ZERO,
            radius: 0.5,
        };
        let b = box_at(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
        assert!(
            collide_cores(
                &sphere,
                Vec3::new(2.0, 0.0, 0.0),
                Quat::IDENTITY,
                &Core::Box { half_extents: b.2 },
                b.0,
                b.1,
            )
            .is_none()
        );
    }

    #[test]
    fn two_boxes_that_overlap_touch() {
        let first = box_at(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
        let second = box_at(Vec3::new(1.5, 0.0, 0.0), Vec3::new(1.0, 1.0, 1.0));
        let contact = collide_cores(
            &Core::Box {
                half_extents: first.2,
            },
            first.0,
            first.1,
            &Core::Box {
                half_extents: second.2,
            },
            second.0,
            second.1,
        )
        .expect("the boxes touch");
        assert!(
            (contact.depth - 0.5).abs() < 1e-4,
            "depth {}",
            contact.depth
        );
        assert!(contact.normal.x > 0.99, "normal {:?}", contact.normal);
        // The contact is on the two faces that meet.
        assert!(
            (contact.point.x - 0.75).abs() < 1e-4,
            "point {:?}",
            contact.point
        );
    }

    #[test]
    fn two_boxes_that_are_apart_do_not_touch() {
        let first = box_at(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
        let second = box_at(Vec3::new(3.0, 0.0, 0.0), Vec3::new(1.0, 1.0, 1.0));
        assert!(
            collide_cores(
                &Core::Box {
                    half_extents: first.2
                },
                first.0,
                first.1,
                &Core::Box {
                    half_extents: second.2
                },
                second.0,
                second.1,
            )
            .is_none()
        );
    }

    #[test]
    fn the_contact_of_a_box_on_a_large_floor_is_under_the_box() {
        // The floor is twenty metres wide. The contact has to be under the
        // small box, or the solver would turn it with a lever many metres long.
        let floor = box_at(Vec3::new(0.0, -0.5, 0.0), Vec3::new(10.0, 0.5, 10.0));
        let block = box_at(Vec3::new(0.0, 0.45, 0.0), Vec3::new(0.5, 0.5, 0.5));
        let contact = collide_cores(
            &Core::Box {
                half_extents: floor.2,
            },
            floor.0,
            floor.1,
            &Core::Box {
                half_extents: block.2,
            },
            block.0,
            block.1,
        )
        .expect("the block touches the floor");
        assert!(contact.normal.y > 0.99, "normal {:?}", contact.normal);
        assert!(
            (contact.depth - 0.05).abs() < 1e-4,
            "depth {}",
            contact.depth
        );
        assert!(contact.point.x.abs() < 1e-4, "point {:?}", contact.point);
        assert!(contact.point.z.abs() < 1e-4, "point {:?}", contact.point);
        assert!(contact.point.y.abs() < 0.1, "point {:?}", contact.point);
    }

    #[test]
    fn a_capsule_is_a_chain_of_points() {
        let links = cores(&Shape::Capsule {
            radius: 0.3,
            half_height: 0.6,
        });
        assert!(links.len() >= 3, "the chain is too short: {}", links.len());
        // The links reach from the bottom of the capsule to the top.
        let lowest = links
            .iter()
            .map(|core| core.local_centre().y)
            .fold(f32::MAX, f32::min);
        let highest = links
            .iter()
            .map(|core| core.local_centre().y)
            .fold(f32::MIN, f32::max);
        assert!((lowest + 0.6).abs() < 1e-4, "lowest {lowest}");
        assert!((highest - 0.6).abs() < 1e-4, "highest {highest}");
    }

    #[test]
    fn the_layers_have_to_agree() {
        let mut first = Body::new(0, Shape::Sphere { radius: 0.5 });
        first.layer = 1;
        first.mask = 2;
        let mut second = Body::new(1, Shape::Sphere { radius: 0.5 });
        second.layer = 4;
        second.mask = 4;
        assert!(!layers_allow(&first, &second));
        // Both bodies have to accept the other one.
        second.layer = 2;
        second.mask = 1;
        assert!(layers_allow(&first, &second));
    }
}
