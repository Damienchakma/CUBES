//! Drawing a resolved image over the frame: the path-traced image's display.
//!
//! The image is linear radiance, so it is written into the HDR target and
//! tone-mapped by the post pass exactly like the rasterized scene. That also
//! means the screenshot path, which reads the HDR target, sees it.

/// A fullscreen image drawn into the HDR target.
pub struct ImageDisplay {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    /// The uploaded image and its bind group, with its size.
    image: Option<(wgpu::Texture, wgpu::BindGroup, (u32, u32))>,
}

impl ImageDisplay {
    pub fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vela-image-display-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/image_display.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vela-image-display-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    // Nearest reads by texel: the image is upscaled by the
                    // cheapest possible rule.
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vela-image-display-pipeline-layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-image-display-pipeline"),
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
                    format: target_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            layout,
            image: None,
        }
    }

    /// Whether an image is uploaded and ready to draw.
    pub fn is_ready(&self) -> bool {
        self.image.is_some()
    }

    /// The size of the uploaded image, when there is one.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.image.as_ref().map(|(_, _, size)| *size)
    }

    /// Uploads linear radiance (one RGB triple per pixel) as the image to
    /// display. A size that does not match the pixels changes nothing.
    pub fn set_image(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        pixels: &[[f32; 3]],
    ) {
        let width = width.max(1);
        let height = height.max(1);
        if pixels.len() != (width * height) as usize {
            return;
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vela-traced-image"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        // Rgba32Float wants four channels; the alpha is unused.
        let mut texels = Vec::with_capacity(pixels.len() * 4);
        for pixel in pixels {
            texels.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 1.0]);
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&texels),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 16),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-image-display-bind-group"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        self.image = Some((texture, bind_group, (width, height)));
    }

    /// Forgets the uploaded image.
    pub fn clear(&mut self) {
        self.image = None;
    }

    /// Draws the image over the target, if one is uploaded.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some((_, bind_group, _)) = &self.image else {
            return;
        };
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
