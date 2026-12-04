use crate::camera::{Camera, CameraProjection};
use glam::Vec3;
use vela_core::EntityId;
use vela_scene::{
    CameraControllerMode, Component, ComponentKind, LightType, Projection, Scene, WorldEnvironment,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DirectionalLight {
    /// Direction in which sunlight travels, from the light towards the scene.
    pub direction: Vec3,
    pub color: [f32; 3],
    pub intensity: f32,
    pub cast_shadow: bool,
}

#[derive(Clone, Debug)]
pub struct SceneRenderContext {
    pub environment: WorldEnvironment,
    pub directional_light: Option<DirectionalLight>,
    pub show_grid: bool,
    /// Renderer-wide shadow switch. Individual lights still choose whether they cast shadows.
    pub shadows_enabled: bool,
    /// Legacy scenes keep their original display-space clear colour without sky transforms.
    pub legacy_background: bool,
    /// The ambient occlusion that darkens the sky light where the sky is hidden.
    pub ambient_occlusion: crate::ao::AoSettings,
}

impl Default for SceneRenderContext {
    fn default() -> Self {
        Self {
            environment: WorldEnvironment::default(),
            directional_light: None,
            show_grid: false,
            shadows_enabled: true,
            legacy_background: false,
            ambient_occlusion: crate::ao::AoSettings::default(),
        }
    }
}

impl SceneRenderContext {
    pub fn from_scene(scene: &Scene, show_grid: bool) -> Self {
        Self {
            environment: scene.effective_environment(),
            directional_light: scene_directional_light(scene),
            show_grid,
            shadows_enabled: true,
            legacy_background: scene.environment.is_none(),
            ambient_occlusion: crate::ao::AoSettings::default(),
        }
    }
}

/// Returns the first first-person camera, or the first fixed camera when none exists.
pub fn scene_camera(scene: &Scene) -> Option<Camera> {
    let mut fallback = None;
    for entity in scene.entities.values() {
        let Some(Component::Camera(camera)) = entity.components.get(&ComponentKind::Camera) else {
            continue;
        };
        let Some(result) = camera_from_entity(scene, entity.id) else {
            continue;
        };
        if camera.controller == CameraControllerMode::FirstPerson {
            return Some(result);
        }
        fallback.get_or_insert(result);
    }
    fallback
}

/// Builds the camera for one entity. Large scenes cache the entity id so the camera does not
/// require a full scene scan every frame.
pub fn camera_from_entity(scene: &Scene, id: EntityId) -> Option<Camera> {
    let entity = scene.entity(id).ok()?;
    let Some(Component::Camera(camera)) = entity.components.get(&ComponentKind::Camera) else {
        return None;
    };
    let world = scene.world_transform(id).ok()?;
    let (_, rotation, translation) = world.to_scale_rotation_translation();
    let forward = rotation * Vec3::NEG_Z;
    let projection = match camera.projection {
        Projection::Perspective => CameraProjection::Perspective {
            vertical_fov_degrees: camera.vertical_fov_degrees,
        },
        Projection::Orthographic => CameraProjection::Orthographic {
            vertical_size: 10.0,
        },
    };
    Some(Camera {
        position: translation,
        target: translation + forward,
        projection,
        near: camera.near,
        far: camera.far,
    })
}

/// Extracts the first real directional light. Point and spot lights are not misrepresented as
/// directional lights while their renderer paths are still unimplemented.
pub fn scene_directional_light(scene: &Scene) -> Option<DirectionalLight> {
    for entity in scene.entities.values() {
        let Some(Component::Light(light)) = entity.components.get(&ComponentKind::Light) else {
            continue;
        };
        if light.light_type != LightType::Directional {
            continue;
        }
        if let Some(light) = directional_light_from_entity(scene, entity.id) {
            return Some(light);
        }
    }
    None
}

/// Builds the directional light for one entity. Cached ids avoid a full scene scan per frame.
pub fn directional_light_from_entity(scene: &Scene, id: EntityId) -> Option<DirectionalLight> {
    let entity = scene.entity(id).ok()?;
    let Some(Component::Light(light)) = entity.components.get(&ComponentKind::Light) else {
        return None;
    };
    if light.light_type != LightType::Directional {
        return None;
    }
    let world = scene.world_transform(id).ok()?;
    let (_, rotation, _) = world.to_scale_rotation_translation();
    let direction = rotation * Vec3::NEG_Z;
    if direction == Vec3::ZERO {
        return None;
    }
    Some(DirectionalLight {
        direction,
        color: light.color,
        intensity: light.intensity,
        cast_shadow: light.cast_shadow,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use vela_scene::{CameraComponent, CameraControllerMode, LightComponent, Transform};

    #[test]
    fn default_context_enables_shadows() {
        assert!(SceneRenderContext::default().shadows_enabled);
    }

    #[test]
    fn scene_context_uses_authored_environment_and_directional_light() {
        let mut scene = Scene::starter_scene();
        scene.environment = Some(WorldEnvironment::default());
        let context = SceneRenderContext::from_scene(&scene, true);
        assert!(context.show_grid);
        assert!(!context.legacy_background);
        assert_eq!(context.environment, WorldEnvironment::default());
        assert!(context.directional_light.is_some());
    }

    #[test]
    fn legacy_scene_uses_the_untransformed_background_path() {
        let mut scene = Scene::starter_scene();
        scene.environment = None;
        let context = SceneRenderContext::from_scene(&scene, false);
        assert!(context.legacy_background);
    }

    #[test]
    fn point_lights_are_not_treated_as_directional() {
        let mut scene = Scene::default();
        let id = scene.create_entity("Point");
        if let Ok(entity) = scene.entity_mut(id) {
            entity.components.insert(
                ComponentKind::Transform,
                Component::Transform(Transform {
                    translation: Vec3::new(0.0, 5.0, 0.0),
                    ..Transform::default()
                }),
            );
            entity.components.insert(
                ComponentKind::Light,
                Component::Light(LightComponent {
                    light_type: LightType::Point,
                    ..LightComponent::default()
                }),
            );
        }
        assert!(scene_directional_light(&scene).is_none());
    }

    #[test]
    fn first_person_camera_is_preferred_over_an_earlier_fixed_camera() {
        let mut scene = Scene::default();
        let fixed = scene.create_entity("Fixed");
        if let Ok(entity) = scene.entity_mut(fixed) {
            entity.components.insert(
                ComponentKind::Transform,
                Component::Transform(Transform {
                    translation: Vec3::new(1.0, 0.0, 0.0),
                    ..Transform::default()
                }),
            );
            entity.components.insert(
                ComponentKind::Camera,
                Component::Camera(CameraComponent::default()),
            );
        }
        let first_person = scene.create_entity("First Person");
        if let Ok(entity) = scene.entity_mut(first_person) {
            entity.components.insert(
                ComponentKind::Transform,
                Component::Transform(Transform {
                    translation: Vec3::new(2.0, 0.0, 0.0),
                    ..Transform::default()
                }),
            );
            entity.components.insert(
                ComponentKind::Camera,
                Component::Camera(CameraComponent {
                    controller: CameraControllerMode::FirstPerson,
                    ..CameraComponent::default()
                }),
            );
        }

        assert_eq!(
            scene_camera(&scene).expect("camera").position,
            Vec3::new(2.0, 0.0, 0.0)
        );
    }

    #[test]
    fn directional_light_uses_rotation_including_at_the_origin() {
        let mut scene = Scene::default();
        let id = scene.create_entity("Sun");
        if let Ok(entity) = scene.entity_mut(id) {
            entity.components.insert(
                ComponentKind::Transform,
                Component::Transform(Transform::default()),
            );
            entity.components.insert(
                ComponentKind::Light,
                Component::Light(LightComponent::default()),
            );
        }

        let light = scene_directional_light(&scene).expect("directional light");
        assert_eq!(light.direction, Vec3::NEG_Z);

        let rotation = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        if let Ok(entity) = scene.entity_mut(id) {
            entity.components.insert(
                ComponentKind::Transform,
                Component::Transform(Transform {
                    rotation,
                    ..Transform::default()
                }),
            );
        }
        let light = scene_directional_light(&scene).expect("directional light");
        assert!(light.direction.abs_diff_eq(rotation * Vec3::NEG_Z, 0.0001));
    }

    #[test]
    fn scene_camera_uses_projection_and_world_position() {
        let mut scene = Scene::default();
        let id = scene.create_entity("Camera");
        if let Ok(entity) = scene.entity_mut(id) {
            entity.components.insert(
                ComponentKind::Camera,
                Component::Camera(CameraComponent {
                    projection: Projection::Orthographic,
                    ..CameraComponent::default()
                }),
            );
        }
        let camera = scene_camera(&scene).expect("camera");
        assert!(matches!(
            camera.projection,
            CameraProjection::Orthographic { .. }
        ));
        assert_eq!(camera.position, Vec3::ZERO);
    }
}
