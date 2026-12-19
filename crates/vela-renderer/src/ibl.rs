//! Image based lighting.
//!
//! The sky of the scene is rendered into a cube map. That cube map is then convolved
//! into the two maps that a physically based shader needs:
//!
//! - the **irradiance map** holds the light that falls on a surface from the whole
//!   hemisphere around its normal. It is the cosine convolution of the sky.
//! - the **prefiltered specular map** holds the reflection of the environment for a
//!   given roughness. Every mip level of the map holds one roughness.
//!
//! The split sum approximation adds the **lookup table of the environment BRDF**, which
//! holds how much of the environment a rough surface reflects for a given angle between
//! the normal and the view.
//!
//! The maps are rebuilt only when the sky changes: the renderer hashes the parameters
//! of the sky and compares the hash with the one of the maps that are already there.

use crate::scene_adapter::DirectionalLight;
use vela_scene::WorldEnvironment;

/// The size of one face of the sky cube map.
pub const SKY_CUBE_SIZE: u32 = 64;
/// The size of one face of the irradiance map.
pub const IRRADIANCE_SIZE: u32 = 32;
/// The size of one face of the prefiltered map.
pub const PREFILTER_SIZE: u32 = 64;
/// The number of mip levels of the prefiltered map. One roughness per level.
pub const PREFILTER_MIPS: u32 = 5;
/// The size of the lookup table of the environment BRDF.
pub const BRDF_SIZE: u32 = 128;
/// The number of samples of the irradiance convolution.
const IRRADIANCE_SAMPLES: u32 = 64;
/// The number of samples of the specular prefilter.
const PREFILTER_SAMPLES: u32 = 128;

/// The format of the environment maps.
const ENVIRONMENT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The format of the lookup table of the environment BRDF.
const BRDF_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// The distance between two slots of a uniform buffer that is addressed with a
/// dynamic offset.
///
/// The driver asks for an alignment, and the slot has to start at a multiple of it.
/// The slot also has to be large enough for the structure that is written into it.
fn slot_stride(alignment: usize, structure_size: usize) -> usize {
    alignment.max(structure_size).next_multiple_of(alignment)
}

/// Which of the environment maps is read back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IblCube {
    /// The sky cube map, the source of every other map.
    Sky,
    /// The diffuse irradiance map.
    Irradiance,
    /// The prefiltered specular map, one roughness per level.
    Prefiltered,
}

impl IblMaps {
    /// Reads one face of one of the environment maps back to the CPU.
    ///
    /// The maps are the only part of the renderer that cannot be checked by
    /// reading the code: they are built by the GPU. This makes it possible to
    /// compare the numbers of the GPU with the numbers of the replica in
    /// `tools/sky_probe.py`, face by face and texel by texel.
    ///
    /// The result holds the red, green, blue and alpha of every texel, in the
    /// order of the rows and the columns of the face.
    pub fn read_cube_face(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        cube: IblCube,
        face: u32,
        size: u32,
        mip_level: u32,
    ) -> Vec<[f32; 4]> {
        let texture = match cube {
            IblCube::Sky => &self._sky_cube,
            IblCube::Irradiance => &self._irradiance_cube,
            IblCube::Prefiltered => &self._prefiltered_cube,
        };
        let bytes_per_texel = 8u32; // Rgba16Float
        let row_bytes = size * bytes_per_texel;
        // A copy has to start and end on a row of 256 bytes.
        let padded_row_bytes = row_bytes.div_ceil(256) * 256;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vela-ibl-readback"),
            size: u64::from(padded_row_bytes) * u64::from(size),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vela-ibl-readback-encoder"),
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: face,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row_bytes),
                    rows_per_image: Some(size),
                },
            },
            wgpu::Extent3d {
                width: size,
                height: size,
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
        // The callback of `map_async` runs when the device is polled. The poll has to
        // wait for the copy to be finished, so the loop gives the driver time to
        // deliver the callback without blocking for a fixed duration.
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
            .expect("the environment map could not be read back");
        let data = buffer
            .slice(..)
            .get_mapped_range()
            .expect("the readback buffer could not be read");
        let mut texels = Vec::with_capacity((size * size) as usize);
        for row in 0..size {
            let start = row as usize * padded_row_bytes as usize;
            for column in 0..size as usize {
                let offset = start + column * bytes_per_texel as usize;
                texels.push([
                    half_to_f32(u16::from_le_bytes([data[offset], data[offset + 1]])),
                    half_to_f32(u16::from_le_bytes([data[offset + 2], data[offset + 3]])),
                    half_to_f32(u16::from_le_bytes([data[offset + 4], data[offset + 5]])),
                    half_to_f32(u16::from_le_bytes([data[offset + 6], data[offset + 7]])),
                ]);
            }
        }
        drop(data);
        buffer.unmap();
        texels
    }

    /// Reads the lookup table of the environment BRDF back to the CPU.
    ///
    /// The table holds two numbers per texel: the scale and the bias of the split
    /// sum. It is the fourth part of the environment, after the sky, the irradiance
    /// and the prefiltered map.
    pub fn read_brdf_lut(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: u32,
    ) -> Vec<[f32; 2]> {
        let bytes_per_texel = 4u32; // Rg16Float
        let row_bytes = size * bytes_per_texel;
        // A copy has to start and end on a row of 256 bytes.
        let padded_row_bytes = row_bytes.div_ceil(256) * 256;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vela-ibl-brdf-readback"),
            size: u64::from(padded_row_bytes) * u64::from(size),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vela-ibl-brdf-readback-encoder"),
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self._brdf_lut,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: 0, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row_bytes),
                    rows_per_image: Some(size),
                },
            },
            wgpu::Extent3d {
                width: size,
                height: size,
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
            .expect("the lookup table could not be read back");
        let data = buffer
            .slice(..)
            .get_mapped_range()
            .expect("the readback buffer could not be read");
        let mut texels = Vec::with_capacity((size * size) as usize);
        for row in 0..size {
            let start = row as usize * padded_row_bytes as usize;
            for column in 0..size as usize {
                let offset = start + column * bytes_per_texel as usize;
                texels.push([
                    half_to_f32(u16::from_le_bytes([data[offset], data[offset + 1]])),
                    half_to_f32(u16::from_le_bytes([data[offset + 2], data[offset + 3]])),
                ]);
            }
        }
        drop(data);
        buffer.unmap();
        texels
    }
}

/// Turns a half-precision float into a normal one.
fn half_to_f32(bits: u16) -> f32 {
    f32::from_bits(half_to_f32_bits(bits))
}

/// The bit pattern of the normal float of a half-precision one.
fn half_to_f32_bits(bits: u16) -> u32 {
    let sign = u32::from(bits >> 15) << 31;
    let exponent = u32::from((bits >> 10) & 0x1f);
    let mantissa = u32::from(bits & 0x3ff);
    match exponent {
        0 => {
            if mantissa == 0 {
                sign
            } else {
                // A subnormal half has no exponent of its own: its value is the
                // mantissa times two to the minus twenty fourth. The mantissa is
                // moved up until the hidden bit appears, and the exponent is moved
                // down by the same number of steps. The exponent of the smallest
                // normal half is minus fourteen, so the loop starts there.
                let mut exponent = -14i32;
                let mut mantissa = mantissa;
                while mantissa & 0x400 == 0 {
                    mantissa <<= 1;
                    exponent -= 1;
                }
                mantissa &= 0x3ff;
                sign | (((exponent + 127) as u32) << 23) | (mantissa << 13)
            }
        }
        0x1f => sign | 0x7f80_0000 | (mantissa << 13),
        _ => {
            // The exponent of a half is the power of two of the number, counted from
            // minus fourteen. The arithmetic is done with a signed number, because a
            // half can be smaller than one and the subtraction would run below zero.
            let exponent = exponent as i32 - 15 + 127;
            sign | ((exponent as u32) << 23) | (mantissa << 13)
        }
    }
}

/// The size of a uniform buffer that holds `slots` slots.
///
/// Every slot gets a full stride, so the buffer is exactly as large as the data
/// that is written into it. Two checks of the driver meet here:
///
/// - `Queue::write_buffer` refuses a copy that ends outside the buffer, so the
///   buffer has to hold every byte that is written;
/// - a binding with a dynamic offset is checked with `offset + size <= buffer size`,
///   so the last slot has to fit as well.
///
/// The last slot only needs its structure, but a buffer that is shorter than the
/// data it holds is rejected, so the buffer is rounded up to the full stride.
fn uniform_buffer_size(slots: usize, stride: usize) -> u64 {
    (slots * stride) as u64
}

/// A binding of a uniform buffer that is addressed with a dynamic offset.
///
/// The size has to be given. A binding that covers the whole buffer cannot be used
/// with a dynamic offset, because the driver has to know how many bytes belong to
/// the slot: the check is `offset + size <= buffer size`, and a binding that covers
/// the whole buffer fails it as soon as the offset is larger than zero.
fn dynamic_uniform(buffer: &wgpu::Buffer, structure_size: usize) -> wgpu::BindingResource<'_> {
    wgpu::BindingResource::Buffer(wgpu::BufferBinding {
        buffer,
        offset: 0,
        size: wgpu::BufferSize::new(structure_size as u64),
    })
}

/// The parameters of one face of the sky cube map.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct FaceParams {
    /// x = the face of the cube, y = the size of the face in pixels.
    face: [u32; 4],
    padding: [f32; 4],
}

/// The parameters of one convolution pass.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct ConvolutionParams {
    /// x = the face of the cube, y = the number of samples, z = the size of the face.
    face: [u32; 4],
    /// x = the roughness of this pass, y = the number of mip levels of the map.
    settings: [f32; 4],
}

/// The parameters of the lookup table of the environment BRDF.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct BrdfParams {
    /// x = the size of the table in pixels.
    size: [f32; 4],
}

/// The environment maps of the scene and the bind group that reads them.
pub struct IblMaps {
    /// The layout of the bind group that the scene shader reads.
    pub layout: wgpu::BindGroupLayout,
    /// The bind group with the three maps and the sampler.
    pub bind_group: wgpu::BindGroup,
    // The textures are kept here so that they live as long as the bind group that
    // reads them.
    _sky_cube: wgpu::Texture,
    _irradiance_cube: wgpu::Texture,
    _prefiltered_cube: wgpu::Texture,
    _brdf_lut: wgpu::Texture,
}

impl IblMaps {
    /// The layout of the bind group of the environment maps.
    ///
    /// It is the fourth bind group of the scene shader: the irradiance map, the
    /// prefiltered map, the lookup table and one sampler for all three.
    pub fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vela-ibl-layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::Cube,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::Cube,
                        multisampled: false,
                    },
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
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        })
    }

    /// Renders the sky into the cube map and convolves it into the environment maps.
    ///
    /// The globals of the renderer have to be written before this is called: the sky
    /// pass reads them to know the colour of the sky.
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        globals_layout: &wgpu::BindGroupLayout,
        globals_bind_group: &wgpu::BindGroup,
        hdri_layout: &wgpu::BindGroupLayout,
        hdri_bind_group: &wgpu::BindGroup,
    ) -> Self {
        let sky_cube = create_cube(device, SKY_CUBE_SIZE, 1, ENVIRONMENT_FORMAT);
        let irradiance_cube = create_cube(device, IRRADIANCE_SIZE, 1, ENVIRONMENT_FORMAT);
        let prefiltered_cube =
            create_cube(device, PREFILTER_SIZE, PREFILTER_MIPS, ENVIRONMENT_FORMAT);
        let brdf_lut = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vela-ibl-brdf"),
            size: wgpu::Extent3d {
                width: BRDF_SIZE,
                height: BRDF_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: BRDF_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vela-ibl-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            // A cube map is addressed by a direction, so the sampler has to clamp to the
            // edge of the face instead of repeating.
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let sky_view = sky_cube.create_view(&wgpu::TextureViewDescriptor {
            label: Some("vela-ibl-sky-cube"),
            dimension: Some(wgpu::TextureViewDimension::Cube),
            base_mip_level: 0,
            mip_level_count: Some(1),
            base_array_layer: 0,
            array_layer_count: Some(6),
            aspect: wgpu::TextureAspect::All,
            ..Default::default()
        });
        let prefiltered_view = prefiltered_cube.create_view(&wgpu::TextureViewDescriptor {
            label: Some("vela-ibl-prefiltered-cube"),
            dimension: Some(wgpu::TextureViewDimension::Cube),
            base_mip_level: 0,
            mip_level_count: Some(PREFILTER_MIPS),
            base_array_layer: 0,
            array_layer_count: Some(6),
            aspect: wgpu::TextureAspect::All,
            ..Default::default()
        });
        let irradiance_view = irradiance_cube.create_view(&wgpu::TextureViewDescriptor {
            label: Some("vela-ibl-irradiance-cube"),
            dimension: Some(wgpu::TextureViewDimension::Cube),
            base_mip_level: 0,
            mip_level_count: Some(1),
            base_array_layer: 0,
            array_layer_count: Some(6),
            aspect: wgpu::TextureAspect::All,
            ..Default::default()
        });
        let brdf_view = brdf_lut.create_view(&wgpu::TextureViewDescriptor {
            label: Some("vela-ibl-brdf-view"),
            dimension: Some(wgpu::TextureViewDimension::D2),
            base_mip_level: 0,
            mip_level_count: Some(1),
            base_array_layer: 0,
            array_layer_count: Some(1),
            aspect: wgpu::TextureAspect::All,
            ..Default::default()
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-ibl-bind-group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&irradiance_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&prefiltered_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&brdf_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        // The uniforms of the passes. Every pass reads its own slot of the buffer, so
        // one write fills the whole build.
        let alignment = device.limits().min_uniform_buffer_offset_alignment as usize;
        let face_stride = slot_stride(alignment, std::mem::size_of::<FaceParams>());
        let convolution_stride = slot_stride(alignment, std::mem::size_of::<ConvolutionParams>());
        let brdf_stride = slot_stride(alignment, std::mem::size_of::<BrdfParams>());
        let face_slots = 6 * face_stride;
        let convolution_slots = (6 + 6 * PREFILTER_MIPS as usize) * convolution_stride;

        let sky_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vela-ibl-sky-uniform"),
            size: uniform_buffer_size(6, face_stride),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let convolution_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vela-ibl-convolution-uniform"),
            size: uniform_buffer_size(6 + 6 * PREFILTER_MIPS as usize, convolution_stride),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let brdf_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vela-ibl-brdf-uniform"),
            size: uniform_buffer_size(1, brdf_stride),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut sky_data = vec![0u8; face_slots];
        for face in 0..6u32 {
            let params = FaceParams {
                face: [face, SKY_CUBE_SIZE, 0, 0],
                padding: [0.0; 4],
            };
            let start = face as usize * face_stride;
            sky_data[start..start + std::mem::size_of::<FaceParams>()]
                .copy_from_slice(bytemuck::bytes_of(&params));
        }
        queue.write_buffer(&sky_uniform, 0, &sky_data);

        let mut convolution_data = vec![0u8; convolution_slots];
        for face in 0..6u32 {
            let params = ConvolutionParams {
                face: [face, IRRADIANCE_SAMPLES, IRRADIANCE_SIZE, 0],
                settings: [0.0, PREFILTER_MIPS as f32, 0.0, 0.0],
            };
            let start = face as usize * convolution_stride;
            convolution_data[start..start + std::mem::size_of::<ConvolutionParams>()]
                .copy_from_slice(bytemuck::bytes_of(&params));
        }
        for level in 0..PREFILTER_MIPS {
            let roughness = level as f32 / (PREFILTER_MIPS - 1) as f32;
            for face in 0..6u32 {
                let slot = 6 + level as usize * 6 + face as usize;
                let params = ConvolutionParams {
                    face: [face, PREFILTER_SAMPLES, PREFILTER_SIZE >> level, 0],
                    settings: [roughness, PREFILTER_MIPS as f32, 0.0, 0.0],
                };
                let start = slot * convolution_stride;
                convolution_data[start..start + std::mem::size_of::<ConvolutionParams>()]
                    .copy_from_slice(bytemuck::bytes_of(&params));
            }
        }
        queue.write_buffer(&convolution_uniform, 0, &convolution_data);

        let brdf_params = BrdfParams {
            size: [BRDF_SIZE as f32, 0.0, 0.0, 0.0],
        };
        queue.write_buffer(&brdf_uniform, 0, bytemuck::bytes_of(&brdf_params));

        // The layouts of the passes.
        let face_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vela-ibl-face-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(
                        std::mem::size_of::<FaceParams>() as u64
                    ),
                },
                count: None,
            }],
        });
        let convolution_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("vela-ibl-convolution-layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: true,
                            min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<
                                ConvolutionParams,
                            >()
                                as u64),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::Cube,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        let brdf_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vela-ibl-brdf-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(
                        std::mem::size_of::<BrdfParams>() as u64
                    ),
                },
                count: None,
            }],
        });

        let sky_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-ibl-face-bind-group"),
            layout: &face_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: dynamic_uniform(&sky_uniform, std::mem::size_of::<FaceParams>()),
            }],
        });
        let convolution_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-ibl-convolution-bind-group"),
            layout: &convolution_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: dynamic_uniform(
                        &convolution_uniform,
                        std::mem::size_of::<ConvolutionParams>(),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&sky_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let brdf_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-ibl-brdf-bind-group"),
            layout: &brdf_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: dynamic_uniform(&brdf_uniform, std::mem::size_of::<BrdfParams>()),
            }],
        });

        // The shaders of the passes.
        let sky_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vela-ibl-sky-shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("shaders/globals.wgsl"),
                    include_str!("shaders/sky.wgsl"),
                    include_str!("shaders/cube.wgsl"),
                    include_str!("shaders/ibl_sky.wgsl")
                )
                .into(),
            ),
        });
        let convolution_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vela-ibl-convolution-shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("shaders/cube.wgsl"),
                    include_str!("shaders/ibl_convolve.wgsl")
                )
                .into(),
            ),
        });
        let brdf_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vela-ibl-brdf-shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("shaders/cube.wgsl"),
                    include_str!("shaders/ibl_brdf.wgsl")
                )
                .into(),
            ),
        });

        let sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-ibl-sky-pipeline"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("vela-ibl-sky-pipeline-layout"),
                    bind_group_layouts: &[
                        Some(globals_layout),
                        Some(&face_layout),
                        Some(hdri_layout),
                    ],
                    immediate_size: 0,
                }),
            ),
            vertex: wgpu::VertexState {
                module: &sky_shader,
                entry_point: Some("fullscreen_vertex"),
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
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &sky_shader,
                entry_point: Some("sky_fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: ENVIRONMENT_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let convolution_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-ibl-convolution-pipeline"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("vela-ibl-convolution-pipeline-layout"),
                    bind_group_layouts: &[Some(&convolution_layout)],
                    immediate_size: 0,
                }),
            ),
            vertex: wgpu::VertexState {
                module: &convolution_shader,
                entry_point: Some("fullscreen_vertex"),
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
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &convolution_shader,
                entry_point: Some("irradiance_fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: ENVIRONMENT_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let prefilter_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-ibl-prefilter-pipeline"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("vela-ibl-prefilter-pipeline-layout"),
                    bind_group_layouts: &[Some(&convolution_layout)],
                    immediate_size: 0,
                }),
            ),
            vertex: wgpu::VertexState {
                module: &convolution_shader,
                entry_point: Some("fullscreen_vertex"),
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
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &convolution_shader,
                entry_point: Some("prefilter_fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: ENVIRONMENT_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let brdf_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-ibl-brdf-pipeline"),
            layout: Some(
                &device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("vela-ibl-brdf-pipeline-layout"),
                    bind_group_layouts: &[Some(&brdf_layout)],
                    immediate_size: 0,
                }),
            ),
            vertex: wgpu::VertexState {
                module: &brdf_shader,
                entry_point: Some("fullscreen_vertex"),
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
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &brdf_shader,
                entry_point: Some("brdf_fragment"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: BRDF_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        // The passes. Every pass ends before the next one starts, so the sky cube map
        // can be sampled by the convolutions that follow it.
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("vela-ibl-encoder"),
        });

        for face in 0..6u32 {
            let view = sky_cube.create_view(&wgpu::TextureViewDescriptor {
                label: Some("vela-ibl-sky-face"),
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_mip_level: 0,
                mip_level_count: Some(1),
                base_array_layer: face,
                array_layer_count: Some(1),
                aspect: wgpu::TextureAspect::All,
                ..Default::default()
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vela-ibl-sky-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&sky_pipeline);
            pass.set_bind_group(0, globals_bind_group, &[]);
            pass.set_bind_group(1, &sky_bind_group, &[(face as usize * face_stride) as u32]);
            pass.set_bind_group(2, hdri_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }

        for face in 0..6u32 {
            let view = irradiance_cube.create_view(&wgpu::TextureViewDescriptor {
                label: Some("vela-ibl-irradiance-face"),
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_mip_level: 0,
                mip_level_count: Some(1),
                base_array_layer: face,
                array_layer_count: Some(1),
                aspect: wgpu::TextureAspect::All,
                ..Default::default()
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vela-ibl-irradiance-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&convolution_pipeline);
            pass.set_bind_group(
                0,
                &convolution_bind_group,
                &[(face as usize * convolution_stride) as u32],
            );
            pass.draw(0..3, 0..1);
        }

        for level in 0..PREFILTER_MIPS {
            for face in 0..6u32 {
                let view = prefiltered_cube.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("vela-ibl-prefiltered-face"),
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    base_array_layer: face,
                    array_layer_count: Some(1),
                    aspect: wgpu::TextureAspect::All,
                    ..Default::default()
                });
                let slot = 6 + level as usize * 6 + face as usize;
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("vela-ibl-prefilter-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        depth_slice: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&prefilter_pipeline);
                pass.set_bind_group(
                    0,
                    &convolution_bind_group,
                    &[(slot * convolution_stride) as u32],
                );
                pass.draw(0..3, 0..1);
            }
        }

        {
            let view = brdf_lut.create_view(&wgpu::TextureViewDescriptor {
                label: Some("vela-ibl-brdf-target"),
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_mip_level: 0,
                mip_level_count: Some(1),
                base_array_layer: 0,
                array_layer_count: Some(1),
                aspect: wgpu::TextureAspect::All,
                ..Default::default()
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vela-ibl-brdf-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&brdf_pipeline);
            pass.set_bind_group(0, &brdf_bind_group, &[0]);
            pass.draw(0..3, 0..1);
        }

        queue.submit([encoder.finish()]);

        Self {
            layout: layout.clone(),
            bind_group,
            _sky_cube: sky_cube,
            _irradiance_cube: irradiance_cube,
            _prefiltered_cube: prefiltered_cube,
            _brdf_lut: brdf_lut,
        }
    }
}

/// Creates a cube map with six faces.
fn create_cube(
    device: &wgpu::Device,
    size: u32,
    mip_level_count: u32,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vela-ibl-cube"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 6,
        },
        mip_level_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        // The maps can be copied back to the CPU, so the numbers of the GPU can be
        // compared with the numbers of the replica in `tools/sky_probe.py`.
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// A hash of everything the environment maps depend on.
///
/// The maps are rebuilt when the hash changes, so the renderer does not rebuild them
/// on every frame.
pub fn sky_key(environment: &WorldEnvironment, light: Option<&DirectionalLight>) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    mix_bytes(&mut hash, &environment.sky.mode.as_u32().to_le_bytes());
    mix_color(&mut hash, environment.sky.solid_color);
    mix_color(&mut hash, environment.sky.top_color);
    mix_color(&mut hash, environment.sky.horizon_color);
    mix_color(&mut hash, environment.sky.bottom_color);
    mix_f32(&mut hash, environment.sky.cloud_coverage);
    mix_f32(&mut hash, environment.sky.atmosphere_strength);
    mix_f32(&mut hash, environment.sky.mie_asymmetry);
    mix_f32(&mut hash, environment.sky.cloud_brightness);
    mix_f32(&mut hash, environment.sky.sun_disc_intensity);
    if let Some(light) = light {
        mix_color(&mut hash, light.direction.to_array());
        mix_color(&mut hash, light.color);
    }
    hash
}

/// Mixes bytes into the hash.
fn mix_bytes(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

/// Mixes a number into the hash through its bits, so that a small change of the
/// number changes the hash completely.
fn mix_f32(hash: &mut u64, value: f32) {
    mix_bytes(hash, &value.to_bits().to_le_bytes());
}

/// Mixes a colour into the hash.
fn mix_color(hash: &mut u64, color: [f32; 3]) {
    for component in color {
        mix_f32(hash, component);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene_adapter::DirectionalLight;
    use glam::Vec3;
    use vela_scene::{SkyMode, WorldEnvironment};

    /// The three uniform buffers of the passes and the number of slots they hold.
    fn uniform_buffers() -> Vec<(&'static str, usize, usize)> {
        vec![
            ("sky", 6, std::mem::size_of::<FaceParams>()),
            (
                "convolution",
                6 + 6 * PREFILTER_MIPS as usize,
                std::mem::size_of::<ConvolutionParams>(),
            ),
            ("brdf", 1, std::mem::size_of::<BrdfParams>()),
        ]
    }

    #[test]
    fn the_half_floats_are_read_back_with_the_right_value() {
        // The numbers of the environment maps are stored in half precision, and the
        // readback turns them back into normal floats. A half that is smaller than
        // the smallest normal half has no exponent of its own, so it needs a
        // separate path. The bias of the lookup table of the environment BRDF is
        // such a number: it is close to zero for a surface that is looked at from
        // the front, and the controlled GPU run of 2026-12-03 found the numbers of
        // the table too big by exactly a factor of 8192.
        assert_eq!(half_to_f32(0x0000), 0.0, "zero");
        assert_eq!(half_to_f32(0x3c00), 1.0, "one");
        assert_eq!(half_to_f32(0x3800), 0.5, "a half");
        assert_eq!(half_to_f32(0xbc00), -1.0, "minus one");
        assert_eq!(
            half_to_f32(0x0400),
            2.0f32.powi(-14),
            "the smallest normal half"
        );
        assert_eq!(half_to_f32(0x0001), 2.0f32.powi(-24), "the smallest half");
        assert_eq!(
            half_to_f32(0x0200),
            2.0f32.powi(-15),
            "a half below the normal"
        );
        assert_eq!(
            half_to_f32(0x8001),
            -2.0f32.powi(-24),
            "a negative half below the normal"
        );
        assert_eq!(
            half_to_f32(0x3555),
            (1.0 + 0x155 as f32 / 1024.0) * 2.0f32.powi(-2),
            "a half with a mantissa"
        );
    }

    #[test]
    fn the_last_slot_of_every_uniform_buffer_stays_inside_the_buffer() {
        // The driver checks that the dynamic offset plus the size of the binding
        // stays inside the buffer. A buffer that is too small, or a binding that
        // covers the whole buffer, fails that check as soon as the offset is larger
        // than zero. This is the check that caught the first build of the maps.
        for alignment in [64usize, 128, 256] {
            for (name, slots, structure_size) in uniform_buffers() {
                let stride = slot_stride(alignment, structure_size);
                assert_eq!(
                    stride % alignment,
                    0,
                    "the slots of the {name} buffer are not aligned"
                );
                assert!(
                    stride >= structure_size,
                    "a slot of the {name} buffer is too small for its structure"
                );
                let size = uniform_buffer_size(slots, stride);
                let last_offset = (slots - 1) * stride;
                assert!(
                    last_offset + structure_size <= size as usize,
                    "the last slot of the {name} buffer does not fit"
                );
            }
        }
    }

    #[test]
    fn every_uniform_buffer_holds_the_data_that_is_written_into_it() {
        // The driver refuses a copy that ends outside the buffer. The data of a
        // buffer is `slots` full strides, so the buffer has to be at least that
        // large. The second GPU run found this: the sky buffer held 352 bytes and
        // 384 bytes were written into it.
        for alignment in [64usize, 128, 256] {
            for (name, slots, structure_size) in uniform_buffers() {
                let stride = slot_stride(alignment, structure_size);
                let size = uniform_buffer_size(slots, stride);
                let written = slots * stride;
                assert!(
                    size as usize >= written,
                    "the {name} buffer holds {size} bytes but {written} are written into it"
                );
                assert_eq!(
                    size as usize, written,
                    "the {name} buffer is larger than the data it holds"
                );
            }
        }
    }

    #[test]
    fn the_slots_of_the_environment_maps_stay_inside_their_buffers() {
        // The same check with the real numbers of the three passes of the maps.
        let alignment = 64usize;
        let face_stride = slot_stride(alignment, std::mem::size_of::<FaceParams>());
        let convolution_stride = slot_stride(alignment, std::mem::size_of::<ConvolutionParams>());
        let brdf_stride = slot_stride(alignment, std::mem::size_of::<BrdfParams>());

        let sky_size = uniform_buffer_size(6, face_stride);
        let sky_written = 6 * face_stride;
        assert_eq!(sky_size as usize, sky_written);
        assert!(
            5 * face_stride + std::mem::size_of::<FaceParams>() <= sky_size as usize,
            "the last face does not fit in the sky buffer"
        );

        let convolution_slots = 6 + 6 * PREFILTER_MIPS as usize;
        let convolution_size = uniform_buffer_size(convolution_slots, convolution_stride);
        let convolution_written = convolution_slots * convolution_stride;
        assert_eq!(convolution_size as usize, convolution_written);
        assert!(
            (convolution_slots - 1) * convolution_stride + std::mem::size_of::<ConvolutionParams>()
                <= convolution_size as usize,
            "the last convolution does not fit in its buffer"
        );

        let brdf_size = uniform_buffer_size(1, brdf_stride);
        assert_eq!(brdf_size as usize, brdf_stride);
        assert!(brdf_stride >= std::mem::size_of::<BrdfParams>());
    }

    #[test]
    fn no_binding_of_this_module_covers_the_whole_buffer() {
        // A binding of the whole buffer cannot be used with a dynamic offset. The
        // source is read to make sure that nobody brings it back. The name is put
        // together in pieces, because this test is part of the source it reads.
        let needle = format!("as_entire_{}", "binding");
        let source = include_str!("ibl.rs");
        assert!(
            !source.contains(&needle),
            "a uniform buffer of the environment maps is bound as a whole"
        );
    }

    #[test]
    fn the_sky_key_changes_with_the_sky() {
        let environment = WorldEnvironment::default();
        let light = DirectionalLight {
            direction: Vec3::new(0.0, -1.0, 0.0),
            color: [1.0; 3],
            intensity: 1.0,
            cast_shadow: true,
        };
        let base = sky_key(&environment, Some(&light));
        assert_eq!(base, sky_key(&environment, Some(&light)));

        let mut other = environment;
        other.sky.cloud_coverage = environment.sky.cloud_coverage + 0.1;
        assert_ne!(base, sky_key(&other, Some(&light)));

        let mut solid = environment;
        solid.sky.mode = SkyMode::Solid;
        assert_ne!(base, sky_key(&solid, Some(&light)));

        let moved = DirectionalLight {
            direction: Vec3::new(1.0, -1.0, 0.0),
            ..light
        };
        assert_ne!(base, sky_key(&environment, Some(&moved)));
    }

    #[test]
    fn the_environment_maps_have_a_sane_size() {
        // The maps are small on purpose: they are rebuilt when the sky changes and
        // they have to stay cheap.
        let cube_bytes =
            SKY_CUBE_SIZE * SKY_CUBE_SIZE * 6 * 8 + IRRADIANCE_SIZE * IRRADIANCE_SIZE * 6 * 8;
        assert!(
            cube_bytes < 1024 * 1024,
            "the environment maps are too large"
        );
        const { assert!(PREFILTER_MIPS >= 2) };
        assert_eq!(PREFILTER_SIZE >> (PREFILTER_MIPS - 1), 4);
    }

    /// The CPU copy of the cube table of `shaders/cube.wgsl`.
    ///
    /// The tests below check the table of the shader against this copy, so a change of
    /// the shader that breaks the convention is caught without a GPU.
    fn reference_cube_direction(face: u32, sc: f32, tc: f32) -> Vec3 {
        match face {
            0 => Vec3::new(1.0, -tc, -sc),
            1 => Vec3::new(-1.0, -tc, sc),
            2 => Vec3::new(sc, 1.0, tc),
            3 => Vec3::new(sc, -1.0, -tc),
            4 => Vec3::new(sc, -tc, 1.0),
            _ => Vec3::new(-sc, -tc, -1.0),
        }
    }

    /// The axis that decides the face of a texel: the largest of the three components.
    fn dominant_axis(direction: Vec3) -> usize {
        let absolute = direction.abs();
        if absolute.x >= absolute.y && absolute.x >= absolute.z {
            0
        } else if absolute.y >= absolute.z {
            1
        } else {
            2
        }
    }

    /// The CPU copy of the radical inverse of `shaders/cube.wgsl`.
    fn reference_radical_inverse(bits: u32) -> f32 {
        let mut value = bits;
        value = value.rotate_right(16);
        value = ((value & 0x5555_5555) << 1) | ((value & 0xAAAA_AAAA) >> 1);
        value = ((value & 0x3333_3333) << 2) | ((value & 0xCCCC_CCCC) >> 2);
        value = ((value & 0x0F0F_0F0F) << 4) | ((value & 0xF0F0_F0F0) >> 4);
        value = ((value & 0x00FF_00FF) << 8) | ((value & 0xFF00_FF00) >> 8);
        value as f32 * 2.328_306_4e-10
    }

    /// The CPU copy of the GGX importance sampling of `shaders/cube.wgsl`.
    fn reference_importance_sample_ggx(normal: Vec3, roughness: f32, xi: glam::Vec2) -> Vec3 {
        let alpha = roughness * roughness;
        let phi = 2.0 * std::f32::consts::PI * xi.x;
        let cos_theta = ((1.0 - xi.y) / (1.0 + (alpha * alpha - 1.0) * xi.y)).sqrt();
        let sin_theta = (1.0 - cos_theta * cos_theta).max(0.0).sqrt();
        // The same choice as the `select` of the shader: the up vector is the y axis,
        // unless the normal points along it, in which case it is the z axis.
        let up = if normal.y.abs() < 0.999 {
            Vec3::Y
        } else {
            Vec3::Z
        };
        let tangent = up.cross(normal).normalize();
        let bitangent = normal.cross(tangent);
        let local = Vec3::new(sin_theta * phi.cos(), sin_theta * phi.sin(), cos_theta);
        (glam::Mat3::from_cols(tangent, bitangent, normal) * local).normalize()
    }

    #[test]
    fn the_cube_table_of_the_shader_returns_unit_directions() {
        // The table of the shader is only a unit vector at the centre of a face. A
        // direction that is not a unit vector carries the wrong angle, so the sky of
        // the environment map is computed for a direction that does not exist and the
        // tangent basis of the sampling is skewed towards the tangent axis. The
        // controlled GPU run of 2026-12-03 found this: the numbers of the map did not
        // match the numbers of the replica, except at the centre of the faces and
        // below the horizon.
        let source = include_str!("shaders/cube.wgsl");
        let start = source
            .find("fn cube_direction(")
            .expect("the cube table of the shader is missing");
        let body = &source[start..];
        let end = body
            .find("\n}")
            .expect("the cube table of the shader has no end");
        let returns: Vec<&str> = body[..end]
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("return "))
            .collect();
        assert_eq!(
            returns.len(),
            6,
            "the cube table of the shader should have six faces"
        );
        for line in returns {
            assert!(
                line.contains("normalize("),
                "the cube table of the shader returns a direction that is not a unit \
                 vector: {line}"
            );
        }
    }

    #[test]
    fn the_raw_cube_table_is_only_a_unit_vector_at_the_centre_of_a_face() {
        // This is the reason the direction has to be normalised. The table gives a
        // vector whose length is one at the centre of a face and the square root of
        // three at its corners.
        let centre = reference_cube_direction(0, 0.0, 0.0).length();
        let corner = reference_cube_direction(0, -1.0, -1.0).length();
        assert!(
            (centre - 1.0).abs() < 1.0e-6,
            "the centre of a face is not a unit vector"
        );
        assert!(
            (corner - 3.0_f32.sqrt()).abs() < 1.0e-6,
            "the corner of a face is not the length it should be"
        );
        // The direction itself does not change when it is normalised: the face of a
        // texel is still chosen by the same axis.
        for face in 0..6u32 {
            for (sc, tc) in [(-1.0, -1.0), (0.0, 0.0), (1.0, 1.0), (-0.5, 0.75)] {
                let raw = reference_cube_direction(face, sc, tc);
                let unit = raw.normalize();
                assert!(
                    (unit.length() - 1.0).abs() < 1.0e-6,
                    "the direction of a texel is not a unit vector"
                );
                assert_eq!(
                    dominant_axis(raw),
                    dominant_axis(unit),
                    "the face of a texel changed when the direction was normalised"
                );
            }
        }
    }

    #[test]
    fn the_cube_table_picks_the_right_face() {
        // Every face has to have its own dominant axis, otherwise the map would be
        // written and read with two different conventions.
        let expected = [
            (0usize, Vec3::X),
            (1, Vec3::NEG_X),
            (2, Vec3::Y),
            (3, Vec3::NEG_Y),
            (4, Vec3::Z),
            (5, Vec3::NEG_Z),
        ];
        for (face, axis) in expected {
            let direction = reference_cube_direction(face as u32, 0.3, -0.7);
            let dominant = direction.abs().max_element();
            let dominant_axis = if direction.x.abs() == dominant {
                Vec3::X * direction.x.signum()
            } else if direction.y.abs() == dominant {
                Vec3::Y * direction.y.signum()
            } else {
                Vec3::Z * direction.z.signum()
            };
            assert_eq!(dominant_axis, axis, "face {face} points at the wrong axis");
            assert!(
                (dominant - 1.0).abs() < 1.0e-6,
                "face {face} is not dominated by its axis"
            );
        }
    }

    #[test]
    fn the_cube_table_is_the_same_as_the_shader() {
        // The shader is the truth; this check reads the table out of the source and
        // compares it with the copy the tests use.
        let source = include_str!("shaders/cube.wgsl");
        let rows = [
            "vec3<f32>(1.0, -tc, -sc)",
            "vec3<f32>(-1.0, -tc, sc)",
            "vec3<f32>(sc, 1.0, tc)",
            "vec3<f32>(sc, -1.0, -tc)",
            "vec3<f32>(sc, -tc, 1.0)",
            "vec3<f32>(-sc, -tc, -1.0)",
        ];
        for (face, row) in rows.iter().enumerate() {
            assert!(
                source.contains(row),
                "the cube table of face {face} changed without the test"
            );
        }
    }

    #[test]
    fn the_hammersley_sequence_stays_in_the_unit_square() {
        for index in 0..64u32 {
            let value = reference_radical_inverse(index);
            assert!(
                (0.0..1.0).contains(&value),
                "the radical inverse left the unit interval"
            );
        }
        // The radical inverse puts the bits of the index in reverse order, so the
        // first samples of the sequence are the corners of the square.
        assert!((reference_radical_inverse(1) - 0.5).abs() < 1.0e-6);
        assert!((reference_radical_inverse(2) - 0.25).abs() < 1.0e-6);
        assert!((reference_radical_inverse(3) - 0.75).abs() < 1.0e-6);
    }

    #[test]
    fn the_ggx_samples_stay_above_the_normal() {
        // A half vector below the horizon would fold the reflection under the surface,
        // so every sample has to be in the hemisphere of the normal.
        for normal in [
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::Z,
            Vec3::X,
        ] {
            for roughness in [0.05, 0.35, 0.8, 1.0] {
                for index in 0..64u32 {
                    let xi = glam::Vec2::new(index as f32 / 64.0, reference_radical_inverse(index));
                    let half = reference_importance_sample_ggx(normal, roughness, xi);
                    assert!(
                        half.dot(normal) >= -1.0e-5,
                        "the GGX sample went under the horizon"
                    );
                    assert!(
                        (half.length() - 1.0).abs() < 1.0e-5,
                        "the GGX sample is not a direction"
                    );
                }
            }
        }
    }

    #[test]
    fn the_ggx_samples_get_wider_with_the_roughness() {
        // A rougher surface has to spread its samples over a wider cone, otherwise the
        // prefiltered map would be the same for every roughness.
        let normal = Vec3::new(0.0, 1.0, 0.0);
        let spread = |roughness: f32| {
            let mut total = 0.0;
            for index in 0..256u32 {
                let xi = glam::Vec2::new(index as f32 / 256.0, reference_radical_inverse(index));
                let half = reference_importance_sample_ggx(normal, roughness, xi);
                total += (1.0 - half.dot(normal)).sqrt();
            }
            total / 256.0
        };
        let smooth = spread(0.05);
        let rough = spread(0.9);
        assert!(
            rough > smooth * 3.0,
            "the roughness does not spread the samples enough"
        );
    }

    #[test]
    fn the_split_sum_brdf_stays_inside_its_bounds() {
        // The lookup table holds the scale and the bias of the Fresnel term. Both have
        // to stay in a range that a shader can use without clamping it away.
        for roughness in [0.02, 0.25, 0.6, 1.0] {
            for normal_dot_view in [1.0, 0.7, 0.3] {
                let (scale, bias) = reference_brdf_table(roughness, normal_dot_view);
                assert!(scale.is_finite() && bias.is_finite());
                assert!((0.0..=1.05).contains(&scale), "the scale left its bounds");
                assert!((0.0..=0.25).contains(&bias), "the bias left its bounds");
                // The table may not reflect more light than the surface receives.
                assert!(
                    scale + bias <= 1.02,
                    "the table reflects more than the whole light"
                );
                assert!(scale + bias >= 0.4, "the table loses too much of the light");
            }
        }
    }

    #[test]
    fn a_smooth_surface_at_the_normal_is_a_mirror() {
        // A smooth surface that is looked at straight on reflects everything and has
        // no Fresnel bias. This is the corner of the table that the scene shader
        // samples for a flat, smooth material.
        let (scale, bias) = reference_brdf_table(0.02, 1.0);
        assert!(scale > 0.99, "a mirror lost some of its light");
        assert!(bias < 0.01, "a mirror has no Fresnel bias");
    }

    #[test]
    fn the_fresnel_bias_grows_towards_the_edge_of_the_surface() {
        // A surface that is looked at from the side reflects more light at the edge,
        // and that is what the bias of the table is for.
        let (_, head_on) = reference_brdf_table(0.5, 1.0);
        let (_, grazing) = reference_brdf_table(0.5, 0.3);
        assert!(
            grazing > head_on * 10.0,
            "the bias does not grow towards the edge"
        );
    }

    #[test]
    fn the_brdf_shader_uses_the_same_geometry_term() {
        // The shader and the reference have to agree, otherwise the table on the GPU
        // would not be the table the tests check.
        let source = include_str!("shaders/ibl_brdf.wgsl");
        assert!(
            source.contains("geometry_schlick_ggx(normal_dot_view, roughness)"),
            "the BRDF pass does not use the Schlick geometry term"
        );
        assert!(
            include_str!("shaders/cube.wgsl").contains("fn geometry_schlick_ggx("),
            "the shared geometry term is missing"
        );
    }

    /// The CPU copy of the integration of `shaders/ibl_brdf.wgsl`.
    fn reference_brdf_table(roughness: f32, normal_dot_view: f32) -> (f32, f32) {
        let count = 128usize;
        let normal = Vec3::Z;
        let view = Vec3::new(
            (1.0 - normal_dot_view * normal_dot_view).max(0.0).sqrt(),
            0.0,
            normal_dot_view,
        );
        let mut scale = 0.0;
        let mut bias = 0.0;
        for index in 0..count as u32 {
            let xi = glam::Vec2::new(
                index as f32 / count as f32,
                reference_radical_inverse(index),
            );
            let half = reference_importance_sample_ggx(normal, roughness, xi);
            let direction = (-view).reflect(half);
            let normal_dot_direction = direction.z.max(0.0);
            if normal_dot_direction > 0.0 {
                let normal_dot_half = half.z.max(0.0);
                let view_dot_half = view.dot(half).max(0.0);
                let k = roughness * roughness / 2.0;
                let geometry = normal_dot_view / (normal_dot_view * (1.0 - k) + k);
                let visibility =
                    geometry * view_dot_half / (normal_dot_half * normal_dot_view).max(0.0001);
                let fresnel = (1.0 - view_dot_half).powi(5);
                scale += (1.0 - fresnel) * visibility;
                bias += fresnel * visibility;
            }
        }
        (scale / count as f32, bias / count as f32)
    }
}
