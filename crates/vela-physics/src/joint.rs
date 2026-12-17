//! Joints between bodies.
//!
//! A joint constrains two bodies: their anchor points stay together (a
//! ball), keep a length (a rod), pull with a spring, or - for a hinge - only
//! turn about one axis. The solver treats them like contacts without
//! separation: an impulse along the constraint removes the relative speed,
//! and a positional pass pulls the anchors back together after the
//! integration.

use crate::body::BodyId;
use glam::Vec3;

/// What a joint allows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JointKind {
    /// The anchors stay together and the bodies turn freely (a ball).
    Ball,
    /// The anchors stay together and the bodies only turn about `axis`
    /// (the first body's local axis).
    Hinge { axis: Vec3 },
    /// The anchors are pulled together: `stiffness` is the closing speed per
    /// metre of error (1/s) and `damping` (0..1) how much of the relative
    /// speed is removed per solve.
    Spring { stiffness: f32, damping: f32 },
    /// The anchors keep a fixed distance.
    Distance { length: f32 },
}

/// One joint between two bodies, with an anchor in each body's local space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    pub first: BodyId,
    pub second: BodyId,
    pub kind: JointKind,
    /// The attachment point on the first body, in its local space.
    pub first_anchor: Vec3,
    /// The attachment point on the second body, in its local space.
    pub second_anchor: Vec3,
}

impl Joint {
    /// A joint between the centres of two bodies.
    pub fn new(first: BodyId, second: BodyId, kind: JointKind) -> Self {
        Self {
            first,
            second,
            kind,
            first_anchor: Vec3::ZERO,
            second_anchor: Vec3::ZERO,
        }
    }

    /// Whether the joint is attached to a body.
    pub fn involves(&self, id: BodyId) -> bool {
        self.first == id || self.second == id
    }
}
