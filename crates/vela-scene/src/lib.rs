//! Serializable scene graph and gameplay component definitions.

mod animation;
mod background_load;
mod binary;
mod character;
mod components;
mod environment;
mod instances;
mod intent;
mod offline;
mod particles;
mod pathtrace;
mod prefab;
mod scene;
mod skeleton;
mod snapshot;
mod spline;
mod terrain;
mod terrain_regions;
mod ui;

pub use animation::{
    AnimatedTransform, AnimationClip, AnimationComponent, AnimationProperty, AnimationTrack,
    Interpolation, Keyframe, LoopMode, advance_animation, euler_degrees_from_quat, fold_time,
    sample_animation, sample_clip, sample_track,
};
pub use background_load::BackgroundSceneLoad;
pub use binary::{BinaryError, decode as decode_binary, encode as encode_binary};
pub use character::{
    CharacterInput, CharacterState, CharacterStep, CharacterTuning, FIRST_PERSON_EYE_HEIGHT,
    GroundSampler, eye_position, max_slope_radians, step_character,
};
pub use components::{
    AudioSourceComponent, BodyType, CameraComponent, CameraControllerMode, ColliderShape,
    Component, ComponentKind, InstancesComponent, JointComponent, JointType, LightComponent,
    LightType, MaterialComponent, MeshComponent, MorphWeightsComponent, ParticleEmitterComponent,
    PhysicsComponent, PrimitiveKind, Projection, RagdollComponent, RagdollComponentMode,
    SPOT_INNER_COS_DEFAULT, SPOT_OUTER_COS_DEFAULT, ScriptComponent, TerrainComponent, Transform,
    WaterVolumeComponent,
};
pub use environment::{
    SkyMode, SkySettings, ToneMappingMode, WorldEnvironment, artistic_preset, artistic_presets,
};
pub use instances::{InstanceExpansion, SceneInstance, expand_instances};
pub use intent::{
    CreateWorldParams, IntentError, IntentSummary, PlaceVillageParams, SetMoodParams, VILLAGE_NAME,
    WORLD_TERRAIN_NAME, canonical_preset_name, create_world, place_village, resolve_mood, set_mood,
};
pub use offline::{
    HdriImage, OfflineRenderError, OfflineRenderJob, OfflineTerrain, SceneCamera, SceneProjection,
    SceneRenderSettings, render_landscape, render_scene, render_scene_hdr,
    render_scene_hdr_with_bvh,
};
pub use particles::{Particle, ParticleSpec, ParticleSystem, ParticleWorld};
pub use pathtrace::{PathTraceAccumulator, PathTracePlan, denoise, psnr, rgba8_pass};
pub use prefab::{append_prefab, collect_subtree};
pub use scene::{ChangedEntities, EntityRecord, Scene, SceneError};
pub use skeleton::{
    AnimationEvent, AnimationState, AnimationStateMachine, AnimationTransition, IkGoal, Joint,
    JointChannel, JointKeyframe, JointProperty, SkeletalAnimationComponent, SkeletalClip, Skeleton,
    TransitionComparison, blend_poses, skin_mesh, skin_vertex, solve_two_bone_ik,
};
pub use snapshot::{
    Bvh, BvhStats, RayHit, SceneSnapshot, SnapshotDirectionalLight, SnapshotEnvironment,
    SnapshotImage, SnapshotMaterial, SnapshotMaterialOverride, SnapshotMeshData,
    SnapshotMeshProvider, SnapshotMorphTarget, SnapshotPointLight, SnapshotSpotLight,
    SnapshotStats, SnapshotTerrainChunk, SnapshotTextureRefs, SnapshotTextureSet, SnapshotTriangle,
    SnapshotWaterVolume, snapshot_from_scene,
};
pub use spline::{RibbonMesh, Spline, SplineComponent, SplineInterpolation, SplineKind};
pub use terrain::{
    ScatterPlacement, TerrainParams, apply_brush, apply_smooth, effective_heightfield,
    erode_deltas, generate_heightfield, sample_heightfield, scatter_placements,
};
pub use terrain_regions::{
    TERRAIN_MAX_LOD, TERRAIN_MAX_QUAD_LEVEL, TERRAIN_REGION_CELLS, TERRAIN_REGION_EXTENSION,
    TERRAIN_REGION_VERTICES, TerrainChunkMesh, TerrainChunkSelection, TerrainEdit, TerrainLodKey,
    TerrainRegion, TerrainRegionCoord, TerrainStorage, height_to_u16, lod_for_distance,
    lod_with_hysteresis, terrain_directory_fingerprint, u16_to_height,
};
pub use ui::{UiAnchor, UiElementComponent, UiElementKind};
