//! Active ragdoll control: Stable-PD drives, balance, stumble/fall detection and get-up.
//!
//! The articulated body itself (the XPBD solver in [`crate::articulation`]) is
//! passive. This module adds the "muscles" and the "brain" on top of it:
//!
//! * **Drives** — every bone is pulled towards a target world orientation by a
//!   torque-limited Stable-PD angular spring (Tan et al., *Stable Proportional-
//!   Derivative Control*, 2011): `tau = I * (kp * (e - dt * w) - kd * w)`, where
//!   `e` is the shortest rotation from the current to the target orientation.
//!   The spring term evaluates the error at the predicted orientation
//!   (`e - dt * w`), which keeps the drive stable at coarse substeps.
//! * **Balance** — the centre of mass, its velocity, the support polygon of the
//!   foot contacts and the linear-inverted-pendulum capture point are tracked
//!   every step. When the feet are grounded a corrective hip torque steers the
//!   centre of mass back over the support polygon.
//! * **Stabilisation** — the chest and head are driven towards an upright
//!   orientation with extra gain (a vestibular counter-rotation).
//! * **Stumble / fall detection** — a small state machine watches the torso
//!   tilt, the pelvis height and the support margin.
//! * **Get-up** — from [`BalanceState::Fallen`] the ragdoll physically rises
//!   again: it tracks a crouched support pose, then blends to the standing
//!   target while the drives lift it. Nothing is teleported.

use crate::articulation::{ArticulatedRagdoll, RagdollBody, RagdollSpec};
use crate::shortest_rotvec;
use glam::{Quat, Vec2, Vec3};
use std::f32::consts::PI;
use vela_scene::Transform;

/// Up direction of the world the balance controller reasons about.
pub const WORLD_UP: Vec3 = Vec3::Y;

/// What a ragdoll is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RagdollMode {
    /// Frozen: nothing is stepped and the pose is left untouched.
    Off,
    /// Gravity, collisions and joints only; no drives, no balance.
    #[default]
    Passive,
    /// Muscle drives, balance correction, stumble/fall detection and get-up.
    Active,
}

impl RagdollMode {
    /// A short lower-case name, handy for logs and telemetry.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Passive => "passive",
            Self::Active => "active",
        }
    }
}

/// The balance / recovery state of an active ragdoll.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BalanceState {
    /// Not an active ragdoll (mode is not [`RagdollMode::Active`]).
    #[default]
    Inactive,
    /// Upright, grounded and the centre of mass is over the support polygon.
    Standing,
    /// Grounded but tilting or outside the support polygon: the recovery
    /// reflexes are working.
    Stumbling,
    /// Airborne after a shove, or past the tilt/height fall thresholds.
    Falling,
    /// On the ground and no longer moving: a candidate for get-up.
    Fallen,
    /// Physically tracking the get-up trajectory back to standing.
    GettingUp,
}

impl BalanceState {
    /// A short lower-case name, handy for logs and telemetry.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Standing => "standing",
            Self::Stumbling => "stumbling",
            Self::Falling => "falling",
            Self::Fallen => "fallen",
            Self::GettingUp => "getting up",
        }
    }
}

/// Which upright-stabilisation group a bone belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StabilizeGroup {
    /// No upright stabilisation.
    #[default]
    None,
    /// Torso bones (spine, chest): scaled by [`ActiveConfig::torso_stabilization`].
    Torso,
    /// The head: scaled by [`ActiveConfig::head_stabilization`].
    Head,
}

/// The angular muscle drive of one bone.
///
/// The stiffness and damping are gain-normalised: the torque is multiplied by
/// the bone's effective scalar inertia, so `stiffness` is a squared angular
/// frequency (1/s²) and `damping` an angular rate (1/s) whatever the bone's
/// size. `max_torque` (Nm) is the torque the muscle can produce at muscle
/// strength 1.0; `strength` is a per-bone scale on both gains and torque.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DriveSpec {
    pub stiffness: f32,
    pub damping: f32,
    pub max_torque: f32,
    pub strength: f32,
}

impl Default for DriveSpec {
    fn default() -> Self {
        Self {
            stiffness: 420.0,
            damping: 36.0,
            max_torque: 80.0,
            strength: 1.0,
        }
    }
}

/// Tunables of the active controller. Every field has a sensible default;
/// [`Default`] gives the values the tests and benchmarks are tuned with.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveConfig {
    /// Global muscle scale (1.0 = the bone drives as authored, 0 = limp).
    ///
    /// The humanoid's authored drives hold an unloaded limb but sag under the
    /// full body weight: measured over 7 s at the eight lab stations, 1.0
    /// leaves the pelvis at 0.73-0.88 m and stumbling, 1.5 at 0.82-0.88 m,
    /// while 2.0 and above hold 0.96-0.98 m of the 0.98 m standing height
    /// with `BalanceState::Standing`. 2.5 is the default: upright with ~1 cm
    /// sag and still compliant under shoves.
    pub muscle_strength: f32,
    /// How strongly the animated / target pose is tracked (0..=1). At 0 the
    /// ragdoll behaves like a passive ragdoll even in active mode.
    pub animation_weight: f32,
    /// Enables the centre-of-mass / support-polygon balance reflex.
    pub balance_enabled: bool,
    /// Corrective angular acceleration per metre of centre-of-mass offset (1/s²).
    pub balance_gain: f32,
    /// Corrective angular acceleration per metre per second of centre-of-mass
    /// horizontal velocity (1/s).
    pub balance_damping: f32,
    /// Upper limit of the balance torque in Nm (before the muscle scale).
    pub balance_max_torque: f32,
    /// Strength of the upright counter-rotation for torso bones (0..=1).
    pub torso_stabilization: f32,
    /// Strength of the upright counter-rotation for the head (0..=1).
    pub head_stabilization: f32,
    /// Torso tilt (radians) above which the ragdoll counts as stumbling.
    pub stumble_tilt: f32,
    /// Support-polygon margin (metres) below which it counts as stumbling.
    pub stumble_margin: f32,
    /// Torso tilt (radians) above which it counts as falling.
    pub fall_tilt: f32,
    /// Pelvis height (fraction of the standing height) below which it counts
    /// as falling.
    pub fall_height_ratio: f32,
    /// Pelvis height (fraction of standing) below which, while slow and
    /// grounded, the ragdoll counts as fallen.
    pub fallen_height_ratio: f32,
    /// Centre-of-mass speed (m/s) under which a low ragdoll is "at rest".
    pub fallen_speed: f32,
    /// How long it has to stay low and slow before it counts as fallen (s).
    pub fallen_delay: f32,
    /// Whether a fallen ragdoll starts getting up by itself.
    pub get_up_enabled: bool,
    /// Delay after being [`BalanceState::Fallen`] before get-up starts (s).
    pub get_up_delay: f32,
    /// Muscle boost applied while getting up.
    pub get_up_strength: f32,
    /// Time spent in the crouched support pose before rising (s).
    pub get_up_tuck_time: f32,
    /// Time the rise to standing takes (s).
    pub get_up_rise_time: f32,
    /// Fraction of the standing pelvis height that counts as "back up".
    pub get_up_settle_height: f32,
    /// How long get-up may take before it gives up and falls back (s).
    pub get_up_timeout: f32,
}

impl Default for ActiveConfig {
    fn default() -> Self {
        Self {
            muscle_strength: 2.5,
            animation_weight: 1.0,
            balance_enabled: true,
            balance_gain: 10.0,
            balance_damping: 4.0,
            balance_max_torque: 320.0,
            torso_stabilization: 0.45,
            head_stabilization: 0.8,
            stumble_tilt: 0.45,
            stumble_margin: 0.06,
            fall_tilt: 1.0,
            fall_height_ratio: 0.62,
            fallen_height_ratio: 0.42,
            fallen_speed: 0.6,
            fallen_delay: 0.4,
            get_up_enabled: true,
            get_up_delay: 0.6,
            get_up_strength: 1.25,
            get_up_tuck_time: 0.45,
            get_up_rise_time: 1.1,
            get_up_settle_height: 0.86,
            get_up_timeout: 3.0,
        }
    }
}

/// Balance telemetry of an active ragdoll, refreshed at the end of every
/// fixed step.
#[derive(Clone, Debug, Default)]
pub struct BalanceInfo {
    /// Centre of mass of the ragdoll, world space (m).
    pub com: Vec3,
    /// Velocity of the centre of mass, world space (m/s).
    pub com_velocity: Vec3,
    /// Convex hull of the foot contact points projected onto the ground
    /// plane (x, z), counter-clockwise. Empty while airborne.
    pub support_polygon: Vec<Vec2>,
    /// Centroid of the support polygon (x, z). Zero when airborne.
    pub support_center: Vec2,
    /// Signed distance of the centre of mass (x, z) to the support polygon:
    /// positive inside, negative outside. Zero when airborne.
    pub support_margin: f32,
    /// Linear inverted pendulum capture point `com + v * sqrt(h / g)` (x, z).
    pub capture_point: Vec2,
    /// Whether at least one foot is in contact with a support surface.
    pub grounded: bool,
    /// Tilt of the torso's up axis from world up (radians).
    pub torso_tilt: f32,
    /// Height of the pelvis (root joint) above the ground (m).
    pub pelvis_height: f32,
    /// Last known ground height under the ragdoll (m).
    pub ground_y: f32,
    /// The balance torque applied in the last substep (world space, Nm).
    pub balance_torque: Vec3,
}

impl BalanceInfo {
    /// Whether the centre of mass is horizontally inside the support polygon.
    pub fn com_in_support(&self) -> bool {
        self.grounded && self.support_margin >= 0.0
    }

    /// Whether the capture point is horizontally inside the support polygon.
    pub fn capture_point_in_support(&self) -> bool {
        if !self.grounded || self.support_polygon.is_empty() {
            return false;
        }
        signed_distance_to_polygon(&self.support_polygon, self.capture_point) >= 0.0
    }
}

/// One get-up in progress. Kept private to the controller.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GetUpPlan {
    pub elapsed: f32,
    pub facing: Quat,
}

/// Mutable controller state of one ragdoll.
pub(crate) struct ActiveState {
    /// Standing / desired local pose (one transform per bone).
    pub target_pose: Vec<Transform>,
    /// The pose the drives currently track (get-up blends it).
    pub effective_pose: Vec<Transform>,
    /// Optional crouched support pose used during the first get-up phase.
    pub getup_pose: Option<Vec<Transform>>,
    /// World orientation of the character frame.
    pub target_facing: Quat,
    /// World target rotation of every bone, rebuilt whenever a target changes.
    pub target_world_rot: Vec<Quat>,
    pub target_dirty: bool,
    pub state: BalanceState,
    pub air_time: f32,
    pub low_time: f32,
    pub fallen_time: f32,
    pub getup: Option<GetUpPlan>,
    /// How many times get-up was started / completed successfully.
    pub getups_started: u32,
    pub getups_completed: u32,
    pub balance: BalanceInfo,
    pub ground_y: f32,
    pub last_pelvis_height: f32,
    pub last_tilt: f32,
    pub last_balance_torque: Vec3,
}

impl ActiveState {
    pub(crate) fn new(spec: &RagdollSpec, rest_ground_y: f32) -> Self {
        let target_pose = spec.rest_local_pose();
        let mut state = Self {
            effective_pose: target_pose.clone(),
            target_pose,
            getup_pose: None,
            target_facing: Quat::IDENTITY,
            target_world_rot: vec![Quat::IDENTITY; spec.bones.len()],
            target_dirty: true,
            state: BalanceState::Inactive,
            air_time: 0.0,
            low_time: 0.0,
            fallen_time: 0.0,
            getup: None,
            getups_started: 0,
            getups_completed: 0,
            balance: BalanceInfo {
                ground_y: rest_ground_y,
                ..BalanceInfo::default()
            },
            ground_y: rest_ground_y,
            last_pelvis_height: spec.bones.first().map_or(0.0, |bone| bone.rest_position.y)
                - rest_ground_y,
            last_tilt: 0.0,
            last_balance_torque: Vec3::ZERO,
        };
        state.rebuild_target_world(spec);
        state
    }

    /// Recomputes the world target rotation of every bone from
    /// [`Self::effective_pose`] and [`Self::target_facing`].
    #[allow(clippy::needless_range_loop)]
    pub(crate) fn rebuild_target_world(&mut self, spec: &RagdollSpec) {
        for index in 0..spec.bones.len() {
            let local = self
                .effective_pose
                .get(index)
                .map_or(Quat::IDENTITY, |transform| transform.rotation.normalize());
            let parent = match spec.bones[index].parent {
                Some(parent) => self.target_world_rot[parent],
                None => self.target_facing,
            };
            let world = (parent * local).normalize();
            if let Some(slot) = self.target_world_rot.get_mut(index) {
                *slot = if world.is_finite() { world } else { parent };
            }
        }
        self.target_dirty = false;
    }

    #[allow(dead_code)]
    pub(crate) fn reset_timers(&mut self) {
        self.air_time = 0.0;
        self.low_time = 0.0;
        self.fallen_time = 0.0;
        self.getup = None;
        self.effective_pose.clone_from(&self.target_pose);
        self.target_dirty = true;
    }
}

/// Center of mass and its velocity, weighted by body mass.
pub(crate) fn center_of_mass(bodies: &[RagdollBody]) -> (Vec3, Vec3) {
    let mut total_mass = 0.0;
    let mut position = Vec3::ZERO;
    let mut velocity = Vec3::ZERO;
    for body in bodies {
        if body.inv_mass <= 0.0 {
            continue;
        }
        let mass = 1.0 / body.inv_mass;
        total_mass += mass;
        position += body.position * mass;
        velocity += body.linear_velocity * mass;
    }
    if total_mass > 0.0 {
        (position / total_mass, velocity / total_mass)
    } else {
        (Vec3::ZERO, Vec3::ZERO)
    }
}

/// The root joint (pelvis) position: the head of bone 0.
pub(crate) fn root_joint_position(spec: &RagdollSpec, bodies: &[RagdollBody]) -> Vec3 {
    let body = &bodies[0];
    let half = spec.bones[0].half_length;
    body.position - body.rotation * (Vec3::Y * half)
}

/// Convex hull of 2D points, counter-clockwise, without repeated points.
pub(crate) fn convex_hull_2d(points: &[Vec2]) -> Vec<Vec2> {
    let mut sorted: Vec<Vec2> = points
        .iter()
        .copied()
        .filter(|point| point.is_finite())
        .collect();
    sorted.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    sorted.dedup_by(|a, b| (*a - *b).length_squared() < 1e-10);
    if sorted.len() <= 2 {
        return sorted;
    }
    let cross = |o: Vec2, a: Vec2, b: Vec2| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let mut lower: Vec<Vec2> = Vec::with_capacity(sorted.len());
    for &point in &sorted {
        while lower.len() >= 2
            && cross(lower[lower.len() - 2], lower[lower.len() - 1], point) <= 1e-9
        {
            lower.pop();
        }
        lower.push(point);
    }
    let mut upper: Vec<Vec2> = Vec::with_capacity(sorted.len());
    for &point in sorted.iter().rev() {
        while upper.len() >= 2
            && cross(upper[upper.len() - 2], upper[upper.len() - 1], point) <= 1e-9
        {
            upper.pop();
        }
        upper.push(point);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

fn distance_to_segment(point: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let length_squared = ab.length_squared();
    if length_squared < 1e-12 {
        return point.distance(a);
    }
    let t = ((point - a).dot(ab) / length_squared).clamp(0.0, 1.0);
    point.distance(a + ab * t)
}

/// Signed distance from `point` to the convex polygon (x, z), positive inside.
/// A single point or a segment is handled as a degenerate polygon.
pub(crate) fn signed_distance_to_polygon(polygon: &[Vec2], point: Vec2) -> f32 {
    match polygon.len() {
        0 => 0.0,
        1 => -point.distance(polygon[0]),
        2 => -distance_to_segment(point, polygon[0], polygon[1]),
        _ => {
            let mut inside = true;
            let mut min_edge = f32::MAX;
            for index in 0..polygon.len() {
                let a = polygon[index];
                let b = polygon[(index + 1) % polygon.len()];
                let edge = b - a;
                let length = edge.length();
                if length < 1e-9 {
                    continue;
                }
                // Left normal of a counter-clockwise edge points inward.
                let inward = Vec2::new(-edge.y, edge.x) / length;
                let distance = (point - a).dot(inward);
                if distance < 0.0 {
                    inside = false;
                }
                min_edge = min_edge.min(distance);
            }
            if inside {
                min_edge.max(0.0)
            } else {
                let mut nearest = f32::MAX;
                for index in 0..polygon.len() {
                    let a = polygon[index];
                    let b = polygon[(index + 1) % polygon.len()];
                    nearest = nearest.min(distance_to_segment(point, a, b));
                }
                -nearest
            }
        }
    }
}

/// Tilt (radians) of a bone's local +Y axis from world up.
fn bone_tilt(body: &RagdollBody) -> f32 {
    let up = (body.rotation * Vec3::Y).normalize_or_zero();
    up.clamp_length_max(1.0).y.clamp(-1.0, 1.0).acos()
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn clamp_length(vector: Vec3, max_length: f32) -> Vec3 {
    let length = vector.length();
    if length > max_length && length > 1e-9 {
        vector * (max_length / length)
    } else {
        vector
    }
}

/// Blends the transforms of two local poses (`t = 0` gives `a`, `t = 1` gives `b`).
pub(crate) fn blend_local_poses(a: &[Transform], b: &[Transform], t: f32) -> Vec<Transform> {
    a.iter()
        .zip(b.iter())
        .map(|(from, to)| Transform {
            translation: from.translation.lerp(to.translation, t),
            rotation: from.rotation.slerp(to.rotation, t).normalize(),
            scale: from.scale.lerp(to.scale, t),
        })
        .collect()
}

impl ArticulatedRagdoll {
    /// Computes the muscle and balance torques for one substep of length `dt`
    /// and stores them in `self.scratch_torques`.
    pub(crate) fn compute_active_torques(&mut self, dt: f32) {
        self.scratch_torques.clear();
        self.scratch_torques.resize(self.bodies.len(), Vec3::ZERO);
        let config = &self.active_config;
        let global = config.muscle_strength * config.animation_weight.clamp(0.0, 1.0);
        self.active.last_balance_torque = Vec3::ZERO;
        if global <= 1e-4 || dt <= 0.0 {
            return;
        }
        let getup_boost = if self.active.state == BalanceState::GettingUp {
            config.get_up_strength.max(0.25)
        } else {
            1.0
        };
        let strength = global * getup_boost;
        let count = self.bodies.len();
        for index in 0..count {
            let bone = &self.spec.bones[index];
            let body = &self.bodies[index];
            let drive = bone.drive;
            let mut target = self.active.target_world_rot[index];
            let mut gain_scale = 1.0_f32;
            let stabilization = match bone.stabilize {
                StabilizeGroup::None => 0.0,
                StabilizeGroup::Torso => config.torso_stabilization.clamp(0.0, 1.0),
                StabilizeGroup::Head => config.head_stabilization.clamp(0.0, 1.0),
            };
            if stabilization > 0.0 {
                let target_up = target * Vec3::Y;
                if let Some(target_up) = target_up.try_normalize() {
                    let arc = Quat::from_rotation_arc(target_up, WORLD_UP).normalize();
                    if arc.is_finite() {
                        let upright = (arc * target).normalize();
                        target = target.slerp(upright, stabilization).normalize();
                        gain_scale += stabilization * 1.5;
                    }
                }
            }
            let error = shortest_rotvec((target * body.rotation.inverse()).normalize());
            let strength_bone = drive.strength.max(0.0);
            let kp = drive.stiffness.max(0.0) * strength_bone * gain_scale;
            let kd = drive.damping.max(0.0) * strength_bone * (0.5 + 0.5 * gain_scale);
            let omega = body.angular_velocity;
            // Stable PD: the spring term is evaluated at the predicted
            // orientation (error - dt * omega). The desired angular
            // acceleration is multiplied by the full world inertia tensor
            // rather than the scalar mean inertia: a limb capsule's axial
            // inertia is ~7x smaller than its bending inertia, and scaling
            // the torque by the mean over-drove twist about the bone axis
            // into ~9 rad/s shin chatter against the twist limit.
            let angular_accel = (error - omega * dt) * (kp * strength) - omega * (kd * strength);
            let torque = body.world_inertia() * angular_accel;
            let limit = drive.max_torque.max(0.0) * strength_bone * strength;
            self.scratch_torques[index] = clamp_length(torque, limit);
        }
        if config.balance_enabled && self.active.balance.grounded {
            let torque = self.balance_torque(global);
            if torque != Vec3::ZERO {
                let root = 0;
                let limit = config.balance_max_torque.max(0.0) * global;
                let torque = clamp_length(torque, limit);
                self.scratch_torques[root] += torque;
                self.active.last_balance_torque = torque;
            }
        }
    }

    /// Corrective hip torque that steers the centre of mass back over the
    /// support polygon (and damps its horizontal velocity).
    fn balance_torque(&self, strength: f32) -> Vec3 {
        let info = &self.active.balance;
        if !info.grounded || info.support_polygon.is_empty() {
            return Vec3::ZERO;
        }
        let config = &self.active_config;
        let offset = Vec3::new(
            info.com.x - info.support_center.x,
            0.0,
            info.com.z - info.support_center.y,
        );
        let velocity = Vec3::new(info.com_velocity.x, 0.0, info.com_velocity.z);
        // The further outside the support polygon (negative margin), the
        // harder the reflex pulls back.
        let urgency = 1.0 + (-info.support_margin * 8.0).clamp(0.0, 2.5);
        let corrective = -(WORLD_UP.cross(offset)) * (config.balance_gain * urgency)
            - WORLD_UP.cross(velocity) * config.balance_damping;
        // Whole-body inertia about the centre of mass.
        let mut inertia = 0.0;
        for body in &self.bodies {
            if body.inv_mass <= 0.0 {
                continue;
            }
            let mass = 1.0 / body.inv_mass;
            let arm = body.position - info.com;
            inertia += mass * arm.length_squared() + body.inertia_mean;
        }
        corrective * (inertia * strength)
    }

    /// Refreshes balance telemetry and runs the stumble / fall / get-up state
    /// machine at the end of one fixed step.
    pub(crate) fn finish_active_step(&mut self) {
        let h = self.config.fixed_delta;
        let config = self.active_config.clone();
        let spec = &self.spec;
        let bodies = &self.bodies;
        let (com, com_velocity) = center_of_mass(bodies);

        // Ground height: the lowest support contact of any bone this step.
        let mut ground_y = self.active.ground_y;
        let mut had_ground = false;
        for point in &self.ground_contacts {
            if point.y.is_finite() && (!had_ground || point.y < ground_y) {
                ground_y = point.y;
                had_ground = true;
            }
        }
        self.active.ground_y = ground_y;

        // Support polygon from the foot contacts.
        let mut polygon = self.active.balance.support_polygon.clone();
        polygon.clear();
        for point in &self.foot_contacts {
            polygon.push(Vec2::new(point.x, point.z));
        }
        let polygon = convex_hull_2d(&polygon);
        let grounded = !polygon.is_empty();
        let mut support_center = Vec2::ZERO;
        let mut support_margin = 0.0;
        if grounded {
            for point in &polygon {
                support_center += *point;
            }
            support_center /= polygon.len() as f32;
            support_margin = signed_distance_to_polygon(&polygon, Vec2::new(com.x, com.z));
        }

        let pelvis = root_joint_position(spec, bodies);
        let pelvis_height = pelvis.y - ground_y;
        // Torso tilt: the average up axis of the torso bones (root when none).
        let mut torso_up = Vec3::ZERO;
        let mut torso_count = 0.0_f32;
        for (index, bone) in spec.bones.iter().enumerate() {
            if bone.stabilize == StabilizeGroup::Torso {
                torso_up += bodies[index].rotation * Vec3::Y;
                torso_count += 1.0;
            }
        }
        let tilt = if torso_count > 0.0 {
            let up = (torso_up / torso_count).normalize_or_zero();
            up.clamp_length_max(1.0).y.clamp(-1.0, 1.0).acos()
        } else {
            bone_tilt(&bodies[0])
        };
        let gravity = self.config.gravity.length().max(1e-3);
        let pendulum_height = (com.y - ground_y).max(0.05);
        let capture_point = Vec2::new(com.x, com.z)
            + Vec2::new(com_velocity.x, com_velocity.z) * (pendulum_height / gravity).sqrt();
        let com_speed = com_velocity.length();

        self.active.balance = BalanceInfo {
            com,
            com_velocity,
            support_polygon: polygon,
            support_center,
            support_margin,
            capture_point,
            grounded,
            torso_tilt: tilt,
            pelvis_height,
            ground_y,
            balance_torque: self.active.last_balance_torque,
        };
        self.active.last_pelvis_height = pelvis_height;
        self.active.last_tilt = tilt;

        if self.mode != RagdollMode::Active {
            return;
        }

        // ---- get-up in progress ------------------------------------------
        if let Some(plan) = self.active.getup {
            let tuck = config.get_up_tuck_time.max(0.0);
            let rise = config.get_up_rise_time.max(0.05);
            let plan = GetUpPlan {
                elapsed: plan.elapsed + h,
                facing: plan.facing,
            };
            self.active.getup = Some(plan);
            let elapsed = plan.elapsed;
            let tuck_pose = self
                .active
                .getup_pose
                .clone()
                .unwrap_or_else(|| self.active.target_pose.clone());
            let pose = if elapsed < tuck {
                tuck_pose
            } else {
                let t = smoothstep((elapsed - tuck) / rise);
                blend_local_poses(&tuck_pose, &self.active.target_pose, t)
            };
            self.active.effective_pose = pose;
            self.active.rebuild_target_world(&self.spec);
            let upright_enough = pelvis_height > config.get_up_settle_height * self.stand_height
                && tilt < 0.35
                && grounded;
            if upright_enough && elapsed >= tuck + rise * 0.75 {
                self.active.state = BalanceState::Standing;
                self.active.getup = None;
                self.active.getups_completed += 1;
                self.active
                    .effective_pose
                    .clone_from(&self.active.target_pose);
                self.active.rebuild_target_world(&self.spec);
                self.active.low_time = 0.0;
                self.active.fallen_time = 0.0;
            } else if elapsed > tuck + rise + config.get_up_timeout.max(0.25) {
                // Gave up; the body is handed back to the fall detector.
                self.active.state = BalanceState::Fallen;
                self.active.getup = None;
                self.active.fallen_time = 0.0;
                self.active
                    .effective_pose
                    .clone_from(&self.active.target_pose);
                self.active.rebuild_target_world(&self.spec);
            }
            return;
        }

        // ---- timers -------------------------------------------------------
        let low = pelvis_height < config.fallen_height_ratio * self.stand_height
            && com_speed < config.fallen_speed;
        if low && grounded {
            self.active.low_time += h;
        } else {
            self.active.low_time = 0.0;
        }
        if grounded {
            self.active.air_time = 0.0;
        } else {
            self.active.air_time += h;
        }

        let low_threshold = config.fall_height_ratio * self.stand_height;
        match self.active.state {
            BalanceState::Inactive => {
                self.active.state = BalanceState::Standing;
            }
            BalanceState::Fallen => {
                // Only a real lift (being carried or pushed up) leaves Fallen;
                // otherwise the ragdoll waits, then gets up by itself.
                if grounded && pelvis_height > low_threshold && tilt < config.stumble_tilt {
                    self.active.state = BalanceState::Stumbling;
                    self.active.fallen_time = 0.0;
                } else {
                    self.active.fallen_time += h;
                    if config.get_up_enabled
                        && self.active.fallen_time >= config.get_up_delay.max(0.0)
                    {
                        self.begin_get_up();
                    }
                }
            }
            _ => {
                if self.active.low_time >= config.fallen_delay.max(0.0) {
                    self.active.state = BalanceState::Fallen;
                    self.active.fallen_time = 0.0;
                } else if tilt > config.fall_tilt
                    || pelvis_height < low_threshold
                    || (!grounded
                        && self.active.air_time > 0.12
                        && pelvis_height < 0.9 * self.stand_height)
                {
                    self.active.state = BalanceState::Falling;
                } else if grounded
                    && (tilt > config.stumble_tilt || support_margin < -config.stumble_margin)
                {
                    self.active.state = BalanceState::Stumbling;
                } else if grounded
                    && tilt < config.stumble_tilt * 0.8
                    && support_margin > -config.stumble_margin * 0.6
                {
                    self.active.state = BalanceState::Standing;
                }
            }
        }
    }

    /// Starts (or restarts) the get-up trajectory. Returns `false` when the
    /// ragdoll is not active or a get-up is already running.
    pub(crate) fn begin_get_up(&mut self) -> bool {
        if self.mode != RagdollMode::Active || self.active.getup.is_some() {
            return false;
        }
        self.active.getup = Some(GetUpPlan {
            elapsed: 0.0,
            facing: self.active.target_facing,
        });
        self.active.state = BalanceState::GettingUp;
        self.active.getups_started += 1;
        self.active.fallen_time = 0.0;
        self.active.low_time = 0.0;
        let tuck_pose = self
            .active
            .getup_pose
            .clone()
            .unwrap_or_else(|| self.active.target_pose.clone());
        self.active.effective_pose = tuck_pose;
        self.active.rebuild_target_world(&self.spec);
        true
    }

    /// Prepares the controller when the mode changes.
    pub(crate) fn reset_active_state(&mut self, mode: RagdollMode) {
        self.active.getup = None;
        self.active.last_balance_torque = Vec3::ZERO;
        self.active
            .effective_pose
            .clone_from(&self.active.target_pose);
        self.active.rebuild_target_world(&self.spec);
        self.active.air_time = 0.0;
        self.active.low_time = 0.0;
        self.active.fallen_time = 0.0;
        self.active.state = match mode {
            RagdollMode::Active => BalanceState::Standing,
            _ => BalanceState::Inactive,
        };
        self.active.balance.grounded = false;
        self.active.balance.support_polygon.clear();
        self.active.balance.support_margin = 0.0;
        self.active.balance.balance_torque = Vec3::ZERO;
    }
}

/// Wraps an angle to (-PI, PI].
#[allow(dead_code)]
pub(crate) fn wrap_angle(angle: f32) -> f32 {
    let wrapped = angle.rem_euclid(2.0 * PI);
    if wrapped > PI {
        wrapped - 2.0 * PI
    } else {
        wrapped
    }
}
