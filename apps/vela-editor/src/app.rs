use crate::state::{EditorState, PlayMode};
use crate::ui;
use anyhow::{Context, Result, anyhow};
use glam::Vec3;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vela_mcp::{McpEvent, McpSession, McpStatus};
use vela_renderer::{
    BackendPolicy, Camera, GpuContext, ImportedTexture, MaterialTextures, OverlayLine,
    RenderInstance, RenderMetrics, SceneRenderContext, SceneRenderer, load_gltf_primitive,
    scene_camera, split_asset_key, write_rgba_png,
};
use vela_scene::{Component, ComponentKind, MaterialComponent};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::PhysicalKey;
use winit::window::{Window, WindowId};

pub struct EditorApplication {
    app: Option<EditorApp>,
    project_path: Option<PathBuf>,
    auto_play: bool,
    init_error: Option<anyhow::Error>,
}

impl EditorApplication {
    pub fn new(project_path: Option<PathBuf>, auto_play: bool) -> Self {
        Self {
            app: None,
            project_path,
            auto_play,
            init_error: None,
        }
    }

    pub fn take_error(&mut self) -> Option<anyhow::Error> {
        self.init_error.take()
    }
}

impl ApplicationHandler for EditorApplication {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.app.is_some() || self.init_error.is_some() {
            return;
        }
        match pollster::block_on(EditorApp::new(event_loop, self.project_path.take())) {
            Ok(mut app) => {
                if self.auto_play {
                    app.state.set_play_mode(crate::state::PlayMode::Playing);
                }
                self.app = Some(app);
            }
            Err(error) => {
                self.init_error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let redraw = matches!(event, WindowEvent::RedrawRequested);
        app.handle_window_event(&event, event_loop);
        if redraw {
            if let Err(error) = app.draw() {
                log::error!("editor draw failed: {error:#}");
            }
            if app.state.close_requested {
                app.state.save_preferences_now();
                event_loop.exit();
            }
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(app) = &self.app {
            app.window.request_redraw();
        }
    }
}

pub struct EditorApp {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    gpu: GpuContext,
    surface_config: wgpu::SurfaceConfiguration,
    depth_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,
    scene_renderer: SceneRenderer,
    egui_context: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    state: EditorState,
    frame_times: VecDeque<f32>,
    last_frame: Instant,
    metrics: RenderMetrics,
    loaded_assets: HashSet<String>,
    loaded_project_root: Option<PathBuf>,
    last_autosave: Instant,
    mcp_sessions: HashMap<String, McpSession>,
}

impl EditorApp {
    pub async fn new(event_loop: &ActiveEventLoop, project_path: Option<PathBuf>) -> Result<Self> {
        let mut state = EditorState::default();
        state.load_preferences();
        if let Some(path) = project_path {
            state.open_project(&path).with_context(|| {
                format!("requested project could not be opened: {}", path.display())
            })?;
        }
        let project_render = state
            .project
            .as_ref()
            .map(|project| project.manifest().render.effective_values())
            .unwrap_or_default();
        let backend_policy: BackendPolicy = project_render.backend.into();

        let attributes = Window::default_attributes()
            .with_title("CUBES Editor")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0))
            .with_min_inner_size(winit::dpi::LogicalSize::new(960.0, 600.0));
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .context("editor window could not be created")?,
        );

        let display_handle = event_loop.owned_display_handle();
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = backend_policy.backends();
        descriptor.display = Some(Box::new(display_handle));
        let instance = wgpu::Instance::new(descriptor);
        let surface = instance
            .create_surface(Arc::clone(&window))
            .context("wgpu surface could not be created")?;
        let gpu = GpuContext::from_instance_for_surface(instance, backend_policy, Some(&surface))
            .await
            .context("graphics adapter could not be opened")?;

        let size = window.inner_size();
        let capabilities = surface.get_capabilities(&gpu.adapter);
        let format = if capabilities
            .formats
            .contains(&wgpu::TextureFormat::Bgra8Unorm)
        {
            wgpu::TextureFormat::Bgra8Unorm
        } else if capabilities
            .formats
            .contains(&wgpu::TextureFormat::Rgba8Unorm)
        {
            wgpu::TextureFormat::Rgba8Unorm
        } else {
            *capabilities
                .formats
                .first()
                .ok_or_else(|| anyhow!("surface exposes no renderable texture format"))?
        };
        let mut surface_config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| anyhow!("selected adapter is not compatible with the window surface"))?;
        surface_config.format = format;
        surface_config.usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        surface_config.present_mode = presentation_mode(project_render.vsync);
        surface_config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
        surface_config.view_formats = vec![format];
        surface.configure(&gpu.device, &surface_config);

        let depth_format = wgpu::TextureFormat::Depth24Plus;
        let (depth_texture, depth_view) = create_depth_texture(
            &gpu.device,
            size.width.max(1),
            size.height.max(1),
            depth_format,
        );
        let shadow_resolution = project_render.shadow_resolution;
        let scene_renderer = SceneRenderer::new(
            &gpu.device,
            &gpu.queue,
            format,
            depth_format,
            shadow_resolution,
        );

        let egui_context = egui::Context::default();
        let egui_state = egui_winit::State::new(
            egui_context.clone(),
            egui::ViewportId::ROOT,
            window.as_ref(),
            None,
            None,
            Some(gpu.capabilities.max_texture_dimension_2d as usize),
        );
        let egui_renderer = egui_wgpu::Renderer::new(
            &gpu.device,
            format,
            egui_wgpu::RendererOptions {
                msaa_samples: 1,
                depth_stencil_format: None,
                ..Default::default()
            },
        );

        let ui_scale = project_render.ui_scale * state.preferences.ui_scale;
        egui_context
            .set_pixels_per_point(ui_pixels_per_point(window.scale_factor() as f32, ui_scale));
        state.graphics.adapter = gpu.report.name.clone();
        state.graphics.requested_backend = backend_policy.as_str().to_owned();
        state.graphics.backend = gpu.report.backend.clone();
        state.graphics.driver = gpu.report.driver.clone();
        state.graphics.driver_info = gpu.report.driver_info.clone();
        state.graphics.device_type = gpu.report.device_type.clone();
        state.graphics.discovered_backends = gpu.capabilities.discovered_backends.clone();
        state.graphics.ray_query_supported = gpu.capabilities.ray_query_supported;
        state.graphics.ray_tracing_pipeline_supported =
            gpu.capabilities.ray_tracing_pipeline_supported;
        state.graphics.acceleration_structure_supported =
            gpu.capabilities.acceleration_structure_supported;
        state.graphics.is_software = gpu.report.is_software;
        match vela_platform::probe() {
            Ok(hardware) => {
                state.graphics.hardware_tier = hardware.tier.as_str().to_owned();
            }
            Err(error) => state.log(
                crate::state::LogLevel::Warning,
                format!("Hardware tier could not be detected: {error:#}"),
            ),
        }
        state.log(
            crate::state::LogLevel::Info,
            format!(
                "Graphics adapter: {} (requested backend: {})",
                gpu.report,
                backend_policy.as_str()
            ),
        );
        if gpu.report.is_software {
            state.log(
                crate::state::LogLevel::Warning,
                "Software rendering is active; performance will be substantially lower",
            );
        }

        Ok(Self {
            window,
            surface,
            gpu,
            surface_config,
            depth_texture,
            depth_view,
            scene_renderer,
            egui_context,
            egui_state,
            egui_renderer,
            state,
            frame_times: VecDeque::with_capacity(240),
            last_frame: Instant::now(),
            metrics: RenderMetrics::default(),
            loaded_assets: HashSet::new(),
            loaded_project_root: None,
            last_autosave: Instant::now(),
            mcp_sessions: HashMap::new(),
        })
    }

    pub fn handle_window_event(&mut self, event: &WindowEvent, event_loop: &ActiveEventLoop) {
        let _ = self.egui_state.on_window_event(&self.window, event);
        match event {
            WindowEvent::CloseRequested => {
                self.state.save_preferences_now();
                event_loop.exit();
            }
            WindowEvent::DroppedFile(path) => {
                self.state.drop_files(std::slice::from_ref(path));
            }
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    self.surface_config.width = size.width;
                    self.surface_config.height = size.height;
                    self.surface
                        .configure(&self.gpu.device, &self.surface_config);
                    let (texture, view) = create_depth_texture(
                        &self.gpu.device,
                        size.width,
                        size.height,
                        wgpu::TextureFormat::Depth24Plus,
                    );
                    self.depth_texture = texture;
                    self.depth_view = view;
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state.is_pressed() && !event.repeat && self.state.input_capture =>
            {
                if let PhysicalKey::Code(code) = event.physical_key {
                    self.state
                        .capture_input_key(vela_input::KeyboardKey::new(format!("{code:?}")));
                }
            }
            _ => {}
        }
    }

    pub fn draw(&mut self) -> Result<()> {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_frame).as_secs_f32() * 1_000.0;
        self.last_frame = now;
        if elapsed > 0.0 && elapsed < 1_000.0 {
            if self.frame_times.len() == self.frame_times.capacity() {
                self.frame_times.pop_front();
            }
            self.frame_times.push_back(elapsed);
        }

        self.update_play_preview();
        self.autosave_if_due(now);
        self.poll_mcp_sessions();
        self.apply_mcp_requests();
        let ui_scale = self
            .state
            .project
            .as_ref()
            .map(|project| project.manifest().render.ui_scale)
            .unwrap_or(1.0)
            * self.state.preferences.ui_scale;
        let pixels_per_point = ui_pixels_per_point(self.window.scale_factor() as f32, ui_scale);
        if (self.egui_context.pixels_per_point() - pixels_per_point).abs() > f32::EPSILON {
            self.egui_context.set_pixels_per_point(pixels_per_point);
        }
        let raw_input = self.egui_state.take_egui_input(&self.window);
        let ui_start = Instant::now();
        let output = {
            let EditorApp {
                egui_context,
                state,
                ..
            } = self;
            egui_context.run_ui(raw_input, |root| ui::show(root, state))
        };
        let ui_time_ms = ui_start.elapsed().as_secs_f32() * 1_000.0;
        self.state.save_preferences_if_dirty();

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                self.surface
                    .configure(&self.gpu.device, &self.surface_config);
                frame
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface
                    .configure(&self.gpu.device, &self.surface_config);
                return Ok(());
            }
            _ => return Ok(()),
        };

        let surface_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("vela-editor-encoder"),
            });

        let viewport = self.state.viewport_rect;
        let pixels_per_point = self.egui_context.pixels_per_point();
        let viewport_pixels = viewport * pixels_per_point;
        let surface_width = self.surface_config.width as f32;
        let surface_height = self.surface_config.height as f32;
        let x = viewport_pixels.min.x.max(0.0);
        let top = viewport_pixels.min.y.max(0.0);
        let right = viewport_pixels.max.x.min(surface_width);
        let bottom = viewport_pixels.max.y.min(surface_height);
        let width = (right - x).max(0.0);
        let height = (bottom - top).max(0.0);
        // wgpu viewport/scissor coordinates use a top-left origin, like WebGPU/D3D/Vulkan.
        let y = top;
        let mut overlay_time_ms = 0.0;
        let mut render_time_ms = 0.0;

        {
            let mut scene_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vela-editor-viewport"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &surface_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.018,
                            g: 0.026,
                            b: 0.039,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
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
            if width > 0.0 && height > 0.0 {
                scene_pass.set_viewport(x, y, width, height, 0.0, 1.0);
                scene_pass.set_scissor_rect(x as u32, y as u32, width as u32, height as u32);
                let editing = self.state.play_mode == PlayMode::Editing;
                let camera = if editing {
                    self.state.editor_camera()
                } else {
                    scene_camera(&self.state.scene).unwrap_or_else(|| self.state.editor_camera())
                };
                let aspect = width / height;
                let mut context = SceneRenderContext::from_scene(&self.state.scene, editing);
                context.shadows_enabled = self
                    .state
                    .project
                    .as_ref()
                    .map(|project| project.manifest().render.effective_values().shadows_enabled)
                    .unwrap_or(true);
                self.load_asset_meshes();
                self.load_authored_textures();
                let overlay_start = Instant::now();
                let overlay_lines = if editing {
                    self.selection_outlines()
                } else {
                    Vec::new()
                };
                self.scene_renderer.set_overlay_lines(
                    &self.gpu.device,
                    &self.gpu.queue,
                    &overlay_lines,
                );
                overlay_time_ms = overlay_start.elapsed().as_secs_f32() * 1_000.0;
                let instances = self.render_instances(&camera);
                let render_start = Instant::now();
                self.metrics = self.scene_renderer.render(
                    &mut scene_pass,
                    &self.gpu.device,
                    &self.gpu.queue,
                    &camera,
                    aspect,
                    &instances,
                    &context,
                );
                render_time_ms = render_start.elapsed().as_secs_f32() * 1_000.0;
            }
        }

        let clipped_primitives = self
            .egui_context
            .tessellate(output.shapes, output.pixels_per_point);
        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.surface_config.width, self.surface_config.height],
            pixels_per_point,
        };
        let mut textures_delta = output.textures_delta;
        for (id, image_delta) in textures_delta.set.drain() {
            for image_delta in image_delta {
                self.egui_renderer.update_texture(
                    &self.gpu.device,
                    &self.gpu.queue,
                    id,
                    &image_delta,
                );
            }
        }
        self.egui_renderer.update_buffers(
            &self.gpu.device,
            &self.gpu.queue,
            &mut encoder,
            &clipped_primitives,
            &screen_descriptor,
        );
        {
            let ui_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vela-editor-ui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &surface_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.egui_renderer.render(
                &mut ui_pass.forget_lifetime(),
                &clipped_primitives,
                &screen_descriptor,
            );
        }

        let frame_time = if self.frame_times.is_empty() {
            0.0
        } else {
            self.frame_times.iter().sum::<f32>() / self.frame_times.len() as f32
        };
        let performance = crate::state::PerformanceStats {
            frames_per_second: if frame_time > 0.0 {
                1_000.0 / frame_time
            } else {
                0.0
            },
            frame_time_milliseconds: frame_time,
            ui_time_milliseconds: ui_time_ms,
            render_time_milliseconds: render_time_ms,
            overlay_time_milliseconds: overlay_time_ms,
            draw_calls: self.metrics.draw_calls,
            shadow_draw_calls: self.metrics.shadow_draw_calls,
            triangles: self.metrics.triangles,
            instances: self.metrics.instances,
        };
        self.state.record_performance(performance);

        self.gpu.queue.submit([encoder.finish()]);
        self.gpu.queue.present(frame);
        Ok(())
    }

    fn load_asset_meshes(&mut self) {
        let Some(project) = self.state.project.as_ref() else {
            return;
        };
        let root = project.paths().root().to_path_buf();
        if self.loaded_project_root.as_ref() != Some(&root) {
            self.loaded_assets.clear();
            self.loaded_project_root = Some(root.clone());
        }
        let requested = self
            .state
            .scene
            .entities
            .values()
            .filter_map(|entity| {
                let Component::Mesh(mesh) = entity.components.get(&ComponentKind::Mesh)? else {
                    return None;
                };
                let asset = mesh.asset.as_ref()?;
                if self.loaded_assets.contains(asset) {
                    return None;
                }
                let (path_part, primitive_index) = split_asset_key(asset);
                let path = project.paths().resolve_existing(path_part);
                Some((asset.clone(), entity.id, path, primitive_index))
            })
            .collect::<Vec<_>>();
        for (asset, id, path, primitive_index) in requested {
            self.loaded_assets.insert(asset.clone());
            let result = path.map_err(anyhow::Error::from).and_then(|path| {
                let imported = load_gltf_primitive(&path, primitive_index)?;
                self.scene_renderer
                    .load_asset_mesh(&self.gpu.device, &asset, &imported.data);
                let mut bounds_min = Vec3::splat(f32::INFINITY);
                let mut bounds_max = Vec3::splat(f32::NEG_INFINITY);
                for vertex in &imported.data.vertices {
                    bounds_min = bounds_min.min(Vec3::from_array(vertex.position));
                    bounds_max = bounds_max.max(Vec3::from_array(vertex.position));
                }
                self.state.set_asset_bounds(&asset, bounds_min, bounds_max);
                let material = imported.material;
                let entries = [
                    ("base", material.texture, true),
                    ("normal", material.normal_texture, false),
                    ("orm", material.metallic_roughness_texture, false),
                    ("ao", material.occlusion_texture, false),
                    ("emissive", material.emissive_texture, true),
                ];
                let mut maps = MaterialTextures::default();
                for (role, texture, srgb) in entries {
                    let Some(texture) = texture else {
                        continue;
                    };
                    let key = format!("{role}-{}", texture_key(&root, &texture));
                    if let Some(parent) = Path::new(&key).parent() {
                        let _ = std::fs::create_dir_all(root.join(parent));
                    }
                    let _ = write_rgba_png(
                        &root.join(&key),
                        &texture.rgba,
                        texture.width,
                        texture.height,
                    );
                    if srgb {
                        self.scene_renderer.load_texture(
                            &self.gpu.device,
                            &self.gpu.queue,
                            &key,
                            &texture.rgba,
                            texture.width,
                            texture.height,
                        );
                    } else {
                        self.scene_renderer.load_data_texture(
                            &self.gpu.device,
                            &self.gpu.queue,
                            &key,
                            &texture.rgba,
                            texture.width,
                            texture.height,
                        );
                    }
                    match role {
                        "base" => maps.base_color = Some(key),
                        "normal" => maps.normal = Some(key),
                        "orm" => maps.metallic_roughness = Some(key),
                        "ao" => maps.occlusion = Some(key),
                        "emissive" => maps.emissive = Some(key),
                        _ => {}
                    }
                }
                self.state.set_imported_material_maps(
                    id,
                    material.base_color,
                    material.metallic_factor,
                    material.roughness_factor,
                    material.emissive_factor,
                    maps,
                );
                Ok(())
            });
            if let Err(error) = result {
                self.state.log(
                    crate::state::LogLevel::Error,
                    format!("Could not load mesh '{asset}' for entity {id}: {error}"),
                );
            }
        }
    }

    /// Uploads PNG textures referenced directly by authored Material components.
    fn load_authored_textures(&mut self) {
        let Some(project) = self.state.project.as_ref() else {
            return;
        };
        let root = project.paths().root().to_path_buf();
        let mut requested = Vec::new();
        for entity in self.state.scene.entities.values() {
            let Some(Component::Material(material)) =
                entity.components.get(&ComponentKind::Material)
            else {
                continue;
            };
            for (path, srgb, cutout) in [
                (&material.base_color_texture, true, material.alpha_cutout),
                (&material.normal_texture, false, false),
                (&material.metallic_roughness_texture, false, false),
                (&material.occlusion_texture, false, false),
                (&material.emissive_texture, true, false),
                (&material.splat_texture, false, false),
                (&material.layer1_texture, true, false),
                (&material.layer2_texture, true, false),
                (&material.layer3_texture, true, false),
            ] {
                if let Some(path) = path.as_ref()
                    && !self.scene_renderer.has_asset_texture(path)
                {
                    requested.push((path.clone(), srgb, cutout));
                }
            }
        }
        for (path, srgb, cutout) in requested {
            let resolved = root.join(&path).canonicalize().ok();
            let Some(resolved) = resolved.filter(|candidate| candidate.starts_with(&root)) else {
                self.state.log(
                    crate::state::LogLevel::Warning,
                    format!("Material texture '{path}' is missing or outside the project"),
                );
                continue;
            };
            if let Err(error) = self.scene_renderer.load_texture_file(
                &self.gpu.device,
                &self.gpu.queue,
                &path,
                &resolved,
                srgb,
                cutout,
            ) {
                self.state.log(
                    crate::state::LogLevel::Warning,
                    format!("Could not load material texture '{path}': {error}"),
                );
            }
        }
    }

    /// World-space bounding boxes around the selected nodes, drawn in the 3D overlay pass.
    fn selection_outlines(&self) -> Vec<OverlayLine> {
        const EDGES: [(usize, usize); 12] = [
            (0, 1),
            (1, 2),
            (2, 3),
            (3, 0),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 4),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ];
        const COLOR: [f32; 4] = [0.37, 0.86, 0.89, 1.0];
        let mut lines = Vec::new();
        for (id, min, max) in self.state.selection_local_bounds() {
            let Ok(world) = self.state.scene.world_transform(id) else {
                continue;
            };
            let corners = [
                Vec3::new(min.x, min.y, min.z),
                Vec3::new(max.x, min.y, min.z),
                Vec3::new(max.x, min.y, max.z),
                Vec3::new(min.x, min.y, max.z),
                Vec3::new(min.x, max.y, min.z),
                Vec3::new(max.x, max.y, min.z),
                Vec3::new(max.x, max.y, max.z),
                Vec3::new(min.x, max.y, max.z),
            ]
            .map(|point| world.transform_point3(point).to_array());
            for (start, end) in EDGES {
                lines.push(OverlayLine {
                    start: corners[start],
                    end: corners[end],
                    color: COLOR,
                });
            }
        }
        lines
    }

    fn render_instances(&self, camera: &Camera) -> Vec<RenderInstance> {
        let mut instances = Vec::new();
        for entity in self.state.scene.entities.values() {
            if !entity.visible {
                continue;
            }
            let Some(Component::Mesh(mesh)) = entity.components.get(&ComponentKind::Mesh) else {
                continue;
            };
            if !mesh.visible {
                continue;
            }
            let Ok(model) = self.state.scene.world_transform(entity.id) else {
                continue;
            };
            // Match the runtime's camera-relative culling so large imported scenes stay responsive.
            let (center, radius) = mesh
                .asset
                .as_deref()
                .and_then(|key| self.scene_renderer.mesh_bounds_sphere(key))
                .map(|(center, radius)| {
                    (
                        model.transform_point3(center),
                        radius * model.x_axis.length(),
                    )
                })
                .unwrap_or((model.w_axis.truncate(), 1.5));
            let to_instance = center - camera.position;
            let distance = to_instance.length();
            let is_grass = mesh
                .asset
                .as_deref()
                .is_some_and(|asset| asset.contains("grass"));
            let max_distance = if is_grass { 45.0 } else { 420.0 };
            if distance > max_distance + radius
                || (distance > 14.0 + radius
                    && to_instance.dot(camera.target - camera.position) < distance * 0.16 - radius)
            {
                continue;
            }
            let material = match entity.components.get(&ComponentKind::Material) {
                Some(Component::Material(material)) => material.clone(),
                _ => MaterialComponent::default(),
            };
            let selected = self.state.play_mode == PlayMode::Editing
                && self.state.selected_ids.contains(&entity.id);
            instances.push(RenderInstance {
                primitive: mesh.primitive,
                asset: mesh.asset.clone(),
                texture: material.base_color_texture.clone(),
                model,
                base_color: if selected {
                    [
                        material.base_color[0] * 0.7 + 0.18,
                        material.base_color[1] * 0.7 + 0.55,
                        material.base_color[2] * 0.7 + 0.58,
                        material.base_color[3],
                    ]
                } else {
                    material.base_color
                },
                metallic: material.metallic,
                roughness: material.roughness,
                emissive: if selected { 0.18 } else { 0.0 },
                cast_shadow: mesh.cast_shadow,
                maps: MaterialTextures {
                    base_color: material.base_color_texture.clone(),
                    normal: material.normal_texture.clone(),
                    metallic_roughness: material.metallic_roughness_texture.clone(),
                    occlusion: material.occlusion_texture.clone(),
                    emissive: material.emissive_texture.clone(),
                    splat: material.splat_texture.clone(),
                    layer1: material.layer1_texture.clone(),
                    layer2: material.layer2_texture.clone(),
                    layer3: material.layer3_texture.clone(),
                },
                emissive_factor: material.emissive_factor,
                splat_blend: material.splat_texture.is_some(),
                alpha_cutout: material.alpha_cutout,
                alpha_threshold: material.alpha_threshold,
            });
        }
        instances
    }

    fn poll_mcp_sessions(&mut self) {
        let mut finished = Vec::new();
        for (id, session) in &mut self.mcp_sessions {
            for event in session.poll() {
                match event {
                    McpEvent::Connecting => {
                        self.state
                            .mcp_status
                            .insert(id.clone(), McpStatus::Connecting);
                    }
                    McpEvent::Connected(capabilities) => {
                        self.state
                            .mcp_status
                            .insert(id.clone(), McpStatus::Connected);
                        self.state.mcp_capabilities.insert(id.clone(), capabilities);
                        self.state.log_mcp(format!("{id}: connected"));
                    }
                    McpEvent::Disconnected => {
                        self.state
                            .mcp_status
                            .insert(id.clone(), McpStatus::Disconnected);
                        self.state.mcp_capabilities.remove(id);
                        self.state.log_mcp(format!("{id}: disconnected"));
                        finished.push(id.clone());
                    }
                    McpEvent::Error(message) => {
                        self.state.mcp_status.insert(id.clone(), McpStatus::Error);
                        self.state.log_mcp(format!("{id}: {message}"));
                        finished.push(id.clone());
                    }
                }
            }
        }
        for id in finished {
            self.mcp_sessions.remove(&id);
        }
    }

    fn apply_mcp_requests(&mut self) {
        if let Some(id) = self.state.mcp_disconnect_request.take() {
            if let Some(session) = self.mcp_sessions.get(&id) {
                session.disconnect();
            }
            self.state
                .mcp_status
                .insert(id.clone(), McpStatus::Disconnected);
            self.state.mcp_capabilities.remove(&id);
        }
        if let Some(id) = self.state.mcp_connect_request.take() {
            if self.mcp_sessions.contains_key(&id) {
                return;
            }
            let config = self
                .state
                .preferences
                .mcp_servers
                .iter()
                .find(|server| server.id == id)
                .cloned();
            let Some(config) = config else {
                self.state
                    .log_mcp(format!("{id}: apply server settings before connecting"));
                return;
            };
            match McpSession::connect(&config) {
                Ok(session) => {
                    self.state
                        .mcp_status
                        .insert(id.clone(), McpStatus::Connecting);
                    self.mcp_sessions.insert(id, session);
                }
                Err(error) => {
                    self.state.mcp_status.insert(id.clone(), McpStatus::Error);
                    self.state.log_mcp(format!("{id}: {error}"));
                }
            }
        }
    }

    fn autosave_if_due(&mut self, now: Instant) {
        if !autosave_due(
            self.state.preferences.autosave_enabled,
            self.state.play_mode == PlayMode::Editing,
            self.state.dirty,
            self.state.project.is_some(),
            now.duration_since(self.last_autosave),
            self.state.preferences.autosave_interval_seconds,
        ) {
            return;
        }
        self.last_autosave = now;
        if let Err(error) = self.state.save_scene() {
            self.state
                .log(crate::state::LogLevel::Error, error.to_string());
        }
    }

    fn update_play_preview(&mut self) {
        if self.state.play_mode != PlayMode::Playing {
            return;
        }
        let (delta, forward, right, sprint, jump, look) = self.egui_context.input(|input| {
            use egui::Key;
            let dt = input.predicted_dt;
            let forward = (input.key_down(Key::W) as i32 - input.key_down(Key::S) as i32) as f32;
            let right = (input.key_down(Key::D) as i32 - input.key_down(Key::A) as i32) as f32;
            let sprint = input.modifiers.shift;
            let jump = input.key_pressed(Key::Space);
            let pointer_drag = input.pointer.secondary_down();
            let mouse = if pointer_drag {
                input.pointer.delta()
            } else {
                egui::Vec2::ZERO
            };
            let turn = (input.key_down(Key::ArrowRight) as i32
                - input.key_down(Key::ArrowLeft) as i32) as f32;
            let look = glam::Vec3::new(mouse.x * 0.003 + turn * dt * 1.8, mouse.y * 0.003, 0.0);
            (dt, forward, right, sprint, jump, look)
        });
        self.state
            .step_play_demo(delta, forward, right, sprint, jump, look);
    }
}

fn autosave_due(
    enabled: bool,
    editing: bool,
    dirty: bool,
    project_open: bool,
    elapsed: Duration,
    interval_seconds: u32,
) -> bool {
    enabled
        && editing
        && dirty
        && project_open
        && elapsed >= Duration::from_secs(interval_seconds.into())
}

fn presentation_mode(vsync: bool) -> wgpu::PresentMode {
    if vsync {
        wgpu::PresentMode::Fifo
    } else {
        wgpu::PresentMode::AutoNoVsync
    }
}

fn ui_pixels_per_point(scale_factor: f32, ui_scale: f32) -> f32 {
    let ui_scale = if ui_scale.is_finite() {
        ui_scale.clamp(0.5, 3.0)
    } else {
        1.0
    };
    scale_factor * ui_scale
}

fn texture_key(root: &Path, texture: &ImportedTexture) -> String {
    if let Some(source) = &texture.source_path
        && let Ok(relative) = source.strip_prefix(root)
    {
        return relative.to_string_lossy().replace('\\', "/");
    }
    PathBuf::from("assets")
        .join(&texture.key)
        .to_string_lossy()
        .replace('\\', "/")
}

fn create_depth_texture(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vela-editor-depth"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_presentation_mode_follows_project_vsync() {
        assert_eq!(presentation_mode(true), wgpu::PresentMode::Fifo);
        assert_eq!(presentation_mode(false), wgpu::PresentMode::AutoNoVsync);
    }

    #[test]
    fn ui_scale_combines_with_the_window_scale_factor_safely() {
        assert_eq!(ui_pixels_per_point(1.5, 2.0), 3.0);
        assert_eq!(ui_pixels_per_point(1.0, 0.25), 0.5);
        assert_eq!(ui_pixels_per_point(1.0, f32::NAN), 1.0);
    }

    #[test]
    fn autosave_only_runs_for_a_dirty_open_project_in_edit_mode() {
        assert!(autosave_due(
            true,
            true,
            true,
            true,
            Duration::from_secs(120),
            120
        ));
        assert!(!autosave_due(
            false,
            true,
            true,
            true,
            Duration::from_secs(120),
            120
        ));
        assert!(!autosave_due(
            true,
            false,
            true,
            true,
            Duration::from_secs(120),
            120
        ));
        assert!(!autosave_due(
            true,
            true,
            false,
            true,
            Duration::from_secs(120),
            120
        ));
        assert!(!autosave_due(
            true,
            true,
            true,
            false,
            Duration::from_secs(120),
            120
        ));
        assert!(!autosave_due(
            true,
            true,
            true,
            true,
            Duration::from_secs(119),
            120
        ));
    }
}
