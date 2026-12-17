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

/// Keyframed joint animation, as a glTF animation or an authored clip.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkeletalClip {
    pub name: String,
    pub channels: Vec<JointChannel>,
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

/// A scene entity's skeleton, its clips and its playback state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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
    /// according to the loop mode.
    pub fn advance(&mut self, delta: f32) {
        if !self.playing || !delta.is_finite() || delta <= 0.0 {
            return;
        }
        let Some(duration) = self.active().map(SkeletalClip::duration) else {
            return;
        };
        if duration <= 0.0 {
            return;
        }
        let time = self.time + delta * self.speed.max(0.0);
        self.time = fold_clip_time(time, duration, self.loop_mode);
        if self.loop_mode == LoopMode::Once && time >= duration {
            self.playing = false;
        }
    }

    /// The local joint pose: the rest pose when no clip plays, otherwise the
    /// active clip sampled at the current time, blended with the blend clip
    /// when one is set.
    pub fn local_pose(&self) -> Vec<Transform> {
        let base = self.skeleton.rest_pose();
        let mut pose = match self.active() {
            Some(clip) => clip.sample(self.time, &base),
            None => base,
        };
        if let Some(blend_clip) = self.blend_clip.and_then(|index| self.clips.get(index)) {
            let blended = blend_clip.sample(self.time, &self.skeleton.rest_pose());
            pose = blend_poses(&pose, &blended, self.blend);
        }
        pose
    }

    /// The skinning palette of the current pose.
    pub fn joint_matrices(&self) -> Vec<Mat4> {
        self.skeleton.joint_matrices(&self.local_pose())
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
    fn the_component_advances_loops_and_stops() {
        let mut component = SkeletalAnimationComponent {
            skeleton: Skeleton {
                joints: vec![joint("root", None, 0.0)],
            },
            clips: vec![SkeletalClip {
                name: "Idle".to_owned(),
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
