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
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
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

    pub fn set_params(
        &self,
        queue: &wgpu::Queue,
        exposure: f32,
        bloom_threshold: f32,
        bloom_intensity: f32,
        width: u32,
        height: u32,
    ) {
        queue.write_buffer(
            &self.params,
            0,
            bytemuck::bytes_of(&PostParams {
                exposure,
                bloom_threshold,
                bloom_intensity,
                texel_size: 1.0 / width.max(1) as f32,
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

/// Why a frame capture failed.
#[derive(Debug)]
pub enum CaptureError {
    /// The GPU did not finish the read-back in time or the device was lost.
    Poll(wgpu::PollError),
    /// The staging buffer could not be mapped.
    Map(wgpu::MapRangeError),
    /// The mapping callback never ran.
    Channel,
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
    let width = width.max(1);
    let height = height.max(1);
    let bytes_per_row = width * 4;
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
    let mut pixels = Vec::with_capacity((bytes_per_row * height) as usize);
    for row in 0..height {
        let start = (row * padded_bytes_per_row) as usize;
        let end = start + bytes_per_row as usize;
        pixels.extend_from_slice(&mapped[start..end]);
    }
    drop(mapped);
    buffer.unmap();
    Ok(CapturedFrame {
        width,
        height,
        pixels,
    })
}
