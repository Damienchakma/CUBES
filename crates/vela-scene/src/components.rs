use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use vela_core::EntityId;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ComponentKind {
    Transform,
    Mesh,
    Material,
    Camera,
    Light,
    Physics,
    Script,
    AudioSource,
    WaterVolume,
    Animation,
    Particles,
    Terrain,
    SkeletalAnimation,
    UiElement,
    Joint,
    Spline,
    MorphWeights,
    Instances,
    Ragdoll,
}

impl ComponentKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Transform => "Transform",
            Self::Mesh => "Mesh",
            Self::Material => "Material",
            Self::Camera => "Camera",
            Self::Light => "Light",
            Self::Physics => "Physics",
            Self::Script => "Script",
            Self::AudioSource => "AudioSource",
            Self::WaterVolume => "WaterVolume",
            Self::Animation => "Animation",
            Self::Particles => "Particles",
            Self::Terrain => "Terrain",
            Self::SkeletalAnimation => "SkeletalAnimation",
            Self::UiElement => "UiElement",
            Self::Joint => "Joint",
            Self::Spline => "Spline",
            Self::MorphWeights => "MorphWeights",
            Self::Instances => "Instances",
            Self::Ragdoll => "Ragdoll",
        }
    }
}

impl FromStr for ComponentKind {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "Transform" => Ok(Self::Transform),
            "Mesh" => Ok(Self::Mesh),
            "Material" => Ok(Self::Material),
            "Camera" => Ok(Self::Camera),
            "Light" => Ok(Self::Light),
            "Physics" => Ok(Self::Physics),
            "Script" => Ok(Self::Script),
            "AudioSource" => Ok(Self::AudioSource),
            "WaterVolume" => Ok(Self::WaterVolume),
            "Animation" => Ok(Self::Animation),
            "Particles" => Ok(Self::Particles),
            "Terrain" => Ok(Self::Terrain),
            "SkeletalAnimation" => Ok(Self::SkeletalAnimation),
            "UiElement" => Ok(Self::UiElement),
            "Joint" => Ok(Self::Joint),
            "Spline" => Ok(Self::Spline),
            "MorphWeights" => Ok(Self::MorphWeights),
            "Instances" => Ok(Self::Instances),
            "Ragdoll" => Ok(Self::Ragdoll),
            _ => Err(format!("unknown component type: {value}")),
        }
    }
}

// Material carries PBR maps for the forest environment; boxing it would break the serialized
// scene format and every component matcher, so the size trade-off is intentional.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "properties", rename_all = "camelCase")]
pub enum Component {
    Transform(Transform),
    Mesh(MeshComponent),
    Material(MaterialComponent),
    Camera(CameraComponent),
    Light(LightComponent),
    Physics(PhysicsComponent),
    Script(ScriptComponent),
    AudioSource(AudioSourceComponent),
    WaterVolume(WaterVolumeComponent),
    Animation(crate::animation::AnimationComponent),
    Particles(ParticleEmitterComponent),
    Terrain(TerrainComponent),
    SkeletalAnimation(crate::skeleton::SkeletalAnimationComponent),
    UiElement(crate::ui::UiElementComponent),
    Joint(JointComponent),
    Spline(crate::spline::SplineComponent),
    MorphWeights(MorphWeightsComponent),
    Instances(InstancesComponent),
    Ragdoll(RagdollComponent),
}

impl Component {
    pub fn kind(&self) -> ComponentKind {
        match self {
            Self::Transform(_) => ComponentKind::Transform,
            Self::Mesh(_) => ComponentKind::Mesh,
            Self::Material(_) => ComponentKind::Material,
            Self::Camera(_) => ComponentKind::Camera,
            Self::Light(_) => ComponentKind::Light,
            Self::Physics(_) => ComponentKind::Physics,
            Self::Script(_) => ComponentKind::Script,
            Self::AudioSource(_) => ComponentKind::AudioSource,
            Self::WaterVolume(_) => ComponentKind::WaterVolume,
            Self::Animation(_) => ComponentKind::Animation,
            Self::Particles(_) => ComponentKind::Particles,
            Self::Terrain(_) => ComponentKind::Terrain,
            Self::SkeletalAnimation(_) => ComponentKind::SkeletalAnimation,
            Self::UiElement(_) => ComponentKind::UiElement,
            Self::Joint(_) => ComponentKind::Joint,
            Self::Spline(_) => ComponentKind::Spline,
            Self::MorphWeights(_) => ComponentKind::MorphWeights,
            Self::Instances(_) => ComponentKind::Instances,
            Self::Ragdoll(_) => ComponentKind::Ragdoll,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

impl Transform {
    pub fn local_matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
}

fn default_true() -> bool {
    true
}

fn default_alpha_threshold() -> f32 {
    0.35
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshComponent {
    pub asset: Option<String>,
    pub primitive: PrimitiveKind,
    pub visible: bool,
    #[serde(default = "default_true")]
    pub cast_shadow: bool,
    /// Terrain generation seed; `None` is the canonical island. Only read
    /// when `primitive` is `Terrain`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terrain_seed: Option<u64>,
    /// Terrain grid resolution (cells per edge); `None` is the canonical 48.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terrain_resolution: Option<u32>,
    /// Whether the generated terrain falls to its rim like an island;
    /// `None` is the canonical island shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terrain_island: Option<bool>,
    /// Sculpted height deltas in metres, one per generated vertex
    /// (`(resolution + 1)^2`, row-major) added to the generated heights.
    /// Empty means untouched. Stored so sculpting survives saving without
    /// baking the whole mesh into the scene file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terrain_deltas: Vec<f32>,
}

impl Default for MeshComponent {
    fn default() -> Self {
        Self {
            asset: None,
            primitive: PrimitiveKind::default(),
            visible: true,
            cast_shadow: true,
            terrain_seed: None,
            terrain_resolution: None,
            terrain_island: None,
            terrain_deltas: Vec::new(),
        }
    }
}

impl MeshComponent {
    /// The generation parameters for a `Terrain` primitive, with the
    /// canonical island filling in whatever the scene did not specify.
    /// The sheet is two metres across in local space; the entity transform
    /// scales it to landscape size, so height travels through the scale.
    pub fn terrain_params(&self) -> crate::terrain::TerrainParams {
        crate::terrain::TerrainParams {
            seed: self.terrain_seed.unwrap_or(1337),
            resolution: self.terrain_resolution.unwrap_or(48),
            size_m: 2.0,
            mountain_height_m: 0.42,
            island: self.terrain_island.unwrap_or(true),
        }
        .validated()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PrimitiveKind {
    #[default]
    Cube,
    Sphere,
    Plane,
    Cylinder,
    /// A generated island/peaked terrain sheet (see `terrain.rs`). The
    /// canonical shape is deterministic; an entity's transform scales it.
    Terrain,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialComponent {
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
    #[serde(default)]
    pub base_color_texture: Option<String>,
    /// Tangent-space normal map (linear data texture).
    #[serde(default)]
    pub normal_texture: Option<String>,
    /// Packed occlusion (R), roughness (G), metallic (B) map (linear).
    #[serde(default)]
    pub metallic_roughness_texture: Option<String>,
    /// Ambient occlusion map (linear).
    #[serde(default)]
    pub occlusion_texture: Option<String>,
    /// Emissive colour map (sRGB).
    #[serde(default)]
    pub emissive_texture: Option<String>,
    #[serde(default)]
    pub emissive_factor: [f32; 3],
    /// Render as animated water with Fresnel reflections and depth-based colour.
    #[serde(default)]
    pub water: bool,
    /// Discard fragments with low alpha — used by foliage billboards and grass cards.
    #[serde(default)]
    pub alpha_cutout: bool,
    /// Alpha discard threshold used when `alpha_cutout` is enabled.
    #[serde(default = "default_alpha_threshold")]
    pub alpha_threshold: f32,
    /// Sway in the wind with full vegetation strength, regardless of the
    /// mesh asset (or lack of one — primitive scatter canopies included).
    /// A swaying surface is also what the scene shader treats as a leaf, so
    /// sunlight passes through it (leaf translucency is gated on the wind
    /// reaching the shader). `false` (the default, and every legacy scene
    /// saved before this field existed) keeps the asset-filename heuristic
    /// for imported vegetation and no wind at all for primitives.
    ///
    /// Named `sway` rather than `wind_sway` to sit with the other one-word
    /// mode flags on this component (`water` above, `alpha_cutout`); the
    /// amount in metres still lives on the render instance, not here.
    #[serde(default)]
    pub sway: bool,
    /// A two-sided surface (glTF `doubleSided`): thin sheets like leaves and
    /// needles are lit from whichever side the light is on, instead of being
    /// flipped toward the camera. The CPU tracer honours it; the realtime
    /// opaque pipeline still culls back faces.
    #[serde(default)]
    pub two_sided: bool,
    /// Paint this surface as terrain in the realtime scene shader: rock on
    /// steep slopes and snow near the top of the sheet, blended over the
    /// authored base colour by smoothstep bands that mirror the offline
    /// renderer's height/slope albedo (`offline.rs` `terrain_albedo`).
    /// `false` (the default, and every legacy scene saved before this field
    /// existed) leaves the surface exactly as authored — the flag is opt-in
    /// per material, so a terrain sheet and a house wall can share the mesh
    /// path without either inheriting the other's shading. The rock/snow
    /// tints are fixed multipliers of the authored colour (see
    /// `terrain_paint_color` in `vela-renderer`), so a dark night-grade
    /// palette stays dark under the paint instead of being replaced by the
    /// offline path's absolute grass/rock/snow colours.
    #[serde(default)]
    pub terrain_paint: bool,
    /// Terrain splatmap: R=layer1, G=layer2, B=layer3, implicit layer0 = 1 - sum.
    #[serde(default)]
    pub splat_texture: Option<String>,
    #[serde(default)]
    pub layer1_texture: Option<String>,
    #[serde(default)]
    pub layer2_texture: Option<String>,
    #[serde(default)]
    pub layer3_texture: Option<String>,
}

impl Default for MaterialComponent {
    fn default() -> Self {
        Self {
            base_color: [0.72, 0.76, 0.82, 1.0],
            metallic: 0.0,
            roughness: 0.65,
            emissive: [0.0; 3],
            base_color_texture: None,
            normal_texture: None,
            metallic_roughness_texture: None,
            occlusion_texture: None,
            emissive_texture: None,
            emissive_factor: [0.0; 3],
            water: false,
            alpha_cutout: false,
            alpha_threshold: default_alpha_threshold(),
            sway: false,
            two_sided: false,
            terrain_paint: false,
            splat_texture: None,
            layer1_texture: None,
            layer2_texture: None,
            layer3_texture: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaterVolumeComponent {
    /// Centre of the water body on the x/z plane, in world metres.
    pub center: [f32; 2],
    /// Radius of the water body on the x/z plane, in metres.
    pub radius: f32,
    /// Height of the water surface, in world metres.
    pub level: f32,
}

impl Default for WaterVolumeComponent {
    fn default() -> Self {
        Self {
            center: [0.0, 0.0],
            radius: 10.0,
            level: 0.0,
        }
    }
}

impl WaterVolumeComponent {
    /// Whether a world position is inside the water body.
    pub fn contains(&self, x: f32, z: f32) -> bool {
        let dx = x - self.center[0];
        let dz = z - self.center[1];
        dx * dx + dz * dz <= self.radius * self.radius
    }

    /// The depth of the water at a world position, in metres.
    ///
    /// The bottom of the water is the terrain, so the caller supplies the ground
    /// height. Outside the water body the depth is zero.
    pub fn depth_at(&self, x: f32, z: f32, ground_height: f32) -> f32 {
        if !self.contains(x, z) {
            return 0.0;
        }
        (self.level - ground_height).max(0.0)
    }
}

/// A chunked terrain in the scene: the region files are addressed through
/// the project `vela://` scheme and loaded into
/// [`TerrainStorage`](crate::TerrainStorage).
///
/// Unlike the legacy `Terrain` primitive (a 2 m local sheet the entity
/// transform scales), region vertices are already in world metres: the
/// storage carries its own vertex spacing, height scale and vertical offset
/// in `terrain-meta.json`, so the entity transform is not applied to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerrainComponent {
    /// Directory holding the region files and `terrain-meta.json`,
    /// e.g. `vela://assets/terrain/emerald`. One region is one
    /// `{x}_{z}.velaterrain` file inside it.
    pub source: String,
    #[serde(default = "default_true")]
    pub visible: bool,
    #[serde(default = "default_true")]
    pub cast_shadow: bool,
}

impl Default for TerrainComponent {
    fn default() -> Self {
        Self {
            source: "vela://assets/terrain".to_owned(),
            visible: true,
            cast_shadow: true,
        }
    }
}

/// What a [`JointComponent`] allows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JointType {
    /// The anchors stay together and the bodies turn freely.
    #[default]
    Ball,
    /// The anchors stay together and the bodies only turn about `axis`.
    Hinge,
    /// The anchors are pulled together by a spring.
    Spring,
    /// The anchors keep a fixed distance.
    Distance,
}

/// A physical joint between this entity's body and another entity's body.
///
/// Both entities need a `Physics` component; the joint is built when the
/// physics world binds the scene. Anchors are in each body's local space, so
/// a door's pivot is the hinge point rather than either body's centre.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct JointComponent {
    /// The other body entity.
    pub target: EntityId,
    pub joint_type: JointType,
    /// The hinge axis, in this entity's local space.
    pub axis: [f32; 3],
    /// Spring closing speed per metre of error (1/s).
    pub stiffness: f32,
    /// Spring damping, 0..1.
    pub damping: f32,
    /// The fixed length of a distance joint, in metres.
    pub length: f32,
    /// The anchor on this body, in its local space.
    pub anchor: [f32; 3],
    /// The anchor on the target body, in its local space.
    pub target_anchor: [f32; 3],
}

impl Default for JointComponent {
    fn default() -> Self {
        Self {
            target: EntityId(0),
            joint_type: JointType::Ball,
            axis: [0.0, 1.0, 0.0],
            stiffness: 8.0,
            damping: 0.5,
            length: 1.0,
            anchor: [0.0; 3],
            target_anchor: [0.0; 3],
        }
    }
}

/// Simulation mode of an articulated [`RagdollComponent`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RagdollComponentMode {
    Off,
    Passive,
    #[default]
    Active,
}

/// An articulated XPBD ragdoll spawned at this entity's world XZ position.
///
/// The runtime constructs a [`vela_physics::ArticulatedRagdoll`] humanoid on
/// load/scene-switch, steps it each fixed physics frame, and renders each bone
/// capsule in its live simulated pose.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RagdollComponent {
    pub mode: RagdollComponentMode,
    /// Standing humanoid height in metres.
    pub height: f32,
    /// World Y height of the supporting floor plane.
    pub ground_y: f32,
    /// RGBA tint used when rendering the ragdoll's bone capsules.
    pub color: [f32; 4],
    /// Optional one-shot world-space impulse applied to the chest bone (N·s).
    pub initial_impulse: [f32; 3],
    /// Seconds to wait before applying `initial_impulse`.
    pub initial_impulse_delay: f32,
}

impl Default for RagdollComponent {
    fn default() -> Self {
        Self {
            mode: RagdollComponentMode::Active,
            height: 1.8,
            ground_y: 0.0,
            color: [0.35, 0.72, 0.52, 1.0],
            initial_impulse: [0.0, 0.0, 0.0],
            initial_impulse_delay: 0.35,
        }
    }
}

/// A batch of static instances of the same mesh, loaded from a binary sidecar.
///
/// Scenes authored by external tools (a Blender scene with geometry nodes
/// scattering thousands of trees) carry one entity per unique prototype plus
/// this component pointing at the `.veinst` file with the instance transforms.
/// The renderer expands the batch at draw time with per-instance frustum
/// culling; the scene file stays small and the instances can number in the
/// millions without any per-entity cost.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstancesComponent {
    /// Project-relative path of the sidecar (`.veinst`).
    pub source: String,
}

/// The blend-shape weights of an entity's mesh: one weight per morph target
/// in the asset's order. An empty list means "the asset's default weights".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MorphWeightsComponent {
    pub weights: Vec<f32>,
}

impl MorphWeightsComponent {
    /// The weight of one target, or zero when the list is shorter.
    pub fn weight(&self, target: usize) -> f32 {
        self.weights
            .get(target)
            .copied()
            .filter(|weight| weight.is_finite())
            .unwrap_or(0.0)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraComponent {
    pub projection: Projection,
    pub vertical_fov_degrees: f32,
    pub near: f32,
    pub far: f32,
    pub clear_color: [f32; 4],
    /// Runtime movement behavior. Legacy camera components remain fixed cameras.
    #[serde(default)]
    pub controller: CameraControllerMode,
}

impl Default for CameraComponent {
    fn default() -> Self {
        Self {
            projection: Projection::Perspective,
            vertical_fov_degrees: 60.0,
            near: 0.05,
            far: 500.0,
            clear_color: [0.035, 0.047, 0.065, 1.0],
            controller: CameraControllerMode::Fixed,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CameraControllerMode {
    #[default]
    Fixed,
    FirstPerson,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Projection {
    #[default]
    Perspective,
    Orthographic,
}

/// Cosine of the spot inner cone half-angle (25 degrees) a legacy light
/// component gets when the field is absent from the scene file.
pub const SPOT_INNER_COS_DEFAULT: f32 = 0.906_307_8;

/// Cosine of the spot outer cone half-angle (40 degrees) a legacy light
/// component gets when the field is absent from the scene file.
pub const SPOT_OUTER_COS_DEFAULT: f32 = 0.766_044_4;

fn default_spot_inner_cos() -> f32 {
    SPOT_INNER_COS_DEFAULT
}

fn default_spot_outer_cos() -> f32 {
    SPOT_OUTER_COS_DEFAULT
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LightComponent {
    pub light_type: LightType,
    pub color: [f32; 3],
    pub intensity: f32,
    pub range: f32,
    #[serde(default = "default_true")]
    pub cast_shadow: bool,
    /// Cosine of the spot cone's inner (full-intensity) half-angle. Only
    /// meaningful for [`LightType::Spot`]; carried (and defaulted) on every
    /// light so legacy files load unchanged. The inner cone is the narrower
    /// one, so a usable pair always has `spot_inner_cos >= spot_outer_cos`.
    #[serde(default = "default_spot_inner_cos")]
    pub spot_inner_cos: f32,
    /// Cosine of the spot cone's outer (zero-intensity) half-angle a
    /// fragment reaches at full falloff. Only meaningful for spot lights.
    #[serde(default = "default_spot_outer_cos")]
    pub spot_outer_cos: f32,
}

impl Default for LightComponent {
    fn default() -> Self {
        Self {
            light_type: LightType::Directional,
            color: [1.0, 0.92, 0.82],
            intensity: 3.0,
            range: 20.0,
            cast_shadow: true,
            spot_inner_cos: SPOT_INNER_COS_DEFAULT,
            spot_outer_cos: SPOT_OUTER_COS_DEFAULT,
        }
    }
}

impl LightComponent {
    /// The spot cone cosines the renderers shade with: `(inner, outer)`.
    ///
    /// This is the one place the authored pair is made usable, mirroring
    /// `ParticleSpec::validated`'s finite-or-fallback style: a non-finite
    /// value falls back to its serde default, finite values clamp to
    /// `[-1, 1]`, and a pair authored the wrong way round
    /// (`inner < outer`) is swapped so the invariant the shaders rely on —
    /// inner cone narrower, hence larger cosine — always holds. Equal
    /// cosines stay equal (a hard-edged cone). There is no scene-wide
    /// `validate()` for lights today; the collectors in `vela-renderer`
    /// (`scene_adapter`) and the snapshot call this, exactly where point
    /// light validity (finite colour/intensity/range) is already enforced.
    pub fn validated_spot_cosines(&self) -> (f32, f32) {
        let clean = |value: f32, fallback: f32| {
            if value.is_finite() {
                value.clamp(-1.0, 1.0)
            } else {
                fallback
            }
        };
        let mut inner = clean(self.spot_inner_cos, SPOT_INNER_COS_DEFAULT);
        let mut outer = clean(self.spot_outer_cos, SPOT_OUTER_COS_DEFAULT);
        if inner < outer {
            std::mem::swap(&mut inner, &mut outer);
        }
        (inner, outer)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LightType {
    #[default]
    Directional,
    Point,
    Spot,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhysicsComponent {
    pub body_type: BodyType,
    pub mass: f32,
    pub collider: ColliderShape,
    pub friction: f32,
    pub restitution: f32,
    pub is_trigger: bool,
    /// The layer the body is on.
    ///
    /// The layers are a set of eight switches. Two bodies touch only when the
    /// layer of the one is in the mask of the other and the layer of the other
    /// is in the mask of the one. A trigger touches everything, because it only
    /// reports that something entered it.
    #[serde(default = "default_physics_layer")]
    pub layer: u8,
    /// The layers the body touches.
    #[serde(default = "default_physics_mask")]
    pub mask: u8,
}

impl Default for PhysicsComponent {
    fn default() -> Self {
        Self {
            body_type: BodyType::Dynamic,
            mass: 1.0,
            collider: ColliderShape::Box {
                half_extents: [0.5, 0.5, 0.5],
            },
            friction: 0.6,
            restitution: 0.1,
            is_trigger: false,
            layer: default_physics_layer(),
            mask: default_physics_mask(),
        }
    }
}

/// The layer a body is on when the scene does not say.
fn default_physics_layer() -> u8 {
    1
}

/// The layers a body touches when the scene does not say: all of them.
fn default_physics_mask() -> u8 {
    u8::MAX
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BodyType {
    Static,
    #[default]
    Dynamic,
    Kinematic,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "shape",
    content = "parameters",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ColliderShape {
    // Field names serialize camelCase like every other component in the
    // scene file (the Python content tools emit `halfExtents`); the
    // snake_case aliases keep files saved by older Rust builds loading.
    #[serde(alias = "half_extents")]
    Box {
        half_extents: [f32; 3],
    },
    Sphere {
        radius: f32,
    },
    Capsule {
        radius: f32,
        #[serde(alias = "half_height")]
        half_height: f32,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptComponent {
    pub path: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioSourceComponent {
    pub asset: Option<String>,
    pub volume: f32,
    pub spatial: bool,
    pub looping: bool,
    /// The mix bus the source plays on ("master" when absent). The host
    /// scales the bus gain over the voice.
    #[serde(default = "default_audio_bus")]
    pub bus: String,
}

fn default_audio_bus() -> String {
    "master".to_owned()
}

impl Default for AudioSourceComponent {
    fn default() -> Self {
        Self {
            asset: None,
            volume: 1.0,
            spatial: false,
            looping: false,
            bus: default_audio_bus(),
        }
    }
}

/// A particle emitter: spawns small glowing motes from the entity's
/// position. See `particles.rs` for the simulation.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ParticleEmitterComponent {
    pub enabled: bool,
    /// Emissive colour of the particles, linear RGB.
    pub color: [f32; 3],
    pub rate_per_second: f32,
    pub lifetime_seconds: f32,
    pub speed_mps: f32,
    /// 0 = straight up, 1 = full sphere.
    pub spread: f32,
    /// Gravity multiplier; negative rises like sparks.
    pub gravity_scale: f32,
    pub size_m: f32,
}

impl Default for ParticleEmitterComponent {
    fn default() -> Self {
        Self {
            enabled: true,
            color: [1.0, 0.7, 0.3],
            rate_per_second: 30.0,
            lifetime_seconds: 1.2,
            speed_mps: 2.0,
            spread: 0.6,
            gravity_scale: 0.35,
            size_m: 0.08,
        }
    }
}

impl ParticleEmitterComponent {
    pub fn spec(&self) -> crate::particles::ParticleSpec {
        crate::particles::ParticleSpec {
            enabled: self.enabled,
            color: self.color,
            rate_per_second: self.rate_per_second,
            lifetime_seconds: self.lifetime_seconds,
            speed_mps: self.speed_mps,
            spread: self.spread,
            gravity_scale: self.gravity_scale,
            size_m: self.size_m,
        }
        .validated()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meshes_are_visible_by_default() {
        let mesh = MeshComponent::default();
        assert!(mesh.visible);
        assert!(mesh.cast_shadow);
    }

    #[test]
    fn legacy_shadow_flags_default_to_enabled() {
        let mut mesh = serde_json::to_value(MeshComponent::default()).unwrap();
        mesh.as_object_mut().unwrap().remove("castShadow");
        let mesh: MeshComponent = serde_json::from_value(mesh).unwrap();
        assert!(mesh.cast_shadow);

        let mut light = serde_json::to_value(LightComponent::default()).unwrap();
        light.as_object_mut().unwrap().remove("castShadow");
        let light: LightComponent = serde_json::from_value(light).unwrap();
        assert!(light.cast_shadow);
    }

    #[test]
    fn a_point_light_component_round_trips_through_serde() {
        // The scene format carries the point-light fields the renderer now
        // shades; the round-trip pins them so a format change is a decision.
        let light = LightComponent {
            light_type: LightType::Point,
            color: [1.0, 0.62, 0.24],
            intensity: 14.0,
            range: 12.0,
            cast_shadow: false,
            spot_inner_cos: SPOT_INNER_COS_DEFAULT,
            spot_outer_cos: SPOT_OUTER_COS_DEFAULT,
        };
        let value = serde_json::to_value(light).unwrap();
        assert_eq!(value["lightType"], "point");
        assert_eq!(value["intensity"].as_f64(), Some(14.0));
        assert_eq!(value["range"].as_f64(), Some(12.0));

        let restored: LightComponent = serde_json::from_value(value).unwrap();
        assert_eq!(restored.light_type, LightType::Point);
        assert_eq!(restored.color, light.color);
        assert_eq!(restored.intensity, light.intensity);
        assert_eq!(restored.range, light.range);
        assert_eq!(restored.cast_shadow, light.cast_shadow);

        // A legacy point light without castShadow defaults to casting.
        let mut legacy = serde_json::to_value(light).unwrap();
        legacy.as_object_mut().unwrap().remove("castShadow");
        let restored: LightComponent = serde_json::from_value(legacy).unwrap();
        assert!(restored.cast_shadow);
    }

    #[test]
    fn spot_cone_cosines_default_on_legacy_files_and_round_trip() {
        // Explicit values serialize camelCase like their sibling fields and
        // come back unchanged.
        let spot = LightComponent {
            light_type: LightType::Spot,
            color: [1.0, 0.8, 0.5],
            intensity: 20.0,
            range: 25.0,
            cast_shadow: false,
            // Binary-exact fractions, so the JSON round-trip compares equal.
            spot_inner_cos: 0.875,
            spot_outer_cos: 0.5,
        };
        let value = serde_json::to_value(spot).unwrap();
        assert_eq!(value["lightType"], "spot");
        assert_eq!(value["spotInnerCos"].as_f64(), Some(0.875));
        assert_eq!(value["spotOuterCos"].as_f64(), Some(0.5));
        let restored: LightComponent = serde_json::from_value(value).unwrap();
        assert_eq!(restored.light_type, LightType::Spot);
        assert_eq!(restored.spot_inner_cos, 0.875);
        assert_eq!(restored.spot_outer_cos, 0.5);

        // A scene saved before the fields existed carries neither key; it
        // loads with the 25/40-degree defaults, on any light type.
        let mut legacy = serde_json::to_value(spot).unwrap();
        let object = legacy.as_object_mut().unwrap();
        object.remove("spotInnerCos");
        object.remove("spotOuterCos");
        let restored: LightComponent = serde_json::from_value(legacy).unwrap();
        assert_eq!(restored.spot_inner_cos, SPOT_INNER_COS_DEFAULT);
        assert_eq!(restored.spot_outer_cos, SPOT_OUTER_COS_DEFAULT);
        assert!((SPOT_INNER_COS_DEFAULT - 25_f32.to_radians().cos()).abs() < 1e-6);
        assert!((SPOT_OUTER_COS_DEFAULT - 40_f32.to_radians().cos()).abs() < 1e-6);
    }

    #[test]
    fn validated_spot_cosines_fall_back_clamp_and_swap() {
        let spot = |inner: f32, outer: f32| LightComponent {
            spot_inner_cos: inner,
            spot_outer_cos: outer,
            ..LightComponent::default()
        };
        // Finite pairs pass through, clamped to the cosine domain.
        assert_eq!(spot(2.0, -3.0).validated_spot_cosines(), (1.0, -1.0));
        // A pair authored the wrong way round swaps, so the inner cone is
        // never wider than the outer one.
        assert_eq!(spot(0.5, 0.9).validated_spot_cosines(), (0.9, 0.5));
        // Non-finite values fall back to their field's default, per side.
        assert_eq!(
            spot(f32::NAN, 0.5).validated_spot_cosines(),
            (SPOT_INNER_COS_DEFAULT, 0.5)
        );
        assert_eq!(
            spot(0.9, f32::INFINITY).validated_spot_cosines(),
            (0.9, SPOT_OUTER_COS_DEFAULT)
        );
        assert_eq!(
            spot(f32::NEG_INFINITY, f32::NAN).validated_spot_cosines(),
            (SPOT_INNER_COS_DEFAULT, SPOT_OUTER_COS_DEFAULT)
        );
        // Equal cosines (a hard-edged cone) are left equal.
        assert_eq!(spot(0.8, 0.8).validated_spot_cosines(), (0.8, 0.8));
    }

    #[test]
    fn legacy_materials_without_sway_default_to_still() {
        // A scene saved before `sway` existed carries no such key; it must
        // load still (the filename heuristic then decides, as it always
        // did), not suddenly sway.
        let mut value = serde_json::to_value(MaterialComponent::default()).unwrap();
        value.as_object_mut().unwrap().remove("sway");
        let material: MaterialComponent = serde_json::from_value(value).unwrap();
        assert!(!material.sway);
    }

    #[test]
    fn sway_round_trips_through_serde() {
        let material = MaterialComponent {
            sway: true,
            ..MaterialComponent::default()
        };
        let value = serde_json::to_value(material).unwrap();
        assert_eq!(value["sway"], serde_json::Value::Bool(true));
        let restored: MaterialComponent = serde_json::from_value(value).unwrap();
        assert!(restored.sway);
    }

    #[test]
    fn legacy_materials_without_terrain_paint_default_to_unpainted() {
        // A scene saved before `terrainPaint` existed carries no such key;
        // it must load unpainted (the authored colour, exactly as saved),
        // not suddenly gain rock and snow bands.
        let mut value = serde_json::to_value(MaterialComponent::default()).unwrap();
        value.as_object_mut().unwrap().remove("terrainPaint");
        let material: MaterialComponent = serde_json::from_value(value).unwrap();
        assert!(!material.terrain_paint);
    }

    #[test]
    fn terrain_paint_round_trips_through_serde() {
        let material = MaterialComponent {
            terrain_paint: true,
            ..MaterialComponent::default()
        };
        let value = serde_json::to_value(material).unwrap();
        assert_eq!(value["terrainPaint"], serde_json::Value::Bool(true));
        let restored: MaterialComponent = serde_json::from_value(value).unwrap();
        assert!(restored.terrain_paint);
    }

    #[test]
    fn legacy_camera_components_default_to_fixed_control() {
        let mut value = serde_json::to_value(CameraComponent::default()).unwrap();
        value.as_object_mut().unwrap().remove("controller");
        let camera: CameraComponent = serde_json::from_value(value).unwrap();
        assert_eq!(camera.controller, CameraControllerMode::Fixed);
    }
}
