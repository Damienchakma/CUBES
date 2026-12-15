use crate::camera::{Camera, CameraProjection};
use glam::Vec3;
use vela_core::EntityId;
use vela_scene::{
    CameraControllerMode, Component, ComponentKind, LightType, MaterialComponent, Projection,
    Scene, WorldEnvironment,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DirectionalLight {
    /// Direction in which sunlight travels, from the light towards the scene.
    pub direction: Vec3,
    pub color: [f32; 3],
    pub intensity: f32,
    pub cast_shadow: bool,
}

/// The most point lights the realtime renderer shades per fragment.
///
/// The showcase rig budget is ten dynamic lights in total (ART_DIRECTION
/// §6.1: one directional key plus hero lanterns), so twelve is a hard cap
/// with headroom, not a target. [`select_point_lights`] picks the twelve
/// nearest to the camera; anything beyond that is not packed or shaded.
pub const MAX_POINT_LIGHTS: usize = 12;

/// One point light, resolved to world space for the renderer.
///
/// `cast_shadow` is carried from the scene component but ignored in v1:
/// point lights cast no shadows (the shadow maps belong to the single
/// directional light). It stays so authored scenes keep their meaning when
/// point shadows arrive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointLight {
    pub entity: EntityId,
    pub position: Vec3,
    pub color: [f32; 3],
    pub intensity: f32,
    pub range: f32,
    pub cast_shadow: bool,
}

/// The attenuation of a point light at `distance` metres, before its colour
/// and intensity are applied by the shader.
///
/// This is the CPU mirror of `point_light_attenuation` in `scene.wgsl`; keep
/// the two in step. A smooth window reaches exactly zero at `range` (so a
/// light never ends in a hard ring), and inside the range the falloff is
/// inverse-square softened below one metre (`1 / (1 + d^2)`), which stays
/// finite at the light itself instead of blowing up.
pub fn point_light_attenuation(distance: f32, range: f32) -> f32 {
    if !distance.is_finite() || distance < 0.0 || !range.is_finite() || range <= 0.0 {
        return 0.0;
    }
    if distance >= range {
        return 0.0;
    }
    let x = (distance / range).clamp(0.0, 1.0);
    let window = 1.0 - x * x * x * x;
    window * window / (1.0 + distance * distance)
}

/// Picks the point lights nearest to `camera_position`, nearest first.
///
/// Distance is compared squared (the same ordering, without the square
/// root), and equal distances break towards the lower entity id so the
/// choice is deterministic for a given scene and camera.
pub fn select_point_lights(lights: &[PointLight], camera_position: Vec3) -> Vec<PointLight> {
    let mut selected = lights.to_vec();
    selected.sort_by(|a, b| {
        let a_distance = a.position.distance_squared(camera_position);
        let b_distance = b.position.distance_squared(camera_position);
        a_distance
            .total_cmp(&b_distance)
            .then_with(|| a.entity.cmp(&b.entity))
    });
    selected.truncate(MAX_POINT_LIGHTS);
    selected
}

#[derive(Clone, Debug)]
pub struct SceneRenderContext {
    pub environment: WorldEnvironment,
    pub directional_light: Option<DirectionalLight>,
    /// Every valid point light in the scene, in entity-id order and without
    /// a cap. The renderer keeps the [`MAX_POINT_LIGHTS`] nearest to the
    /// camera when it packs its uniform buffer, so hosts only collect.
    pub point_lights: Vec<PointLight>,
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
            point_lights: Vec::new(),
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
            point_lights: scene_point_lights(scene),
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

/// Extracts the first real directional light. Point lights are collected
/// separately by [`scene_point_lights`]; spot lights are skipped by both
/// collectors, because `LightComponent` carries no cone-angle fields yet —
/// adding them is a scene-format change, not a renderer detail.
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

/// Collects every point light in the scene, in entity-id order.
///
/// `Scene::entities` is a `BTreeMap`, so iteration is already sorted by id
/// and the collection is deterministic. The cap is applied later, against
/// the camera, by [`select_point_lights`].
pub fn scene_point_lights(scene: &Scene) -> Vec<PointLight> {
    scene
        .entities
        .values()
        .filter_map(|entity| point_light_from_entity(scene, entity.id))
        .collect()
}

/// Builds the point light for one entity, or `None` when the entity is not a
/// usable point light. Hosts cache the ids (as they do for the directional
/// light) so a frame never has to scan the whole scene for lights; the
/// world position is still resolved per call, so a moving light tracks.
///
/// A light is usable when its type is Point and its intensity, range and
/// colour are finite with a positive intensity and range. Spot lights are
/// rejected here (see [`scene_directional_light`]).
pub fn point_light_from_entity(scene: &Scene, id: EntityId) -> Option<PointLight> {
    let entity = scene.entity(id).ok()?;
    let Some(Component::Light(light)) = entity.components.get(&ComponentKind::Light) else {
        return None;
    };
    if light.light_type != LightType::Point {
        return None;
    }
    if !light.intensity.is_finite()
        || light.intensity <= 0.0
        || !light.range.is_finite()
        || light.range <= 0.0
        || light.color.iter().any(|component| !component.is_finite())
    {
        return None;
    }
    let world = scene.world_transform(id).ok()?;
    let (_, _, translation) = world.to_scale_rotation_translation();
    if !translation.is_finite() {
        return None;
    }
    Some(PointLight {
        entity: id,
        position: translation,
        color: light.color,
        intensity: light.intensity,
        range: light.range,
        cast_shadow: light.cast_shadow,
    })
}

/// The wind sway, in world metres, of one mesh instance: its material's
/// `sway` flag first (full strength on any mesh, primitive canopies
/// included), then the legacy asset-filename heuristic for unflagged
/// imported vegetation. Both hosts build their render instances through
/// this so the editor viewport and the runtime sway the same surfaces —
/// the sway reaching the shader is also the mark of a leaf for leaf
/// translucency (`scene.wgsl`).
pub fn wind_from_material(material: &MaterialComponent, asset: Option<&str>) -> f32 {
    crate::wind::vegetation_wind_for(material.sway, asset)
}

/// Whether this material's surface is painted as terrain (rock on steeps,
/// snow near the sheet top) by the scene shader: the material's
/// `terrain_paint` flag, and nothing else. Unlike the wind there is no
/// filename fallback — the flag is the whole signal, so an unflagged
/// legacy terrain keeps its authored colour exactly. Both hosts build
/// their render instances through this so the editor viewport and the
/// runtime paint the same surfaces; the flag reaches the shader in the
/// previously unused `material.z` component of the instance vertex
/// (see `prepare` in `renderer.rs`).
pub fn terrain_paint_from_material(material: &MaterialComponent) -> bool {
    material.terrain_paint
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

    /// Adds one light entity at a world position and returns its id.
    fn add_light(
        scene: &mut Scene,
        name: &str,
        translation: Vec3,
        light: LightComponent,
    ) -> EntityId {
        let id = scene.create_entity(name);
        if let Ok(entity) = scene.entity_mut(id) {
            entity.components.insert(
                ComponentKind::Transform,
                Component::Transform(Transform {
                    translation,
                    ..Transform::default()
                }),
            );
            entity
                .components
                .insert(ComponentKind::Light, Component::Light(light));
        }
        id
    }

    fn point_light(intensity: f32, range: f32) -> LightComponent {
        LightComponent {
            light_type: LightType::Point,
            color: [1.0, 0.62, 0.24],
            intensity,
            range,
            cast_shadow: false,
        }
    }

    #[test]
    fn point_lights_are_collected_with_world_position_and_range() {
        let mut scene = Scene::default();
        let id = add_light(
            &mut scene,
            "Lantern",
            Vec3::new(2.0, 3.0, -4.0),
            point_light(14.0, 12.0),
        );

        let lights = scene_point_lights(&scene);
        assert_eq!(lights.len(), 1);
        let light = lights[0];
        assert_eq!(light.entity, id);
        assert_eq!(light.position, Vec3::new(2.0, 3.0, -4.0));
        assert_eq!(light.color, [1.0, 0.62, 0.24]);
        assert_eq!(light.intensity, 14.0);
        assert_eq!(light.range, 12.0);
        assert!(!light.cast_shadow);
        // And the point light is still not reported as the directional one.
        assert!(scene_directional_light(&scene).is_none());
    }

    #[test]
    fn a_point_light_uses_its_world_position_through_a_parent() {
        let mut scene = Scene::default();
        let parent = scene.create_entity("Rig");
        if let Ok(entity) = scene.entity_mut(parent) {
            entity.components.insert(
                ComponentKind::Transform,
                Component::Transform(Transform {
                    translation: Vec3::new(10.0, 0.0, 0.0),
                    ..Transform::default()
                }),
            );
        }
        let child = scene
            .create_entity_with_parent("Lantern", parent)
            .expect("child entity");
        if let Ok(entity) = scene.entity_mut(child) {
            entity.components.insert(
                ComponentKind::Transform,
                Component::Transform(Transform {
                    translation: Vec3::new(1.0, 2.0, 3.0),
                    ..Transform::default()
                }),
            );
            entity.components.insert(
                ComponentKind::Light,
                Component::Light(point_light(8.0, 10.0)),
            );
        }

        let light = point_light_from_entity(&scene, child).expect("point light");
        assert_eq!(light.position, Vec3::new(11.0, 2.0, 3.0));
    }

    #[test]
    fn spot_lights_are_skipped_by_both_collectors() {
        // LightComponent has no cone-angle fields (components.rs), so a spot
        // must not be shaded as a point or a directional light by guessing.
        let mut scene = Scene::default();
        add_light(
            &mut scene,
            "Spot",
            Vec3::ZERO,
            LightComponent {
                light_type: LightType::Spot,
                ..point_light(5.0, 20.0)
            },
        );
        assert!(scene_point_lights(&scene).is_empty());
        assert!(scene_directional_light(&scene).is_none());
    }

    #[test]
    fn unusable_point_lights_are_skipped() {
        let mut scene = Scene::default();
        for (name, light) in [
            ("ZeroIntensity", point_light(0.0, 12.0)),
            ("NegativeIntensity", point_light(-1.0, 12.0)),
            ("NanIntensity", point_light(f32::NAN, 12.0)),
            ("ZeroRange", point_light(1.0, 0.0)),
            ("NegativeRange", point_light(1.0, -3.0)),
            ("InfiniteRange", point_light(1.0, f32::INFINITY)),
        ] {
            add_light(&mut scene, name, Vec3::ZERO, light);
        }
        assert!(scene_point_lights(&scene).is_empty());
    }

    #[test]
    fn selection_caps_at_the_maximum_and_keeps_the_nearest() {
        let mut scene = Scene::default();
        // Created far-to-near on purpose: collection order is by id, so the
        // selection, not the scene order, must bring the nearest forward.
        let mut ids = Vec::new();
        for index in 0..(MAX_POINT_LIGHTS + 3) {
            let distance = (MAX_POINT_LIGHTS + 3 - index) as f32;
            ids.push(add_light(
                &mut scene,
                "Lamp",
                Vec3::new(distance, 0.0, 0.0),
                point_light(1.0, 30.0),
            ));
        }

        let selected = select_point_lights(&scene_point_lights(&scene), Vec3::ZERO);
        assert_eq!(selected.len(), MAX_POINT_LIGHTS);
        // Distances 1..=12 survive, nearest first; the three farthest go.
        let distances: Vec<f32> = selected.iter().map(|light| light.position.x).collect();
        let expected: Vec<f32> = (1..=MAX_POINT_LIGHTS).map(|value| value as f32).collect();
        assert_eq!(distances, expected);
        assert!(
            !selected
                .iter()
                .any(|light| ids.contains(&light.entity) && light.position.x > 12.0)
        );
    }

    #[test]
    fn selection_breaks_distance_ties_by_entity_id() {
        let mut scene = Scene::default();
        let east = add_light(
            &mut scene,
            "East",
            Vec3::new(1.0, 0.0, 0.0),
            point_light(1.0, 5.0),
        );
        let west = add_light(
            &mut scene,
            "West",
            Vec3::new(-1.0, 0.0, 0.0),
            point_light(1.0, 5.0),
        );
        assert!(east < west);

        let selected = select_point_lights(&scene_point_lights(&scene), Vec3::ZERO);
        let entities: Vec<EntityId> = selected.iter().map(|light| light.entity).collect();
        assert_eq!(entities, [east, west]);
    }

    #[test]
    fn attenuation_is_one_at_the_light_and_zero_at_the_range() {
        assert_eq!(point_light_attenuation(0.0, 12.0), 1.0);
        assert_eq!(point_light_attenuation(12.0, 12.0), 0.0);
        assert_eq!(point_light_attenuation(20.0, 12.0), 0.0);
        // One metre out the softened inverse square is a half, and inside the
        // range the value only ever falls.
        assert!((point_light_attenuation(1.0, 12.0) - 0.5).abs() < 0.01);
        let mut previous = f32::INFINITY;
        for distance in [0.0, 0.5, 1.0, 2.0, 4.0, 6.0, 9.0, 11.0, 11.9] {
            let value = point_light_attenuation(distance, 12.0);
            assert!(value < previous, "attenuation rose at {distance} m");
            assert!(value >= 0.0);
            previous = value;
        }
        // Near the range the window has taken the light almost to zero.
        assert!(point_light_attenuation(11.9, 12.0) < 0.001);
    }

    #[test]
    fn attenuation_rejects_unusable_inputs() {
        assert_eq!(point_light_attenuation(1.0, 0.0), 0.0);
        assert_eq!(point_light_attenuation(1.0, -2.0), 0.0);
        assert_eq!(point_light_attenuation(f32::NAN, 12.0), 0.0);
        assert_eq!(point_light_attenuation(1.0, f32::INFINITY), 0.0);
        assert_eq!(point_light_attenuation(-1.0, 12.0), 0.0);
    }

    #[test]
    fn a_flagged_material_swings_any_mesh_with_full_wind() {
        // The primitive scatter canopy: no asset, flagged material.
        let flagged = MaterialComponent {
            sway: true,
            ..MaterialComponent::default()
        };
        assert_eq!(wind_from_material(&flagged, None), 0.35);
        // The flag wins over a non-vegetation filename too.
        assert_eq!(
            wind_from_material(&flagged, Some("assets/models/rock1.glb")),
            0.35
        );
    }

    #[test]
    fn an_unflagged_material_keeps_the_filename_heuristic() {
        let plain = MaterialComponent::default();
        assert!(!plain.sway);
        assert_eq!(wind_from_material(&plain, None), 0.0);
        assert_eq!(
            wind_from_material(&plain, Some("assets/models/tree_tall_4.glb")),
            0.35
        );
        assert_eq!(
            wind_from_material(&plain, Some("assets/models/grass.glb")),
            0.09
        );
        assert_eq!(
            wind_from_material(&plain, Some("assets/models/rock1.glb")),
            0.0
        );
    }

    #[test]
    fn terrain_paint_reaches_the_instance_only_when_flagged() {
        // The flag is the whole signal: flagged paints, the default (and
        // every legacy material) keeps its authored colour untouched.
        let flagged = MaterialComponent {
            terrain_paint: true,
            ..MaterialComponent::default()
        };
        assert!(terrain_paint_from_material(&flagged));
        let plain = MaterialComponent::default();
        assert!(!plain.terrain_paint);
        assert!(!terrain_paint_from_material(&plain));
    }

    #[test]
    fn scene_context_carries_the_point_lights_of_the_scene() {
        let mut scene = Scene::default();
        add_light(&mut scene, "Sun", Vec3::ZERO, LightComponent::default());
        add_light(
            &mut scene,
            "Lantern",
            Vec3::new(0.0, 2.5, 0.0),
            point_light(14.0, 12.0),
        );

        let context = SceneRenderContext::from_scene(&scene, false);
        assert!(context.directional_light.is_some());
        assert_eq!(context.point_lights.len(), 1);
        assert_eq!(context.point_lights[0].range, 12.0);
    }
}
