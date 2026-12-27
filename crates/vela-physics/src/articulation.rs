//! XPBD articulated ragdoll: rigid bone bodies joined by ball joints with
//! swing/twist limits, ground and self collisions, fixed-delta stepping and
//! interpolation. The active control layer (muscle drives, balance, get-up)
//! lives in [`crate::active`].

use crate::active::{ActiveConfig, ActiveState, DriveSpec, RagdollMode, StabilizeGroup};
use glam::{Mat3, Quat, Vec3};
use vela_scene::Transform;

/// Shortest rotation vector of a quaternion: axis * angle, angle in `[0, PI]`.
pub fn shortest_rotvec(rotation: Quat) -> Vec3 {
    let q = rotation.normalize();
    let (x, y, z, w) = (q.x, q.y, q.z, q.w);
    let sign = if w < 0.0 { -1.0 } else { 1.0 };
    let (x, y, z, w) = (x * sign, y * sign, z * sign, w * sign);
    let sin_half = (x * x + y * y + z * z).sqrt();
    if sin_half < 1e-8 {
        return Vec3::new(x, y, z) * 2.0;
    }
    let angle = 2.0 * sin_half.atan2(w.clamp(-1.0, 1.0));
    Vec3::new(x, y, z) * (angle / sin_half)
}

/// One bone of the ragdoll skeleton.
#[derive(Clone, Debug)]
pub struct RagdollBone {
    pub name: String,
    pub parent: Option<usize>,
    /// World rest position of the body centre (standing pose).
    pub rest_position: Vec3,
    /// World rest orientation; local `+Y` points from the bone head to its tail.
    pub rest_rotation: Quat,
    /// Half length (centre to head/tail) and collision radius.
    pub half_length: f32,
    pub radius: f32,
    pub mass: f32,
    /// Joint connection point on the parent body in the parent's local frame.
    pub parent_anchor_local: Vec3,
    /// Swing cone half-angle and twist limit about the bone axis (radians).
    pub swing_limit: f32,
    pub twist_limit: f32,
    pub drive: DriveSpec,
    pub stabilize: StabilizeGroup,
    pub foot: bool,
}

/// Geometry + material description of an articulated ragdoll.
#[derive(Clone, Debug)]
pub struct RagdollSpec {
    pub bones: Vec<RagdollBone>,
    pub ground_y: f32,
}

/// Rest *local* pose of every bone (relative to its parent, root in world).
pub fn rest_local_pose(spec: &RagdollSpec) -> Vec<Transform> {
    spec.bones
        .iter()
        .map(|bone| match bone.parent {
            None => Transform {
                translation: bone.rest_position,
                rotation: bone.rest_rotation,
                scale: Vec3::ONE,
            },
            Some(parent) => {
                let p = &spec.bones[parent];
                let inverse = p.rest_rotation.inverse();
                Transform {
                    translation: inverse * (bone.rest_position - p.rest_position),
                    rotation: (inverse * bone.rest_rotation).normalize(),
                    scale: Vec3::ONE,
                }
            }
        })
        .collect()
}

impl RagdollSpec {
    pub fn rest_local_pose(&self) -> Vec<Transform> {
        rest_local_pose(self)
    }

    /// Builds a spec from a generic bone list whose rest positions are given
    /// in world space.
    pub fn from_bones(bones: Vec<RagdollBone>, ground_y: f32) -> Self {
        Self { bones, ground_y }
    }

    /// A standing upright humanoid about `height` metres tall, facing `+Z`.
    /// Arms are in a T-pose (along X), legs straight down, feet along `+Z`.
    pub fn humanoid(height: f32, ground_y: f32) -> Self {
        let s = height / 1.8;
        let up = Quat::IDENTITY;
        let down = Quat::from_rotation_x(core::f32::consts::PI);
        let left = Quat::from_rotation_z(core::f32::consts::FRAC_PI_2); // +Y -> -X
        let right = Quat::from_rotation_z(-core::f32::consts::FRAC_PI_2); // +Y -> +X
        let forward = Quat::from_rotation_x(core::f32::consts::FRAC_PI_2); // +Y -> +Z
        let y0 = ground_y;
        let mut bones: Vec<RagdollBone> = Vec::new();

        let mut add = |name: &str,
                       parent: Option<usize>,
                       center: Vec3,
                       rotation: Quat,
                       half_length: f32,
                       radius: f32,
                       mass: f32,
                       anchor: Vec3,
                       drive: DriveSpec,
                       stabilize: StabilizeGroup,
                       foot: bool| {
            bones.push(RagdollBone {
                name: name.to_owned(),
                parent,
                rest_position: Vec3::new(center.x * s, y0 + center.y * s, center.z * s),
                rest_rotation: rotation,
                half_length: half_length * s,
                radius: radius * s,
                mass,
                parent_anchor_local: anchor * s,
                swing_limit: 0.9,
                twist_limit: 0.6,
                drive,
                stabilize,
                foot,
            });
        };
        // Muscle gains have to support a ~100 kg body through straight legs:
        // the knee carries ~165 Nm at a 0.1 rad bend, so the old 60 Nm cap
        // buckled immediately under gravity.
        let strong = DriveSpec {
            stiffness: 900.0,
            damping: 60.0,
            max_torque: 1200.0,
            strength: 1.0,
        };
        let limb = DriveSpec {
            stiffness: 700.0,
            damping: 45.0,
            max_torque: 600.0,
            strength: 0.85,
        };
        let weak = DriveSpec {
            stiffness: 500.0,
            damping: 32.0,
            max_torque: 200.0,
            strength: 0.6,
        };

        // pelvis head at 0.90, length 0.16 -> centre 0.98, tail 1.06
        add(
            "pelvis",
            None,
            Vec3::new(0.0, 0.98, 0.0),
            up,
            0.08,
            0.12,
            10.0,
            Vec3::ZERO,
            strong,
            StabilizeGroup::Torso,
            false,
        );
        // spine head 1.06, len 0.22 -> centre 1.17, tail 1.28
        add(
            "spine",
            Some(0),
            Vec3::new(0.0, 1.17, 0.0),
            up,
            0.11,
            0.11,
            8.0,
            Vec3::new(0.0, 0.08, 0.0),
            strong,
            StabilizeGroup::Torso,
            false,
        );
        // chest head 1.28, len 0.22 -> centre 1.39, tail 1.50
        add(
            "chest",
            Some(1),
            Vec3::new(0.0, 1.39, 0.0),
            up,
            0.11,
            0.13,
            12.0,
            Vec3::new(0.0, 0.11, 0.0),
            strong,
            StabilizeGroup::Torso,
            false,
        );
        // head head 1.50, len 0.20 -> centre 1.60, tail 1.70
        add(
            "head",
            Some(2),
            Vec3::new(0.0, 1.60, 0.0),
            up,
            0.10,
            0.10,
            5.0,
            Vec3::new(0.0, 0.11, 0.0),
            strong,
            StabilizeGroup::Head,
            false,
        );
        // left arm (points -X): shoulder at chest local (-0.22, 0.06);
        // upper arm centre = shoulder + left*0.15 = (-0.37, 1.45), tail -0.52;
        // lower arm centre = tail + left*0.13 = (-0.65, 1.45).
        add(
            "upper_arm_l",
            Some(2),
            Vec3::new(-0.37, 1.45, 0.0),
            left,
            0.15,
            0.055,
            2.5,
            Vec3::new(-0.22, 0.06, 0.0),
            limb,
            StabilizeGroup::None,
            false,
        );
        add(
            "lower_arm_l",
            Some(4),
            Vec3::new(-0.65, 1.45, 0.0),
            left,
            0.13,
            0.045,
            2.0,
            Vec3::new(0.0, 0.15, 0.0),
            weak,
            StabilizeGroup::None,
            false,
        );
        // right arm (points +X)
        add(
            "upper_arm_r",
            Some(2),
            Vec3::new(0.37, 1.45, 0.0),
            right,
            0.15,
            0.055,
            2.5,
            Vec3::new(0.22, 0.06, 0.0),
            limb,
            StabilizeGroup::None,
            false,
        );
        add(
            "lower_arm_r",
            Some(6),
            Vec3::new(0.65, 1.45, 0.0),
            right,
            0.13,
            0.045,
            2.0,
            Vec3::new(0.0, 0.15, 0.0),
            weak,
            StabilizeGroup::None,
            false,
        );
        // legs point down: hip head 0.90; thigh len 0.42 -> centre 0.69, tail 0.48
        // Legs: hip head 0.90 at x = ±0.14; thigh half 0.21 -> centre 0.69,
        // tail 0.48; shin half 0.2125 -> centre 0.2675, tail 0.055; feet are
        // 0.32 m capsules resting on the ground (centre y = radius 0.055).
        add(
            "thigh_l",
            Some(0),
            Vec3::new(-0.14, 0.69, 0.0),
            down,
            0.21,
            0.075,
            7.0,
            Vec3::new(-0.14, -0.08, 0.0),
            limb,
            StabilizeGroup::None,
            false,
        );
        add(
            "shin_l",
            Some(8),
            Vec3::new(-0.14, 0.2675, 0.0),
            down,
            0.2125,
            0.055,
            4.0,
            Vec3::new(0.0, 0.21, 0.0),
            limb,
            StabilizeGroup::None,
            false,
        );
        add(
            "foot_l",
            Some(9),
            Vec3::new(-0.14, 0.055, 0.16),
            forward,
            0.16,
            0.055,
            1.6,
            Vec3::new(0.0, 0.2125, 0.0),
            limb,
            StabilizeGroup::None,
            true,
        );
        add(
            "thigh_r",
            Some(0),
            Vec3::new(0.14, 0.69, 0.0),
            down,
            0.21,
            0.075,
            7.0,
            Vec3::new(0.14, -0.08, 0.0),
            limb,
            StabilizeGroup::None,
            false,
        );
        add(
            "shin_r",
            Some(11),
            Vec3::new(0.14, 0.2675, 0.0),
            down,
            0.2125,
            0.055,
            4.0,
            Vec3::new(0.0, 0.21, 0.0),
            limb,
            StabilizeGroup::None,
            false,
        );
        add(
            "foot_r",
            Some(12),
            Vec3::new(0.14, 0.055, 0.16),
            forward,
            0.16,
            0.055,
            1.6,
            Vec3::new(0.0, 0.2125, 0.0),
            limb,
            StabilizeGroup::None,
            true,
        );

        Self { bones, ground_y }
    }
}

/// Stepping and solver configuration.
#[derive(Clone, Debug)]
pub struct RagdollConfig {
    pub fixed_delta: f32,
    pub substeps: u32,
    pub iterations: u32,
    pub gravity: Vec3,
    pub ground_friction: f32,
    pub restitution: f32,
    pub joint_damping: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub self_collision: bool,
    pub limits_enabled: bool,
}

impl Default for RagdollConfig {
    fn default() -> Self {
        Self {
            fixed_delta: 1.0 / 120.0,
            substeps: 2,
            iterations: 6,
            gravity: Vec3::new(0.0, -9.81, 0.0),
            ground_friction: 0.85,
            restitution: 0.02,
            joint_damping: 0.6,
            linear_damping: 0.05,
            angular_damping: 0.15,
            self_collision: false,
            limits_enabled: true,
        }
    }
}

/// One simulated rigid bone body (capsule).
#[derive(Clone, Debug)]
pub struct RagdollBody {
    pub position: Vec3,
    pub rotation: Quat,
    pub linear_velocity: Vec3,
    pub angular_velocity: Vec3,
    pub previous_position: Vec3,
    pub previous_rotation: Quat,
    pub inv_mass: f32,
    /// Inverse principal inertia (body space): (perp, axial, perp).
    pub inv_inertia: Vec3,
    pub inertia_mean: f32,
    pub half_length: f32,
    pub radius: f32,
    pub foot: bool,
    pub parent: Option<usize>,
}

impl RagdollBody {
    fn from_bone(bone: &RagdollBone) -> Self {
        let mass = bone.mass.max(1e-3);
        let length = bone.half_length * 2.0;
        let i_perp = mass * (3.0 * bone.radius * bone.radius + length * length) / 12.0;
        let i_axis = 0.5 * mass * bone.radius * bone.radius;
        Self {
            position: bone.rest_position,
            rotation: bone.rest_rotation,
            linear_velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            previous_position: bone.rest_position,
            previous_rotation: bone.rest_rotation,
            inv_mass: 1.0 / mass,
            inv_inertia: Vec3::new(
                1.0 / i_perp.max(1e-6),
                1.0 / i_axis.max(1e-6),
                1.0 / i_perp.max(1e-6),
            ),
            inertia_mean: (i_perp * 2.0 + i_axis) / 3.0,
            half_length: bone.half_length,
            radius: bone.radius,
            foot: bone.foot,
            parent: bone.parent,
        }
    }

    fn world_inv_inertia(&self) -> Mat3 {
        let r = Mat3::from_quat(self.rotation);
        let d = Mat3::from_diagonal(self.inv_inertia);
        r * d * r.transpose()
    }

    /// World-space inertia tensor (the inverse of [`Self::world_inv_inertia`]).
    pub(crate) fn world_inertia(&self) -> Mat3 {
        let inertia = Vec3::new(
            1.0 / self.inv_inertia.x.max(1e-9),
            1.0 / self.inv_inertia.y.max(1e-9),
            1.0 / self.inv_inertia.z.max(1e-9),
        );
        let r = Mat3::from_quat(self.rotation);
        r * Mat3::from_diagonal(inertia) * r.transpose()
    }

    fn apply_impulse(&mut self, impulse: Vec3, point: Vec3) {
        if self.inv_mass <= 0.0 {
            return;
        }
        self.linear_velocity += impulse * self.inv_mass;
        let arm = point - self.position;
        self.angular_velocity += self.world_inv_inertia() * arm.cross(impulse);
    }
}

/// The articulated ragdoll.
pub struct ArticulatedRagdoll {
    pub(crate) bodies: Vec<RagdollBody>,
    pub(crate) spec: RagdollSpec,
    pub(crate) config: RagdollConfig,
    pub(crate) mode: RagdollMode,
    pub(crate) active: ActiveState,
    pub(crate) active_config: ActiveConfig,
    pub(crate) ground_contacts: Vec<Vec3>,
    pub(crate) foot_contacts: Vec<Vec3>,
    /// Indices of bodies in ground contact during the current substep.
    contact_bodies: Vec<usize>,
    pub(crate) stand_height: f32,
    pub(crate) scratch_torques: Vec<Vec3>,
    accumulator: f32,
    /// Rest relative rotation of each bone to its parent (for limit cones).
    rest_relative: Vec<Quat>,
    /// Joint-local head anchor of each bone (always `(0, -half_length, 0)`).
    child_anchor_local: Vec<Vec3>,
    pub steps: u64,
}

impl ArticulatedRagdoll {
    /// Builds the ragdoll in its standing rest pose.
    pub fn new(spec: RagdollSpec) -> Self {
        let bodies: Vec<RagdollBody> = spec.bones.iter().map(RagdollBody::from_bone).collect();
        let stand_height = spec
            .bones
            .first()
            .map_or(0.98, |bone| bone.rest_position.y - spec.ground_y);
        let rest_relative = spec
            .bones
            .iter()
            .map(|bone| match bone.parent {
                None => Quat::IDENTITY,
                Some(parent) => {
                    (spec.bones[parent].rest_rotation.inverse() * bone.rest_rotation).normalize()
                }
            })
            .collect();
        let child_anchor_local: Vec<Vec3> = spec
            .bones
            .iter()
            .map(|bone| Vec3::new(0.0, -bone.half_length, 0.0))
            .collect();
        let active = ActiveState::new(&spec, spec.ground_y);
        Self {
            bodies,
            active_config: ActiveConfig::default(),
            active,
            spec,
            config: RagdollConfig::default(),
            mode: RagdollMode::Off,
            ground_contacts: Vec::new(),
            foot_contacts: Vec::new(),
            contact_bodies: Vec::new(),
            stand_height,
            scratch_torques: Vec::new(),
            accumulator: 0.0,
            rest_relative,
            child_anchor_local,
            steps: 0,
        }
    }

    pub fn humanoid(height: f32, ground_y: f32) -> Self {
        Self::new(RagdollSpec::humanoid(height, ground_y))
    }

    pub fn bodies(&self) -> &[RagdollBody] {
        &self.bodies
    }

    pub fn spec(&self) -> &RagdollSpec {
        &self.spec
    }

    pub fn config(&self) -> &RagdollConfig {
        &self.config
    }

    pub fn config_mut(&mut self) -> &mut RagdollConfig {
        &mut self.config
    }

    pub fn active_config(&self) -> &ActiveConfig {
        &self.active_config
    }

    pub fn active_config_mut(&mut self) -> &mut ActiveConfig {
        &mut self.active_config
    }

    pub fn mode(&self) -> RagdollMode {
        self.mode
    }

    /// Switches the simulation mode. Entering Active starts from the current
    /// pose; Passive lets gravity and joints only.
    pub fn set_mode(&mut self, mode: RagdollMode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.reset_active_state(mode);
    }

    pub fn balance(&self) -> &crate::active::BalanceInfo {
        &self.active.balance
    }

    pub fn balance_state(&self) -> crate::active::BalanceState {
        self.active.state
    }

    /// Replaces the target pose the active drives track (e.g. an animation
    /// sample) and optionally the facing.
    pub fn set_target_pose(&mut self, pose: &[Transform]) {
        if pose.len() == self.spec.bones.len() {
            self.active.target_pose = pose.to_vec();
            self.active.effective_pose = pose.to_vec();
            self.active.target_dirty = true;
        }
    }

    pub fn set_target_facing(&mut self, facing: Quat) {
        if facing.is_finite() {
            self.active.target_facing = facing.normalize();
            self.active.target_dirty = true;
        }
    }

    /// World position of the head (joint root) of bone `index`.
    pub fn joint_head(&self, index: usize) -> Vec3 {
        let body = &self.bodies[index];
        body.position + body.rotation * self.child_anchor_local[index]
    }

    /// World position of the tail of bone `index`.
    pub fn joint_tail(&self, index: usize) -> Vec3 {
        let body = &self.bodies[index];
        body.position + body.rotation * (Vec3::Y * body.half_length)
    }

    /// Applies a world-space impulse at a world point (nearest body).
    pub fn apply_impulse_at(&mut self, point: Vec3, impulse: Vec3) {
        if self.bodies.is_empty() {
            return;
        }
        let mut best = 0usize;
        let mut best_distance = f32::MAX;
        for (index, body) in self.bodies.iter().enumerate() {
            let d = (body.position - point).length_squared();
            if d < best_distance {
                best_distance = d;
                best = index;
            }
        }
        self.bodies[best].apply_impulse(impulse, point);
    }

    pub fn apply_impulse(&mut self, index: usize, impulse: Vec3) {
        if let Some(body) = self.bodies.get_mut(index) {
            body.linear_velocity += impulse * body.inv_mass;
        }
    }

    /// Moves the whole ragdoll by `offset` (e.g. to place several characters
    /// in one scene). Also shifts the rest/telemetry ground reference.
    pub fn translate(&mut self, offset: Vec3) {
        if !offset.is_finite() {
            return;
        }
        for body in &mut self.bodies {
            body.position += offset;
            body.previous_position += offset;
        }
        self.spec.ground_y += offset.y;
        self.active.ground_y += offset.y;
        self.active.balance.ground_y += offset.y;
    }

    /// Advances the simulation with a fixed-delta accumulator.
    pub fn step(&mut self, delta: f32) {
        if self.mode == RagdollMode::Off || delta <= 0.0 {
            return;
        }
        let h = self.config.fixed_delta.max(1e-4);
        self.accumulator = (self.accumulator + delta).min(h * 8.0);
        let mut stepped = false;
        while self.accumulator >= h {
            self.step_fixed();
            self.accumulator -= h;
            stepped = true;
        }
        let _ = stepped;
    }

    /// Advances exactly one fixed step (`config.fixed_delta`).
    pub fn step_fixed(&mut self) {
        if self.mode == RagdollMode::Off {
            return;
        }
        let h = self.config.fixed_delta.max(1e-4);
        let substeps = self.config.substeps.max(1);
        let sub = h / substeps as f32;
        for body in &mut self.bodies {
            body.previous_position = body.position;
            body.previous_rotation = body.rotation;
        }
        for _ in 0..substeps {
            self.ground_contacts.clear();
            self.foot_contacts.clear();
            self.contact_bodies.clear();
            if self.mode == RagdollMode::Active {
                self.compute_active_torques(sub);
            }
            self.integrate(sub);
            for _ in 0..self.config.iterations.max(1) {
                self.solve_joints();
                self.solve_ground();
                if self.config.self_collision {
                    self.solve_self_collision();
                }
            }
            if self.config.limits_enabled {
                // Limits are projected once per substep after the positional
                // joints converged: applying them inside the iteration loop
                // fed joint corrections back into the limits and pumped energy.
                self.solve_limits();
                self.solve_joints();
                self.solve_ground();
            }
            self.update_velocities(sub);
        }
        self.finish_active_step();
        self.steps += 1;
    }

    fn integrate(&mut self, dt: f32) {
        let gravity = self.config.gravity;
        let linear_damping = (1.0 - self.config.linear_damping * dt).clamp(0.0, 1.0);
        let angular_damping = (1.0 - self.config.angular_damping * dt).clamp(0.0, 1.0);
        let torques = if self.mode == RagdollMode::Active {
            Some(&self.scratch_torques)
        } else {
            None
        };
        // Whole-body centre-of-mass balance (ankle / hip strategy): accelerate
        // the system horizontally toward the support-polygon centre and damp
        // its horizontal velocity. Applied equally to every body, so it adds
        // net linear momentum without net angular momentum.
        let mut balance_accel = Vec3::ZERO;
        if self.mode == RagdollMode::Active
            && self.active_config.balance_enabled
            && self.active.balance.grounded
            && !self.active.balance.support_polygon.is_empty()
        {
            let info = &self.active.balance;
            let gain = self.active_config.balance_gain * 0.22;
            let damping = self.active_config.balance_damping * 0.55;
            let offset = Vec3::new(
                info.com.x - info.support_center.x,
                0.0,
                info.com.z - info.support_center.y,
            );
            let velocity = Vec3::new(info.com_velocity.x, 0.0, info.com_velocity.z);
            let urgency = 1.0 + (-info.support_margin * 6.0).clamp(0.0, 2.0);
            let accel = -(offset * (gain * urgency)) - velocity * damping;
            let max_accel = 9.0;
            let length = accel.length();
            balance_accel = if length > max_accel {
                accel * (max_accel / length)
            } else {
                accel
            };
        }
        for index in 0..self.bodies.len() {
            let body = &mut self.bodies[index];
            body.linear_velocity += (gravity + balance_accel) * dt;
            body.linear_velocity *= linear_damping;
            body.angular_velocity *= angular_damping;
            if let Some(torques) = torques {
                let torque = torques.get(index).copied().unwrap_or(Vec3::ZERO);
                body.angular_velocity += body.world_inv_inertia() * torque * dt;
            }
            let speed = body.linear_velocity.length();
            if speed > 40.0 {
                body.linear_velocity *= 40.0 / speed;
            }
            let spin = body.angular_velocity.length();
            if spin > 60.0 {
                body.angular_velocity *= 60.0 / spin;
            }
            body.position += body.linear_velocity * dt;
            if body.angular_velocity.length_squared() > 0.0 {
                let dq = Quat::from_xyzw(
                    body.angular_velocity.x,
                    body.angular_velocity.y,
                    body.angular_velocity.z,
                    0.0,
                ) * body.rotation;
                body.rotation = Quat::from_xyzw(
                    body.rotation.x + 0.5 * dq.x * dt,
                    body.rotation.y + 0.5 * dq.y * dt,
                    body.rotation.z + 0.5 * dq.z * dt,
                    body.rotation.w + 0.5 * dq.w * dt,
                )
                .normalize();
            }
        }
    }

    fn solve_joints(&mut self) {
        for index in 0..self.bodies.len() {
            let Some(parent) = self.spec.bones[index].parent else {
                continue;
            };
            let child_anchor = self.joint_head(index);
            let parent_anchor_local = self.spec.bones[index].parent_anchor_local;
            let parent_anchor = {
                let p = &self.bodies[parent];
                p.position + p.rotation * parent_anchor_local
            };
            let error = child_anchor - parent_anchor;
            let distance = error.length();
            if !distance.is_finite() || distance < 1e-7 {
                continue;
            }
            let normal = error / distance;
            let arm_child = child_anchor - self.bodies[index].position;
            let arm_parent = parent_anchor - self.bodies[parent].position;
            // Generalized inverse mass along the joint normal:
            // w = 1/m + (r x n)^T I^-1 (r x n) for each body.
            let inv_child = self.bodies[index].inv_mass;
            let inv_parent = self.bodies[parent].inv_mass;
            let inv_i_child = self.bodies[index].world_inv_inertia();
            let inv_i_parent = self.bodies[parent].world_inv_inertia();
            let rc = arm_child.cross(normal);
            let rp = arm_parent.cross(normal);
            let w = inv_child + inv_parent + rc.dot(inv_i_child * rc) + rp.dot(inv_i_parent * rp);
            if w <= 1e-9 {
                continue;
            }
            // Zero-compliance rigid joint: lambda = -C / w.
            let lambda = -distance / w;
            let impulse = normal * lambda;
            if inv_child > 0.0 {
                let body = &mut self.bodies[index];
                body.position += impulse * inv_child;
                let angular = inv_i_child * arm_child.cross(impulse);
                if angular.is_finite() {
                    body.rotation = (Quat::from_scaled_axis(angular) * body.rotation).normalize();
                }
            }
            if inv_parent > 0.0 {
                let body = &mut self.bodies[parent];
                body.position -= impulse * inv_parent;
                let angular = inv_i_parent * arm_parent.cross(-impulse);
                if angular.is_finite() {
                    body.rotation = (Quat::from_scaled_axis(angular) * body.rotation).normalize();
                }
            }
        }
    }

    fn solve_limits(&mut self) {
        for index in 0..self.bodies.len() {
            let Some(parent_index) = self.spec.bones[index].parent else {
                continue;
            };
            let bone = &self.spec.bones[index];
            let parent_rotation = self.bodies[parent_index].rotation;
            let child_rotation = self.bodies[index].rotation;
            let rest = self.rest_relative[index];
            // Deviation of the child from its rest orientation, in the parent frame.
            let relative =
                (parent_rotation.inverse() * child_rotation * rest.inverse()).normalize();

            // --- swing: clamp the tilt of the child's +Y axis from rest ---
            let rest_axis_world = parent_rotation * rest * Vec3::Y;
            let child_axis_world = parent_rotation * relative * rest * Vec3::Y;
            let tilt = rest_axis_world
                .clamp_length_max(1.0)
                .dot(child_axis_world.clamp_length_max(1.0))
                .clamp(-1.0, 1.0)
                .acos();
            let mut relative_new = relative;
            if tilt > bone.swing_limit && tilt.is_finite() && tilt > 1e-4 {
                let axis = rest_axis_world.cross(child_axis_world);
                if let Some(axis) = axis.try_normalize() {
                    let excess = (tilt - bone.swing_limit).min(0.2);
                    // Rotate the child axis back toward the rest axis by the excess.
                    let fix_world = Quat::from_axis_angle(axis, -excess);
                    let fix_local = parent_rotation.inverse() * fix_world * parent_rotation;
                    relative_new = (fix_local * relative_new).normalize();
                }
            }

            // --- twist about the bone's own axis ---
            // In the bone frame the axis is local +Y, and the twist is applied
            // before the swing: relative = swing * twist.
            let mut in_bone = (rest.inverse() * relative_new * rest).normalize();
            if in_bone.w < 0.0 {
                in_bone = -in_bone;
            }
            let twist_proj = in_bone.y;
            let twist_len = (twist_proj * twist_proj + in_bone.w * in_bone.w).sqrt();
            if twist_len > 1e-6 {
                let angle = 2.0 * twist_proj.atan2(in_bone.w);
                let clamped = angle.clamp(-bone.twist_limit, bone.twist_limit);
                let step = ((clamped - angle) * 0.5).clamp(-0.2, 0.2);
                if step.abs() > 1e-4 && step.is_finite() {
                    let twist_local =
                        Quat::from_xyzw(0.0, twist_proj / twist_len, 0.0, in_bone.w / twist_len);
                    let swing = (in_bone * twist_local.conjugate()).normalize();
                    let fixed_local =
                        (swing * Quat::from_axis_angle(Vec3::Y, angle + step)).normalize();
                    relative_new = (rest * fixed_local * rest.inverse()).normalize();
                }
            }

            if relative_new != relative {
                // child_world = parent_rot * relative * rest
                let corrected = (parent_rotation * relative_new * rest).normalize();
                if corrected.is_finite() {
                    self.bodies[index].rotation = child_rotation.slerp(corrected, 0.35).normalize();
                }
            }
        }
    }

    fn deepest_ground_contact(&self, index: usize) -> Option<(Vec3, f32)> {
        let ground = self.spec.ground_y;
        let body = &self.bodies[index];
        let axis = body.rotation * Vec3::Y;
        let half = body.half_length;
        let radius = body.radius;
        let samples = [
            body.position + axis * half,
            body.position,
            body.position - axis * half,
        ];
        let mut deepest: Option<(Vec3, f32)> = None;
        for sample in samples {
            let penetration = ground - (sample.y - radius);
            if penetration > 0.0 && deepest.is_none_or(|(_, d)| penetration > d) {
                deepest = Some((sample, penetration));
            }
        }
        deepest
    }

    /// Position-based ground contact: push the body out of the floor and
    /// record the contact points for the balance controller.
    fn solve_ground(&mut self) {
        let ground = self.spec.ground_y;
        for index in 0..self.bodies.len() {
            if self.bodies[index].foot {
                self.solve_ground_foot(index);
                continue;
            }
            let Some((sample, penetration)) = self.deepest_ground_contact(index) else {
                continue;
            };
            let contact = Vec3::new(sample.x, ground, sample.z);
            self.ground_contacts.push(contact);
            self.contact_bodies.push(index);
            let body = &mut self.bodies[index];
            body.position.y += penetration;
            // Contact friction at the position level: the tangential
            // displacement accumulated this substep is damped.
            let delta = body.position - body.previous_position;
            let damp = 1.0 - 0.35 * self.config.ground_friction.clamp(0.0, 1.0);
            body.position.x = body.previous_position.x + delta.x * damp;
            body.position.z = body.previous_position.z + delta.z * damp;
        }
    }

    /// Local-space corners of a foot's flat box sole.
    ///
    /// The bone joint (ankle) sits at the back end of the foot capsule, so the
    /// sole extends `heel` behind the joint (a real foot reaches behind the
    /// ankle) and `half_length` ahead of the capsule centre. The sole lies at
    /// local `+radius`: the foot's rest rotation (`+90°` about X) maps local
    /// `+Y` to forward (`+Z`) and local `+Z` to world down (`-Y`).
    fn foot_sole_local_corners(&self, index: usize) -> [Vec3; 4] {
        let body = &self.bodies[index];
        let half_length = body.half_length;
        let half_width = (body.radius * 1.15).max(0.05);
        let heel = half_length * 0.375;
        let sole = body.radius;
        let heel_y = -half_length - heel;
        let toe_y = half_length;
        [
            Vec3::new(half_width, toe_y, sole),
            Vec3::new(-half_width, toe_y, sole),
            Vec3::new(half_width, heel_y, sole),
            Vec3::new(-half_width, heel_y, sole),
        ]
    }

    /// World-space corners of a foot's flat box sole.
    fn foot_sole_corners(&self, index: usize) -> [Vec3; 4] {
        let body = &self.bodies[index];
        let local = self.foot_sole_local_corners(index);
        [
            body.position + body.rotation * local[0],
            body.position + body.rotation * local[1],
            body.position + body.rotation * local[2],
            body.position + body.rotation * local[3],
        ]
    }

    /// Flat box-foot contact: each sole corner is solved as a rigid contact
    /// with its own angular lever arm (`Δx += λ n / m`, `Δθ = I⁻¹ (r × λ n)`).
    ///
    /// Applying the whole support force at the foot centre instead created a
    /// spurious toe-up couple with the ankle joint at the heel: the foot
    /// settled pitched up ~2.5° resting on its heel corners only, so the
    /// support polygon collapsed to a thin sliver at the back of the foot.
    fn solve_ground_foot(&mut self, index: usize) {
        let ground = self.spec.ground_y;
        let friction = self.config.ground_friction.clamp(0.0, 1.0);
        let local = self.foot_sole_local_corners(index);
        let mut touching = false;
        for _pass in 0..3 {
            let mut corrected = false;
            for corner in local {
                let body = &self.bodies[index];
                let arm = body.rotation * corner;
                let separation = body.position.y + arm.y - ground;
                if separation >= 0.0 {
                    continue;
                }
                let normal = Vec3::Y;
                let inv_mass = body.inv_mass;
                let inv_inertia = body.world_inv_inertia();
                let angular_arm = arm.cross(normal);
                let w = inv_mass + angular_arm.dot(inv_inertia * angular_arm);
                if w <= 1e-9 {
                    continue;
                }
                let impulse = normal * (-separation / w);
                let angular = inv_inertia * arm.cross(impulse);
                let body = &mut self.bodies[index];
                body.position += impulse * inv_mass;
                if angular.is_finite() {
                    body.rotation = (Quat::from_scaled_axis(angular) * body.rotation).normalize();
                }
                corrected = true;
                touching = true;
            }
            if !corrected {
                break;
            }
        }
        // Register the corners that ended the solve on (or within 2 mm of)
        // the floor: these form the support polygon of the balance controller.
        for world in self.foot_sole_corners(index) {
            if world.y - ground < 0.002 {
                let contact = Vec3::new(world.x, ground, world.z);
                self.ground_contacts.push(contact);
                self.foot_contacts.push(contact);
                touching = true;
            }
        }
        if touching {
            self.contact_bodies.push(index);
            let body = &mut self.bodies[index];
            let delta = body.position - body.previous_position;
            let damp = 1.0 - 0.4 * friction;
            body.position.x = body.previous_position.x + delta.x * damp;
            body.position.z = body.previous_position.z + delta.z * damp;
        }
    }

    fn solve_self_collision(&mut self) {
        let count = self.bodies.len();
        for a in 0..count {
            for b in (a + 1)..count {
                // Filter: adjacent bones and direct parent/child pairs never collide.
                let parent_a = self.bodies[a].parent;
                let parent_b = self.bodies[b].parent;
                if parent_a == Some(b)
                    || parent_b == Some(a)
                    || parent_a == parent_b && parent_a.is_some()
                {
                    continue;
                }
                let (pa, ra) = (self.bodies[a].position, self.bodies[a].radius);
                let (pb, rb) = (self.bodies[b].position, self.bodies[b].radius);
                let delta = pb - pa;
                let distance = delta.length();
                let minimum = ra + rb;
                if distance >= minimum || distance < 1e-6 {
                    continue;
                }
                let normal = delta / distance;
                let penetration = minimum - distance;
                let inv_a = self.bodies[a].inv_mass;
                let inv_b = self.bodies[b].inv_mass;
                let total = inv_a + inv_b;
                if total <= 0.0 {
                    continue;
                }
                let push = normal * (0.5 * penetration / total);
                self.bodies[a].position -= push * inv_a;
                self.bodies[b].position += push * inv_b;
            }
        }
    }

    fn update_velocities(&mut self, dt: f32) {
        let inverse = 1.0 / dt.max(1e-5);
        let restitution = self.config.restitution.clamp(0.0, 1.0);
        let friction = self.config.ground_friction.clamp(0.0, 1.0);
        for index in 0..self.bodies.len() {
            let body = &mut self.bodies[index];
            let velocity = (body.position - body.previous_position) * inverse;
            if velocity.is_finite() {
                body.linear_velocity = velocity;
            }
            let rotation_delta = (body.rotation * body.previous_rotation.inverse()).normalize();
            let angular = shortest_rotvec(rotation_delta) * inverse;
            if angular.is_finite() {
                // Constraint projection can pump unphysical spin; a ragdoll
                // limb never rotates faster than ~12 rad/s. Clamping here
                // removes high-frequency chatter without softening drives.
                let max_spin = 12.0;
                let speed = angular.length();
                body.angular_velocity = if speed > max_spin {
                    angular * (max_spin / speed)
                } else {
                    angular
                };
            }
            let speed = body.linear_velocity.length();
            if speed > 20.0 {
                body.linear_velocity *= 20.0 / speed;
            }
            body.previous_position = body.position;
            body.previous_rotation = body.rotation;
        }
        // Ground velocity response for bodies that ended the substep in contact.
        for index in 0..self.bodies.len() {
            if !self.contact_bodies.contains(&index) {
                continue;
            }
            let body = &mut self.bodies[index];
            if body.linear_velocity.y < 0.0 {
                body.linear_velocity.y = -body.linear_velocity.y * restitution;
            }
            let tangential = Vec3::new(body.linear_velocity.x, 0.0, body.linear_velocity.z);
            let speed = tangential.length();
            if speed > 1e-5 {
                let keep = (1.0 - friction * 0.5).clamp(0.0, 1.0);
                body.linear_velocity.x *= keep;
                body.linear_velocity.z *= keep;
            }
            body.angular_velocity *= 1.0 - 0.3 * friction;
        }
    }

    /// Current world transforms of the bones, interpolated to `alpha`.
    pub fn world_pose(&self, alpha: f32) -> Vec<Transform> {
        let alpha = alpha.clamp(0.0, 1.0);
        self.bodies
            .iter()
            .map(|body| Transform {
                translation: body.previous_position.lerp(body.position, alpha),
                rotation: body
                    .previous_rotation
                    .slerp(body.rotation, alpha)
                    .normalize(),
                scale: Vec3::ONE,
            })
            .collect()
    }

    /// Local-space skeleton pose compatible with `Skeleton` / animation clips.
    pub fn local_pose(&self, alpha: f32) -> Vec<Transform> {
        let world = self.world_pose(alpha);
        world
            .iter()
            .enumerate()
            .map(|(index, transform)| match self.spec.bones[index].parent {
                None => *transform,
                Some(parent) => {
                    let p = &world[parent];
                    let relative = p.rotation.inverse() * transform.rotation;
                    Transform {
                        translation: p.rotation.inverse() * (transform.translation - p.translation),
                        rotation: relative.normalize(),
                        scale: Vec3::ONE,
                    }
                }
            })
            .collect()
    }

    /// World position of the centre of mass.
    pub fn center_of_mass(&self) -> Vec3 {
        crate::active::center_of_mass(&self.bodies).0
    }

    /// Total mass in kilograms.
    pub fn total_mass(&self) -> f32 {
        self.bodies
            .iter()
            .filter(|body| body.inv_mass > 0.0)
            .map(|body| 1.0 / body.inv_mass)
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::active::{RagdollMode, StabilizeGroup};

    fn settle(ragdoll: &mut ArticulatedRagdoll, seconds: f32) {
        let h = ragdoll.config.fixed_delta;
        let steps = (seconds / h) as usize;
        for _ in 0..steps {
            ragdoll.step_fixed();
        }
    }

    fn max_speed(ragdoll: &ArticulatedRagdoll) -> f32 {
        ragdoll
            .bodies()
            .iter()
            .map(|b| b.linear_velocity.length().max(b.angular_velocity.length()))
            .fold(0.0_f32, f32::max)
    }

    #[test]
    fn rest_pose_is_finite_and_humanoid_has_expected_bones() {
        let ragdoll = ArticulatedRagdoll::humanoid(1.8, 0.0);
        assert_eq!(ragdoll.bodies().len(), 14);
        assert_eq!(ragdoll.bodies().len(), ragdoll.spec().bones.len());
        assert!((ragdoll.stand_height - 0.98).abs() < 0.02);
        assert!(
            ragdoll
                .bodies()
                .iter()
                .all(|b| b.position.is_finite() && b.rotation.is_finite())
        );
        assert!(ragdoll.total_mass() > 50.0);
        assert!(ragdoll.total_mass() < 150.0);
    }

    #[test]
    fn joints_are_consistent_at_rest() {
        let ragdoll = ArticulatedRagdoll::humanoid(1.8, 0.0);
        for (index, bone) in ragdoll.spec().bones.iter().enumerate() {
            let Some(parent) = bone.parent else { continue };
            let head = ragdoll.joint_head(index);
            let anchor = {
                let p = &ragdoll.bodies()[parent];
                p.position + p.rotation * bone.parent_anchor_local
            };
            let gap = (head - anchor).length();
            assert!(
                gap < 0.005,
                "joint {index} ({}) gap at rest {gap}",
                bone.name
            );
        }
    }

    #[test]
    fn generic_rig_from_bones_is_accepted() {
        let mut bones = Vec::new();
        for index in 0..3 {
            bones.push(RagdollBone {
                name: format!("link_{index}"),
                parent: if index > 0 { Some(index - 1) } else { None },
                rest_position: Vec3::new(0.0, 0.5 + index as f32 * 0.5, 0.0),
                rest_rotation: Quat::IDENTITY,
                half_length: 0.25,
                radius: 0.08,
                mass: 2.0,
                parent_anchor_local: if index > 0 {
                    Vec3::new(0.0, 0.25, 0.0)
                } else {
                    Vec3::ZERO
                },
                swing_limit: 0.8,
                twist_limit: 0.5,
                drive: DriveSpec::default(),
                stabilize: StabilizeGroup::None,
                foot: false,
            });
        }
        let mut ragdoll = ArticulatedRagdoll::new(RagdollSpec::from_bones(bones, 0.0));
        ragdoll.set_mode(RagdollMode::Passive);
        settle(&mut ragdoll, 2.0);
        let com = ragdoll.center_of_mass();
        assert!(
            com.is_finite() && com.y < 0.9,
            "three-link chain falls, com y {}",
            com.y
        );
        assert!(ragdoll.bodies().iter().all(|b| b.position.is_finite()));
    }

    #[test]
    fn passive_ragdoll_falls_and_comes_to_rest() {
        let mut ragdoll = ArticulatedRagdoll::humanoid(1.8, 0.0);
        ragdoll.set_mode(RagdollMode::Passive);
        // A small sideways nudge so the upright rest pose does not balance on its feet.
        ragdoll.apply_impulse(2, Vec3::new(4.0, 0.0, 0.0));
        settle(&mut ragdoll, 6.0);
        let com = ragdoll.center_of_mass();
        assert!(
            com.y < 0.55,
            "the passive ragdoll must fall, com y = {}",
            com.y
        );
        assert!(
            com.is_finite() && max_speed(&ragdoll) < 3.0,
            "should stay bounded and slow, speed {}",
            max_speed(&ragdoll)
        );
        let lowest = ragdoll
            .bodies()
            .iter()
            .map(|b| {
                let axis = b.rotation * Vec3::Y * b.half_length;
                let a = b.position + axis;
                let c = b.position - axis;
                a.y.min(c.y) - b.radius
            })
            .fold(f32::MAX, f32::min);
        assert!(lowest > -0.1, "no body sinks through the floor ({lowest})");
        assert!(
            ragdoll.bodies().iter().all(|b| b.position.length() < 20.0),
            "nothing flies away"
        );
        for (index, bone) in ragdoll.spec().bones.iter().enumerate() {
            if let Some(parent) = bone.parent {
                let head = ragdoll.joint_head(index);
                let anchor = {
                    let p = &ragdoll.bodies()[parent];
                    p.position + p.rotation * bone.parent_anchor_local
                };
                let gap = (head - anchor).length();
                assert!(
                    gap < 0.2,
                    "joint {index} ({}) separated by {gap}",
                    bone.name
                );
            }
        }
    }

    #[test]
    fn active_drives_support_the_body_better_than_passive() {
        let mut passive = ArticulatedRagdoll::humanoid(1.8, 0.0);
        passive.set_mode(RagdollMode::Passive);
        let mut active = ArticulatedRagdoll::humanoid(1.8, 0.0);
        active.set_mode(RagdollMode::Active);
        passive.apply_impulse(2, Vec3::new(4.0, 0.0, 0.0));
        settle(&mut passive, 1.0);
        settle(&mut active, 1.0);
        assert!(
            active.bodies()[0].position.y > passive.bodies()[0].position.y + 0.15,
            "active pelvis {} vs passive {}",
            active.bodies()[0].position.y,
            passive.bodies()[0].position.y
        );
        // Left alone, the active controller holds the body upright while the
        // passive ragdoll stays on the floor.
        settle(&mut active, 3.0);
        assert!(
            active.bodies()[0].position.y > 0.72,
            "active ragdoll stays upright (pelvis y {})",
            active.bodies()[0].position.y
        );
        assert!(active.center_of_mass().y > 0.72);
        assert!(max_speed(&active) < 20.0, "active simulation stays bounded");
        assert!(
            active
                .bodies()
                .iter()
                .all(|b| b.position.is_finite() && b.rotation.is_finite())
        );
        assert!(active.balance().com.is_finite());
    }

    #[test]
    fn foot_soles_rest_on_the_floor_and_fill_the_support_polygon() {
        let mut ragdoll = ArticulatedRagdoll::humanoid(1.8, 0.0);
        // Every foot's box sole corners must sit on the floor at rest (the
        // foot's rest rotation maps local +Z to world down). With the
        // opposite sign the corners hovered 2*radius above the floor, the
        // support polygon stayed empty and the balance controller silently
        // never ran while the shin capsule held the body up.
        for (index, bone) in ragdoll.spec().bones.iter().enumerate() {
            if !bone.foot {
                continue;
            }
            for world in ragdoll.foot_sole_corners(index) {
                assert!(
                    world.y.abs() < 1e-3,
                    "foot {} corner rests at y {} instead of the floor",
                    bone.name,
                    world.y
                );
            }
        }
        ragdoll.set_mode(RagdollMode::Active);
        ragdoll.step_fixed();
        let balance = ragdoll.balance();
        assert!(
            balance.grounded,
            "the soles must register ground contact on the first step"
        );
        assert!(
            balance.support_polygon.len() >= 4,
            "both soles contribute their corners to the support polygon: {:?}",
            balance.support_polygon
        );
        assert!(
            balance.com_in_support(),
            "centre of mass starts over the feet (margin {})",
            balance.support_margin
        );
    }

    #[test]
    fn active_stance_survives_small_perturbations() {
        // Small deterministic jitters emulate the tiny floating-point
        // differences between x86_64 Windows/Linux/macOS builds. A credible
        // active stance must not collapse from noise this small.
        let mut upright = 0usize;
        for seed in 0..6_u32 {
            let mut active = ArticulatedRagdoll::humanoid(1.8, 0.0);
            active.set_mode(crate::active::RagdollMode::Active);
            let h = active.config().fixed_delta;
            for step in 0..(4.0 / h) as usize {
                if step == 12 + seed as usize * 3 {
                    let angle = seed as f32 * 1.1;
                    active.apply_impulse(
                        (2 + seed as usize) % active.bodies().len(),
                        Vec3::new(angle.sin(), 0.0, angle.cos()) * 0.25,
                    );
                }
                active.step_fixed();
            }
            let pelvis = active.bodies()[0].position.y;
            assert!(pelvis.is_finite(), "non-finite pelvis on seed {seed}");
            assert!(max_speed(&active) < 20.0, "unbounded speed on seed {seed}");
            if pelvis > 0.9 {
                upright += 1;
            }
        }
        assert_eq!(
            upright, 6,
            "active stance must absorb all 6 small perturbations (pelvis > 0.9 m)"
        );
    }

    #[test]
    fn active_stance_is_stable_at_every_lab_station() {
        // The eight Ragdoll Physics Lab spawn points, fed the variable frame
        // cadence the runtime uses (5.5 ms frames accumulated into 120 Hz
        // fixed steps) at the lab's 0.06 m ground height.
        let stations = [
            (-3.0, 0.0),
            (-0.6, 0.0),
            (1.8, 0.0),
            (4.2, 0.0),
            (-3.0, 3.0),
            (-1.5, 3.0),
            (0.0, 3.0),
            (1.5, 3.0),
        ];
        for (x, z) in stations {
            let mut ragdoll = ArticulatedRagdoll::humanoid(1.8, 0.06);
            ragdoll.translate(Vec3::new(x, 0.0, z));
            ragdoll.set_mode(RagdollMode::Active);
            for _ in 0..(6.0_f32 / 0.0055) as usize {
                ragdoll.step(0.0055);
            }
            let balance = ragdoll.balance();
            let pelvis = ragdoll.bodies()[0].position.y - 0.06;
            let drift = ((balance.com.x - x).powi(2) + (balance.com.z - z).powi(2)).sqrt();
            assert!(
                ragdoll
                    .bodies()
                    .iter()
                    .all(|b| b.position.is_finite() && b.rotation.is_finite()),
                "station ({x}, {z}) produced non-finite bodies"
            );
            assert!(balance.grounded, "station ({x}, {z}) must be grounded");
            assert!(
                balance.com_in_support(),
                "station ({x}, {z}) centre of mass left the support polygon (margin {})",
                balance.support_margin
            );
            assert!(
                pelvis > 0.9,
                "station ({x}, {z}) sagged to pelvis {pelvis:.3} m"
            );
            assert!(drift < 0.1, "station ({x}, {z}) drifted {drift:.3} m");
            assert!(
                max_speed(&ragdoll) < 0.5,
                "station ({x}, {z}) still jittering at speed {}",
                max_speed(&ragdoll)
            );
            assert_eq!(
                ragdoll.balance_state(),
                crate::active::BalanceState::Standing,
                "station ({x}, {z})"
            );
        }
    }

    #[test]
    fn active_stance_absorbs_shoves_and_returns_to_standing() {
        for impulse in [20.0_f32, 80.0, 160.0] {
            let mut ragdoll = ArticulatedRagdoll::humanoid(1.8, 0.06);
            ragdoll.set_mode(RagdollMode::Active);
            let mut min_pelvis = f32::MAX;
            for step in 0..(8.0_f32 / (1.0 / 120.0)) as usize {
                if step == 60 {
                    ragdoll.apply_impulse(2, Vec3::new(impulse, 0.0, 0.0));
                }
                ragdoll.step_fixed();
                min_pelvis = min_pelvis.min(ragdoll.bodies()[0].position.y - 0.06);
            }
            let pelvis = ragdoll.bodies()[0].position.y - 0.06;
            assert!(
                min_pelvis.is_finite() && min_pelvis > 0.3,
                "impulse {impulse}: dipped to pelvis {min_pelvis:.3} m"
            );
            assert!(
                pelvis > 0.88,
                "impulse {impulse}: recovered pelvis {pelvis:.3} m"
            );
            assert_eq!(
                ragdoll.balance_state(),
                crate::active::BalanceState::Standing,
                "impulse {impulse}"
            );
            assert!(
                ragdoll.balance().com_in_support(),
                "impulse {impulse}: centre of mass left the support polygon"
            );
        }
    }

    #[test]
    fn mode_switching_preserves_motion_and_passes_through_off() {
        let mut ragdoll = ArticulatedRagdoll::humanoid(1.8, 0.0);
        ragdoll.set_mode(RagdollMode::Passive);
        let before = ragdoll.bodies()[2].position;
        ragdoll.set_mode(RagdollMode::Off);
        settle(&mut ragdoll, 0.5);
        assert_eq!(
            ragdoll.bodies()[2].position,
            before,
            "Off freezes the simulation"
        );
        ragdoll.set_mode(RagdollMode::Active);
        settle(&mut ragdoll, 0.2);
        assert!(ragdoll.bodies()[0].position.y < 2.0);
        let pose = ragdoll.local_pose(1.0);
        assert_eq!(pose.len(), ragdoll.spec().bones.len());
        assert!(
            pose.iter()
                .all(|t| t.translation.is_finite() && t.rotation.is_finite())
        );
    }

    #[test]
    fn deterministic_for_identical_inputs() {
        let mut a = ArticulatedRagdoll::humanoid(1.8, 0.0);
        let mut b = ArticulatedRagdoll::humanoid(1.8, 0.0);
        for ragdoll in [&mut a, &mut b] {
            ragdoll.set_mode(RagdollMode::Passive);
            ragdoll.apply_impulse(2, Vec3::new(10.0, 2.0, -3.0));
            settle(ragdoll, 1.0);
        }
        for (left, right) in a.bodies().iter().zip(b.bodies()) {
            assert!((left.position - right.position).length() < 1e-6);
        }
    }
}
