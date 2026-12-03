use crate::camera::Camera;
use crate::mesh::{Mesh, MeshData, Vertex};
use crate::post::HDR_FORMAT;
use crate::scene_adapter::SceneRenderContext;
use crate::shadow::{
    CASCADE_COUNT, Cascade, SceneBounds, cascade_projection, cascade_reaches, cascade_splits,
    frustum_corners,
};
use glam::{Mat4, Vec3};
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

/// How far away the shadows reach.
///
/// The far plane of a camera can be a kilometre, but a shadow map that reaches
/// that far has a texel of a metre and the shadow of a tree is a blob. The
/// shadows therefore stop at a distance where they are still worth drawing, and
/// they fade away over the last fifth of it.
const SHADOW_DISTANCE: f32 = 300.0;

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

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MeshKey {
    Primitive(PrimitiveKind),
    Asset(String),
}

impl MeshKey {
    fn label(&self) -> String {
        match self {
            Self::Primitive(kind) => format!("{kind:?}"),
            Self::Asset(path) => path.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RenderInstance {
    pub primitive: PrimitiveKind,
    pub asset: Option<String>,
    pub texture: Option<String>,
    pub model: Mat4,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: f32,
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
}

impl Default for RenderInstance {
    fn default() -> Self {
        Self {
            primitive: PrimitiveKind::default(),
            asset: None,
            texture: None,
            model: Mat4::IDENTITY,
            base_color: [1.0; 4],
            metallic: 0.0,
            roughness: 0.65,
            emissive: 0.0,
            cast_shadow: true,
            maps: MaterialTextures::default(),
            emissive_factor: [0.0; 3],
            alpha_cutout: false,
            alpha_threshold: 0.35,
            splat_blend: false,
            water: false,
            wind: 0.0,
            wind_height: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct BatchKey {
    mesh: MeshKey,
    maps: MaterialTextures,
    double_sided: bool,
    water: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RenderMetrics {
    pub draw_calls: u32,
    pub shadow_draw_calls: u32,
    pub triangles: u32,
    pub instances: u32,
}

/// What the renderer knows about the last write into an instance buffer.
///
/// The buffer is written again when the bytes differ from the bytes of the last
/// write. The hash is enough to tell them apart: the bytes are the vertices of the
/// visible meshes, and a difference in the hash means that at least one byte of the
/// buffer has to change.
#[derive(Clone, Copy, Debug, Default)]
struct UploadState {
    /// The hash of the bytes of the last write.
    hash: u64,
    /// The number of bytes of the last write.
    bytes: usize,
}

impl UploadState {
    /// Returns true when the bytes have to be written into the buffer.
    ///
    /// The buffer is also written when it was made bigger, because a new buffer
    /// holds nothing but zeros.
    fn needs_write(&self, hash: u64, bytes: usize, resized: bool) -> bool {
        resized || self.hash != hash || self.bytes != bytes
    }

    /// Remembers the bytes of a write.
    fn remember(&mut self, hash: u64, bytes: usize) {
        self.hash = hash;
        self.bytes = bytes;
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

struct MeshGpu {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    local_min: [f32; 3],
    local_max: [f32; 3],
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

pub struct SceneRenderer {
    /// When rendering into an HDR target, skip the scene shader's tonemap/gamma.
    target_is_hdr: bool,
    pipeline: wgpu::RenderPipeline,
    cutout_pipeline: wgpu::RenderPipeline,
    water_pipeline: wgpu::RenderPipeline,
    overlay_pipeline: wgpu::RenderPipeline,
    environment_pipeline: wgpu::RenderPipeline,
    grid_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    /// The layout of the bind group that holds the uniforms of the renderer.
    globals_layout: wgpu::BindGroupLayout,
    texture_bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    default_texture_bind_group: wgpu::BindGroup,
    material_bind_groups: HashMap<MaterialTextures, wgpu::BindGroup>,
    texture_views: HashMap<String, wgpu::TextureView>,
    textures: HashMap<String, wgpu::Texture>,
    default_view: wgpu::TextureView,
    neutral_normal_view: wgpu::TextureView,
    black_view: wgpu::TextureView,
    _neutral_normal: wgpu::Texture,
    _default_black: wgpu::Texture,
    _shadow_texture: wgpu::Texture,
    /// One view per cascade. Every cascade has its own map.
    shadow_views: Vec<wgpu::TextureView>,
    shadow_map_size: u32,
    shadow_bind_group: wgpu::BindGroup,
    shadow_cascade_bind_group: wgpu::BindGroup,
    /// The matrices of the cascades, one per slot.
    shadow_cascade_buffer: wgpu::Buffer,
    /// The distance between two matrices in the cascade buffer.
    shadow_cascade_alignment: u32,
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
        sample_count: u32,
    ) -> Self {
        let shadow_map_size = shadow_map_size.clamp(256, 4_096);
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
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vela-scene-shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("shaders/globals.wgsl"),
                    include_str!("shaders/wind.wgsl"),
                    include_str!("shaders/sky.wgsl"),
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
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(64),
                    },
                    count: None,
                }],
            });
        // The fourth bind group of the scene shader: the environment maps.
        let ibl_layout = crate::ibl::IblMaps::layout(device);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vela-scene-pipeline-layout"),
            bind_group_layouts: &[
                Some(&bind_group_layout),
                Some(&texture_bind_group_layout),
                Some(&shadow_bind_group_layout),
                Some(&ibl_layout),
            ],
            immediate_size: 0,
        });
        let environment_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("vela-environment-pipeline-layout"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            });
        let shadow_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("vela-shadow-pipeline-layout"),
                bind_group_layouts: &[Some(&bind_group_layout), Some(&shadow_cascade_layout)],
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
            ],
        });

        // The matrices of the cascades. The shadow pass reads the one of the
        // cascade it draws with a dynamic offset.
        let shadow_cascade_alignment = device.limits().min_uniform_buffer_offset_alignment.max(64);
        let shadow_cascade_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vela-shadow-cascades"),
            size: u64::from(shadow_cascade_alignment) * CASCADE_COUNT as u64,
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
                    size: wgpu::BufferSize::new(64),
                }),
            }],
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x3,
                1 => Float32x3,
                2 => Float32x2,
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
            fragment: None,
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
            pipeline,
            cutout_pipeline,
            water_pipeline,
            overlay_pipeline,
            environment_pipeline,
            grid_pipeline,
            shadow_pipeline,
            bind_group: bind_group.clone(),
            globals_layout: bind_group_layout.clone(),
            texture_bind_group_layout,
            sampler,
            default_texture_bind_group,
            material_bind_groups: HashMap::new(),
            texture_views: HashMap::new(),
            textures: HashMap::new(),
            default_view: default_texture_view.clone(),
            neutral_normal_view,
            black_view: default_black_view,
            _neutral_normal: neutral_normal,
            _default_black: default_black,
            _shadow_texture: shadow_texture,
            shadow_views,
            shadow_map_size,
            shadow_bind_group,
            shadow_cascade_bind_group,
            shadow_cascade_buffer,
            shadow_cascade_alignment,
            ibl_layout: ibl_layout.clone(),
            ibl: crate::ibl::IblMaps::build(
                device,
                queue,
                &ibl_layout,
                &bind_group_layout,
                &bind_group,
            ),
            ibl_key: None,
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
        self.meshes
            .insert(key, upload_mesh(device, data, "asset-mesh"));
        true
    }

    pub fn has_asset_mesh(&self, key: &str) -> bool {
        self.meshes.contains_key(&MeshKey::Asset(key.to_owned()))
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
        self.texture_views.insert(key, view);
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
        let decoded = image::open(path).map_err(|error| error.to_string())?;
        let rgba = decoded.to_rgba8();
        let (width, height) = rgba.dimensions();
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

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        camera: &Camera,
        aspect_ratio: f32,
        instances: &[RenderInstance],
        context: &SceneRenderContext,
    ) -> RenderMetrics {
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
        // The bounds of the whole scene are needed before the cascades can be
        // built, because the depth of a cascade has to hold every caster of the
        // scene. They are therefore measured in a short pass of their own.
        let mut bounds = SceneBounds::empty();
        if shadows_requested {
            for instance in instances {
                if !instance.cast_shadow {
                    continue;
                }
                let mesh = instance
                    .asset
                    .as_ref()
                    .map(|path| MeshKey::Asset(path.clone()))
                    .unwrap_or(MeshKey::Primitive(instance.primitive));
                self.expand_instance_bounds(&mesh, instance.model, &mut bounds);
            }
        }
        // The cascades of the shadow map. Every cascade covers one slice of the
        // view and has a map of its own, so the ground near the camera has a
        // sharp shadow and the trees far away have a coarse one.
        let shadow_near = camera.near.max(SHADOW_MIN_DISTANCE);
        let shadow_far = camera.far.min(SHADOW_DISTANCE).max(shadow_near + 0.01);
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
        // Every cascade has its own list of casters: a tree that cannot reach the
        // map of a cascade cannot change the depth of that map.
        let mut shadow_grouped: [HashMap<BatchKey, Vec<InstanceVertex>>; CASCADE_COUNT] =
            std::array::from_fn(|_| HashMap::new());
        for instance in instances {
            let mesh = instance
                .asset
                .as_ref()
                .map(|path| MeshKey::Asset(path.clone()))
                .unwrap_or(MeshKey::Primitive(instance.primitive));
            let mut maps = instance.maps.clone();
            if maps.base_color.is_none() {
                maps.base_color = instance.texture.clone();
            }
            self.load_material_textures(device, &maps);
            let key = BatchKey {
                mesh,
                maps,
                double_sided: instance.alpha_cutout,
                water: instance.water,
            };
            let vertex = InstanceVertex {
                model: instance.model.to_cols_array_2d(),
                base_color: instance.base_color,
                material: [
                    instance.metallic,
                    instance.roughness.clamp(0.04, 1.0),
                    instance.emissive,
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
                    instance.emissive,
                ],
            };
            if shadows_requested
                && instance.cast_shadow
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
            grouped.entry(key).or_default().push(vertex);
        }
        let shadows_enabled =
            shadows_requested && shadow_grouped.iter().any(|cascade| !cascade.is_empty());
        let sky_mode = if context.legacy_background {
            -1.0
        } else {
            match environment.sky.mode {
                SkyMode::Solid => 0.0,
                SkyMode::Gradient => 1.0,
                SkyMode::Procedural => 2.0,
                SkyMode::Atmosphere => 3.0,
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
        };
        queue.write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));

        // The environment maps of the image based lighting. They are rebuilt when the
        // sky changes, not on every frame: the sky cube map is rendered into and then
        // convolved, which is far too much work to do every frame.
        let sky_key = crate::ibl::sky_key(&context.environment, context.directional_light.as_ref());
        if self.ibl_key != Some(sky_key) {
            self.ibl = crate::ibl::IblMaps::build(
                device,
                queue,
                &self.ibl_layout,
                &self.globals_layout,
                &self.bind_group,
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

        let shadow_draw_calls = if shadows_enabled {
            self.render_shadow_maps(device, queue, &shadow_batches, &cascades)
        } else {
            0
        };

        render_pass.set_bind_group(0, &self.bind_group, &[]);
        render_pass.set_pipeline(&self.environment_pipeline);
        render_pass.draw(0..3, 0..1);
        let mut metrics = RenderMetrics {
            draw_calls: 1,
            shadow_draw_calls,
            ..RenderMetrics::default()
        };

        render_pass.set_bind_group(1, &self.default_texture_bind_group, &[]);
        render_pass.set_bind_group(2, &self.shadow_bind_group, &[]);
        render_pass.set_bind_group(3, &self.ibl.bind_group, &[]);
        if context.show_grid {
            render_pass.set_pipeline(&self.grid_pipeline);
            render_pass.set_vertex_buffer(0, self.grid.vertex_buffer.slice(..));
            render_pass
                .set_index_buffer(self.grid.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.set_vertex_buffer(1, self.grid_instance_buffer.slice(..));
            render_pass.draw_indexed(0..self.grid.index_count, 0, 0..1);
            metrics.draw_calls += 1;
        }

        for (key, first_instance, count) in batches {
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
                .material_bind_groups
                .get(&key.maps)
                .unwrap_or(&self.default_texture_bind_group);
            render_pass.set_bind_group(1, material_bind_group, &[]);
            render_pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            render_pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            render_pass.set_vertex_buffer(1, self.instance_buffer.slice(..));
            render_pass.draw_indexed(
                0..mesh.index_count,
                0,
                first_instance..first_instance + count,
            );
            metrics.draw_calls += 1;
            metrics.triangles += mesh.index_count / 3 * count;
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
        mut grouped: HashMap<BatchKey, Vec<InstanceVertex>>,
        buffer: &mut wgpu::Buffer,
        capacity: &mut usize,
        state: &mut UploadState,
    ) -> Vec<(BatchKey, u32, u32)> {
        let mut keys = grouped.keys().cloned().collect::<Vec<_>>();
        // The water is transparent and does not write depth, so it has to be drawn after
        // the opaque geometry. Otherwise the terrain paints over the pond.
        keys.sort_by_key(|key| (key.water, key.mesh.label(), format!("{:?}", key.maps)));
        let mut upload = Vec::new();
        let mut batches = Vec::new();
        for key in keys {
            let batch = grouped.remove(&key).expect("key came from grouped");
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
            let hash = hash_bytes(bytes);
            // The buffer only has to be written when the bytes are different from
            // the ones of the last write. A scene that stands still writes its
            // instances once and then leaves the graphics card alone.
            if state.needs_write(hash, bytes.len(), resized) {
                queue.write_buffer(buffer, 0, bytes);
                state.remember(hash, bytes.len());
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
    ) -> u32 {
        // The matrices of the cascades go into one buffer, one slot each. The
        // shadow pass picks its slot with a dynamic offset.
        let alignment = self.shadow_cascade_alignment as usize;
        let mut data = vec![0u8; alignment * CASCADE_COUNT];
        for (index, cascade) in cascades.iter().enumerate() {
            let matrix = cascade.matrix.to_cols_array_2d();
            let bytes = bytemuck::bytes_of(&matrix);
            data[index * alignment..index * alignment + bytes.len()].copy_from_slice(bytes);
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
            pass.set_pipeline(&self.shadow_pipeline);
            for (key, first_instance, count) in &batches[index] {
                let Some(mesh) = self.meshes.get(&key.mesh) else {
                    continue;
                };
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
                let average_alpha = sum[3] / samples;
                next[target + 3] = if preserve_alpha {
                    ((average_alpha * 4) / 3).min(255) as u8
                } else {
                    average_alpha as u8
                };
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
    }
}

fn grid_mesh() -> MeshData {
    let mut data = MeshData::default();
    for coordinate in -GRID_SIZE..=GRID_SIZE {
        let coordinate = coordinate as f32;
        data.vertices.push(Vertex {
            position: [coordinate, 0.0, -GRID_SIZE as f32],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0, 0.0],
        });
        data.vertices.push(Vertex {
            position: [coordinate, 0.0, GRID_SIZE as f32],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0, 0.0],
        });
        data.vertices.push(Vertex {
            position: [-GRID_SIZE as f32, 0.0, coordinate],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0, 0.0],
        });
        data.vertices.push(Vertex {
            position: [GRID_SIZE as f32, 0.0, coordinate],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0, 0.0],
        });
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
        let hash = hash_bytes(bytes);

        // The first write always happens.
        assert!(state.needs_write(hash, bytes.len(), false));
        state.remember(hash, bytes.len());

        // The same bytes are not written again.
        assert!(!state.needs_write(hash, bytes.len(), false));

        // Different bytes are written.
        let other = b"the instances of the forest, one more tree";
        assert!(state.needs_write(hash_bytes(other), other.len(), false));

        // A buffer that was made bigger holds nothing, so it has to be written even
        // when the bytes are the same.
        assert!(state.needs_write(hash, bytes.len(), true));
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
        // Five matrices of four columns and nineteen vectors of four floats.
        let expected = 5 * 64 + 19 * 16;
        assert_eq!(std::mem::size_of::<Globals>(), expected);
    }
}
