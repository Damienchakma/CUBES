//! Serializable scene graph and gameplay component definitions.

mod character;
mod components;
mod environment;
mod scene;

pub use character::{
    CharacterInput, CharacterState, CharacterStep, CharacterTuning, FIRST_PERSON_EYE_HEIGHT,
    GroundSampler, eye_position, max_slope_radians, step_character,
};
pub use components::{
    AudioSourceComponent, BodyType, CameraComponent, CameraControllerMode, ColliderShape,
    Component, ComponentKind, LightComponent, LightType, MaterialComponent, MeshComponent,
    PhysicsComponent, PrimitiveKind, Projection, ScriptComponent, Transform, WaterVolumeComponent,
};
pub use environment::{SkyMode, SkySettings, ToneMappingMode, WorldEnvironment};
pub use scene::{EntityRecord, Scene, SceneError};
