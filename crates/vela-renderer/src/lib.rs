//! Hardware-accelerated wgpu renderer for CUBES.

mod ao;
mod backend;
mod camera;
mod culling;
mod display;
mod fbx;
mod foliage;
mod gltf;
mod ibl;
mod instance_batch;
mod ktx2;
mod lod;
mod mesh;
mod model;
mod obj;
mod post;
mod renderer;
mod scene_adapter;
mod shadow;
mod snapshot_provider;
mod terrain_paint;
mod terrain_stream;
mod timestamps;
mod wind;

#[cfg(test)]
mod shader_validation;

pub use ao::{AoSettings, AoTargets, octahedral_decode, octahedral_encode};
pub use backend::{AdapterReport, BackendPolicy, GpuContext, GraphicsCapabilities, RendererError};
pub use camera::{Camera, CameraProjection};
pub use culling::{
    GRASS_DISTANCE, VEGETATION_FULL_DISTANCE, VEGETATION_MIN_DENSITY, is_outside_view_cone,
    is_visible, keep_vegetation, vegetation_density,
};
pub use display::ImageDisplay;
pub use fbx::{FbxNode, FbxValue, is_fbx, load_fbx_scene, parse_fbx};
pub use foliage::{ATLAS_INSET, atlas_cell_uv, billboard_corners, card_uvs};
pub use gltf::{
    ImportedMaterial, ImportedMesh, ImportedPrimitive, ImportedScene, ImportedSkin,
    ImportedTexture, gltf_primitive_count, load_gltf_mesh, load_gltf_primitive, load_gltf_scene,
    split_asset_key,
};
pub use ibl::{
    BRDF_SIZE, IRRADIANCE_SIZE, IblCube, IblMaps, PREFILTER_MIPS, PREFILTER_SIZE, SKY_CUBE_SIZE,
};
pub use instance_batch::{InstanceBatch, SIDECAR_MAGIC, SIDECAR_VERSION, frustum_planes};
pub use ktx2::{Ktx2Image, decode_ktx2, decode_texture_file, is_ktx2, tone_map_hdr};
pub use lod::{decimate, lod_asset_key, lod_level_for_distance, lod_mesh, triangle_count};
pub use mesh::{
    MORPH_GPU_TARGETS, Mesh, MeshData, MorphTarget, Vertex, morph_delta_data, spline_ribbon,
    spline_ribbon_key, terrain_mesh, terrain_mesh_with_deltas, write_gltf, write_obj,
};
pub use model::{is_obj, load_model_primitive, model_primitive_count};
pub use obj::{load_obj_scene, parse_obj};
pub use post::{
    CaptureError, CapturedFrame, CapturedHdrFrame, HDR_FORMAT, PostProcessor, PostTarget,
    capture_hdr_texture, capture_rgba8_texture, capture_texture,
};
pub use renderer::{
    MAX_TEXTURE_VRAM_BYTES, MAX_UNIQUE_MESHES, MAX_UNIQUE_TEXTURES, MaterialTextures, OverlayLine,
    RenderInstance, RenderMetrics, SceneRenderer, TerrainMeshParams, Viewport, write_rgba_png,
};
pub use scene_adapter::{
    DirectionalLight, MAX_DYNAMIC_LIGHTS, MAX_POINT_LIGHTS, MAX_SPOT_LIGHTS, PointLight,
    SceneRenderContext, SpotLight, camera_from_entity, directional_light_from_entity,
    point_light_attenuation, point_light_from_entity, scene_camera, scene_directional_light,
    scene_point_lights, scene_spot_lights, select_dynamic_lights, select_point_lights,
    spot_cone_factor, spot_light_from_entity, terrain_paint_from_material, wind_from_material,
};
pub use shadow::{
    CASCADE_COUNT, Cascade, SceneBounds, cascade_projection, cascade_reaches, cascade_splits,
    frustum_corners,
};
pub use snapshot_provider::ProjectMeshProvider;
pub use terrain_paint::{terrain_paint_color, terrain_slope};
pub use terrain_stream::{
    DEFAULT_RELOAD_INTERVAL, DEFAULT_RESIDENT_CHUNKS, TERRAIN_SPLAT_RESOLUTION, TerrainChunkDraw,
    TerrainChunkStreamer, TerrainFrame, TerrainMeshUpload, TerrainSplatUpload,
    terrain_render_instance,
};
pub use timestamps::{GpuTimestamps, TIMESTAMP_COUNT, TimestampQueries};
pub use wind::{vegetation_wind, vegetation_wind_for, wind_height_for};
