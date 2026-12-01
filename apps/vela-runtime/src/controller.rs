use glam::{Mat4, Quat, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FirstPersonController {
    yaw: f32,
    pitch: f32,
}

pub fn world_to_local_transform(
    parent_world: Mat4,
    world_translation: Vec3,
    world_rotation: Quat,
) -> (Vec3, Quat) {
    let world = Mat4::from_rotation_translation(world_rotation, world_translation);
    let local = parent_world.inverse() * world;
    let (_, rotation, translation) = local.to_scale_rotation_translation();
    (translation, rotation)
}

impl FirstPersonController {
    pub fn from_rotation(rotation: Quat) -> Self {
        let forward = rotation * Vec3::NEG_Z;
        let yaw = (-forward.x).atan2(-forward.z);
        let pitch = forward.y.clamp(-1.0, 1.0).asin();
        Self { yaw, pitch }
    }

    pub fn apply_look(&mut self, delta: Vec3) {
        self.yaw -= delta.x;
        self.pitch = (self.pitch + delta.y).clamp(-1.553_34, 1.553_34);
    }

    pub fn rotation(self) -> Quat {
        Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(self.pitch)
    }

    /// The current yaw around the world vertical axis, in radians.
    pub fn yaw(self) -> f32 {
        self.yaw
    }

    pub fn movement_direction(self, input: glam::Vec2) -> Vec3 {
        let yaw = Quat::from_rotation_y(self.yaw);
        let forward = yaw * Vec3::NEG_Z;
        let right = yaw * Vec3::X;
        (forward * input.y + right * input.x).normalize_or_zero()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaw_and_pitch_round_trip_through_rotation() {
        let mut controller = FirstPersonController::from_rotation(Quat::IDENTITY);
        controller.apply_look(Vec3::new(0.4, 0.2, 0.0));
        let recovered = FirstPersonController::from_rotation(controller.rotation());
        assert!((recovered.yaw - controller.yaw).abs() < 0.0001);
        assert!((recovered.pitch - controller.pitch).abs() < 0.0001);
    }

    #[test]
    fn world_transform_is_converted_back_to_parent_local_space() {
        let parent = Mat4::from_rotation_translation(
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::new(10.0, 2.0, 0.0),
        );
        let world_translation = Vec3::new(11.0, 2.0, 0.0);
        let world_rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_4);
        let (local_translation, local_rotation) =
            world_to_local_transform(parent, world_translation, world_rotation);

        let local = Mat4::from_rotation_translation(local_rotation, local_translation);
        let reconstructed = parent * local;
        let (_, reconstructed_rotation, reconstructed_translation) =
            reconstructed.to_scale_rotation_translation();
        assert!(reconstructed_translation.abs_diff_eq(world_translation, 0.0001));
        assert!(reconstructed_rotation.abs_diff_eq(world_rotation, 0.0001));
    }

    #[test]
    fn movement_is_relative_to_camera_yaw() {
        let controller = FirstPersonController::from_rotation(Quat::IDENTITY);
        assert_eq!(controller.movement_direction(glam::Vec2::Y), -Vec3::Z);
        assert_eq!(controller.movement_direction(glam::Vec2::X), Vec3::X);
    }
}
