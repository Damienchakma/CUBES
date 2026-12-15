//! The ambient occlusion of the scene.
//!
//! The image based lighting lights a surface with the whole sky. That is wrong
//! where the sky is hidden: in a corner, under a table, between two walls. The
//! ambient occlusion finds those places and darkens the sky light there.
//!
//! The occlusion is found on the screen, in three passes:
//!
//! 1. A first pass draws the depth and the normals of the scene. The depth is
//!    in a texture of its own, so that it can be read while the picture is
//!    being drawn, and the normals are packed into two numbers each.
//! 2. A second pass takes a number of points in the hemisphere above every
//!    pixel and looks at each of them. If the geometry in front of a point is
//!    nearer to the camera than the point itself, the point is hidden and the
//!    sky cannot reach the pixel through it. The points are spread with the
//!    cosine weight, which is the weight of the light that comes from that
//!    direction, so the average of the finding is the fraction of the sky that
//!    the pixel can see.
//! 3. A third pass smooths the result, but only with the neighbours that
//!    belong to the same surface.
//!
//! The scene pass reads the smoothed occlusion and darkens the ambient light
//! and the reflection of the sky with it. The light of the sun is not touched:
//! the shadow map already says where the sun cannot reach.

/// The settings of the ambient occlusion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AoSettings {
    /// Whether the occlusion is computed at all.
    ///
    /// The occlusion costs a pass over the whole geometry and a pass over every
    /// pixel, so a small scene can live without it.
    pub enabled: bool,
    /// How far the search reaches, in metres.
    ///
    /// Only the geometry within this distance of a surface can darken it. A
    /// small radius gives the dark corners where two things touch; a large one
    /// reaches under a canopy, but the noise grows with it.
    pub radius: f32,
    /// How much of the finding is used, between zero and one.
    ///
    /// Zero leaves the ambient light alone, one uses the whole finding.
    pub intensity: f32,
}

impl Default for AoSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            radius: DEFAULT_RADIUS,
            intensity: 1.0,
        }
    }
}

/// The default radius of the search, in metres.
pub const DEFAULT_RADIUS: f32 = 1.0;

/// The number of points the search takes in the hemisphere above every pixel.
///
/// The points are spread with the cosine weight, which is the weight of the
/// light that comes from that direction, so the average of the finding is the
/// fraction of the sky that the pixel can see.
pub const SAMPLES: u32 = 16;

/// The format of the occlusion texture.
pub const OCCLUSION_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;

/// The format of the normal texture of the first pass.
pub const NORMAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The format of the depth texture of the first pass.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// Packs a direction into the two numbers of a texture.
///
/// This is the copy of the function of the same name in
/// `shaders/octahedral.wgsl`. The test at the end of this file checks that the
/// two agree, because a difference between them would show up as an ambient
/// occlusion that is turned the wrong way.
pub fn octahedral_encode(direction: [f32; 3]) -> [f32; 2] {
    let length = direction[0].abs() + direction[1].abs() + direction[2].abs();
    let divisor = length.max(0.00001);
    let p = [direction[0] / divisor, direction[1] / divisor];
    let mut folded = p;
    if direction[2] < 0.0 {
        folded = [
            (1.0 - p[1].abs()) * if p[0] >= 0.0 { 1.0 } else { -1.0 },
            (1.0 - p[0].abs()) * if p[1] >= 0.0 { 1.0 } else { -1.0 },
        ];
    }
    [folded[0] * 0.5 + 0.5, folded[1] * 0.5 + 0.5]
}

/// Unpacks a direction from the two numbers of a texture.
pub fn octahedral_decode(encoded: [f32; 2]) -> [f32; 3] {
    let p = [encoded[0] * 2.0 - 1.0, encoded[1] * 2.0 - 1.0];
    let mut direction = [p[0], p[1], 1.0 - p[0].abs() - p[1].abs()];
    let fold = (-direction[2]).max(0.0);
    direction[0] += if direction[0] >= 0.0 { -fold } else { fold };
    direction[1] += if direction[1] >= 0.0 { -fold } else { fold };
    let length =
        (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2])
            .sqrt()
            .max(0.00001);
    [
        direction[0] / length,
        direction[1] / length,
        direction[2] / length,
    ]
}

/// The textures of the ambient occlusion.
pub struct AoTargets {
    /// The depth of the scene, written by the first pass.
    pub depth: wgpu::Texture,
    pub depth_view: wgpu::TextureView,
    /// The normals of the scene, written by the first pass.
    pub normal: wgpu::Texture,
    pub normal_view: wgpu::TextureView,
    /// The occlusion as the search leaves it.
    pub raw: wgpu::Texture,
    pub raw_view: wgpu::TextureView,
    /// The smoothed occlusion, read by the scene pass.
    pub blurred: wgpu::Texture,
    pub blurred_view: wgpu::TextureView,
    /// The width of the textures, in pixels.
    pub width: u32,
    /// The height of the textures, in pixels.
    pub height: u32,
}

impl AoTargets {
    /// Creates the textures for a picture of the given size.
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        let color = |label: &str| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: OCCLUSION_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        // The smoothed occlusion can be read back, so that the finding of the
        // search can be checked against the numbers of the CPU.
        let blurred = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vela-ao-blurred"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: OCCLUSION_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vela-ao-depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let normal = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vela-ao-normals"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: NORMAL_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let raw = color("vela-ao-raw");
        Self {
            depth_view: depth.create_view(&wgpu::TextureViewDescriptor::default()),
            normal_view: normal.create_view(&wgpu::TextureViewDescriptor::default()),
            raw_view: raw.create_view(&wgpu::TextureViewDescriptor::default()),
            blurred_view: blurred.create_view(&wgpu::TextureViewDescriptor::default()),
            depth,
            normal,
            raw,
            blurred,
            width,
            height,
        }
    }
}

/// The pipelines of the ambient occlusion.
pub struct AoPass {
    /// The layout of the group that the scene shader reads the occlusion from.
    pub read_layout: wgpu::BindGroupLayout,
    /// The layout of the group of the search pass.
    search_layout: wgpu::BindGroupLayout,
    /// The layout of the group of the smoothing pass.
    blur_layout: wgpu::BindGroupLayout,
    /// The sampler of the occlusion texture.
    pub sampler: wgpu::Sampler,
    search_pipeline: wgpu::RenderPipeline,
    blur_pipeline: wgpu::RenderPipeline,
}

impl AoPass {
    /// Creates the pipelines.
    pub fn new(device: &wgpu::Device, globals_layout: &wgpu::BindGroupLayout) -> Self {
        let search_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vela-ao-search-layout"),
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
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let blur_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vela-ao-blur-layout"),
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
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let read_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vela-ao-read-layout"),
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
                // The depth of the prepass. The water marches its
                // reflection ray against this texture in both modes: when
                // the occlusion is on, the reflection and the occlusion
                // agree about the geometry because they read the same
                // depth; when the occlusion is off, the hosts still draw
                // this depth (and only this depth) so the reflection has
                // a current-frame source. The texture holds the scene-pass
                // depth content for the non-water geometry, in a
                // single-sample Depth32Float texture a fragment may legally
                // sample — the scene pass's own depth attachment is
                // RENDER_ATTACHMENT-only, may be multisampled, and cannot
                // be read by the pass writing it.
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
                // The previous frame's finished colour. A fragment cannot
                // read the colour target it is writing, so screen-space
                // reflections sample last frame's image at the hit point.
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
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vela-ao-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let search_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vela-ao-shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("shaders/globals.wgsl"),
                    include_str!("shaders/octahedral.wgsl"),
                    include_str!("shaders/ao_common.wgsl"),
                    include_str!("shaders/ao.wgsl")
                )
                .into(),
            ),
        });
        let blur_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vela-ao-blur-shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("shaders/globals.wgsl"),
                    include_str!("shaders/ao_common.wgsl"),
                    include_str!("shaders/ao_blur.wgsl")
                )
                .into(),
            ),
        });

        let search_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("vela-ao-pipeline-layout"),
                bind_group_layouts: &[Some(globals_layout), Some(&search_layout)],
                immediate_size: 0,
            });
        let blur_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vela-ao-blur-pipeline-layout"),
            bind_group_layouts: &[Some(globals_layout), Some(&blur_layout)],
            immediate_size: 0,
        });

        let search_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-ao-pipeline"),
            layout: Some(&search_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &search_module,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &search_module,
                entry_point: Some("fragment_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: OCCLUSION_FORMAT,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let blur_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vela-ao-blur-pipeline"),
            layout: Some(&blur_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &blur_module,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &blur_module,
                entry_point: Some("fragment_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: OCCLUSION_FORMAT,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        Self {
            read_layout,
            search_layout,
            blur_layout,
            sampler,
            search_pipeline,
            blur_pipeline,
        }
    }

    /// The group that the search pass reads.
    pub fn search_bind_group(&self, device: &wgpu::Device, targets: &AoTargets) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-ao-search-bind-group"),
            layout: &self.search_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&targets.depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&targets.normal_view),
                },
            ],
        })
    }

    /// The group that the smoothing pass reads.
    pub fn blur_bind_group(&self, device: &wgpu::Device, targets: &AoTargets) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-ao-blur-bind-group"),
            layout: &self.blur_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&targets.raw_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&targets.depth_view),
                },
            ],
        })
    }

    /// The group that the scene shader reads the occlusion from.
    ///
    /// The same group also carries the prepass depth and the previous frame's
    /// colour, which the screen-space reflections of the water need. The
    /// history view belongs to the renderer, which owns and copies it.
    pub fn read_bind_group(
        &self,
        device: &wgpu::Device,
        targets: &AoTargets,
        history_view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-ao-read-bind-group"),
            layout: &self.read_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&targets.blurred_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&targets.depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(history_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    /// The group the scene shader reads when the occlusion is off but the
    /// water still marches reflections against a freshly drawn prepass
    /// depth.
    ///
    /// Same layout as [`Self::read_bind_group`], so no pipeline-layout
    /// change is needed; only the occlusion binding differs. Binding 0 gets
    /// the renderer's white stand-in texture (the same one the
    /// not-computed group uses), so the ambient light is left alone — the
    /// strength in `ao_ssr_params.y` is also zero in this mode. Binding 2 is
    /// the prepass depth and binding 3 the previous frame's colour, exactly
    /// as in the occlusion group.
    pub fn ssr_read_bind_group(
        &self,
        device: &wgpu::Device,
        targets: &AoTargets,
        history_view: &wgpu::TextureView,
        white_view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vela-ssr-read-bind-group"),
            layout: &self.read_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(white_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&targets.depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(history_view),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    /// Runs the search and the smoothing.
    ///
    /// The search reads the depth and the normals of the first pass and writes
    /// the occlusion; the smoothing reads that and writes the result the scene
    /// pass uses.
    pub fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        globals: &wgpu::BindGroup,
        search: &wgpu::BindGroup,
        blur: &wgpu::BindGroup,
        targets: &AoTargets,
    ) {
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vela-ao-search"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.raw_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.search_pipeline);
            pass.set_bind_group(0, globals, &[]);
            pass.set_bind_group(1, search, &[]);
            pass.draw(0..3, 0..1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vela-ao-blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.blurred_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.blur_pipeline);
            pass.set_bind_group(0, globals, &[]);
            pass.set_bind_group(1, blur, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_are_sane() {
        let settings = AoSettings::default();
        assert!(settings.enabled);
        assert!(settings.radius > 0.0);
        assert!((0.0..=1.0).contains(&settings.intensity));
    }

    #[test]
    fn the_search_takes_enough_points_to_see_a_corner() {
        // One point cannot tell the difference between a corner and a plain
        // wall, and a few points cannot tell the difference between a corner
        // and a crack.
        let samples = std::hint::black_box(SAMPLES);
        assert!(samples >= 8, "the search needs enough points to be smooth");
    }

    #[test]
    fn the_packing_of_a_normal_keeps_its_direction() {
        // The normal of the surface is written into a texture of eight bits per
        // channel and read again by the search. If the packing loses the
        // direction, the occlusion is turned the wrong way.
        let directions: [[f32; 3]; 9] = [
            [0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0],
            [1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
            [0.577, 0.577, 0.577],
            [-0.577, 0.577, -0.577],
            [0.1, -0.9, 0.42],
        ];
        for direction in directions {
            // The normal of a surface is a unit vector. The packing and the
            // unpacking both work on unit vectors, so the direction is made
            // one before it is used.
            let length = (direction[0] * direction[0]
                + direction[1] * direction[1]
                + direction[2] * direction[2])
                .sqrt()
                .max(0.00001);
            let direction = [
                direction[0] / length,
                direction[1] / length,
                direction[2] / length,
            ];
            let encoded = octahedral_encode(direction);
            assert!(
                (0.0..=1.0).contains(&encoded[0]) && (0.0..=1.0).contains(&encoded[1]),
                "the packed normal {encoded:?} is outside the texture"
            );
            let decoded = octahedral_decode(encoded);
            for axis in 0..3 {
                assert!(
                    (decoded[axis] - direction[axis]).abs() < 0.001,
                    "the direction {direction:?} came back as {decoded:?}"
                );
            }
        }
    }

    #[test]
    fn the_packing_and_the_unpacking_of_the_shader_are_the_same() {
        // The shader has its own copy of the packing. If the two drift apart,
        // the occlusion is turned the wrong way and no test of the numbers would
        // find it.
        let shader = include_str!("shaders/octahedral.wgsl");
        assert!(
            shader.contains("direction.xy / max(abs(direction.x) + abs(direction.y) + abs(direction.z), 0.00001)"),
            "the shader divides the direction by another sum"
        );
        assert!(
            shader.contains("folded = (1.0 - abs(p.yx))"),
            "the shader folds the lower hemisphere in another way"
        );
        assert!(
            shader.contains("var direction = vec3<f32>(p.x, p.y, 1.0 - abs(p.x) - abs(p.y));"),
            "the shader unpacks the direction in another way"
        );
        assert!(
            shader.contains("select(fold, -fold, direction.x >= 0.0)"),
            "the shader folds the lower hemisphere in the wrong direction"
        );
    }
}
