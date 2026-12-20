//! Keyframe animation: the data model, the sampler and the player.
//!
//! An entity can carry an [`AnimationComponent`] with one or more clips. A clip holds
//! tracks, one per animated property, and every track holds keyframes. The player
//! advances the clip time and samples the tracks, which produces the values that are
//! written into the entity's transform.
//!
//! Everything here is plain data and arithmetic, so the behaviour can be tested without a
//! graphics device.

use crate::components::Transform;
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// The animated property of an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AnimationProperty {
    /// The local translation, in metres.
    Position,
    /// The local rotation, in degrees around each axis.
    Rotation,
    /// The local scale.
    Scale,
}

impl AnimationProperty {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Position => "Position",
            Self::Rotation => "Rotation",
            Self::Scale => "Scale",
        }
    }
}

impl FromStr for AnimationProperty {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "position" | "translation" => Ok(Self::Position),
            "rotation" => Ok(Self::Rotation),
            "scale" => Ok(Self::Scale),
            _ => Err(format!("unknown animation property: {value}")),
        }
    }
}

/// How the value moves from one keyframe to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Interpolation {
    /// The value stays at the first keyframe until the next one is reached.
    Step,
    /// The value moves at a constant rate.
    #[default]
    Linear,
    /// The value eases in and out, like a smoothstep.
    Smooth,
}

impl Interpolation {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Step => "Step",
            Self::Linear => "Linear",
            Self::Smooth => "Smooth",
        }
    }
}

/// How a clip behaves when it reaches its end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LoopMode {
    /// The clip stops at the end.
    #[default]
    Once,
    /// The clip starts again from the beginning.
    Loop,
    /// The clip plays forwards and then backwards.
    PingPong,
}

impl LoopMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Once => "Once",
            Self::Loop => "Loop",
            Self::PingPong => "PingPong",
        }
    }
}

/// One point in time of an animated property.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Keyframe {
    /// The time of the keyframe, in seconds from the start of the clip.
    pub time: f32,
    /// The value of the property. A rotation is stored in degrees.
    pub value: [f32; 3],
    /// How the value moves from this keyframe to the next one.
    #[serde(default)]
    pub interpolation: Interpolation,
}

impl Keyframe {
    pub fn new(time: f32, value: [f32; 3]) -> Self {
        Self {
            time,
            value,
            interpolation: Interpolation::default(),
        }
    }
}

/// The keyframes of one animated property.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimationTrack {
    pub property: AnimationProperty,
    #[serde(default)]
    pub keyframes: Vec<Keyframe>,
}

impl AnimationTrack {
    pub fn new(property: AnimationProperty) -> Self {
        Self {
            property,
            keyframes: Vec::new(),
        }
    }

    /// Adds a keyframe, keeping the keyframes sorted by time.
    pub fn insert_keyframe(&mut self, keyframe: Keyframe) {
        let index = self
            .keyframes
            .partition_point(|existing| existing.time < keyframe.time);
        self.keyframes.insert(index, keyframe);
    }

    /// Removes the keyframe at the given index.
    pub fn remove_keyframe(&mut self, index: usize) -> bool {
        if index >= self.keyframes.len() {
            return false;
        }
        self.keyframes.remove(index);
        true
    }
}

/// A named animation with a duration and a set of tracks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimationClip {
    pub name: String,
    /// The length of the clip, in seconds.
    pub duration: f32,
    #[serde(default)]
    pub loop_mode: LoopMode,
    #[serde(default)]
    pub tracks: Vec<AnimationTrack>,
}

impl AnimationClip {
    pub fn new(name: impl Into<String>, duration: f32) -> Self {
        Self {
            name: name.into(),
            duration: duration.max(0.0),
            loop_mode: LoopMode::default(),
            tracks: Vec::new(),
        }
    }

    /// The index of the track for a property, if the clip animates it.
    pub fn track_index(&self, property: AnimationProperty) -> Option<usize> {
        self.tracks
            .iter()
            .position(|track| track.property == property)
    }

    /// The track for a property, creating it when it does not exist yet.
    pub fn track_mut(&mut self, property: AnimationProperty) -> &mut AnimationTrack {
        match self.track_index(property) {
            Some(index) => &mut self.tracks[index],
            None => {
                self.tracks.push(AnimationTrack::new(property));
                self.tracks.last_mut().expect("the track was pushed")
            }
        }
    }
}

/// The animation component of an entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimationComponent {
    #[serde(default)]
    pub clips: Vec<AnimationClip>,
    /// The index of the clip that is playing.
    #[serde(default)]
    pub active: usize,
    /// Whether the clip is playing.
    #[serde(default = "default_true")]
    pub playing: bool,
    /// The playhead, in seconds from the start of the active clip.
    #[serde(default)]
    pub time: f32,
    /// The playback speed multiplier.
    #[serde(default = "default_one")]
    pub speed: f32,
}

fn default_true() -> bool {
    true
}

fn default_one() -> f32 {
    1.0
}

impl Default for AnimationComponent {
    fn default() -> Self {
        Self {
            clips: vec![AnimationClip::new("New Animation", 1.0)],
            active: 0,
            playing: true,
            time: 0.0,
            speed: 1.0,
        }
    }
}

impl AnimationComponent {
    /// The clip that is playing, if there is one.
    pub fn active_clip(&self) -> Option<&AnimationClip> {
        self.clips.get(self.active)
    }

    /// The clip that is playing, mutably.
    pub fn active_clip_mut(&mut self) -> Option<&mut AnimationClip> {
        self.clips.get_mut(self.active)
    }

    /// The length of the active clip, in seconds.
    pub fn duration(&self) -> f32 {
        self.active_clip()
            .map(|clip| clip.duration)
            .unwrap_or_default()
    }
}

/// The values an animation writes into an entity's transform.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnimatedTransform {
    pub position: Option<Vec3>,
    /// The rotation in degrees around each axis.
    pub rotation_degrees: Option<[f32; 3]>,
    pub scale: Option<Vec3>,
}

impl AnimatedTransform {
    /// Writes the sampled values into a transform. A property without a track is left alone.
    pub fn apply(&self, transform: &mut Transform) {
        if let Some(position) = self.position {
            transform.translation = position;
        }
        if let Some(rotation) = self.rotation_degrees {
            transform.rotation = Quat::from_euler(
                glam::EulerRot::XYZ,
                rotation[0].to_radians(),
                rotation[1].to_radians(),
                rotation[2].to_radians(),
            );
        }
        if let Some(scale) = self.scale {
            transform.scale = scale;
        }
    }
}

/// The XYZ Euler angles of `rotation`, in degrees - the inverse of
/// [`AnimatedTransform::apply`]'s `Quat::from_euler(EulerRot::XYZ, ...)`.
///
/// `previous` unwraps each angle to the nearest equivalent turn, so a
/// sequence of keys stays continuous instead of jumping by 360 degrees at
/// glam's range boundaries. A non-finite rotation keeps the previous value
/// (or zero).
pub fn euler_degrees_from_quat(rotation: glam::Quat, previous: Option<[f32; 3]>) -> [f32; 3] {
    if !rotation.is_finite() {
        return previous.unwrap_or([0.0; 3]);
    }
    let rotation = rotation.normalize();
    let (x, y, z) = rotation.to_euler(glam::EulerRot::XYZ);
    let mut euler = [x.to_degrees(), y.to_degrees(), z.to_degrees()];
    let reference = previous.unwrap_or([0.0; 3]);
    // One rotation has two XYZ triples: the second flips x and z by half a
    // turn and mirrors y. Pick the one nearer the reference (the last key,
    // or identity for the first), then unwrap whole turns, so a sequence
    // stays continuous and 170 -> 190 never becomes 170 -> -10.
    let flipped = [euler[0] + 180.0, 180.0 - euler[1], euler[2] + 180.0];
    let distance = |candidate: [f32; 3]| -> f32 {
        (0..3)
            .map(|axis| (candidate[axis] - reference[axis]).abs())
            .sum()
    };
    if distance(flipped) < distance(euler) {
        euler = flipped;
    }
    for axis in 0..3 {
        while euler[axis] - reference[axis] > 180.0 {
            euler[axis] -= 360.0;
        }
        while reference[axis] - euler[axis] > 180.0 {
            euler[axis] += 360.0;
        }
    }
    euler
}

/// Folds the clip time into the range the clip actually plays.
pub fn fold_time(clip: &AnimationClip, time: f32) -> f32 {
    let duration = clip.duration;
    if duration <= 0.0 {
        return 0.0;
    }
    match clip.loop_mode {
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

/// Samples one track at a time inside the clip.
pub fn sample_track(track: &AnimationTrack, time: f32) -> Option<[f32; 3]> {
    if track.keyframes.is_empty() {
        return None;
    }
    let first = track.keyframes.first().expect("the track has keyframes");
    if time <= first.time {
        return Some(first.value);
    }
    let last = track.keyframes.last().expect("the track has keyframes");
    if time >= last.time {
        return Some(last.value);
    }
    let index = track
        .keyframes
        .partition_point(|keyframe| keyframe.time <= time)
        .saturating_sub(1);
    let from = track.keyframes[index];
    let to = track
        .keyframes
        .get(index + 1)
        .expect("a keyframe after the one before the end");
    let span = to.time - from.time;
    let factor = if span <= 0.0 {
        1.0
    } else {
        ((time - from.time) / span).clamp(0.0, 1.0)
    };
    let factor = match from.interpolation {
        Interpolation::Step => 0.0,
        Interpolation::Linear => factor,
        Interpolation::Smooth => factor * factor * (3.0 - 2.0 * factor),
    };
    let mut value = [0.0; 3];
    for axis in 0..3 {
        value[axis] = from.value[axis] + (to.value[axis] - from.value[axis]) * factor;
    }
    Some(value)
}

/// Samples every track of a clip at a time inside the clip.
pub fn sample_clip(clip: &AnimationClip, time: f32) -> AnimatedTransform {
    let time = fold_time(clip, time);
    let mut sample = AnimatedTransform::default();
    for track in &clip.tracks {
        let Some(value) = sample_track(track, time) else {
            continue;
        };
        match track.property {
            AnimationProperty::Position => sample.position = Some(Vec3::from_array(value)),
            AnimationProperty::Rotation => sample.rotation_degrees = Some(value),
            AnimationProperty::Scale => sample.scale = Some(Vec3::from_array(value)),
        }
    }
    sample
}

/// Advances the playhead of an animation component and returns the sampled values.
pub fn advance_animation(
    component: &mut AnimationComponent,
    delta: f32,
) -> Option<AnimatedTransform> {
    if component.playing {
        let duration = component.duration();
        let speed = component.speed;
        component.time += delta * speed;
        if duration > 0.0 {
            match component.active_clip().map(|clip| clip.loop_mode) {
                Some(LoopMode::Once) => component.time = component.time.min(duration),
                Some(LoopMode::PingPong) => {
                    let cycle = duration * 2.0;
                    component.time = component.time.rem_euclid(cycle);
                }
                _ => {
                    component.time = component.time.rem_euclid(duration);
                }
            }
        }
    }
    sample_animation(component)
}

/// Samples the active clip of an animation component without moving the playhead.
pub fn sample_animation(component: &AnimationComponent) -> Option<AnimatedTransform> {
    let clip = component.active_clip()?;
    Some(sample_clip(clip, component.time))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quaternion_keys_convert_to_continuous_euler_degrees() {
        // The exact inverse of AnimatedTransform::apply (XYZ Euler, degrees).
        let round_trip = |rotation: glam::Quat| {
            let euler = euler_degrees_from_quat(rotation, None);
            let rebuilt = glam::Quat::from_euler(
                glam::EulerRot::XYZ,
                euler[0].to_radians(),
                euler[1].to_radians(),
                euler[2].to_radians(),
            );
            assert!(
                rebuilt.dot(rotation.normalize()).abs() > 0.9999,
                "{rotation:?} -> {euler:?} -> {rebuilt:?}"
            );
        };
        round_trip(glam::Quat::IDENTITY);
        round_trip(glam::Quat::from_rotation_y(0.5));
        round_trip(glam::Quat::from_rotation_x(-0.3) * glam::Quat::from_rotation_z(0.2));

        // Across the 180-degree boundary the next key continues: 190, not
        // -170, after 170.
        let first = euler_degrees_from_quat(glam::Quat::from_rotation_y(170f32.to_radians()), None);
        let second = euler_degrees_from_quat(
            glam::Quat::from_rotation_y(190f32.to_radians()),
            Some(first),
        );
        assert!((first[1] - 170.0).abs() < 1e-3, "{first:?}");
        assert!((second[1] - 190.0).abs() < 1e-3, "{second:?}");

        // A non-finite rotation keeps the previous value.
        assert_eq!(
            euler_degrees_from_quat(glam::Quat::from_array([f32::NAN; 4]), Some([1.0, 2.0, 3.0])),
            [1.0, 2.0, 3.0]
        );
    }

    fn position_track(times: &[f32], values: &[[f32; 3]]) -> AnimationTrack {
        let mut track = AnimationTrack::new(AnimationProperty::Position);
        for (time, value) in times.iter().zip(values.iter()) {
            track.insert_keyframe(Keyframe::new(*time, *value));
        }
        track
    }

    #[test]
    fn keyframes_are_kept_in_time_order() {
        let track = position_track(&[2.0, 0.0], &[[2.0; 3], [0.0; 3]]);
        assert_eq!(track.keyframes[0].time, 0.0);
        assert_eq!(track.keyframes[1].time, 2.0);
    }

    #[test]
    fn a_track_samples_linearly_between_two_keyframes() {
        let track = position_track(&[0.0, 2.0], &[[0.0; 3], [10.0; 3]]);
        let value = sample_track(&track, 1.0).unwrap();
        assert_eq!(value, [5.0; 3]);
    }

    #[test]
    fn a_track_holds_its_value_outside_the_keyframes() {
        let track = position_track(&[1.0, 2.0], &[[3.0; 3], [7.0; 3]]);
        assert_eq!(sample_track(&track, 0.0).unwrap(), [3.0; 3]);
        assert_eq!(sample_track(&track, 9.0).unwrap(), [7.0; 3]);
    }

    #[test]
    fn a_step_interpolation_holds_the_previous_value() {
        let mut track = position_track(&[0.0, 1.0], &[[0.0; 3], [1.0; 3]]);
        track.keyframes[0].interpolation = Interpolation::Step;
        assert_eq!(sample_track(&track, 0.99).unwrap(), [0.0; 3]);
        assert_eq!(sample_track(&track, 1.0).unwrap(), [1.0; 3]);
    }

    #[test]
    fn a_smooth_interpolation_eases_in_and_out() {
        let mut track = position_track(&[0.0, 1.0], &[[0.0; 3], [1.0; 3]]);
        track.keyframes[0].interpolation = Interpolation::Smooth;
        let value = sample_track(&track, 0.5).unwrap();
        assert!((value[0] - 0.5).abs() < 1.0e-6);
    }

    #[test]
    fn a_looping_clip_wraps_the_time() {
        let clip = AnimationClip {
            name: "loop".to_owned(),
            duration: 2.0,
            loop_mode: LoopMode::Loop,
            tracks: vec![position_track(&[0.0, 2.0], &[[0.0; 3], [2.0; 3]])],
        };
        let sample = sample_clip(&clip, 2.5);
        assert_eq!(sample.position, Some(Vec3::splat(0.5)));
    }

    #[test]
    fn a_ping_pong_clip_reverses_at_the_end() {
        let clip = AnimationClip {
            name: "ping".to_owned(),
            duration: 2.0,
            loop_mode: LoopMode::PingPong,
            tracks: vec![position_track(&[0.0, 2.0], &[[0.0; 3], [2.0; 3]])],
        };
        assert_eq!(sample_clip(&clip, 3.0).position, Some(Vec3::splat(1.0)));
    }

    #[test]
    fn a_clip_that_plays_once_stops_at_the_end() {
        let mut component = AnimationComponent {
            clips: vec![AnimationClip {
                name: "once".to_owned(),
                duration: 1.0,
                loop_mode: LoopMode::Once,
                tracks: vec![position_track(&[0.0, 1.0], &[[0.0; 3], [1.0; 3]])],
            }],
            active: 0,
            playing: true,
            time: 0.0,
            speed: 1.0,
        };
        advance_animation(&mut component, 5.0);
        assert_eq!(component.time, 1.0);
    }

    #[test]
    fn a_paused_animation_keeps_its_time() {
        let mut component = AnimationComponent {
            playing: false,
            ..AnimationComponent::default()
        };
        component.time = 0.25;
        advance_animation(&mut component, 1.0);
        assert_eq!(component.time, 0.25);
    }

    #[test]
    fn the_sample_is_written_into_the_transform() {
        let mut transform = Transform::default();
        let sample = AnimatedTransform {
            position: Some(Vec3::new(1.0, 2.0, 3.0)),
            rotation_degrees: Some([0.0, 90.0, 0.0]),
            scale: Some(Vec3::splat(2.0)),
        };
        sample.apply(&mut transform);
        assert_eq!(transform.translation, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(transform.scale, Vec3::splat(2.0));
        let rotated = transform.rotation * Vec3::X;
        assert!(rotated.y.abs() < 1.0e-5);
    }

    #[test]
    fn a_property_without_a_track_is_left_alone() {
        let mut transform = Transform {
            translation: Vec3::new(4.0, 5.0, 6.0),
            ..Transform::default()
        };
        let sample = AnimatedTransform {
            position: None,
            rotation_degrees: None,
            scale: Some(Vec3::splat(3.0)),
        };
        sample.apply(&mut transform);
        assert_eq!(transform.translation, Vec3::new(4.0, 5.0, 6.0));
        assert_eq!(transform.scale, Vec3::splat(3.0));
    }

    #[test]
    fn an_empty_track_samples_to_nothing() {
        let track = AnimationTrack::new(AnimationProperty::Position);
        assert!(sample_track(&track, 1.0).is_none());
    }

    #[test]
    fn the_component_survives_a_round_trip_through_json() {
        let mut component = AnimationComponent::default();
        component
            .active_clip_mut()
            .unwrap()
            .tracks
            .push(position_track(&[0.0, 1.0], &[[0.0; 3], [1.0, 2.0, 3.0]]));
        let json = serde_json::to_string(&component).unwrap();
        let loaded: AnimationComponent = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded, component);
    }

    #[test]
    fn an_old_component_without_the_new_fields_still_loads() {
        let component: AnimationComponent =
            serde_json::from_str(r#"{"clips":[{"name":"a","duration":1.0}]}"#).unwrap();
        assert_eq!(component.clips.len(), 1);
        assert_eq!(component.active, 0);
        assert_eq!(component.speed, 1.0);
        assert!(component.playing);
    }
}
