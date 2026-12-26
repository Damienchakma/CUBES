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
/// with headroom, not a target. [`select_dynamic_lights`] picks the twelve
/// nearest dynamic lights (points and spots together) to the camera;
/// anything beyond that is not packed or shaded. This constant is the
/// point array's capacity in the `Globals` block.
pub const MAX_POINT_LIGHTS: usize = 12;

/// The most spot lights the realtime renderer shades per fragment: the
/// spot array's capacity in the `Globals` block. It equals the combined
/// dynamic budget because every selected dynamic light may be a spot;
/// [`select_dynamic_lights`] is what enforces the shared twelve.
pub const MAX_SPOT_LIGHTS: usize = 12;

/// The combined point-plus-spot budget shaded per fragment. Points and
/// spots draw from one pool of twelve nearest-to-camera lights, so adding
/// a spot can evict the farthest point (and vice versa) — one budget to
/// reason about, and one shader loop bound, rather than two caps that
/// silently sum to twenty-four fragment lights. The point-only path is
/// unchanged by this: with no spots selected, the twelve nearest points
/// pack exactly as before.
pub const MAX_DYNAMIC_LIGHTS: usize = 12;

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

/// One spot light, resolved to world space for the renderer.
///
/// `direction` is the entity's world forward, unit length: the world
/// rotation applied to `Vec3::NEG_Z`, the same convention
/// [`camera_from_entity`] (look direction) and
/// [`directional_light_from_entity`] (travel direction) already use in
/// this codebase. `spot_inner_cos`/`spot_outer_cos` are the validated
/// pair from `LightComponent::validated_spot_cosines`, so inner >= outer
/// always. `cast_shadow` is carried but ignored in v1, as for points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpotLight {
    pub entity: EntityId,
    pub position: Vec3,
    pub direction: Vec3,
    pub color: [f32; 3],
    pub intensity: f32,
    pub range: f32,
    pub spot_inner_cos: f32,
    pub spot_outer_cos: f32,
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

/// The spot cone factor for a fragment whose direction from the light
/// makes cosine `cos_theta` with the spot direction: 1 inside the inner
/// cone, 0 outside the outer cone, smoothstep penumbra between. The CPU
/// mirror of `spot_cone_factor` in `scene.wgsl`; keep the two in step
/// (the snapshot's copy in `vela-scene` must match too). Equal cosines
/// are a hard edge (`cos_theta >= inner`) because WGSL `smoothstep` is
/// undefined for equal or reversed edges; a reversed pair swaps first.
/// A non-finite `cos_theta` contributes nothing.
pub fn spot_cone_factor(cos_theta: f32, inner_cos: f32, outer_cos: f32) -> f32 {
    if !cos_theta.is_finite() {
        return 0.0;
    }
    let clean = |value: f32, fallback: f32| {
        if value.is_finite() {
            value.clamp(-1.0, 1.0)
        } else {
            fallback
        }
    };
    let mut inner = clean(inner_cos, vela_scene::SPOT_INNER_COS_DEFAULT);
    let mut outer = clean(outer_cos, vela_scene::SPOT_OUTER_COS_DEFAULT);
    if inner < outer {
        std::mem::swap(&mut inner, &mut outer);
    }
    if inner <= outer {
        return if cos_theta >= inner { 1.0 } else { 0.0 };
    }
    let t = ((cos_theta - outer) / (inner - outer)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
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

/// Picks the dynamic lights nearest to `camera_position` under the one
/// combined [`MAX_DYNAMIC_LIGHTS`] budget, across points and spots alike.
///
/// The candidate pool is merged first, ordered by distance squared with
/// ties broken towards the lower entity id (the same deterministic rule
/// [`select_point_lights`] uses; an entity carries only one light, so ids
/// never collide across kinds), truncated to twelve, then split back into
/// points and spots — each split keeping nearest-first order. With no
/// spots in the scene this selects exactly what [`select_point_lights`]
/// did, which is what keeps the point-only path bit-identical.
pub fn select_dynamic_lights(
    points: &[PointLight],
    spots: &[SpotLight],
    camera_position: Vec3,
) -> (Vec<PointLight>, Vec<SpotLight>) {
    enum Dynamic {
        Point(PointLight),
        Spot(SpotLight),
    }
    let mut merged: Vec<(f32, EntityId, Dynamic)> = Vec::with_capacity(points.len() + spots.len());
    for light in points {
        let distance = light.position.distance_squared(camera_position);
        merged.push((distance, light.entity, Dynamic::Point(*light)));
    }
    for light in spots {
        let distance = light.position.distance_squared(camera_position);
        merged.push((distance, light.entity, Dynamic::Spot(*light)));
    }
    merged.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    merged.truncate(MAX_DYNAMIC_LIGHTS);
    let mut selected_points = Vec::new();
    let mut selected_spots = Vec::new();
    for (_, _, light) in merged {
        match light {
            Dynamic::Point(light) => selected_points.push(light),
            Dynamic::Spot(light) => selected_spots.push(light),
        }
    }
    (selected_points, selected_spots)
}

#[derive(Clone, Debug)]
pub struct SceneRenderContext {
    pub environment: WorldEnvironment,
    pub directional_light: Option<DirectionalLight>,
    /// Every valid point light in the scene, in entity-id order and without
    /// a cap. The renderer keeps the nearest lights to the camera (under
    /// the combined [`MAX_DYNAMIC_LIGHTS`] budget with the spots) when it
    /// packs its uniform buffer, so hosts only collect.
    pub point_lights: Vec<PointLight>,
    /// Every valid spot light in the scene, in entity-id order and without
    /// a cap, resolved exactly like [`SceneRenderContext::point_lights`].
    pub spot_lights: Vec<SpotLight>,
    pub show_grid: bool,
    /// Renderer-wide shadow switch. Individual lights still choose whether they cast shadows.
    pub shadows_enabled: bool,
    /// Legacy scenes keep their original display-space clear colour without sky transforms.
    pub legacy_background: bool,
    /// The ambient occlusion that darkens the sky light where the sky is hidden.
    pub ambient_occlusion: crate::ao::AoSettings,
    /// Maximum camera distance of instances inside an `Instances` batch, in
    /// world metres. `0` (the default) draws every instance (full fidelity);
    /// a positive value bounds the per-frame instance workload of massive
    /// scatter scenes without changing the scene data.
    pub instance_distance: f32,
}

impl Default for SceneRenderContext {
    fn default() -> Self {
        Self {
            environment: WorldEnvironment::default(),
            directional_light: None,
            point_lights: Vec::new(),
            spot_lights: Vec::new(),
            show_grid: false,
            shadows_enabled: true,
            legacy_background: false,
            ambient_occlusion: crate::ao::AoSettings::default(),
            instance_distance: 0.0,
        }
    }
}

impl SceneRenderContext {
    pub fn from_scene(scene: &Scene, show_grid: bool) -> Self {
        Self {
            environment: scene.effective_environment(),
            directional_light: scene_directional_light(scene),
            point_lights: scene_point_lights(scene),
            spot_lights: scene_spot_lights(scene),
            show_grid,
            shadows_enabled: true,
            legacy_background: scene.environment.is_none(),
            ambient_occlusion: crate::ao::AoSettings::default(),
            instance_distance: 0.0,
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

/// Extracts the first real directional light. Point and spot lights are
/// collected separately by [`scene_point_lights`] / [`scene_spot_lights`].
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
/// rejected here (see [`spot_light_from_entity`]).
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

/// Collects every spot light in the scene, in entity-id order. Uncapped,
/// like [`scene_point_lights`]; the combined cap is applied against the
/// camera by [`select_dynamic_lights`].
pub fn scene_spot_lights(scene: &Scene) -> Vec<SpotLight> {
    scene
        .entities
        .values()
        .filter_map(|entity| spot_light_from_entity(scene, entity.id))
        .collect()
}

/// Builds the spot light for one entity, or `None` when the entity is not
/// a usable spot light. Mirrors [`point_light_from_entity`]'s validity —
/// type Spot, finite positive intensity and range, finite colour, finite
/// world position — plus a usable direction: the entity's world forward,
/// which in this codebase is the world rotation applied to `Vec3::NEG_Z`
/// (the camera look direction in [`camera_from_entity`], the directional
/// travel direction in [`directional_light_from_entity`]). The direction
/// is normalised (a unit cone axis for the shader's dot product) and a
/// zero/non-finite result rejects the light. The cone cosines never
/// reject: they come from `LightComponent::validated_spot_cosines`, so a
/// non-finite or swapped authored pair shades with defaults/swapped.
pub fn spot_light_from_entity(scene: &Scene, id: EntityId) -> Option<SpotLight> {
    let entity = scene.entity(id).ok()?;
    let Some(Component::Light(light)) = entity.components.get(&ComponentKind::Light) else {
        return None;
    };
    if light.light_type != LightType::Spot {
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
    let (_, rotation, translation) = world.to_scale_rotation_translation();
    let direction = (rotation * Vec3::NEG_Z).normalize_or_zero();
    if direction == Vec3::ZERO || !direction.is_finite() || !translation.is_finite() {
        return None;
    }
    let (spot_inner_cos, spot_outer_cos) = light.validated_spot_cosines();
    Some(SpotLight {
        entity: id,
        position: translation,
        direction,
        color: light.color,
        intensity: light.intensity,
        range: light.range,
        spot_inner_cos,
        spot_outer_cos,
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
            ..LightComponent::default()
        }
    }

    fn spot_light(intensity: f32, range: f32) -> LightComponent {
        LightComponent {
            light_type: LightType::Spot,
            ..point_light(intensity, range)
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
    fn spot_lights_are_collected_with_world_forward_and_cone() {
        // A spot is neither a point nor the directional light, but its own
        // collector resolves it: world position, world forward (rotation
        // applied to -Z, the camera/directional convention), and the
        // validated cone cosines.
        let mut scene = Scene::default();
        let id = scene.create_entity("Spot");
        let rotation = glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        if let Ok(entity) = scene.entity_mut(id) {
            entity.components.insert(
                ComponentKind::Transform,
                Component::Transform(Transform {
                    translation: Vec3::new(1.0, 2.0, 3.0),
                    rotation,
                    ..Transform::default()
                }),
            );
            entity.components.insert(
                ComponentKind::Light,
                Component::Light(LightComponent {
                    spot_inner_cos: 0.85,
                    spot_outer_cos: 0.5,
                    ..spot_light(5.0, 20.0)
                }),
            );
        }
        assert!(scene_point_lights(&scene).is_empty());
        assert!(scene_directional_light(&scene).is_none());

        let spots = scene_spot_lights(&scene);
        assert_eq!(spots.len(), 1);
        let spot = spots[0];
        assert_eq!(spot.entity, id);
        assert_eq!(spot.position, Vec3::new(1.0, 2.0, 3.0));
        assert!(spot.direction.abs_diff_eq(rotation * Vec3::NEG_Z, 0.0001));
        assert!((spot.direction.length() - 1.0).abs() < 0.0001);
        assert_eq!(spot.spot_inner_cos, 0.85);
        assert_eq!(spot.spot_outer_cos, 0.5);
        assert_eq!(spot.intensity, 5.0);
        assert_eq!(spot.range, 20.0);
    }

    #[test]
    fn unusable_spot_lights_are_skipped_and_bad_cosines_validated() {
        let mut scene = Scene::default();
        for (name, light) in [
            ("ZeroIntensity", spot_light(0.0, 12.0)),
            ("NanRange", spot_light(1.0, f32::NAN)),
            ("InfiniteIntensity", spot_light(f32::INFINITY, 12.0)),
            (
                "NanColor",
                LightComponent {
                    color: [f32::NAN, 0.0, 0.0],
                    ..spot_light(1.0, 12.0)
                },
            ),
        ] {
            add_light(&mut scene, name, Vec3::ZERO, light);
        }
        assert!(scene_spot_lights(&scene).is_empty());

        // A non-finite cosine never rejects the light: it falls back to the
        // field default, exactly as the schema validation specifies.
        add_light(
            &mut scene,
            "NanCone",
            Vec3::ZERO,
            LightComponent {
                spot_inner_cos: f32::NAN,
                ..spot_light(1.0, 12.0)
            },
        );
        let spots = scene_spot_lights(&scene);
        assert_eq!(spots.len(), 1);
        assert_eq!(spots[0].spot_inner_cos, vela_scene::SPOT_INNER_COS_DEFAULT);
    }

    #[test]
    fn dynamic_selection_shares_the_twelve_light_budget_across_kinds() {
        let mut scene = Scene::default();
        // Eight points and eight spots interleaved by distance: points at
        // even distances 2..=16, spots at odd distances 1..=15. The twelve
        // nearest overall are distances 1..=12 (6 spots + 6 points); the
        // four farthest, of both kinds, go.
        for distance in 1..=8 {
            add_light(
                &mut scene,
                "Spot",
                Vec3::new((2 * distance - 1) as f32, 0.0, 0.0),
                spot_light(1.0, 30.0),
            );
            add_light(
                &mut scene,
                "Point",
                Vec3::new((2 * distance) as f32, 0.0, 0.0),
                point_light(1.0, 30.0),
            );
        }
        let (points, spots) = select_dynamic_lights(
            &scene_point_lights(&scene),
            &scene_spot_lights(&scene),
            Vec3::ZERO,
        );
        assert_eq!(points.len() + spots.len(), MAX_DYNAMIC_LIGHTS);
        assert_eq!(points.len(), 6);
        assert_eq!(spots.len(), 6);
        assert!(points.iter().all(|light| light.position.x <= 12.0));
        assert!(spots.iter().all(|light| light.position.x <= 12.0));
        // Nearest first within each split.
        assert_eq!(spots[0].position.x, 1.0);
        assert_eq!(points[0].position.x, 2.0);
    }

    #[test]
    fn dynamic_selection_breaks_ties_by_entity_across_kinds() {
        let mut scene = Scene::default();
        // Thirteen lights at the same distance, alternating kinds; the
        // highest entity id loses the combined-budget tie-break regardless
        // of kind.
        let mut last = None;
        for index in 0..13 {
            let light = if index % 2 == 0 {
                spot_light(1.0, 30.0)
            } else {
                point_light(1.0, 30.0)
            };
            last = Some(add_light(
                &mut scene,
                "Lamp",
                Vec3::new(1.0, 0.0, 0.0),
                light,
            ));
        }
        let (points, spots) = select_dynamic_lights(
            &scene_point_lights(&scene),
            &scene_spot_lights(&scene),
            Vec3::ZERO,
        );
        assert_eq!(points.len() + spots.len(), MAX_DYNAMIC_LIGHTS);
        assert!(!points.iter().any(|light| Some(light.entity) == last));
        assert!(!spots.iter().any(|light| Some(light.entity) == last));
    }

    #[test]
    fn spot_cone_factor_is_one_at_centre_half_in_the_band_and_zero_outside() {
        let inner = vela_scene::SPOT_INNER_COS_DEFAULT;
        let outer = vela_scene::SPOT_OUTER_COS_DEFAULT;
        assert_eq!(spot_cone_factor(1.0, inner, outer), 1.0);
        assert_eq!(spot_cone_factor(inner, inner, outer), 1.0);
        assert_eq!(spot_cone_factor(outer, inner, outer), 0.0);
        assert_eq!(spot_cone_factor(-1.0, inner, outer), 0.0);
        let midway = (inner + outer) * 0.5;
        assert!((spot_cone_factor(midway, inner, outer) - 0.5).abs() < 1e-6);
        // Hard edge for equal cosines; reversed pairs swap (WGSL smoothstep
        // is undefined for equal/reversed edges, hence the guards).
        assert_eq!(spot_cone_factor(0.8, 0.8, 0.8), 1.0);
        assert_eq!(spot_cone_factor(0.79, 0.8, 0.8), 0.0);
        assert_eq!(spot_cone_factor(1.0, outer, inner), 1.0);
        assert_eq!(spot_cone_factor(f32::NAN, inner, outer), 0.0);
        // Monotone non-increasing as the fragment leaves the cone axis.
        let mut previous = f32::INFINITY;
        for cos_theta in [1.0, 0.95, 0.9, 0.85, 0.8, 0.75, 0.5, 0.0] {
            let value = spot_cone_factor(cos_theta, inner, outer);
            assert!(value <= previous, "cone factor rose at cos {cos_theta}");
            previous = value;
        }
    }

    #[test]
    fn a_spot_light_reaches_the_packed_shader_data() {
        // The whole data path: entity -> SpotLight -> selection -> packed
        // globals. If the cone is invisible on screen, this says whether the
        // light even arrived.
        let mut scene = Scene::default();
        let id = scene.create_entity("Spot");
        scene
            .add_component(
                id,
                vela_scene::Component::Transform(vela_scene::Transform {
                    translation: glam::Vec3::new(0.0, 5.0, 0.0),
                    rotation: glam::Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2),
                    ..Default::default()
                }),
            )
            .unwrap();
        scene
            .add_component(
                id,
                vela_scene::Component::Light(vela_scene::LightComponent {
                    light_type: vela_scene::LightType::Spot,
                    intensity: 10.0,
                    range: 20.0,
                    ..Default::default()
                }),
            )
            .unwrap();
        let light = spot_light_from_entity(&scene, id).expect("the spot resolves");
        assert!(
            light.direction.y < -0.99,
            "it points down: {:?}",
            light.direction
        );
        let (selected_points, selected_spots) =
            select_dynamic_lights(&[], std::slice::from_ref(&light), Vec3::ZERO);
        assert_eq!(selected_points.len(), 0);
        assert_eq!(selected_spots.len(), 1);
        // The packing itself is tested in renderer.rs; here the light has
        // provably reached the selection with its world data.
        assert_eq!(selected_spots[0].position, glam::Vec3::new(0.0, 5.0, 0.0));
        assert_eq!(selected_spots[0].range, 20.0);
        assert!(selected_spots[0].spot_inner_cos > selected_spots[0].spot_outer_cos);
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
        add_light(
            &mut scene,
            "Spot",
            Vec3::new(0.0, 2.5, 0.0),
            spot_light(14.0, 12.0),
        );

        let context = SceneRenderContext::from_scene(&scene, false);
        assert!(context.directional_light.is_some());
        assert_eq!(context.point_lights.len(), 1);
        assert_eq!(context.point_lights[0].range, 12.0);
        assert_eq!(context.spot_lights.len(), 1);
        assert_eq!(context.spot_lights[0].direction, Vec3::NEG_Z);
    }
}
