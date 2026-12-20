//! HDR render target and post-processing pass.

use std::mem::size_of;

pub const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct PostParams {
    exposure: f32,
    bloom_threshold: f32,
    bloom_intensity: f32,
    texel_size: f32,
    /// The sun's position on screen, in 0..1 UV, for the light shafts.
    sun_uv: [f32; 2],
    /// The strength of the screen-space sun shafts (0 disables them).
    godray_intensity: f32,
    /// 1 while the sun is in front of the camera and on screen, else 0.
    sun_visible: f32,
}

pub struct PostTarget {
    /// The single-sample HDR texture the scene pass resolves into and the post pass reads.
    pub hdr_view: wgpu::TextureView,
    /// The multisampled colour target the scene pass draws into, when MSAA is enabled.
    pub msaa_view: Option<wgpu::TextureView>,
    /// Kept alive for the bind group; wgpu resources are dropped when the view is dropped.
    _texture: wgpu::Texture,
    /// Kept alive for the multisampled view.
    _msaa_texture: Option<wgpu::Texture>,
    bind_group: wgpu::BindGroup,
}

pub struct PostProcessor {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    params: wgpu::Buffer,
}

impl PostProcessor {
    pub fn new(device: &wgpu::Device, output_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vela-post-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/post.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vela-post-layout"),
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
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(size_of::<PostParams>() as u64),
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vela-post-pipeline-layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-post-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: output_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vela-post-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vela-post-params"),
            size: size_of::<PostParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            layout,
            sampler,
            params,
        }
    }

    /// Creates the render target for the scene pass.
    ///
    /// With more than one sample the scene pass draws into a multisampled texture that
    /// resolves into the single-sample HDR texture the post pass reads.
    pub fn create_target(
        &self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
        sample_count: u32,
    ) -> PostTarget {
        let width = width.max(1);
        let height = height.max(1);
        let sample_count = match sample_count {
            2 => 2,
            4 => 4,
            _ => 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vela-hdr-target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            // The copy source lets the runtime read the rendered frame back for a screenshot.
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let hdr_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let msaa_texture = if sample_count > 1 {
            Some(device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vela-hdr-target-msaa"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            }))
        } else {
            None
        };
        let msaa_view = msaa_texture
            .as_ref()
            .map(|texture| texture.create_view(&wgpu::TextureViewDescriptor::default()));
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-post-bind-group"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&hdr_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.params.as_entire_binding(),
                },
            ],
        });
        PostTarget {
            hdr_view,
            msaa_view,
            _texture: texture,
            _msaa_texture: msaa_texture,
            bind_group,
        }
    }

    /// Writes the post parameters of the frame.
    ///
    /// `sun` carries the sun's screen UV, whether it is on screen (1 or 0)
    /// and the strength of the light shafts; `(0.5, 0.5, 0, 0)` disables
    /// them.
    #[allow(clippy::too_many_arguments)]
    pub fn set_params(
        &self,
        queue: &wgpu::Queue,
        exposure: f32,
        bloom_threshold: f32,
        bloom_intensity: f32,
        width: u32,
        height: u32,
        sun: ([f32; 2], f32, f32),
    ) {
        let (sun_uv, sun_visible, godray_intensity) = sun;
        queue.write_buffer(
            &self.params,
            0,
            bytemuck::bytes_of(&PostParams {
                exposure,
                bloom_threshold,
                bloom_intensity,
                texel_size: 1.0 / width.max(1) as f32,
                sun_uv,
                godray_intensity,
                sun_visible,
            }),
        );
        let _ = height;
    }

    pub fn render(&self, pass: &mut wgpu::RenderPass<'_>, target: &PostTarget) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &target.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// A captured frame, ready to be written to an image file.
pub struct CapturedFrame {
    pub width: u32,
    pub height: u32,
    /// RGBA8 pixels, top row first.
    pub pixels: Vec<u8>,
}

/// A captured frame in linear HDR values, ready to be tone mapped.
pub struct CapturedHdrFrame {
    pub width: u32,
    pub height: u32,
    /// Linear RGB values, top row first. The values are not tone mapped yet.
    pub pixels: Vec<f32>,
}

/// Why a frame capture failed.
#[derive(Debug)]
pub enum CaptureError {
    /// The GPU did not finish the read-back in time or the device was lost.
    Poll(wgpu::PollError),
    /// The staging buffer could not be mapped.
    Map(wgpu::MapRangeError),
    /// The mapping callback never ran.
    Channel,
    /// The source texture uses a format the capture does not know.
    Format(wgpu::TextureFormat),
}

impl std::fmt::Display for CaptureError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Poll(error) => write!(formatter, "the GPU did not finish the read-back: {error}"),
            Self::Map(error) => write!(
                formatter,
                "the read-back buffer could not be mapped: {error}"
            ),
            Self::Channel => write!(formatter, "the read-back callback did not run"),
            Self::Format(format) => write!(
                formatter,
                "the source texture format {format:?} cannot be captured"
            ),
        }
    }
}

impl std::error::Error for CaptureError {}

/// Reads back a rendered texture as RGBA8 pixels.
///
/// The texture is copied into a staging buffer and mapped, so the capture uses the same
/// device the frame was rendered on and needs no operating-system screen capture. That
/// matters on Windows: grabbing the screen while a swapchain is presenting interferes with
/// the display driver and has been observed to trigger a GPU reset.
pub fn capture_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    source: &wgpu::TextureView,
    width: u32,
    height: u32,
) -> Result<CapturedFrame, CaptureError> {
    let format = source.texture().format();
    // The sRGB variants hold the same bytes; the colour space only matters
    // when the texture is sampled, not when it is copied out.
    let swapped = match format {
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => false,
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => true,
        _ => return Err(CaptureError::Format(format)),
    };
    let (width, height, pitch, rows) = read_back(device, queue, source, width, height, 4)?;
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height {
        let start = (row * pitch) as usize;
        for column in 0..width as usize {
            let pixel = start + column * 4;
            if swapped {
                pixels.extend_from_slice(&[
                    rows[pixel + 2],
                    rows[pixel + 1],
                    rows[pixel],
                    rows[pixel + 3],
                ]);
            } else {
                pixels.extend_from_slice(&rows[pixel..pixel + 4]);
            }
        }
    }
    Ok(CapturedFrame {
        width,
        height,
        pixels,
    })
}

/// Reads back a rendered half-float texture as linear RGB values.
///
/// The scene pass draws into a `Rgba16Float` target, so a capture of the scene has to
/// read half floats. The values stay linear; the caller applies exposure and the tone
/// mapping.
pub fn capture_hdr_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    source: &wgpu::TextureView,
    width: u32,
    height: u32,
) -> Result<CapturedHdrFrame, CaptureError> {
    let format = source.texture().format();
    if format != wgpu::TextureFormat::Rgba16Float {
        return Err(CaptureError::Format(format));
    }
    let (width, height, pitch, rows) = read_back(device, queue, source, width, height, 8)?;
    let mut pixels = Vec::with_capacity((width * height * 3) as usize);
    for row in 0..height {
        let start = (row * pitch) as usize;
        for column in 0..width as usize {
            let pixel = start + column * 8;
            pixels.push(half_to_float(read_u16(&rows, pixel)));
            pixels.push(half_to_float(read_u16(&rows, pixel + 2)));
            pixels.push(half_to_float(read_u16(&rows, pixel + 4)));
        }
    }
    Ok(CapturedHdrFrame {
        width,
        height,
        pixels,
    })
}

/// Reads one little-endian half float word of the read-back buffer.
fn read_u16(rows: &[u8], index: usize) -> u16 {
    u16::from_le_bytes([rows[index], rows[index + 1]])
}

/// Reads a four-byte-per-texel texture back as tightly packed rows.
///
/// The bytes keep the texture's own channel order (the caller created it
/// and knows its format); only the row padding of the copy is removed.
pub fn capture_rgba8_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    source: &wgpu::TextureView,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, CaptureError> {
    let format = source.texture().format();
    if format.block_dimensions() != (1, 1) || format.block_copy_size(None) != Some(4) {
        return Err(CaptureError::Format(format));
    }
    let (width, height, pitch, rows) = read_back(device, queue, source, width, height, 4)?;
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height {
        let start = (row * pitch) as usize;
        let end = start + (width * 4) as usize;
        pixels.extend_from_slice(&rows[start..end]);
    }
    Ok(pixels)
}

/// Converts an IEEE 754 half float to a single precision float.
fn half_to_float(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exponent = u32::from((bits >> 10) & 0x1f);
    let mantissa = u32::from(bits & 0x03ff);
    let value = if exponent == 0 {
        if mantissa == 0 {
            0.0
        } else {
            (mantissa as f32) * 2.0f32.powi(-24)
        }
    } else if exponent == 0x1f {
        if mantissa == 0 {
            f32::INFINITY
        } else {
            f32::NAN
        }
    } else {
        let exponent = exponent as i32 - 15;
        (1.0 + mantissa as f32 / 1024.0) * 2.0f32.powi(exponent)
    };
    f32::from_bits(sign | value.to_bits())
}

/// Copies a texture into a staging buffer and returns the mapped bytes.
///
/// The returned buffer has a padded row pitch; `pitch` is that pitch in bytes.
fn read_back(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    source: &wgpu::TextureView,
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
) -> Result<(u32, u32, u32, Vec<u8>), CaptureError> {
    let width = width.max(1);
    let height = height.max(1);
    let bytes_per_row = width * bytes_per_pixel;
    // The copy row pitch must be a multiple of 256 bytes.
    let padded_bytes_per_row = bytes_per_row.div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("vela-capture-readback"),
        size: u64::from(padded_bytes_per_row) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("vela-capture-encoder"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: source.texture(),
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(CaptureError::Poll)?;
    receiver
        .recv()
        .map_err(|_| CaptureError::Channel)?
        .map_err(|_| CaptureError::Channel)?;
    let mapped = buffer
        .slice(..)
        .get_mapped_range()
        .map_err(CaptureError::Map)?;
    let rows = mapped.to_vec();
    drop(mapped);
    buffer.unmap();
    Ok((width, height, padded_bytes_per_row, rows))
}
