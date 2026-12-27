use crate::camera::Camera;
use crate::instance_batch::{frustum_planes, sphere_reaches_ortho_cascade};
use crate::mesh::{Mesh, MeshData, Vertex};
use crate::post::HDR_FORMAT;
use crate::scene_adapter::{
    MAX_POINT_LIGHTS, MAX_SPOT_LIGHTS, PointLight, SceneRenderContext, SpotLight,
    select_dynamic_lights,
};
use crate::shadow::{
    CASCADE_COUNT, Cascade, SceneBounds, cascade_projection, cascade_reaches, cascade_splits,
    frustum_corners,
};
use glam::{Mat4, Vec2, Vec3};
use std::collections::HashMap;
use vela_scene::{PrimitiveKind, SkyMode, ToneMappingMode};
use wgpu::util::DeviceExt;

const GRID_SIZE: i32 = 10;

/// The margin of a shadow in world metres.
///
/// The shadow of a surface is lifted a little away from it, so that the surface
/// does not shadow itself.
const SHADOW_WORLD_MARGIN: f32 = 0.03;

/// The distance at which the shadow map starts.
///
/// A shadow map that starts a few centimetres in front of the camera spends its
/// detail on the inside of the head of the player.
const SHADOW_MIN_DISTANCE: f32 = 0.5;

/// The default distance at which the shadows reach, in metres.
///
/// The far plane of a camera can be a kilometre, but a shadow map that reaches
/// that far has a texel of a metre and the shadow of a tree is a blob. The
/// shadows therefore stop at a distance where they are still worth drawing, and
/// they fade away over the last fifth of it. Projects carry their own reach in
/// `RenderSettings::shadow_distance` (see `vela-core`); this constant is the
/// reach they default to, and the fallback for a non-finite value.
const SHADOW_DISTANCE: f32 = 300.0;

/// The most point lights that cast a shadow at once: each one is a cube (six
/// faces), so this is the memory and draw cost cap. The nearest casting
/// lights win.
const MAX_SHADOW_POINT_LIGHTS: usize = 4;

/// The near plane of a point shadow cube, in metres.
const POINT_SHADOW_NEAR: f32 = 0.05;

/// The depth bias of a point shadow comparison, in normalised cube depth.
const POINT_SHADOW_BIAS: f32 = 0.0025;

/// One point light's cube shadow for this frame.
struct PointShadow {
    /// Index of the light among the packed point lights.
    light: usize,
    /// The light's world position.
    position: Vec3,
    /// The six face view-projections (+x, -x, +y, -y, +z, -z).
    matrices: [Mat4; 6],
    /// The far plane (the light's range).
    far: f32,
}

/// The six face view-projections of a point light at `position`.
fn point_shadow_matrices(position: Vec3, far: f32) -> [Mat4; 6] {
    use glam::camera::rh;
    let projection =
        rh::proj::directx::perspective(90f32.to_radians(), 1.0, POINT_SHADOW_NEAR, far);
    // The cube face order and orientation of the graphics APIs: each face
    // must be rendered with the up vector the cube sampler assumes, or its
    // content is rotated within the face.
    let faces = [
        (Vec3::X, Vec3::NEG_Y),
        (Vec3::NEG_X, Vec3::NEG_Y),
        (Vec3::Y, Vec3::Z),
        (Vec3::NEG_Y, Vec3::NEG_Z),
        (Vec3::Z, Vec3::NEG_Y),
        (Vec3::NEG_Z, Vec3::NEG_Y),
    ];
    faces.map(|(direction, up)| {
        projection * rh::view::look_at_mat4(position, position + direction, up)
    })
}

/// Chooses the nearest shadow-casting point lights (the packed order is
/// nearest first) and builds their cube matrices.
fn plan_point_shadows(lights: &[PointLight]) -> Vec<PointShadow> {
    let mut shadows = Vec::new();
    for (index, light) in lights.iter().enumerate() {
        if shadows.len() >= MAX_SHADOW_POINT_LIGHTS {
            break;
        }
        if !light.cast_shadow || !(light.range.is_finite() && light.range > POINT_SHADOW_NEAR * 2.0)
        {
            continue;
        }
        shadows.push(PointShadow {
            light: index,
            position: light.position,
            matrices: point_shadow_matrices(light.position, light.range),
            far: light.range,
        });
    }
    shadows
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    view_projection: [[f32; 4]; 4],
    inverse_view_projection: [[f32; 4]; 4],
    /// The matrices of the cascades of the shadow map.
    light_view_projection_0: [[f32; 4]; 4],
    light_view_projection_1: [[f32; 4]; 4],
    light_view_projection_2: [[f32; 4]; 4],
    camera_position: [f32; 4],
    /// The direction the camera looks at.
    ///
    /// The cascades are split along the view, so the shader has to know how deep
    /// a fragment is in the view and not how far it is from the camera.
    camera_forward: [f32; 4],
    light_direction: [f32; 4],
    light_color: [f32; 4],
    ambient_color: [f32; 4],
    sky_solid_color: [f32; 4],
    sky_top_color: [f32; 4],
    sky_horizon_color: [f32; 4],
    sky_bottom_color: [f32; 4],
    environment_params: [f32; 4],
    render_params: [f32; 4],
    fog_color: [f32; 4],
    /// x = elapsed seconds; yzw are padding to keep the struct 16-byte aligned.
    time_seconds: [f32; 4],
    /// The parameters of the atmosphere sky.
    ///
    /// x = the coverage of the clouds, y = the strength of the scattering, z = the
    /// asymmetry of the Mie scattering, w = the brightness of the clouds away from the
    /// sun.
    atmosphere_params: [f32; 4],
    /// The parameters of the distance fog.
    ///
    /// x = how quickly the fog thins out with the height, y = the height where it starts
    /// to thin out, z = how much of the fog takes the colour of the sky.
    fog_params: [f32; 4],
    /// The parameters of the image based lighting.
    ///
    /// x = how much of the environment light is used, y = the number of mip levels of
    /// the prefiltered map minus one.
    ibl_params: [f32; 4],
    /// The parameters of the cascades of the shadow map.
    ///
    /// x = the distance where the first cascade ends, y = the distance where the
    /// second one ends, z = the number of cascades, w = the distance where the
    /// shadows stop.
    shadow_params: [f32; 4],
    /// The depth range of the cascades of the shadow map.
    ///
    /// The bias of a shadow is a part of the depth of the map, so it has to
    /// shrink when the depth range of the map grows. A bias that is right for
    /// the near cascade would lift the shadow off the ground by metres in the
    /// far one. The three values are the depth ranges of the three cascades.
    cascade_params: [f32; 4],
    /// The size of a texel of the cascades of the shadow map.
    ///
    /// A texel of the far cascade covers many metres, so the shadow needs a
    /// bigger margin there than in the near cascade. The three values are the
    /// sizes of a texel of the three cascades, in world metres.
    cascade_offsets: [f32; 4],
    /// The parameters of the ambient occlusion and of the screen-space
    /// reflections.
    ///
    /// x = how far the occlusion search reaches, in metres, y = how much the
    /// occlusion darkens the ambient light, z = the number of points the
    /// search takes in the hemisphere above every pixel, w = screen-space
    /// reflections usable this frame (1.0 or 0.0). The w component is the
    /// successor of the old `ao_params.w`: it reports SSR readiness alone
    /// and does not follow the ambient occlusion toggle.
    ao_ssr_params: [f32; 4],
    /// The size of the picture.
    ///
    /// x = the width in pixels, y = the height in pixels, z = one divided by
    /// the width, w = one divided by the height.
    screen_params: [f32; 4],
    /// How many point lights are packed in `point_lights` (x) and how many
    /// spot lights are packed in `spot_lights` (y); the rest is padding.
    /// Points and spots share one combined budget of the nearest lights
    /// to the camera, chosen in `prepare`.
    point_light_params: [f32; 4],
    /// The packed point lights, two vectors per light: `position` in metres
    /// with the light's range in w, then the colour with the intensity in w.
    /// Unused slots are zero, which the shader reads as no light.
    point_lights: [[f32; 4]; MAX_POINT_LIGHTS * 2],
    /// The packed spot lights, four vectors per light: position with range
    /// in w, colour with intensity in w, direction with the inner cone
    /// cosine in w, then the outer cone cosine in x (a spot needs thirteen
    /// scalars, one more than three vectors hold; see `globals.wgsl`).
    /// Unused slots are zero.
    spot_lights: [[f32; 4]; MAX_SPOT_LIGHTS * 4],
    /// One entry per packed point light: the cube layer of its shadow (or
    /// -1), the cube's far plane and the depth bias.
    point_shadow_layers: [[f32; 4]; MAX_POINT_LIGHTS],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct InstanceVertex {
    model: [[f32; 4]; 4],
    base_color: [f32; 4],
    material: [f32; 4],
    emissive_factor: [f32; 4],
    splat_mode: f32,
    water_mode: f32,
    /// The sway of the top of the mesh in world metres; zero disables the wind.
    wind: f32,
    /// The world height of the mesh, used to normalise the height of the vertex.
    wind_height: f32,
    /// The colour of the light that the surface gives off by itself. The map
    /// term of the emissive (`emissive_factor` times the emissive texture) is
    /// separate: this colour lights the surface even without a map.
    emissive_color: [f32; 4],
    /// Terrain band normalisation for chunked terrain: (base height, height
    /// range). A zero range keeps the legacy model-derived bands.
    terrain_bands: [f32; 2],
    /// First matrix of this instance in the joint palette. Only read when
    /// the mesh has skinning weights.
    joint_offset: u32,
    /// Blend-shape weights (four supported targets).
    morph_weights: [f32; 4],
    /// 1.0 draws the mesh as a camera-facing billboard (an impostor quad).
    billboard: f32,
}

/// The PBR map set bound to one material. Missing maps use neutral defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct MaterialTextures {
    pub base_color: Option<String>,
    pub normal: Option<String>,
    pub metallic_roughness: Option<String>,
    pub occlusion: Option<String>,
    pub emissive: Option<String>,
    pub splat: Option<String>,
    pub layer1: Option<String>,
    pub layer2: Option<String>,
    pub layer3: Option<String>,
}

/// The generation parameters of one terrain mesh variant.
///
/// Two entities whose terrain parameters differ draw different generated
/// meshes; identical parameters share one uploaded mesh.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TerrainMeshParams {
    pub seed: u64,
    pub resolution: u32,
    pub island: bool,
    /// Hash of the sculpted delta grid (0 = untouched), so every sculpted
    /// state uploads as its own mesh variant instead of overwriting others.
    pub overrides_hash: u64,
}

impl TerrainMeshParams {
    pub fn canonical() -> Self {
        Self {
            seed: 1337,
            resolution: 48,
            island: true,
            overrides_hash: 0,
        }
    }

    /// FNV-1a hash of a delta grid's bit patterns; 0 for an empty grid.
    pub fn hash_deltas(deltas: &[f32]) -> u64 {
        if deltas.is_empty() {
            return 0;
        }
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for delta in deltas {
            let bits = if delta.is_finite() {
                delta.to_bits() as u64
            } else {
                0
            };
            hash ^= bits;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        // Never 0 for a real grid: 0 is reserved for "untouched".
        if hash == 0 { 1 } else { hash }
    }

    fn scene_params(&self) -> vela_scene::TerrainParams {
        vela_scene::TerrainParams {
            // Seed 0 is a legitimate explicit seed and must generate seed
            // 0's terrain everywhere; only resolution 0 means "unset".
            seed: self.seed,
            resolution: if self.resolution == 0 {
                48
            } else {
                self.resolution
            },
            size_m: 2.0,
            mountain_height_m: 0.42,
            island: self.island,
        }
        .validated()
    }

    pub fn from_mesh_component(mesh: &vela_scene::MeshComponent) -> Self {
        let params = mesh.terrain_params();
        Self {
            seed: params.seed,
            resolution: params.resolution,
            island: params.island,
            overrides_hash: Self::hash_deltas(&mesh.terrain_deltas),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MeshKey {
    Primitive(PrimitiveKind),
    /// A decimated variant of a primitive for distant instances.
    PrimitiveLod(PrimitiveKind, u32),
    Asset(String),
    Terrain(TerrainMeshParams),
}

impl MeshKey {
    fn label(&self) -> String {
        match self {
            Self::Primitive(kind) => format!("{kind:?}"),
            Self::PrimitiveLod(kind, level) => format!("{kind:?}@lod{level}"),
            Self::Asset(path) => path.clone(),
            Self::Terrain(params) => {
                format!(
                    "terrain:{}:{}:{}:{}",
                    params.seed, params.resolution, params.island, params.overrides_hash
                )
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct RenderInstance {
    pub primitive: PrimitiveKind,
    /// Generation parameters for a `Terrain` primitive; `None` draws the
    /// canonical primitive mesh.
    pub terrain: Option<TerrainMeshParams>,
    /// Sculpted height deltas for a terrain instance, matching its
    /// parameter resolution. `None` (or empty) is the untouched surface.
    pub terrain_overrides: Option<std::sync::Arc<[f32]>>,
    pub asset: Option<String>,
    pub texture: Option<String>,
    pub model: Mat4,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    /// The colour of the light that the surface gives off by itself. Every
    /// channel reaches the shader, so a scene can light itself green or blue.
    pub emissive_color: [f32; 3],
    pub cast_shadow: bool,
    /// Full glTF PBR map set. `texture` is kept as the base-colour alias for older callers.
    pub maps: MaterialTextures,
    pub emissive_factor: [f32; 3],
    pub alpha_cutout: bool,
    pub alpha_threshold: f32,
    pub splat_blend: bool,
    /// Render this surface with the animated water shader and alpha blending.
    pub water: bool,
    /// The sway of the top of the mesh in world metres. Zero keeps the mesh still.
    pub wind: f32,
    /// The world height of the mesh. The wind grows with the height above the base of
    /// the instance, so this is what turns the sway into a bend.
    pub wind_height: f32,
    /// Paint this surface as terrain in the scene shader (rock on steeps,
    /// snow near the sheet top, over the authored colour). Threaded from
    /// the material's `terrain_paint` flag by both hosts; `false` leaves
    /// the surface exactly as authored.
    pub terrain_paint: bool,
    /// Terrain band normalisation for chunked terrain: (base height, height
    /// range) of the terrain's relief. `[0, 0]` keeps the legacy bands
    /// derived from the instance model matrix.
    pub terrain_bands: [f32; 2],
    /// Blend-shape weights of the instance's mesh (four supported targets).
    /// All zero on a mesh without blend shapes.
    pub morph_weights: [f32; 4],
    /// Draw the mesh as a camera-facing billboard (an impostor quad).
    pub billboard: bool,
    /// The requested primitive LOD (0 = full detail). Ignored for asset
    /// meshes, which pick their own variant by key.
    pub lod: u32,
    /// The skinning palette of this instance (world * inverse bind per
    /// joint). `None` draws the mesh rigid, as its vertices were authored.
    pub joints: Option<std::sync::Arc<[Mat4]>>,
    /// Pre-posed instances of this same entity, expanded at draw time.
    ///
    /// Set for entities whose mesh is the prototype of a large scatter
    /// (a whole forest): the renderer then draws `instances` copies of the
    /// mesh with per-instance frustum culling instead of the entity's own
    /// single transform. The entity's own `model` still applies on top,
    /// which is what allows a batch to be moved as one object.
    pub instances: Option<std::sync::Arc<crate::instance_batch::InstanceBatch>>,
}

impl Default for RenderInstance {
    fn default() -> Self {
        Self {
            primitive: PrimitiveKind::default(),
            terrain: None,
            terrain_overrides: None,
            asset: None,
            texture: None,
            model: Mat4::IDENTITY,
            base_color: [1.0; 4],
            metallic: 0.0,
            roughness: 0.65,
            emissive_color: [0.0; 3],
            cast_shadow: true,
            maps: MaterialTextures::default(),
            emissive_factor: [0.0; 3],
            alpha_cutout: false,
            alpha_threshold: 0.35,
            splat_blend: false,
            water: false,
            wind: 0.0,
            wind_height: 0.0,
            terrain_paint: false,
            terrain_bands: [0.0; 2],
            morph_weights: [0.0; 4],
            billboard: false,
            lod: 0,
            joints: None,
            instances: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct BatchKey {
    mesh: MeshKey,
    /// Index into the frame's interned materials (`SceneRenderer::frame_materials`).
    /// Interning keeps the key small: cloning and hashing nine texture paths per
    /// shadow cascade was the bulk of the submission cost on a dense forest.
    material: u32,
    double_sided: bool,
    water: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RenderMetrics {
    pub draw_calls: u32,
    pub shadow_draw_calls: u32,
    /// Triangles submitted this frame, including every instance of a batch.
    /// A full forest easily exceeds `u32::MAX` triangles per frame.
    pub triangles: u64,
    pub instances: u32,
}

/// What the renderer knows about the last write into an instance buffer.
///
/// The buffer is written again when the bytes differ from the bytes of the last
/// write. The last write is kept and compared exactly: hashing a megabyte of
/// instance vertices every frame cost more than the rest of the upload, and a
/// byte comparison cannot skip a write on a hash collision.
#[derive(Clone, Debug, Default)]
struct UploadState {
    /// The bytes of the last write.
    last: Vec<u8>,
}

impl UploadState {
    /// Returns true when the bytes have to be written into the buffer.
    ///
    /// The buffer is also written when it was made bigger, because a new buffer
    /// holds nothing but zeros.
    fn needs_write(&self, bytes: &[u8], resized: bool) -> bool {
        resized || self.last != bytes
    }

    /// Remembers the bytes of a write.
    fn remember(&mut self, bytes: &[u8]) {
        self.last.clear();
        self.last.extend_from_slice(bytes);
    }
}

/// The hash of a block of bytes.
///
/// This is the same hash that the scene uses for the sky, so it is already in the
/// code and it is fast enough to run over a whole instance buffer every frame.
fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Packs the selected dynamic lights into the layouts the `Globals`
/// block carries. Points keep their exact two-vectors-per-light layout
/// (world position with range in w, colour with intensity in w), so a
/// point-only scene packs — and shades — bit-identically to before spot
/// lights existed. Spots pack four vectors per light (see `Globals`):
/// position/range, colour/intensity, direction/inner cosine, outer
/// cosine in x. The header counts points in x and spots in y. More
/// lights than a kind's capacity are dropped (the combined selection
/// already caps the total, so this is only a guard), and unused slots
/// stay zero.
fn pack_dynamic_lights(
    points: &[PointLight],
    spots: &[SpotLight],
) -> (
    [f32; 4],
    [[f32; 4]; MAX_POINT_LIGHTS * 2],
    [[f32; 4]; MAX_SPOT_LIGHTS * 4],
) {
    let mut packed_points = [[0.0; 4]; MAX_POINT_LIGHTS * 2];
    let point_count = points.len().min(MAX_POINT_LIGHTS);
    for (index, light) in points.iter().take(point_count).enumerate() {
        packed_points[index * 2] = [
            light.position.x,
            light.position.y,
            light.position.z,
            light.range,
        ];
        packed_points[index * 2 + 1] = [
            light.color[0],
            light.color[1],
            light.color[2],
            light.intensity,
        ];
    }
    let mut packed_spots = [[0.0; 4]; MAX_SPOT_LIGHTS * 4];
    let spot_count = spots.len().min(MAX_SPOT_LIGHTS);
    for (index, light) in spots.iter().take(spot_count).enumerate() {
        packed_spots[index * 4] = [
            light.position.x,
            light.position.y,
            light.position.z,
            light.range,
        ];
        packed_spots[index * 4 + 1] = [
            light.color[0],
            light.color[1],
            light.color[2],
            light.intensity,
        ];
        packed_spots[index * 4 + 2] = [
            light.direction.x,
            light.direction.y,
            light.direction.z,
            light.spot_inner_cos,
        ];
        packed_spots[index * 4 + 3] = [light.spot_outer_cos, 0.0, 0.0, 0.0];
    }
    (
        [point_count as f32, spot_count as f32, 0.0, 0.0],
        packed_points,
        packed_spots,
    )
}

struct MeshGpu {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    local_min: [f32; 3],
    local_max: [f32; 3],
    /// Blend-shape deltas of a morphing mesh (group 6 of the scene pass).
    morph_bind_group: Option<wgpu::BindGroup>,
}

/// What a texture was uploaded as, so a hot reload can reuse it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TextureSettings {
    srgb: bool,
    mipmaps: bool,
    preserve_alpha: bool,
    /// Approximate VRAM bytes (the mip chain included).
    bytes: u64,
}

/// Upper bound on the number of distinct uploaded meshes.
///
/// A scene that references the same GLB from many entities must upload it once. If a bug
/// uploads one copy per entity, the driver eventually exhausts device memory and the GPU
/// resets (TDR). This cap turns that failure into a logged, recoverable error long before
/// the driver is pushed into a reset.
pub const MAX_UNIQUE_MESHES: usize = 4096;

/// Upper bound on the number of distinct uploaded textures.
pub const MAX_UNIQUE_TEXTURES: usize = 8192;

/// Approximate VRAM budget for uploaded textures, in bytes.
///
/// Deliberately conservative: it leaves headroom for render targets, shadow maps and
/// driver allocations on a 8 GB card.
pub const MAX_TEXTURE_VRAM_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// A single line drawn in the 3D overlay pass, in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayLine {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub color: [f32; 4],
}

/// The part of the picture that is drawn.
///
/// The editor draws its viewport into a corner of the window, so the picture is
/// not always the whole window. The depth that the ambient occlusion reads has
/// to be drawn in the same place as the picture, or the occlusion would belong
/// to a different image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Viewport {
    /// The whole picture.
    pub const fn full(width: u32, height: u32) -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: width as f32,
            height: height as f32,
        }
    }
}

/// The previous frame's finished colour, kept so the water can march its
/// reflection ray against the current depth and read the colour it hits.
///
/// The colour comes from last frame because a fragment cannot sample the
/// target it is writing. One frame of lag is the standard price of
/// screen-space reflections; the confidence fade at the screen edges is what
/// keeps that lag from becoming visible swimming.
struct SsrHistory {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
}

/// Whether the two inputs of screen-space reflection are ready at the size
/// of the picture. Pure, so the enable logic can be unit-tested without a
/// GPU: the truth table is in the tests at the end of this file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SsrReadiness {
    /// The history holds at least one finished frame of colour.
    history_ready: bool,
    /// A prepass depth texture exists at the size of the picture.
    depth_at_size: bool,
    /// The history texture exists at the size of the picture.
    history_at_size: bool,
}

impl SsrReadiness {
    fn usable(self) -> bool {
        self.history_ready && self.depth_at_size && self.history_at_size
    }
}

/// The value forwarded to the shader in `ao_ssr_params.w`.
///
/// The ambient occlusion toggle is an input only to prove it is not one:
/// reflections follow the readiness of their own inputs, in both AO modes
/// alike. Keeping the toggle in the signature makes the old coupling
/// (AO off forced this to zero) impossible to reintroduce by accident —
/// the value simply never reads it.
fn ssr_enable_value(_ambient_occlusion_enabled: bool, readiness: SsrReadiness) -> f32 {
    if readiness.usable() { 1.0 } else { 0.0 }
}

/// Which texture the water marches its reflection ray against.
///
/// Both modes use the prepass depth, and that is deliberate. The scene
/// pass's own depth texture cannot be the source: in both hosts it is
/// created with `RENDER_ATTACHMENT` only, it carries the scene sample
/// count (so a multisampled view cannot enter this non-multisampled
/// binding), and a fragment may not read the attachment of the pass it is
/// writing. The prepass depth holds the same content instead — the same
/// vertex shader (wind included), the same non-water batches, the same
/// viewport and projection, cleared to 1.0 — in a single-sample
/// `Depth32Float` texture that is legal to sample in the scene pass. When
/// the occlusion is on the hosts draw it as part of the occlusion prepass;
/// when it is off they draw only the depth (see `render_depth_prepass`), so
/// the march never needs a copy and never samples a stand-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SsrDepthSource {
    /// The depth written by the (occlusion) prepass this frame.
    PrepassDepth,
}

fn ssr_depth_source(_ambient_occlusion_enabled: bool) -> SsrDepthSource {
    SsrDepthSource::PrepassDepth
}

/// Which version of bind group 4 the scene pass binds.
///
/// Group 4 carries the occlusion, the SSR depth and the SSR history in one
/// layout. With the occlusion on, the occlusion group wins. With it off,
/// the SSR group (white occlusion stand-in, fresh prepass depth, history)
/// wins when this frame's depth prepass actually ran; otherwise the inert
/// white group stands in for everything, as before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group4Choice {
    /// Occlusion computed: blurred occlusion + prepass depth + history.
    OcclusionRead,
    /// Occlusion off, reflections on: white stand-in + prepass depth +
    /// history.
    SsrRead,
    /// Neither: every binding is an inert stand-in.
    White,
}

fn group4_choice(
    ambient_occlusion_enabled: bool,
    occlusion_read_ready: bool,
    depth_prepass_rendered: bool,
    ssr_read_ready: bool,
) -> Group4Choice {
    if ambient_occlusion_enabled && occlusion_read_ready {
        Group4Choice::OcclusionRead
    } else if depth_prepass_rendered && ssr_read_ready {
        Group4Choice::SsrRead
    } else {
        Group4Choice::White
    }
}

pub struct SceneRenderer {
    /// When rendering into an HDR target, skip the scene shader's tonemap/gamma.
    target_is_hdr: bool,
    /// The format the scene pass renders into; the SSR history matches it so
    /// a texture-to-texture copy can refresh the history each frame.
    color_format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    cutout_pipeline: wgpu::RenderPipeline,
    water_pipeline: wgpu::RenderPipeline,
    overlay_pipeline: wgpu::RenderPipeline,
    environment_pipeline: wgpu::RenderPipeline,
    grid_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    /// The same pass for point-shadow faces, writing linear depth.
    point_shadow_pipeline: wgpu::RenderPipeline,
    /// The pipeline that draws the depth and the normals for the ambient occlusion.
    ao_prepass_pipeline: wgpu::RenderPipeline,
    /// The same for the foliage cards, which are cut out and double sided.
    ao_prepass_cutout_pipeline: wgpu::RenderPipeline,
    /// The passes of the ambient occlusion.
    ao_pass: crate::ao::AoPass,
    /// The textures of the ambient occlusion, when they have been made.
    ///
    /// The prepass depth in here is also the screen-space reflection march
    /// source, so the targets (and the SSR history below) are ensured for
    /// the reflections even when the occlusion itself is off — see
    /// `ensure_ssr_targets`.
    ao_targets: Option<crate::ao::AoTargets>,
    /// The group that the search of the occlusion reads.
    ao_search_bind_group: Option<wgpu::BindGroup>,
    /// The group that the smoothing of the occlusion reads.
    ao_blur_bind_group: Option<wgpu::BindGroup>,
    /// The group that the scene shader reads the occlusion from.
    ao_read_bind_group: Option<wgpu::BindGroup>,
    /// The group the scene shader reads when the occlusion is off but this
    /// frame's depth prepass ran for the reflections: white occlusion
    /// stand-in, the same prepass depth and the same history.
    ssr_read_bind_group: Option<wgpu::BindGroup>,
    /// Whether the depth prepass ran since the last `prepare`. Set by both
    /// `render_ambient_occlusion` and `render_depth_prepass`; cleared by
    /// `prepare`, so a frame whose host skipped the prepass never samples
    /// last frame's depth by mistake.
    depth_prepass_rendered: bool,
    /// The group that stands in for the occlusion when it is not computed.
    ao_white_bind_group: wgpu::BindGroup,
    /// The previous frame's colour for screen-space reflections.
    ssr_history: Option<SsrHistory>,
    /// Whether the history holds at least one finished frame. Until then the
    /// water falls back to the sky reflection instead of sampling garbage.
    ssr_history_ready: bool,
    /// The batches of the frame, ready to be drawn.
    frame_batches: Vec<(BatchKey, u32, u32)>,
    /// The interned materials of the frame's batches, indexed by
    /// [`BatchKey::material`]. Rebuilt every `prepare`.
    frame_materials: Vec<MaterialTextures>,
    /// The material bind groups matching `frame_materials`.
    frame_material_bind_groups: Vec<wgpu::BindGroup>,
    /// The number of draw calls the shadow maps of the last frame needed.
    shadow_draw_calls: u32,
    bind_group: wgpu::BindGroup,
    /// The layout of the bind group that holds the uniforms of the renderer.
    globals_layout: wgpu::BindGroupLayout,
    texture_bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    default_texture_bind_group: wgpu::BindGroup,
    material_bind_groups: HashMap<MaterialTextures, wgpu::BindGroup>,
    texture_views: HashMap<String, wgpu::TextureView>,
    textures: HashMap<String, wgpu::Texture>,
    /// The settings each texture was uploaded with, for hot reload.
    texture_settings: HashMap<String, TextureSettings>,
    default_view: wgpu::TextureView,
    neutral_normal_view: wgpu::TextureView,
    black_view: wgpu::TextureView,
    _neutral_normal: wgpu::Texture,
    _default_black: wgpu::Texture,
    _shadow_texture: wgpu::Texture,
    /// One view per cascade. Every cascade has its own map.
    shadow_views: Vec<wgpu::TextureView>,
    shadow_map_size: u32,
    /// How far the shadows reach from the camera, in metres.
    shadow_distance: f32,
    shadow_bind_group: wgpu::BindGroup,
    shadow_cascade_bind_group: wgpu::BindGroup,
    /// One bind group per point-shadow face, bound at a fixed offset of the
    /// cascade buffer (the dynamic offset path is reserved for the cascades).
    point_shadow_bind_groups: Vec<wgpu::BindGroup>,
    /// The matrices of the cascades, one per slot.
    shadow_cascade_buffer: wgpu::Buffer,
    /// The distance between two matrices in the cascade buffer.
    shadow_cascade_alignment: u32,
    /// The cube shadow maps of the point lights (six faces each).
    _point_shadow_texture: wgpu::Texture,
    /// The cube-array view the scene shader samples (the bind group keeps
    /// it alive; the field documents the ownership).
    _point_shadow_view: wgpu::TextureView,
    /// One 2D view per cube face, the render attachments of the shadow pass.
    point_shadow_faces: Vec<wgpu::TextureView>,
    /// The instances drawn into every point shadow face.
    point_shadow_instance_buffer: wgpu::Buffer,
    point_shadow_instance_capacity: usize,
    point_shadow_instance_upload: UploadState,
    /// The joint palette of the frame: the skinning matrix of every joint of
    /// every skinned instance, read by the vertex shader through the joint
    /// offset of the instance.
    joint_buffer: wgpu::Buffer,
    joint_bind_group: wgpu::BindGroup,
    joint_layout: wgpu::BindGroupLayout,
    /// Matrices the joint buffer can hold.
    joint_capacity: usize,
    /// The layout of a mesh's blend-shape storage buffer.
    morph_layout: wgpu::BindGroupLayout,
    /// Bound for every mesh without blend shapes (all-zero deltas).
    empty_morph_bind_group: wgpu::BindGroup,
    /// Keeps the stand-in buffer alive beside its bind group.
    _empty_morph_buffer: wgpu::Buffer,
    /// The pipeline of the impostor bake pass, built on the first bake.
    impostor_pipeline: Option<wgpu::RenderPipeline>,
    /// The equirectangular HDRI of the background sky and its sampler.
    hdri_layout: wgpu::BindGroupLayout,
    hdri_sampler: wgpu::Sampler,
    hdri_bind_group: wgpu::BindGroup,
    /// A hash of the HDRI pixels, part of the environment-map key.
    hdri_key: Option<u64>,
    /// The layout of the bind group that holds the environment maps.
    ibl_layout: wgpu::BindGroupLayout,
    /// The environment maps of the image based lighting.
    ibl: crate::ibl::IblMaps,
    /// The hash of the sky that the environment maps were built from.
    ///
    /// It is empty as long as the maps were not built from the sky of the scene.
    ibl_key: Option<u64>,
    globals_buffer: wgpu::Buffer,
    instance_buffer: wgpu::Buffer,
    instance_capacity: usize,
    shadow_instance_buffers: Vec<wgpu::Buffer>,
    shadow_instance_capacities: Vec<usize>,
    grid_instance_buffer: wgpu::Buffer,
    overlay_buffer: wgpu::Buffer,
    overlay_capacity: usize,
    overlay_vertex_count: usize,
    /// Last uploaded lines; unchanged selections skip the per-frame GPU write entirely.
    overlay_uploaded: Vec<OverlayLine>,
    /// The state of the two instance buffers.
    ///
    /// The renderer writes the whole visible instance buffer into the graphics card
    /// twice a frame: once for the picture and once for the shadow map. When the
    /// scene and the camera stand still, the bytes are the same both times, and the
    /// write is pure waste. The hash of the bytes is compared with the hash of the
    /// last write, and the write is only done when they differ.
    instance_upload: UploadState,
    /// The state of the three shadow instance buffers, one per cascade.
    shadow_instance_uploads: Vec<UploadState>,
    meshes: HashMap<MeshKey, MeshGpu>,
    grid: MeshGpu,
    /// Approximate bytes currently held by uploaded textures. Used to enforce the VRAM budget.
    texture_vram_bytes: u64,
    /// Hardware timestamps for the GPU frame time, when the device supports them.
    timestamps: Option<crate::timestamps::TimestampQueries>,
    /// Start of the animation clock.
    ///
    /// The shaders need an animation time with a fine resolution: the wave phase is a
    /// sum of the world position and the time, and a coarse clock swallows the spatial
    /// part of it. The wall clock cannot be used for that — the Unix epoch in an `f32`
    /// has a resolution of minutes, and every wave would freeze in place.
    animation_start: std::time::Instant,
    /// A fixed animation time, used to make a capture or a measurement reproducible.
    animation_time_override: Option<f32>,
}

impl SceneRenderer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        shadow_map_size: u32,
        shadow_distance: f32,
        sample_count: u32,
    ) -> Self {
        let shadow_map_size = shadow_map_size.clamp(256, 4_096);
        // The reach the project asked for, clamped to the same range
        // `RenderSettings::validate` enforces; a non-finite value falls back
        // to the historical default.
        let shadow_distance = if shadow_distance.is_finite() {
            shadow_distance.clamp(30.0, 1000.0)
        } else {
            SHADOW_DISTANCE
        };
        // Only 1, 2 and 4 samples are supported by every backend.
        let sample_count = match sample_count {
            2 => 2,
            4 => 4,
            _ => 1,
        };
        let multisample = wgpu::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        };
        // Alpha-to-coverage is only meaningful on the foliage pipeline and
        // only when the target really is multisampled. With one sample it is
        // ignored by the API, so enabling it there would promise soft edges
        // the derivative-softened discard still has to provide on its own.
        let cutout_multisample = wgpu::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: sample_count > 1,
        };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vela-scene-shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("shaders/globals.wgsl"),
                    include_str!("shaders/wind.wgsl"),
                    include_str!("shaders/sky.wgsl"),
                    include_str!("shaders/octahedral.wgsl"),
                    include_str!("shaders/scene.wgsl")
                )
                .into(),
            ),
        });
        let environment_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vela-environment-shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("shaders/globals.wgsl"),
                    include_str!("shaders/sky.wgsl"),
                    include_str!("shaders/environment.wgsl")
                )
                .into(),
            ),
        });
        let shadow_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vela-shadow-shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("shaders/globals.wgsl"),
                    include_str!("shaders/wind.wgsl"),
                    include_str!("shaders/shadow.wgsl")
                )
                .into(),
            ),
        });
        let overlay_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vela-overlay-shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("shaders/globals.wgsl"),
                    include_str!("shaders/overlay.wgsl")
                )
                .into(),
            ),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vela-globals-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<Globals>() as u64),
                },
                count: None,
            }],
        });
        let texture_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("vela-texture-layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 6,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 7,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 8,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 9,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });
        // The second bind group of the scene shader: the shadow maps of the
        // cascades. Every cascade has its own map, so the fragment can pick the
        // one that has the detail it needs.
        let shadow_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("vela-shadow-layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::CubeArray,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });
        // The second bind group of the shadow pass: the matrix of the cascade
        // that is being drawn. The buffer holds one matrix per cascade and the
        // pass picks its own with a dynamic offset.
        let shadow_cascade_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("vela-shadow-cascade-layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    // The vertex stage projects with the matrix; the point
                    // shadow fragment reads the light for its linear depth.
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(80),
                    },
                    count: None,
                }],
            });
        // The same slot for a point-shadow face, bound at a fixed offset:
        // the cube faces do not need a dynamic offset.
        let point_shadow_cascade_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("vela-point-shadow-cascade-layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(80),
                    },
                    count: None,
                }],
            });
        // The fourth bind group of the scene shader: the environment maps.
        let ibl_layout = crate::ibl::IblMaps::layout(device); // The sixth bind group of the scene shader (fourth of the shadow
        // pass): the joint palette of the skinned meshes.
        let joint_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vela-joint-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(64),
                },
                count: None,
            }],
        });
        // The seventh bind group of the scene shader (fifth of the shadow
        // pass): the blend-shape deltas of the mesh being drawn.
        let morph_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vela-morph-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(16),
                },
                count: None,
            }],
        });
        // The fifth bind group of the scene shader: the ambient occlusion.
        let ao_pass = crate::ao::AoPass::new(device, &bind_group_layout);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vela-scene-pipeline-layout"),
            bind_group_layouts: &[
                Some(&bind_group_layout),
                Some(&texture_bind_group_layout),
                Some(&shadow_bind_group_layout),
                Some(&ibl_layout),
                Some(&ao_pass.read_layout),
                Some(&joint_layout),
                Some(&morph_layout),
            ],
            immediate_size: 0,
        });
        // The background's HDRI: an equirectangular image sampled by the
        // environment shader (group 1 of its own pipeline).
        let hdri_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vela-hdri-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let environment_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("vela-environment-pipeline-layout"),
                bind_group_layouts: &[Some(&bind_group_layout), Some(&hdri_layout)],
                immediate_size: 0,
            });
        let hdri_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vela-hdri-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // A white stand-in until a project supplies an image.
        let hdri_bind_group = {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vela-hdri-default"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &[255, 255, 255, 255],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("vela-hdri-bind-group"),
                layout: &hdri_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&hdri_sampler),
                    },
                ],
            })
        };
        let shadow_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("vela-shadow-pipeline-layout"),
                // Group 2 is the material textures, so the depth pass can
                // alpha-test foliage cards instead of casting whole quads.
                bind_group_layouts: &[
                    Some(&bind_group_layout),
                    Some(&shadow_cascade_layout),
                    Some(&texture_bind_group_layout),
                    Some(&joint_layout),
                    Some(&morph_layout),
                ],
                immediate_size: 0,
            });
        let point_shadow_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("vela-point-shadow-pipeline-layout"),
                // The same groups as the cascade pass, with the fixed-offset
                // uniform of a cube face.
                bind_group_layouts: &[
                    Some(&bind_group_layout),
                    Some(&point_shadow_cascade_layout),
                    Some(&texture_bind_group_layout),
                    Some(&joint_layout),
                    Some(&morph_layout),
                ],
                immediate_size: 0,
            });

        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vela-globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // The globals are written again before every frame. They are zeroed here so
        // that the environment maps that are built below read a well defined state.
        queue.write_buffer(
            &globals_buffer,
            0,
            &vec![0u8; std::mem::size_of::<Globals>()],
        );
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-globals-bind-group"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buffer.as_entire_binding(),
            }],
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vela-material-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            ..Default::default()
        });
        let default_texture = create_texture_gpu(
            device,
            queue,
            "vela-white-texture",
            &[255, 255, 255, 255],
            1,
            1,
            true,
            false,
            false,
        );
        // A neutral tangent-space normal so untextured meshes are not perturbed.
        let neutral_normal = create_texture_gpu(
            device,
            queue,
            "vela-neutral-normal",
            &[128, 128, 255, 255],
            1,
            1,
            false,
            false,
            false,
        );
        let default_black = create_texture_gpu(
            device,
            queue,
            "vela-black-texture",
            &[0, 0, 0, 255],
            1,
            1,
            false,
            false,
            false,
        );
        let default_black_view = default_black.create_view(&wgpu::TextureViewDescriptor::default());
        let default_texture_view =
            default_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let neutral_normal_view =
            neutral_normal.create_view(&wgpu::TextureViewDescriptor::default());
        let default_texture_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-default-texture-bind-group"),
            layout: &texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&default_texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&neutral_normal_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&default_texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&default_texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&default_texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&default_black_view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&default_texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&default_texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(&default_texture_view),
                },
            ],
        });

        // The occlusion stands in for a white texture when it is not computed.
        // The depth and history bindings get inert stand-ins: the shader only
        // marches reflections when the renderer reports real targets, so these
        // are never sampled.
        let dummy_depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vela-ssr-dummy-depth"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let dummy_depth_view = dummy_depth.create_view(&wgpu::TextureViewDescriptor::default());
        let ao_white_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-ao-white-bind-group"),
            layout: &ao_pass.read_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&default_texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&ao_pass.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&dummy_depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&default_texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&ao_pass.sampler),
                },
            ],
        });

        // One texture holds the map of every cascade, one layer each.
        let shadow_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vela-directional-shadow-map"),
            size: wgpu::Extent3d {
                width: shadow_map_size,
                height: shadow_map_size,
                depth_or_array_layers: CASCADE_COUNT as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_views = (0..CASCADE_COUNT)
            .map(|cascade| {
                shadow_texture.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: cascade as u32,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect::<Vec<_>>();
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vela-shadow-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        // The point-light cube shadows: one cube per shadow slot, six faces
        // each, rendered as a layered 2D depth texture and sampled as a cube
        // array.
        let point_shadow_layers = (MAX_SHADOW_POINT_LIGHTS * 6) as u32;
        let point_shadow_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vela-point-shadow-maps"),
            size: wgpu::Extent3d {
                width: shadow_map_size,
                height: shadow_map_size,
                depth_or_array_layers: point_shadow_layers,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let point_shadow_view = point_shadow_texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::CubeArray),
            base_array_layer: 0,
            array_layer_count: Some(point_shadow_layers),
            ..Default::default()
        });
        let point_shadow_faces: Vec<wgpu::TextureView> = (0..point_shadow_layers)
            .map(|layer| {
                point_shadow_texture.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: layer,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let shadow_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-shadow-bind-group"),
            layout: &shadow_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&shadow_views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&shadow_views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&shadow_views[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&point_shadow_view),
                },
            ],
        });

        // The matrices of the cascades and of the point shadow faces. The
        // shadow pass reads the one it draws with a dynamic offset, so one
        // slot (a matrix and the light vector, 80 bytes) is padded to the
        // device's uniform alignment.
        let shadow_uniform_alignment = device.limits().min_uniform_buffer_offset_alignment.max(1);
        let shadow_cascade_alignment =
            80u32.div_ceil(shadow_uniform_alignment) * shadow_uniform_alignment;
        let shadow_slots = CASCADE_COUNT + MAX_SHADOW_POINT_LIGHTS * 6;
        let shadow_cascade_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vela-shadow-cascades"),
            size: u64::from(shadow_cascade_alignment) * shadow_slots as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_cascade_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-shadow-cascade-bind-group"),
            layout: &shadow_cascade_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &shadow_cascade_buffer,
                    offset: 0,
                    size: wgpu::BufferSize::new(80),
                }),
            }],
        });
        // One fixed-offset group per point-shadow face: the cascades use the
        // dynamic offset of the group above, the cube faces bind their own
        // slice of the same buffer.
        let point_shadow_bind_groups: Vec<wgpu::BindGroup> = (0..MAX_SHADOW_POINT_LIGHTS * 6)
            .map(|face| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("vela-point-shadow-cascade-bind-group"),
                    layout: &point_shadow_cascade_layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &shadow_cascade_buffer,
                            offset: ((CASCADE_COUNT + face) as u64)
                                * u64::from(shadow_cascade_alignment),
                            size: wgpu::BufferSize::new(80),
                        }),
                    }],
                })
            })
            .collect();

        // The joint palette. Slot 0 is the identity, so an instance without
        // skinning can point at it and stays rigid.
        let joint_capacity = 64_usize;
        let joint_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vela-joint-palette"),
            size: (joint_capacity * std::mem::size_of::<Mat4>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(
            &joint_buffer,
            0,
            bytemuck::cast_slice(&Mat4::IDENTITY.to_cols_array()),
        );
        let joint_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-joint-bind-group"),
            layout: &joint_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: joint_buffer.as_entire_binding(),
            }],
        });

        // A mesh without blend shapes still binds a group: one delta that
        // is never read because its weights are all zero.
        let empty_morph_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vela-morph-empty"),
            size: (std::mem::size_of::<[f32; 4]>()) as u64,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let empty_morph_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-morph-empty-bind-group"),
            layout: &morph_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: empty_morph_buffer.as_entire_binding(),
            }],
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x3,
                1 => Float32x3,
                2 => Float32x2,
                16 => Uint16x4,
                17 => Unorm8x4,
            ],
        };
        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<InstanceVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![
                3 => Float32x4,
                4 => Float32x4,
                5 => Float32x4,
                6 => Float32x4,
                7 => Float32x4,
                8 => Float32x4,
                9 => Float32x4,
                10 => Float32,
                11 => Float32,
                12 => Float32,
                13 => Float32,
                14 => Float32x4,
                15 => Float32x2,
                18 => Uint32,
                19 => Float32x4,
                20 => Float32,
            ],
        };

        let environment_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-environment-pipeline"),
            layout: Some(&environment_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &environment_shader,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            fragment: Some(wgpu::FragmentState {
                module: &environment_shader,
                entry_point: Some("fragment_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-shadow-pipeline"),
            layout: Some(&shadow_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shadow_shader,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(vertex_layout.clone()), Some(instance_layout.clone())],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 1,
                    slope_scale: 1.5,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            // Depth-only pass, but the fragment stage still runs so foliage
            // can discard its transparent texels. It writes no colour.
            fragment: Some(wgpu::FragmentState {
                module: &shadow_shader,
                entry_point: Some("fragment_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[],
            }),
            multiview_mask: None,
            cache: None,
        });

        // The same pass for a point-shadow face, with the linear depth
        // written by its own fragment entry. The depth bias is left to the
        // comparison in the scene shader: the stored value is exact.
        let point_shadow_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("vela-point-shadow-pipeline"),
                layout: Some(&point_shadow_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shadow_shader,
                    entry_point: Some("vertex_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(vertex_layout.clone()), Some(instance_layout.clone())],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shadow_shader,
                    entry_point: Some("point_fragment_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[],
                }),
                multiview_mask: None,
                cache: None,
            });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-scene-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(vertex_layout.clone()), Some(instance_layout.clone())],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        // Double-sided variant for alpha-cutout foliage cards.
        let cutout_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-foliage-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(vertex_layout.clone()), Some(instance_layout.clone())],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: cutout_multisample,
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        // The pass that draws the depth and the normals for the ambient occlusion.
        // It uses the same vertex shader as the picture, so that the wind moves the
        // vegetation the same way in both and the depth belongs to the picture.
        // The layout holds only the two groups that the pass really uses: the
        // uniforms of the renderer and the textures of the material.
        let ao_prepass_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vela-ao-prepass-pipeline-layout"),
            // The same vertex shader as the picture reads the joint palette
            // (group 5), so the layout has the scene's groups even though the
            // pass only binds 0, 1 and 5.
            bind_group_layouts: &[
                Some(&bind_group_layout),
                Some(&texture_bind_group_layout),
                Some(&shadow_bind_group_layout),
                Some(&ibl_layout),
                Some(&ao_pass.read_layout),
                Some(&joint_layout),
                Some(&morph_layout),
            ],
            immediate_size: 0,
        });
        let ao_prepass_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-ao-prepass-pipeline"),
            layout: Some(&ao_prepass_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(vertex_layout.clone()), Some(instance_layout.clone())],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: crate::ao::DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("prepass_fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: crate::ao::NORMAL_FORMAT,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        // The same for the foliage cards, which are cut out and double sided.
        let ao_prepass_cutout_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("vela-ao-prepass-foliage-pipeline"),
                layout: Some(&ao_prepass_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(vertex_layout.clone()), Some(instance_layout.clone())],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: crate::ao::DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("prepass_fragment"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: crate::ao::NORMAL_FORMAT,
                        blend: Some(wgpu::BlendState::REPLACE),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });

        // Transparent water: no depth writes, alpha blending, double-sided.
        let water_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-water-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(vertex_layout.clone()), Some(instance_layout.clone())],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let grid_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-grid-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(vertex_layout), Some(instance_layout)],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let overlay_layout = wgpu::VertexBufferLayout {
            array_stride: (std::mem::size_of::<f32>() * 7) as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x3,
                1 => Float32x4,
            ],
        };
        let overlay_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-overlay-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &overlay_shader,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(overlay_layout)],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            fragment: Some(wgpu::FragmentState {
                module: &overlay_shader,
                entry_point: Some("fragment_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let meshes = [
            PrimitiveKind::Cube,
            PrimitiveKind::Sphere,
            PrimitiveKind::Plane,
            PrimitiveKind::Cylinder,
            PrimitiveKind::Terrain,
        ]
        .into_iter()
        .map(|kind| {
            (
                MeshKey::Primitive(kind),
                upload_mesh(device, &Mesh::primitive(kind).data, "mesh"),
            )
        })
        .collect();

        let grid = upload_mesh(device, &grid_mesh(), "grid");
        let instance_capacity = 256;
        let instance_buffer = create_instance_buffer(device, instance_capacity);
        // Every cascade has its own list of casters: a tree far outside the slice
        // of a cascade cannot change the depth of its map.
        let shadow_instance_buffers = (0..CASCADE_COUNT)
            .map(|_| create_instance_buffer(device, instance_capacity))
            .collect::<Vec<_>>();
        let grid_instance = InstanceVertex {
            model: Mat4::IDENTITY.to_cols_array_2d(),
            base_color: [0.22, 0.25, 0.31, 1.0],
            material: [0.0, 1.0, 0.0, 0.0],
            splat_mode: 0.0,
            water_mode: 0.0,
            wind: 0.0,
            wind_height: 0.0,
            emissive_factor: [0.0; 4],
            emissive_color: [0.0; 4],
            terrain_bands: [0.0; 2],
            joint_offset: 0,
            morph_weights: [0.0; 4],
            billboard: 0.0,
        };
        let grid_instance_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("grid-instance"),
            contents: bytemuck::bytes_of(&grid_instance),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });

        let overlay_capacity = 256;
        let overlay_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vela-overlay-lines"),
            size: (overlay_capacity * std::mem::size_of::<f32>() * 7) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            target_is_hdr: color_format == HDR_FORMAT,
            color_format,
            pipeline,
            cutout_pipeline,
            water_pipeline,
            overlay_pipeline,
            environment_pipeline,
            grid_pipeline,
            shadow_pipeline,
            point_shadow_pipeline,
            ao_prepass_pipeline,
            ao_prepass_cutout_pipeline,
            ao_pass,
            ao_targets: None,
            ao_search_bind_group: None,
            ao_blur_bind_group: None,
            ao_read_bind_group: None,
            ssr_read_bind_group: None,
            depth_prepass_rendered: false,
            ao_white_bind_group,
            ssr_history: None,
            ssr_history_ready: false,
            frame_batches: Vec::new(),
            frame_materials: Vec::new(),
            frame_material_bind_groups: Vec::new(),
            shadow_draw_calls: 0,
            bind_group: bind_group.clone(),
            globals_layout: bind_group_layout.clone(),
            texture_bind_group_layout,
            sampler,
            default_texture_bind_group,
            material_bind_groups: HashMap::new(),
            texture_views: HashMap::new(),
            texture_settings: HashMap::new(),
            textures: HashMap::new(),
            default_view: default_texture_view.clone(),
            neutral_normal_view,
            black_view: default_black_view,
            _neutral_normal: neutral_normal,
            _default_black: default_black,
            _shadow_texture: shadow_texture,
            shadow_views,
            shadow_map_size,
            shadow_distance,
            shadow_bind_group,
            shadow_cascade_bind_group,
            point_shadow_bind_groups,
            shadow_cascade_buffer,
            shadow_cascade_alignment,
            _point_shadow_texture: point_shadow_texture,
            _point_shadow_view: point_shadow_view,
            point_shadow_faces,
            point_shadow_instance_buffer: create_instance_buffer(device, 256),
            point_shadow_instance_capacity: 256,
            point_shadow_instance_upload: UploadState::default(),
            joint_buffer,
            joint_bind_group,
            joint_layout,
            joint_capacity,
            morph_layout,
            empty_morph_bind_group,
            _empty_morph_buffer: empty_morph_buffer,
            impostor_pipeline: None,
            ibl_layout: ibl_layout.clone(),
            ibl: crate::ibl::IblMaps::build(
                device,
                queue,
                &ibl_layout,
                &bind_group_layout,
                &bind_group,
                &hdri_layout,
                &hdri_bind_group,
            ),
            ibl_key: None,
            hdri_layout,
            hdri_sampler,
            hdri_bind_group,
            hdri_key: None,
            globals_buffer,
            instance_buffer,
            instance_capacity,
            shadow_instance_buffers,
            shadow_instance_capacities: vec![instance_capacity; CASCADE_COUNT],
            grid_instance_buffer,
            overlay_buffer,
            overlay_capacity,
            overlay_vertex_count: 0,
            overlay_uploaded: Vec::new(),
            instance_upload: UploadState::default(),
            shadow_instance_uploads: vec![UploadState::default(); CASCADE_COUNT],
            meshes,
            grid,
            texture_vram_bytes: 0,
            timestamps: if device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
                Some(crate::timestamps::TimestampQueries::new(device, queue))
            } else {
                None
            },
            animation_start: std::time::Instant::now(),
            animation_time_override: None,
        }
    }

    /// Fixes the animation time, so two captures of the same scene are comparable.
    ///
    /// `None` restores the clock that runs from the start of the renderer.
    pub fn set_animation_time(&mut self, seconds: Option<f32>) {
        self.animation_time_override = seconds;
    }

    /// Reads the environment maps of the image based lighting back to the CPU.
    ///
    /// The maps are the only part of the renderer that cannot be checked by reading
    /// the code: they are built by the GPU. This makes it possible to compare the
    /// numbers of the GPU with the numbers of the replica in `tools/sky_probe.py`.
    ///
    /// The result holds the six faces of the requested map, each one as a list of
    /// texels with their red, green, blue and alpha.
    pub fn read_environment_map(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        cube: crate::ibl::IblCube,
        size: u32,
        mip_level: u32,
    ) -> Vec<Vec<[f32; 4]>> {
        (0..6)
            .map(|face| {
                self.ibl
                    .read_cube_face(device, queue, cube, face, size, mip_level)
            })
            .collect()
    }

    /// Reads the lookup table of the environment BRDF back to the CPU.
    ///
    /// The table holds the scale and the bias of the split sum, one pair per texel.
    pub fn read_environment_brdf(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Vec<[f32; 2]> {
        self.ibl.read_brdf_lut(device, queue, crate::ibl::BRDF_SIZE)
    }

    /// The timestamp writes for the measured scene pass, when the device supports them.
    ///
    /// The caller puts these on the render pass that draws the scene, so the measurement
    /// covers the geometry and the sky. The shadow pass is measured separately.
    pub fn timestamp_writes(&self) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        self.timestamps
            .as_ref()
            .map(|timestamps| timestamps.scene_writes())
    }

    /// Resolves the timestamps of the finished pass into the readback buffer.
    ///
    /// The encoder must already have finished the measured pass. Call this before the
    /// command buffer is submitted.
    pub fn resolve_timestamps(&mut self, encoder: &mut wgpu::CommandEncoder) {
        if let Some(timestamps) = self.timestamps.as_mut() {
            timestamps.resolve(encoder);
        }
    }

    /// Reads back a previous GPU timestamp result.
    ///
    /// Call this after the command buffer has been submitted. The returned value is the
    /// GPU frame time of an earlier frame, because the copy of the current frame is still
    /// in flight.
    pub fn poll_timestamps(
        &mut self,
        device: &wgpu::Device,
    ) -> Option<crate::timestamps::GpuTimestamps> {
        self.timestamps.as_mut()?.poll(device)
    }

    /// The last measured shadow pass time, in milliseconds.
    pub fn gpu_shadow_ms(&self) -> f32 {
        self.timestamps
            .as_ref()
            .map(|timestamps| timestamps.shadow_ms())
            .unwrap_or_default()
    }

    /// The last measured scene pass time, in milliseconds.
    pub fn gpu_frame_ms(&self) -> f32 {
        self.timestamps
            .as_ref()
            .map(|timestamps| timestamps.scene_ms())
            .unwrap_or_default()
    }

    /// Uploads world-space lines for the next frame's overlay pass.
    pub fn set_overlay_lines(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        lines: &[OverlayLine],
    ) {
        if lines == self.overlay_uploaded {
            return;
        }
        self.overlay_uploaded.clear();
        self.overlay_uploaded.extend_from_slice(lines);
        let required_vertices = lines.len() * 2;
        if required_vertices > self.overlay_capacity {
            self.overlay_capacity = required_vertices.next_power_of_two();
            self.overlay_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vela-overlay-lines"),
                size: (self.overlay_capacity * std::mem::size_of::<f32>() * 7) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        let mut vertices = Vec::with_capacity(required_vertices * 7);
        for line in lines {
            vertices.extend_from_slice(&line.start);
            vertices.extend_from_slice(&line.color);
            vertices.extend_from_slice(&line.end);
            vertices.extend_from_slice(&line.color);
        }
        if !vertices.is_empty() {
            queue.write_buffer(&self.overlay_buffer, 0, bytemuck::cast_slice(&vertices));
        }
        self.overlay_vertex_count = required_vertices;
    }

    /// Uploads an imported mesh under a stable project-relative key.
    ///
    /// Returns `false` when the upload was rejected because a safety limit was reached. A
    /// rejected upload is not fatal: the scene still renders with the meshes that did fit.
    pub fn load_asset_mesh(
        &mut self,
        device: &wgpu::Device,
        key: impl Into<String>,
        data: &MeshData,
    ) -> bool {
        let key = MeshKey::Asset(key.into());
        if self.meshes.contains_key(&key) {
            return true;
        }
        if self.meshes.len() >= MAX_UNIQUE_MESHES {
            log::error!(
                "mesh upload refused: the unique-mesh limit of {MAX_UNIQUE_MESHES} was reached. \
                 Repeated assets must be uploaded once and shared, not once per entity."
            );
            return false;
        }
        let mut mesh = upload_mesh(device, data, "asset-mesh");
        if !data.morph_targets.is_empty() {
            // Up to four targets are packed for the vertex shader; the rest
            // stay available to the CPU paths.
            let packed = crate::mesh::morph_delta_data(data);
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("asset-morph-deltas"),
                contents: bytemuck::cast_slice(&packed),
                usage: wgpu::BufferUsages::STORAGE,
            });
            mesh.morph_bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("asset-morph-bind-group"),
                layout: &self.morph_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            }));
        }
        self.meshes.insert(key, mesh);
        true
    }

    /// Uploads the equirectangular HDRI of the background sky (RGBA8, already
    /// tone-mapped by the importer). Its hash joins the environment-map key, so
    /// a new image rebuilds the lighting maps. Returns false for an empty image.
    pub fn set_sky_hdri(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> bool {
        if width == 0 || height == 0 || rgba.len() < (width as usize * height as usize * 4) {
            return false;
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vela-hdri"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.hdri_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-hdri-bind-group"),
            layout: &self.hdri_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.hdri_sampler),
                },
            ],
        });
        self.hdri_key = Some(hash_bytes(rgba));
        true
    }

    pub fn has_asset_mesh(&self, key: &str) -> bool {
        self.meshes.contains_key(&MeshKey::Asset(key.to_owned()))
    }

    /// Bakes an impostor of an asset mesh into an RGBA texture registered as
    /// `impostor/{key}`: the mesh is fitted into the unit square and drawn
    /// front-on with a fixed key light. The background is transparent, so an
    /// alpha-cutout material drawn with it shows only the silhouette. The
    /// hosts use it on the far LOD of the asset (a billboard quad).
    pub fn bake_impostor(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: &str,
        data: &MeshData,
    ) {
        const SIZE: u32 = 256;
        if data.vertices.is_empty() || data.indices.is_empty() {
            return;
        }
        // Fit the bounding sphere into [-1, 1] with a margin.
        let mut minimum = Vec3::splat(f32::INFINITY);
        let mut maximum = Vec3::splat(f32::NEG_INFINITY);
        for vertex in &data.vertices {
            let position = Vec3::from_array(vertex.position);
            minimum = minimum.min(position);
            maximum = maximum.max(position);
        }
        if !(minimum.is_finite() && maximum.is_finite()) {
            return;
        }
        let center = (minimum + maximum) * 0.5;
        let radius = (maximum - minimum).length() * 0.5;
        if radius <= 1e-5 {
            return;
        }
        let scale = 1.0 / (radius * 1.1);
        let vertices: Vec<Vertex> = data
            .vertices
            .iter()
            .map(|vertex| {
                let mut baked = *vertex;
                let position = (Vec3::from_array(vertex.position) - center) * scale;
                // Middle of the depth range, nearer toward the camera for
                // the surfaces facing it (the view is front-on).
                baked.position = [position.x, position.y, 0.5 - 0.25 * position.z];
                baked
            })
            .collect();
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("impostor-vertices"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("impostor-indices"),
            contents: bytemuck::cast_slice(&data.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("impostor-color"),
            size: wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let color_view = color.create_view(&wgpu::TextureViewDescriptor::default());
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("impostor-depth"),
            size: wgpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("impostor-encoder"),
        });
        {
            let pipeline = self.impostor_pipeline.get_or_insert_with(|| {
                let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("impostor-shader"),
                    source: wgpu::ShaderSource::Wgsl(include_str!("shaders/impostor.wgsl").into()),
                });
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("impostor-pipeline-layout"),
                    bind_group_layouts: &[],
                    immediate_size: 0,
                });
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("impostor-pipeline"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vertex_main"),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: std::mem::size_of::<Vertex>() as u64,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &wgpu::vertex_attr_array![
                                0 => Float32x3,
                                1 => Float32x3,
                                2 => Float32x2,
                            ],
                        })],
                    },
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        strip_index_format: None,
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: None,
                        unclipped_depth: false,
                        polygon_mode: wgpu::PolygonMode::Fill,
                        conservative: false,
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: wgpu::TextureFormat::Depth32Float,
                        depth_write_enabled: Some(true),
                        depth_compare: Some(wgpu::CompareFunction::Less),
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    }),
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fragment_main"),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: wgpu::TextureFormat::Rgba8Unorm,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("impostor-bake"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..data.indices.len() as u32, 0, 0..1);
        }
        queue.submit([encoder.finish()]);
        // Register the baked image under its impostor key (a material can
        // name it like any other texture).
        let texture_key = format!("impostor/{key}");
        self.texture_vram_bytes = self
            .texture_vram_bytes
            .saturating_add(u64::from(SIZE) * u64::from(SIZE) * 4);
        self.texture_views.insert(texture_key.clone(), color_view);
        self.textures.insert(texture_key.clone(), color);
        log::debug!("impostor baked: {texture_key}");
    }

    /// Drops every uploaded asset mesh and texture, for a project or scene
    /// change: the content they belonged to is gone, so they can never be
    /// drawn again (the primitive and generated terrain meshes stay - they
    /// are engine-defined and deterministic).
    pub fn clear_asset_resources(&mut self) {
        self.meshes
            .retain(|key, _| matches!(key, MeshKey::Primitive(_) | MeshKey::Terrain(_)));
        self.textures.clear();
        self.texture_views.clear();
        self.texture_settings.clear();
        self.material_bind_groups.clear();
        self.texture_vram_bytes = 0;
    }

    /// Drops uploaded asset meshes by key.
    ///
    /// The caller must not draw them afterwards. Batches are rebuilt on every
    /// [`Self::prepare`], so dropping between frames is safe; dropping a mesh
    /// that is still referenced only leaves that batch undrawn.
    pub fn remove_asset_meshes(&mut self, keys: &[String]) {
        for key in keys {
            self.meshes.remove(&MeshKey::Asset(key.clone()));
        }
    }

    /// Re-uploads one asset mesh under its existing key (hot reload).
    ///
    /// Its LOD variants are dropped too: the caller regenerates them from
    /// the new geometry. Returns false when the key was never loaded.
    pub fn reload_asset_mesh(&mut self, device: &wgpu::Device, key: &str, data: &MeshData) -> bool {
        if !self.meshes.contains_key(&MeshKey::Asset(key.to_owned())) {
            return false;
        }
        self.remove_asset_meshes(&[key.to_owned()]);
        self.load_asset_mesh(device, key, data)
    }

    /// Every uploaded asset-mesh key that starts with `prefix` - an asset
    /// path with its primitive and LOD variants - for hot reload.
    pub fn asset_mesh_keys_with_prefix(&self, prefix: &str) -> Vec<String> {
        let mut keys: Vec<String> = self
            .meshes
            .keys()
            .filter_map(|key| match key {
                MeshKey::Asset(path) if path.starts_with(prefix) => Some(path.clone()),
                _ => None,
            })
            .collect();
        keys.sort();
        keys
    }

    /// Uploads the generated mesh for one terrain parameter set on first
    /// use. Refused uploads fall back to the canonical primitive mesh.
    fn ensure_terrain_mesh(
        &mut self,
        device: &wgpu::Device,
        params: TerrainMeshParams,
        overrides: &[f32],
    ) -> MeshKey {
        let key = MeshKey::Terrain(params);
        if self.meshes.contains_key(&key) {
            return key;
        }
        if self.meshes.len() >= MAX_UNIQUE_MESHES {
            log::error!(
                "terrain mesh refused: the unique-mesh limit of {MAX_UNIQUE_MESHES} was reached; \
                 drawing the canonical terrain instead"
            );
            return MeshKey::Primitive(PrimitiveKind::Terrain);
        }
        let data = crate::mesh::terrain_mesh_with_deltas(&params.scene_params(), overrides);
        self.meshes
            .insert(key.clone(), upload_mesh(device, &data, "terrain-mesh"));
        key
    }

    /// Uploads this frame's joint palette, growing its storage buffer when a
    /// pose needs more matrices than the last one.
    fn upload_joint_palette(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        palette: &[Mat4],
    ) {
        let required = palette.len().max(1);
        if required > self.joint_capacity {
            self.joint_capacity = required.next_power_of_two();
            self.joint_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vela-joint-palette"),
                size: (self.joint_capacity * std::mem::size_of::<Mat4>()) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.joint_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("vela-joint-bind-group"),
                layout: &self.joint_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.joint_buffer.as_entire_binding(),
                }],
            });
        }
        if !palette.is_empty() {
            // A Mat4 is not Pod here (glam's bytemuck feature is off), so the
            // matrices are flattened to their f32 columns for the GPU.
            let flat: Vec<f32> = palette
                .iter()
                .flat_map(|matrix| matrix.to_cols_array())
                .collect();
            queue.write_buffer(&self.joint_buffer, 0, bytemuck::cast_slice(&flat));
        }
    }

    /// Uploads one decimated primitive variant on first use. Refused
    /// uploads fall back to the full-detail primitive.
    fn ensure_primitive_lod(
        &mut self,
        device: &wgpu::Device,
        kind: PrimitiveKind,
        level: u32,
    ) -> MeshKey {
        let key = MeshKey::PrimitiveLod(kind, level);
        if self.meshes.contains_key(&key) {
            return key;
        }
        if self.meshes.len() >= MAX_UNIQUE_MESHES {
            return MeshKey::Primitive(kind);
        }
        let base = crate::Mesh::primitive(kind);
        let decimated = crate::lod::lod_mesh(&base.data, level);
        if decimated.indices.is_empty() {
            return MeshKey::Primitive(kind);
        }
        self.meshes.insert(
            key.clone(),
            upload_mesh(device, &decimated, "primitive-lod"),
        );
        key
    }

    /// The mesh key of one instance, uploading its terrain variant first.
    fn instance_mesh_key(&mut self, device: &wgpu::Device, instance: &RenderInstance) -> MeshKey {
        if let Some(path) = &instance.asset {
            return MeshKey::Asset(path.clone());
        }
        if instance.lod > 0 {
            return self.ensure_primitive_lod(device, instance.primitive, instance.lod.min(3));
        }
        if let Some(mut params) = instance.terrain {
            let overrides: &[f32] = instance.terrain_overrides.as_deref().unwrap_or(&[]);
            // Normalize once, here, so the key and the generated mesh can
            // never disagree: resolution 0 means canonical, and the hash is
            // recomputed from the actual slice rather than trusting the
            // caller-supplied field.
            if params.resolution == 0 {
                params.resolution = 48;
            }
            params.overrides_hash = TerrainMeshParams::hash_deltas(overrides);
            return self.ensure_terrain_mesh(device, params, overrides);
        }
        MeshKey::Primitive(instance.primitive)
    }

    /// Local-space bounding sphere used for correct camera-relative culling.
    pub fn mesh_bounds_sphere(&self, key: &str) -> Option<(Vec3, f32)> {
        let mesh = self.meshes.get(&MeshKey::Asset(key.to_owned()))?;
        let minimum = Vec3::from_array(mesh.local_min);
        let maximum = Vec3::from_array(mesh.local_max);
        let center = (minimum + maximum) * 0.5;
        let radius = (maximum - minimum).length() * 0.5;
        Some((center, radius))
    }

    /// The local height of an uploaded asset mesh, used to normalise the wind.
    pub fn mesh_local_height(&self, key: &str) -> Option<f32> {
        let mesh = self.meshes.get(&MeshKey::Asset(key.to_owned()))?;
        Some(mesh.local_max[1] - mesh.local_min[1])
    }

    /// Uploads a decoded sRGB colour texture with mipmaps (base colour / emissive).
    pub fn load_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: impl Into<String>,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) {
        self.upload_texture(device, queue, key, rgba, width, height, true, true, false);
    }

    /// Uploads an sRGB alpha-cutout texture with coverage-preserving mipmaps.
    pub fn load_cutout_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: impl Into<String>,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) {
        self.upload_texture(device, queue, key, rgba, width, height, true, true, true);
    }

    /// Uploads a linear data texture with mipmaps (normal / ORM / AO).
    pub fn load_data_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: impl Into<String>,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) {
        self.upload_texture(device, queue, key, rgba, width, height, false, true, false);
    }

    #[allow(clippy::too_many_arguments)]
    fn upload_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: impl Into<String>,
        rgba: &[u8],
        width: u32,
        height: u32,
        srgb: bool,
        mipmaps: bool,
        preserve_alpha: bool,
    ) {
        let key = key.into();
        if self.textures.contains_key(&key) {
            return;
        }
        if self.textures.len() >= MAX_UNIQUE_TEXTURES {
            log::error!(
                "texture upload refused: the unique-texture limit of {MAX_UNIQUE_TEXTURES} was \
                 reached. Identical textures must be uploaded once and shared."
            );
            return;
        }
        // A full mip chain costs roughly 4/3 of the base image.
        let mip_factor = if mipmaps { 4.0 / 3.0 } else { 1.0 };
        let base_bytes = u64::from(width) * u64::from(height) * 4;
        let bytes = (base_bytes as f64 * mip_factor) as u64;
        if self.texture_vram_bytes.saturating_add(bytes) > MAX_TEXTURE_VRAM_BYTES {
            log::error!(
                "texture upload refused: the {MAX_TEXTURE_VRAM_BYTES} byte texture budget would be \
                 exceeded by '{key}'. Raise the budget deliberately in project settings instead."
            );
            return;
        }
        let texture = create_texture_gpu(
            device,
            queue,
            "asset-texture",
            rgba,
            width,
            height,
            srgb,
            mipmaps,
            preserve_alpha,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.texture_vram_bytes = self.texture_vram_bytes.saturating_add(bytes);
        self.textures.insert(key.clone(), texture);
        self.texture_views.insert(key.clone(), view);
        self.texture_settings.insert(
            key,
            TextureSettings {
                srgb,
                mipmaps,
                preserve_alpha,
                bytes,
            },
        );
    }

    /// Re-uploads one texture under its existing key with the settings it
    /// was loaded with (hot reload).
    ///
    /// The cached material bind groups are dropped, so the next frame binds
    /// the new view. Returns false when the key was never loaded.
    pub fn reload_texture(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: &str,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> bool {
        let Some(settings) = self.texture_settings.get(key).copied() else {
            return false;
        };
        // The old texture's memory leaves before the new one is budgeted.
        self.texture_vram_bytes = self.texture_vram_bytes.saturating_sub(settings.bytes);
        self.textures.remove(key);
        self.texture_views.remove(key);
        self.texture_settings.remove(key);
        self.upload_texture(
            device,
            queue,
            key.to_owned(),
            rgba,
            width,
            height,
            settings.srgb,
            settings.mipmaps,
            settings.preserve_alpha,
        );
        // Every bind group holds the old view.
        self.material_bind_groups.clear();
        self.textures.contains_key(key)
    }

    /// Approximate bytes currently held by uploaded textures.
    pub fn texture_vram_bytes(&self) -> u64 {
        self.texture_vram_bytes
    }

    /// Number of distinct uploaded meshes.
    pub fn unique_mesh_count(&self) -> usize {
        self.meshes.len()
    }

    /// Number of distinct uploaded textures.
    pub fn unique_texture_count(&self) -> usize {
        self.textures.len()
    }

    /// Loads a texture referenced directly by an authored material property.
    pub fn load_texture_file(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: &str,
        path: &std::path::Path,
        srgb: bool,
        cutout: bool,
    ) -> Result<(), String> {
        if self.textures.contains_key(key) {
            return Ok(());
        }
        let (width, height, rgba) = crate::ktx2::decode_texture_file(path)?;
        self.upload_texture(
            device,
            queue,
            key,
            &rgba,
            width,
            height,
            srgb,
            true,
            srgb && cutout,
        );
        Ok(())
    }

    /// Ensures all maps in a material are uploaded and creates its bind group.
    pub fn load_material_textures(&mut self, device: &wgpu::Device, maps: &MaterialTextures) {
        if self.material_bind_groups.contains_key(maps) {
            return;
        }
        let lookup = |key: &Option<String>, default: &wgpu::TextureView| {
            key.as_ref()
                .and_then(|key| self.texture_views.get(key))
                .unwrap_or(default)
                .clone()
        };
        let base = lookup(&maps.base_color, &self.default_view);
        let normal = lookup(&maps.normal, &self.neutral_normal_view);
        let orm = lookup(&maps.metallic_roughness, &self.default_view);
        let occlusion = lookup(&maps.occlusion, &self.default_view);
        let emissive = lookup(&maps.emissive, &self.default_view);
        let splat = lookup(&maps.splat, &self.black_view);
        let layer1 = lookup(&maps.layer1, &self.default_view);
        let layer2 = lookup(&maps.layer2, &self.default_view);
        let layer3 = lookup(&maps.layer3, &self.default_view);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-material-bind-group"),
            layout: &self.texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&base),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&normal),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&orm),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&occlusion),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&emissive),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&splat),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&layer1),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&layer2),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(&layer3),
                },
            ],
        });
        self.material_bind_groups.insert(maps.clone(), bind_group);
    }

    pub fn has_asset_texture(&self, key: &str) -> bool {
        self.textures.contains_key(key)
    }

    /// Makes the frame ready to be drawn.
    ///
    /// The uniforms of the renderer are written, the shadow maps are drawn and
    /// the instances are put into the buffer of the graphics card. The picture
    /// itself is drawn by `draw_scene`, and the depth and the normals that the
    /// ambient occlusion needs are drawn by `render_ambient_occlusion` (or,
    /// when the occlusion is off but the water needs them, the depth alone
    /// by `render_depth_prepass`).
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        camera: &Camera,
        aspect_ratio: f32,
        size: (u32, u32),
        instances: &[RenderInstance],
        context: &SceneRenderContext,
    ) {
        // The prepass depth is only fresh once this frame's host has drawn
        // it (after prepare returns). Clear the marker now so draw_scene
        // cannot pick up last frame's depth if the host skipped the draw.
        self.depth_prepass_rendered = false;
        let view_projection = camera.view_projection(aspect_ratio);
        let environment = &context.environment;
        let light = context.directional_light;
        let light_direction = light
            .map(|light| light.direction.normalize_or_zero())
            .unwrap_or(Vec3::ZERO);
        let light_color = light
            .map(|light| {
                [
                    light.color[0] * light.intensity,
                    light.color[1] * light.intensity,
                    light.color[2] * light.intensity,
                ]
            })
            .unwrap_or([0.0; 3]);
        let shadows_requested = context.shadows_enabled
            && light.is_some_and(|light| {
                light.cast_shadow
                    && light.intensity > 0.0
                    && light.color.iter().any(|component| *component > 0.0)
                    && light_direction != Vec3::ZERO
            });

        let mut grouped: HashMap<BatchKey, Vec<InstanceVertex>> = HashMap::new();
        // The joint palette of the frame. Every skinned instance appends its
        // palette; slot 0 is the identity, which unskinned instances point at.
        let mut joint_palette: Vec<Mat4> = vec![Mat4::IDENTITY];
        let joint_offsets: Vec<u32> = instances
            .iter()
            .map(|instance| match &instance.joints {
                Some(joints) if !joints.is_empty() => {
                    let offset = joint_palette.len() as u32;
                    joint_palette.extend_from_slice(joints);
                    offset
                }
                _ => 0,
            })
            .collect();
        self.upload_joint_palette(device, queue, &joint_palette);
        // The bounds of the whole scene are needed before the cascades can be
        // built, because the depth of a cascade has to hold every caster of the
        // scene. They are therefore measured in a short pass of their own.
        let mut bounds = SceneBounds::empty();
        if shadows_requested {
            for instance in instances {
                if !instance.cast_shadow {
                    continue;
                }
                if let Some(batch) = &instance.instances {
                    let (batch_min, batch_max) = batch.bounds();
                    for x in [batch_min.x, batch_max.x] {
                        for y in [batch_min.y, batch_max.y] {
                            for z in [batch_min.z, batch_max.z] {
                                bounds.expand_point(
                                    instance.model.transform_point3(Vec3::new(x, y, z)),
                                );
                            }
                        }
                    }
                    continue;
                }
                let mesh = self.instance_mesh_key(device, instance);
                self.expand_instance_bounds(&mesh, instance.model, &mut bounds);
            }
        }
        // The cascades of the shadow map. Every cascade covers one slice of the
        // view and has a map of its own, so the ground near the camera has a
        // sharp shadow and the trees far away have a coarse one.
        let shadow_near = camera.near.max(SHADOW_MIN_DISTANCE);
        let shadow_far = camera.far.min(self.shadow_distance).max(shadow_near + 0.01);
        let splits = cascade_splits(shadow_near, shadow_far, CASCADE_COUNT);
        let mut cascades = [Cascade::default(); CASCADE_COUNT];
        if shadows_requested && !bounds.is_empty() {
            let scene_corners = bounds.corners();
            for (index, cascade) in cascades.iter_mut().enumerate() {
                let corners =
                    frustum_corners(camera, aspect_ratio, splits[index], splits[index + 1]);
                *cascade = cascade_projection(
                    light_direction,
                    &corners,
                    &scene_corners,
                    self.shadow_map_size,
                );
            }
        }
        // The dynamic lights nearest to this camera (points and spots under
        // one combined budget), selected once: the point shadows and the
        // packed globals both read them.
        let (selected_points, selected_spots) =
            select_dynamic_lights(&context.point_lights, &context.spot_lights, camera.position);
        // Point-light shadows for the nearest casting lights. The selected
        // point lights are nearest first, so the first casting ones win.
        let point_shadows = if context.shadows_enabled {
            plan_point_shadows(&selected_points)
        } else {
            Vec::new()
        };
        // Every cascade has its own list of casters: a tree that cannot reach the
        // map of a cascade cannot change the depth of that map.
        let mut shadow_grouped: [HashMap<BatchKey, Vec<InstanceVertex>>; CASCADE_COUNT] =
            std::array::from_fn(|_| HashMap::new());
        // One list for every point shadow face: a caster may be outside every
        // cascade but still inside a lantern's cube.
        let mut point_shadow_grouped: HashMap<BatchKey, Vec<InstanceVertex>> = HashMap::new();
        // The frustum the batched instances are culled against, and the XZ
        // projection of it: the batch grid only scans cells inside that box.
        let batch_planes = frustum_planes(view_projection);
        let batch_xz = {
            let corners = frustum_corners(camera, aspect_ratio, camera.near, camera.far);
            let mut min = Vec3::splat(f32::INFINITY);
            let mut max = Vec3::splat(f32::NEG_INFINITY);
            for corner in corners {
                min = min.min(corner);
                max = max.max(corner);
            }
            (Vec2::new(min.x, min.z), Vec2::new(max.x, max.z))
        };
        // The materials of the frame, interned: the instances share a handful
        // of materials, and a batch key carrying an id instead of nine texture
        // paths stays cheap to clone and hash for every shadow cascade.
        let mut material_ids: HashMap<MaterialTextures, u32> = HashMap::new();
        let mut frame_materials: Vec<MaterialTextures> = Vec::new();
        for (instance, joint_offset) in instances.iter().zip(&joint_offsets) {
            let mesh = self.instance_mesh_key(device, instance);
            let mut maps = instance.maps.clone();
            if maps.base_color.is_none() {
                maps.base_color = instance.texture.clone();
            }
            let material = match material_ids.entry(maps) {
                std::collections::hash_map::Entry::Occupied(slot) => *slot.get(),
                std::collections::hash_map::Entry::Vacant(slot) => {
                    let id = frame_materials.len() as u32;
                    self.load_material_textures(device, slot.key());
                    frame_materials.push(slot.key().clone());
                    slot.insert(id);
                    id
                }
            };
            let key = BatchKey {
                mesh,
                material,
                double_sided: instance.alpha_cutout,
                water: instance.water,
            };
            let make_vertex = |model: Mat4| InstanceVertex {
                model: model.to_cols_array_2d(),
                base_color: instance.base_color,
                material: [
                    instance.metallic,
                    instance.roughness.clamp(0.04, 1.0),
                    // The terrain-paint gate. This component carried a
                    // constant 0.0 before (no shader read it), so the flag
                    // rides here instead of growing the instance vertex
                    // layout every pipeline shares.
                    f32::from(instance.terrain_paint),
                    if instance.alpha_cutout {
                        instance.alpha_threshold.max(0.01)
                    } else {
                        0.0
                    },
                ],
                splat_mode: f32::from(instance.splat_blend),
                water_mode: f32::from(instance.water),
                wind: instance.wind,
                wind_height: instance.wind_height,
                emissive_factor: [
                    instance.emissive_factor[0],
                    instance.emissive_factor[1],
                    instance.emissive_factor[2],
                    0.0,
                ],
                emissive_color: [
                    instance.emissive_color[0],
                    instance.emissive_color[1],
                    instance.emissive_color[2],
                    0.0,
                ],
                terrain_bands: instance.terrain_bands,
                joint_offset: *joint_offset,
                morph_weights: instance.morph_weights,
                billboard: f32::from(instance.billboard),
            };
            let casts_shadow = instance.cast_shadow && !instance.water;
            match &instance.instances {
                Some(batch) => {
                    let model_scale = {
                        let x = instance.model.x_axis.length();
                        let y = instance.model.y_axis.length();
                        let z = instance.model.z_axis.length();
                        x.max(y).max(z)
                    };
                    let in_view = |center: Vec3, radius: f32| {
                        batch_planes
                            .iter()
                            .all(|plane| plane.truncate().dot(center) + plane.w >= -radius)
                    };
                    // View pass: the grid prunes cells outside the frustum.
                    // Casts for the shadow maps happen in the same walk.
                    batch.for_each_visible(
                        &batch_planes,
                        batch_xz,
                        camera.position,
                        context.instance_distance,
                        |_index, batch_matrix, local_center, local_radius| {
                            let centre = instance.model.transform_point3(local_center);
                            let radius = local_radius * model_scale;
                            let model = instance.model * batch_matrix;
                            let vertex = make_vertex(model);
                            if shadows_requested && casts_shadow {
                                for (index, cascade) in cascades.iter().enumerate() {
                                    if cascade.valid
                                        && sphere_reaches_ortho_cascade(
                                            &cascade.matrix,
                                            centre,
                                            radius,
                                        )
                                    {
                                        shadow_grouped[index]
                                            .entry(key.clone())
                                            .or_default()
                                            .push(vertex);
                                    }
                                }
                            }
                            if !point_shadows.is_empty() && casts_shadow {
                                for shadow in &point_shadows {
                                    if (centre - shadow.position).length_squared()
                                        <= (shadow.far + radius).powi(2)
                                    {
                                        point_shadow_grouped
                                            .entry(key.clone())
                                            .or_default()
                                            .push(vertex);
                                        break;
                                    }
                                }
                            }
                            grouped.entry(key.clone()).or_default().push(vertex);
                        },
                    );
                    // Casts for instances the view pass rejected: a tree
                    // behind the camera can still throw a shadow onto the
                    // ground in front of it. Cheap cascade-only walk.
                    if shadows_requested && casts_shadow {
                        batch.for_each(
                            camera.position,
                            context.instance_distance,
                            |_index, batch_matrix, local_center, local_radius| {
                                let centre = instance.model.transform_point3(local_center);
                                let radius = local_radius * model_scale;
                                if in_view(centre, radius) {
                                    return;
                                }
                                let model = instance.model * batch_matrix;
                                let mut cast = false;
                                for (index, cascade) in cascades.iter().enumerate() {
                                    if cascade.valid
                                        && sphere_reaches_ortho_cascade(
                                            &cascade.matrix,
                                            centre,
                                            radius,
                                        )
                                    {
                                        shadow_grouped[index]
                                            .entry(key.clone())
                                            .or_default()
                                            .push(make_vertex(model));
                                        cast = true;
                                    }
                                }
                                if !point_shadows.is_empty() {
                                    let _ = cast;
                                    for shadow in &point_shadows {
                                        if (centre - shadow.position).length_squared()
                                            <= (shadow.far + radius).powi(2)
                                        {
                                            point_shadow_grouped
                                                .entry(key.clone())
                                                .or_default()
                                                .push(make_vertex(model));
                                            break;
                                        }
                                    }
                                }
                            },
                        );
                    }
                }
                None => {
                    let vertex = make_vertex(instance.model);
                    if shadows_requested
                        && casts_shadow
                        && let Some((minimum, maximum)) =
                            self.instance_world_bounds(&key.mesh, instance.model)
                    {
                        for (index, cascade) in cascades.iter().enumerate() {
                            if cascade.valid && cascade_reaches(&cascade.matrix, minimum, maximum) {
                                shadow_grouped[index]
                                    .entry(key.clone())
                                    .or_default()
                                    .push(vertex);
                            }
                        }
                    }
                    if !point_shadows.is_empty() && casts_shadow {
                        point_shadow_grouped
                            .entry(key.clone())
                            .or_default()
                            .push(vertex);
                    }
                    grouped.entry(key).or_default().push(vertex);
                }
            }
        }
        let shadows_enabled =
            shadows_requested && shadow_grouped.iter().any(|cascade| !cascade.is_empty());
        // The bind groups of the interned materials, in id order: the draw
        // paths index this list by `BatchKey::material`. Set before the shadow
        // maps, which are drawn from inside this function.
        let bind_groups = frame_materials
            .iter()
            .map(|maps| {
                self.material_bind_groups
                    .get(maps)
                    .cloned()
                    .expect("every interned material was loaded")
            })
            .collect::<Vec<_>>();
        self.frame_materials = frame_materials;
        self.frame_material_bind_groups = bind_groups;
        let sky_mode = if context.legacy_background {
            -1.0
        } else {
            match environment.sky.mode {
                SkyMode::Solid => 0.0,
                SkyMode::Gradient => 1.0,
                SkyMode::Procedural => 2.0,
                SkyMode::Atmosphere => 3.0,
                SkyMode::Hdri => 4.0,
            }
        };
        let tone_mapping = if self.target_is_hdr {
            -1.0
        } else {
            match environment.tone_mapping {
                ToneMappingMode::Linear => 0.0,
                ToneMappingMode::Reinhard => 1.0,
                ToneMappingMode::Aces => 2.0,
            }
        };
        // The dynamic lights packed into the globals.
        let (point_light_params, point_lights, spot_lights) =
            pack_dynamic_lights(&selected_points, &selected_spots);
        let mut point_shadow_layers = [[-1.0, 0.0, 0.0, 0.0]; MAX_POINT_LIGHTS];
        for (slot, shadow) in point_shadows.iter().enumerate() {
            if shadow.light < MAX_POINT_LIGHTS {
                point_shadow_layers[shadow.light] =
                    [slot as f32, shadow.far, POINT_SHADOW_BIAS, 0.0];
            }
        }
        // The march source is the prepass depth in both AO modes (see
        // `ssr_depth_source` for why the scene pass's own depth attachment
        // cannot be sampled). Keeping the choice explicit here is the one
        // place a future source would change the enable rule below.
        let ssr_depth = ssr_depth_source(context.ambient_occlusion.enabled);
        let ssr_w = match ssr_depth {
            SsrDepthSource::PrepassDepth => {
                ssr_enable_value(context.ambient_occlusion.enabled, self.ssr_readiness(size))
            }
        };
        let globals = Globals {
            view_projection: view_projection.to_cols_array_2d(),
            inverse_view_projection: view_projection.inverse().to_cols_array_2d(),
            light_view_projection_0: cascades[0].matrix.to_cols_array_2d(),
            light_view_projection_1: cascades[1].matrix.to_cols_array_2d(),
            light_view_projection_2: cascades[2].matrix.to_cols_array_2d(),
            camera_position: camera.position.extend(1.0).to_array(),
            camera_forward: (camera.target - camera.position)
                .normalize_or_zero()
                .extend(0.0)
                .to_array(),
            light_direction: light_direction.extend(0.0).to_array(),
            light_color: [light_color[0], light_color[1], light_color[2], 1.0],
            ambient_color: [
                environment.ambient_color[0] * environment.ambient_intensity,
                environment.ambient_color[1] * environment.ambient_intensity,
                environment.ambient_color[2] * environment.ambient_intensity,
                1.0,
            ],
            sky_solid_color: [
                environment.sky.solid_color[0],
                environment.sky.solid_color[1],
                environment.sky.solid_color[2],
                1.0,
            ],
            sky_top_color: [
                environment.sky.top_color[0],
                environment.sky.top_color[1],
                environment.sky.top_color[2],
                1.0,
            ],
            sky_horizon_color: [
                environment.sky.horizon_color[0],
                environment.sky.horizon_color[1],
                environment.sky.horizon_color[2],
                1.0,
            ],
            sky_bottom_color: [
                environment.sky.bottom_color[0],
                environment.sky.bottom_color[1],
                environment.sky.bottom_color[2],
                1.0,
            ],
            environment_params: [
                environment.exposure,
                sky_mode,
                environment.sky.sun_disc_intensity,
                environment.fog_density,
            ],
            render_params: [
                tone_mapping,
                f32::from(shadows_enabled),
                1.0 / self.shadow_map_size as f32,
                // The margin of the shadow in world metres. The shader turns it
                // into the bias of the depth of the map, which depends on how
                // deep the map reaches.
                SHADOW_WORLD_MARGIN,
            ],
            fog_color: [
                environment.fog_color[0],
                environment.fog_color[1],
                environment.fog_color[2],
                1.0,
            ],
            time_seconds: [
                // A monotonic clock that starts at zero. The wave phase is the sum of the
                // world position and this time, so it has to keep a fine resolution: the
                // Unix epoch in an `f32` has a resolution of minutes and would freeze
                // every wave in place.
                self.animation_time_override
                    .unwrap_or_else(|| self.animation_start.elapsed().as_secs_f32()),
                0.0,
                0.0,
                0.0,
            ],
            atmosphere_params: [
                environment.sky.cloud_coverage,
                environment.sky.atmosphere_strength,
                environment.sky.mie_asymmetry,
                environment.sky.cloud_brightness,
            ],
            fog_params: [
                environment.fog_height_falloff,
                environment.fog_base_height,
                environment.fog_sky_blend,
                0.0,
            ],
            ibl_params: [
                environment.sky.ibl_intensity.clamp(0.0, 1.0),
                (crate::ibl::PREFILTER_MIPS - 1) as f32,
                0.0,
                0.0,
            ],
            shadow_params: [splits[1], splits[2], CASCADE_COUNT as f32, shadow_far],
            cascade_params: [
                cascades[0].depth_range,
                cascades[1].depth_range,
                cascades[2].depth_range,
                0.0,
            ],
            // The size of a texel of the map of the cascade, in world metres. The
            // shader turns it into the margin of the shadow, which depends on
            // how steep the surface is.
            cascade_offsets: [
                cascades[0].texel_size,
                cascades[1].texel_size,
                cascades[2].texel_size,
                0.0,
            ],
            // The ambient occlusion and the screen-space reflections. The
            // radius says how far the search reaches and the strength says
            // how much of the finding is used. When the occlusion is
            // switched off, the strength is zero, so the sky light is left
            // alone.
            ao_ssr_params: [
                context.ambient_occlusion.radius.max(0.01),
                if context.ambient_occlusion.enabled {
                    context.ambient_occlusion.intensity.clamp(0.0, 1.0)
                } else {
                    0.0
                },
                crate::ao::SAMPLES as f32,
                // w: screen-space reflections are usable this frame. The
                // march reads the prepass depth in both modes (see
                // `ssr_depth_source`): with the occlusion on, the hosts
                // draw it with the occlusion prepass; with it off, they
                // draw the depth alone via `render_depth_prepass`. The
                // enable value therefore follows SSR readiness only and
                // never the occlusion toggle — the Legacy/Low presets,
                // which switch the occlusion off, keep their reflections.
                ssr_w,
            ],
            // The size of the picture, so that the shaders can turn a place on
            // the screen into a place in the texture.
            screen_params: [
                size.0.max(1) as f32,
                size.1.max(1) as f32,
                1.0 / size.0.max(1) as f32,
                1.0 / size.1.max(1) as f32,
            ],
            point_light_params,
            point_lights,
            spot_lights,
            point_shadow_layers,
        };
        queue.write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));

        // The environment maps of the image based lighting. They are rebuilt when the
        // sky changes, not on every frame: the sky cube map is rendered into and then
        // convolved, which is far too much work to do every frame.
        let sky_key = crate::ibl::sky_key(&context.environment, context.directional_light.as_ref())
            ^ self.hdri_key.unwrap_or(0);
        if self.ibl_key != Some(sky_key) {
            self.ibl = crate::ibl::IblMaps::build(
                device,
                queue,
                &self.ibl_layout,
                &self.globals_layout,
                &self.bind_group,
                &self.hdri_layout,
                &self.hdri_bind_group,
            );
            self.ibl_key = Some(sky_key);
        }

        let batches = Self::upload_batches(
            device,
            queue,
            grouped,
            &mut self.instance_buffer,
            &mut self.instance_capacity,
            &mut self.instance_upload,
        );
        let mut shadow_batches: [Vec<(BatchKey, u32, u32)>; CASCADE_COUNT] =
            std::array::from_fn(|_| Vec::new());
        for index in 0..CASCADE_COUNT {
            shadow_batches[index] = Self::upload_batches(
                device,
                queue,
                std::mem::take(&mut shadow_grouped[index]),
                &mut self.shadow_instance_buffers[index],
                &mut self.shadow_instance_capacities[index],
                &mut self.shadow_instance_uploads[index],
            );
        }
        let point_shadow_batches = Self::upload_batches(
            device,
            queue,
            point_shadow_grouped,
            &mut self.point_shadow_instance_buffer,
            &mut self.point_shadow_instance_capacity,
            &mut self.point_shadow_instance_upload,
        );

        self.shadow_draw_calls = if shadows_enabled || !point_shadows.is_empty() {
            self.render_shadow_maps(
                device,
                queue,
                &shadow_batches,
                &cascades,
                &point_shadows,
                &point_shadow_batches,
            )
        } else {
            0
        };
        self.frame_batches = batches;
    }

    /// Draws the depth and the normals of the scene and finds the occlusion.
    ///
    /// The depth and the normals are drawn into textures of their own, so that
    /// they can be read while the picture is being drawn. The search then looks
    /// for the horizon of the sky around every pixel, and the smoothing takes
    /// the noise out of the result.
    ///
    /// The picture has to be drawn with the same viewport, or the depth would
    /// belong to a different image.
    pub fn render_ambient_occlusion(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        device: &wgpu::Device,
        viewport: Option<Viewport>,
    ) {
        self.render_depth_prepass(encoder, viewport);
        let Some(targets) = self.ao_targets.as_ref() else {
            return;
        };
        let (Some(search), Some(blur)) = (
            self.ao_search_bind_group.as_ref(),
            self.ao_blur_bind_group.as_ref(),
        ) else {
            return;
        };
        self.ao_pass
            .render(encoder, &self.bind_group, search, blur, targets);
        let _ = device;
    }

    /// Draws only the depth and the normals of the scene, without searching
    /// for the occlusion or smoothing it.
    ///
    /// This is the first pass of `render_ambient_occlusion`, factored out
    /// for the frames where the occlusion is off but the water still needs
    /// a current depth to march its reflections against: the prepass depth
    /// is the SSR march source in both modes (see `ssr_depth_source`), and
    /// drawing it costs one geometry pass over the non-water batches — no
    /// search, no blur, no copy. Marks the depth fresh for `draw_scene`;
    /// `prepare` clears the marker at the top of the next frame.
    pub fn render_depth_prepass(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        viewport: Option<Viewport>,
    ) {
        let Some(targets) = self.ao_targets.as_ref() else {
            return;
        };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vela-ao-prepass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.normal_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let Some(viewport) = viewport {
                pass.set_viewport(
                    viewport.x,
                    viewport.y,
                    viewport.width.max(1.0),
                    viewport.height.max(1.0),
                    0.0,
                    1.0,
                );
                pass.set_scissor_rect(
                    viewport.x.max(0.0) as u32,
                    viewport.y.max(0.0) as u32,
                    viewport.width.max(1.0) as u32,
                    viewport.height.max(1.0) as u32,
                );
            }
            pass.set_bind_group(0, &self.bind_group, &[]);
            // The prepass layout mirrors the scene's groups for the shared
            // vertex shader, so every index has to be bound even though the
            // depth/normal fragment only reads the material.
            pass.set_bind_group(2, &self.shadow_bind_group, &[]);
            pass.set_bind_group(3, &self.ibl.bind_group, &[]);
            pass.set_bind_group(4, &self.ao_white_bind_group, &[]);
            pass.set_bind_group(5, &self.joint_bind_group, &[]);
            self.draw_prepass(&mut pass);
        }
        self.depth_prepass_rendered = true;
    }

    /// Draws the geometry into the depth and the normals of the occlusion.
    ///
    /// The water is left out: it is transparent, so it does not block the sky.
    fn draw_prepass(&self, pass: &mut wgpu::RenderPass<'_>) {
        for (key, first_instance, count) in &self.frame_batches {
            if key.water {
                continue;
            }
            let Some(mesh) = self.meshes.get(&key.mesh) else {
                continue;
            };
            if key.double_sided {
                pass.set_pipeline(&self.ao_prepass_cutout_pipeline);
            } else {
                pass.set_pipeline(&self.ao_prepass_pipeline);
            }
            let material_bind_group = self
                .frame_material_bind_groups
                .get(key.material as usize)
                .unwrap_or(&self.default_texture_bind_group);
            pass.set_bind_group(1, material_bind_group, &[]);
            pass.set_bind_group(
                6,
                mesh.morph_bind_group
                    .as_ref()
                    .unwrap_or(&self.empty_morph_bind_group),
                &[],
            );
            pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.set_vertex_buffer(1, self.instance_buffer.slice(..));
            pass.draw_indexed(
                0..mesh.index_count,
                0,
                *first_instance..*first_instance + *count,
            );
        }
    }

    /// Makes sure that the textures of the occlusion have the size of the picture.
    ///
    /// The textures are made when they are needed and thrown away when the
    /// picture changes size, so that a small window does not hold the textures
    /// of a large one.
    pub fn ensure_ambient_occlusion_targets(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) {
        self.ensure_prepass_targets(device, width, height);
    }

    /// Makes sure that everything the screen-space reflections need has the
    /// size of the picture, whether or not the occlusion is computed.
    ///
    /// The reflections march against the prepass depth and read the
    /// previous frame's colour, so both textures (and their bind groups)
    /// exist independently of the occlusion toggle. The occlusion-only
    /// textures (raw and blurred) ride along because the targets are built
    /// as one set; they simply stay unwritten while the occlusion is off.
    /// Hosts call this on the occlusion-off path when the frame contains
    /// water (see `frame_has_water`).
    pub fn ensure_ssr_targets(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        self.ensure_prepass_targets(device, width, height);
    }

    fn ensure_prepass_targets(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        if self
            .ao_targets
            .as_ref()
            .is_some_and(|targets| targets.width == width && targets.height == height)
        {
            return;
        }
        let targets = crate::ao::AoTargets::new(device, width, height);
        // The reflection history is sized with the prepass targets, in
        // whichever mode ensured them. A size change throws the old frame
        // away (ready goes back to false), so the water falls back to the
        // sky until one new frame has been copied.
        let history_at_size = self
            .ssr_history
            .as_ref()
            .is_some_and(|history| history.width == width && history.height == height);
        if !history_at_size {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vela-ssr-history"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.color_format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.ssr_history = Some(SsrHistory {
                texture,
                view,
                width,
                height,
            });
            self.ssr_history_ready = false;
        }
        let history_view = self
            .ssr_history
            .as_ref()
            .map(|history| history.view.clone())
            .unwrap_or_else(|| self.default_view.clone());
        self.ao_search_bind_group = Some(self.ao_pass.search_bind_group(device, &targets));
        self.ao_blur_bind_group = Some(self.ao_pass.blur_bind_group(device, &targets));
        self.ao_read_bind_group = Some(self.ao_pass.read_bind_group(
            device,
            &targets,
            &history_view,
        ));
        // The same layout with a white occlusion stand-in, for the frames
        // where the occlusion is off but the reflections are on. No new
        // texture and no layout change: the white view, the prepass depth
        // and the history are all textures the renderer already owns.
        let white_view = self.default_view.clone();
        self.ssr_read_bind_group =
            Some(
                self.ao_pass
                    .ssr_read_bind_group(device, &targets, &history_view, &white_view),
            );
        self.ao_targets = Some(targets);
    }

    /// Reads the smoothed occlusion back to the CPU.
    ///
    /// The occlusion is found by the graphics card, so the only way to check it
    /// is to read the numbers back and look at them. The result holds one byte
    /// per pixel, in the order of the rows and the columns of the picture.
    pub fn read_ambient_occlusion(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Option<(u32, u32, Vec<u8>)> {
        let targets = self.ao_targets.as_ref()?;
        let width = targets.width;
        let height = targets.height;
        // A copy has to start and end on a row of 256 bytes.
        let padded_row_bytes = width.div_ceil(256) * 256;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vela-ao-readback"),
            size: u64::from(padded_row_bytes) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vela-ao-readback-encoder"),
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &targets.blurred,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row_bytes),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(Some(encoder.finish()));
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        let mut mapped = None;
        for _ in 0..100 {
            let _ = device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_millis(100)),
            });
            if let Ok(result) = receiver.try_recv() {
                mapped = Some(result);
                break;
            }
        }
        mapped
            .and_then(|result| result.ok())
            .expect("the ambient occlusion could not be read back");
        let data = buffer
            .slice(..)
            .get_mapped_range()
            .expect("the readback buffer could not be read");
        let mut pixels = Vec::with_capacity((width * height) as usize);
        for row in 0..height {
            let start = row as usize * padded_row_bytes as usize;
            pixels.extend_from_slice(&data[start..start + width as usize]);
        }
        drop(data);
        buffer.unmap();
        Some((width, height, pixels))
    }

    /// The readiness of the reflection inputs at the size of the picture.
    ///
    /// The depth half is the prepass depth texture, ensured by
    /// `ensure_ssr_targets`/`ensure_ambient_occlusion_targets` alike — it no
    /// longer depends on the occlusion being computed, only on the targets
    /// existing at this size (which the hosts guarantee whenever the frame
    /// contains water).
    fn ssr_readiness(&self, size: (u32, u32)) -> SsrReadiness {
        SsrReadiness {
            history_ready: self.ssr_history_ready,
            depth_at_size: self.ao_targets.as_ref().is_some_and(|targets| {
                targets.width == size.0.max(1) && targets.height == size.1.max(1)
            }),
            history_at_size: self.ssr_history.as_ref().is_some_and(|history| {
                history.width == size.0.max(1) && history.height == size.1.max(1)
            }),
        }
    }

    /// Whether the prepared frame contains water.
    ///
    /// The hosts use this on the occlusion-off path to decide whether to
    /// draw the depth prepass for the reflections: a frame without water
    /// never samples the march depth, so redrawing the geometry for it
    /// would be pure cost. Must be asked after `prepare`, which is what
    /// fills `frame_batches`.
    pub fn frame_has_water(&self) -> bool {
        self.frame_batches.iter().any(|(key, _, _)| key.water)
    }

    /// Copies the finished scene colour into the reflection history.
    ///
    /// Call after the scene pass and before the encoder is submitted: the
    /// runtime copies its HDR target, the editor copies the viewport rectangle
    /// of the surface it just drew (the UI is drawn afterwards, so it never
    /// enters the reflection). A copy that does not fit the history is
    /// ignored and the water simply keeps falling back.
    pub fn copy_ssr_history(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::Texture,
        origin: (u32, u32),
        size: (u32, u32),
    ) {
        let Some(history) = self.ssr_history.as_ref() else {
            return;
        };
        if size.0 == 0
            || size.1 == 0
            || origin.0 + size.0 > history.width
            || origin.1 + size.1 > history.height
        {
            return;
        }
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: source,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: origin.0,
                    y: origin.1,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &history.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: origin.0,
                    y: origin.1,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
        );
        self.ssr_history_ready = true;
    }

    /// Draws the picture.
    pub fn draw_scene(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        context: &SceneRenderContext,
    ) -> RenderMetrics {
        render_pass.set_bind_group(0, &self.bind_group, &[]);
        render_pass.set_pipeline(&self.environment_pipeline);
        // The background's own group: the equirect HDRI (group 1 of the
        // environment pipeline, rebound below for the scene's materials).
        render_pass.set_bind_group(1, &self.hdri_bind_group, &[]);
        render_pass.draw(0..3, 0..1);
        let mut metrics = RenderMetrics {
            draw_calls: 1,
            shadow_draw_calls: self.shadow_draw_calls,
            ..RenderMetrics::default()
        };

        render_pass.set_bind_group(1, &self.default_texture_bind_group, &[]);
        render_pass.set_bind_group(2, &self.shadow_bind_group, &[]);
        render_pass.set_bind_group(3, &self.ibl.bind_group, &[]);
        // The occlusion of the screen, the reflection depth and the
        // reflection history travel in one group (see `group4_choice`).
        // With the occlusion on, its group carries the blurred result.
        // With it off but this frame's depth prepass drawn, the SSR group
        // carries a white stand-in for the occlusion (which also leaves
        // the ambient light alone) plus the fresh depth, so the water
        // marches identically in both modes. Otherwise every binding is
        // inert and the shader's enable flag keeps the march dark anyway.
        match group4_choice(
            context.ambient_occlusion.enabled,
            self.ao_read_bind_group.is_some(),
            self.depth_prepass_rendered,
            self.ssr_read_bind_group.is_some(),
        ) {
            Group4Choice::OcclusionRead => {
                if let Some(group) = self.ao_read_bind_group.as_ref() {
                    render_pass.set_bind_group(4, group, &[]);
                } else {
                    render_pass.set_bind_group(4, &self.ao_white_bind_group, &[]);
                }
            }
            Group4Choice::SsrRead => {
                if let Some(group) = self.ssr_read_bind_group.as_ref() {
                    render_pass.set_bind_group(4, group, &[]);
                } else {
                    render_pass.set_bind_group(4, &self.ao_white_bind_group, &[]);
                }
            }
            Group4Choice::White => {
                render_pass.set_bind_group(4, &self.ao_white_bind_group, &[]);
            }
        }
        // The joint palette of the skinned meshes.
        render_pass.set_bind_group(5, &self.joint_bind_group, &[]);
        // The grid shares the scene layout but has no blend shapes: bind the
        // empty delta buffer (the batch loop rebinds it per mesh).
        render_pass.set_bind_group(6, &self.empty_morph_bind_group, &[]);
        if context.show_grid {
            render_pass.set_pipeline(&self.grid_pipeline);
            render_pass.set_vertex_buffer(0, self.grid.vertex_buffer.slice(..));
            render_pass
                .set_index_buffer(self.grid.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.set_vertex_buffer(1, self.grid_instance_buffer.slice(..));
            render_pass.draw_indexed(0..self.grid.index_count, 0, 0..1);
            metrics.draw_calls += 1;
        }

        for (key, first_instance, count) in &self.frame_batches {
            let Some(mesh) = self.meshes.get(&key.mesh) else {
                continue;
            };
            if key.water {
                render_pass.set_pipeline(&self.water_pipeline);
            } else if key.double_sided {
                render_pass.set_pipeline(&self.cutout_pipeline);
            } else {
                render_pass.set_pipeline(&self.pipeline);
            }
            let material_bind_group = self
                .frame_material_bind_groups
                .get(key.material as usize)
                .unwrap_or(&self.default_texture_bind_group);
            render_pass.set_bind_group(1, material_bind_group, &[]);
            render_pass.set_bind_group(
                6,
                mesh.morph_bind_group
                    .as_ref()
                    .unwrap_or(&self.empty_morph_bind_group),
                &[],
            );
            render_pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            render_pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.set_vertex_buffer(1, self.instance_buffer.slice(..));
            render_pass.draw_indexed(
                0..mesh.index_count,
                0,
                *first_instance..*first_instance + *count,
            );
            metrics.draw_calls += 1;
            metrics.triangles += (mesh.index_count / 3) as u64 * *count as u64;
            metrics.instances += count;
        }

        if self.overlay_vertex_count > 0 {
            render_pass.set_pipeline(&self.overlay_pipeline);
            render_pass.set_bind_group(0, &self.bind_group, &[]);
            render_pass.set_vertex_buffer(0, self.overlay_buffer.slice(..));
            render_pass.draw(0..self.overlay_vertex_count as u32, 0..1);
            metrics.draw_calls += 1;
        }
        metrics
    }

    fn upload_batches(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        grouped: HashMap<BatchKey, Vec<InstanceVertex>>,
        buffer: &mut wgpu::Buffer,
        capacity: &mut usize,
        state: &mut UploadState,
    ) -> Vec<(BatchKey, u32, u32)> {
        // The batches are drained, not cloned by key: cloning every key and
        // then hashing it again on remove was several milliseconds a frame on a
        // dense forest. Sorting the entries directly keeps the water-last order
        // without a debug-format allocation per key.
        let mut entries = grouped.into_iter().collect::<Vec<_>>();
        entries.sort_by(|(a, _), (b, _)| {
            (a.water, a.mesh.label(), a.material).cmp(&(b.water, b.mesh.label(), b.material))
        });
        let total = entries.iter().map(|(_, batch)| batch.len()).sum();
        let mut upload = Vec::with_capacity(total);
        let mut batches = Vec::with_capacity(entries.len());
        for (key, batch) in entries {
            let first_instance = upload.len() as u32;
            let count = batch.len() as u32;
            upload.extend_from_slice(&batch);
            batches.push((key, first_instance, count));
        }
        let required = upload.len().max(1);
        let mut resized = false;
        if required > *capacity {
            *capacity = required.next_power_of_two();
            *buffer = create_instance_buffer(device, *capacity);
            resized = true;
        }
        if !upload.is_empty() {
            let bytes = bytemuck::cast_slice(&upload);
            // The buffer only has to be written when the bytes are different from
            // the ones of the last write. A scene that stands still writes its
            // instances once and then leaves the graphics card alone.
            if state.needs_write(bytes, resized) {
                queue.write_buffer(buffer, 0, bytes);
                state.remember(bytes);
            }
        }
        batches
    }

    fn expand_instance_bounds(&self, mesh: &MeshKey, model: Mat4, bounds: &mut SceneBounds) {
        let Some(mesh) = self.meshes.get(mesh) else {
            return;
        };
        let minimum = Vec3::from_array(mesh.local_min);
        let maximum = Vec3::from_array(mesh.local_max);
        for x in [minimum.x, maximum.x] {
            for y in [minimum.y, maximum.y] {
                for z in [minimum.z, maximum.z] {
                    bounds.expand_point(model.transform_point3(Vec3::new(x, y, z)));
                }
            }
        }
    }

    /// The bounds of one instance in the world.
    ///
    /// The box is the box of the mesh with the model matrix applied to its eight
    /// corners. It is bigger than the real shape of a rotated mesh, which is
    /// harmless: it only has to tell whether a caster can reach a shadow map.
    fn instance_world_bounds(&self, mesh: &MeshKey, model: Mat4) -> Option<(Vec3, Vec3)> {
        let mesh = self.meshes.get(mesh)?;
        let minimum = Vec3::from_array(mesh.local_min);
        let maximum = Vec3::from_array(mesh.local_max);
        let mut low = Vec3::INFINITY;
        let mut high = Vec3::NEG_INFINITY;
        for x in [minimum.x, maximum.x] {
            for y in [minimum.y, maximum.y] {
                for z in [minimum.z, maximum.z] {
                    let point = model.transform_point3(Vec3::new(x, y, z));
                    low = low.min(point);
                    high = high.max(point);
                }
            }
        }
        Some((low, high))
    }

    /// Draws the shadow map of every cascade.
    ///
    /// Every cascade has a map of its own and is drawn with its own matrix, so
    /// the shadow of the ground near the camera is sharp and the shadow of a
    /// tree far away is coarse.
    fn render_shadow_maps(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        batches: &[Vec<(BatchKey, u32, u32)>; CASCADE_COUNT],
        cascades: &[Cascade; CASCADE_COUNT],
        point_shadows: &[PointShadow],
        point_batches: &[(BatchKey, u32, u32)],
    ) -> u32 {
        // The matrices of the cascades and of every point-shadow face go into
        // one buffer, one slot each (a matrix and the light data the linear
        // depth needs). The shadow pass picks its slot with a dynamic offset.
        let alignment = self.shadow_cascade_alignment as usize;
        let slots = CASCADE_COUNT + MAX_SHADOW_POINT_LIGHTS * 6;
        let mut data = vec![0u8; alignment * slots];
        let mut write_slot = |index: usize, matrix: Mat4, light: [f32; 4]| {
            let matrix = matrix.to_cols_array_2d();
            let bytes = bytemuck::bytes_of(&matrix);
            data[index * alignment..index * alignment + bytes.len()].copy_from_slice(bytes);
            let light = bytemuck::bytes_of(&light);
            data[index * alignment + 64..index * alignment + 64 + light.len()]
                .copy_from_slice(light);
        };
        for (index, cascade) in cascades.iter().enumerate() {
            write_slot(index, cascade.matrix, [0.0; 4]);
        }
        for (slot, shadow) in point_shadows.iter().enumerate() {
            for (face, matrix) in shadow.matrices.iter().enumerate() {
                write_slot(
                    CASCADE_COUNT + slot * 6 + face,
                    *matrix,
                    shadow.position.extend(shadow.far).to_array(),
                );
            }
        }
        queue.write_buffer(&self.shadow_cascade_buffer, 0, &data);

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vela-shadow-encoder"),
        });
        let mut draw_calls = 0;
        for index in 0..CASCADE_COUNT {
            let last = index + 1 == CASCADE_COUNT;
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vela-shadow-pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_views[index],
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: self.timestamps.as_ref().and_then(|timestamps| {
                    // The measurement covers the whole shadow pass, so the clock
                    // starts at the first cascade and stops at the last one. The
                    // passes in between carry no time of their own.
                    if index != 0 && !last {
                        return None;
                    }
                    Some(wgpu::RenderPassTimestampWrites {
                        query_set: timestamps.query_set(),
                        beginning_of_pass_write_index: if index == 0 {
                            Some(crate::timestamps::SHADOW_START)
                        } else {
                            None
                        },
                        end_of_pass_write_index: if last {
                            Some(crate::timestamps::SHADOW_END)
                        } else {
                            None
                        },
                    })
                }),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_bind_group(
                1,
                &self.shadow_cascade_bind_group,
                &[(index as u32 * self.shadow_cascade_alignment)],
            );
            pass.set_bind_group(3, &self.joint_bind_group, &[]);
            pass.set_pipeline(&self.shadow_pipeline);
            for (key, first_instance, count) in &batches[index] {
                let Some(mesh) = self.meshes.get(&key.mesh) else {
                    continue;
                };
                // The batch's own material textures, for the foliage alpha
                // test in the shadow fragment shader.
                let material_bind_group = self
                    .frame_material_bind_groups
                    .get(key.material as usize)
                    .unwrap_or(&self.default_texture_bind_group);
                pass.set_bind_group(2, material_bind_group, &[]);
                pass.set_bind_group(
                    4,
                    mesh.morph_bind_group
                        .as_ref()
                        .unwrap_or(&self.empty_morph_bind_group),
                    &[],
                );
                pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.set_vertex_buffer(1, self.shadow_instance_buffers[index].slice(..));
                pass.draw_indexed(
                    0..mesh.index_count,
                    0,
                    *first_instance..*first_instance + *count,
                );
                draw_calls += 1;
            }
        }
        // Every face of every point-light cube, with the same pipeline and
        // one shared list of casters. The timestamps stay on the cascades.
        for (slot, _shadow) in point_shadows.iter().enumerate() {
            for face in 0..6 {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("vela-point-shadow-pass"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.point_shadow_faces[slot * 6 + face],
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_bind_group(1, &self.point_shadow_bind_groups[slot * 6 + face], &[]);
                pass.set_bind_group(3, &self.joint_bind_group, &[]);
                pass.set_pipeline(&self.point_shadow_pipeline);
                for (key, first_instance, count) in point_batches {
                    let Some(mesh) = self.meshes.get(&key.mesh) else {
                        continue;
                    };
                    let material_bind_group = self
                        .frame_material_bind_groups
                        .get(key.material as usize)
                        .unwrap_or(&self.default_texture_bind_group);
                    pass.set_bind_group(2, material_bind_group, &[]);
                    pass.set_bind_group(
                        4,
                        mesh.morph_bind_group
                            .as_ref()
                            .unwrap_or(&self.empty_morph_bind_group),
                        &[],
                    );
                    pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                    pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    pass.set_vertex_buffer(1, self.point_shadow_instance_buffer.slice(..));
                    pass.draw_indexed(
                        0..mesh.index_count,
                        0,
                        *first_instance..*first_instance + *count,
                    );
                    draw_calls += 1;
                }
            }
        }
        queue.submit([encoder.finish()]);
        draw_calls
    }
}

#[allow(clippy::too_many_arguments)]
fn create_texture_gpu(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    rgba: &[u8],
    width: u32,
    height: u32,
    srgb: bool,
    mipmaps: bool,
    preserve_alpha: bool,
) -> wgpu::Texture {
    let levels = if mipmaps {
        mip_levels(rgba, width, height, preserve_alpha)
    } else {
        vec![(rgba.to_vec(), width, height)]
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: if srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        },
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, (pixels, level_width, level_height)) in levels.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(level_width * 4),
                rows_per_image: Some(*level_height),
            },
            wgpu::Extent3d {
                width: *level_width,
                height: *level_height,
                depth_or_array_layers: 1,
            },
        );
    }
    texture
}

/// Builds a complete mip chain with a 2x2 box filter, so distant foliage does not shimmer.
fn mip_levels(
    rgba: &[u8],
    width: u32,
    height: u32,
    preserve_alpha: bool,
) -> Vec<(Vec<u8>, u32, u32)> {
    let mut levels = vec![(rgba.to_vec(), width, height)];
    let (mut pixels, mut w, mut h) = (rgba.to_vec(), width, height);
    while w > 1 || h > 1 {
        let next_w = (w / 2).max(1);
        let next_h = (h / 2).max(1);
        let mut next = vec![0_u8; (next_w * next_h * 4) as usize];
        for y in 0..next_h {
            for x in 0..next_w {
                let mut sum = [0_u32; 4];
                let mut covered = [0_u32; 3];
                let mut covered_samples = 0_u32;
                let mut samples = 0_u32;
                for dy in 0..2 {
                    for dx in 0..2 {
                        let sx = (x * 2 + dx).min(w - 1);
                        let sy = (y * 2 + dy).min(h - 1);
                        let index = ((sy * w + sx) * 4) as usize;
                        for channel in 0..4 {
                            sum[channel] += pixels[index + channel] as u32;
                        }
                        // Alpha-preserving downsample: average only the covered texels' colour
                        // so thin needles do not acquire dark transparent fringes.
                        if preserve_alpha && pixels[index + 3] > 8 {
                            for channel in 0..3 {
                                covered[channel] += pixels[index + channel] as u32;
                            }
                            covered_samples += 1;
                        }
                        samples += 1;
                    }
                }
                let target = ((y * next_w + x) * 4) as usize;
                for channel in 0..3 {
                    next[target + channel] = covered[channel]
                        .checked_div(covered_samples)
                        .unwrap_or_else(|| sum[channel] / samples)
                        as u8;
                }
                // Store the true coverage. The old chain multiplied alpha by
                // 4/3 at every level, so coverage compounded as the mip got
                // smaller and foliage changed density (and flickered) as the
                // sampled level changed. The scene shader now interprets mip
                // alpha as coverage: derivative-softened cutout in the main
                // pass and alpha-to-coverage on the foliage pipeline when
                // MSAA is present. Rounding avoids a systematic dark bias from
                // truncating every 2x2 average.
                let average_alpha = (sum[3] + samples / 2) / samples;
                next[target + 3] = average_alpha.min(255) as u8;
            }
        }
        levels.push((next.clone(), next_w, next_h));
        (pixels, w, h) = (next, next_w, next_h);
    }
    levels
}

/// Persists decoded RGBA pixels as a PNG so imported textures survive project reloads.
pub fn write_rgba_png(
    path: &std::path::Path,
    rgba: &[u8],
    width: u32,
    height: u32,
) -> Result<(), String> {
    image::save_buffer(path, rgba, width, height, image::ColorType::Rgba8)
        .map_err(|error| error.to_string())
}

fn create_instance_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("vela-instances"),
        size: (capacity * std::mem::size_of::<InstanceVertex>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn upload_mesh(device: &wgpu::Device, mesh: &MeshData, label: &str) -> MeshGpu {
    let mut local_min = [f32::INFINITY; 3];
    let mut local_max = [f32::NEG_INFINITY; 3];
    for vertex in &mesh.vertices {
        for axis in 0..3 {
            local_min[axis] = local_min[axis].min(vertex.position[axis]);
            local_max[axis] = local_max[axis].max(vertex.position[axis]);
        }
    }
    if mesh.vertices.is_empty() {
        local_min = [0.0; 3];
        local_max = [0.0; 3];
    }
    let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(&format!("{label}-vertices")),
        contents: bytemuck::cast_slice(&mesh.vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(&format!("{label}-indices")),
        contents: bytemuck::cast_slice(&mesh.indices),
        usage: wgpu::BufferUsages::INDEX,
    });
    MeshGpu {
        vertex_buffer,
        index_buffer,
        index_count: mesh.indices.len() as u32,
        local_min,
        local_max,
        morph_bind_group: None,
    }
}

fn grid_mesh() -> MeshData {
    let mut data = MeshData::default();
    for coordinate in -GRID_SIZE..=GRID_SIZE {
        let coordinate = coordinate as f32;
        data.vertices.push(Vertex::new(
            [coordinate, 0.0, -GRID_SIZE as f32],
            [0.0, 1.0, 0.0],
            [0.0, 0.0],
        ));
        data.vertices.push(Vertex::new(
            [coordinate, 0.0, GRID_SIZE as f32],
            [0.0, 1.0, 0.0],
            [0.0, 0.0],
        ));
        data.vertices.push(Vertex::new(
            [-GRID_SIZE as f32, 0.0, coordinate],
            [0.0, 1.0, 0.0],
            [0.0, 0.0],
        ));
        data.vertices.push(Vertex::new(
            [GRID_SIZE as f32, 0.0, coordinate],
            [0.0, 1.0, 0.0],
            [0.0, 0.0],
        ));
    }
    data.indices = (0..data.vertices.len() as u32).collect();
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_instance_buffer_is_only_written_when_the_bytes_change() {
        // The renderer writes the whole visible instance buffer into the graphics card
        // every frame. A scene that stands still writes it once and then leaves the
        // card alone, so the write has to be skipped when the bytes are the same.
        let mut state = UploadState::default();
        let bytes = b"the instances of the forest";

        // The first write always happens.
        assert!(state.needs_write(bytes, false));
        state.remember(bytes);

        // The same bytes are not written again.
        assert!(!state.needs_write(bytes, false));

        // Different bytes are written.
        let other = b"the instances of the forest, one more tree";
        assert!(state.needs_write(other, false));

        // A buffer that was made bigger holds nothing, so it has to be written even
        // when the bytes are the same.
        assert!(state.needs_write(bytes, true));
    }

    #[test]
    fn the_hash_of_the_bytes_tells_them_apart() {
        assert_ne!(hash_bytes(b"one"), hash_bytes(b"two"));
        assert_eq!(hash_bytes(b"same"), hash_bytes(b"same"));
        // A difference in a single byte has to be found.
        assert_ne!(hash_bytes(b"same"), hash_bytes(b"saml"));
        // The empty block has a hash of its own.
        assert_ne!(hash_bytes(b""), hash_bytes(b" "));
    }

    #[test]
    fn cutout_mips_store_true_coverage_without_compounding() {
        // One opaque texel in a 2x2 block is 25% coverage. The mip must say
        // so at every level: boosting alpha per level made the same leaf
        // denser merely because the camera moved away.
        let mut rgba = vec![0_u8; 4 * 4 * 4];
        // Left half opaque: level 1 is 2x2, every texel 100% covered on the
        // left column and 0% on the right; level 2 averages to 50%.
        for y in 0..4 {
            for x in 0..2 {
                let index = ((y * 4 + x) * 4) as usize;
                rgba[index] = 40;
                rgba[index + 1] = 180;
                rgba[index + 2] = 60;
                rgba[index + 3] = 255;
            }
        }
        let levels = mip_levels(&rgba, 4, 4, true);
        assert_eq!(levels.len(), 3, "4x4 needs levels 4, 2 and 1");
        let level1 = &levels[1].0;
        assert_eq!(level1[3], 255, "fully covered texel must stay opaque");
        assert_eq!(level1[7], 0, "empty texel must stay empty");
        let level2 = &levels[2].0;
        assert_eq!(
            level2[3], 128,
            "half coverage must remain half coverage, got {}",
            level2[3]
        );

        // A single opaque texel in 2x2 is 25% coverage (64/255), not boosted.
        let mut sparse = vec![0_u8; 2 * 2 * 4];
        sparse[3] = 255;
        let sparse_levels = mip_levels(&sparse, 2, 2, true);
        assert_eq!(sparse_levels.len(), 2);
        assert_eq!(sparse_levels[1].0[3], 64);
    }

    /// The fields of the shared uniform block of the shader, in the order the shader
    /// declares them.
    const SHARED_GLOBALS: &[(&str, &str)] = &[
        ("view_projection", "mat4x4<f32>"),
        ("inverse_view_projection", "mat4x4<f32>"),
        ("light_view_projection_0", "mat4x4<f32>"),
        ("light_view_projection_1", "mat4x4<f32>"),
        ("light_view_projection_2", "mat4x4<f32>"),
        ("camera_position", "vec4<f32>"),
        ("camera_forward", "vec4<f32>"),
        ("light_direction", "vec4<f32>"),
        ("light_color", "vec4<f32>"),
        ("ambient_color", "vec4<f32>"),
        ("sky_solid_color", "vec4<f32>"),
        ("sky_top_color", "vec4<f32>"),
        ("sky_horizon_color", "vec4<f32>"),
        ("sky_bottom_color", "vec4<f32>"),
        ("environment_params", "vec4<f32>"),
        ("render_params", "vec4<f32>"),
        ("fog_color", "vec4<f32>"),
        ("time_seconds", "vec4<f32>"),
        ("atmosphere_params", "vec4<f32>"),
        ("fog_params", "vec4<f32>"),
        ("ibl_params", "vec4<f32>"),
        ("shadow_params", "vec4<f32>"),
        ("cascade_params", "vec4<f32>"),
        ("cascade_offsets", "vec4<f32>"),
        ("ao_ssr_params", "vec4<f32>"),
        ("screen_params", "vec4<f32>"),
        ("point_light_params", "vec4<f32>"),
        // Two packed vectors per point light; the count is MAX_POINT_LIGHTS
        // (12) doubled, and must move with the constant in scene_adapter.
        ("point_lights", "array<vec4<f32>, 24>"),
        // Four packed vectors per spot light; MAX_SPOT_LIGHTS (12) quadrupled.
        ("spot_lights", "array<vec4<f32>, 48>"),
        // One shadow entry per packed point light.
        ("point_shadow_layers", "array<vec4<f32>, 12>"),
    ];

    #[test]
    fn the_globals_of_the_shader_match_the_globals_of_the_renderer() {
        // The uniform block is shared by every pass. If the shader and the renderer
        // disagree about it, every value is read from the wrong place and the scene
        // turns into noise. The two are therefore checked against each other.
        let source = include_str!("shaders/globals.wgsl");
        let body = source
            .split_once("struct Globals {")
            .expect("the shared globals are missing")
            .1
            .split_once('}')
            .expect("the shared globals are not closed")
            .0;

        let mut fields: Vec<(String, String)> = Vec::new();
        for line in body.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with("//") {
                continue;
            }
            let (name, ty) = line
                .split_once(':')
                .unwrap_or_else(|| panic!("the line `{line}` of the globals is not a field"));
            fields.push((
                name.trim().to_string(),
                ty.trim().trim_end_matches(',').to_string(),
            ));
        }

        assert_eq!(
            fields.len(),
            SHARED_GLOBALS.len(),
            "the shader and the renderer disagree about the number of globals"
        );
        for (index, (name, ty)) in SHARED_GLOBALS.iter().enumerate() {
            assert_eq!(
                &fields[index].0, name,
                "the global {name} moved in the shader"
            );
            assert_eq!(
                &fields[index].1, ty,
                "the global {name} changed its type in the shader"
            );
        }
    }

    #[test]
    fn the_globals_of_the_renderer_have_the_size_the_shader_expects() {
        // Five matrices of four columns, twenty-two vectors of four floats,
        // the twenty-four packed point-light vectors (two per light), the
        // forty-eight packed spot-light vectors (four per light) and the
        // twelve point-shadow entries: 320 + 352 + 384 + 768 + 192 = 2016
        // bytes.
        let expected = 5 * 64
            + 22 * 16
            + MAX_POINT_LIGHTS * 2 * 16
            + MAX_SPOT_LIGHTS * 4 * 16
            + MAX_POINT_LIGHTS * 16;
        assert_eq!(std::mem::size_of::<Globals>(), expected);
        assert_eq!(std::mem::size_of::<Globals>(), 2016);
    }

    #[test]
    fn point_shadows_plan_the_nearest_casters_with_six_faces() {
        let light = |entity: u64, x: f32, cast: bool| PointLight {
            entity: vela_core::EntityId(entity),
            position: Vec3::new(x, 2.0, 0.0),
            color: [1.0, 1.0, 1.0],
            intensity: 5.0,
            range: 10.0,
            cast_shadow: cast,
        };
        // Nearest first, non-casters skipped, the cap respected.
        let shadows = plan_point_shadows(&[
            light(1, 0.0, false),
            light(2, 1.0, true),
            light(3, 2.0, true),
            light(4, 3.0, true),
            light(5, 4.0, true),
            light(6, 5.0, true),
        ]);
        assert_eq!(shadows.len(), MAX_SHADOW_POINT_LIGHTS);
        assert_eq!(shadows[0].light, 1);
        assert_eq!(shadows[3].light, 4);
        assert_eq!(shadows[0].far, 10.0);
        // A light without a usable range casts none.
        let mut short = light(7, 0.0, true);
        short.range = 0.0;
        assert!(plan_point_shadows(&[short]).is_empty());

        // Six faces, each putting its own axis in front of the camera.
        let matrices = point_shadow_matrices(Vec3::ZERO, 10.0);
        for (face, matrix) in matrices.iter().enumerate() {
            let point = Vec3::from_array(match face {
                0 => [5.0, 0.0, 0.0],
                1 => [-5.0, 0.0, 0.0],
                2 => [0.0, 5.0, 0.0],
                3 => [0.0, -5.0, 0.0],
                4 => [0.0, 0.0, 5.0],
                _ => [0.0, 0.0, -5.0],
            });
            let clip = *matrix * point.extend(1.0);
            assert!(clip.w > 0.0, "face {face} looks away from its point");
            let ndc = clip.truncate() / clip.w;
            assert!(
                ndc.x.abs() <= 1.0 && ndc.y.abs() <= 1.0 && (0.0..=1.0).contains(&ndc.z),
                "face {face}: {ndc:?}"
            );
        }
    }

    #[test]
    fn point_lights_pack_two_vectors_per_light() {
        let lamp = |entity: u64, x: f32| PointLight {
            entity: vela_core::EntityId(entity),
            position: Vec3::new(x, 2.5, 0.0),
            color: [1.0, 0.62, 0.24],
            intensity: 14.0,
            range: 12.0,
            cast_shadow: false,
        };
        let spot = |entity: u64, x: f32| SpotLight {
            entity: vela_core::EntityId(entity),
            position: Vec3::new(x, 2.5, 0.0),
            direction: Vec3::NEG_Z,
            color: [1.0, 0.62, 0.24],
            intensity: 14.0,
            range: 12.0,
            spot_inner_cos: 0.906_307_8,
            spot_outer_cos: 0.766_044_4,
            cast_shadow: false,
        };

        // No lights: the header counts zero and every slot is zero, which
        // the shader reads as "no lights".
        let (params, packed, packed_spots) = pack_dynamic_lights(&[], &[]);
        assert_eq!(params, [0.0; 4]);
        assert!(packed.iter().all(|slot| *slot == [0.0; 4]));
        assert!(packed_spots.iter().all(|slot| *slot == [0.0; 4]));

        // Points pack exactly as before spot lights existed — same two
        // vectors per light in the same slots — which is the packing half
        // of the point-path bit-identical guarantee.
        let (params, packed, packed_spots) =
            pack_dynamic_lights(&[lamp(1, 1.0), lamp(2, 4.0)], &[]);
        assert_eq!(params, [2.0, 0.0, 0.0, 0.0]);
        assert_eq!(packed[0], [1.0, 2.5, 0.0, 12.0]);
        assert_eq!(packed[1], [1.0, 0.62, 0.24, 14.0]);
        assert_eq!(packed[2], [4.0, 2.5, 0.0, 12.0]);
        assert_eq!(packed[3], [1.0, 0.62, 0.24, 14.0]);
        assert!(packed[4..].iter().all(|slot| *slot == [0.0; 4]));
        assert!(packed_spots.iter().all(|slot| *slot == [0.0; 4]));

        // Spots pack four vectors per light: position/range,
        // colour/intensity, direction/inner cos, outer cos in x.
        let (params, packed, packed_spots) = pack_dynamic_lights(&[lamp(1, 1.0)], &[spot(2, 4.0)]);
        assert_eq!(params, [1.0, 1.0, 0.0, 0.0]);
        assert_eq!(packed[0], [1.0, 2.5, 0.0, 12.0]);
        assert_eq!(packed_spots[0], [4.0, 2.5, 0.0, 12.0]);
        assert_eq!(packed_spots[1], [1.0, 0.62, 0.24, 14.0]);
        assert_eq!(packed_spots[2], [0.0, 0.0, -1.0, 0.906_307_8]);
        assert_eq!(packed_spots[3], [0.766_044_4, 0.0, 0.0, 0.0]);
        assert!(packed_spots[4..].iter().all(|slot| *slot == [0.0; 4]));

        // More lights than a kind's capacity are dropped, never written
        // past the end (the combined selection caps the total; this is
        // only the packing guard).
        let many: Vec<PointLight> = (0..MAX_POINT_LIGHTS + 1)
            .map(|index| lamp(index as u64 + 1, index as f32))
            .collect();
        let many_spots: Vec<SpotLight> = (0..MAX_SPOT_LIGHTS + 1)
            .map(|index| spot(index as u64 + 100, index as f32))
            .collect();
        let (params, packed, packed_spots) = pack_dynamic_lights(&many, &many_spots);
        assert_eq!(params[0], MAX_POINT_LIGHTS as f32);
        assert_eq!(params[1], MAX_SPOT_LIGHTS as f32);
        assert_eq!(packed.len(), MAX_POINT_LIGHTS * 2);
        assert_eq!(packed_spots.len(), MAX_SPOT_LIGHTS * 4);
    }

    #[test]
    fn ssr_enable_value_is_independent_of_the_ao_toggle() {
        // The truth table that used to couple the water to the occlusion
        // setting: AO on/off crossed with every readiness combination.
        // After the decoupling, only readiness decides — the AO toggle
        // changes nothing in either column.
        let ready = SsrReadiness {
            history_ready: true,
            depth_at_size: true,
            history_at_size: true,
        };
        let not_ready = [
            SsrReadiness {
                history_ready: false,
                ..ready
            },
            SsrReadiness {
                depth_at_size: false,
                ..ready
            },
            SsrReadiness {
                history_at_size: false,
                ..ready
            },
            SsrReadiness {
                history_ready: false,
                depth_at_size: false,
                history_at_size: false,
            },
        ];
        for ao_enabled in [true, false] {
            assert_eq!(
                ssr_enable_value(ao_enabled, ready),
                1.0,
                "ready inputs must enable SSR with AO {ao_enabled}"
            );
            for readiness in not_ready {
                assert_eq!(
                    ssr_enable_value(ao_enabled, readiness),
                    0.0,
                    "missing inputs must disable SSR with AO {ao_enabled}: {readiness:?}"
                );
            }
        }
    }

    #[test]
    fn ssr_marches_against_the_prepass_depth_in_both_modes() {
        // The scene pass's own depth attachment cannot be sampled by the
        // pass writing it (and is attachment-only, possibly multisampled,
        // in both hosts), so both modes march against the prepass depth,
        // which holds the same non-water scene depth content. This pins
        // the decision: if a future source is added, this test is the one
        // that should notice.
        assert_eq!(
            ssr_depth_source(true),
            SsrDepthSource::PrepassDepth,
            "AO on: march against the occlusion prepass depth"
        );
        assert_eq!(
            ssr_depth_source(false),
            SsrDepthSource::PrepassDepth,
            "AO off: march against the depth-only prepass drawn for the reflections"
        );
    }

    #[test]
    fn group4_choice_follows_the_mode_and_the_fresh_depth() {
        // AO on with its group ready: the occlusion group (which also
        // carries depth and history) wins, as before.
        assert_eq!(
            group4_choice(true, true, true, true),
            Group4Choice::OcclusionRead
        );
        // AO off, depth prepass drawn this frame, SSR group ready: the SSR
        // group wins — white occlusion stand-in, fresh depth, history.
        assert_eq!(
            group4_choice(false, true, true, true),
            Group4Choice::SsrRead
        );
        // AO off and no depth drawn this frame: never sample last frame's
        // depth; the inert white group stands in.
        assert_eq!(group4_choice(false, true, false, true), Group4Choice::White);
        // AO off, depth drawn, but no SSR group at this size yet: white.
        assert_eq!(
            group4_choice(false, false, true, false),
            Group4Choice::White
        );
        // AO on but its group is missing while a fresh SSR depth exists:
        // reflections still get their group rather than the stand-in.
        assert_eq!(
            group4_choice(true, false, true, true),
            Group4Choice::SsrRead
        );
    }

    #[test]
    fn the_ssr_gate_reads_ao_ssr_params_w_not_an_ao_switch() {
        // The shader side of the decoupling: the march gate reads the w
        // component of the renamed vector, and nothing in the scene shader
        // gates the march on the occlusion strength (y) any more.
        let scene = include_str!("shaders/scene.wgsl");
        assert!(
            scene.contains("globals.ao_ssr_params.w < 0.5"),
            "the SSR gate must read ao_ssr_params.w"
        );
        assert!(
            !scene.contains("ao_params"),
            "the old ao_params name must not survive in the scene shader"
        );
        let globals = include_str!("shaders/globals.wgsl");
        assert!(
            globals.contains("ao_ssr_params: vec4<f32>"),
            "the shared globals must declare ao_ssr_params"
        );
    }
}
