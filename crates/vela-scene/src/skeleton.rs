//! Skeletons, joint poses and skeletal clips.
//!
//! A [`Skeleton`] is a joint hierarchy with a rest pose and the inverse bind
//! matrix of every joint. A [`SkeletalClip`] animates joint properties with
//! keyframes (rotations are quaternions, interpolated with slerp), and a
//! [`SkeletalAnimationComponent`] binds a skeleton to its clips and turns a
//! sampled time into the skinning palette the renderer uploads.
//!
//! Everything here is plain data and arithmetic - no graphics device - so the
//! whole pipeline is testable on the CPU. The glTF importer fills these types
//! and the renderer consumes them; the CPU offline renderer can skin with the
//! same palette.

use crate::animation::{Interpolation, LoopMode};
use crate::components::Transform;
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// One joint of a skeleton.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Joint {
    pub name: String,
    /// Index of the parent joint; a root has none.
    pub parent: Option<usize>,
    /// The joint's transform in its parent's space in the rest pose.
    pub rest_local: Transform,
    /// The inverse of the joint's world matrix in the bind pose: it maps a
    /// skinned vertex from mesh space into joint space.
    pub inverse_bind: Mat4,
}

/// A joint hierarchy shared by the skinned meshes that reference it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skeleton {
    pub joints: Vec<Joint>,
}

impl Skeleton {
    pub fn len(&self) -> usize {
        self.joints.len()
    }

    pub fn is_empty(&self) -> bool {
        self.joints.is_empty()
    }

    /// The rest pose as local transforms.
    pub fn rest_pose(&self) -> Vec<Transform> {
        self.joints.iter().map(|joint| joint.rest_local).collect()
    }

    /// The world matrix of every joint for a local pose.
    ///
    /// A parent index that is missing, out of range or not lower than its
    /// child (which a corrupt file could contain) is treated as a root, so
    /// evaluation always terminates and never panics.
    pub fn world_matrices(&self, local: &[Transform]) -> Vec<Mat4> {
        let mut world: Vec<Option<Mat4>> = vec![None; self.joints.len()];
        for index in 0..self.joints.len() {
            let mut chain = Vec::new();
            let mut current = Some(index);
            while let Some(joint) = current {
                if world[joint].is_some() {
                    break;
                }
                chain.push(joint);
                current = self.joints[joint]
                    .parent
                    .filter(|&parent| parent < joint && !chain.contains(&parent));
            }
            let mut matrix = current
                .and_then(|joint| world[joint])
                .unwrap_or(Mat4::IDENTITY);
            for &joint in chain.iter().rev() {
                let local_matrix = local.get(joint).copied().unwrap_or_default().local_matrix();
                matrix *= local_matrix;
                world[joint] = Some(matrix);
            }
        }
        world
            .into_iter()
            .map(|matrix| matrix.unwrap_or(Mat4::IDENTITY))
            .collect()
    }

    /// The bind-pose world matrix of every joint.
    pub fn bind_world(&self) -> Vec<Mat4> {
        self.world_matrices(&self.rest_pose())
    }

    /// The skinning palette for a local pose: every joint's world matrix
    /// times its inverse bind matrix. Applied to a skinned vertex it moves
    /// the vertex from bind space into posed space.
    pub fn joint_matrices(&self, local: &[Transform]) -> Vec<Mat4> {
        self.world_matrices(local)
            .into_iter()
            .zip(&self.joints)
            .map(|(world, joint)| world * joint.inverse_bind)
            .collect()
    }
}

/// Blends the palette matrices of one vertex.
///
/// Zero, non-finite and out-of-range influences are ignored and the weights
/// are normalised, so a glTF's unnormalised weights still give a rigid result.
/// A vertex with no usable influence stays where it is (identity).
pub fn skin_vertex(palette: &[Mat4], joints: [u16; 4], weights: [f32; 4]) -> Mat4 {
    let mut blended = Mat4::ZERO;
    let mut total = 0.0;
    for (joint, weight) in joints.iter().zip(weights) {
        if !(weight.is_finite() && weight > 0.0) {
            continue;
        }
        let Some(matrix) = palette.get(*joint as usize) else {
            continue;
        };
        blended += *matrix * weight;
        total += weight;
    }
    if total > 0.0 {
        blended / total
    } else {
        Mat4::IDENTITY
    }
}

/// Skins mesh geometry in place with a joint palette: each vertex moves by
/// its blended joint matrix. Vertices without influences (or without a
/// matching palette entry) stay where they are; normals are renormalised.
pub fn skin_mesh(
    positions: &mut [[f32; 3]],
    normals: &mut [[f32; 3]],
    joints: &[[u16; 4]],
    weights: &[[f32; 4]],
    palette: &[Mat4],
) {
    for (index, position) in positions.iter_mut().enumerate() {
        let (Some(joints), Some(weights)) = (joints.get(index), weights.get(index)) else {
            continue;
        };
        let skin = skin_vertex(palette, *joints, *weights);
        *position = skin
            .transform_point3(Vec3::from_array(*position))
            .to_array();
        if let Some(normal) = normals.get_mut(index) {
            let transformed = skin.transform_vector3(Vec3::from_array(*normal));
            if transformed.length_squared() > 1e-12 {
                *normal = transformed.normalize().to_array();
            }
        }
    }
}

/// The animated property of a joint channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JointProperty {
    Translation,
    /// A quaternion stored as `[x, y, z, w]`.
    Rotation,
    Scale,
}

impl JointProperty {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Translation => "Translation",
            Self::Rotation => "Rotation",
            Self::Scale => "Scale",
        }
    }
}

/// One keyframe of a joint channel: xyz for translation/scale, a quaternion
/// for rotation.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JointKeyframe {
    pub time: f32,
    pub value: [f32; 4],
    #[serde(default)]
    pub interpolation: Interpolation,
}

impl JointKeyframe {
    pub fn new(time: f32, value: [f32; 4]) -> Self {
        Self {
            time,
            value,
            interpolation: Interpolation::default(),
        }
    }
}

/// The keyframes of one animated property of one joint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JointChannel {
    /// Index into the skeleton's joints.
    pub joint: usize,
    pub property: JointProperty,
    pub keyframes: Vec<JointKeyframe>,
}

impl JointChannel {
    /// The value at `time`, interpolated according to the property:
    /// rotations slerp (shortest arc), everything else lerps.
    pub fn sample(&self, time: f32) -> Option<[f32; 4]> {
        let frames = &self.keyframes;
        let first = frames.first()?;
        if !time.is_finite() || time <= first.time {
            return Some(first.value);
        }
        for pair in frames.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            if time > b.time {
                continue;
            }
            let span = (b.time - a.time).max(1e-6);
            let t = ((time - a.time) / span).clamp(0.0, 1.0);
            if a.interpolation == Interpolation::Step {
                return Some(if t >= 1.0 { b.value } else { a.value });
            }
            return Some(match a.interpolation {
                Interpolation::Step => unreachable!("handled above"),
                interpolation => {
                    let t = if interpolation == Interpolation::Smooth {
                        t * t * (3.0 - 2.0 * t)
                    } else {
                        t
                    };
                    if self.property == JointProperty::Rotation {
                        let a = Quat::from_array(a.value).normalize();
                        let b = Quat::from_array(b.value).normalize();
                        a.slerp(b, t).to_array()
                    } else {
                        let mut value = [0.0; 4];
                        for channel in 0..4 {
                            value[channel] =
                                a.value[channel] + (b.value[channel] - a.value[channel]) * t;
                        }
                        value
                    }
                }
            });
        }
        frames.last().map(|frame| frame.value)
    }
}

/// One named event at a time in a skeletal clip (a footstep, an impact).
/// The host decides what it means - the runtime plays the name as an audio
/// clip when one is registered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimationEvent {
    pub time: f32,
    pub name: String,
}

/// Keyframed joint animation, as a glTF animation or an authored clip.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkeletalClip {
    pub name: String,
    pub channels: Vec<JointChannel>,
    #[serde(default)]
    pub events: Vec<AnimationEvent>,
}

impl SkeletalClip {
    /// The latest keyframe time of the clip.
    pub fn duration(&self) -> f32 {
        self.channels
            .iter()
            .flat_map(|channel| channel.keyframes.iter())
            .map(|keyframe| keyframe.time)
            .fold(0.0, f32::max)
    }

    /// The names of the events crossed when the clip time goes from `from`
    /// to `to`. A wrapped time (a loop) crosses the end and then the start;
    /// a backwards move (a rewind) crosses nothing.
    pub fn events_between(&self, from: f32, to: f32) -> Vec<String> {
        if self.events.is_empty() || !(from.is_finite() && to.is_finite()) || to < from {
            return Vec::new();
        }
        let duration = self.duration().max(1e-6);
        let mut crossed = Vec::new();
        let mut collect = |start: f32, end: f32| {
            for event in &self.events {
                if event.time > start && event.time <= end {
                    crossed.push(event.name.clone());
                }
            }
        };
        if to > duration {
            // The time wrapped at least once: the rest of the clip, then
            // the start of the next pass.
            collect(from, duration);
            collect(0.0, to.rem_euclid(duration));
        } else {
            collect(from, to);
        }
        crossed
    }

    /// Samples the clip at `time` over the base pose: animated properties
    /// replace the base joint's, unanimated joints keep theirs. Channels whose
    /// joint is outside the base pose are ignored.
    pub fn sample(&self, time: f32, base: &[Transform]) -> Vec<Transform> {
        let mut pose = base.to_vec();
        for channel in &self.channels {
            let Some(joint) = pose.get_mut(channel.joint) else {
                continue;
            };
            let Some(value) = channel.sample(time) else {
                continue;
            };
            match channel.property {
                JointProperty::Translation => {
                    joint.translation = Vec3::new(value[0], value[1], value[2]);
                }
                JointProperty::Rotation => {
                    let rotation = Quat::from_array(value).normalize();
                    if rotation.is_finite() {
                        joint.rotation = rotation;
                    }
                }
                JointProperty::Scale => {
                    joint.scale = Vec3::new(value[0], value[1], value[2]);
                }
            }
        }
        pose
    }
}

/// One state of a skeletal state machine: a clip and how it plays.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimationState {
    pub name: String,
    /// Index into the component's clips.
    pub clip: usize,
    #[serde(default)]
    pub loop_mode: LoopMode,
    #[serde(default = "default_speed")]
    pub speed: f32,
}

/// How a transition compares its parameter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TransitionComparison {
    /// The transition runs while the parameter is above the threshold.
    #[default]
    Greater,
    /// The transition runs while the parameter is below the threshold.
    Less,
}

/// When a state machine moves from one state to another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimationTransition {
    pub from: usize,
    pub to: usize,
    /// The parameter that drives the transition.
    pub parameter: String,
    pub threshold: f32,
    #[serde(default)]
    pub comparison: TransitionComparison,
    /// Seconds of crossfade into the target state.
    #[serde(default)]
    pub blend_seconds: f32,
}

/// A small parameter-driven animation state machine.
///
/// States name clips; transitions fire on parameter thresholds (the first
/// one whose condition holds wins) and crossfade over `blend_seconds`. The
/// component folds the machine's result into its `active_clip` /
/// `blend_clip` / `blend`, so the sampling code needs no special case.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimationStateMachine {
    pub states: Vec<AnimationState>,
    pub transitions: Vec<AnimationTransition>,
    pub parameters: std::collections::BTreeMap<String, f32>,
    /// The state being played.
    pub current: usize,
    /// The state being faded out, if a transition is running.
    pub previous: Option<usize>,
    /// How long the running fade has left, in seconds.
    pub fade_remaining: f32,
    /// The length of the running fade, in seconds.
    pub fade_duration: f32,
}

impl AnimationStateMachine {
    /// The fade factor: 0 at the previous state, 1 at the current one.
    pub fn blend(&self) -> f32 {
        if self.fade_duration <= 0.0 || self.fade_remaining <= 0.0 {
            1.0
        } else {
            1.0 - (self.fade_remaining / self.fade_duration).clamp(0.0, 1.0)
        }
    }

    /// Sets a parameter (missing ones read as zero).
    pub fn set_parameter(&mut self, name: &str, value: f32) {
        self.parameters.insert(name.to_owned(), value);
    }

    /// Advances the machine by `delta`: progresses a running fade, and when
    /// none runs starts the first transition whose condition holds.
    /// Returns whether the played state changed.
    pub fn advance(&mut self, delta: f32) -> bool {
        if self.fade_remaining > 0.0 {
            self.fade_remaining = (self.fade_remaining - delta.max(0.0)).max(0.0);
            if self.fade_remaining > 0.0 {
                return false;
            }
            self.previous = None;
        }
        let Some(transition) = self
            .transitions
            .iter()
            .find(|transition| self.matches(transition))
            .cloned()
        else {
            return false;
        };
        if transition.to == self.current {
            return false;
        }
        self.previous = Some(self.current);
        self.current = transition.to;
        self.fade_duration = transition.blend_seconds.max(0.0);
        self.fade_remaining = self.fade_duration;
        true
    }

    fn matches(&self, transition: &AnimationTransition) -> bool {
        let value = self
            .parameters
            .get(&transition.parameter)
            .copied()
            .unwrap_or(0.0);
        match transition.comparison {
            TransitionComparison::Greater => value > transition.threshold,
            TransitionComparison::Less => value < transition.threshold,
        }
    }
}

/// A scene entity's skeleton, its clips and its playback state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SkeletalAnimationComponent {
    pub skeleton: Skeleton,
    pub clips: Vec<SkeletalClip>,
    #[serde(default)]
    pub active_clip: Option<usize>,
    /// A second clip blended over the active one, at the same time. A
    /// walk-to-run transition is `blend` moving from 0 to 1.
    #[serde(default)]
    pub blend_clip: Option<usize>,
    /// 0 = the active clip only, 1 = the blend clip only.
    #[serde(default)]
    pub blend: f32,
    /// Inverse-kinematics goals applied over the sampled pose, in order.
    #[serde(default)]
    pub ik: Vec<IkGoal>,
    /// A parameter-driven state machine that overrides the clip fields
    /// while it plays.
    #[serde(default)]
    pub state_machine: Option<AnimationStateMachine>,
    /// Events crossed since the host last drained them (not saved).
    #[serde(skip)]
    pub pending_events: Vec<String>,
    /// A pose that replaces the clips (a ragdoll writes it every frame; not
    /// saved).
    #[serde(skip)]
    pub override_pose: Option<Vec<Transform>>,
    /// Whether the root joint's motion is extracted for the host instead of
    /// moving the mesh (a locomotion clip driving the entity).
    #[serde(default)]
    pub root_motion_enabled: bool,
    /// Root motion the host has not applied yet, in the entity's space:
    /// the host moves the entity by it and clears it. Not saved.
    #[serde(skip)]
    pub root_motion: Vec3,
    /// Root motion already handed to the host, subtracted from the sampled
    /// pose so the mesh does not move twice. Not saved.
    #[serde(skip)]
    pub root_motion_offset: Vec3,
    /// The clip the last advance sampled, so a clip change can reset the
    /// root-motion compensation.
    #[serde(skip)]
    pub last_clip: Option<usize>,
    #[serde(default)]
    pub time: f32,
    #[serde(default = "default_speed")]
    pub speed: f32,
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub loop_mode: LoopMode,
}

fn default_speed() -> f32 {
    1.0
}

impl Default for SkeletalAnimationComponent {
    fn default() -> Self {
        Self {
            skeleton: Skeleton::default(),
            clips: Vec::new(),
            active_clip: None,
            blend_clip: None,
            blend: 0.0,
            ik: Vec::new(),
            state_machine: None,
            pending_events: Vec::new(),
            override_pose: None,
            root_motion_enabled: false,
            root_motion: Vec3::ZERO,
            root_motion_offset: Vec3::ZERO,
            last_clip: None,
            time: 0.0,
            speed: 1.0,
            playing: false,
            loop_mode: LoopMode::Once,
        }
    }
}

/// Folds a clip time into the range the clip plays, like
/// [`crate::animation::fold_time`] does for entity clips.
fn fold_clip_time(time: f32, duration: f32, loop_mode: LoopMode) -> f32 {
    if duration <= 0.0 {
        return 0.0;
    }
    match loop_mode {
        LoopMode::Once => time.clamp(0.0, duration),
        LoopMode::Loop => time.rem_euclid(duration),
        LoopMode::PingPong => {
            let cycle = time.rem_euclid(duration * 2.0);
            if cycle > duration {
                duration * 2.0 - cycle
            } else {
                cycle
            }
        }
    }
}

impl SkeletalAnimationComponent {
    /// The active clip, when it exists.
    pub fn active(&self) -> Option<&SkeletalClip> {
        self.clips.get(self.active_clip?)
    }

    /// Advances the playback time by `delta` seconds, wrapping or stopping
    /// according to the loop mode. A state machine, when present, runs first
    /// and decides which clips play.
    pub fn advance(&mut self, delta: f32) {
        if !self.playing || !delta.is_finite() || delta <= 0.0 {
            return;
        }
        if let Some(machine) = &mut self.state_machine {
            machine.advance(delta);
            self.apply_state_machine();
        }
        // A clip change starts the root-motion extraction over: the old
        // clip's root has nothing to do with the new one's.
        if self.last_clip != self.active_clip {
            self.last_clip = self.active_clip;
            self.root_motion = Vec3::ZERO;
            self.root_motion_offset = Vec3::ZERO;
        }
        let Some(duration) = self.active().map(SkeletalClip::duration) else {
            return;
        };
        if duration <= 0.0 {
            return;
        }
        let previous = self.time;
        let time = self.time + delta * self.speed.max(0.0);
        let folded = fold_clip_time(time, duration, self.loop_mode);
        // Root motion: the root joint's translation delta between the two
        // sampled times, in the entity's space. Only when the component asks
        // for it - otherwise the root simply moves the mesh. A wrapped
        // (looped) or rewound time restarts the clip in place, so no delta is
        // reported - the host keeps the motion it already applied - and the
        // compensation resets.
        if self.root_motion_enabled {
            if folded + 1e-6 < previous {
                self.root_motion_offset = Vec3::ZERO;
            } else if folded > previous {
                let before = self.root_translation_at(previous);
                let after = self.root_translation_at(folded);
                let motion = after - before;
                if motion.is_finite() {
                    self.root_motion += motion;
                    self.root_motion_offset += motion;
                }
            }
        }
        // Events crossed on the way, loop included: a wrapped time first
        // crosses the rest of the clip, then the start of the next pass.
        let crossed = self.active().map_or_else(Vec::new, |clip| {
            let to = if time > duration {
                duration + folded
            } else {
                folded
            };
            clip.events_between(previous, to)
        });
        self.time = folded;
        self.pending_events.extend(crossed);
        if self.loop_mode == LoopMode::Once && time >= duration {
            self.playing = false;
        }
    }

    /// The root joint's translation at a clip time (its rest translation
    /// when the clip does not animate it).
    fn root_translation_at(&self, time: f32) -> Vec3 {
        let rest = self
            .skeleton
            .joints
            .first()
            .map(|joint| joint.rest_local.translation)
            .unwrap_or(Vec3::ZERO);
        let Some(clip) = self.active() else {
            return rest;
        };
        clip.channels
            .iter()
            .find(|channel| channel.joint == 0 && channel.property == JointProperty::Translation)
            .and_then(|channel| channel.sample(time))
            .map(|value| Vec3::new(value[0], value[1], value[2]))
            .unwrap_or(rest)
    }

    /// The local joint pose: the rest pose when no clip plays, otherwise the
    /// active clip sampled at the current time, blended with the blend clip
    /// when one is set.
    pub fn local_pose(&self) -> Vec<Transform> {
        // A ragdoll (or any other driver) replaces the clip pose entirely.
        if let Some(pose) = &self.override_pose {
            return pose.clone();
        }
        let base = self.skeleton.rest_pose();
        let mut pose = match self.active() {
            Some(clip) => clip.sample(self.time, &base),
            None => base,
        };
        if let Some(blend_clip) = self.blend_clip.and_then(|index| self.clips.get(index)) {
            let blended = blend_clip.sample(self.time, &self.skeleton.rest_pose());
            pose = blend_poses(&pose, &blended, self.blend);
        }
        // The host moves the entity by the root motion; the pose is pulled
        // back by the same amount so the mesh does not move twice.
        if self.root_motion_offset != Vec3::ZERO
            && let Some(root) = pose.first_mut()
        {
            root.translation -= self.root_motion_offset;
        }
        for goal in &self.ik {
            solve_two_bone_ik(&self.skeleton, &mut pose, goal);
        }
        pose
    }

    /// The skinning palette of the current pose.
    pub fn joint_matrices(&self) -> Vec<Mat4> {
        self.skeleton.joint_matrices(&self.local_pose())
    }

    /// Takes the skeleton and clips of an imported asset, keeping the
    /// playback settings the component already has (chosen clip, weights,
    /// root motion, ...). A first import starts the first clip.
    pub fn adopt_asset(&mut self, skeleton: Skeleton, clips: Vec<SkeletalClip>) {
        self.skeleton = skeleton;
        self.clips = clips;
        if self.active_clip.is_none() && !self.clips.is_empty() {
            self.active_clip = Some(0);
            self.playing = true;
        }
    }

    /// Folds the state machine's current state into the clip fields.
    fn apply_state_machine(&mut self) {
        let Some(machine) = &self.state_machine else {
            return;
        };
        let Some(state) = machine.states.get(machine.current) else {
            return;
        };
        self.active_clip = Some(state.clip);
        self.loop_mode = state.loop_mode;
        self.speed = state.speed;
        match machine.previous.and_then(|index| machine.states.get(index)) {
            Some(previous) => {
                self.blend_clip = Some(previous.clip);
                self.blend = 1.0 - machine.blend();
            }
            None => {
                self.blend_clip = None;
                self.blend = 0.0;
            }
        }
    }
}

/// Blends two joint poses: translations and scales lerp, rotations slerp on
/// the shortest arc. `t` clamps to 0..1; a pose shorter than the other is
/// padded with the default transform.
pub fn blend_poses(a: &[Transform], b: &[Transform], t: f32) -> Vec<Transform> {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let length = a.len().max(b.len());
    let mut blended = Vec::with_capacity(length);
    for index in 0..length {
        let from = a.get(index).copied().unwrap_or_default();
        let to = b.get(index).copied().unwrap_or_default();
        blended.push(Transform {
            translation: from.translation.lerp(to.translation, t),
            rotation: from.rotation.slerp(to.rotation, t),
            scale: from.scale.lerp(to.scale, t),
        });
    }
    blended
}

/// One inverse-kinematics goal on a three-joint chain.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IkGoal {
    /// The chain: upper joint, lower joint, end joint (indices into the
    /// skeleton). Each must descend from the previous one.
    pub chain: [usize; 3],
    /// Where the end joint should reach, in the skeleton's space.
    pub target: Vec3,
    /// The direction the middle joint bends towards (the knee/elbow pole).
    pub pole: Vec3,
    /// How much of the solve is applied, 0..1, so it can blend with a clip.
    pub weight: f32,
}

/// Solves a two-bone IK chain (upper, lower, end) so the end joint reaches
/// the target, bending towards the pole. The upper and lower joints turn;
/// `weight` blends between the input pose and the solve. Returns whether
/// anything turned.
///
/// The target is clamped into the annulus the two bones can reach, so an
/// unreachable target simply stretches the chain straight towards it.
pub fn solve_two_bone_ik(skeleton: &Skeleton, pose: &mut [Transform], goal: &IkGoal) -> bool {
    let weight = if goal.weight.is_finite() {
        goal.weight.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if weight <= 0.0 || !goal.target.is_finite() || !goal.pole.is_finite() {
        return false;
    }
    let [upper, lower, end] = goal.chain;
    if pose.len() < skeleton.len() || end >= pose.len() {
        return false;
    }
    if !descends_from(skeleton, lower, upper) || !descends_from(skeleton, end, lower) {
        return false;
    }
    let world = skeleton.world_matrices(pose);
    let root = world[upper].w_axis.truncate();
    let mid = world[lower].w_axis.truncate();
    let tip = world[end].w_axis.truncate();
    let l1 = (mid - root).length();
    let l2 = (tip - mid).length();
    if l1 < 1e-5 || l2 < 1e-5 {
        return false;
    }
    let to_target = goal.target - root;
    let distance = to_target.length();
    if distance < 1e-5 {
        return false;
    }
    let direction = to_target / distance;
    // The bend plane: the pole projected off the target axis; when the pole
    // is parallel to it, the chain's current bend decides.
    let mut bend = goal.pole - direction * goal.pole.dot(direction);
    if bend.length_squared() < 1e-8 {
        let current = mid - root;
        bend = current - direction * current.dot(direction);
    }
    if bend.length_squared() < 1e-8 {
        bend = direction.cross(Vec3::Y);
        if bend.length_squared() < 1e-8 {
            bend = direction.cross(Vec3::X);
        }
    }
    let bend = bend.normalize_or_zero();
    let reach = distance.clamp((l1 - l2).abs() + 1e-4, l1 + l2 - 1e-4);
    // The angle at the root between the upper bone and the target line.
    let cos = ((l1 * l1 + reach * reach - l2 * l2) / (2.0 * l1 * reach)).clamp(-1.0, 1.0);
    let sin = (1.0 - cos * cos).sqrt().max(0.0);
    let desired_mid = root + direction * (l1 * cos) + bend * (l1 * sin);
    let desired_tip = root + direction * reach;

    let mut changed = aim_joint(skeleton, pose, upper, lower, desired_mid, weight, &world);
    // The lower joint moved with the upper one: read the fresh world.
    let world = skeleton.world_matrices(pose);
    changed |= aim_joint(skeleton, pose, lower, end, desired_tip, weight, &world);
    changed
}

/// Whether `joint` descends from `ancestor` (a cycle-safe walk).
fn descends_from(skeleton: &Skeleton, joint: usize, ancestor: usize) -> bool {
    let mut current = skeleton.joints.get(joint).and_then(|joint| joint.parent);
    let mut guard = 0;
    while let Some(parent) = current {
        if parent == ancestor {
            return true;
        }
        current = skeleton.joints.get(parent).and_then(|joint| joint.parent);
        guard += 1;
        if guard > skeleton.joints.len() {
            return false;
        }
    }
    false
}

/// Turns `joint` so its child aims at `desired`, blended by `weight`.
fn aim_joint(
    skeleton: &Skeleton,
    pose: &mut [Transform],
    joint: usize,
    child: usize,
    desired: Vec3,
    weight: f32,
    world: &[Mat4],
) -> bool {
    let origin = world[joint].w_axis.truncate();
    let current = world[child].w_axis.truncate() - origin;
    let target = desired - origin;
    if current.length_squared() < 1e-10 || target.length_squared() < 1e-10 {
        return false;
    }
    let delta = Quat::from_rotation_arc(current.normalize(), target.normalize());
    if !delta.is_finite() {
        return false;
    }
    let (_, world_rotation, _) = world[joint].to_scale_rotation_translation();
    let desired_world = (delta * world_rotation).normalize();
    let parent_rotation = skeleton.joints[joint]
        .parent
        .and_then(|parent| world.get(parent))
        .map(|matrix| matrix.to_scale_rotation_translation().1)
        .unwrap_or(Quat::IDENTITY);
    let local = (parent_rotation.inverse() * desired_world).normalize();
    let before = pose[joint].rotation;
    let blended = before.slerp(local, weight);
    if blended.abs_diff_eq(before, 1e-6) {
        return false;
    }
    pose[joint].rotation = blended;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Transform;

    fn joint(name: &str, parent: Option<usize>, x: f32) -> Joint {
        Joint {
            name: name.to_owned(),
            parent,
            rest_local: Transform {
                translation: Vec3::new(x, 0.0, 0.0),
                ..Transform::default()
            },
            inverse_bind: Mat4::IDENTITY,
        }
    }

    #[test]
    fn world_matrices_compose_the_parent_chain() {
        let skeleton = Skeleton {
            joints: vec![joint("root", None, 1.0), joint("child", Some(0), 2.0)],
        };
        let world = skeleton.world_matrices(&skeleton.rest_pose());
        assert_eq!(world[0].w_axis.truncate(), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(world[1].w_axis.truncate(), Vec3::new(3.0, 0.0, 0.0));
    }

    #[test]
    fn a_corrupt_parent_chain_still_terminates() {
        // A parent pointing at itself / forward / out of range must not loop.
        let skeleton = Skeleton {
            joints: vec![
                joint("a", Some(1), 1.0),
                joint("b", Some(1), 2.0),
                joint("c", Some(9), 3.0),
            ],
        };
        let world = skeleton.world_matrices(&skeleton.rest_pose());
        assert_eq!(world.len(), 3);
        assert!(world.iter().all(|matrix| matrix.is_finite()));
    }

    #[test]
    fn the_bind_pose_palette_is_the_inverse_bind_of_each_joint() {
        let mut skeleton = Skeleton {
            joints: vec![joint("root", None, 1.0), joint("child", Some(0), 2.0)],
        };
        let bind = skeleton.bind_world();
        for (index, joint) in skeleton.joints.iter_mut().enumerate() {
            joint.inverse_bind = bind[index].inverse();
        }
        // In the rest pose every palette matrix is the identity: the mesh
        // stays exactly where it was bound.
        for matrix in skeleton.joint_matrices(&skeleton.rest_pose()) {
            for (actual, expected) in matrix
                .to_cols_array()
                .iter()
                .zip(Mat4::IDENTITY.to_cols_array())
            {
                assert!((actual - expected).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn a_translation_channel_moves_its_joint_and_unanimated_joints_stay() {
        let base = vec![
            Transform::default(),
            Transform {
                translation: Vec3::new(5.0, 0.0, 0.0),
                ..Transform::default()
            },
        ];
        let clip = SkeletalClip {
            name: "Walk".to_owned(),
            events: Vec::new(),
            channels: vec![JointChannel {
                joint: 0,
                property: JointProperty::Translation,
                keyframes: vec![
                    JointKeyframe::new(0.0, [0.0, 0.0, 0.0, 0.0]),
                    JointKeyframe::new(1.0, [10.0, 0.0, 0.0, 0.0]),
                ],
            }],
        };
        assert_eq!(clip.duration(), 1.0);
        let pose = clip.sample(0.5, &base);
        assert_eq!(pose[0].translation, Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(pose[1].translation, Vec3::new(5.0, 0.0, 0.0));
    }

    #[test]
    fn rotation_channels_slerp_on_the_shortest_arc() {
        let channel = JointChannel {
            joint: 0,
            property: JointProperty::Rotation,
            keyframes: vec![
                JointKeyframe::new(0.0, Quat::IDENTITY.to_array()),
                JointKeyframe::new(
                    1.0,
                    Quat::from_rotation_y(std::f32::consts::FRAC_PI_2).to_array(),
                ),
            ],
        };
        let half = channel.sample(0.5).unwrap();
        let expected = Quat::from_rotation_y(std::f32::consts::FRAC_PI_4);
        let actual = Quat::from_array(half).normalize();
        assert!(actual.dot(expected).abs() > 0.9999, "{actual:?}");
        // Outside the keys the ends hold.
        assert_eq!(channel.sample(-1.0), Some(Quat::IDENTITY.to_array()));
        let end = Quat::from_array(channel.sample(9.0).unwrap()).normalize();
        let expected_end = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        assert!(
            end.dot(expected_end).abs() > 0.99999,
            "{end:?} vs {expected_end:?}"
        );
    }

    #[test]
    fn step_keyframes_hold_their_value() {
        let channel = JointChannel {
            joint: 0,
            property: JointProperty::Translation,
            keyframes: vec![
                JointKeyframe {
                    time: 0.0,
                    value: [1.0, 0.0, 0.0, 0.0],
                    interpolation: Interpolation::Step,
                },
                JointKeyframe::new(1.0, [2.0, 0.0, 0.0, 0.0]),
            ],
        };
        assert_eq!(channel.sample(0.99), Some([1.0, 0.0, 0.0, 0.0]));
        assert_eq!(channel.sample(1.0), Some([2.0, 0.0, 0.0, 0.0]));
    }

    #[test]
    fn skin_vertex_normalises_weights_and_ignores_bad_ones() {
        let palette = vec![
            Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0)),
            Mat4::from_translation(Vec3::new(4.0, 0.0, 0.0)),
        ];
        let half = skin_vertex(&palette, [0, 1, 0, 0], [0.5, 0.5, 0.0, 0.0]);
        assert_eq!(half.w_axis.truncate(), Vec3::new(3.0, 0.0, 0.0));
        // Unnormalised weights are normalised.
        let weighted = skin_vertex(&palette, [0, 1, 0, 0], [3.0, 1.0, 0.0, 0.0]);
        assert_eq!(weighted.w_axis.truncate(), Vec3::new(2.5, 0.0, 0.0));
        // No usable influence: the vertex stays put.
        assert_eq!(
            skin_vertex(&palette, [7, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]),
            Mat4::IDENTITY
        );
        assert_eq!(
            skin_vertex(&palette, [0, 1, 0, 0], [f32::NAN, -1.0, 0.0, 0.0]),
            Mat4::IDENTITY
        );
    }

    fn chain_skeleton() -> Skeleton {
        // root at world y=1, mid at y=2, tip at y=3.
        Skeleton {
            joints: vec![
                Joint {
                    name: "upper".to_owned(),
                    parent: None,
                    rest_local: Transform {
                        translation: Vec3::new(0.0, 1.0, 0.0),
                        ..Transform::default()
                    },
                    inverse_bind: Mat4::IDENTITY,
                },
                Joint {
                    name: "lower".to_owned(),
                    parent: Some(0),
                    rest_local: Transform {
                        translation: Vec3::new(0.0, 1.0, 0.0),
                        ..Transform::default()
                    },
                    inverse_bind: Mat4::IDENTITY,
                },
                Joint {
                    name: "end".to_owned(),
                    parent: Some(1),
                    rest_local: Transform {
                        translation: Vec3::new(0.0, 1.0, 0.0),
                        ..Transform::default()
                    },
                    inverse_bind: Mat4::IDENTITY,
                },
            ],
        }
    }

    #[test]
    fn two_bone_ik_reaches_a_target_and_bends_towards_the_pole() {
        let skeleton = chain_skeleton();
        let mut pose = skeleton.rest_pose();
        let target = Vec3::new(1.5, 2.0, 0.0);
        let goal = IkGoal {
            chain: [0, 1, 2],
            target,
            pole: Vec3::Z,
            weight: 1.0,
        };
        assert!(solve_two_bone_ik(&skeleton, &mut pose, &goal));
        let world = skeleton.world_matrices(&pose);
        let tip = world[2].w_axis.truncate();
        assert!((tip - target).length() < 1e-2, "tip at {tip:?}");
        // The knee bends towards +Z for a +Z pole...
        let knee = world[1].w_axis.truncate();
        assert!(knee.z > 0.1, "knee at {knee:?}");

        // ...and the other way for the opposite pole.
        let mut pose = skeleton.rest_pose();
        let goal = IkGoal {
            pole: Vec3::NEG_Z,
            ..goal
        };
        assert!(solve_two_bone_ik(&skeleton, &mut pose, &goal));
        let knee = skeleton.world_matrices(&pose)[1].w_axis.truncate();
        assert!(knee.z < -0.1, "knee at {knee:?}");
    }

    #[test]
    fn two_bone_ik_clamps_unreachable_targets_and_weight() {
        let skeleton = chain_skeleton();
        // A target far away: the chain stretches straight towards it.
        let mut pose = skeleton.rest_pose();
        let goal = IkGoal {
            chain: [0, 1, 2],
            target: Vec3::new(50.0, 1.0, 0.0),
            pole: Vec3::Z,
            weight: 1.0,
        };
        assert!(solve_two_bone_ik(&skeleton, &mut pose, &goal));
        let world = skeleton.world_matrices(&pose);
        let root = world[0].w_axis.truncate();
        let tip = world[2].w_axis.truncate();
        assert!(
            ((tip - root).length() - 2.0).abs() < 1e-2,
            "reached {} m",
            (tip - root).length()
        );
        assert!(tip.x > 1.5, "stretched towards the target: {tip:?}");

        // Weight zero changes nothing.
        let mut pose = skeleton.rest_pose();
        let before = pose.clone();
        let goal = IkGoal {
            weight: 0.0,
            ..goal
        };
        assert!(!solve_two_bone_ik(&skeleton, &mut pose, &goal));
        assert_eq!(pose, before);

        // A chain that is not a chain is rejected.
        let mut pose = skeleton.rest_pose();
        let goal = IkGoal {
            chain: [0, 2, 1],
            weight: 1.0,
            ..goal
        };
        assert!(!solve_two_bone_ik(&skeleton, &mut pose, &goal));
    }

    #[test]
    fn the_component_applies_its_ik_goals_over_the_sampled_pose() {
        let skeleton = chain_skeleton();
        let component = SkeletalAnimationComponent {
            skeleton,
            ik: vec![IkGoal {
                chain: [0, 1, 2],
                target: Vec3::new(1.5, 2.0, 0.0),
                pole: Vec3::Z,
                weight: 1.0,
            }],
            ..SkeletalAnimationComponent::default()
        };
        let pose = component.local_pose();
        let tip = component.skeleton.world_matrices(&pose)[2]
            .w_axis
            .truncate();
        assert!((tip - Vec3::new(1.5, 2.0, 0.0)).length() < 1e-2, "{tip:?}");
    }

    #[test]
    fn blending_two_clips_moves_between_their_poses() {
        let a = vec![Transform::default()];
        let b = vec![Transform {
            translation: Vec3::new(10.0, 0.0, 0.0),
            rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            ..Transform::default()
        }];
        assert_eq!(blend_poses(&a, &b, 0.0), a);
        assert_eq!(blend_poses(&a, &b, 1.0), b);
        let half = blend_poses(&a, &b, 0.5);
        assert_eq!(half[0].translation, Vec3::new(5.0, 0.0, 0.0));
        assert!(
            half[0]
                .rotation
                .dot(Quat::from_rotation_y(std::f32::consts::FRAC_PI_4))
                .abs()
                > 0.999
        );
        // Out-of-range and garbage factors clamp/settle at the first pose.
        assert_eq!(blend_poses(&a, &b, 9.0), b);
        assert_eq!(blend_poses(&a, &b, f32::NAN), a);

        // A component with a blend clip samples both clips at its time.
        let clip = |x: f32| SkeletalClip {
            name: format!("x{x}"),
            events: Vec::new(),
            channels: vec![JointChannel {
                joint: 0,
                property: JointProperty::Translation,
                keyframes: vec![JointKeyframe::new(0.0, [x, 0.0, 0.0, 0.0])],
            }],
        };
        let component = SkeletalAnimationComponent {
            skeleton: Skeleton {
                joints: vec![joint("root", None, 0.0)],
            },
            clips: vec![clip(0.0), clip(10.0)],
            active_clip: Some(0),
            blend_clip: Some(1),
            blend: 0.25,
            ..SkeletalAnimationComponent::default()
        };
        assert_eq!(component.local_pose()[0].translation.x, 2.5);
    }

    #[test]
    fn clip_events_fire_when_their_time_is_crossed() {
        let clip = SkeletalClip {
            name: "Step".to_owned(),
            channels: vec![JointChannel {
                joint: 0,
                property: JointProperty::Translation,
                keyframes: vec![
                    JointKeyframe::new(0.0, [0.0; 4]),
                    JointKeyframe::new(2.0, [1.0, 0.0, 0.0, 0.0]),
                ],
            }],
            events: vec![
                AnimationEvent {
                    time: 0.5,
                    name: "step_left".to_owned(),
                },
                AnimationEvent {
                    time: 1.5,
                    name: "step_right".to_owned(),
                },
            ],
        };
        assert_eq!(clip.duration(), 2.0);
        assert_eq!(clip.events_between(0.4, 0.6), vec!["step_left"]);
        assert_eq!(clip.events_between(0.6, 1.6), vec!["step_right"]);
        // A backwards move (a rewind) crosses nothing.
        assert!(clip.events_between(1.6, 0.6).is_empty());
        // A wrapped move crosses the end and then the start.
        assert_eq!(clip.events_between(1.6, 2.6), vec!["step_left"]);

        // The component collects the crossed events for the host.
        let mut component = SkeletalAnimationComponent {
            skeleton: Skeleton {
                joints: vec![joint("root", None, 0.0)],
            },
            clips: vec![clip],
            active_clip: Some(0),
            playing: true,
            loop_mode: LoopMode::Loop,
            ..SkeletalAnimationComponent::default()
        };
        component.advance(0.6);
        assert_eq!(component.pending_events, vec!["step_left"]);
        component.advance(1.0);
        assert_eq!(component.pending_events, vec!["step_left", "step_right"]);
    }

    #[test]
    fn root_motion_is_extracted_compensated_and_reset_on_a_loop() {
        // A one-joint skeleton whose clip walks the root 2 m over 2 s.
        let skeleton = Skeleton {
            joints: vec![joint("root", None, 0.0)],
        };
        let clip = SkeletalClip {
            name: "Run".to_owned(),
            channels: vec![JointChannel {
                joint: 0,
                property: JointProperty::Translation,
                keyframes: vec![
                    JointKeyframe::new(0.0, [0.0; 4]),
                    JointKeyframe::new(2.0, [2.0, 0.0, 0.0, 0.0]),
                ],
            }],
            events: Vec::new(),
        };
        let mut component = SkeletalAnimationComponent {
            skeleton,
            clips: vec![clip],
            active_clip: Some(0),
            playing: true,
            loop_mode: LoopMode::Loop,
            root_motion_enabled: true,
            ..SkeletalAnimationComponent::default()
        };
        // Forward: half the clip is half the motion, and the pose keeps the
        // root where it was - the host moves the entity instead.
        component.advance(1.0);
        assert!(
            (component.root_motion.x - 1.0).abs() < 1e-4,
            "{:?}",
            component.root_motion
        );
        assert!(component.local_pose()[0].translation.x.abs() < 1e-4);
        // The host consumes the pending value.
        component.root_motion = Vec3::ZERO;
        // Loop: a wrap restarts the clip in place - no negative delta is
        // reported, and the compensation resets while the host keeps what
        // it already moved.
        component.advance(1.5); // 1.0 -> 2.5 wraps to 0.5
        assert_eq!(component.root_motion, Vec3::ZERO);
        assert_eq!(component.root_motion_offset, Vec3::ZERO);
        assert!((component.local_pose()[0].translation.x - 0.5).abs() < 1e-4);
        // Rewind: a ping-pong step backwards moves nothing either.
        component.loop_mode = LoopMode::PingPong;
        component.time = 1.5;
        component.root_motion = Vec3::ZERO;
        component.root_motion_offset = Vec3::ZERO;
        component.advance(2.0); // 3.5 -> folded back to 0.5
        assert!((component.time - 0.5).abs() < 1e-4);
        assert_eq!(
            component.root_motion,
            Vec3::ZERO,
            "a rewind reports nothing"
        );
        assert_eq!(component.root_motion_offset, Vec3::ZERO);
        // Once: the clamp keeps the last delta and no more.
        component.loop_mode = LoopMode::Once;
        component.time = 0.5;
        component.root_motion = Vec3::ZERO;
        component.root_motion_offset = Vec3::ZERO;
        component.advance(5.0);
        assert!(!component.playing);
        assert!(
            (component.root_motion.x - 1.5).abs() < 1e-4,
            "{:?}",
            component.root_motion
        );
        component.advance(1.0);
        assert!(
            (component.root_motion.x - 1.5).abs() < 1e-4,
            "{:?}",
            component.root_motion
        );
        // A stopped clip adds nothing more.
        component.root_motion = Vec3::ZERO;
        component.advance(1.0);
        assert_eq!(component.root_motion, Vec3::ZERO, "the clip ended");
        // Another clip starts the extraction over.
        component.time = 0.0;
        component.active_clip = None;
        // The once clip stopped; play again for the next advances.
        component.playing = true;
        component.advance(0.1);
        component.active_clip = Some(0);
        component.advance(0.1);
        assert_eq!(component.root_motion_offset, Vec3::new(0.1, 0.0, 0.0));
    }

    #[test]
    fn the_state_machine_crossfades_on_parameters() {
        let mut machine = AnimationStateMachine {
            states: vec![
                AnimationState {
                    name: "Idle".to_owned(),
                    clip: 0,
                    loop_mode: LoopMode::Loop,
                    speed: 1.0,
                },
                AnimationState {
                    name: "Walk".to_owned(),
                    clip: 1,
                    loop_mode: LoopMode::Loop,
                    speed: 1.0,
                },
            ],
            transitions: vec![AnimationTransition {
                from: 0,
                to: 1,
                parameter: "speed".to_owned(),
                threshold: 0.1,
                comparison: TransitionComparison::Greater,
                blend_seconds: 0.2,
            }],
            ..AnimationStateMachine::default()
        };
        machine.set_parameter("speed", 1.0);
        assert!(machine.advance(0.016), "the transition fires");
        assert_eq!(machine.current, 1);
        assert_eq!(machine.previous, Some(0));
        assert_eq!(machine.blend(), 0.0, "the fade starts on the old state");
        machine.advance(0.1);
        assert!((machine.blend() - 0.5).abs() < 0.06, "{}", machine.blend());
        machine.advance(0.2);
        assert_eq!(machine.previous, None);
        assert_eq!(machine.blend(), 1.0);

        // A component with a machine plays its state's clip.
        let mut component = SkeletalAnimationComponent {
            skeleton: chain_skeleton(),
            clips: vec![
                SkeletalClip::default(),
                SkeletalClip {
                    name: "Walk".to_owned(),
                    events: Vec::new(),
                    channels: vec![JointChannel {
                        joint: 0,
                        property: JointProperty::Translation,
                        keyframes: vec![
                            JointKeyframe::new(0.0, [0.0; 4]),
                            JointKeyframe::new(1.0, [1.0, 0.0, 0.0, 0.0]),
                        ],
                    }],
                },
            ],
            playing: true,
            state_machine: Some(AnimationStateMachine {
                states: vec![AnimationState {
                    name: "Walk".to_owned(),
                    clip: 1,
                    loop_mode: LoopMode::Loop,
                    speed: 1.0,
                }],
                ..AnimationStateMachine::default()
            }),
            ..SkeletalAnimationComponent::default()
        };
        component.advance(0.5);
        assert_eq!(component.active_clip, Some(1));
        assert!((component.local_pose()[0].translation.x - 0.5).abs() < 1e-4);
    }

    #[test]
    fn the_component_advances_loops_and_stops() {
        let mut component = SkeletalAnimationComponent {
            skeleton: Skeleton {
                joints: vec![joint("root", None, 0.0)],
            },
            clips: vec![SkeletalClip {
                name: "Idle".to_owned(),
                events: Vec::new(),
                channels: vec![JointChannel {
                    joint: 0,
                    property: JointProperty::Translation,
                    keyframes: vec![
                        JointKeyframe::new(0.0, [0.0; 4]),
                        JointKeyframe::new(1.0, [1.0, 0.0, 0.0, 0.0]),
                    ],
                }],
            }],
            active_clip: Some(0),
            playing: true,
            speed: 1.0,
            loop_mode: LoopMode::Loop,
            ..SkeletalAnimationComponent::default()
        };
        component.advance(0.75);
        assert!((component.time - 0.75).abs() < 1e-5);
        component.advance(0.5);
        assert!(
            (component.time - 0.25).abs() < 1e-5,
            "wrapped: {}",
            component.time
        );
        let pose = component.local_pose();
        assert!((pose[0].translation.x - 0.25).abs() < 1e-5);

        component.loop_mode = LoopMode::Once;
        component.time = 0.9;
        component.advance(0.2);
        assert_eq!(component.time, 1.0);
        assert!(!component.playing, "a once clip stops at its end");
    }
}
