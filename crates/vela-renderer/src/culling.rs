//! The culling of the scene.
//!
//! The editor and the runtime both walk a list of instances and decide which of them
//! are worth drawing. The rules live here so that both of them cull the same way and
//! so that the rules can be tested without a GPU.

use glam::Vec3;

/// How far to the side of the view direction an instance may be and still be drawn.
///
/// The value is the cosine of the half angle of the cone: 0.16 is about 81 degrees,
/// so the cone is wide and only the instances behind the camera are dropped.
pub const VIEW_CONE_COSINE: f32 = 0.16;

/// The distance under which an instance is drawn even when it is behind the camera.
///
/// Close to the camera an instance is worth drawing whatever its direction is: it
/// fills a large part of the screen.
pub const NEAR_DISTANCE: f32 = 14.0;

/// Whether an instance is outside the cone around the view direction.
///
/// The direction has to be a unit vector. The editor's orbit camera sits at a
/// distance from its target, so the raw difference of the camera's position and its
/// target is as long as the orbit distance, and a cone test with that vector keeps
/// almost everything.
pub fn is_outside_view_cone(to_instance: Vec3, forward: Vec3, radius: f32) -> bool {
    let distance = to_instance.length();
    to_instance.dot(forward) < distance * VIEW_CONE_COSINE - radius
}

/// Whether an instance has to be drawn.
///
/// The instance is dropped when it is too far away or when it is behind the camera
/// and far enough away that the cone test may throw it away.
pub fn is_visible(to_instance: Vec3, forward: Vec3, radius: f32, max_distance: f32) -> bool {
    let distance = to_instance.length();
    if distance > max_distance + radius {
        return false;
    }
    if distance > NEAR_DISTANCE + radius && is_outside_view_cone(to_instance, forward, radius) {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instance_in_front_is_drawn() {
        let forward = Vec3::NEG_Z;
        assert!(is_visible(Vec3::new(0.0, 0.0, -50.0), forward, 1.0, 420.0));
    }

    #[test]
    fn an_instance_behind_is_dropped() {
        let forward = Vec3::NEG_Z;
        assert!(!is_visible(Vec3::new(0.0, 0.0, 50.0), forward, 1.0, 420.0));
    }

    #[test]
    fn an_instance_close_by_is_always_drawn() {
        // It fills a large part of the screen, so it is worth the draw call even when
        // it is behind the camera.
        let forward = Vec3::NEG_Z;
        assert!(is_visible(Vec3::new(0.0, 0.0, 5.0), forward, 1.0, 420.0));
    }

    #[test]
    fn an_instance_too_far_away_is_dropped() {
        let forward = Vec3::NEG_Z;
        assert!(!is_visible(
            Vec3::new(0.0, 0.0, -500.0),
            forward,
            1.0,
            420.0
        ));
    }

    #[test]
    fn the_cone_does_not_depend_on_the_length_of_the_direction() {
        // The editor's orbit camera is at a distance from its target, so the raw
        // difference of the position and the target is a long vector. The culling has
        // to give the same answer for every length of that vector.
        let to_instance = Vec3::new(0.0, 0.0, 50.0);
        let direction = Vec3::NEG_Z;
        let reference = is_visible(to_instance, direction, 1.0, 420.0);
        for length in [0.5, 2.0, 10.0, 100.0] {
            assert_eq!(
                is_visible(to_instance, direction * length, 1.0, 420.0),
                reference,
                "the culling changed with a direction of the length {length}"
            );
        }
    }

    #[test]
    fn a_long_direction_does_not_keep_the_instances_behind_the_camera() {
        // The failure this guards against: an unnormalised direction made the dot
        // product so large that nothing behind the camera was ever culled.
        let to_instance = Vec3::new(0.0, 0.0, 80.0);
        let forward = Vec3::NEG_Z * 100.0;
        assert!(!is_visible(
            to_instance,
            forward.normalize_or_zero(),
            1.0,
            420.0
        ));
    }
}
