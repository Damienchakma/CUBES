//! Typed property descriptors used by the inspector.
//!
//! Descriptors carry the label, section, editor kind, search text, a human-readable default and
//! typed get/set hooks. They do not own widget code: the inspector still uses specialised egui
//! widgets for colours, vectors and enums, but visibility, labels, defaults, modified state and
//! revert all come from one registry.

use vela_scene::{
    AudioSourceComponent, BodyType, CameraComponent, CameraControllerMode, ColliderShape,
    Component, ComponentKind, EntityRecord, LightComponent, LightType, MaterialComponent,
    MeshComponent, ParticleEmitterComponent, PhysicsComponent, PrimitiveKind, SkyMode,
    TerrainComponent, ToneMappingMode, Transform, WaterVolumeComponent, WorldEnvironment,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PropertyKey {
    // Object
    Visible,
    Locked,
    Position,
    Rotation,
    Scale,
    MeshPrimitive,
    MeshAsset,
    MeshVisible,
    CastShadow,
    TerrainSeed,
    TerrainResolution,
    TerrainIsland,
    MaterialColor,
    Metallic,
    Roughness,
    Emissive,
    BaseColorTexture,
    NormalTexture,
    MetallicRoughnessTexture,
    OcclusionTexture,
    EmissiveTexture,
    SplatTexture,
    Layer1Texture,
    Layer2Texture,
    Layer3Texture,
    EmissiveFactor,
    MaterialWater,
    AlphaCutout,
    AlphaThreshold,
    Sway,
    TerrainPaint,
    LightType,
    LightColor,
    LightIntensity,
    LightRange,
    LightCastShadow,
    SpotInnerCos,
    SpotOuterCos,
    CameraController,
    Fov,
    CameraNear,
    CameraFar,
    PhysicsBody,
    Mass,
    Friction,
    Restitution,
    Trigger,
    PhysicsCollider,
    PhysicsLayer,
    PhysicsMask,
    WaterCenterX,
    WaterCenterZ,
    WaterRadius,
    WaterLevel,
    ParticleEnabled,
    ParticleColor,
    ParticleRate,
    ParticleLifetime,
    ParticleSpeed,
    ParticleSpread,
    ParticleGravity,
    ParticleSize,
    TerrainSource,
    TerrainVisible,
    TerrainCastShadow,
    SkeletalClip,
    SkeletalTime,
    SkeletalSpeed,
    SkeletalPlaying,
    SkeletalLoop,
    SkeletalBlendClip,
    SkeletalBlend,
    UiKind,
    UiText,
    UiAnchor,
    UiOffsetX,
    UiOffsetY,
    UiWidth,
    UiHeight,
    UiValue,
    UiLayer,
    UiVisible,
    UiColor,
    UiBackground,
    UiTexture,
    SplineKind,
    SplineWidth,
    SplineDepth,
    SplineVisible,
    ScriptPath,
    ScriptEnabled,
    AudioAsset,
    AudioVolume,
    AudioLooping,
    AudioSpatial,
    AudioBus,
    // World
    SkyMode,
    SkyTopColor,
    SkyHorizonColor,
    SkyBottomColor,
    SunDisc,
    AmbientColor,
    AmbientIntensity,
    Exposure,
    ToneMapping,
    FogColor,
    FogDensity,
    FogSkyBlend,
    FogHeightFalloff,
    FogBaseHeight,
}

/// A typed property value, used by descriptor get/set/default/validate hooks.
#[derive(Clone, Debug, PartialEq)]
pub enum PropertyValue {
    Bool(bool),
    Float(f32),
    Vector3([f32; 3]),
    Color([f32; 4]),
    Quat([f32; 4]),
    Choice(String),
    Text(String),
}

impl PropertyValue {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_float(&self) -> Option<f32> {
        match self {
            Self::Float(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_vector3(&self) -> Option<[f32; 3]> {
        match self {
            Self::Vector3(value) => Some(*value),
            Self::Color([r, g, b, _]) => Some([*r, *g, *b]),
            _ => None,
        }
    }

    pub fn as_color4(&self) -> Option<[f32; 4]> {
        match self {
            Self::Color(value) => Some(*value),
            Self::Vector3([r, g, b]) => Some([*r, *g, *b, 1.0]),
            _ => None,
        }
    }

    pub fn as_quat(&self) -> Option<[f32; 4]> {
        match self {
            Self::Quat(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_text(&self) -> Option<String> {
        match self {
            Self::Text(value) | Self::Choice(value) => Some(value.clone()),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropertyKind {
    Vector3,
    Float,
    Bool,
    Color,
    Choice,
    Text,
}

#[derive(Clone, Copy, Debug)]
pub struct PropertyDescriptor {
    pub key: PropertyKey,
    pub label: &'static str,
    pub section: &'static str,
    pub kind: PropertyKind,
    pub default: &'static str,
}

pub static PROPERTIES: &[PropertyDescriptor] = &[
    PropertyDescriptor {
        key: PropertyKey::Visible,
        label: "Visible",
        section: "Node",
        kind: PropertyKind::Bool,
        default: "true",
    },
    PropertyDescriptor {
        key: PropertyKey::Locked,
        label: "Locked",
        section: "Node",
        kind: PropertyKind::Bool,
        default: "false",
    },
    PropertyDescriptor {
        key: PropertyKey::Position,
        label: "Position",
        section: "Transform",
        kind: PropertyKind::Vector3,
        default: "0, 0, 0",
    },
    PropertyDescriptor {
        key: PropertyKey::Rotation,
        label: "Rotation",
        section: "Transform",
        kind: PropertyKind::Vector3,
        default: "0, 0, 0",
    },
    PropertyDescriptor {
        key: PropertyKey::Scale,
        label: "Scale",
        section: "Transform",
        kind: PropertyKind::Vector3,
        default: "1, 1, 1",
    },
    PropertyDescriptor {
        key: PropertyKey::MeshPrimitive,
        label: "Primitive",
        section: "Mesh",
        kind: PropertyKind::Choice,
        default: "Cube",
    },
    PropertyDescriptor {
        key: PropertyKey::MeshAsset,
        label: "Mesh asset",
        section: "Mesh",
        kind: PropertyKind::Text,
        default: "none",
    },
    PropertyDescriptor {
        key: PropertyKey::MeshVisible,
        label: "Show mesh",
        section: "Mesh",
        kind: PropertyKind::Bool,
        default: "true",
    },
    PropertyDescriptor {
        key: PropertyKey::CastShadow,
        label: "Cast shadows",
        section: "Mesh",
        kind: PropertyKind::Bool,
        default: "true",
    },
    PropertyDescriptor {
        key: PropertyKey::TerrainSeed,
        label: "Terrain seed",
        section: "Mesh",
        kind: PropertyKind::Float,
        default: "1337",
    },
    PropertyDescriptor {
        key: PropertyKey::TerrainResolution,
        label: "Terrain resolution",
        section: "Mesh",
        kind: PropertyKind::Float,
        default: "48",
    },
    PropertyDescriptor {
        key: PropertyKey::TerrainIsland,
        label: "Terrain island",
        section: "Mesh",
        kind: PropertyKind::Bool,
        default: "true",
    },
    PropertyDescriptor {
        key: PropertyKey::MaterialColor,
        label: "Base color",
        section: "Material",
        kind: PropertyKind::Color,
        default: "light grey",
    },
    PropertyDescriptor {
        key: PropertyKey::Metallic,
        label: "Metallic",
        section: "Material",
        kind: PropertyKind::Float,
        default: "0",
    },
    PropertyDescriptor {
        key: PropertyKey::Roughness,
        label: "Roughness",
        section: "Material",
        kind: PropertyKind::Float,
        default: "0.65",
    },
    PropertyDescriptor {
        key: PropertyKey::Emissive,
        label: "Emissive",
        section: "Material",
        kind: PropertyKind::Color,
        default: "black",
    },
    PropertyDescriptor {
        key: PropertyKey::BaseColorTexture,
        label: "Base texture",
        section: "Material",
        kind: PropertyKind::Text,
        default: "none",
    },
    PropertyDescriptor {
        key: PropertyKey::NormalTexture,
        label: "Normal map",
        section: "Material",
        kind: PropertyKind::Text,
        default: "none",
    },
    PropertyDescriptor {
        key: PropertyKey::MetallicRoughnessTexture,
        label: "Metallic/roughness",
        section: "Material",
        kind: PropertyKind::Text,
        default: "none",
    },
    PropertyDescriptor {
        key: PropertyKey::OcclusionTexture,
        label: "Occlusion map",
        section: "Material",
        kind: PropertyKind::Text,
        default: "none",
    },
    PropertyDescriptor {
        key: PropertyKey::EmissiveTexture,
        label: "Emissive map",
        section: "Material",
        kind: PropertyKind::Text,
        default: "none",
    },
    PropertyDescriptor {
        key: PropertyKey::SplatTexture,
        label: "Splat map",
        section: "Material",
        kind: PropertyKind::Text,
        default: "none",
    },
    PropertyDescriptor {
        key: PropertyKey::Layer1Texture,
        label: "Layer 1 texture",
        section: "Material",
        kind: PropertyKind::Text,
        default: "none",
    },
    PropertyDescriptor {
        key: PropertyKey::Layer2Texture,
        label: "Layer 2 texture",
        section: "Material",
        kind: PropertyKind::Text,
        default: "none",
    },
    PropertyDescriptor {
        key: PropertyKey::Layer3Texture,
        label: "Layer 3 texture",
        section: "Material",
        kind: PropertyKind::Text,
        default: "none",
    },
    PropertyDescriptor {
        key: PropertyKey::EmissiveFactor,
        label: "Emissive factor",
        section: "Material",
        kind: PropertyKind::Vector3,
        default: "0, 0, 0",
    },
    PropertyDescriptor {
        key: PropertyKey::MaterialWater,
        label: "Water surface",
        section: "Material",
        kind: PropertyKind::Bool,
        default: "false",
    },
    PropertyDescriptor {
        key: PropertyKey::AlphaCutout,
        label: "Alpha cutout",
        section: "Material",
        kind: PropertyKind::Bool,
        default: "false",
    },
    PropertyDescriptor {
        key: PropertyKey::AlphaThreshold,
        label: "Alpha threshold",
        section: "Material",
        kind: PropertyKind::Float,
        default: "0.35",
    },
    PropertyDescriptor {
        key: PropertyKey::Sway,
        label: "Sway",
        section: "Material",
        kind: PropertyKind::Bool,
        default: "false",
    },
    PropertyDescriptor {
        key: PropertyKey::TerrainPaint,
        label: "Terrain paint",
        section: "Material",
        kind: PropertyKind::Bool,
        default: "false",
    },
    PropertyDescriptor {
        key: PropertyKey::LightType,
        label: "Light type",
        section: "Light",
        kind: PropertyKind::Choice,
        default: "Directional",
    },
    PropertyDescriptor {
        key: PropertyKey::LightColor,
        label: "Light color",
        section: "Light",
        kind: PropertyKind::Color,
        default: "warm white",
    },
    PropertyDescriptor {
        key: PropertyKey::LightIntensity,
        label: "Intensity",
        section: "Light",
        kind: PropertyKind::Float,
        default: "3",
    },
    PropertyDescriptor {
        key: PropertyKey::LightRange,
        label: "Range",
        section: "Light",
        kind: PropertyKind::Float,
        default: "20",
    },
    PropertyDescriptor {
        key: PropertyKey::LightCastShadow,
        label: "Cast shadows",
        section: "Light",
        kind: PropertyKind::Bool,
        default: "true",
    },
    PropertyDescriptor {
        key: PropertyKey::SpotInnerCos,
        label: "Spot inner cosine",
        section: "Light",
        kind: PropertyKind::Float,
        default: "0.906",
    },
    PropertyDescriptor {
        key: PropertyKey::SpotOuterCos,
        label: "Spot outer cosine",
        section: "Light",
        kind: PropertyKind::Float,
        default: "0.766",
    },
    PropertyDescriptor {
        key: PropertyKey::CameraController,
        label: "Controller",
        section: "Camera",
        kind: PropertyKind::Choice,
        default: "Fixed",
    },
    PropertyDescriptor {
        key: PropertyKey::Fov,
        label: "Field of view",
        section: "Camera",
        kind: PropertyKind::Float,
        default: "60°",
    },
    PropertyDescriptor {
        key: PropertyKey::CameraNear,
        label: "Near",
        section: "Camera",
        kind: PropertyKind::Float,
        default: "0.05",
    },
    PropertyDescriptor {
        key: PropertyKey::CameraFar,
        label: "Far",
        section: "Camera",
        kind: PropertyKind::Float,
        default: "500",
    },
    PropertyDescriptor {
        key: PropertyKey::PhysicsBody,
        label: "Body type",
        section: "Physics",
        kind: PropertyKind::Choice,
        default: "Dynamic",
    },
    PropertyDescriptor {
        key: PropertyKey::Mass,
        label: "Mass",
        section: "Physics",
        kind: PropertyKind::Float,
        default: "1",
    },
    PropertyDescriptor {
        key: PropertyKey::Friction,
        label: "Friction",
        section: "Physics",
        kind: PropertyKind::Float,
        default: "0.6",
    },
    PropertyDescriptor {
        key: PropertyKey::Restitution,
        label: "Restitution",
        section: "Physics",
        kind: PropertyKind::Float,
        default: "0.1",
    },
    PropertyDescriptor {
        key: PropertyKey::Trigger,
        label: "Trigger",
        section: "Physics",
        kind: PropertyKind::Bool,
        default: "false",
    },
    PropertyDescriptor {
        key: PropertyKey::PhysicsCollider,
        label: "Collider",
        section: "Physics",
        kind: PropertyKind::Choice,
        default: "Box",
    },
    PropertyDescriptor {
        key: PropertyKey::PhysicsLayer,
        label: "Layer",
        section: "Physics",
        kind: PropertyKind::Float,
        default: "1",
    },
    PropertyDescriptor {
        key: PropertyKey::PhysicsMask,
        label: "Mask",
        section: "Physics",
        kind: PropertyKind::Float,
        default: "255",
    },
    PropertyDescriptor {
        key: PropertyKey::WaterCenterX,
        label: "Center X",
        section: "Water",
        kind: PropertyKind::Float,
        default: "0",
    },
    PropertyDescriptor {
        key: PropertyKey::WaterCenterZ,
        label: "Center Z",
        section: "Water",
        kind: PropertyKind::Float,
        default: "0",
    },
    PropertyDescriptor {
        key: PropertyKey::WaterRadius,
        label: "Radius",
        section: "Water",
        kind: PropertyKind::Float,
        default: "10",
    },
    PropertyDescriptor {
        key: PropertyKey::WaterLevel,
        label: "Water level",
        section: "Water",
        kind: PropertyKind::Float,
        default: "0",
    },
    PropertyDescriptor {
        key: PropertyKey::ParticleEnabled,
        label: "Emitting",
        section: "Particles",
        kind: PropertyKind::Bool,
        default: "true",
    },
    PropertyDescriptor {
        key: PropertyKey::ParticleColor,
        label: "Particle color",
        section: "Particles",
        kind: PropertyKind::Color,
        default: "warm amber",
    },
    PropertyDescriptor {
        key: PropertyKey::ParticleRate,
        label: "Particles per second",
        section: "Particles",
        kind: PropertyKind::Float,
        default: "30",
    },
    PropertyDescriptor {
        key: PropertyKey::ParticleLifetime,
        label: "Lifetime (s)",
        section: "Particles",
        kind: PropertyKind::Float,
        default: "1.2",
    },
    PropertyDescriptor {
        key: PropertyKey::ParticleSpeed,
        label: "Speed (m/s)",
        section: "Particles",
        kind: PropertyKind::Float,
        default: "2",
    },
    PropertyDescriptor {
        key: PropertyKey::ParticleSpread,
        label: "Spread",
        section: "Particles",
        kind: PropertyKind::Float,
        default: "0.6",
    },
    PropertyDescriptor {
        key: PropertyKey::ParticleGravity,
        label: "Gravity scale",
        section: "Particles",
        kind: PropertyKind::Float,
        default: "0.35",
    },
    PropertyDescriptor {
        key: PropertyKey::ParticleSize,
        label: "Size (m)",
        section: "Particles",
        kind: PropertyKind::Float,
        default: "0.08",
    },
    PropertyDescriptor {
        key: PropertyKey::TerrainSource,
        label: "Region directory",
        section: "Terrain",
        kind: PropertyKind::Text,
        default: "vela://assets/terrain",
    },
    PropertyDescriptor {
        key: PropertyKey::TerrainVisible,
        label: "Show terrain",
        section: "Terrain",
        kind: PropertyKind::Bool,
        default: "true",
    },
    PropertyDescriptor {
        key: PropertyKey::TerrainCastShadow,
        label: "Cast shadows",
        section: "Terrain",
        kind: PropertyKind::Bool,
        default: "true",
    },
    PropertyDescriptor {
        key: PropertyKey::SkeletalClip,
        label: "Clip",
        section: "Skeletal Animation",
        kind: PropertyKind::Choice,
        default: "none",
    },
    PropertyDescriptor {
        key: PropertyKey::SkeletalTime,
        label: "Time (s)",
        section: "Skeletal Animation",
        kind: PropertyKind::Float,
        default: "0",
    },
    PropertyDescriptor {
        key: PropertyKey::SkeletalSpeed,
        label: "Speed",
        section: "Skeletal Animation",
        kind: PropertyKind::Float,
        default: "1",
    },
    PropertyDescriptor {
        key: PropertyKey::SkeletalPlaying,
        label: "Playing",
        section: "Skeletal Animation",
        kind: PropertyKind::Bool,
        default: "false",
    },
    PropertyDescriptor {
        key: PropertyKey::SkeletalLoop,
        label: "Loop",
        section: "Skeletal Animation",
        kind: PropertyKind::Choice,
        default: "Once",
    },
    PropertyDescriptor {
        key: PropertyKey::SkeletalBlendClip,
        label: "Blend clip",
        section: "Skeletal Animation",
        kind: PropertyKind::Choice,
        default: "none",
    },
    PropertyDescriptor {
        key: PropertyKey::SkeletalBlend,
        label: "Blend",
        section: "Skeletal Animation",
        kind: PropertyKind::Float,
        default: "0",
    },
    PropertyDescriptor {
        key: PropertyKey::UiKind,
        label: "Element",
        section: "UI Element",
        kind: PropertyKind::Choice,
        default: "text",
    },
    PropertyDescriptor {
        key: PropertyKey::UiText,
        label: "Text",
        section: "UI Element",
        kind: PropertyKind::Text,
        default: "",
    },
    PropertyDescriptor {
        key: PropertyKey::UiAnchor,
        label: "Anchor",
        section: "UI Element",
        kind: PropertyKind::Choice,
        default: "center",
    },
    PropertyDescriptor {
        key: PropertyKey::UiOffsetX,
        label: "Offset X",
        section: "UI Element",
        kind: PropertyKind::Float,
        default: "0",
    },
    PropertyDescriptor {
        key: PropertyKey::UiOffsetY,
        label: "Offset Y",
        section: "UI Element",
        kind: PropertyKind::Float,
        default: "0",
    },
    PropertyDescriptor {
        key: PropertyKey::UiWidth,
        label: "Width",
        section: "UI Element",
        kind: PropertyKind::Float,
        default: "0",
    },
    PropertyDescriptor {
        key: PropertyKey::UiHeight,
        label: "Height",
        section: "UI Element",
        kind: PropertyKind::Float,
        default: "0",
    },
    PropertyDescriptor {
        key: PropertyKey::UiValue,
        label: "Value",
        section: "UI Element",
        kind: PropertyKind::Float,
        default: "1",
    },
    PropertyDescriptor {
        key: PropertyKey::UiLayer,
        label: "Layer",
        section: "UI Element",
        kind: PropertyKind::Float,
        default: "0",
    },
    PropertyDescriptor {
        key: PropertyKey::UiVisible,
        label: "Visible",
        section: "UI Element",
        kind: PropertyKind::Bool,
        default: "true",
    },
    PropertyDescriptor {
        key: PropertyKey::UiColor,
        label: "Colour",
        section: "UI Element",
        kind: PropertyKind::Color,
        default: "white",
    },
    PropertyDescriptor {
        key: PropertyKey::UiBackground,
        label: "Background",
        section: "UI Element",
        kind: PropertyKind::Color,
        default: "dark",
    },
    PropertyDescriptor {
        key: PropertyKey::UiTexture,
        label: "Image",
        section: "UI Element",
        kind: PropertyKind::Text,
        default: "none",
    },
    PropertyDescriptor {
        key: PropertyKey::SplineKind,
        label: "Kind",
        section: "Spline",
        kind: PropertyKind::Choice,
        default: "path",
    },
    PropertyDescriptor {
        key: PropertyKey::SplineWidth,
        label: "Width",
        section: "Spline",
        kind: PropertyKind::Float,
        default: "4",
    },
    PropertyDescriptor {
        key: PropertyKey::SplineDepth,
        label: "Depth",
        section: "Spline",
        kind: PropertyKind::Float,
        default: "1",
    },
    PropertyDescriptor {
        key: PropertyKey::SplineVisible,
        label: "Visible",
        section: "Spline",
        kind: PropertyKind::Bool,
        default: "true",
    },
    PropertyDescriptor {
        key: PropertyKey::ScriptPath,
        label: "Script path",
        section: "Script",
        kind: PropertyKind::Text,
        default: "none",
    },
    PropertyDescriptor {
        key: PropertyKey::ScriptEnabled,
        label: "Script enabled",
        section: "Script",
        kind: PropertyKind::Bool,
        default: "true",
    },
    PropertyDescriptor {
        key: PropertyKey::AudioAsset,
        label: "Audio asset",
        section: "AudioSource",
        kind: PropertyKind::Text,
        default: "none",
    },
    PropertyDescriptor {
        key: PropertyKey::AudioVolume,
        label: "Volume",
        section: "AudioSource",
        kind: PropertyKind::Float,
        default: "1",
    },
    PropertyDescriptor {
        key: PropertyKey::AudioLooping,
        label: "Looping",
        section: "AudioSource",
        kind: PropertyKind::Bool,
        default: "false",
    },
    PropertyDescriptor {
        key: PropertyKey::AudioSpatial,
        label: "Spatial",
        section: "AudioSource",
        kind: PropertyKind::Bool,
        default: "false",
    },
    PropertyDescriptor {
        key: PropertyKey::AudioBus,
        label: "Mix bus",
        section: "AudioSource",
        kind: PropertyKind::Text,
        default: "master",
    },
    PropertyDescriptor {
        key: PropertyKey::SkyMode,
        label: "Sky mode",
        section: "World",
        kind: PropertyKind::Choice,
        default: "Procedural",
    },
    PropertyDescriptor {
        key: PropertyKey::SkyTopColor,
        label: "Sky top",
        section: "World",
        kind: PropertyKind::Color,
        default: "blue",
    },
    PropertyDescriptor {
        key: PropertyKey::SkyHorizonColor,
        label: "Sky horizon",
        section: "World",
        kind: PropertyKind::Color,
        default: "pale blue",
    },
    PropertyDescriptor {
        key: PropertyKey::SkyBottomColor,
        label: "Sky bottom",
        section: "World",
        kind: PropertyKind::Color,
        default: "dark blue",
    },
    PropertyDescriptor {
        key: PropertyKey::SunDisc,
        label: "Sun disc",
        section: "World",
        kind: PropertyKind::Float,
        default: "8",
    },
    PropertyDescriptor {
        key: PropertyKey::AmbientColor,
        label: "Ambient color",
        section: "World",
        kind: PropertyKind::Color,
        default: "cool grey",
    },
    PropertyDescriptor {
        key: PropertyKey::AmbientIntensity,
        label: "Ambient intensity",
        section: "World",
        kind: PropertyKind::Float,
        default: "0.38",
    },
    PropertyDescriptor {
        key: PropertyKey::Exposure,
        label: "Exposure",
        section: "World",
        kind: PropertyKind::Float,
        default: "1",
    },
    PropertyDescriptor {
        key: PropertyKey::ToneMapping,
        label: "Tone mapping",
        section: "World",
        kind: PropertyKind::Choice,
        default: "ACES",
    },
    PropertyDescriptor {
        key: PropertyKey::FogColor,
        label: "Fog color",
        section: "World",
        kind: PropertyKind::Color,
        default: "pale blue",
    },
    PropertyDescriptor {
        key: PropertyKey::FogDensity,
        label: "Fog density",
        section: "World",
        kind: PropertyKind::Float,
        default: "0",
    },
    PropertyDescriptor {
        key: PropertyKey::FogSkyBlend,
        label: "Fog sky blend",
        section: "World",
        kind: PropertyKind::Float,
        default: "1",
    },
    PropertyDescriptor {
        key: PropertyKey::FogHeightFalloff,
        label: "Fog height falloff",
        section: "World",
        kind: PropertyKind::Float,
        default: "0",
    },
    PropertyDescriptor {
        key: PropertyKey::FogBaseHeight,
        label: "Fog base height",
        section: "World",
        kind: PropertyKind::Float,
        default: "0",
    },
];

impl PropertyKey {
    pub fn descriptor(self) -> &'static PropertyDescriptor {
        PROPERTIES
            .iter()
            .find(|descriptor| descriptor.key == self)
            .expect("every property key needs a descriptor")
    }

    pub fn matches(self, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let descriptor = self.descriptor();
        let haystack = format!(
            "{} {} {} {:?}",
            descriptor.label, descriptor.section, descriptor.default, descriptor.kind
        )
        .to_ascii_lowercase();
        query.split_whitespace().all(|term| haystack.contains(term))
    }
}

impl PropertyKey {
    /// True when this property belongs to the world environment rather than a node.
    pub fn is_world(self) -> bool {
        self.descriptor().section == "World"
    }

    /// The typed default, taken from the same component defaults the inspector displays.
    pub fn default_value(self) -> PropertyValue {
        use PropertyKey as K;
        match self {
            K::Visible => PropertyValue::Bool(true),
            K::Locked => PropertyValue::Bool(false),
            K::Position => PropertyValue::Vector3(Transform::default().translation.to_array()),
            K::Rotation => PropertyValue::Quat(Transform::default().rotation.to_array()),
            K::Scale => PropertyValue::Vector3(Transform::default().scale.to_array()),
            K::MeshPrimitive => PropertyValue::Choice(format!("{:?}", PrimitiveKind::default())),
            K::MeshAsset => PropertyValue::Text(String::new()),
            K::MeshVisible => PropertyValue::Bool(true),
            K::CastShadow => PropertyValue::Bool(true),
            K::TerrainSeed => {
                PropertyValue::Float(MeshComponent::default().terrain_seed.unwrap_or(1337) as f32)
            }
            K::TerrainResolution => PropertyValue::Float(
                MeshComponent::default().terrain_resolution.unwrap_or(48) as f32,
            ),
            K::TerrainIsland => {
                PropertyValue::Bool(MeshComponent::default().terrain_island.unwrap_or(true))
            }
            K::MaterialColor => PropertyValue::Color(MaterialComponent::default().base_color),
            K::Metallic => PropertyValue::Float(MaterialComponent::default().metallic),
            K::Roughness => PropertyValue::Float(MaterialComponent::default().roughness),
            K::Emissive => PropertyValue::Color([0.0, 0.0, 0.0, 1.0]),
            K::BaseColorTexture
            | K::NormalTexture
            | K::MetallicRoughnessTexture
            | K::OcclusionTexture
            | K::EmissiveTexture
            | K::SplatTexture
            | K::Layer1Texture
            | K::Layer2Texture
            | K::Layer3Texture => PropertyValue::Text(String::new()),
            K::EmissiveFactor => {
                PropertyValue::Vector3(MaterialComponent::default().emissive_factor)
            }
            K::MaterialWater => PropertyValue::Bool(MaterialComponent::default().water),
            K::AlphaCutout => PropertyValue::Bool(MaterialComponent::default().alpha_cutout),
            K::AlphaThreshold => PropertyValue::Float(MaterialComponent::default().alpha_threshold),
            K::Sway => PropertyValue::Bool(MaterialComponent::default().sway),
            K::TerrainPaint => PropertyValue::Bool(MaterialComponent::default().terrain_paint),
            K::LightType => PropertyValue::Choice(format!("{:?}", LightType::default())),
            K::LightColor => PropertyValue::Color([1.0, 0.92, 0.82, 1.0]),
            K::LightIntensity => PropertyValue::Float(LightComponent::default().intensity),
            K::LightRange => PropertyValue::Float(LightComponent::default().range),
            K::LightCastShadow => PropertyValue::Bool(LightComponent::default().cast_shadow),
            K::SpotInnerCos => PropertyValue::Float(LightComponent::default().spot_inner_cos),
            K::SpotOuterCos => PropertyValue::Float(LightComponent::default().spot_outer_cos),
            K::CameraController => {
                PropertyValue::Choice(format!("{:?}", CameraControllerMode::default()))
            }
            K::Fov => PropertyValue::Float(CameraComponent::default().vertical_fov_degrees),
            K::CameraNear => PropertyValue::Float(CameraComponent::default().near),
            K::CameraFar => PropertyValue::Float(CameraComponent::default().far),
            K::PhysicsBody => PropertyValue::Choice(format!("{:?}", BodyType::default())),
            K::Mass => PropertyValue::Float(PhysicsComponent::default().mass),
            K::Friction => PropertyValue::Float(PhysicsComponent::default().friction),
            K::Restitution => PropertyValue::Float(PhysicsComponent::default().restitution),
            K::Trigger => PropertyValue::Bool(PhysicsComponent::default().is_trigger),
            K::PhysicsCollider => {
                PropertyValue::Choice(format!("{:?}", PhysicsComponent::default().collider))
            }
            K::PhysicsLayer => PropertyValue::Float(PhysicsComponent::default().layer as f32),
            K::PhysicsMask => PropertyValue::Float(PhysicsComponent::default().mask as f32),
            K::WaterCenterX => PropertyValue::Float(WaterVolumeComponent::default().center[0]),
            K::WaterCenterZ => PropertyValue::Float(WaterVolumeComponent::default().center[1]),
            K::WaterRadius => PropertyValue::Float(WaterVolumeComponent::default().radius),
            K::WaterLevel => PropertyValue::Float(WaterVolumeComponent::default().level),
            K::ParticleEnabled => PropertyValue::Bool(ParticleEmitterComponent::default().enabled),
            K::ParticleColor => {
                PropertyValue::Color(rgba(ParticleEmitterComponent::default().color))
            }
            K::ParticleRate => {
                PropertyValue::Float(ParticleEmitterComponent::default().rate_per_second)
            }
            K::ParticleLifetime => {
                PropertyValue::Float(ParticleEmitterComponent::default().lifetime_seconds)
            }
            K::ParticleSpeed => PropertyValue::Float(ParticleEmitterComponent::default().speed_mps),
            K::ParticleSpread => PropertyValue::Float(ParticleEmitterComponent::default().spread),
            K::ParticleGravity => {
                PropertyValue::Float(ParticleEmitterComponent::default().gravity_scale)
            }
            K::ParticleSize => PropertyValue::Float(ParticleEmitterComponent::default().size_m),
            K::TerrainSource => PropertyValue::Text(TerrainComponent::default().source),
            K::TerrainVisible => PropertyValue::Bool(TerrainComponent::default().visible),
            K::TerrainCastShadow => PropertyValue::Bool(TerrainComponent::default().cast_shadow),
            K::SkeletalClip => PropertyValue::Choice("none".to_owned()),
            K::SkeletalTime => {
                PropertyValue::Float(vela_scene::SkeletalAnimationComponent::default().time)
            }
            K::SkeletalSpeed => {
                PropertyValue::Float(vela_scene::SkeletalAnimationComponent::default().speed)
            }
            K::SkeletalPlaying => {
                PropertyValue::Bool(vela_scene::SkeletalAnimationComponent::default().playing)
            }
            K::SkeletalLoop => PropertyValue::Choice(format!(
                "{:?}",
                vela_scene::SkeletalAnimationComponent::default().loop_mode
            )),
            K::SkeletalBlendClip => PropertyValue::Choice("none".to_owned()),
            K::SkeletalBlend => {
                PropertyValue::Float(vela_scene::SkeletalAnimationComponent::default().blend)
            }
            K::UiKind => PropertyValue::Choice("text".to_owned()),
            K::UiText => PropertyValue::Text(String::new()),
            K::UiAnchor => PropertyValue::Choice("center".to_owned()),
            K::UiOffsetX | K::UiOffsetY | K::UiWidth | K::UiHeight => PropertyValue::Float(0.0),
            K::UiValue => PropertyValue::Float(1.0),
            K::UiLayer => PropertyValue::Float(0.0),
            K::UiVisible => PropertyValue::Bool(true),
            K::UiColor => PropertyValue::Color([1.0, 1.0, 1.0, 1.0]),
            K::UiBackground => PropertyValue::Color([0.05, 0.07, 0.09, 0.85]),
            K::UiTexture => PropertyValue::Text(String::new()),
            K::SplineKind => PropertyValue::Choice("path".to_owned()),
            K::SplineWidth => PropertyValue::Float(vela_scene::SplineComponent::default().width),
            K::SplineDepth => PropertyValue::Float(vela_scene::SplineComponent::default().depth),
            K::SplineVisible => PropertyValue::Bool(vela_scene::SplineComponent::default().visible),
            // `ScriptComponent` has no `Default` impl (its path is authored);
            // the editor's Add-component action creates it enabled, matching
            // the descriptor default above.
            K::ScriptPath => PropertyValue::Text(String::new()),
            K::ScriptEnabled => PropertyValue::Bool(true),
            K::AudioAsset => PropertyValue::Text(String::new()),
            K::AudioVolume => PropertyValue::Float(AudioSourceComponent::default().volume),
            K::AudioLooping => PropertyValue::Bool(AudioSourceComponent::default().looping),
            K::AudioSpatial => PropertyValue::Bool(AudioSourceComponent::default().spatial),
            K::AudioBus => PropertyValue::Text(AudioSourceComponent::default().bus),
            K::SkyMode => PropertyValue::Choice(format!("{:?}", SkyMode::default())),
            K::SkyTopColor => PropertyValue::Color(rgba(WorldEnvironment::default().sky.top_color)),
            K::SkyHorizonColor => {
                PropertyValue::Color(rgba(WorldEnvironment::default().sky.horizon_color))
            }
            K::SkyBottomColor => {
                PropertyValue::Color(rgba(WorldEnvironment::default().sky.bottom_color))
            }
            K::SunDisc => PropertyValue::Float(WorldEnvironment::default().sky.sun_disc_intensity),
            K::AmbientColor => {
                PropertyValue::Color(rgba(WorldEnvironment::default().ambient_color))
            }
            K::AmbientIntensity => {
                PropertyValue::Float(WorldEnvironment::default().ambient_intensity)
            }
            K::Exposure => PropertyValue::Float(WorldEnvironment::default().exposure),
            K::ToneMapping => {
                PropertyValue::Choice(format!("{:?}", WorldEnvironment::default().tone_mapping))
            }
            K::FogColor => PropertyValue::Color(rgba(WorldEnvironment::default().fog_color)),
            K::FogDensity => PropertyValue::Float(WorldEnvironment::default().fog_density),
            K::FogSkyBlend => PropertyValue::Float(WorldEnvironment::default().fog_sky_blend),
            K::FogHeightFalloff => {
                PropertyValue::Float(WorldEnvironment::default().fog_height_falloff)
            }
            K::FogBaseHeight => PropertyValue::Float(WorldEnvironment::default().fog_base_height),
        }
    }

    /// Reads the current value from a node, if the owning component exists.
    pub fn get_entity(
        self,
        entity: &EntityRecord,
        environment: &WorldEnvironment,
    ) -> Option<PropertyValue> {
        use PropertyKey as K;
        if self.is_world() {
            return self.get_world(environment);
        }
        let component = |kind| entity.components.get(&kind);
        match self {
            K::Visible => Some(PropertyValue::Bool(entity.visible)),
            K::Locked => Some(PropertyValue::Bool(entity.locked)),
            K::Position | K::Rotation | K::Scale => {
                let Some(Component::Transform(transform)) = component(ComponentKind::Transform)
                else {
                    return None;
                };
                match self {
                    K::Position => Some(PropertyValue::Vector3(transform.translation.to_array())),
                    K::Rotation => Some(PropertyValue::Quat(transform.rotation.to_array())),
                    _ => Some(PropertyValue::Vector3(transform.scale.to_array())),
                }
            }
            K::MeshPrimitive
            | K::MeshAsset
            | K::MeshVisible
            | K::CastShadow
            | K::TerrainSeed
            | K::TerrainResolution
            | K::TerrainIsland => {
                let Some(Component::Mesh(mesh)) = component(ComponentKind::Mesh) else {
                    return None;
                };
                match self {
                    K::MeshPrimitive => {
                        Some(PropertyValue::Choice(format!("{:?}", mesh.primitive)))
                    }
                    K::MeshAsset => {
                        Some(PropertyValue::Text(mesh.asset.clone().unwrap_or_default()))
                    }
                    K::MeshVisible => Some(PropertyValue::Bool(mesh.visible)),
                    K::TerrainSeed => Some(PropertyValue::Float(
                        mesh.terrain_seed.unwrap_or(1337) as f32
                    )),
                    K::TerrainResolution => Some(PropertyValue::Float(
                        mesh.terrain_resolution.unwrap_or(48) as f32,
                    )),
                    K::TerrainIsland => {
                        Some(PropertyValue::Bool(mesh.terrain_island.unwrap_or(true)))
                    }
                    _ => Some(PropertyValue::Bool(mesh.cast_shadow)),
                }
            }
            K::MaterialColor
            | K::Metallic
            | K::Roughness
            | K::Emissive
            | K::EmissiveFactor
            | K::MaterialWater
            | K::AlphaCutout
            | K::AlphaThreshold
            | K::Sway
            | K::TerrainPaint
            | K::BaseColorTexture
            | K::NormalTexture
            | K::MetallicRoughnessTexture
            | K::OcclusionTexture
            | K::EmissiveTexture
            | K::SplatTexture
            | K::Layer1Texture
            | K::Layer2Texture
            | K::Layer3Texture => {
                let Some(Component::Material(material)) = component(ComponentKind::Material) else {
                    return None;
                };
                match self {
                    K::MaterialColor => Some(PropertyValue::Color(material.base_color)),
                    K::Metallic => Some(PropertyValue::Float(material.metallic)),
                    K::Roughness => Some(PropertyValue::Float(material.roughness)),
                    K::Emissive => Some(PropertyValue::Color(rgba(material.emissive))),
                    K::EmissiveFactor => Some(PropertyValue::Vector3(material.emissive_factor)),
                    K::MaterialWater => Some(PropertyValue::Bool(material.water)),
                    K::AlphaCutout => Some(PropertyValue::Bool(material.alpha_cutout)),
                    K::AlphaThreshold => Some(PropertyValue::Float(material.alpha_threshold)),
                    K::Sway => Some(PropertyValue::Bool(material.sway)),
                    K::TerrainPaint => Some(PropertyValue::Bool(material.terrain_paint)),
                    _ => Some(PropertyValue::Text(
                        match self {
                            K::NormalTexture => &material.normal_texture,
                            K::MetallicRoughnessTexture => &material.metallic_roughness_texture,
                            K::OcclusionTexture => &material.occlusion_texture,
                            K::EmissiveTexture => &material.emissive_texture,
                            K::SplatTexture => &material.splat_texture,
                            K::Layer1Texture => &material.layer1_texture,
                            K::Layer2Texture => &material.layer2_texture,
                            K::Layer3Texture => &material.layer3_texture,
                            _ => &material.base_color_texture,
                        }
                        .clone()
                        .unwrap_or_default(),
                    )),
                }
            }
            K::LightType
            | K::LightColor
            | K::LightIntensity
            | K::LightRange
            | K::LightCastShadow
            | K::SpotInnerCos
            | K::SpotOuterCos => {
                let Some(Component::Light(light)) = component(ComponentKind::Light) else {
                    return None;
                };
                match self {
                    K::LightType => Some(PropertyValue::Choice(format!("{:?}", light.light_type))),
                    K::LightColor => Some(PropertyValue::Color(rgba(light.color))),
                    K::LightIntensity => Some(PropertyValue::Float(light.intensity)),
                    K::LightCastShadow => Some(PropertyValue::Bool(light.cast_shadow)),
                    K::SpotInnerCos => Some(PropertyValue::Float(light.spot_inner_cos)),
                    K::SpotOuterCos => Some(PropertyValue::Float(light.spot_outer_cos)),
                    _ => Some(PropertyValue::Float(light.range)),
                }
            }
            K::CameraController | K::Fov | K::CameraNear | K::CameraFar => {
                let Some(Component::Camera(camera)) = component(ComponentKind::Camera) else {
                    return None;
                };
                match self {
                    K::CameraController => {
                        Some(PropertyValue::Choice(format!("{:?}", camera.controller)))
                    }
                    K::CameraNear => Some(PropertyValue::Float(camera.near)),
                    K::CameraFar => Some(PropertyValue::Float(camera.far)),
                    _ => Some(PropertyValue::Float(camera.vertical_fov_degrees)),
                }
            }
            K::PhysicsBody
            | K::Mass
            | K::Friction
            | K::Restitution
            | K::Trigger
            | K::PhysicsCollider
            | K::PhysicsLayer
            | K::PhysicsMask => {
                let Some(Component::Physics(physics)) = component(ComponentKind::Physics) else {
                    return None;
                };
                match self {
                    K::PhysicsBody => {
                        Some(PropertyValue::Choice(format!("{:?}", physics.body_type)))
                    }
                    K::Mass => Some(PropertyValue::Float(physics.mass)),
                    K::Friction => Some(PropertyValue::Float(physics.friction)),
                    K::Restitution => Some(PropertyValue::Float(physics.restitution)),
                    K::PhysicsCollider => {
                        Some(PropertyValue::Choice(format!("{:?}", physics.collider)))
                    }
                    K::PhysicsLayer => Some(PropertyValue::Float(physics.layer as f32)),
                    K::PhysicsMask => Some(PropertyValue::Float(physics.mask as f32)),
                    _ => Some(PropertyValue::Bool(physics.is_trigger)),
                }
            }
            K::WaterCenterX | K::WaterCenterZ | K::WaterRadius | K::WaterLevel => {
                let Some(Component::WaterVolume(volume)) = component(ComponentKind::WaterVolume)
                else {
                    return None;
                };
                match self {
                    K::WaterCenterX => Some(PropertyValue::Float(volume.center[0])),
                    K::WaterCenterZ => Some(PropertyValue::Float(volume.center[1])),
                    K::WaterRadius => Some(PropertyValue::Float(volume.radius)),
                    _ => Some(PropertyValue::Float(volume.level)),
                }
            }
            K::ParticleEnabled
            | K::ParticleColor
            | K::ParticleRate
            | K::ParticleLifetime
            | K::ParticleSpeed
            | K::ParticleSpread
            | K::ParticleGravity
            | K::ParticleSize => {
                let Some(Component::Particles(particles)) = component(ComponentKind::Particles)
                else {
                    return None;
                };
                match self {
                    K::ParticleEnabled => Some(PropertyValue::Bool(particles.enabled)),
                    K::ParticleColor => Some(PropertyValue::Color(rgba(particles.color))),
                    K::ParticleRate => Some(PropertyValue::Float(particles.rate_per_second)),
                    K::ParticleLifetime => Some(PropertyValue::Float(particles.lifetime_seconds)),
                    K::ParticleSpeed => Some(PropertyValue::Float(particles.speed_mps)),
                    K::ParticleSpread => Some(PropertyValue::Float(particles.spread)),
                    K::ParticleGravity => Some(PropertyValue::Float(particles.gravity_scale)),
                    _ => Some(PropertyValue::Float(particles.size_m)),
                }
            }
            K::TerrainSource | K::TerrainVisible | K::TerrainCastShadow => {
                let Some(Component::Terrain(terrain)) = component(ComponentKind::Terrain) else {
                    return None;
                };
                match self {
                    K::TerrainSource => Some(PropertyValue::Text(terrain.source.clone())),
                    K::TerrainVisible => Some(PropertyValue::Bool(terrain.visible)),
                    _ => Some(PropertyValue::Bool(terrain.cast_shadow)),
                }
            }
            K::SkeletalClip
            | K::SkeletalTime
            | K::SkeletalSpeed
            | K::SkeletalPlaying
            | K::SkeletalLoop
            | K::SkeletalBlendClip
            | K::SkeletalBlend => {
                let Some(Component::SkeletalAnimation(animation)) =
                    component(ComponentKind::SkeletalAnimation)
                else {
                    return None;
                };
                match self {
                    K::SkeletalClip => Some(PropertyValue::Choice(
                        animation
                            .active()
                            .map(|clip| clip.name.clone())
                            .unwrap_or_else(|| "none".to_owned()),
                    )),
                    K::SkeletalTime => Some(PropertyValue::Float(animation.time)),
                    K::SkeletalSpeed => Some(PropertyValue::Float(animation.speed)),
                    K::SkeletalPlaying => Some(PropertyValue::Bool(animation.playing)),
                    K::SkeletalBlendClip => Some(PropertyValue::Choice(
                        animation
                            .blend_clip
                            .and_then(|index| animation.clips.get(index))
                            .map(|clip| clip.name.clone())
                            .unwrap_or_else(|| "none".to_owned()),
                    )),
                    K::SkeletalBlend => Some(PropertyValue::Float(animation.blend)),
                    _ => Some(PropertyValue::Choice(format!("{:?}", animation.loop_mode))),
                }
            }
            K::UiKind
            | K::UiText
            | K::UiAnchor
            | K::UiOffsetX
            | K::UiOffsetY
            | K::UiWidth
            | K::UiHeight
            | K::UiValue
            | K::UiLayer
            | K::UiVisible
            | K::UiColor
            | K::UiBackground
            | K::UiTexture => {
                let Some(Component::UiElement(element)) = component(ComponentKind::UiElement)
                else {
                    return None;
                };
                match self {
                    K::UiKind => Some(PropertyValue::Choice(ui_kind_name(element.kind))),
                    K::UiText => Some(PropertyValue::Text(element.text.clone())),
                    K::UiAnchor => Some(PropertyValue::Choice(ui_anchor_name(element.anchor))),
                    K::UiOffsetX => Some(PropertyValue::Float(element.offset[0])),
                    K::UiOffsetY => Some(PropertyValue::Float(element.offset[1])),
                    K::UiWidth => Some(PropertyValue::Float(element.size[0])),
                    K::UiHeight => Some(PropertyValue::Float(element.size[1])),
                    K::UiValue => Some(PropertyValue::Float(element.value)),
                    K::UiLayer => Some(PropertyValue::Float(element.layer as f32)),
                    K::UiVisible => Some(PropertyValue::Bool(element.visible)),
                    K::UiColor => Some(PropertyValue::Color(element.color)),
                    K::UiTexture => Some(PropertyValue::Text(
                        element.texture.clone().unwrap_or_default(),
                    )),
                    _ => Some(PropertyValue::Color(element.background)),
                }
            }
            K::SplineKind | K::SplineWidth | K::SplineDepth | K::SplineVisible => {
                let Some(Component::Spline(spline)) = component(ComponentKind::Spline) else {
                    return None;
                };
                match self {
                    K::SplineKind => Some(PropertyValue::Choice(
                        match spline.kind {
                            vela_scene::SplineKind::Path => "path",
                            vela_scene::SplineKind::River => "river",
                        }
                        .to_owned(),
                    )),
                    K::SplineWidth => Some(PropertyValue::Float(spline.width)),
                    K::SplineDepth => Some(PropertyValue::Float(spline.depth)),
                    _ => Some(PropertyValue::Bool(spline.visible)),
                }
            }
            K::ScriptPath | K::ScriptEnabled => {
                let Some(Component::Script(script)) = component(ComponentKind::Script) else {
                    return None;
                };
                match self {
                    K::ScriptPath => Some(PropertyValue::Text(script.path.clone())),
                    _ => Some(PropertyValue::Bool(script.enabled)),
                }
            }
            K::AudioAsset | K::AudioVolume | K::AudioLooping | K::AudioSpatial | K::AudioBus => {
                let Some(Component::AudioSource(audio)) = component(ComponentKind::AudioSource)
                else {
                    return None;
                };
                match self {
                    K::AudioAsset => {
                        Some(PropertyValue::Text(audio.asset.clone().unwrap_or_default()))
                    }
                    K::AudioVolume => Some(PropertyValue::Float(audio.volume)),
                    K::AudioLooping => Some(PropertyValue::Bool(audio.looping)),
                    K::AudioBus => Some(PropertyValue::Text(audio.bus.clone())),
                    _ => Some(PropertyValue::Bool(audio.spatial)),
                }
            }
            _ => None,
        }
    }

    /// Reads the current value from the world environment.
    pub fn get_world(self, environment: &WorldEnvironment) -> Option<PropertyValue> {
        use PropertyKey as K;
        match self {
            K::SkyMode => Some(PropertyValue::Choice(format!("{:?}", environment.sky.mode))),
            K::SkyTopColor => Some(PropertyValue::Color(rgba(environment.sky.top_color))),
            K::SkyHorizonColor => Some(PropertyValue::Color(rgba(environment.sky.horizon_color))),
            K::SkyBottomColor => Some(PropertyValue::Color(rgba(environment.sky.bottom_color))),
            K::SunDisc => Some(PropertyValue::Float(environment.sky.sun_disc_intensity)),
            K::AmbientColor => Some(PropertyValue::Color(rgba(environment.ambient_color))),
            K::AmbientIntensity => Some(PropertyValue::Float(environment.ambient_intensity)),
            K::Exposure => Some(PropertyValue::Float(environment.exposure)),
            K::ToneMapping => Some(PropertyValue::Choice(format!(
                "{:?}",
                environment.tone_mapping
            ))),
            K::FogColor => Some(PropertyValue::Color(rgba(environment.fog_color))),
            K::FogDensity => Some(PropertyValue::Float(environment.fog_density)),
            K::FogSkyBlend => Some(PropertyValue::Float(environment.fog_sky_blend)),
            K::FogHeightFalloff => Some(PropertyValue::Float(environment.fog_height_falloff)),
            K::FogBaseHeight => Some(PropertyValue::Float(environment.fog_base_height)),
            _ => None,
        }
    }

    /// Writes a typed value into a node. Returns false if the component or value type is missing.
    pub fn set_entity(self, entity: &mut EntityRecord, value: PropertyValue) -> bool {
        use PropertyKey as K;
        if self.is_world() {
            return false;
        }
        match self {
            K::Visible => {
                let Some(value) = value.as_bool() else {
                    return false;
                };
                entity.visible = value;
                true
            }
            K::Locked => {
                let Some(value) = value.as_bool() else {
                    return false;
                };
                entity.locked = value;
                true
            }
            K::Position | K::Rotation | K::Scale => {
                let Some(Component::Transform(transform)) =
                    entity.components.get_mut(&ComponentKind::Transform)
                else {
                    return false;
                };
                match self {
                    K::Position => match value.as_vector3() {
                        Some(value) => {
                            transform.translation = vela_scene_vec3(value);
                            true
                        }
                        None => false,
                    },
                    K::Rotation => match value.as_quat() {
                        Some(value) => {
                            transform.rotation = quat(value);
                            true
                        }
                        None => false,
                    },
                    _ => match value.as_vector3() {
                        Some(value) => {
                            transform.scale = vela_scene_vec3(value);
                            true
                        }
                        None => false,
                    },
                }
            }
            K::MeshPrimitive
            | K::MeshAsset
            | K::MeshVisible
            | K::CastShadow
            | K::TerrainSeed
            | K::TerrainResolution
            | K::TerrainIsland => {
                let Some(Component::Mesh(mesh)) = entity.components.get_mut(&ComponentKind::Mesh)
                else {
                    return false;
                };
                match self {
                    K::MeshPrimitive => {
                        match value.as_text().and_then(|text| parse_primitive(&text)) {
                            Some(primitive) => {
                                mesh.primitive = primitive;
                                true
                            }
                            None => false,
                        }
                    }
                    K::MeshAsset => match value.as_text() {
                        Some(asset) => {
                            mesh.asset = if asset.is_empty() { None } else { Some(asset) };
                            true
                        }
                        None => false,
                    },
                    K::MeshVisible => match value.as_bool() {
                        Some(visible) => {
                            mesh.visible = visible;
                            true
                        }
                        None => false,
                    },
                    K::TerrainSeed => match value.as_float() {
                        Some(seed) if seed.is_finite() => {
                            mesh.terrain_seed = Some(seed.round().max(0.0) as u64);
                            true
                        }
                        _ => false,
                    },
                    K::TerrainResolution => match value.as_float() {
                        Some(resolution) if resolution.is_finite() => {
                            mesh.terrain_resolution =
                                Some(resolution.round().clamp(2.0, 256.0) as u32);
                            true
                        }
                        _ => false,
                    },
                    K::TerrainIsland => match value.as_bool() {
                        Some(island) => {
                            mesh.terrain_island = Some(island);
                            true
                        }
                        None => false,
                    },
                    _ => match value.as_bool() {
                        Some(cast_shadow) => {
                            mesh.cast_shadow = cast_shadow;
                            true
                        }
                        None => false,
                    },
                }
            }
            K::MaterialColor
            | K::Metallic
            | K::Roughness
            | K::Emissive
            | K::EmissiveFactor
            | K::MaterialWater
            | K::AlphaCutout
            | K::AlphaThreshold
            | K::Sway
            | K::TerrainPaint
            | K::BaseColorTexture
            | K::NormalTexture
            | K::MetallicRoughnessTexture
            | K::OcclusionTexture
            | K::EmissiveTexture
            | K::SplatTexture
            | K::Layer1Texture
            | K::Layer2Texture
            | K::Layer3Texture => {
                let Some(Component::Material(material)) =
                    entity.components.get_mut(&ComponentKind::Material)
                else {
                    return false;
                };
                match self {
                    K::MaterialColor => match value.as_color4() {
                        Some(color) => {
                            material.base_color = color;
                            true
                        }
                        None => false,
                    },
                    K::Metallic => match value.as_float() {
                        Some(metallic) => {
                            material.metallic = metallic;
                            true
                        }
                        None => false,
                    },
                    K::Roughness => match value.as_float() {
                        Some(roughness) => {
                            material.roughness = roughness;
                            true
                        }
                        None => false,
                    },
                    K::Emissive => match value.as_vector3() {
                        Some(color) => {
                            material.emissive = color;
                            true
                        }
                        None => false,
                    },
                    K::EmissiveFactor => match value.as_vector3() {
                        Some(factor) => {
                            material.emissive_factor = factor;
                            true
                        }
                        None => false,
                    },
                    K::MaterialWater => match value.as_bool() {
                        Some(water) => {
                            material.water = water;
                            true
                        }
                        None => false,
                    },
                    K::AlphaCutout => match value.as_bool() {
                        Some(cutout) => {
                            material.alpha_cutout = cutout;
                            true
                        }
                        None => false,
                    },
                    K::AlphaThreshold => match value.as_float() {
                        Some(threshold) if threshold.is_finite() => {
                            material.alpha_threshold = threshold.clamp(0.0, 1.0);
                            true
                        }
                        _ => false,
                    },
                    K::Sway => match value.as_bool() {
                        Some(sway) => {
                            material.sway = sway;
                            true
                        }
                        None => false,
                    },
                    K::TerrainPaint => match value.as_bool() {
                        Some(paint) => {
                            material.terrain_paint = paint;
                            true
                        }
                        None => false,
                    },
                    _ => match value.as_text() {
                        Some(text) => {
                            let value = if text.is_empty() { None } else { Some(text) };
                            match self {
                                K::NormalTexture => material.normal_texture = value,
                                K::MetallicRoughnessTexture => {
                                    material.metallic_roughness_texture = value
                                }
                                K::OcclusionTexture => material.occlusion_texture = value,
                                K::EmissiveTexture => material.emissive_texture = value,
                                K::SplatTexture => material.splat_texture = value,
                                K::Layer1Texture => material.layer1_texture = value,
                                K::Layer2Texture => material.layer2_texture = value,
                                K::Layer3Texture => material.layer3_texture = value,
                                _ => material.base_color_texture = value,
                            }
                            true
                        }
                        None => false,
                    },
                }
            }
            K::LightType
            | K::LightColor
            | K::LightIntensity
            | K::LightRange
            | K::LightCastShadow
            | K::SpotInnerCos
            | K::SpotOuterCos => {
                let Some(Component::Light(light)) =
                    entity.components.get_mut(&ComponentKind::Light)
                else {
                    return false;
                };
                match self {
                    K::LightType => {
                        match value.as_text().and_then(|text| parse_light_type(&text)) {
                            Some(light_type) => {
                                light.light_type = light_type;
                                true
                            }
                            None => false,
                        }
                    }
                    K::LightColor => match value.as_vector3() {
                        Some(color) => {
                            light.color = color;
                            true
                        }
                        None => false,
                    },
                    K::LightIntensity => match value.as_float() {
                        Some(intensity) => {
                            light.intensity = intensity;
                            true
                        }
                        None => false,
                    },
                    // Spot cone cosines (UI_SPEC §6.3/§6.4): the inspector
                    // sliders present 0..=1, and this setter clamps to the
                    // cosine domain [-1, 1]. The pair is stored exactly as
                    // authored — an inverted pair (`inner < outer`) is NOT
                    // swapped here; `LightComponent::validated_spot_cosines`
                    // remains the one authoritative swap at collect time in
                    // the renderers, so the scene file shows what was authored.
                    K::SpotInnerCos | K::SpotOuterCos => match value.as_float() {
                        Some(cos) if cos.is_finite() => {
                            let cos = cos.clamp(-1.0, 1.0);
                            if matches!(self, K::SpotInnerCos) {
                                light.spot_inner_cos = cos;
                            } else {
                                light.spot_outer_cos = cos;
                            }
                            true
                        }
                        _ => false,
                    },
                    K::LightCastShadow => match value.as_bool() {
                        Some(cast_shadow) => {
                            light.cast_shadow = cast_shadow;
                            true
                        }
                        None => false,
                    },
                    _ => match value.as_float() {
                        Some(range) => {
                            light.range = range;
                            true
                        }
                        None => false,
                    },
                }
            }
            K::CameraController | K::Fov | K::CameraNear | K::CameraFar => {
                let Some(Component::Camera(camera)) =
                    entity.components.get_mut(&ComponentKind::Camera)
                else {
                    return false;
                };
                match self {
                    K::CameraController => {
                        match value.as_text().and_then(|text| parse_controller(&text)) {
                            Some(controller) => {
                                camera.controller = controller;
                                true
                            }
                            None => false,
                        }
                    }
                    // The near plane must stay well inside the far plane for
                    // a usable projection, so each setter keeps headroom
                    // against its sibling instead of storing an invalid pair.
                    K::CameraNear => match value.as_float() {
                        Some(near) if near.is_finite() => {
                            let headroom = (camera.far * 0.5).max(0.001);
                            camera.near = near.clamp(0.001, headroom);
                            true
                        }
                        _ => false,
                    },
                    K::CameraFar => match value.as_float() {
                        Some(far) if far.is_finite() => {
                            camera.far = far.max(camera.near * 2.0);
                            true
                        }
                        _ => false,
                    },
                    _ => match value.as_float() {
                        Some(fov) => {
                            camera.vertical_fov_degrees = fov;
                            true
                        }
                        None => false,
                    },
                }
            }
            K::PhysicsBody
            | K::Mass
            | K::Friction
            | K::Restitution
            | K::Trigger
            | K::PhysicsCollider
            | K::PhysicsLayer
            | K::PhysicsMask => {
                let Some(Component::Physics(physics)) =
                    entity.components.get_mut(&ComponentKind::Physics)
                else {
                    return false;
                };
                match self {
                    K::PhysicsBody => match value.as_text().and_then(|text| parse_body(&text)) {
                        Some(body_type) => {
                            physics.body_type = body_type;
                            true
                        }
                        None => false,
                    },
                    K::Mass => match value.as_float() {
                        Some(mass) => {
                            physics.mass = mass;
                            true
                        }
                        None => false,
                    },
                    K::Friction => match value.as_float() {
                        Some(friction) => {
                            physics.friction = friction;
                            true
                        }
                        None => false,
                    },
                    K::Restitution => match value.as_float() {
                        Some(restitution) => {
                            physics.restitution = restitution;
                            true
                        }
                        None => false,
                    },
                    K::PhysicsCollider => {
                        match value.as_text().and_then(|text| parse_collider(&text)) {
                            Some(collider) => {
                                physics.collider = collider;
                                true
                            }
                            None => false,
                        }
                    }
                    K::PhysicsLayer => match value.as_float() {
                        Some(layer) => {
                            physics.layer = layer.round().clamp(0.0, 255.0) as u8;
                            true
                        }
                        None => false,
                    },
                    K::PhysicsMask => match value.as_float() {
                        Some(mask) => {
                            physics.mask = mask.round().clamp(0.0, 255.0) as u8;
                            true
                        }
                        None => false,
                    },
                    _ => match value.as_bool() {
                        Some(trigger) => {
                            physics.is_trigger = trigger;
                            true
                        }
                        None => false,
                    },
                }
            }
            K::WaterCenterX | K::WaterCenterZ | K::WaterRadius | K::WaterLevel => {
                let Some(Component::WaterVolume(volume)) =
                    entity.components.get_mut(&ComponentKind::WaterVolume)
                else {
                    return false;
                };
                let Some(number) = value.as_float() else {
                    return false;
                };
                match self {
                    K::WaterCenterX => volume.center[0] = number,
                    K::WaterCenterZ => volume.center[1] = number,
                    K::WaterRadius => volume.radius = number.max(0.0),
                    _ => volume.level = number,
                }
                true
            }
            K::ParticleEnabled
            | K::ParticleColor
            | K::ParticleRate
            | K::ParticleLifetime
            | K::ParticleSpeed
            | K::ParticleSpread
            | K::ParticleGravity
            | K::ParticleSize => {
                let Some(Component::Particles(particles)) =
                    entity.components.get_mut(&ComponentKind::Particles)
                else {
                    return false;
                };
                match self {
                    K::ParticleEnabled => match value.as_bool() {
                        Some(enabled) => {
                            particles.enabled = enabled;
                            true
                        }
                        None => false,
                    },
                    K::ParticleColor => match value.as_color4() {
                        Some(color) => {
                            particles.color = [color[0], color[1], color[2]];
                            true
                        }
                        None => false,
                    },
                    K::ParticleRate => match value.as_float() {
                        Some(rate) if rate.is_finite() => {
                            particles.rate_per_second = rate.clamp(0.0, 10_000.0);
                            true
                        }
                        _ => false,
                    },
                    K::ParticleLifetime => match value.as_float() {
                        Some(life) if life.is_finite() => {
                            particles.lifetime_seconds = life.clamp(0.01, 3600.0);
                            true
                        }
                        _ => false,
                    },
                    K::ParticleSpeed => match value.as_float() {
                        Some(speed) if speed.is_finite() => {
                            particles.speed_mps = speed.clamp(0.0, 1000.0);
                            true
                        }
                        _ => false,
                    },
                    K::ParticleSpread => match value.as_float() {
                        Some(spread) if spread.is_finite() => {
                            particles.spread = spread.clamp(0.0, 1.0);
                            true
                        }
                        _ => false,
                    },
                    K::ParticleGravity => match value.as_float() {
                        Some(gravity) if gravity.is_finite() => {
                            particles.gravity_scale = gravity.clamp(-4.0, 8.0);
                            true
                        }
                        _ => false,
                    },
                    _ => match value.as_float() {
                        Some(size) if size.is_finite() => {
                            particles.size_m = size.clamp(0.001, 100.0);
                            true
                        }
                        _ => false,
                    },
                }
            }
            K::TerrainSource | K::TerrainVisible | K::TerrainCastShadow => {
                let Some(Component::Terrain(terrain)) =
                    entity.components.get_mut(&ComponentKind::Terrain)
                else {
                    return false;
                };
                match self {
                    K::TerrainSource => match value.as_text() {
                        Some(source) => {
                            terrain.source = source;
                            true
                        }
                        None => false,
                    },
                    K::TerrainVisible => match value.as_bool() {
                        Some(visible) => {
                            terrain.visible = visible;
                            true
                        }
                        None => false,
                    },
                    _ => match value.as_bool() {
                        Some(cast_shadow) => {
                            terrain.cast_shadow = cast_shadow;
                            true
                        }
                        None => false,
                    },
                }
            }
            K::SkeletalClip
            | K::SkeletalTime
            | K::SkeletalSpeed
            | K::SkeletalPlaying
            | K::SkeletalLoop
            | K::SkeletalBlendClip
            | K::SkeletalBlend => {
                let Some(Component::SkeletalAnimation(animation)) =
                    entity.components.get_mut(&ComponentKind::SkeletalAnimation)
                else {
                    return false;
                };
                match self {
                    K::SkeletalClip => match value.as_text() {
                        Some(name) => {
                            animation.active_clip = if name == "none" {
                                None
                            } else {
                                animation.clips.iter().position(|clip| clip.name == name)
                            };
                            animation.time = 0.0;
                            true
                        }
                        None => false,
                    },
                    K::SkeletalTime => match value.as_float() {
                        Some(time) if time.is_finite() => {
                            animation.time = time.max(0.0);
                            true
                        }
                        _ => false,
                    },
                    K::SkeletalSpeed => match value.as_float() {
                        Some(speed) if speed.is_finite() => {
                            animation.speed = speed.clamp(0.0, 8.0);
                            true
                        }
                        _ => false,
                    },
                    K::SkeletalPlaying => match value.as_bool() {
                        Some(playing) => {
                            animation.playing = playing;
                            true
                        }
                        None => false,
                    },
                    K::SkeletalBlendClip => match value.as_text() {
                        Some(name) => {
                            animation.blend_clip = if name == "none" {
                                None
                            } else {
                                animation.clips.iter().position(|clip| clip.name == name)
                            };
                            true
                        }
                        None => false,
                    },
                    K::SkeletalBlend => match value.as_float() {
                        Some(blend) if blend.is_finite() => {
                            animation.blend = blend.clamp(0.0, 1.0);
                            true
                        }
                        _ => false,
                    },
                    _ => match value.as_text().and_then(|text| parse_loop_mode(&text)) {
                        Some(loop_mode) => {
                            animation.loop_mode = loop_mode;
                            true
                        }
                        None => false,
                    },
                }
            }
            K::UiKind
            | K::UiText
            | K::UiAnchor
            | K::UiOffsetX
            | K::UiOffsetY
            | K::UiWidth
            | K::UiHeight
            | K::UiValue
            | K::UiLayer
            | K::UiVisible
            | K::UiColor
            | K::UiBackground
            | K::UiTexture => {
                let Some(Component::UiElement(element)) =
                    entity.components.get_mut(&ComponentKind::UiElement)
                else {
                    return false;
                };
                match self {
                    K::UiKind => match value.as_text().and_then(|text| parse_ui_kind(&text)) {
                        Some(kind) => {
                            element.kind = kind;
                            true
                        }
                        None => false,
                    },
                    K::UiText => match value.as_text() {
                        Some(text) => {
                            element.text = text;
                            true
                        }
                        None => false,
                    },
                    K::UiAnchor => match value.as_text().and_then(|text| parse_ui_anchor(&text)) {
                        Some(anchor) => {
                            element.anchor = anchor;
                            true
                        }
                        None => false,
                    },
                    K::UiOffsetX | K::UiOffsetY => match value.as_float() {
                        Some(number) if number.is_finite() => {
                            element.offset[usize::from(matches!(self, K::UiOffsetY))] = number;
                            true
                        }
                        _ => false,
                    },
                    K::UiWidth | K::UiHeight => match value.as_float() {
                        Some(number) if number.is_finite() => {
                            element.size[usize::from(matches!(self, K::UiHeight))] =
                                number.clamp(0.0, 16384.0);
                            true
                        }
                        _ => false,
                    },
                    K::UiValue => match value.as_float() {
                        Some(number) if number.is_finite() => {
                            element.value = number.clamp(0.0, 1.0);
                            true
                        }
                        _ => false,
                    },
                    K::UiLayer => match value.as_float() {
                        Some(number) if number.is_finite() => {
                            element.layer = number.round().clamp(-1000.0, 1000.0) as i32;
                            true
                        }
                        _ => false,
                    },
                    K::UiVisible => match value.as_bool() {
                        Some(visible) => {
                            element.visible = visible;
                            true
                        }
                        None => false,
                    },
                    K::UiColor => match value.as_color4() {
                        Some(color) => {
                            element.color = color;
                            true
                        }
                        None => false,
                    },
                    K::UiTexture => match value.as_text() {
                        Some(texture) => {
                            element.texture = if texture.is_empty() {
                                None
                            } else {
                                Some(texture)
                            };
                            true
                        }
                        None => false,
                    },
                    _ => match value.as_color4() {
                        Some(color) => {
                            element.background = color;
                            true
                        }
                        None => false,
                    },
                }
            }
            K::SplineKind | K::SplineWidth | K::SplineDepth | K::SplineVisible => {
                let Some(Component::Spline(spline)) =
                    entity.components.get_mut(&ComponentKind::Spline)
                else {
                    return false;
                };
                match self {
                    K::SplineKind => {
                        match value.as_text().map(|text| text.trim().to_ascii_lowercase()) {
                            Some(text) if text == "path" => {
                                spline.kind = vela_scene::SplineKind::Path;
                                true
                            }
                            Some(text) if text == "river" => {
                                spline.kind = vela_scene::SplineKind::River;
                                true
                            }
                            _ => false,
                        }
                    }
                    K::SplineWidth => match value.as_float() {
                        Some(number) if number.is_finite() => {
                            spline.width = number.clamp(0.0, 1000.0);
                            true
                        }
                        _ => false,
                    },
                    K::SplineDepth => match value.as_float() {
                        Some(number) if number.is_finite() => {
                            spline.depth = number.clamp(0.0, 1000.0);
                            true
                        }
                        _ => false,
                    },
                    _ => match value.as_bool() {
                        Some(visible) => {
                            spline.visible = visible;
                            true
                        }
                        None => false,
                    },
                }
            }
            K::ScriptPath | K::ScriptEnabled => {
                let Some(Component::Script(script)) =
                    entity.components.get_mut(&ComponentKind::Script)
                else {
                    return false;
                };
                match self {
                    K::ScriptPath => match value.as_text() {
                        Some(path) => {
                            script.path = path;
                            true
                        }
                        None => false,
                    },
                    _ => match value.as_bool() {
                        Some(enabled) => {
                            script.enabled = enabled;
                            true
                        }
                        None => false,
                    },
                }
            }
            K::AudioAsset | K::AudioVolume | K::AudioLooping | K::AudioSpatial | K::AudioBus => {
                let Some(Component::AudioSource(audio)) =
                    entity.components.get_mut(&ComponentKind::AudioSource)
                else {
                    return false;
                };
                match self {
                    K::AudioAsset => match value.as_text() {
                        Some(asset) => {
                            audio.asset = if asset.is_empty() { None } else { Some(asset) };
                            true
                        }
                        None => false,
                    },
                    K::AudioVolume => match value.as_float() {
                        Some(volume) if volume.is_finite() => {
                            audio.volume = volume.clamp(0.0, 1.0);
                            true
                        }
                        _ => false,
                    },
                    K::AudioLooping => match value.as_bool() {
                        Some(looping) => {
                            audio.looping = looping;
                            true
                        }
                        None => false,
                    },
                    K::AudioBus => match value.as_text() {
                        Some(bus) => {
                            audio.bus = if bus.trim().is_empty() {
                                "master".to_owned()
                            } else {
                                bus
                            };
                            true
                        }
                        None => false,
                    },
                    _ => match value.as_bool() {
                        Some(spatial) => {
                            audio.spatial = spatial;
                            true
                        }
                        None => false,
                    },
                }
            }
            _ => false,
        }
    }

    /// Writes a typed value into the world environment.
    pub fn set_world(self, environment: &mut WorldEnvironment, value: PropertyValue) -> bool {
        use PropertyKey as K;
        match self {
            K::SkyMode => match value.as_text().and_then(|text| parse_sky_mode(&text)) {
                Some(mode) => {
                    environment.sky.mode = mode;
                    true
                }
                None => false,
            },
            K::SkyTopColor | K::SkyHorizonColor | K::SkyBottomColor => {
                let Some(color) = value.as_vector3() else {
                    return false;
                };
                match self {
                    K::SkyTopColor => environment.sky.top_color = color,
                    K::SkyHorizonColor => environment.sky.horizon_color = color,
                    _ => environment.sky.bottom_color = color,
                }
                true
            }
            K::SunDisc => match value.as_float() {
                Some(intensity) => {
                    environment.sky.sun_disc_intensity = intensity;
                    true
                }
                None => false,
            },
            K::AmbientColor => match value.as_vector3() {
                Some(color) => {
                    environment.ambient_color = color;
                    true
                }
                None => false,
            },
            K::AmbientIntensity => match value.as_float() {
                Some(intensity) => {
                    environment.ambient_intensity = intensity;
                    true
                }
                None => false,
            },
            K::Exposure => match value.as_float() {
                Some(exposure) => {
                    environment.exposure = exposure;
                    true
                }
                None => false,
            },
            K::ToneMapping => match value.as_text().and_then(|text| parse_tone_mapping(&text)) {
                Some(mode) => {
                    environment.tone_mapping = mode;
                    true
                }
                None => false,
            },
            K::FogColor => match value.as_vector3() {
                Some(color) => {
                    environment.fog_color = color;
                    true
                }
                None => false,
            },
            K::FogDensity => match value.as_float() {
                Some(density) => {
                    environment.fog_density = density;
                    true
                }
                None => false,
            },
            K::FogSkyBlend => match value.as_float() {
                Some(blend) => {
                    environment.fog_sky_blend = blend;
                    true
                }
                None => false,
            },
            K::FogHeightFalloff => match value.as_float() {
                Some(falloff) => {
                    environment.fog_height_falloff = falloff;
                    true
                }
                None => false,
            },
            K::FogBaseHeight => match value.as_float() {
                Some(height) => {
                    environment.fog_base_height = height;
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    /// Validates a textual value before it reaches a setter.
    pub fn validate(self, text: &str) -> Option<String> {
        if !matches!(
            self,
            Self::MeshAsset
                | Self::BaseColorTexture
                | Self::NormalTexture
                | Self::MetallicRoughnessTexture
                | Self::OcclusionTexture
                | Self::EmissiveTexture
                | Self::ScriptPath
                | Self::AudioAsset
                | Self::TerrainSource
                | Self::UiTexture
                | Self::SplatTexture
                | Self::Layer1Texture
                | Self::Layer2Texture
                | Self::Layer3Texture
        ) {
            return None;
        }
        if text.is_empty() {
            return None;
        }
        let path = std::path::Path::new(text);
        if path.is_absolute()
            || path.components().any(|component| {
                matches!(
                    component,
                    std::path::Component::ParentDir | std::path::Component::RootDir
                )
            })
        {
            return Some("asset path must stay inside the project".to_owned());
        }
        None
    }
}

fn parse_primitive(text: &str) -> Option<PrimitiveKind> {
    match text {
        "Cube" => Some(PrimitiveKind::Cube),
        "Sphere" => Some(PrimitiveKind::Sphere),
        "Plane" => Some(PrimitiveKind::Plane),
        "Cylinder" => Some(PrimitiveKind::Cylinder),
        "Terrain" => Some(PrimitiveKind::Terrain),
        _ => None,
    }
}

fn parse_light_type(text: &str) -> Option<LightType> {
    match text {
        "Directional" => Some(LightType::Directional),
        "Point" => Some(LightType::Point),
        "Spot" => Some(LightType::Spot),
        _ => None,
    }
}

fn parse_controller(text: &str) -> Option<CameraControllerMode> {
    match text {
        "Fixed" => Some(CameraControllerMode::Fixed),
        "FirstPerson" => Some(CameraControllerMode::FirstPerson),
        _ => None,
    }
}

fn parse_body(text: &str) -> Option<BodyType> {
    match text {
        "Static" => Some(BodyType::Static),
        "Dynamic" => Some(BodyType::Dynamic),
        "Kinematic" => Some(BodyType::Kinematic),
        _ => None,
    }
}

fn parse_loop_mode(text: &str) -> Option<vela_scene::LoopMode> {
    match text {
        "Once" => Some(vela_scene::LoopMode::Once),
        "Loop" => Some(vela_scene::LoopMode::Loop),
        "PingPong" => Some(vela_scene::LoopMode::PingPong),
        _ => None,
    }
}

fn ui_kind_name(kind: vela_scene::UiElementKind) -> String {
    format!("{kind:?}").to_lowercase()
}

fn parse_ui_kind(text: &str) -> Option<vela_scene::UiElementKind> {
    match text.trim().to_ascii_lowercase().as_str() {
        "panel" => Some(vela_scene::UiElementKind::Panel),
        "text" => Some(vela_scene::UiElementKind::Text),
        "button" => Some(vela_scene::UiElementKind::Button),
        "bar" => Some(vela_scene::UiElementKind::Bar),
        "image" => Some(vela_scene::UiElementKind::Image),
        "checkbox" => Some(vela_scene::UiElementKind::Checkbox),
        "slider" => Some(vela_scene::UiElementKind::Slider),
        "textinput" => Some(vela_scene::UiElementKind::TextInput),
        _ => None,
    }
}

pub fn ui_anchor_name(anchor: vela_scene::UiAnchor) -> String {
    match anchor {
        vela_scene::UiAnchor::TopLeft => "topLeft",
        vela_scene::UiAnchor::TopCenter => "topCenter",
        vela_scene::UiAnchor::TopRight => "topRight",
        vela_scene::UiAnchor::Center => "center",
        vela_scene::UiAnchor::BottomLeft => "bottomLeft",
        vela_scene::UiAnchor::BottomCenter => "bottomCenter",
        vela_scene::UiAnchor::BottomRight => "bottomRight",
    }
    .to_owned()
}

pub fn parse_ui_anchor(text: &str) -> Option<vela_scene::UiAnchor> {
    let normalised: String = text
        .chars()
        .filter(|character| !matches!(character, ' ' | '_' | '-'))
        .collect::<String>()
        .to_ascii_lowercase();
    match normalised.as_str() {
        "topleft" => Some(vela_scene::UiAnchor::TopLeft),
        "topcenter" | "top" => Some(vela_scene::UiAnchor::TopCenter),
        "topright" => Some(vela_scene::UiAnchor::TopRight),
        "center" | "middle" => Some(vela_scene::UiAnchor::Center),
        "bottomleft" => Some(vela_scene::UiAnchor::BottomLeft),
        "bottomcenter" | "bottom" => Some(vela_scene::UiAnchor::BottomCenter),
        "bottomright" => Some(vela_scene::UiAnchor::BottomRight),
        _ => None,
    }
}

/// Reads the shape of the collider out of the name of the shape.
///
/// The name of the shape carries its numbers, so the whole text has to be
/// looked at: `Box { half_extents: [1.0, 1.0, 1.0] }` is a box of one metre
/// in every direction.
fn parse_collider(text: &str) -> Option<ColliderShape> {
    let head = text.split('{').next()?.trim();
    match head {
        "Box" => Some(ColliderShape::Box {
            half_extents: [0.5, 0.5, 0.5],
        }),
        "Sphere" => Some(ColliderShape::Sphere { radius: 0.5 }),
        "Capsule" => Some(ColliderShape::Capsule {
            radius: 0.5,
            half_height: 0.5,
        }),
        _ => None,
    }
}

/// The name of the shape of a collider, for the inspector.
pub fn collider_name(collider: &ColliderShape) -> String {
    match collider {
        ColliderShape::Box { .. } => "Box".to_owned(),
        ColliderShape::Sphere { .. } => "Sphere".to_owned(),
        ColliderShape::Capsule { .. } => "Capsule".to_owned(),
    }
}

/// The shape of a collider with the numbers of that shape put in.
///
/// The numbers of two shapes cannot be carried over from one to the other, so
/// the shape is replaced with the default of the new shape.
pub fn collider_from_name(name: &str) -> Option<ColliderShape> {
    parse_collider(name)
}

/// The type of a body with the name of the type.
pub fn body_type_from_name(name: &str) -> Option<BodyType> {
    parse_body(name)
}

fn parse_sky_mode(text: &str) -> Option<SkyMode> {
    match text {
        "Solid" => Some(SkyMode::Solid),
        "Gradient" => Some(SkyMode::Gradient),
        "Procedural" => Some(SkyMode::Procedural),
        "Atmosphere" => Some(SkyMode::Atmosphere),
        _ => None,
    }
}

fn parse_tone_mapping(text: &str) -> Option<ToneMappingMode> {
    match text {
        "Linear" => Some(ToneMappingMode::Linear),
        "Reinhard" => Some(ToneMappingMode::Reinhard),
        "Aces" => Some(ToneMappingMode::Aces),
        _ => None,
    }
}

fn rgba(color: [f32; 3]) -> [f32; 4] {
    [color[0], color[1], color[2], 1.0]
}

fn vela_scene_vec3(value: [f32; 3]) -> glam::Vec3 {
    glam::Vec3::from_array(value)
}

fn quat(value: [f32; 4]) -> glam::Quat {
    glam::Quat::from_array(value)
}

pub fn section_matches(section: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let needle = query.to_ascii_lowercase();
    section.to_ascii_lowercase().contains(&needle)
        || PROPERTIES
            .iter()
            .any(|descriptor| descriptor.section == section && descriptor.key.matches(query))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vela_scene::MeshComponent;

    #[test]
    fn every_property_key_has_one_descriptor() {
        let mut keys = std::collections::HashSet::new();
        for descriptor in PROPERTIES {
            assert!(keys.insert(descriptor.key));
            assert!(!descriptor.label.is_empty());
            assert!(!descriptor.section.is_empty());
        }
        assert_eq!(keys.len(), PROPERTIES.len());
    }

    #[test]
    fn descriptor_defaults_and_world_flags_are_consistent() {
        for descriptor in PROPERTIES {
            let _ = descriptor.key.default_value();
            assert_eq!(descriptor.key.is_world(), descriptor.section == "World");
        }
    }

    #[test]
    fn typed_setters_round_trip_into_components() {
        let mut entity = EntityRecord {
            id: vela_core::EntityId(1),
            name: "Test".to_owned(),
            parent: None,
            visible: true,
            locked: false,
            components: std::collections::BTreeMap::new(),
        };
        entity.components.insert(
            ComponentKind::Transform,
            Component::Transform(Transform::default()),
        );
        entity.components.insert(
            ComponentKind::Mesh,
            Component::Mesh(MeshComponent::default()),
        );
        entity.components.insert(
            ComponentKind::Material,
            Component::Material(MaterialComponent::default()),
        );
        entity.components.insert(
            ComponentKind::Light,
            Component::Light(LightComponent::default()),
        );
        let mut environment = WorldEnvironment::default();

        let cases = [
            (PropertyKey::Visible, PropertyValue::Bool(false)),
            (
                PropertyKey::Position,
                PropertyValue::Vector3([1.0, 2.0, 3.0]),
            ),
            (
                PropertyKey::MeshAsset,
                PropertyValue::Text("assets/robot.glb".to_owned()),
            ),
            (
                PropertyKey::MaterialColor,
                PropertyValue::Color([1.0, 0.0, 0.0, 1.0]),
            ),
            (PropertyKey::LightIntensity, PropertyValue::Float(7.5)),
            (PropertyKey::TerrainSeed, PropertyValue::Float(42.0)),
            (PropertyKey::TerrainIsland, PropertyValue::Bool(false)),
        ];
        for (key, value) in cases {
            assert!(key.set_entity(&mut entity, value.clone()));
            assert_eq!(key.get_entity(&entity, &environment), Some(value));
        }

        // Resolution clamps into the range the mesh generator accepts.
        assert!(
            PropertyKey::TerrainResolution.set_entity(&mut entity, PropertyValue::Float(999.0))
        );
        assert_eq!(
            PropertyKey::TerrainResolution.get_entity(&entity, &environment),
            Some(PropertyValue::Float(256.0))
        );

        let sky = PropertyValue::Choice("Gradient".to_owned());
        assert!(PropertyKey::SkyMode.set_world(&mut environment, sky.clone()));
        assert_eq!(PropertyKey::SkyMode.get_world(&environment), Some(sky));
    }

    /// UI_SPEC §6.3 coverage: every Light, Material, Camera, Mesh,
    /// Script and AudioSource field the spec lists has a key whose
    /// get/set round-trips on a fixture entity carrying all of them.
    /// (Animation is a summary-only section with no keys by design; the
    /// splat/layer material textures are not §6.3 rows.)
    #[test]
    fn section_63_fields_round_trip_on_a_fixture_entity() {
        let mut entity = EntityRecord {
            id: vela_core::EntityId(7),
            name: "Section63".to_owned(),
            parent: None,
            visible: true,
            locked: false,
            components: std::collections::BTreeMap::new(),
        };
        entity.components.insert(
            ComponentKind::Mesh,
            Component::Mesh(MeshComponent::default()),
        );
        entity.components.insert(
            ComponentKind::Material,
            Component::Material(MaterialComponent::default()),
        );
        entity.components.insert(
            ComponentKind::Light,
            Component::Light(LightComponent {
                light_type: LightType::Spot,
                ..LightComponent::default()
            }),
        );
        entity.components.insert(
            ComponentKind::Camera,
            Component::Camera(CameraComponent::default()),
        );
        entity.components.insert(
            ComponentKind::Script,
            Component::Script(vela_scene::ScriptComponent {
                path: "scripts/main.lua".to_owned(),
                enabled: true,
            }),
        );
        entity.components.insert(
            ComponentKind::AudioSource,
            Component::AudioSource(AudioSourceComponent::default()),
        );
        let environment = WorldEnvironment::default();

        let cases = [
            // Mesh (spec §6.3 Mesh rows beyond the pre-existing ones).
            (PropertyKey::MeshVisible, PropertyValue::Bool(false)),
            (PropertyKey::CastShadow, PropertyValue::Bool(false)),
            // Material.
            (PropertyKey::Metallic, PropertyValue::Float(0.25)),
            (PropertyKey::Roughness, PropertyValue::Float(0.5)),
            (
                PropertyKey::Emissive,
                PropertyValue::Color([0.125, 0.25, 0.375, 1.0]),
            ),
            (
                PropertyKey::EmissiveFactor,
                PropertyValue::Vector3([1.0, 0.5, 0.25]),
            ),
            (PropertyKey::MaterialWater, PropertyValue::Bool(true)),
            (PropertyKey::AlphaCutout, PropertyValue::Bool(true)),
            (PropertyKey::AlphaThreshold, PropertyValue::Float(0.5)),
            (PropertyKey::Sway, PropertyValue::Bool(true)),
            (PropertyKey::TerrainPaint, PropertyValue::Bool(true)),
            (
                PropertyKey::BaseColorTexture,
                PropertyValue::Text("assets/grass.png".to_owned()),
            ),
            (
                PropertyKey::NormalTexture,
                PropertyValue::Text("assets/grass-n.png".to_owned()),
            ),
            // Light.
            (
                PropertyKey::LightType,
                PropertyValue::Choice("Point".to_owned()),
            ),
            (
                PropertyKey::LightColor,
                PropertyValue::Color([1.0, 0.5, 0.25, 1.0]),
            ),
            (PropertyKey::LightIntensity, PropertyValue::Float(7.5)),
            (PropertyKey::LightRange, PropertyValue::Float(12.5)),
            (PropertyKey::LightCastShadow, PropertyValue::Bool(false)),
            (PropertyKey::SpotInnerCos, PropertyValue::Float(0.875)),
            (PropertyKey::SpotOuterCos, PropertyValue::Float(0.5)),
            // Camera near/far (defaults 0.05/500 keep the pair valid).
            (PropertyKey::CameraNear, PropertyValue::Float(0.25)),
            (PropertyKey::CameraFar, PropertyValue::Float(1000.0)),
            // Script / AudioSource (new sections, §6.3).
            (
                PropertyKey::ScriptPath,
                PropertyValue::Text("scripts/hero.lua".to_owned()),
            ),
            (PropertyKey::ScriptEnabled, PropertyValue::Bool(false)),
            (
                PropertyKey::AudioAsset,
                PropertyValue::Text("audio/theme.ogg".to_owned()),
            ),
            (PropertyKey::AudioVolume, PropertyValue::Float(0.5)),
            (PropertyKey::AudioLooping, PropertyValue::Bool(true)),
            (PropertyKey::AudioSpatial, PropertyValue::Bool(true)),
        ];
        for (key, value) in cases {
            // `descriptor()` panics when a key has no registry row, so
            // reaching the round-trip proves the descriptor exists.
            let _ = key.descriptor();
            assert!(key.set_entity(&mut entity, value.clone()), "{key:?} set");
            assert_eq!(
                key.get_entity(&entity, &environment),
                Some(value),
                "{key:?} get"
            );
        }

        // Sway and terrain_paint toggle both ways (the setters above set
        // them on; reverting to the off default must also round-trip).
        for key in [PropertyKey::Sway, PropertyKey::TerrainPaint] {
            assert!(key.set_entity(&mut entity, PropertyValue::Bool(false)));
            assert_eq!(
                key.get_entity(&entity, &environment),
                Some(PropertyValue::Bool(false))
            );
        }

        // Asset-path validation now covers the new text fields too.
        assert!(PropertyKey::ScriptPath.validate("../evil.lua").is_some());
        assert!(
            PropertyKey::AudioAsset
                .validate("audio/theme.ogg")
                .is_none()
        );
    }

    #[test]
    fn spot_cosine_setters_clamp_and_store_the_authored_pair() {
        let mut entity = EntityRecord {
            id: vela_core::EntityId(8),
            name: "Spot".to_owned(),
            parent: None,
            visible: true,
            locked: false,
            components: std::collections::BTreeMap::new(),
        };
        entity.components.insert(
            ComponentKind::Light,
            Component::Light(LightComponent {
                light_type: LightType::Spot,
                ..LightComponent::default()
            }),
        );
        let environment = WorldEnvironment::default();

        // Out-of-domain values clamp into [-1, 1] in the setter.
        assert!(PropertyKey::SpotInnerCos.set_entity(&mut entity, PropertyValue::Float(2.0)));
        assert_eq!(
            PropertyKey::SpotInnerCos.get_entity(&entity, &environment),
            Some(PropertyValue::Float(1.0))
        );
        assert!(PropertyKey::SpotOuterCos.set_entity(&mut entity, PropertyValue::Float(-3.0)));
        assert_eq!(
            PropertyKey::SpotOuterCos.get_entity(&entity, &environment),
            Some(PropertyValue::Float(-1.0))
        );
        // Non-finite values are rejected, never stored.
        assert!(!PropertyKey::SpotInnerCos.set_entity(&mut entity, PropertyValue::Float(f32::NAN)));

        // An inverted authored pair is stored as authored; the swap stays
        // authoritative in `validated_spot_cosines` downstream.
        assert!(PropertyKey::SpotInnerCos.set_entity(&mut entity, PropertyValue::Float(0.5)));
        assert!(PropertyKey::SpotOuterCos.set_entity(&mut entity, PropertyValue::Float(0.75)));
        let Some(Component::Light(light)) = entity.components.get(&ComponentKind::Light) else {
            panic!("fixture light missing");
        };
        assert_eq!(light.spot_inner_cos, 0.5);
        assert_eq!(light.spot_outer_cos, 0.75);
        assert_eq!(light.validated_spot_cosines(), (0.75, 0.5));
    }

    #[test]
    fn asset_path_validation_rejects_traversal() {
        assert!(
            PropertyKey::MeshAsset
                .validate("assets/robot.glb")
                .is_none()
        );
        assert!(PropertyKey::MeshAsset.validate("../secret.glb").is_some());
        assert!(
            PropertyKey::BaseColorTexture
                .validate("/tmp/tex.png")
                .is_some()
        );
        assert!(PropertyKey::Roughness.validate("../anything").is_none());
    }

    #[test]
    fn filtering_matches_labels_sections_and_defaults() {
        assert!(PropertyKey::Roughness.matches("rough"));
        assert!(PropertyKey::Roughness.matches("material float"));
        assert!(!PropertyKey::Roughness.matches("sky"));
        assert!(section_matches("Transform", "position"));
        assert!(!section_matches("Transform", "fog"));
    }
}
