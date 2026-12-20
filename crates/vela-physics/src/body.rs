//! The bodies of the physics world.

use glam::{Quat, Vec3};
use vela_scene::{BodyType, ColliderShape};

/// The shape of a body.
///
/// The shapes of the scene are reused, so a body and a `PhysicsComponent` always
/// mean the same thing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Box { half_extents: Vec3 },
    Sphere { radius: f32 },
    Capsule { radius: f32, half_height: f32 },
}

impl Shape {
    /// Builds a shape from the component of the scene.
    pub fn from_collider(collider: &ColliderShape) -> Self {
        match collider {
            ColliderShape::Box { half_extents } => Self::Box {
                half_extents: Vec3::from_array(*half_extents),
            },
            ColliderShape::Sphere { radius } => Self::Sphere { radius: *radius },
            ColliderShape::Capsule {
                radius,
                half_height,
            } => Self::Capsule {
                radius: *radius,
                half_height: *half_height,
            },
        }
    }

    /// The furthest point of the shape from its centre, in metres.
    pub fn bounding_radius(&self) -> f32 {
        match self {
            Self::Box { half_extents } => half_extents.length(),
            Self::Sphere { radius } => *radius,
            Self::Capsule {
                radius,
                half_height,
            } => radius + half_height,
        }
    }

    /// The height of the shape, which is what a body needs to rest on a floor.
    pub fn half_height(&self) -> f32 {
        match self {
            Self::Box { half_extents } => half_extents.y,
            Self::Sphere { radius } => *radius,
            Self::Capsule {
                radius,
                half_height,
            } => radius + half_height,
        }
    }
}

/// The identifier of a body inside a world.
pub type BodyId = u32;

/// One body of the physics world.
#[derive(Clone, Debug)]
pub struct Body {
    /// The identifier of the body inside its world.
    pub id: BodyId,
    /// Whether the body moves on its own, is pushed around or stands still.
    pub body_type: BodyType,
    /// The shape of the body.
    pub shape: Shape,
    /// The mass of the body, in kilograms.
    pub mass: f32,
    /// How much the body resists sliding, from nothing to one.
    pub friction: f32,
    /// How much of the speed of an impact is given back, from nothing to one.
    pub restitution: f32,
    /// Whether the body only reports that something entered it.
    pub is_trigger: bool,
    /// The layer the body is on.
    pub layer: u8,
    /// The layers the body collides with.
    pub mask: u8,
    /// The place of the body in the world.
    pub position: Vec3,
    /// The turn of the body in the world.
    pub rotation: Quat,
    /// The place of the body before the last fixed step, for interpolating
    /// the picture between the fixed states.
    pub previous_position: Vec3,
    /// The turn of the body before the last fixed step.
    pub previous_rotation: Quat,
    /// The speed of the body, in metres per second.
    pub linear_velocity: Vec3,
    /// The turn of the body, in radians per second.
    pub angular_velocity: Vec3,
    /// Whether the body is asleep and does not have to be simulated.
    pub sleeping: bool,
    /// How long the body has been still, in seconds.
    pub still_time: f32,
}

impl Body {
    /// A body at the origin that falls.
    pub fn new(id: BodyId, shape: Shape) -> Self {
        Self {
            id,
            body_type: BodyType::Dynamic,
            shape,
            mass: 1.0,
            friction: 0.6,
            restitution: 0.1,
            is_trigger: false,
            layer: 1,
            mask: u8::MAX,
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            previous_position: Vec3::ZERO,
            previous_rotation: Quat::IDENTITY,
            linear_velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            sleeping: false,
            still_time: 0.0,
        }
    }

    /// The inverse mass of the body. A body that does not move has none.
    pub fn inverse_mass(&self) -> f32 {
        if self.body_type == BodyType::Dynamic && self.mass > 0.0 {
            1.0 / self.mass
        } else {
            0.0
        }
    }

    /// The inverse mass that the solver uses.
    ///
    /// A body that is asleep has none: the solver leaves it where it is until
    /// something hits it hard enough to wake it.
    pub fn solver_inverse_mass(&self) -> f32 {
        if self.body_type == BodyType::Dynamic && !self.sleeping && self.mass > 0.0 {
            1.0 / self.mass
        } else {
            0.0
        }
    }

    /// The inverse inertia of the body about its own axes.
    ///
    /// The value is a little larger than the true one, so that the body turns
    /// a little too eagerly rather than not at all.
    pub fn inverse_inertia(&self) -> Vec3 {
        if self.body_type != BodyType::Dynamic || self.mass <= 0.0 {
            return Vec3::ZERO;
        }
        let mass = self.mass;
        let inertia = match self.shape {
            Shape::Box { half_extents } => {
                let (x, y, z) = (
                    half_extents.x * 2.0,
                    half_extents.y * 2.0,
                    half_extents.z * 2.0,
                );
                Vec3::new(
                    mass * (y * y + z * z) / 12.0,
                    mass * (x * x + z * z) / 12.0,
                    mass * (x * x + y * y) / 12.0,
                )
            }
            Shape::Sphere { radius } => {
                let value = 0.4 * mass * radius * radius;
                Vec3::splat(value)
            }
            Shape::Capsule {
                radius,
                half_height,
            } => {
                // The cylinder part of the capsule, with the two caps as if they
                // were part of it.
                let height = half_height * 2.0 + radius * 2.0;
                let side = mass * (3.0 * radius * radius + height * height) / 12.0;
                let middle = 0.5 * mass * radius * radius;
                Vec3::new(side, middle, side)
            }
        };
        Vec3::new(
            1.0 / inertia.x.max(1e-6),
            1.0 / inertia.y.max(1e-6),
            1.0 / inertia.z.max(1e-6),
        )
    }

    /// Wakes the body up, so that it is simulated again.
    pub fn wake(&mut self) {
        self.sleeping = false;
        self.still_time = 0.0;
    }

    /// Turns a vector by the inverse inertia of the body.
    ///
    /// The inertia is given in the frame of the body, so the vector is turned
    /// into that frame, scaled and turned back.
    pub fn apply_inverse_inertia(&self, vector: Vec3) -> Vec3 {
        if self.body_type != BodyType::Dynamic || self.sleeping {
            return Vec3::ZERO;
        }
        let local = self.rotation.inverse() * vector;
        self.rotation * (self.inverse_inertia() * local)
    }
}
