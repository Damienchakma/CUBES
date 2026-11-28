//! Typed property descriptors used by the inspector.
//!
//! Descriptors carry the label, section, editor kind, search text, and a human-readable default.
//! They do not own widget code: the inspector still uses specialised egui widgets for colours,
//! vectors, and enums, but visibility, labels, and revert state come from one registry.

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
    MaterialColor,
    Metallic,
    Roughness,
    Emissive,
    BaseColorTexture,
    LightType,
    LightColor,
    LightIntensity,
    LightRange,
    CameraController,
    Fov,
    PhysicsBody,
    Mass,
    Friction,
    Restitution,
    Trigger,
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
    fn filtering_matches_labels_sections_and_defaults() {
        assert!(PropertyKey::Roughness.matches("rough"));
        assert!(PropertyKey::Roughness.matches("material float"));
        assert!(!PropertyKey::Roughness.matches("sky"));
        assert!(section_matches("Transform", "position"));
        assert!(!section_matches("Transform", "fog"));
    }
}
