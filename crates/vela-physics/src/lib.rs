//! A rigid body solver for the shapes the scene declares.
//!
//! The crate replaces the old trick of falling straight down onto a floor that
//! is always at the same height. It simulates the bodies that carry a physics
//! component:
//!
//! * the world runs on a **fixed timestep** with an accumulator, so the result
//!   does not depend on how fast the frames come,
//! * a **broad phase** in the form of a uniform grid finds the pairs of bodies
//!   that are near one another,
//! * the **narrow phase** says whether two shapes really touch and where,
//! * the contacts are solved with **impulses**, so a body that falls on the
//!   ground bounces and slides the way the friction and the restitution say,
//! * **triggers** report that something entered them instead of stopping it,
//! * a body that stands still for a while **falls asleep** and costs nothing.

mod active;
mod articulation;
mod body;
mod collide;
mod joint;
mod ragdoll;
pub mod scene_bridge;

pub use active::{
    ActiveConfig, BalanceInfo, BalanceState, DriveSpec, RagdollMode, StabilizeGroup,
};
pub use articulation::{
    ArticulatedRagdoll, RagdollBody, RagdollBone, RagdollConfig, RagdollSpec, shortest_rotvec,
};
pub use body::{Body, BodyId, Shape};
pub use collide::{Contact, Core, collide_cores, cores};
pub use joint::{Joint, JointKind};
pub use ragdoll::Ragdoll;
pub use scene_bridge::{DEFAULT_FLOOR_Y, ScenePhysics};

use glam::{Quat, Vec3};
use std::collections::{HashMap, HashSet};
use vela_scene::BodyType;

/// The length of one step of the simulation, in seconds.
pub const FIXED_DELTA: f32 = 1.0 / 60.0;

/// The longest frame the world accepts, in seconds.
///
/// A frame that is longer than this is cut short, so that a game that was
/// paused for a minute does not have to catch up with a minute of simulation.
pub const MAX_FRAME_TIME: f32 = 0.25;

/// How many times the contacts are solved in one step.
const SOLVER_ITERATIONS: usize = 8;

/// How much of the overlap is corrected in one step.
const POSITION_PERCENT: f32 = 0.6;

/// The overlap that is left alone, in metres.
///
/// A small overlap is cheaper to leave than to push apart, and it stops the
/// bodies from trembling against one another.
const POSITION_SLOP: f32 = 0.005;

/// The largest correction of one step, in metres.
const MAX_POSITION_CORRECTION: f32 = 0.5;

/// How slow a body has to be before it falls asleep, in metres per second.
const SLEEP_SPEED: f32 = 0.05;

/// How long a body has to stand still before it falls asleep, in seconds.
const SLEEP_TIME: f32 = 0.5;

/// The speed below which an impact does not bounce, in metres per second.
///
/// A body that lands softly should come to rest at once instead of hopping
/// forever, so the give-back of the speed is left out under this speed.
const RESTITUTION_THRESHOLD: f32 = 1.0;

/// The size of one cell of the broad phase, in metres.
const CELL_SIZE: f32 = 8.0;

/// What happened between two bodies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    /// Something entered a trigger.
    TriggerEnter,
    /// Something left a trigger.
    TriggerExit,
    /// Two solid bodies started to touch.
    ContactBegin,
    /// Two solid bodies stopped touching.
    ContactEnd,
}

/// One event of the world.
#[derive(Clone, Copy, Debug)]
pub struct PhysicsEvent {
    pub kind: EventKind,
    /// The body with the smaller number.
    pub first: BodyId,
    /// The body with the larger number.
    pub second: BodyId,
    /// Where it happened.
    pub point: Vec3,
}

/// The result of a ray in the world.
#[derive(Clone, Copy, Debug)]
pub struct RayHit {
    /// The body that was hit.
    pub body: BodyId,
    /// How far the ray had to travel, in metres.
    pub distance: f32,
    /// Where the ray hit.
    pub point: Vec3,
    /// The normal of the surface that was hit.
    pub normal: Vec3,
}

/// The result of a swept shape in the world.
#[derive(Clone, Copy, Debug)]
pub struct ShapeHit {
    /// The body that was hit.
    pub body: BodyId,
    /// How far the shape travelled before touching, in metres.
    pub distance: f32,
    /// The centre of the shape when it touched.
    pub point: Vec3,
    /// The contact normal, pointing back at the cast.
    pub normal: Vec3,
}

/// One contact between two bodies, with everything the solver needs.
#[derive(Clone, Copy, Debug)]
struct ContactPair {
    first: BodyId,
    second: BodyId,
    contact: Contact,
    is_trigger: bool,
    friction: f32,
}

/// The world of the physics.
#[derive(Clone, Debug)]
pub struct PhysicsWorld {
    /// The bodies, one slot each. A slot that is empty is free again, so the
    /// number of a body never changes while it is in the world.
    bodies: Vec<Option<Body>>,
    /// The slots that are free.
    free: Vec<BodyId>,
    gravity: Vec3,
    fixed_delta: f32,
    accumulator: f32,
    max_steps: usize,
    events: Vec<PhysicsEvent>,
    /// The pairs of bodies that touch at the moment.
    touching: HashSet<(BodyId, BodyId)>,
    /// How much of the speed of a body is lost to the air in one second.
    linear_damping: f32,
    /// How much of the turn of a body is lost to the air in one second.
    angular_damping: f32,
    /// The joints between bodies.
    joints: Vec<Joint>,
}

impl Default for PhysicsWorld {
    fn default() -> Self {
        Self::new(Vec3::new(0.0, -9.81, 0.0))
    }
}

impl PhysicsWorld {
    /// A world with the given gravity.
    pub fn new(gravity: Vec3) -> Self {
        Self {
            bodies: Vec::new(),
            free: Vec::new(),
            gravity,
            fixed_delta: FIXED_DELTA,
            accumulator: 0.0,
            max_steps: 8,
            events: Vec::new(),
            touching: HashSet::new(),
            linear_damping: 0.05,
            angular_damping: 0.2,
            joints: Vec::new(),
        }
    }

    /// Changes how much of the speed of a body is lost to the air.
    pub fn set_linear_damping(&mut self, damping: f32) {
        self.linear_damping = damping.clamp(0.0, 1.0);
    }

    /// Changes how much of the turn of a body is lost to the air.
    pub fn set_angular_damping(&mut self, damping: f32) {
        self.angular_damping = damping.clamp(0.0, 1.0);
    }

    /// The length of one step of the simulation.
    pub fn fixed_delta(&self) -> f32 {
        self.fixed_delta
    }

    /// Changes the length of one step.
    pub fn set_fixed_delta(&mut self, delta: f32) {
        self.fixed_delta = delta.clamp(1e-4, 0.1);
    }

    /// Puts a body into the world and returns its number.
    pub fn add(&mut self, mut body: Body) -> BodyId {
        match self.free.pop() {
            Some(id) => {
                body.id = id;
                self.bodies[id as usize] = Some(body);
                id
            }
            None => {
                let id = self.bodies.len() as BodyId;
                body.id = id;
                self.bodies.push(Some(body));
                id
            }
        }
    }

    /// Takes a body out of the world.
    ///
    /// The number of the body is free again and can be used by the next body.
    /// The numbers of the other bodies do not change.
    pub fn remove(&mut self, id: BodyId) -> Option<Body> {
        let index = id as usize;
        let body = self.bodies.get_mut(index)?.take()?;
        self.free.push(id);
        // The pairs of the body are not touching any more.
        self.touching
            .retain(|(first, second)| *first != id && *second != id);
        // A joint without one of its bodies is meaningless.
        self.joints.retain(|joint| !joint.involves(id));
        Some(body)
    }

    /// The number of bodies in the world.
    pub fn len(&self) -> usize {
        self.bodies.iter().filter(|body| body.is_some()).count()
    }

    /// Whether the world is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// A body of the world.
    pub fn body(&self, id: BodyId) -> Option<&Body> {
        self.bodies.get(id as usize).and_then(|body| body.as_ref())
    }

    /// A body of the world that can be changed.
    pub fn body_mut(&mut self, id: BodyId) -> Option<&mut Body> {
        self.bodies
            .get_mut(id as usize)
            .and_then(|body| body.as_mut())
    }

    /// Every body of the world.
    pub fn bodies(&self) -> impl Iterator<Item = &Body> {
        self.bodies.iter().filter_map(|body| body.as_ref())
    }

    /// The events of the last steps.
    pub fn events(&self) -> &[PhysicsEvent] {
        &self.events
    }

    /// Takes the events out of the world.
    pub fn take_events(&mut self) -> Vec<PhysicsEvent> {
        std::mem::take(&mut self.events)
    }

    /// Adds a joint and returns its index (for [`Self::remove_joint`]).
    pub fn add_joint(&mut self, joint: Joint) -> usize {
        self.joints.push(joint);
        self.joints.len() - 1
    }

    /// Removes a joint by index; later joints shift down.
    pub fn remove_joint(&mut self, index: usize) -> Option<Joint> {
        (index < self.joints.len()).then(|| self.joints.remove(index))
    }

    /// The joints of the world.
    pub fn joints(&self) -> &[Joint] {
        &self.joints
    }

    /// Removes every joint.
    pub fn clear_joints(&mut self) {
        self.joints.clear();
    }

    /// Moves a body and wakes it up.
    ///
    /// The change is not known by the solver, so the body is put back into the
    /// broad phase at its new place on the next step.
    pub fn set_transform(&mut self, id: BodyId, position: Vec3, rotation: Quat) {
        if let Some(body) = self.body_mut(id) {
            body.position = position;
            body.rotation = rotation;
            // A teleport is not motion: the picture must not interpolate
            // from the old place to the new one.
            body.previous_position = position;
            body.previous_rotation = rotation;
            body.wake();
        }
    }

    /// A body's transform for the picture, interpolated between the last
    /// two fixed states by the fraction of a step left in the accumulator.
    ///
    /// Drawing the fixed state directly stutters whenever the frame rate is
    /// not a multiple of the step rate; interpolating lags the simulation
    /// by at most one step, the usual trade.
    pub fn interpolated_transform(&self, id: BodyId) -> Option<(Vec3, Quat)> {
        let body = self.body(id)?;
        let alpha = if self.fixed_delta > 0.0 {
            (self.accumulator / self.fixed_delta).clamp(0.0, 1.0)
        } else {
            1.0
        };
        Some((
            body.previous_position.lerp(body.position, alpha),
            body.previous_rotation.slerp(body.rotation, alpha),
        ))
    }

    /// Runs the simulation for the length of a frame.
    ///
    /// The world runs on its fixed timestep, so the number of steps depends on
    /// the length of the frame and not on the frame rate. The number of steps
    /// that were run is returned.
    pub fn advance(&mut self, delta: f32) -> usize {
        self.accumulator += delta.clamp(0.0, MAX_FRAME_TIME);
        let mut steps = 0;
        while self.accumulator >= self.fixed_delta && steps < self.max_steps {
            self.accumulator -= self.fixed_delta;
            self.remember_previous();
            self.simulate(self.fixed_delta);
            steps += 1;
        }
        if steps == self.max_steps {
            // The world cannot catch up, so the debt is dropped instead of
            // growing until the game freezes.
            self.accumulator = 0.0;
        }
        steps
    }

    /// Keeps each body's last state, for the interpolated picture.
    fn remember_previous(&mut self) {
        for body in self.bodies.iter_mut().flatten() {
            body.previous_position = body.position;
            body.previous_rotation = body.rotation;
        }
    }

    /// One step of the simulation.
    fn simulate(&mut self, delta: f32) {
        // The speed of the bodies changes before the contacts are solved.
        let gravity = self.gravity;
        let linear_damping = self.linear_damping;
        let angular_damping = self.angular_damping;
        for body in self.bodies.iter_mut().flatten() {
            if body.body_type != BodyType::Dynamic || body.sleeping {
                continue;
            }
            body.linear_velocity += gravity * delta;
            // A little air resistance, so that a body that is thrown stops.
            body.linear_velocity *= 1.0 - (linear_damping * delta).min(0.5);
            body.angular_velocity *= 1.0 - (angular_damping * delta).min(0.5);
        }
        if self.len() < 2 {
            // A body that is alone in the world has nothing to touch.
            self.integrate(delta);
            return;
        }

        let pairs = self.find_contacts();
        for _ in 0..SOLVER_ITERATIONS {
            self.solve_contacts(&pairs);
            self.solve_joints();
        }
        self.integrate(delta);
        self.correct_positions(&pairs);
        self.correct_joints();
        self.report_events(&pairs);
        self.sleep(delta);
    }

    /// Moves the bodies by the speed they have.
    fn integrate(&mut self, delta: f32) {
        for body in self.bodies.iter_mut().flatten() {
            if body.body_type == BodyType::Static || body.sleeping {
                continue;
            }
            body.position += body.linear_velocity * delta;
            let spin = body.angular_velocity * delta;
            if spin.length_squared() > 0.0 {
                let turn = Quat::from_scaled_axis(spin).normalize();
                body.rotation = (turn * body.rotation).normalize();
            }
        }
    }

    /// The pairs of bodies that touch.
    fn find_contacts(&self) -> Vec<ContactPair> {
        let pairs = self.near_pairs();
        let mut contacts = Vec::new();
        for (first, second) in pairs {
            let (Some(a), Some(b)) = (self.body(first), self.body(second)) else {
                continue;
            };
            if a.body_type == BodyType::Static && b.body_type == BodyType::Static {
                continue;
            }
            if !collide::layers_allow(a, b) {
                continue;
            }
            let a_cores = cores(&a.shape);
            let b_cores = cores(&b.shape);
            let mut deepest: Option<Contact> = None;
            for a_core in &a_cores {
                let a_centre = a.position + a.rotation * a_core.local_centre();
                for b_core in &b_cores {
                    let b_centre = b.position + b.rotation * b_core.local_centre();
                    let Some(contact) = collide::collide_cores(
                        a_core, a_centre, a.rotation, b_core, b_centre, b.rotation,
                    ) else {
                        continue;
                    };
                    if deepest.is_none_or(|current| contact.depth > current.depth) {
                        deepest = Some(contact);
                    }
                }
            }
            let Some(contact) = deepest else {
                continue;
            };
            let is_trigger = a.is_trigger || b.is_trigger;
            contacts.push(ContactPair {
                first,
                second,
                contact,
                is_trigger,
                friction: (a.friction + b.friction) * 0.5,
            });
        }
        contacts
    }

    /// The pairs of bodies that are near one another.
    ///
    /// The bodies are put into a grid of square cells and only the bodies that
    /// share a cell are looked at. The forest has a hundred thousand meshes,
    /// but the physics world holds the bodies that move, which are few.
    fn near_pairs(&self) -> Vec<(BodyId, BodyId)> {
        let mut cells: HashMap<(i32, i32), Vec<BodyId>> = HashMap::new();
        for body in self.bodies() {
            let radius = body.shape.bounding_radius();
            let min_x = ((body.position.x - radius) / CELL_SIZE).floor() as i32;
            let max_x = ((body.position.x + radius) / CELL_SIZE).floor() as i32;
            let min_z = ((body.position.z - radius) / CELL_SIZE).floor() as i32;
            let max_z = ((body.position.z + radius) / CELL_SIZE).floor() as i32;
            for x in min_x..=max_x {
                for z in min_z..=max_z {
                    cells.entry((x, z)).or_default().push(body.id);
                }
            }
        }
        let mut pairs = HashSet::new();
        for bodies in cells.values() {
            if bodies.len() < 2 {
                continue;
            }
            for (index, first) in bodies.iter().enumerate() {
                for second in &bodies[index + 1..] {
                    let (low, high) = if first < second {
                        (*first, *second)
                    } else {
                        (*second, *first)
                    };
                    pairs.insert((low, high));
                }
            }
        }
        let mut pairs: Vec<_> = pairs.into_iter().collect();
        // The order of the pairs decides the order of the impulses, and a fixed
        // order makes the simulation the same on every run.
        pairs.sort_unstable();
        pairs
    }

    /// Solves the contacts with impulses.
    fn solve_contacts(&mut self, pairs: &[ContactPair]) {
        for pair in pairs {
            if pair.is_trigger {
                continue;
            }
            // A body that is asleep is woken by a body that comes at it with
            // enough speed.
            self.wake_sleeping_partner(pair.first, pair.second);
            let (Some(a), Some(b)) = (self.body(pair.first), self.body(pair.second)) else {
                continue;
            };
            let normal = pair.contact.normal;
            let point = pair.contact.point;
            let arm_a = point - a.position;
            let arm_b = point - b.position;
            let velocity_a = a.linear_velocity + a.angular_velocity.cross(arm_a);
            let velocity_b = b.linear_velocity + b.angular_velocity.cross(arm_b);
            let relative = velocity_b - velocity_a;
            let speed = relative.dot(normal);
            if speed > 0.0 {
                // The bodies are already moving apart.
                continue;
            }
            let effective = effective_mass(a, b, arm_a, arm_b, normal);
            if effective <= 1e-8 {
                continue;
            }
            // A soft landing does not bounce.
            let restitution = if speed.abs() < RESTITUTION_THRESHOLD {
                0.0
            } else {
                (a.restitution + b.restitution) * 0.5
            };
            let impulse = -(1.0 + restitution) * speed / effective;
            self.apply_impulse(pair.first, pair.second, arm_a, arm_b, normal * impulse);

            // The friction of the surface, along the direction the bodies slide
            // in.
            let (Some(a), Some(b)) = (self.body(pair.first), self.body(pair.second)) else {
                continue;
            };
            let velocity_a = a.linear_velocity + a.angular_velocity.cross(arm_a);
            let velocity_b = b.linear_velocity + b.angular_velocity.cross(arm_b);
            let relative = velocity_b - velocity_a;
            let tangent = relative - normal * relative.dot(normal);
            let length = tangent.length();
            if length < 1e-5 {
                continue;
            }
            let direction = tangent / length;
            let tangent_effective = effective_mass(a, b, arm_a, arm_b, direction);
            if tangent_effective <= 1e-8 {
                continue;
            }
            let friction = (-length / tangent_effective)
                .clamp(-pair.friction * impulse, pair.friction * impulse);
            self.apply_impulse(pair.first, pair.second, arm_a, arm_b, direction * friction);
        }
    }

    /// Wakes a body that is asleep when the other one comes at it.
    fn wake_sleeping_partner(&mut self, first: BodyId, second: BodyId) {
        let Some(a) = self.body(first) else {
            return;
        };
        let Some(b) = self.body(second) else {
            return;
        };
        let (a_sleeping, b_sleeping) = (a.sleeping, b.sleeping);
        if a_sleeping == b_sleeping {
            return;
        }
        let speed = if a_sleeping {
            b.linear_velocity.length()
        } else {
            a.linear_velocity.length()
        };
        if speed <= SLEEP_SPEED {
            return;
        }
        if a_sleeping {
            if let Some(a) = self.body_mut(first) {
                a.wake();
            }
        } else if let Some(b) = self.body_mut(second) {
            b.wake();
        }
    }

    /// Solves the joints with impulses, like the contacts: each one removes
    /// the relative speed along its constraint, and a hinge also removes the
    /// spin that is not about its axis.
    fn solve_joints(&mut self) {
        for joint in self.joints.clone() {
            let (Some(a), Some(b)) = (self.body(joint.first), self.body(joint.second)) else {
                continue;
            };
            if a.solver_inverse_mass() + b.solver_inverse_mass() <= 0.0 {
                continue;
            }
            // A joint to a moving body wakes the other one.
            let moving = (!a.sleeping && a.linear_velocity.length_squared() > 1e-4)
                || (!b.sleeping && b.linear_velocity.length_squared() > 1e-4);
            if moving {
                if let Some(body) = self.body_mut(joint.first) {
                    body.wake();
                }
                if let Some(body) = self.body_mut(joint.second) {
                    body.wake();
                }
            }
            let (Some(a), Some(b)) = (self.body(joint.first), self.body(joint.second)) else {
                continue;
            };
            if a.sleeping && b.sleeping {
                continue;
            }
            let anchor_a = a.position + a.rotation * joint.first_anchor;
            let anchor_b = b.position + b.rotation * joint.second_anchor;
            let arm_a = anchor_a - a.position;
            let arm_b = anchor_b - b.position;
            let error = anchor_b - anchor_a;
            let length = error.length();
            let normal = if length > 1e-6 {
                error / length
            } else {
                Vec3::ZERO
            };
            let velocity_a = a.linear_velocity + a.angular_velocity.cross(arm_a);
            let velocity_b = b.linear_velocity + b.angular_velocity.cross(arm_b);
            let speed = (velocity_b - velocity_a).dot(normal);
            if normal != Vec3::ZERO {
                let effective = effective_mass(a, b, arm_a, arm_b, normal);
                if effective > 1e-8 {
                    let impulse = match joint.kind {
                        JointKind::Spring { stiffness, damping } => {
                            let gain = damping.clamp(0.0, 1.0);
                            let desired = (-stiffness.max(0.0) * length).clamp(-50.0, 50.0);
                            ((desired - speed) * gain) / effective
                        }
                        _ => -speed / effective,
                    };
                    self.apply_impulse(joint.first, joint.second, arm_a, arm_b, normal * impulse);
                }
            }
            if let JointKind::Hinge { axis } = joint.kind {
                self.solve_hinge_axis(joint.first, joint.second, axis);
            }
        }
    }

    /// Removes the relative angular velocity of two bodies around every axis
    /// but `axis` (the first body's local axis).
    fn solve_hinge_axis(&mut self, first: BodyId, second: BodyId, axis: Vec3) {
        let (Some(a), Some(b)) = (self.body(first), self.body(second)) else {
            return;
        };
        let world_axis = (a.rotation * axis).normalize_or_zero();
        if world_axis == Vec3::ZERO {
            return;
        }
        let relative = b.angular_velocity - a.angular_velocity;
        let off_axis = relative - world_axis * relative.dot(world_axis);
        if off_axis.length_squared() < 1e-12 {
            return;
        }
        // Remove the whole off-axis vector: the impulse is along its unit
        // direction, with the effective angular mass of that direction.
        let direction = off_axis.normalize();
        let inertia_a = a.apply_inverse_inertia(direction);
        let inertia_b = b.apply_inverse_inertia(direction);
        let effective = direction.dot(inertia_a + inertia_b);
        if effective <= 1e-8 {
            return;
        }
        let angular_impulse = direction * (off_axis.length() / effective);
        if let Some(a) = self.body_mut(first) {
            let turn = a.apply_inverse_inertia(angular_impulse);
            a.angular_velocity += turn;
        }
        if let Some(b) = self.body_mut(second) {
            let turn = b.apply_inverse_inertia(angular_impulse);
            b.angular_velocity -= turn;
        }
    }

    /// Pulls the anchors of the joints back together after the integration.
    fn correct_joints(&mut self) {
        for _ in 0..2 {
            for joint in self.joints.clone() {
                let (Some(a), Some(b)) = (self.body(joint.first), self.body(joint.second)) else {
                    continue;
                };
                let inverse_total = a.solver_inverse_mass() + b.solver_inverse_mass();
                if inverse_total <= 0.0 {
                    continue;
                }
                let anchor_a = a.position + a.rotation * joint.first_anchor;
                let anchor_b = b.position + b.rotation * joint.second_anchor;
                let error = anchor_b - anchor_a;
                let length = error.length();
                if length <= POSITION_SLOP {
                    continue;
                }
                let normal = error / length;
                let correction = match joint.kind {
                    // A spring is pulled by the velocity solver alone.
                    JointKind::Spring { .. } => continue,
                    JointKind::Distance { length: rest } => {
                        let rest = rest.max(0.0);
                        let difference = length - rest;
                        if difference.abs() <= POSITION_SLOP {
                            continue;
                        }
                        // Positive: too far apart (pull in), negative: too
                        // close (push out).
                        (difference * POSITION_PERCENT / inverse_total)
                            .clamp(-MAX_POSITION_CORRECTION, MAX_POSITION_CORRECTION)
                    }
                    _ => (length * POSITION_PERCENT / inverse_total).min(MAX_POSITION_CORRECTION),
                };
                let shift = normal * correction;
                if let Some(a) = self.body_mut(joint.first) {
                    a.position += shift * a.solver_inverse_mass();
                }
                if let Some(b) = self.body_mut(joint.second) {
                    b.position -= shift * b.solver_inverse_mass();
                }
            }
        }
    }

    /// Gives an impulse to two bodies.
    ///
    /// The impulse points from the first body to the second one, so the first
    /// body is pushed back and the second one forward.
    fn apply_impulse(
        &mut self,
        first: BodyId,
        second: BodyId,
        arm_a: Vec3,
        arm_b: Vec3,
        impulse: Vec3,
    ) {
        if let Some(a) = self.body_mut(first)
            && a.solver_inverse_mass() > 0.0
        {
            a.linear_velocity -= impulse * a.solver_inverse_mass();
            a.angular_velocity -= a.apply_inverse_inertia(arm_a.cross(impulse));
        }
        if let Some(b) = self.body_mut(second)
            && b.solver_inverse_mass() > 0.0
        {
            b.linear_velocity += impulse * b.solver_inverse_mass();
            b.angular_velocity += b.apply_inverse_inertia(arm_b.cross(impulse));
        }
    }

    /// Pushes the bodies that are in one another apart.
    fn correct_positions(&mut self, pairs: &[ContactPair]) {
        for pair in pairs {
            if pair.is_trigger {
                continue;
            }
            let (Some(a), Some(b)) = (self.body(pair.first), self.body(pair.second)) else {
                continue;
            };
            let inverse_total = a.solver_inverse_mass() + b.solver_inverse_mass();
            if inverse_total <= 0.0 {
                continue;
            }
            let overlap = (pair.contact.depth - POSITION_SLOP).max(0.0);
            if overlap <= 0.0 {
                continue;
            }
            let correction =
                (overlap * POSITION_PERCENT / inverse_total).min(MAX_POSITION_CORRECTION);
            let shift = pair.contact.normal * correction;
            if let Some(a) = self.body_mut(pair.first) {
                a.position -= shift * a.solver_inverse_mass();
            }
            if let Some(b) = self.body_mut(pair.second) {
                b.position += shift * b.solver_inverse_mass();
            }
        }
    }

    /// Reports what began and what ended.
    fn report_events(&mut self, pairs: &[ContactPair]) {
        let mut current = HashSet::new();
        for pair in pairs {
            let key = (pair.first, pair.second);
            current.insert(key);
            if self.touching.contains(&key) {
                continue;
            }
            let kind = if pair.is_trigger {
                EventKind::TriggerEnter
            } else {
                EventKind::ContactBegin
            };
            self.events.push(PhysicsEvent {
                kind,
                first: pair.first,
                second: pair.second,
                point: pair.contact.point,
            });
        }
        let ended: Vec<(BodyId, BodyId)> = self
            .touching
            .iter()
            .filter(|key| !current.contains(key))
            .copied()
            .collect();
        for key in ended {
            let is_trigger = self.body(key.0).is_some_and(|body| body.is_trigger)
                || self.body(key.1).is_some_and(|body| body.is_trigger);
            self.events.push(PhysicsEvent {
                kind: if is_trigger {
                    EventKind::TriggerExit
                } else {
                    EventKind::ContactEnd
                },
                first: key.0,
                second: key.1,
                point: Vec3::ZERO,
            });
        }
        self.touching = current;
    }

    /// Puts the bodies that stand still to sleep.
    fn sleep(&mut self, delta: f32) {
        for body in self.bodies.iter_mut().flatten() {
            if body.body_type != BodyType::Dynamic || body.sleeping {
                continue;
            }
            let still = body.linear_velocity.length() < SLEEP_SPEED
                && body.angular_velocity.length() < SLEEP_SPEED;
            if still {
                body.still_time += delta;
                if body.still_time > SLEEP_TIME {
                    body.sleeping = true;
                    body.linear_velocity = Vec3::ZERO;
                    body.angular_velocity = Vec3::ZERO;
                }
            } else {
                body.still_time = 0.0;
            }
        }
    }

    /// Sends a ray into the world and returns what it hits.
    ///
    /// `layer` is the layer the ray is on and `mask` says which layers it can
    /// hit. The ray stops at the first body that it meets.
    pub fn raycast(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        layer: u8,
        mask: u8,
    ) -> Option<RayHit> {
        let direction = direction.normalize_or_zero();
        if direction == Vec3::ZERO {
            return None;
        }
        let mut best: Option<RayHit> = None;
        for body in self.bodies() {
            if body.layer & mask == 0 || layer & body.mask == 0 {
                continue;
            }
            for core in cores(&body.shape) {
                let centre = body.position + body.rotation * core.local_centre();
                let hit = match core {
                    Core::Point { radius, .. } => ray_sphere(origin, direction, centre, radius)
                        .map(|distance| {
                            let point = origin + direction * distance;
                            let normal = (point - centre).normalize_or_zero();
                            (distance, point, normal)
                        }),
                    Core::Box { half_extents } => {
                        ray_box(origin, direction, centre, body.rotation, half_extents).map(
                            |(distance, normal)| (distance, origin + direction * distance, normal),
                        )
                    }
                };
                let Some((distance, point, normal)) = hit else {
                    continue;
                };
                if distance < 0.0 || distance > max_distance {
                    continue;
                }
                if best.is_none_or(|current| distance < current.distance) {
                    best = Some(RayHit {
                        body: body.id,
                        distance,
                        point,
                        normal,
                    });
                }
            }
        }
        best
    }

    /// Sweeps a sphere of `radius` from `origin` along `direction` and
    /// returns the first body it meets.
    ///
    /// The shape cast is to the raycast what a character's volume is to its
    /// eye: a wall that a ray slips past is still hit by the body. Sphere
    /// cores are solved exactly (a ray against the sphere grown by the
    /// radius); boxes by conservative advancement in the box's own frame,
    /// which also handles a shape that already overlaps.
    pub fn sphere_cast(
        &self,
        origin: Vec3,
        radius: f32,
        direction: Vec3,
        max_distance: f32,
        layer: u8,
        mask: u8,
    ) -> Option<ShapeHit> {
        let direction = direction.normalize_or_zero();
        let radius = if radius.is_finite() {
            radius.max(0.0)
        } else {
            0.0
        };
        if direction == Vec3::ZERO
            || max_distance.is_nan()
            || max_distance <= 0.0
            || !origin.is_finite()
        {
            return None;
        }
        let mut best: Option<ShapeHit> = None;
        for body in self.bodies() {
            if body.layer & mask == 0 || layer & body.mask == 0 {
                continue;
            }
            for core in cores(&body.shape) {
                let centre = body.position + body.rotation * core.local_centre();
                let hit = match core {
                    Core::Point {
                        radius: core_radius,
                        ..
                    } => ray_sphere(origin, direction, centre, core_radius + radius).map(
                        |distance| {
                            let point = origin + direction * distance;
                            let normal = (point - centre).normalize_or_zero();
                            (distance, point, normal)
                        },
                    ),
                    Core::Box { half_extents } => swept_sphere_box(
                        origin,
                        direction,
                        centre,
                        body.rotation,
                        half_extents,
                        radius,
                        max_distance,
                    ),
                };
                let Some((distance, point, normal)) = hit else {
                    continue;
                };
                if distance < 0.0 || distance > max_distance {
                    continue;
                }
                if best.is_none_or(|current| distance < current.distance) {
                    best = Some(ShapeHit {
                        body: body.id,
                        distance,
                        point,
                        normal,
                    });
                }
            }
        }
        best
    }

    /// Pushes a vertical capsule (a character) horizontally out of the static
    /// bodies: wall push-out for a kinematic character controller.
    ///
    /// `feet` is the bottom tip of the capsule; `height` is its total height
    /// from feet to crown, so the capsule is the scene shape
    /// `Capsule { radius, half_height: height / 2 - radius }` centred at
    /// `feet + (0, height / 2, 0)`. The capsule is decomposed into the same
    /// cores the solver uses ([`cores`]), so this shares the narrow phase
    /// with the rigid-body world instead of growing a second one.
    ///
    /// Only the horizontal part of each contact is resolved: a floor contact
    /// (a mostly-vertical normal) never shoves the character sideways, and a
    /// wall contact slides the character along the wall. Vertical grounding
    /// stays the caller's job (the character stepper samples its own ground
    /// height), which is also why there is no capsule *sweep*: fast motion
    /// can tunnel through a thin wall between two calls. The caller is
    /// expected to call this after every fixed substep with a step small
    /// enough that the capsule cannot cross a wall in one step; the runtime
    /// character controller subdivides its frame delta to 1/60 s for exactly
    /// this reason.
    ///
    /// Returns the corrected feet position and, when a contact was resolved,
    /// the horizontal unit normal pointing from the wall toward the capsule
    /// (the direction the capsule was pushed). Triggers and non-static
    /// bodies are ignored. Layer/mask are not consulted: the capsule is
    /// not a body, so every static solid body counts.
    pub fn resolve_capsule_horizontal(
        &self,
        feet: Vec3,
        radius: f32,
        height: f32,
    ) -> (Vec3, Option<Vec3>) {
        let radius = radius.max(0.0);
        let half_height = (height * 0.5 - radius).max(0.0);
        let centre = feet + Vec3::new(0.0, radius + half_height, 0.0);
        let capsule_cores = cores(&Shape::Capsule {
            radius,
            half_height,
        });
        let mut corrected = feet;
        let mut push_normal: Option<Vec3> = None;
        // A few passes settle corners, where pushing out of one wall can
        // push into the next.
        for _ in 0..3 {
            let mut pushed = false;
            for body in self.bodies() {
                if body.body_type != BodyType::Static || body.is_trigger {
                    continue;
                }
                for core in &cores(&body.shape) {
                    let body_centre = body.position + body.rotation * core.local_centre();
                    for capsule_core in &capsule_cores {
                        // Recomputed per link, so the links above a push
                        // that already separated the capsule do not push
                        // the same depth again.
                        let capsule_centre = corrected + (centre - feet);
                        let link = capsule_centre + capsule_core.local_centre();
                        let Some((normal, depth)) = capsule_box_contact(
                            capsule_core,
                            link,
                            core,
                            body_centre,
                            body.rotation,
                        ) else {
                            continue;
                        };
                        let contact = Contact {
                            normal,
                            depth,
                            point: link,
                        };
                        // The normal points from the capsule to the body, so
                        // the capsule moves the other way. Vertical contacts
                        // (floors, ceilings) are the ground sampler's job.
                        let horizontal = Vec3::new(contact.normal.x, 0.0, contact.normal.z);
                        let horizontal_len = horizontal.length();
                        if horizontal_len < 0.5 {
                            continue;
                        }
                        let direction = horizontal / horizontal_len;
                        // Move along the horizontal direction far enough to
                        // gain `depth` of separation along the true normal.
                        let travel = contact.depth / horizontal_len;
                        corrected -= direction * travel;
                        push_normal = Some(-direction);
                        pushed = true;
                    }
                }
            }
            if !pushed {
                break;
            }
        }
        (corrected, push_normal)
    }

    /// The bodies that touch a point, in the order of their distance.
    pub fn overlaps(&self, point: Vec3, radius: f32, layer: u8, mask: u8) -> Vec<BodyId> {
        let mut hits = Vec::new();
        for body in self.bodies() {
            if body.layer & mask == 0 || layer & body.mask == 0 {
                continue;
            }
            for core in cores(&body.shape) {
                let centre = body.position + body.rotation * core.local_centre();
                let reach = core.radius() + radius;
                if centre.distance(point) <= reach {
                    hits.push(body.id);
                    break;
                }
            }
        }
        hits
    }
}

/// The (normal, depth) of a capsule link against a body core, for
/// [`PhysicsWorld::resolve_capsule_horizontal`].
///
/// A link whose centre is *inside* a box is pushed out through the nearest
/// face: the travel is the distance to that face plus the link radius, and
/// the normal points from the link into the box (the convention
/// [`collide_cores`] uses). The solver's own inside-a-box branch picks a
/// different face, which would shove a character along the wrong axis when
/// a step ends with a link centre inside a wall, so the character path
/// resolves it here and leaves the solver untouched.
fn capsule_box_contact(
    capsule_core: &Core,
    link: Vec3,
    core: &Core,
    body_centre: Vec3,
    body_rotation: Quat,
) -> Option<(Vec3, f32)> {
    let Core::Point { radius, .. } = capsule_core else {
        return None;
    };
    if let Core::Box { half_extents } = core {
        let local = body_rotation.inverse() * (link - body_centre);
        if local.x.abs() <= half_extents.x
            && local.y.abs() <= half_extents.y
            && local.z.abs() <= half_extents.z
        {
            let mut axis = 0_usize;
            let mut nearest = f32::MAX;
            for index in 0..3 {
                let to_face = half_extents[index] - local[index].abs();
                if to_face < nearest {
                    nearest = to_face;
                    axis = index;
                }
            }
            let mut outward = Vec3::ZERO;
            outward[axis] = if local[axis] >= 0.0 { 1.0 } else { -1.0 };
            let outward_world = body_rotation * outward;
            return Some((-outward_world, radius + nearest));
        }
    }
    collide::collide_cores(
        capsule_core,
        link,
        Quat::IDENTITY,
        core,
        body_centre,
        body_rotation,
    )
    .map(|contact| (contact.normal, contact.depth))
}

/// How much a body resists an impulse in a direction.
///
/// The value is the sum of the masses that have to be moved and of the turns
/// that have to be made around the point of the contact.
fn effective_mass(first: &Body, second: &Body, arm_a: Vec3, arm_b: Vec3, direction: Vec3) -> f32 {
    let mut total = first.solver_inverse_mass() + second.solver_inverse_mass();
    let cross_a = arm_a.cross(direction);
    total += direction.dot(first.apply_inverse_inertia(cross_a).cross(arm_a));
    let cross_b = arm_b.cross(direction);
    total += direction.dot(second.apply_inverse_inertia(cross_b).cross(arm_b));
    total
}

/// The test of a ray and a sphere.
fn ray_sphere(origin: Vec3, direction: Vec3, centre: Vec3, radius: f32) -> Option<f32> {
    let to_centre = origin - centre;
    let half = to_centre.dot(direction);
    let constant = to_centre.length_squared() - radius * radius;
    let discriminant = half * half - constant;
    if discriminant < 0.0 {
        return None;
    }
    let root = discriminant.sqrt();
    let near = -half - root;
    let far = -half + root;
    if far < 0.0 {
        return None;
    }
    Some(if near >= 0.0 { near } else { far })
}

/// The test of a ray and an oriented box.
fn ray_box(
    origin: Vec3,
    direction: Vec3,
    centre: Vec3,
    rotation: Quat,
    half: Vec3,
) -> Option<(f32, Vec3)> {
    let inverse = rotation.inverse();
    let local_origin = inverse * (origin - centre);
    let local_direction = inverse * direction;
    let mut near = 0.0_f32;
    let mut far = f32::MAX;
    let mut axis = 0_usize;
    let mut sign = -1.0_f32;
    for index in 0..3 {
        if local_direction[index].abs() < 1e-8 {
            if local_origin[index].abs() > half[index] {
                return None;
            }
            continue;
        }
        let inverse_direction = 1.0 / local_direction[index];
        let mut first = (-half[index] - local_origin[index]) * inverse_direction;
        let mut second = (half[index] - local_origin[index]) * inverse_direction;
        let mut side = -1.0_f32;
        if first > second {
            std::mem::swap(&mut first, &mut second);
            side = 1.0;
        }
        if first > near {
            near = first;
            axis = index;
            sign = side;
        }
        if second < far {
            far = second;
        }
        if near > far {
            return None;
        }
    }
    let mut normal = Vec3::ZERO;
    normal[axis] = sign;
    Some((near, rotation * normal))
}

/// Sweeps a sphere against a box by conservative advancement, in the box's
/// own frame.
///
/// Each iteration finds the distance from the sphere's centre to the box
/// (zero inside it) and advances the sweep by that distance minus the
/// radius: the sphere cannot touch anything sooner, so no contact is
/// skipped. Returns the travelled distance, the sphere's centre at contact
/// and the world-space contact normal.
fn swept_sphere_box(
    origin: Vec3,
    direction: Vec3,
    centre: Vec3,
    rotation: Quat,
    half_extents: Vec3,
    radius: f32,
    max_distance: f32,
) -> Option<(f32, Vec3, Vec3)> {
    let inverse = rotation.inverse();
    let local_origin = inverse * (origin - centre);
    let local_direction = inverse * direction;
    let mut travelled = 0.0_f32;
    for _ in 0..64 {
        let point = local_origin + local_direction * travelled;
        let closest = point.clamp(-half_extents, half_extents);
        let delta = point - closest;
        let distance = delta.length();
        // A tiny tolerance: exactly at contact the advance shrinks to
        // nothing and the loop would never satisfy the strict test.
        if distance <= radius + 1e-4 {
            // Inside the box the offset is zero: the normal is the face the
            // centre is closest to.
            let local_normal = if distance > 1e-6 {
                delta / distance
            } else {
                nearest_face_normal(point, half_extents)
            };
            return Some((
                travelled,
                origin + direction * travelled,
                rotation * local_normal,
            ));
        }
        travelled += distance - radius;
        if travelled > max_distance {
            return None;
        }
    }
    None
}

/// The outward normal of the face of the box that `point` (inside it) is
/// closest to.
fn nearest_face_normal(point: Vec3, half_extents: Vec3) -> Vec3 {
    let gaps = half_extents - point.abs();
    let axis = if gaps.x <= gaps.y && gaps.x <= gaps.z {
        0
    } else if gaps.y <= gaps.z {
        1
    } else {
        2
    };
    let mut normal = Vec3::ZERO;
    normal[axis] = if point[axis] >= 0.0 { 1.0 } else { -1.0 };
    normal
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ground(world: &mut PhysicsWorld) -> BodyId {
        let mut body = Body::new(
            0,
            Shape::Box {
                half_extents: Vec3::new(10.0, 0.5, 10.0),
            },
        );
        body.body_type = BodyType::Static;
        body.position = Vec3::new(0.0, -0.5, 0.0);
        world.add(body)
    }

    #[test]
    fn the_picture_interpolates_between_the_fixed_states() {
        // Gravity off, one body moving: each fixed step moves it by v * dt,
        // and the leftover accumulator picks a place between the last two
        // states (the picture lags the simulation by at most one step).
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        world.set_fixed_delta(1.0 / 60.0);
        let mut body = Body::new(0, Shape::Sphere { radius: 0.5 });
        body.linear_velocity = Vec3::new(60.0, 0.0, 0.0);
        let id = world.add(body);

        // Half a step: nothing simulated yet.
        assert_eq!(world.advance(0.5 / 60.0), 0);
        let (position, _) = world.interpolated_transform(id).unwrap();
        assert!(position.length() < 1e-6, "{position:?}");

        // The other half runs one step: the picture is at the previous
        // state because the accumulator is empty, and the body has moved.
        assert_eq!(world.advance(0.5 / 60.0), 1);
        let body = world.body(id).unwrap();
        let moved = body.position.x;
        assert!(moved > 0.99, "one step at 60 m/s: {moved}");
        let (position, _) = world.interpolated_transform(id).unwrap();
        assert!(position.length() < 1e-4, "{position:?}");

        // A third of a step on: the picture is a third of the way from the
        // previous state to the current one.
        assert_eq!(world.advance(1.0 / 180.0), 0);
        let (position, _) = world.interpolated_transform(id).unwrap();
        assert!(
            (position.x - moved / 3.0).abs() < 1e-4,
            "{position:?} vs {}",
            moved / 3.0
        );

        // Two thirds: two thirds of the way.
        world.advance(1.0 / 180.0);
        let (position, _) = world.interpolated_transform(id).unwrap();
        assert!(
            (position.x - moved * 2.0 / 3.0).abs() < 1e-4,
            "{position:?} vs {}",
            moved * 2.0 / 3.0
        );

        // A teleport does not interpolate: the picture jumps with it.
        world.set_transform(id, Vec3::new(10.0, 0.0, 0.0), Quat::IDENTITY);
        let (position, _) = world.interpolated_transform(id).unwrap();
        assert!((position.x - 10.0).abs() < 1e-4, "{position:?}");
    }

    #[test]
    fn a_sphere_cast_hits_a_wall_face_exactly() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        let mut wall = Body::new(
            0,
            Shape::Box {
                half_extents: Vec3::new(4.0, 4.0, 0.5),
            },
        );
        wall.body_type = BodyType::Static;
        wall.position = Vec3::new(0.0, 0.0, -6.0);
        world.add(wall);

        let cast = world
            .sphere_cast(Vec3::ZERO, 0.5, Vec3::new(0.0, 0.0, -1.0), 20.0, 1, u8::MAX)
            .expect("the cast should hit the wall");
        // The sphere touches the near face (z = -5.5) after 5 m.
        assert!((cast.distance - 5.0).abs() < 1e-3, "{}", cast.distance);
        assert!((cast.point.z - -5.0).abs() < 1e-3, "{:?}", cast.point);
        assert!(
            cast.normal.z > 0.99,
            "the normal points back: {:?}",
            cast.normal
        );
    }

    #[test]
    fn a_sphere_cast_hits_what_a_ray_slips_past() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        let mut pillar = Body::new(
            0,
            Shape::Box {
                half_extents: Vec3::new(0.25, 2.0, 0.25),
            },
        );
        pillar.body_type = BodyType::Static;
        pillar.position = Vec3::new(0.6, 0.0, -5.0);
        world.add(pillar);
        let direction = Vec3::new(0.0, 0.0, -1.0);

        // The ray passes 0.35 m beside the pillar and misses it.
        assert!(
            world
                .raycast(Vec3::ZERO, direction, 20.0, 1, u8::MAX)
                .is_none()
        );
        // A 0.5 m sphere touches the pillar's corner:
        // sqrt(0.35^2 + dz^2) = 0.5 at the near z face.
        let cast = world
            .sphere_cast(Vec3::ZERO, 0.5, direction, 20.0, 1, u8::MAX)
            .expect("the cast should graze the pillar");
        let expected = 5.0 - 0.25 - (0.5f32.powi(2) - 0.35f32.powi(2)).sqrt();
        assert!(
            (cast.distance - expected).abs() < 1e-2,
            "{} vs {expected}",
            cast.distance
        );
        // The normal points from the corner back at the cast.
        assert!(
            cast.normal.x < 0.0 && cast.normal.z > 0.0,
            "{:?}",
            cast.normal
        );
    }

    #[test]
    fn a_sphere_cast_hits_a_sphere_body_exactly() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        let mut sphere = Body::new(0, Shape::Sphere { radius: 1.0 });
        sphere.body_type = BodyType::Static;
        sphere.position = Vec3::new(0.0, 0.0, -5.0);
        world.add(sphere);
        let cast = world
            .sphere_cast(Vec3::ZERO, 0.5, Vec3::new(0.0, 0.0, -1.0), 20.0, 1, u8::MAX)
            .unwrap();
        // 5 m to the centre, minus the body radius and the cast radius.
        assert!((cast.distance - 3.5).abs() < 1e-4, "{}", cast.distance);
    }

    #[test]
    fn a_sphere_cast_respects_layers_and_its_distance() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        let mut wall = Body::new(
            0,
            Shape::Box {
                half_extents: Vec3::splat(1.0),
            },
        );
        wall.body_type = BodyType::Static;
        wall.layer = 2;
        wall.position = Vec3::new(0.0, 0.0, -4.0);
        world.add(wall);
        let direction = Vec3::new(0.0, 0.0, -1.0);
        // A cast on layer 1 only reaches layer 2 when its mask includes it.
        assert!(
            world
                .sphere_cast(Vec3::ZERO, 0.2, direction, 20.0, 1, 1)
                .is_none()
        );
        assert!(
            world
                .sphere_cast(Vec3::ZERO, 0.2, direction, 20.0, 1, 2)
                .is_some()
        );
        // Out of reach: the wall's near face is at 3 m.
        assert!(
            world
                .sphere_cast(Vec3::ZERO, 0.2, direction, 2.0, 1, 2)
                .is_none()
        );
    }

    #[test]
    fn a_sphere_cast_that_starts_overlapping_touches_at_zero() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        let mut wall = Body::new(
            0,
            Shape::Box {
                half_extents: Vec3::splat(1.0),
            },
        );
        wall.body_type = BodyType::Static;
        wall.position = Vec3::new(0.0, 0.0, -1.0);
        world.add(wall);
        // The origin is inside the box (z between -2 and 0).
        let cast = world
            .sphere_cast(Vec3::ZERO, 0.3, Vec3::new(0.0, 0.0, -1.0), 20.0, 1, u8::MAX)
            .unwrap();
        assert_eq!(cast.distance, 0.0);
        // A centre inside the box reports the nearest face.
        assert!(cast.normal.z > 0.99, "{:?}", cast.normal);
    }

    #[test]
    fn a_body_that_falls_lands_on_the_ground() {
        let mut world = PhysicsWorld::new(Vec3::new(0.0, -9.81, 0.0));
        ground(&mut world);
        let mut falling = Body::new(
            1,
            Shape::Box {
                half_extents: Vec3::splat(0.5),
            },
        );
        falling.position = Vec3::new(0.0, 3.0, 0.0);
        let id = world.add(falling);

        for _ in 0..180 {
            world.advance(FIXED_DELTA);
        }
        let body = world.body(id).expect("the body is in the world");
        assert!(
            body.position.y > 0.4 && body.position.y < 0.7,
            "the body is at {}",
            body.position.y
        );
        assert!(
            body.linear_velocity.y.abs() < 0.5,
            "the body is still moving: {}",
            body.linear_velocity.y
        );
    }

    #[test]
    fn a_body_that_falls_past_the_ground_keeps_falling() {
        let mut world = PhysicsWorld::new(Vec3::new(0.0, -9.81, 0.0));
        let mut falling = Body::new(0, Shape::Sphere { radius: 0.5 });
        falling.position = Vec3::new(0.0, 3.0, 0.0);
        let id = world.add(falling);
        for _ in 0..60 {
            world.advance(FIXED_DELTA);
        }
        let body = world.body(id).expect("the body is in the world");
        assert!(body.position.y < 0.0, "the body is at {}", body.position.y);
    }

    #[test]
    fn the_world_runs_on_a_fixed_timestep() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        // Without the air the body has to travel the whole way.
        world.set_linear_damping(0.0);
        world.set_angular_damping(0.0);
        let mut body = Body::new(0, Shape::Sphere { radius: 0.5 });
        body.linear_velocity = Vec3::new(1.0, 0.0, 0.0);
        let id = world.add(body);
        // A frame of a tenth of a second has to run six steps of a sixtieth.
        let steps = world.advance(0.1);
        assert_eq!(steps, 6);
        let body = world.body(id).expect("the body is in the world");
        assert!(
            (body.position.x - 0.1).abs() < 1e-4,
            "the body moved to {}",
            body.position.x
        );
    }

    #[test]
    fn a_trigger_reports_what_entered_it() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        let mut trigger = Body::new(
            0,
            Shape::Box {
                half_extents: Vec3::splat(1.0),
            },
        );
        trigger.is_trigger = true;
        trigger.position = Vec3::ZERO;
        let trigger_id = world.add(trigger);
        let mut moving = Body::new(1, Shape::Sphere { radius: 0.5 });
        moving.position = Vec3::new(-2.0, 0.0, 0.0);
        moving.linear_velocity = Vec3::new(2.0, 0.0, 0.0);
        let moving_id = world.add(moving);

        let mut entered = false;
        for _ in 0..120 {
            world.advance(FIXED_DELTA);
            for event in world.events() {
                if event.kind == EventKind::TriggerEnter
                    && (event.first == trigger_id || event.second == trigger_id)
                    && (event.first == moving_id || event.second == moving_id)
                {
                    entered = true;
                }
            }
        }
        assert!(entered, "the trigger never reported the entrance");
    }

    #[test]
    fn a_trigger_does_not_stop_the_body() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        let mut trigger = Body::new(
            0,
            Shape::Box {
                half_extents: Vec3::splat(1.0),
            },
        );
        trigger.is_trigger = true;
        world.add(trigger);
        let mut moving = Body::new(1, Shape::Sphere { radius: 0.5 });
        moving.position = Vec3::new(-2.0, 0.0, 0.0);
        moving.linear_velocity = Vec3::new(2.0, 0.0, 0.0);
        let id = world.add(moving);
        for _ in 0..120 {
            world.advance(FIXED_DELTA);
        }
        let body = world.body(id).expect("the body is in the world");
        assert!(
            body.position.x > 1.0,
            "the body stopped at {}",
            body.position.x
        );
    }

    #[test]
    fn a_ray_finds_the_body_that_is_in_its_way() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        let mut body = Body::new(
            0,
            Shape::Box {
                half_extents: Vec3::splat(1.0),
            },
        );
        body.position = Vec3::new(5.0, 0.0, 0.0);
        let id = world.add(body);
        let hit = world
            .raycast(Vec3::ZERO, Vec3::X, 100.0, 1, u8::MAX)
            .expect("the ray hits the body");
        assert_eq!(hit.body, id);
        assert!(
            (hit.distance - 4.0).abs() < 1e-3,
            "distance {}",
            hit.distance
        );
        assert!(hit.normal.x < -0.99, "normal {:?}", hit.normal);
    }

    #[test]
    fn a_ray_that_misses_everything_hits_nothing() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        let mut body = Body::new(
            0,
            Shape::Box {
                half_extents: Vec3::splat(1.0),
            },
        );
        body.position = Vec3::new(5.0, 0.0, 0.0);
        world.add(body);
        assert!(
            world
                .raycast(Vec3::ZERO, Vec3::Z, 100.0, 1, u8::MAX)
                .is_none()
        );
    }

    #[test]
    fn a_body_that_stands_still_falls_asleep() {
        let mut world = PhysicsWorld::new(Vec3::new(0.0, -9.81, 0.0));
        ground(&mut world);
        let mut resting = Body::new(
            1,
            Shape::Box {
                half_extents: Vec3::splat(0.5),
            },
        );
        resting.position = Vec3::new(0.0, 0.5, 0.0);
        let id = world.add(resting);
        for _ in 0..240 {
            world.advance(FIXED_DELTA);
        }
        let body = world.body(id).expect("the body is in the world");
        assert!(body.sleeping, "the body is still awake");
    }

    fn wall(world: &mut PhysicsWorld) -> BodyId {
        // A wall slab centred at x = 2, two metres thick in x, spanning
        // y in [-1, 3] and z in [-2, 2].
        let mut body = Body::new(
            0,
            Shape::Box {
                half_extents: Vec3::new(1.0, 2.0, 2.0),
            },
        );
        body.body_type = BodyType::Static;
        body.position = Vec3::new(2.0, 1.0, 0.0);
        world.add(body)
    }

    #[test]
    fn a_capsule_pushed_into_a_wall_comes_back_out_horizontally() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        wall(&mut world);
        // Feet inside the wall's x range; the capsule radius is 0.35, so its
        // side reaches x = 1.1 + 0.35 = 1.45, inside the wall face at x = 1.
        let (feet, normal) = world.resolve_capsule_horizontal(Vec3::new(1.1, 0.0, 0.0), 0.35, 1.8);
        let normal = normal.expect("the wall contact resolves");
        assert!((feet.x - 0.65).abs() < 1e-3, "feet at {}", feet.x);
        assert_eq!(feet.y, 0.0, "the push-out never moves the feet vertically");
        assert_eq!(feet.z, 0.0, "the push-out keeps the capsule on its lane");
        assert!(
            normal.x < -0.99,
            "normal points back at the player: {normal:?}"
        );
    }

    #[test]
    fn a_capsule_beside_a_wall_slides_without_sticking() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        wall(&mut world);
        // Exactly touching the face is not a contact.
        let (feet, normal) = world.resolve_capsule_horizontal(Vec3::new(0.65, 0.0, 0.0), 0.35, 1.8);
        assert_eq!(feet, Vec3::new(0.65, 0.0, 0.0));
        assert!(normal.is_none());
        // Overlapping in x but offset in z beyond the wall end is free.
        let (feet, normal) = world.resolve_capsule_horizontal(Vec3::new(1.1, 0.0, 3.0), 0.35, 1.8);
        assert_eq!(feet, Vec3::new(1.1, 0.0, 3.0));
        assert!(normal.is_none());
    }

    #[test]
    fn a_floor_contact_does_not_push_the_capsule_sideways() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        ground(&mut world);
        // Standing on the floor slab (top at y = 0): the capsule bottom link
        // overlaps the floor, but the contact normal is vertical.
        let (feet, normal) = world.resolve_capsule_horizontal(Vec3::new(0.0, -0.1, 0.0), 0.35, 1.8);
        assert_eq!(feet, Vec3::new(0.0, -0.1, 0.0));
        assert!(
            normal.is_none(),
            "a floor must not shove the capsule: {normal:?}"
        );
    }

    #[test]
    fn a_trigger_wall_does_not_block_a_capsule() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        let mut trigger = Body::new(
            0,
            Shape::Box {
                half_extents: Vec3::new(1.0, 2.0, 2.0),
            },
        );
        trigger.body_type = BodyType::Static;
        trigger.is_trigger = true;
        trigger.position = Vec3::new(2.0, 1.0, 0.0);
        world.add(trigger);
        let (feet, normal) = world.resolve_capsule_horizontal(Vec3::new(1.1, 0.0, 0.0), 0.35, 1.8);
        assert_eq!(feet, Vec3::new(1.1, 0.0, 0.0));
        assert!(normal.is_none());
    }

    #[test]
    fn a_ball_joint_keeps_a_falling_body_at_its_anchor() {
        let mut world = PhysicsWorld::new(Vec3::new(0.0, -9.81, 0.0));
        let mut anchor = Body::new(0, Shape::Sphere { radius: 0.5 });
        anchor.body_type = BodyType::Static;
        anchor.position = Vec3::new(0.0, 5.0, 0.0);
        let anchor_id = world.add(anchor);
        let mut hanging = Body::new(
            1,
            Shape::Box {
                half_extents: Vec3::splat(0.5),
            },
        );
        hanging.position = Vec3::new(2.0, 5.0, 0.0);
        let hanging_id = world.add(hanging);
        world.add_joint(Joint::new(anchor_id, hanging_id, JointKind::Ball));
        for _ in 0..120 {
            world.advance(FIXED_DELTA);
        }
        let body = world.body(hanging_id).expect("the body is in the world");
        let drifted = (body.position - Vec3::new(0.0, 5.0, 0.0)).length();
        assert!(
            drifted < 0.5,
            "the body drifted {drifted} m from its anchor"
        );
    }

    #[test]
    fn a_distance_joint_keeps_its_length() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        let mut first = Body::new(0, Shape::Sphere { radius: 0.2 });
        first.body_type = BodyType::Static;
        let first_id = world.add(first);
        let mut second = Body::new(1, Shape::Sphere { radius: 0.2 });
        second.position = Vec3::new(5.0, 0.0, 0.0);
        second.linear_velocity = Vec3::new(4.0, 0.0, 0.0);
        let second_id = world.add(second);
        world.add_joint(Joint::new(
            first_id,
            second_id,
            JointKind::Distance { length: 2.0 },
        ));
        for _ in 0..180 {
            world.advance(FIXED_DELTA);
        }
        let distance = world.body(second_id).unwrap().position.length();
        assert!((distance - 2.0).abs() < 0.3, "distance {distance}");
    }

    #[test]
    fn a_spring_pulls_two_bodies_together() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        let first_id = world.add(Body::new(0, Shape::Sphere { radius: 0.2 }));
        let mut second = Body::new(1, Shape::Sphere { radius: 0.2 });
        second.position = Vec3::new(5.0, 0.0, 0.0);
        let second_id = world.add(second);
        world.add_joint(Joint::new(
            first_id,
            second_id,
            JointKind::Spring {
                stiffness: 4.0,
                damping: 0.8,
            },
        ));
        for _ in 0..240 {
            world.advance(FIXED_DELTA);
        }
        let distance = world.body(second_id).unwrap().position.length();
        assert!(distance < 4.0, "the spring did not pull: {distance}");
    }

    #[test]
    fn a_hinge_removes_the_spin_that_is_not_about_its_axis() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        let mut frame = Body::new(
            0,
            Shape::Box {
                half_extents: Vec3::splat(0.2),
            },
        );
        frame.body_type = BodyType::Static;
        let frame_id = world.add(frame);
        let mut door = Body::new(
            1,
            Shape::Box {
                half_extents: Vec3::new(0.25, 0.25, 0.05),
            },
        );
        door.position = Vec3::new(0.5, 0.0, 0.0);
        let door_id = world.add(door);
        // The pivot is shared: the frame's anchor at the door's centre, the
        // door's anchor at its own centre. Anchoring both centres together
        // would drag the two bodies into one another.
        let mut joint = Joint::new(frame_id, door_id, JointKind::Hinge { axis: Vec3::Y });
        joint.first_anchor = Vec3::new(0.5, 0.0, 0.0);
        world.add_joint(joint);
        world.body_mut(door_id).unwrap().angular_velocity = Vec3::new(0.0, 0.0, 5.0);
        for _ in 0..60 {
            world.advance(FIXED_DELTA);
        }
        let spin = world.body(door_id).unwrap().angular_velocity;
        assert!(spin.z.abs() < 1.0, "off-axis spin {spin:?}");
    }

    #[test]
    fn removing_a_body_removes_its_joints() {
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        let first = world.add(Body::new(0, Shape::Sphere { radius: 0.2 }));
        let second = world.add(Body::new(1, Shape::Sphere { radius: 0.2 }));
        world.add_joint(Joint::new(first, second, JointKind::Ball));
        assert_eq!(world.joints().len(), 1);
        world.remove(second);
        assert!(world.joints().is_empty());
    }

    #[test]
    fn the_layers_keep_two_bodies_apart() {
        let mut world = PhysicsWorld::new(Vec3::new(0.0, -9.81, 0.0));
        let mut first = Body::new(
            0,
            Shape::Box {
                half_extents: Vec3::splat(1.0),
            },
        );
        first.layer = 1;
        first.mask = 1;
        first.body_type = BodyType::Static;
        world.add(first);
        let mut second = Body::new(
            1,
            Shape::Box {
                half_extents: Vec3::splat(1.0),
            },
        );
        second.layer = 2;
        second.mask = 2;
        second.position = Vec3::new(0.0, 0.5, 0.0);
        let id = world.add(second);
        for _ in 0..60 {
            world.advance(FIXED_DELTA);
        }
        let body = world.body(id).expect("the body is in the world");
        // The bodies are on different layers, so they pass through one another.
        assert!(body.position.y < 0.0, "the body is at {}", body.position.y);
    }
}
