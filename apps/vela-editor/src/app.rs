use crate::cull::{CullCache, CullCandidate, editor_reach};
use crate::state::{EditorState, PlayMode};
use crate::ui;
use anyhow::{Context, Result, anyhow};
use glam::Vec3;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vela_core::RenderSettings;
use vela_mcp::{McpEvent, McpSession, McpStatus};
use vela_renderer::{
    BackendPolicy, Camera, CameraProjection, GpuContext, HDR_FORMAT, ImportedTexture,
    InstanceBatch, MaterialTextures, OverlayLine, PointLight, PostProcessor, PostTarget,
    RenderInstance, RenderMetrics, SceneRenderContext, SceneRenderer, SpotLight,
    TerrainChunkStreamer, camera_from_entity, directional_light_from_entity, load_model_primitive,
    point_light_from_entity, split_asset_key, spot_light_from_entity, terrain_render_instance,
    write_rgba_png,
};
use vela_scene::{CameraControllerMode, Component, ComponentKind, LightType, MaterialComponent};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::PhysicalKey;
use winit::window::{CursorGrabMode, Window, WindowId};

/// What the editor was started with: the command-line options in one place.
#[derive(Clone, Debug, Default)]
pub struct EditorOptions {
    pub project_path: Option<PathBuf>,
    pub auto_play: bool,
    /// An offscreen capture: path and frames to render before writing it.
    pub capture: Option<(PathBuf, u32)>,
    /// Allow the software graphics adapter (no GPU).
    pub software: bool,
    /// The window's logical size, when the caller overrides the default.
    pub window_size: Option<(f32, f32)>,
    /// The workspace to apply after opening the project.
    pub workspace: Option<crate::state::Workspace>,
    /// The bottom dock tab to select after opening the project.
    pub bottom_tab: Option<vela_core::BottomDockTab>,
    /// The inspector tab to select after opening the project.
    pub inspector_tab: Option<vela_core::InspectorDockTab>,
    /// Start in borderless fullscreen (F11 toggles it at runtime).
    pub fullscreen: bool,
    /// Overrides the editor's UI scale (DPI testing).
    pub ui_scale: Option<f32>,
    /// Aim the editor viewport from the scene's first authored Camera entity,
    /// so imported scenes can be inspected from their original composition.
    pub use_scene_camera: bool,
    /// Asset folder to open in the browser (`res://` path without the scheme),
    /// for automated captures of thumbnail streaming in a specific folder.
    pub asset_dir: Option<String>,
    /// An in-process pointer gesture injected into egui on the live editor
    /// (captures and automated verification; no OS input is synthesized).
    pub ui_gesture: Option<UiGesture>,
}

/// A pointer gesture the editor injects into its own egui input for a capture.
///
/// The events travel through the same `RawInput` path as winit mouse input,
/// but are addressed from the painted widget rects (stable asset-card ids and
/// the viewport rect) so they do not depend on desktop focus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiGesture {
    /// Double-click the asset card at this project-relative `res://` path.
    DoubleClick(String),
    /// Drag the asset card at this path and release it over the viewport.
    DragToViewport(String),
}

/// Progress of an injected gesture across frames.
struct InjectedGestureRun {
    gesture: UiGesture,
    stage: u32,
    reported: bool,
}

impl InjectedGestureRun {
    fn new(gesture: UiGesture) -> Self {
        Self {
            gesture,
            stage: 0,
            reported: false,
        }
    }

    fn path(&self) -> &str {
        match &self.gesture {
            UiGesture::DoubleClick(path) | UiGesture::DragToViewport(path) => path,
        }
    }

    fn completion_stage(&self) -> u32 {
        match self.gesture {
            UiGesture::DoubleClick(_) => 5,
            UiGesture::DragToViewport(_) => 9,
        }
    }
}

/// One frame of pointer events for an injected gesture. `start` is the centre
/// of the target asset card, `target` the centre of the viewport (only used by
/// the drag). Returns no events once the gesture has completed.
fn injected_gesture_events(
    run: &mut InjectedGestureRun,
    start: egui::Pos2,
    target: egui::Pos2,
) -> Vec<egui::Event> {
    let mut events = Vec::new();
    if run.stage >= run.completion_stage() {
        return events;
    }
    let button = |pressed| egui::Event::PointerButton {
        pos: start,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    match run.gesture {
        UiGesture::DoubleClick(_) => {
            let event = match run.stage {
                0 => egui::Event::PointerMoved(start),
                1 => button(true),
                2 => button(false),
                3 => button(true),
                4 => button(false),
                _ => return events,
            };
            events.push(event);
            run.stage += 1;
        }
        UiGesture::DragToViewport(_) => {
            match run.stage {
                0 => events.push(egui::Event::PointerMoved(start)),
                1 => events.push(button(true)),
                2..=7 => {
                    let t = (run.stage - 1) as f32 / 6.0;
                    events.push(egui::Event::PointerMoved(start + (target - start) * t));
                }
                8 => events.push(egui::Event::PointerButton {
                    pos: target,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                }),
                _ => return events,
            }
            run.stage += 1;
        }
    }
    events
}

pub struct EditorApplication {
    app: Option<EditorApp>,
    options: EditorOptions,
    init_error: Option<anyhow::Error>,
}

impl EditorApplication {
    pub fn new(options: EditorOptions) -> Self {
        Self {
            app: None,
            options,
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
        let auto_play = self.options.auto_play;
        match pollster::block_on(EditorApp::new(event_loop, self.options.clone())) {
            Ok(mut app) => {
                if auto_play {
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
            if app.capture_done() {
                // A capture run is a test run: it must not rewrite the
                // user's saved layout or preferences.
                event_loop.exit();
            }
            if app.state.close_requested {
                app.state.save_preferences_now();
                event_loop.exit();
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(app) = &mut self.app else {
            return;
        };
        let interval = app.frame_interval();
        if interval.is_zero() {
            // The project asks for every frame the machine can deliver.
            event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);
            app.window.request_redraw();
            return;
        }
        // The editor draws every frame. Without a limit the event loop spins and the
        // graphics card is busy all the time, even while nobody is looking at the
        // viewport. The limit is the frame rate of the project, the same number the
        // runtime uses.
        let now = Instant::now();
        if now >= app.next_frame {
            app.next_frame = now + interval;
            app.window.request_redraw();
        }
        event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(app.next_frame));
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        // The mouse movement of a captured cursor never reaches the window, so it only
        // arrives as a device event. The play preview needs it to turn the camera.
        if let Some(app) = self.app.as_mut() {
            app.handle_device_event(event);
        }
    }
}

/// Turns a mouse movement into a camera movement.
///
/// The mouse reports its movement with the vertical axis pointing down, so the vertical
/// movement is negated: moving the mouse up turns the camera up. The horizontal axis
/// points to the right, so it is used as it is: moving the mouse right turns the
/// camera right.
fn look_from_mouse(mouse: egui::Vec2, sensitivity: f32, invert_y: bool) -> glam::Vec3 {
    let vertical = if invert_y { 1.0 } else { -1.0 };
    glam::Vec3::new(mouse.x * sensitivity, mouse.y * sensitivity * vertical, 0.0)
}

/// Whether the editor viewport takes the HDR + post path, mirroring the
/// runtime's look for the same project settings.
///
/// The runtime always renders into an HDR target and runs the shared post
/// pass: the project's `exposure` and `bloom_threshold`, and its
/// `bloom_intensity` when `bloom` is on (zero otherwise), drive the ACES
/// tone mapping, gamma and bloom. The editor keeps its older
/// direct-to-swapchain path — whose scene shader applies the scene
/// environment's own tone mapping — only when bloom is off, so projects
/// that never asked for post keep the exact look they had. An enabled
/// bloom with zero intensity still takes the post path, because the
/// runtime applies exposure and ACES there too; sending it direct would
/// silently keep the environment's tone mapping instead.
fn viewport_post_enabled(render: &RenderSettings) -> bool {
    render.bloom
}

/// The mouse state of the play-mode camera.
///
/// The play preview grabs the mouse, exactly like a game does, so the camera follows
/// the mouse without a button held down. The escape key releases the mouse, and a
/// click in the viewport grabs it again.
#[derive(Default)]
struct PlayMouse {
    /// Whether the mouse is currently captured by the play preview.
    captured: bool,
    /// Mouse movement in physical pixels that has not been applied to the camera yet.
    pending: egui::Vec2,
    /// The play mode the capture state belongs to, so entering and leaving play mode
    /// is detected even when the state changes between two frames.
    mode: Option<PlayMode>,
}

pub struct EditorApp {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    gpu: GpuContext,
    surface_config: wgpu::SurfaceConfiguration,
    depth_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,
    /// Multisample count of the scene renderer, from the project settings.
    msaa_samples: u32,
    /// The multisampled colour target the scene pass resolves from, when
    /// `msaa_samples > 1`. The depth texture above carries the same sample
    /// count, as the pipelines require. Unused in HDR/post mode, where the
    /// post target owns the multisampled HDR colour instead.
    msaa_color_texture: Option<wgpu::Texture>,
    msaa_color_view: Option<wgpu::TextureView>,
    /// Whether the scene renderer was built for the HDR target, so the
    /// viewport runs the shared post pass like the runtime instead of
    /// drawing straight to the swapchain. Decided by
    /// [`viewport_post_enabled`] from the project render settings; the
    /// renderer is rebuilt when that decision changes (a bloom toggle or
    /// opening another project), because the colour format it is built
    /// for is baked into its pipelines.
    viewport_hdr: bool,
    /// The shared post processor, created when HDR mode first becomes
    /// active and kept afterwards so toggling bloom back on is cheap.
    post_processor: Option<PostProcessor>,
    /// The HDR target sized to the whole surface, recreated on resize.
    post_target: Option<PostTarget>,
    scene_renderer: SceneRenderer,
    egui_context: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    state: EditorState,
    frame_times: VecDeque<f32>,
    last_frame: Instant,
    metrics: RenderMetrics,
    loaded_assets: HashSet<String>,
    /// Sidecars of instance batches, keyed by the project-relative source
    /// path in the scene file. `None` entries remember failed loads so a
    /// missing file is not re-read every frame.
    instance_batches: HashMap<String, Option<Arc<InstanceBatch>>>,
    loaded_project_root: Option<PathBuf>,
    /// Static project assets are uploaded once per project, not every frame.
    scene_assets_loaded: bool,
    last_autosave: Instant,
    mcp_sessions: HashMap<String, McpSession>,
    /// Cached world-space bounds, rebuilt only when the scene's entity set changes.
    cull_cache: CullCache,
    /// Camera-driven chunk LOD meshes of the `Terrain` components.
    terrain_streamer: TerrainChunkStreamer,
    /// The project root the terrain streamer's residency belongs to; a
    /// different project drops it so stale chunk meshes cannot be reused.
    terrain_project_root: Option<PathBuf>,
    /// The HDRI sky path last uploaded to the renderer.
    loaded_hdri: Option<String>,
    /// The scene lookups (play camera, sun) so large scenes are not rescanned every frame.
    scene_lookups: SceneLookups,
    /// The entities that changed since the last frame.
    ///
    /// The scene hands out the entities that changed once. The frame reads them
    /// here, so the cull cache and the scene lookups can both use them.
    frame_changes: vela_scene::ChangedEntities,
    /// The mouse of the play-mode camera.
    play_mouse: PlayMouse,
    /// The time of the next frame.
    next_frame: Instant,
    /// An offscreen frame capture, when the editor was started to take one.
    capture: Option<CaptureRequest>,
    /// An injected in-process pointer gesture, when one was requested.
    ui_gesture: Option<InjectedGestureRun>,
    /// Whether the window is in borderless fullscreen.
    fullscreen: bool,
}

/// An offscreen frame capture: the editor renders into its own texture -
/// never a screen grab of a presenting swapchain (docs/GPU_SAFETY.md) - and
/// writes a PNG after `frames_left` frames.
struct CaptureRequest {
    path: PathBuf,
    frames_left: u32,
    /// The texture and view, created on the first draw when the surface size
    /// is known.
    target: Option<(wgpu::Texture, wgpu::TextureView)>,
}

/// Entities resolved once per scene change instead of once per frame.
#[derive(Default)]
struct SceneLookups {
    /// The scene the lookups belong to.
    epoch: u64,
    play_camera: Option<vela_core::EntityId>,
    directional_light: Option<vela_core::EntityId>,
    point_lights: Vec<vela_core::EntityId>,
    spot_lights: Vec<vela_core::EntityId>,
}

/// What the cull of the editor needs to know about the camera.
struct DrawContext {
    /// Where the camera is.
    camera_position: Vec3,
    /// The direction the camera looks at, as a unit vector.
    forward: Vec3,
    /// How far the editor looks, in metres.
    reach: f32,
    /// How far vegetation cards are drawn, in metres (the far end of the
    /// thinning range; opaque objects follow `reach` instead).
    foliage_distance: f32,
}

impl EditorApp {
    pub async fn new(event_loop: &ActiveEventLoop, options: EditorOptions) -> Result<Self> {
        let EditorOptions {
            project_path,
            capture,
            software,
            window_size,
            workspace,
            bottom_tab,
            inspector_tab,
            fullscreen,
            ui_scale,
            use_scene_camera,
            asset_dir,
            ui_gesture,
            ..
        } = options;
        let mut state = EditorState::default();
        state.load_preferences();
        if let Some(scale) = ui_scale.filter(|scale| scale.is_finite() && *scale > 0.0) {
            state.preferences.ui_scale = scale;
        }
        if let Some(path) = project_path {
            state.open_project(&path).with_context(|| {
                format!("requested project could not be opened: {}", path.display())
            })?;
        }
        if use_scene_camera {
            let camera_id = state.scene.entities.values().find_map(|entity| {
                entity
                    .components
                    .contains_key(&ComponentKind::Camera)
                    .then_some(entity.id)
            });
            if let Some(authored) = camera_id.and_then(|id| camera_from_entity(&state.scene, id)) {
                let distance = 20.0_f32;
                let forward = (authored.target - authored.position).normalize_or_zero();
                let offset = -forward * distance;
                state.camera_target = authored.position + forward * distance;
                state.camera = crate::state::EditorCamera::Orbit {
                    yaw: offset.z.atan2(offset.x),
                    pitch: (offset.y / distance).clamp(-0.999, 0.999).asin(),
                    distance,
                };
                if let CameraProjection::Perspective {
                    vertical_fov_degrees,
                } = authored.projection
                {
                    state.camera_vertical_fov_degrees = vertical_fov_degrees;
                }
                log::info!(
                    "viewport from scene camera: position {:?}, forward {:?}, fov {:.1}",
                    authored.position,
                    forward,
                    state.camera_vertical_fov_degrees
                );
            }
        }
        if let Some(workspace) = workspace {
            state.apply_workspace(workspace);
        }
        if let Some(tab) = bottom_tab {
            state.set_bottom_tab(tab);
        }
        if let Some(tab) = inspector_tab {
            state.set_inspector_tab(tab);
        }
        if let Some(dir) = asset_dir {
            state.asset_grid_dir = dir;
        }
        let project_render = state
            .project
            .as_ref()
            .map(|project| project.manifest().render.effective_values())
            .unwrap_or_default();
        // An explicit software backend lets a machine without a GPU (or an
        // automated UI test on a CI runner) open the editor at all.
        let backend_policy: BackendPolicy = if software {
            BackendPolicy::Software
        } else {
            project_render.backend.into()
        };

        let attributes = Window::default_attributes()
            .with_title("CUBES Editor")
            .with_inner_size(winit::dpi::LogicalSize::new(
                window_size.map(|size| size.0).unwrap_or(1280.0),
                window_size.map(|size| size.1).unwrap_or(720.0),
            ))
            .with_min_inner_size(winit::dpi::LogicalSize::new(960.0, 600.0));
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .context("editor window could not be created")?,
        );
        if fullscreen {
            window.set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
        }
        // The refresh rate of the display, offered as a frame-rate cap in the
        // render settings. Read after the fullscreen switch, which may move
        // the window to another monitor.
        state.display_refresh_hz = window
            .current_monitor()
            .or_else(|| event_loop.primary_monitor())
            .and_then(|monitor| monitor.refresh_rate_millihertz())
            .map(|milli| (milli / 1000).max(1));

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
        // COPY_SRC lets the viewport rectangle be kept as the water's
        // reflection history for the next frame.
        surface_config.usage =
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        surface_config.present_mode =
            presentation_mode(project_render.vsync, &capabilities.present_modes);
        surface_config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
        surface_config.view_formats = vec![format];
        surface.configure(&gpu.device, &surface_config);

        let depth_format = wgpu::TextureFormat::Depth24Plus;
        // The editor renders with the project's sample count, like the
        // runtime: the scene pass draws into a multisampled colour+depth
        // pair and resolves into the swapchain view.
        let msaa_samples = match project_render.msaa_samples {
            2 => 2,
            4 => 4,
            _ => 1,
        };
        let (depth_texture, depth_view) = create_depth_texture(
            &gpu.device,
            size.width.max(1),
            size.height.max(1),
            depth_format,
            msaa_samples,
        );
        // Like the runtime, a project that enables bloom renders the scene
        // into an HDR target and runs the shared post pass; otherwise the
        // editor keeps its direct-to-swapchain path. The scene renderer's
        // colour format is baked into its pipelines (and decides whether
        // the scene shader skips its own tone mapping), so this is chosen
        // once here and only revisited by `rebuild_scene_renderer`.
        let viewport_hdr = viewport_post_enabled(&project_render);
        let (msaa_color_texture, msaa_color_view) = if msaa_samples > 1 && !viewport_hdr {
            let (texture, view) = create_msaa_color_texture(
                &gpu.device,
                size.width.max(1),
                size.height.max(1),
                format,
                msaa_samples,
            );
            (Some(texture), Some(view))
        } else {
            (None, None)
        };
        let shadow_resolution = project_render.shadow_resolution;
        let shadow_distance = project_render.shadow_distance;
        let scene_renderer = SceneRenderer::new(
            &gpu.device,
            &gpu.queue,
            if viewport_hdr { HDR_FORMAT } else { format },
            depth_format,
            shadow_resolution,
            shadow_distance,
            msaa_samples,
        );
        let post_processor = viewport_hdr.then(|| PostProcessor::new(&gpu.device, format));

        let egui_context = egui::Context::default();
        // Fira Sans/Mono with egui built-ins as fallback (ART_DIRECTION §3).
        // Installed once at startup; `design::apply` only restyles per frame.
        egui_context.set_fonts(crate::design::font_definitions());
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
        sync_ui_scale(&egui_context, ui_scale);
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
            msaa_samples,
            msaa_color_texture,
            msaa_color_view,
            viewport_hdr,
            post_processor,
            post_target: None,
            scene_renderer,
            egui_context,
            egui_state,
            egui_renderer,
            state,
            frame_times: VecDeque::with_capacity(240),
            last_frame: Instant::now(),
            metrics: RenderMetrics::default(),
            loaded_assets: HashSet::new(),
            instance_batches: HashMap::new(),
            loaded_project_root: None,
            scene_assets_loaded: false,
            last_autosave: Instant::now(),
            mcp_sessions: HashMap::new(),
            cull_cache: CullCache::default(),
            terrain_streamer: TerrainChunkStreamer::new(),
            terrain_project_root: None,
            loaded_hdri: None,
            scene_lookups: SceneLookups::default(),
            frame_changes: vela_scene::ChangedEntities::default(),
            play_mouse: PlayMouse::default(),
            next_frame: Instant::now(),
            capture: capture.map(|(path, frames)| CaptureRequest {
                path,
                frames_left: frames.max(1),
                target: None,
            }),
            ui_gesture: ui_gesture.map(InjectedGestureRun::new),
            fullscreen,
        })
    }

    /// Toggles borderless fullscreen (F11).
    fn toggle_fullscreen(&mut self) {
        self.fullscreen = !self.fullscreen;
        if self.fullscreen {
            self.window
                .set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
        } else {
            self.window.set_fullscreen(None);
        }
    }

    /// Whether a capture run has written its frame and can exit.
    pub fn capture_done(&self) -> bool {
        self.capture
            .as_ref()
            .is_some_and(|capture| capture.frames_left == 0)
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
            // F11 is the usual fullscreen key and no panel uses it.
            WindowEvent::KeyboardInput { event, .. }
                if event.state == winit::event::ElementState::Pressed
                    && event.physical_key
                        == winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::F11) =>
            {
                self.toggle_fullscreen();
                self.state.editor_fullscreen = self.fullscreen;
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
                        self.msaa_samples,
                    );
                    self.depth_texture = texture;
                    self.depth_view = view;
                    // The HDR target is surface-sized; drop it here and let
                    // the next draw recreate it at the new size, exactly
                    // like the depth and MSAA targets above.
                    self.post_target = None;
                    if self.msaa_samples > 1 && !self.viewport_hdr {
                        let (texture, view) = create_msaa_color_texture(
                            &self.gpu.device,
                            size.width,
                            size.height,
                            self.surface_config.format,
                            self.msaa_samples,
                        );
                        self.msaa_color_texture = Some(texture);
                        self.msaa_color_view = Some(view);
                    }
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

    /// Collects the mouse movement of a captured cursor.
    ///
    /// A locked cursor never moves over the window, so its movement only arrives as a
    /// device event. The play preview needs it to turn the camera.
    pub fn handle_device_event(&mut self, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event
            && self.play_mouse.captured
        {
            self.play_mouse.pending += egui::Vec2::new(delta.0 as f32, delta.1 as f32);
        }
    }

    /// Grabs the mouse for the play preview.
    ///
    /// A locked cursor stays in the window and hides the pointer, which is what a game
    /// expects. `Confined` is the fallback for platforms that refuse to lock.
    fn capture_play_mouse(&mut self) {
        if self.play_mouse.captured {
            return;
        }
        let grabbed = self.window.set_cursor_grab(CursorGrabMode::Locked).is_ok()
            || self
                .window
                .set_cursor_grab(CursorGrabMode::Confined)
                .is_ok();
        self.window.set_cursor_visible(!grabbed);
        self.play_mouse.captured = grabbed;
        self.play_mouse.pending = egui::Vec2::ZERO;
    }

    /// Gives the mouse back to the user.
    fn release_play_mouse(&mut self) {
        if !self.play_mouse.captured {
            return;
        }
        self.window.set_cursor_grab(CursorGrabMode::None).ok();
        self.window.set_cursor_visible(true);
        self.play_mouse.captured = false;
        self.play_mouse.pending = egui::Vec2::ZERO;
    }

    /// Keeps the mouse capture in step with the play mode.
    ///
    /// Entering play mode grabs the mouse, leaving it gives the mouse back, the escape
    /// key releases it while the game keeps running, and a click in the viewport grabs
    /// it again.
    fn sync_play_mouse(&mut self) {
        let mode = self.state.play_mode;
        if self.play_mouse.mode != Some(mode) {
            self.play_mouse.mode = Some(mode);
            self.play_mouse.pending = egui::Vec2::ZERO;
            match mode {
                PlayMode::Playing => self.capture_play_mouse(),
                PlayMode::Editing | PlayMode::Paused => self.release_play_mouse(),
            }
        }
        if mode != PlayMode::Playing {
            return;
        }
        // A script asked for the cursor (a menu) or for it to be captured.
        match self.state.play_cursor_request.take() {
            Some(true) => self.release_play_mouse(),
            Some(false) => self.capture_play_mouse(),
            None => {}
        }
        let controls = self.state.play_controls_rect;
        let (escape, click) = self.egui_context.input(|input| {
            let escape = input.key_pressed(egui::Key::Escape);
            let position = input.pointer.latest_pos();
            let over_controls =
                position.is_some_and(|point| controls.is_some_and(|rect| rect.contains(point)));
            let click = input.pointer.primary_pressed()
                && !over_controls
                && position.is_some_and(|point| self.state.viewport_rect.contains(point));
            (escape, click)
        });
        if escape {
            self.release_play_mouse();
        } else if click {
            self.capture_play_mouse();
        }
    }

    /// The limit of the editor, in frames per second.
    ///
    /// It is the frame rate of the project, the same number the runtime uses. Zero
    /// means that every frame the machine can deliver is drawn.
    fn frame_interval(&self) -> std::time::Duration {
        let target_fps = self
            .state
            .project
            .as_ref()
            .map(|project| project.manifest().render.target_fps)
            .unwrap_or(60);
        if target_fps == 0 {
            std::time::Duration::ZERO
        } else {
            std::time::Duration::from_secs_f64(1.0 / f64::from(target_fps))
        }
    }

    /// Rebuilds the scene renderer for the other colour path, after the
    /// project settings' bloom decision changed (a toggle in the project
    /// settings, or opening a project with the opposite decision).
    ///
    /// The colour format a renderer is built for is baked into its
    /// pipelines — and decides whether the scene shader tone maps itself
    /// or leaves linear HDR for the post pass — so the path cannot be
    /// flipped per frame. Everything uploaded into the old renderer
    /// (meshes and textures) is dropped with it; clearing the load
    /// caches makes this frame's asset loading upload them into the new
    /// one. The sample count deliberately stays the one chosen at
    /// startup, like it always has: the depth texture was created with
    /// it, and changing MSAA in the settings takes effect on restart,
    /// bloom or not.
    fn rebuild_scene_renderer(&mut self, hdr: bool, render: &RenderSettings) {
        self.scene_renderer = SceneRenderer::new(
            &self.gpu.device,
            &self.gpu.queue,
            if hdr {
                HDR_FORMAT
            } else {
                self.surface_config.format
            },
            wgpu::TextureFormat::Depth24Plus,
            render.shadow_resolution,
            render.shadow_distance,
            self.msaa_samples,
        );
        self.viewport_hdr = hdr;
        self.post_target = None;
        if hdr {
            if self.post_processor.is_none() {
                self.post_processor = Some(PostProcessor::new(
                    &self.gpu.device,
                    self.surface_config.format,
                ));
            }
            self.msaa_color_texture = None;
            self.msaa_color_view = None;
        } else if self.msaa_samples > 1 {
            let (texture, view) = create_msaa_color_texture(
                &self.gpu.device,
                self.surface_config.width.max(1),
                self.surface_config.height.max(1),
                self.surface_config.format,
                self.msaa_samples,
            );
            self.msaa_color_texture = Some(texture);
            self.msaa_color_view = Some(view);
        }
        self.loaded_assets.clear();
        self.instance_batches.clear();
        self.loaded_project_root = None;
        self.scene_assets_loaded = false;
    }

    /// Makes sure the HDR target exists at the size of the surface, like
    /// the runtime does: it is created on first use and recreated when
    /// the surface size no longer matches, independently of the resize
    /// handler having dropped it. The multisample colour the scene pass
    /// resolves from carries the project's sample count, the same value
    /// the depth texture was created with.
    fn ensure_post_target(&mut self) {
        if !self.viewport_hdr {
            return;
        }
        let width = self.surface_config.width.max(1);
        let height = self.surface_config.height.max(1);
        let needs_target = self.post_target.as_ref().is_none_or(|target| {
            let extents = target.hdr_view.texture().size();
            extents.width != width || extents.height != height
        });
        if needs_target && let Some(post_processor) = self.post_processor.as_ref() {
            let target =
                post_processor.create_target(&self.gpu.device, width, height, self.msaa_samples);
            self.post_target = Some(target);
        }
    }

    /// Feeds synthetic pointer events for the requested gesture into the
    /// `RawInput` egui-winit produced for this frame. Cards are addressed by
    /// their stable widget ids and the viewport by its painted rect, so the
    /// gesture starts only once the target exists on-screen and never depends
    /// on desktop focus.
    fn inject_ui_gesture(&mut self, raw_input: &mut egui::RawInput) {
        let Some(run) = self.ui_gesture.as_mut() else {
            return;
        };
        if run.stage >= run.completion_stage() {
            return;
        }
        let card = self
            .egui_context
            .read_response(crate::ui::asset_card_id(run.path()))
            .map(|response| response.rect);
        let Some(card) = card else {
            return;
        };
        if !card.is_positive()
            || raw_input
                .screen_rect
                .is_some_and(|screen| !screen.intersects(card))
        {
            return;
        }
        let start = card.center();
        let target = self.state.viewport_rect.center();
        raw_input
            .events
            .extend(injected_gesture_events(run, start, target));
    }

    /// Logs the settled outcome of an injected gesture once it has finished
    /// and the UI has processed its release frame.
    fn report_injected_gesture(&mut self) {
        let Some(run) = self.ui_gesture.as_mut() else {
            return;
        };
        if run.reported || run.stage < run.completion_stage() {
            return;
        }
        run.reported = true;
        match &run.gesture {
            UiGesture::DoubleClick(path) => {
                log::info!(
                    "injected ui gesture double-click:{path} complete (asset folder '{}', scene entities {})",
                    self.state.asset_grid_dir,
                    self.state.scene.entities.len()
                );
            }
            UiGesture::DragToViewport(path) => {
                let placed = self.state.selected.is_some_and(|id| {
                    matches!(
                        self.state
                            .scene
                            .entity(id)
                            .ok()
                            .and_then(|entity| entity.components.get(&ComponentKind::Mesh)),
                        Some(Component::Mesh(mesh)) if mesh.asset.as_deref() == Some(path.as_str())
                    )
                });
                log::info!(
                    "injected ui gesture drag:{path} complete (placed={placed}, scene entities {})",
                    self.state.scene.entities.len()
                );
            }
        }
    }

    pub fn draw(&mut self) -> Result<()> {
        // A device that was lost cannot be used any more. Drawing on it anyway would
        // submit work to a driver that has already given up, which turns a single
        // timeout into a cascade of them. The editor stops and says so instead.
        if self.gpu.is_device_lost() {
            self.state.device_lost = true;
            self.state.device_lost_reason = self.gpu.device_lost_reason();
            return Ok(());
        }
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_frame).as_secs_f32() * 1_000.0;
        self.last_frame = now;
        if elapsed > 0.0 && elapsed < 1_000.0 {
            if self.frame_times.len() == self.frame_times.capacity() {
                self.frame_times.pop_front();
            }
            self.frame_times.push_back(elapsed);
        }

        // A fullscreen request from the UI (the Game Settings checkbox).
        if let Some(request) = self.state.fullscreen_request.take()
            && request != self.fullscreen
        {
            self.toggle_fullscreen();
        }
        self.state.editor_fullscreen = self.fullscreen;
        self.update_play_preview(elapsed / 1000.0);
        // The animation timeline runs on the editor clock, so it also works while the
        // editor is not in play mode.
        self.state.advance_animation_timeline(elapsed);
        self.autosave_if_due(now);
        self.poll_mcp_sessions();
        self.apply_mcp_requests();
        self.apply_hot_reload();
        // The HDRI sky of the scene: uploaded once per path.
        let hdri_path = self.state.scene.sky_hdri.clone();
        if hdri_path != self.loaded_hdri {
            self.loaded_hdri = hdri_path.clone();
            if let (Some(path), Some(project)) = (hdri_path, self.state.project.as_ref()) {
                let root = project.paths().root().to_path_buf();
                match vela_renderer::decode_texture_file(&root.join(&path)) {
                    Ok((width, height, rgba)) => {
                        if self.scene_renderer.set_sky_hdri(
                            &self.gpu.device,
                            &self.gpu.queue,
                            width,
                            height,
                            &rgba,
                        ) {
                            self.state.log(
                                crate::state::LogLevel::Info,
                                format!("HDRI sky loaded: {path}"),
                            );
                        }
                    }
                    Err(error) => {
                        self.state.log(
                            crate::state::LogLevel::Warning,
                            format!("the HDRI sky '{path}' could not be loaded: {error}"),
                        );
                    }
                }
            }
        }
        let ui_scale = self
            .state
            .project
            .as_ref()
            .map(|project| project.manifest().render.ui_scale)
            .unwrap_or(1.0)
            * self.state.preferences.ui_scale;
        sync_ui_scale(&self.egui_context, ui_scale);
        let mut raw_input = self.egui_state.take_egui_input(&self.window);
        self.inject_ui_gesture(&mut raw_input);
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
        self.report_injected_gesture();
        if self.capture.is_none() {
            // A capture run must not rewrite the user's saved layout.
            self.state.save_preferences_if_dirty();
        }
        // The entities that changed since the last frame are collected once, after
        // the interface has had its say, so the cull cache and the scene lookups
        // can both use them.
        self.frame_changes = self.state.scene.take_changed_entities();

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
        // In capture mode the frame is drawn into an offscreen texture of the
        // same size and format and read back after the submit - never from the
        // swapchain (docs/GPU_SAFETY.md forbids screen grabs).
        if let Some(capture) = self.capture.as_mut()
            && capture.target.is_none()
        {
            let width = self.surface_config.width.max(1);
            let height = self.surface_config.height.max(1);
            let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vela-editor-capture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.surface_config.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            capture.target = Some((texture, view));
        }
        // The target is taken out of self while rendering: the passes hold
        // its view across calls that borrow self mutably.
        let capture_target = self
            .capture
            .as_mut()
            .and_then(|capture| capture.target.take());
        let target_view = capture_target
            .as_ref()
            .map(|(_, view)| view)
            .unwrap_or(&surface_view);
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

        if width > 0.0 && height > 0.0 {
            let editing = self.state.play_mode == PlayMode::Editing;
            let mut camera = if editing {
                self.state.editor_camera()
            } else {
                self.play_camera()
                    .unwrap_or_else(|| self.state.editor_camera())
            };
            let aspect = width / height;
            // The directional light is resolved once per scene change: scanning 114k entities
            // for it every frame was a measurable cost in the imported forest.
            let render_settings = self
                .state
                .project
                .as_ref()
                .map(|project| project.manifest().render.effective_values())
                .unwrap_or_default();
            // The edit-mode orbit camera carries a hardcoded 500 m far
            // plane (`EditorState::editor_camera`); left there it would
            // cap the viewport reach below the project's view distance
            // no matter what the setting says. Raise it to at least the
            // view distance so `editor_reach` gives the setting in edit
            // mode. Play mode keeps the scene camera's authored far
            // plane, which still caps the reach through the same min().
            if editing && render_settings.view_distance > camera.far {
                camera.far = render_settings.view_distance;
            }
            // The bloom decision is structural (see `rebuild_scene_renderer`):
            // when the settings now ask for the other path, rebuild before
            // anything is loaded into the renderer for this frame.
            let want_hdr = viewport_post_enabled(&render_settings);
            if want_hdr != self.viewport_hdr {
                self.rebuild_scene_renderer(want_hdr, &render_settings);
            }
            self.ensure_post_target();
            // The viewport display modes: GI off removes the ambient and sky
            // light, Lit off removes the sun, Shadows off skips the maps.
            let mut environment = self.state.scene.effective_environment();
            if !self.state.viewport_gi {
                environment.ambient_intensity = 0.0;
                environment.sky.ibl_intensity = 0.0;
            }
            let directional_light = if self.state.viewport_lit {
                self.directional_light()
                    .and_then(|id| directional_light_from_entity(&self.state.scene, id))
            } else {
                None
            };
            let context = SceneRenderContext {
                environment,
                directional_light,
                point_lights: self.point_lights(),
                spot_lights: self.spot_lights(),
                show_grid: editing && self.state.viewport_grid,
                shadows_enabled: render_settings.shadows_enabled && self.state.viewport_shadows,
                legacy_background: self.state.scene.environment.is_none(),
                ambient_occlusion: vela_renderer::AoSettings {
                    enabled: render_settings.ambient_occlusion,
                    radius: render_settings.ambient_occlusion_radius,
                    intensity: 1.0,
                },
                instance_distance: render_settings.instance_distance,
            };
            self.load_asset_meshes();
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
            // Material textures stream in with the instances that use them.
            self.ensure_instance_textures(&instances);
            let render_start = Instant::now();
            // The uniforms, the shadow maps and the buffer of the instances are made
            // ready before the picture is drawn.
            self.scene_renderer.prepare(
                &self.gpu.device,
                &self.gpu.queue,
                &camera,
                aspect,
                (self.surface_config.width, self.surface_config.height),
                &instances,
                &context,
            );
            if context.ambient_occlusion.enabled {
                self.scene_renderer.ensure_ambient_occlusion_targets(
                    &self.gpu.device,
                    self.surface_config.width,
                    self.surface_config.height,
                );
                // The occlusion is found in the same place as the picture, so that
                // the depth belongs to the image that is on the screen.
                self.scene_renderer.render_ambient_occlusion(
                    &mut encoder,
                    &self.gpu.device,
                    Some(vela_renderer::Viewport {
                        x,
                        y,
                        width,
                        height,
                    }),
                );
            } else if self.scene_renderer.frame_has_water() {
                // The occlusion is off, but the water still marches its
                // reflections against this frame's prepass depth (the
                // scene pass's own depth attachment cannot be sampled by
                // the pass writing it). Draw the depth alone — no search,
                // no blur — in the same viewport rectangle as the picture,
                // and make sure the reflection history exists at this
                // size, independently of the occlusion setting.
                self.scene_renderer.ensure_ssr_targets(
                    &self.gpu.device,
                    self.surface_config.width,
                    self.surface_config.height,
                );
                self.scene_renderer.render_depth_prepass(
                    &mut encoder,
                    Some(vela_renderer::Viewport {
                        x,
                        y,
                        width,
                        height,
                    }),
                );
            }
            render_time_ms = render_start.elapsed().as_secs_f32() * 1_000.0;
            // With multisampling the pass draws into the MSAA colour target
            // and resolves into the surface view; the depth texture carries
            // the same sample count. At one sample both are the surface.
            // In HDR mode the resolve lands in the single-sample HDR
            // texture the post pass reads instead, exactly like the
            // runtime, and the MSAA colour is the post target's own.
            let (scene_color_view, resolve_target) = if self.viewport_hdr {
                match self.post_target.as_ref() {
                    Some(target) => match target.msaa_view.as_ref() {
                        Some(view) => (view, Some(&target.hdr_view)),
                        None => (&target.hdr_view, None),
                    },
                    None => (target_view, None),
                }
            } else {
                match &self.msaa_color_view {
                    Some(view) => (view, Some(target_view)),
                    None => (target_view, None),
                }
            };
            let mut scene_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vela-editor-viewport"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: scene_color_view,
                    resolve_target,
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
            scene_pass.set_viewport(x, y, width, height, 0.0, 1.0);
            scene_pass.set_scissor_rect(x as u32, y as u32, width as u32, height as u32);
            self.metrics = self.scene_renderer.draw_scene(&mut scene_pass, &context);
            drop(scene_pass);
            if self.viewport_hdr
                && let (Some(post_processor), Some(target)) =
                    (self.post_processor.as_ref(), self.post_target.as_ref())
            {
                // The shared post pass, with the project's own values —
                // the same ones the runtime feeds it — confined to the
                // viewport rectangle. The HDR target is surface-sized and
                // the scene was drawn into it with the same viewport, so
                // the post shader's position-over-texture-size sampling
                // lands on the matching HDR pixels. The clear fills the
                // whole surface with the colour the direct path clears
                // to, so everything outside the rectangle (under the
                // panels) keeps that colour instead of stale contents.
                post_processor.set_params(
                    &self.gpu.queue,
                    render_settings.exposure,
                    render_settings.bloom_threshold,
                    if render_settings.bloom {
                        render_settings.bloom_intensity
                    } else {
                        0.0
                    },
                    self.surface_config.width,
                    self.surface_config.height,
                    // Light shafts are a runtime showcase effect; the editor
                    // viewport keeps its plain image.
                    ([0.5, 0.5], 0.0, 0.0),
                );
                let mut post_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("vela-editor-viewport-post"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target_view,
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
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                post_pass.set_viewport(x, y, width, height, 0.0, 1.0);
                post_pass.set_scissor_rect(x as u32, y as u32, width as u32, height as u32);
                post_processor.render(&mut post_pass, target);
            }
        }

        // The viewport rectangle just drawn becomes next frame's reflection
        // colour. This happens before the interface pass below, so panels
        // never appear in the water. In HDR mode the finished HDR frame is
        // the source, like in the runtime; the post pass and the interface
        // have not touched it, so the panels still stay out.
        if self.viewport_hdr {
            if let Some(target) = self.post_target.as_ref() {
                let source = target.hdr_view.texture().clone();
                self.scene_renderer.copy_ssr_history(
                    &mut encoder,
                    &source,
                    (x as u32, top as u32),
                    (width as u32, height as u32),
                );
            }
        } else {
            self.scene_renderer.copy_ssr_history(
                &mut encoder,
                &frame.texture,
                (x as u32, top as u32),
                (width as u32, height as u32),
            );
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
                    view: target_view,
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
        if let Some(capture) = self.capture.as_mut() {
            capture.target = capture_target;
        }

        // Read the offscreen frame back and write it when the last capture
        // frame is done.
        if let Some(capture) = self.capture.as_mut()
            && let Some((_, view)) = capture.target.as_ref()
        {
            let width = self.surface_config.width.max(1);
            let height = self.surface_config.height.max(1);
            match vela_renderer::capture_texture(
                &self.gpu.device,
                &self.gpu.queue,
                view,
                width,
                height,
            ) {
                Ok(captured) => {
                    capture.frames_left = capture.frames_left.saturating_sub(1);
                    if capture.frames_left == 0 {
                        match vela_renderer::write_rgba_png(
                            &capture.path,
                            &captured.pixels,
                            captured.width,
                            captured.height,
                        ) {
                            Ok(()) => {
                                log::info!("editor capture written to {}", capture.path.display())
                            }
                            Err(error) => {
                                log::error!("editor capture could not be written: {error}")
                            }
                        }
                    }
                }
                Err(error) => log::error!("editor capture failed: {error:?}"),
            }
        }
        Ok(())
    }

    /// Loads the sidecar of an instance batch, once per project, and returns
    /// it. A missing or invalid sidecar is logged and remembered as `None`
    /// so the frame does not retry the read.
    fn instance_batch(&mut self, source: &str) -> Option<Arc<InstanceBatch>> {
        if let Some(cached) = self.instance_batches.get(source) {
            return cached.clone();
        }
        let project = self.state.project.as_ref()?;
        let path = project.paths().root().join(source);
        let loaded = match InstanceBatch::load(&path) {
            Ok(batch) => {
                self.state.log(
                    crate::state::LogLevel::Info,
                    format!("Instance batch '{source}': {} instances", batch.len()),
                );
                Some(Arc::new(batch))
            }
            Err(error) => {
                self.state.log(
                    crate::state::LogLevel::Error,
                    format!("Instance batch '{source}' could not be loaded: {error}"),
                );
                None
            }
        };
        self.instance_batches
            .insert(source.to_owned(), loaded.clone());
        loaded
    }

    fn load_asset_meshes(&mut self) {
        let Some(root) = self
            .state
            .project
            .as_ref()
            .map(|project| project.paths().root().to_path_buf())
        else {
            return;
        };
        if self.loaded_project_root.as_ref() != Some(&root) {
            // The previous project's meshes and textures can never be drawn
            // again: drop them instead of holding their VRAM.
            self.scene_renderer.clear_asset_resources();
            self.loaded_project_root = Some(root.clone());
            self.loaded_assets.clear();
            self.instance_batches.clear();
            self.scene_assets_loaded = false;
        }
        if self.scene_assets_loaded {
            return;
        }
        // Group entities by asset: the forest has 114k entities but only ~8 unique GLBs. Each GLB
        // is imported exactly once and the resulting material is applied to every user.
        let mut users: HashMap<String, Vec<vela_core::EntityId>> = HashMap::new();
        for entity in self.state.scene.entities.values() {
            let Some(Component::Mesh(mesh)) = entity.components.get(&ComponentKind::Mesh) else {
                continue;
            };
            let Some(asset) = mesh.asset.as_ref() else {
                continue;
            };
            if self.loaded_assets.contains(asset) {
                continue;
            }
            users.entry(asset.clone()).or_default().push(entity.id);
        }
        // Pre-load the instance sidecars so culling can see their extents.
        let batch_sources: Vec<String> = self
            .state
            .scene
            .entities
            .values()
            .filter_map(
                |entity| match entity.components.get(&ComponentKind::Instances) {
                    Some(Component::Instances(instances)) if !instances.source.is_empty() => {
                        Some(instances.source.clone())
                    }
                    _ => None,
                },
            )
            .collect();
        for source in batch_sources {
            let _ = self.instance_batch(&source);
        }
        for (asset, entity_ids) in users {
            self.loaded_assets.insert(asset.clone());
            let (path_part, primitive_index) = split_asset_key(&asset);
            let Some(project) = self.state.project.as_ref() else {
                return;
            };
            let path = project.paths().resolve_existing(path_part);
            let result = path.map_err(anyhow::Error::from).and_then(|path| {
                self.import_asset(&asset, &path, primitive_index, &entity_ids, &root)
            });
            if let Err(error) = result {
                self.state.log(
                    crate::state::LogLevel::Error,
                    format!("Could not load mesh '{asset}': {error}"),
                );
            }
        }
        self.scene_assets_loaded = true;
    }

    /// Imports one GLB primitive and applies its material to every entity that uses the asset.
    fn import_asset(
        &mut self,
        asset: &str,
        path: &Path,
        primitive_index: usize,
        entity_ids: &[vela_core::EntityId],
        root: &Path,
    ) -> Result<()> {
        let imported = load_model_primitive(path, primitive_index)?;
        if !self
            .scene_renderer
            .load_asset_mesh(&self.gpu.device, asset, &imported.data)
        {
            anyhow::bail!("mesh '{asset}' was not uploaded because a GPU safety limit was reached");
        }
        let mut bounds_min = Vec3::splat(f32::INFINITY);
        let mut bounds_max = Vec3::splat(f32::NEG_INFINITY);
        for vertex in &imported.data.vertices {
            bounds_min = bounds_min.min(Vec3::from_array(vertex.position));
            bounds_max = bounds_max.max(Vec3::from_array(vertex.position));
        }
        self.state.set_asset_bounds(asset, bounds_min, bounds_max);
        // Batch prototype meshes draw at full detail by design; a LOD or an
        // impostor would discard exactly the geometry the importer worked to
        // keep.
        let is_batch_asset = entity_ids.iter().any(|id| {
            self.state
                .scene
                .entity(*id)
                .is_ok_and(|entity| entity.components.contains_key(&ComponentKind::Instances))
        });
        if is_batch_asset {
            return self.import_asset_material(imported, entity_ids, root);
        }
        // A front-on baked image of the asset for its far LOD.
        self.scene_renderer
            .bake_impostor(&self.gpu.device, &self.gpu.queue, asset, &imported.data);
        // Coarser LODs for the distance selection (skinned meshes keep
        // their base; tiny meshes are not worth it).
        if imported.skin.is_none() && imported.data.indices.len() >= 96 {
            for level in 1..=2 {
                let lod = vela_renderer::lod_mesh(&imported.data, level);
                if lod.indices.is_empty() || lod.indices.len() >= imported.data.indices.len() {
                    continue;
                }
                let key = vela_renderer::lod_asset_key(asset, level);
                let _ = self
                    .scene_renderer
                    .load_asset_mesh(&self.gpu.device, key, &lod);
            }
        }
        self.import_asset_material(imported, entity_ids, root)
    }

    /// Applies the imported skin, animation, morph targets and material to
    /// every entity using the asset. Shared by the regular import path and
    /// the instance-batch path.
    fn import_asset_material(
        &mut self,
        imported: vela_renderer::ImportedPrimitive,
        entity_ids: &[vela_core::EntityId],
        root: &Path,
    ) -> Result<()> {
        if let Some(skin) = imported.skin {
            for id in entity_ids {
                self.state
                    .adopt_skeletal_asset(*id, skin.skeleton.clone(), skin.clips.clone());
            }
        }
        if let Some(animation) = imported.animation {
            for id in entity_ids {
                self.state.adopt_object_animation(*id, animation.clone());
            }
        }
        if !imported.data.morph_weights.is_empty() {
            let weights = imported.data.morph_weights.clone();
            for id in entity_ids {
                self.state.set_morph_weights(*id, weights.clone());
            }
        }
        let Some(material) = imported.material else {
            // The glTF has no material of its own: the material authored in the scene
            // stays in charge. Applying the glTF default (white, fully metallic) would
            // wipe out authored materials such as the pond water.
            return Ok(());
        };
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
            let key = format!("{role}-{}", texture_key(root, &texture));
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
        for id in entity_ids {
            self.state.set_imported_material_maps(
                *id,
                material.base_color,
                material.metallic_factor,
                material.roughness_factor,
                material.emissive_factor,
                maps.clone(),
            );
        }
        Ok(())
    }

    /// Uploads PNG textures referenced directly by authored Material components.
    /// Uploads the material textures of the instances drawn this frame, each
    /// once: a texture streams in the first time something that uses it is
    /// visible, instead of the whole project being uploaded at startup.
    fn ensure_instance_textures(&mut self, instances: &[RenderInstance]) {
        let root = self
            .state
            .project
            .as_ref()
            .map(|project| project.paths().root().to_path_buf());
        let Some(root) = root else {
            return;
        };
        // Deduplicate: every grass card references the same handful of
        // textures, so the raw request list would contain hundreds of
        // thousands of identical entries.
        let mut seen: HashSet<String> = HashSet::new();
        let mut requested = Vec::new();
        for instance in instances {
            for (path, srgb, cutout) in [
                (
                    instance
                        .maps
                        .base_color
                        .as_ref()
                        .or(instance.texture.as_ref()),
                    true,
                    instance.alpha_cutout,
                ),
                (instance.maps.normal.as_ref(), false, false),
                (instance.maps.metallic_roughness.as_ref(), false, false),
                (instance.maps.occlusion.as_ref(), false, false),
                (instance.maps.emissive.as_ref(), true, false),
                (instance.maps.splat.as_ref(), false, false),
                (instance.maps.layer1.as_ref(), true, false),
                (instance.maps.layer2.as_ref(), true, false),
                (instance.maps.layer3.as_ref(), true, false),
            ] {
                if let Some(path) = path
                    && !self.scene_renderer.has_asset_texture(path)
                    && seen.insert(path.clone())
                {
                    requested.push((path.clone(), srgb, cutout));
                }
            }
        }
        for (path, srgb, cutout) in requested {
            let resolved = root.join(&path).canonicalize().ok();
            let Some(resolved) = resolved.filter(|candidate| candidate.starts_with(&root)) else {
                log::warn!("material texture '{path}' is missing or outside the project");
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
                log::warn!("could not load material texture '{path}': {error}");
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

    /// Rebuilds the cached scene lookups once per scene change.
    ///
    /// The forest has 113,703 entities and walking them for a camera and a light
    /// took almost a millisecond. The walk is only repeated when the change can
    /// have changed the answer: an entity was created or removed, or an entity
    /// that has a camera or a light was written to.
    ///
    /// The list of the changed entities is what drives this. An edit made by the
    /// inspector is seen by the next frame, which is soon enough for a camera
    /// and a light.
    fn refresh_scene_lookups(&mut self) {
        let epoch = self.state.scene_epoch();
        if self.scene_lookups.epoch == epoch && self.frame_changes.is_empty() {
            return;
        }
        // The entities that changed since the last time the scene was looked at.
        let changed = &self.frame_changes;
        let touched_camera_or_light = changed.all
            || changed.ids.iter().any(|id| {
                Some(*id) == self.scene_lookups.play_camera
                    || Some(*id) == self.scene_lookups.directional_light
                    || self.state.scene.entity(*id).is_ok_and(|entity| {
                        entity.components.contains_key(&ComponentKind::Camera)
                            || entity.components.contains_key(&ComponentKind::Light)
                    })
            });
        if !touched_camera_or_light {
            self.scene_lookups.epoch = epoch;
            return;
        }
        self.scene_lookups.play_camera = self
            .state
            .scene
            .entities
            .values()
            .find(|entity| {
                matches!(
                    entity.components.get(&ComponentKind::Camera),
                    Some(Component::Camera(camera))
                        if camera.controller == CameraControllerMode::FirstPerson
                )
            })
            .map(|entity| entity.id);
        self.scene_lookups.directional_light = self
            .state
            .scene
            .entities
            .values()
            .find(|entity| {
                matches!(
                    entity.components.get(&ComponentKind::Light),
                    Some(Component::Light(light)) if light.light_type == LightType::Directional
                )
            })
            .map(|entity| entity.id);
        self.scene_lookups.point_lights = self
            .state
            .scene
            .entities
            .values()
            .filter(|entity| {
                matches!(
                    entity.components.get(&ComponentKind::Light),
                    Some(Component::Light(light)) if light.light_type == LightType::Point
                )
            })
            .map(|entity| entity.id)
            .collect();
        self.scene_lookups.spot_lights = self
            .state
            .scene
            .entities
            .values()
            .filter(|entity| {
                matches!(
                    entity.components.get(&ComponentKind::Light),
                    Some(Component::Light(light)) if light.light_type == LightType::Spot
                )
            })
            .map(|entity| entity.id)
            .collect();
        self.scene_lookups.epoch = epoch;
    }

    /// The camera used while the editor is in play mode.
    fn play_camera(&mut self) -> Option<Camera> {
        self.refresh_scene_lookups();
        self.scene_lookups
            .play_camera
            .and_then(|id| camera_from_entity(&self.state.scene, id))
    }

    /// The scene's directional light, resolved without scanning the whole scene.
    fn directional_light(&mut self) -> Option<vela_core::EntityId> {
        self.refresh_scene_lookups();
        self.scene_lookups.directional_light
    }

    /// The scene's point lights, resolved from the cached ids. Their world
    /// positions are rebuilt here, so a moved light (or a moved parent)
    /// tracks without rescanning the scene.
    fn point_lights(&mut self) -> Vec<PointLight> {
        self.refresh_scene_lookups();
        self.scene_lookups
            .point_lights
            .iter()
            .filter_map(|id| point_light_from_entity(&self.state.scene, *id))
            .collect()
    }

    /// The scene's spot lights, resolved from the cached ids exactly like
    /// [`Self::point_lights`].
    fn spot_lights(&mut self) -> Vec<SpotLight> {
        self.refresh_scene_lookups();
        self.scene_lookups
            .spot_lights
            .iter()
            .filter_map(|id| spot_light_from_entity(&self.state.scene, *id))
            .collect()
    }

    /// Rebuilds the cached world-space bounds once per scene change. Without this the editor
    /// recomputed 114k matrices every frame, which dominated frame time at ~26 ms.
    ///
    /// The bounds of the meshes are only rebuilt for the entities that really changed.
    /// A rebuild of the whole forest took 18 ms, and the timeline writes the transform
    /// of the selected entity on every frame while it plays.
    fn refresh_cull_cache(&mut self) {
        let epoch = self.state.scene_epoch();
        let changed = &self.frame_changes;
        if self.cull_cache.epoch == epoch && changed.is_empty() {
            return;
        }
        // The entities that changed. A scene that was replaced has no cache at all,
        // so every entity is new.
        let mut cache = std::mem::take(&mut self.cull_cache);
        if cache.epoch != epoch || changed.all {
            // The cache belongs to another scene, or so many entities changed that
            // the list of them was dropped. Everything has to be built.
            let mut rebuilt = CullCache::new(epoch);
            for entity in self.state.scene.entities.values() {
                if let Some(candidate) = self.cull_candidate(entity.id) {
                    rebuilt.set(candidate);
                }
            }
            cache = rebuilt;
        } else {
            // Only the entities that changed have to be looked at again. The ones
            // that no longer have a mesh that is drawn are taken out of the cache.
            //
            // A child moves with its parent, so the bounds of everything below a
            // changed entity have to be rebuilt as well.
            let index = self.state.hierarchy_index();
            let mut touched: Vec<vela_core::EntityId> = Vec::new();
            for id in &changed.ids {
                touched.extend(index.with_descendants(*id));
            }
            for id in touched {
                match self.cull_candidate(id) {
                    Some(candidate) => cache.set(candidate),
                    None => cache.remove(id),
                }
            }
        }
        self.cull_cache = cache;
    }

    /// The world-space bounds of the mesh of an entity, if it has one that is drawn.
    fn cull_candidate(&self, id: vela_core::EntityId) -> Option<CullCandidate> {
        let entity = self.state.scene.entity(id).ok()?;
        if !entity.visible {
            return None;
        }
        let Some(Component::Mesh(mesh)) = entity.components.get(&ComponentKind::Mesh) else {
            return None;
        };
        if !mesh.visible {
            return None;
        }
        let model = self.state.scene.world_transform(entity.id).ok()?;
        let batch = match entity.components.get(&ComponentKind::Instances) {
            Some(Component::Instances(component)) => self
                .instance_batches
                .get(&component.source)
                .cloned()
                .flatten(),
            _ => None,
        };
        let (center, radius, is_grass) = if let Some(batch) = &batch {
            // The batch's bounds cover every instance; the per-instance
            // frustum test happens in the renderer.
            let (min, max) = batch.bounds();
            let center = (min + max) * 0.5;
            let radius = (max - min).length() * 0.5;
            let scale = model
                .x_axis
                .length()
                .max(model.y_axis.length())
                .max(model.z_axis.length());
            (model.transform_point3(center), radius * scale, false)
        } else {
            let (center, radius) = mesh
                .asset
                .as_deref()
                .and_then(|asset| self.scene_renderer.mesh_bounds_sphere(asset))
                .map(|(center, radius)| {
                    (
                        model.transform_point3(center),
                        radius * model.x_axis.length(),
                    )
                })
                .unwrap_or((model.w_axis.truncate(), 1.5));
            let is_grass = mesh
                .asset
                .as_deref()
                .is_some_and(|asset| asset.contains("grass"));
            (center, radius, is_grass)
        };
        Some(CullCandidate {
            id: entity.id,
            center,
            radius,
            is_grass,
        })
    }

    fn render_instances(&mut self, camera: &Camera) -> Vec<RenderInstance> {
        self.refresh_cull_cache();
        // Entities created after the project loaded may carry new batch
        // references; make sure they are resident before culling looks at
        // their bounds.
        let missing: Vec<String> = self
            .state
            .scene
            .entities
            .values()
            .filter_map(
                |entity| match entity.components.get(&ComponentKind::Instances) {
                    Some(Component::Instances(instances)) if !instances.source.is_empty() => {
                        Some(instances.source.clone())
                    }
                    _ => None,
                },
            )
            .filter(|source| !self.instance_batches.contains_key(source))
            .collect();
        for source in missing {
            let _ = self.instance_batch(&source);
        }
        let mut instances = Vec::new();
        // The direction the camera looks at. It has to be a unit vector: the cone test
        // below compares it with a distance, so a longer vector would cull less and
        // less. The orbit camera sits at a distance from its target, so the raw
        // difference is as long as the orbit distance.
        let forward = (camera.target - camera.position).normalize_or_zero();
        // The grid of the editor only looks at the meshes around the camera.
        // The reach is the project's view distance capped by the camera far
        // plane (`editor_reach`) — the same rule the runtime uses — and no
        // longer follows the orbit zoom, which used to cull everything past
        // 160 m at the default zoom. Zoom only moves the camera. The
        // selected entities are always drawn, so the user can see what
        // they picked.
        let render = self
            .state
            .project
            .as_ref()
            .map(|project| project.manifest().render.effective_values())
            .unwrap_or_default();
        let reach = editor_reach(camera.far, render.view_distance);
        let always: Vec<vela_core::EntityId> = if self.state.play_mode == PlayMode::Editing {
            self.state.selected_ids.iter().copied().collect()
        } else {
            Vec::new()
        };
        self.cull_cache.set_selected(&always);
        let mut context = DrawContext {
            camera_position: camera.position,
            forward,
            reach,
            foliage_distance: render.foliage_distance,
        };
        // The meshes of the cells around the camera. The cells are visited from
        // the middle outwards, so the meshes that are closest to the camera come
        // first.
        for slot in self.cull_cache.nearby_slots(camera.position, reach) {
            let Some(candidate) = self.cull_cache.candidate(slot) else {
                continue;
            };
            // The selected meshes are drawn at the end, whatever the reach is.
            if self.cull_cache.is_selected(slot) {
                continue;
            }
            if let Some(instance) =
                self.build_render_instance(&candidate, false, false, &mut context)
            {
                instances.push(instance);
            }
        }
        // The wide meshes, such as the ground of the forest, are drawn from
        // everywhere: they are one draw call and they hold the whole world.
        for &slot in self.cull_cache.wide_slots() {
            let Some(candidate) = self.cull_cache.candidate(slot) else {
                continue;
            };
            if self.cull_cache.is_selected(slot) {
                continue;
            }
            if let Some(instance) =
                self.build_render_instance(&candidate, false, true, &mut context)
            {
                instances.push(instance);
            }
        }
        // Live Play-mode particles ride along after the culled meshes.
        instances.extend(self.state.particle_render_instances());
        // Streamed terrain chunks of every Terrain component.
        self.append_terrain_instances(&mut instances, &context);
        // Ribbons of every Spline component.
        self.append_spline_instances(&mut instances, &context);
        // The selected meshes, even the ones that are outside the reach: the
        // user has to be able to see what they picked.
        for id in &always {
            let Some(candidate) = self.cull_cache.candidate_of(*id) else {
                continue;
            };
            if let Some(instance) =
                self.build_render_instance(&candidate, true, false, &mut context)
            {
                instances.push(instance);
            }
        }
        instances
    }

    /// Builds the instance of a mesh that is drawn.
    ///
    /// The mesh is dropped when it is behind the camera or too far away.
    /// Grass additionally uses the runtime's stable distance thinning, so the
    /// editor viewport and the game show the same population. A wide mesh,
    /// such as the ground, is always drawn.
    fn build_render_instance(
        &self,
        candidate: &CullCandidate,
        selected: bool,
        wide: bool,
        context: &mut DrawContext,
    ) -> Option<RenderInstance> {
        let to_instance = candidate.center - context.camera_position;
        // Grass is capped by the project's foliage distance (the far end
        // of the shared stable thinning) and never beyond the editor
        // reach; opaque objects follow the reach alone.
        let max_distance = if candidate.is_grass {
            context.foliage_distance.min(context.reach)
        } else {
            context.reach
        };
        if !wide
            && !selected
            && !vela_renderer::is_visible(
                to_instance,
                context.forward,
                candidate.radius,
                max_distance,
            )
        {
            return None;
        }
        if candidate.is_grass
            && !selected
            && !vela_renderer::keep_vegetation(
                candidate.id.raw(),
                (to_instance.length() - candidate.radius).max(0.0),
            )
        {
            return None;
        }
        let entity = match self.state.scene.entity(candidate.id) {
            Ok(entity) => entity,
            Err(_) => return None,
        };
        let Some(Component::Mesh(mesh)) = entity.components.get(&ComponentKind::Mesh) else {
            return None;
        };
        let Ok(model) = self.state.scene.world_transform(entity.id) else {
            return None;
        };
        let material = match entity.components.get(&ComponentKind::Material) {
            Some(Component::Material(material)) => material.clone(),
            _ => MaterialComponent::default(),
        };
        let instance_batch = match entity.components.get(&ComponentKind::Instances) {
            Some(Component::Instances(component)) => self
                .instance_batches
                .get(&component.source)
                .cloned()
                .flatten(),
            _ => None,
        };
        // The vegetation moves with the wind, in the editor as well as in the
        // runtime, so the viewport shows what the game will show.
        let wind_strength = self
            .state
            .project
            .as_ref()
            .map(|project| project.manifest().render.effective_values().wind_strength)
            .unwrap_or(1.0);
        // The material's sway flag decides first (full wind on flagged
        // primitive canopies too); unflagged materials keep the
        // asset-filename heuristic. The sway reaching the shader is also
        // the mark of a leaf for translucency. Primitives have no uploaded
        // height to normalise the bend by, so `wind_height_for` falls back
        // to the primitive shape's own height (asset meshes keep theirs).
        let wind =
            vela_renderer::wind_from_material(&material, mesh.asset.as_deref()) * wind_strength;
        let wind_height = vela_renderer::wind_height_for(
            mesh.asset.as_deref(),
            mesh.asset
                .as_deref()
                .and_then(|asset| self.scene_renderer.mesh_local_height(asset)),
            mesh.primitive,
            model.y_axis.length(),
        );
        let mut instance = RenderInstance {
            primitive: mesh.primitive,
            terrain: (mesh.primitive == vela_scene::PrimitiveKind::Terrain)
                .then(|| vela_renderer::TerrainMeshParams::from_mesh_component(mesh)),
            terrain_overrides: (!mesh.terrain_deltas.is_empty())
                .then(|| std::sync::Arc::from(mesh.terrain_deltas.as_slice())),
            // Distant meshes swap to a coarser LOD when one is uploaded.
            asset: mesh.asset.as_ref().map(|asset| {
                if instance_batch.is_some() {
                    // A batch draws its prototype at full detail, on
                    // purpose; LOD swaps would defeat the import.
                    return asset.clone();
                }
                let level = vela_renderer::lod_level_for_distance(
                    (candidate.center - context.camera_position)
                        .length()
                        .max(1.0),
                    candidate.radius,
                );
                for candidate_level in (1..=level).rev() {
                    let key = vela_renderer::lod_asset_key(asset, candidate_level);
                    if self.scene_renderer.has_asset_mesh(&key) {
                        return key;
                    }
                }
                asset.clone()
            }),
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
            emissive_color: if selected {
                [0.18, 0.18, 0.18]
            } else {
                [0.0; 3]
            },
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
            water: material.water,
            alpha_cutout: material.alpha_cutout,
            alpha_threshold: material.alpha_threshold,
            wind,
            wind_height,
            // The material's terrain_paint flag decides whether the scene
            // shader bands this surface by slope and sheet height.
            terrain_paint: vela_renderer::terrain_paint_from_material(&material),
            terrain_bands: [0.0; 2],
            joints: match entity.components.get(&ComponentKind::SkeletalAnimation) {
                Some(Component::SkeletalAnimation(animation)) => {
                    Some(std::sync::Arc::from(animation.joint_matrices()))
                }
                _ => None,
            },
            // Distant primitives swap to a decimated variant (asset meshes
            // pick their own by key).
            lod: vela_renderer::lod_level_for_distance(
                (candidate.center - context.camera_position)
                    .length()
                    .max(1.0),
                candidate.radius,
            ),
            billboard: false,
            morph_weights: match entity.components.get(&ComponentKind::MorphWeights) {
                Some(Component::MorphWeights(component)) => [
                    component.weight(0),
                    component.weight(1),
                    component.weight(2),
                    component.weight(3),
                ],
                _ => [0.0; 4],
            },
            instances: instance_batch,
        };
        // Past the last LOD, the baked impostor faces the camera as a single
        // cutout quad. Instance batches stay on their prototype instead.
        if let Some(asset) = &mesh.asset {
            if instance.instances.is_some() {
                return Some(instance);
            }
            let level = vela_renderer::lod_level_for_distance(
                (candidate.center - context.camera_position)
                    .length()
                    .max(1.0),
                candidate.radius,
            );
            let impostor = format!("impostor/{asset}");
            if level >= 2 && self.scene_renderer.has_asset_texture(&impostor) {
                instance.asset = None;
                instance.primitive = vela_scene::PrimitiveKind::Plane;
                instance.billboard = true;
                instance.maps.base_color = Some(impostor);
                instance.alpha_cutout = true;
                instance.alpha_threshold = 0.2;
                instance.cast_shadow = false;
            }
        }
        Some(instance)
    }

    /// Streams the chunk meshes of every `Terrain` component around the camera.
    ///
    /// The chunks ride the ordinary asset-mesh path: each visible chunk is one
    /// instance with an identity model (its geometry is already in world
    /// metres), so the scene pass, shadows and materials draw terrain like any
    /// other mesh. Entities sharing a source are streamed once.
    fn append_terrain_instances(
        &mut self,
        instances: &mut Vec<RenderInstance>,
        context: &DrawContext,
    ) {
        let Some(paths) = self
            .state
            .project
            .as_ref()
            .map(|project| project.paths().clone())
        else {
            return;
        };
        // Residency belongs to one project's files: a different project
        // (same vela:// names, other content) starts from nothing.
        if self.terrain_project_root.as_deref() != Some(paths.root()) {
            self.terrain_streamer.clear();
            self.terrain_project_root = Some(paths.root().to_path_buf());
        }
        let mut sources: Vec<(String, MaterialComponent, bool)> = Vec::new();
        let mut seen = HashSet::new();
        for entity in self.state.scene.entities.values() {
            if !entity.visible {
                continue;
            }
            let Some(Component::Terrain(terrain)) = entity.components.get(&ComponentKind::Terrain)
            else {
                continue;
            };
            if !terrain.visible || !seen.insert(terrain.source.clone()) {
                continue;
            }
            let material = match entity.components.get(&ComponentKind::Material) {
                Some(Component::Material(material)) => material.clone(),
                _ => MaterialComponent::default(),
            };
            sources.push((terrain.source.clone(), material, terrain.cast_shadow));
        }
        for (source, material, cast_shadow) in sources {
            // The editor keeps its own copy of every terrain it loaded for
            // the tools: stream that live copy so a sculpt shows at once.
            // Sources it never loaded stream from disk through the streamer.
            let frame = match self.state.terrain_storages.get(&source) {
                Some(storage) => {
                    let revision = self.state.terrain_revision(&source);
                    self.terrain_streamer.select_with_storage(
                        &source,
                        storage,
                        revision,
                        context.camera_position,
                        context.forward,
                        context.reach,
                    )
                }
                None => self.terrain_streamer.select(
                    &paths,
                    &source,
                    context.camera_position,
                    context.forward,
                    context.reach,
                ),
            };
            if let Some(splat) = &frame.splat {
                self.scene_renderer.load_data_texture(
                    &self.gpu.device,
                    &self.gpu.queue,
                    &splat.key,
                    &splat.rgba,
                    splat.width,
                    splat.height,
                );
            }
            if let Some(error) = frame.error {
                self.state.log(
                    crate::state::LogLevel::Error,
                    format!("Terrain '{source}': {error}"),
                );
            }
            for upload in &frame.uploads {
                let _ = self.scene_renderer.load_asset_mesh(
                    &self.gpu.device,
                    upload.key.clone(),
                    &upload.data,
                );
            }
            if !frame.evicted.is_empty() {
                self.scene_renderer.remove_asset_meshes(&frame.evicted);
            }
            for chunk in &frame.chunks {
                instances.push(terrain_render_instance(chunk, &material, cast_shadow));
            }
        }
    }

    /// Ribbons of every visible `Spline` component, uploaded by content and
    /// drawn through the ordinary asset-mesh path.
    fn append_spline_instances(
        &mut self,
        instances: &mut Vec<RenderInstance>,
        context: &DrawContext,
    ) {
        let splines: Vec<(
            vela_core::EntityId,
            vela_scene::SplineComponent,
            MaterialComponent,
        )> = self
            .state
            .scene
            .entities
            .values()
            .filter_map(|entity| {
                if !entity.visible {
                    return None;
                }
                let Some(Component::Spline(spline)) = entity.components.get(&ComponentKind::Spline)
                else {
                    return None;
                };
                if !spline.visible || spline.spline.points.len() < 2 {
                    return None;
                }
                let material = match entity.components.get(&ComponentKind::Material) {
                    Some(Component::Material(material)) => material.clone(),
                    _ => MaterialComponent::default(),
                };
                Some((entity.id, spline.clone(), material))
            })
            .collect();
        for (id, spline, material) in splines {
            let Ok(model) = self.state.scene.world_transform(id) else {
                continue;
            };
            // The ribbon is culled as one sphere around the curve.
            let mut minimum = glam::Vec3::splat(f32::INFINITY);
            let mut maximum = glam::Vec3::splat(f32::NEG_INFINITY);
            for point in &spline.spline.points {
                let world = model.transform_point3(*point);
                minimum = minimum.min(world);
                maximum = maximum.max(world);
            }
            let center = (minimum + maximum) * 0.5;
            let radius = (maximum - minimum).length() * 0.5 + spline.width;
            if !vela_renderer::is_visible(
                center - context.camera_position,
                context.forward,
                radius,
                context.reach,
            ) {
                continue;
            }
            let samples = ((spline.spline.length(256) / 0.5).ceil() as usize).clamp(8, 512);
            let key = vela_renderer::spline_ribbon_key(&spline.spline, spline.width, samples);
            if !self.scene_renderer.has_asset_mesh(&key) {
                let data = vela_renderer::spline_ribbon(&spline.spline, spline.width, samples);
                let _ = self
                    .scene_renderer
                    .load_asset_mesh(&self.gpu.device, key.clone(), &data);
            }
            instances.push(RenderInstance {
                asset: Some(key),
                model,
                texture: material.base_color_texture.clone(),
                base_color: material.base_color,
                metallic: material.metallic,
                roughness: material.roughness,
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
                alpha_cutout: material.alpha_cutout,
                alpha_threshold: material.alpha_threshold,
                ..RenderInstance::default()
            });
        }
    }

    /// Applies hot-reloaded project files: a changed texture or model is
    /// re-imported and re-uploaded under its existing renderer keys, and the
    /// script editor refreshes an open, clean script from disk.
    fn apply_hot_reload(&mut self) {
        for change in self.state.poll_asset_changes() {
            let vela_core::reload::FileChange::Changed(path) = change else {
                continue;
            };
            let Some(relative) = self.project_relative(&path) else {
                continue;
            };
            let extension = path
                .extension()
                .and_then(|extension| extension.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            match extension.as_str() {
                "png" | "jpg" | "jpeg" | "webp" => {
                    let Ok(decoded) = image::open(&path) else {
                        continue;
                    };
                    let rgba = decoded.to_rgba8();
                    let (width, height) = rgba.dimensions();
                    if self.scene_renderer.reload_texture(
                        &self.gpu.device,
                        &self.gpu.queue,
                        &relative,
                        &rgba,
                        width,
                        height,
                    ) {
                        self.state.log(
                            crate::state::LogLevel::Info,
                            format!("Hot reload: texture '{relative}'"),
                        );
                    }
                }
                "glb" | "gltf" | "obj" => {
                    let keys = self.scene_renderer.asset_mesh_keys_with_prefix(&relative);
                    for key in keys {
                        let (_, primitive_index) = vela_renderer::split_asset_key(&key);
                        let Ok(imported) =
                            vela_renderer::load_model_primitive(&path, primitive_index)
                        else {
                            continue;
                        };
                        if self.scene_renderer.reload_asset_mesh(
                            &self.gpu.device,
                            &key,
                            &imported.data,
                        ) {
                            self.state.log(
                                crate::state::LogLevel::Info,
                                format!("Hot reload: mesh '{key}'"),
                            );
                        }
                    }
                }
                "lua" => {
                    if self.state.script_path.as_deref() == Some(relative.as_str())
                        && self.state.script_source == self.state.script_saved_source
                        && let Ok(source) = std::fs::read_to_string(&path)
                    {
                        self.state.script_source = source.clone();
                        self.state.script_saved_source = source;
                        self.state.log(
                            crate::state::LogLevel::Info,
                            format!("Hot reload: script '{relative}'"),
                        );
                    }
                }
                _ => {}
            }
        }
    }

    /// The project-relative, forward-slash path of an absolute project file.
    fn project_relative(&self, path: &Path) -> Option<String> {
        let root = self.state.project.as_ref()?.paths().root();
        let relative = path.strip_prefix(root).ok()?;
        Some(relative.to_string_lossy().replace('\\', "/"))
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

    fn update_play_preview(&mut self, delta: f32) {
        self.sync_play_mouse();
        if self.state.play_mode != PlayMode::Playing {
            return;
        }
        let sensitivity = self.state.preferences.look_sensitivity;
        let invert_y = self.state.preferences.invert_look_y;
        let (frame_dt, forward, right, sprint, jump, turn) = self.egui_context.input(|input| {
            use egui::Key;
            let dt = input.predicted_dt;
            let forward = (input.key_down(Key::W) as i32 - input.key_down(Key::S) as i32) as f32;
            let right = (input.key_down(Key::D) as i32 - input.key_down(Key::A) as i32) as f32;
            let sprint = input.modifiers.shift;
            let jump = input.key_pressed(Key::Space);
            let turn = (input.key_down(Key::ArrowRight) as i32
                - input.key_down(Key::ArrowLeft) as i32) as f32;
            (dt, forward, right, sprint, jump, turn)
        });
        // A captured mouse reports its movement as device events. When the mouse is not
        // captured, dragging with a button held down still turns the camera.
        let mut mouse = self.play_mouse.pending;
        self.play_mouse.pending = egui::Vec2::ZERO;
        if !self.play_mouse.captured {
            mouse += self.egui_context.input(|input| {
                if input.pointer.primary_down() || input.pointer.secondary_down() {
                    input.pointer.delta()
                } else {
                    egui::Vec2::ZERO
                }
            });
        }
        // The mouse reports its movement with the vertical axis pointing down, so the
        // vertical movement is negated: moving the mouse up turns the camera up.
        let look = look_from_mouse(mouse, sensitivity, invert_y)
            + glam::Vec3::new(turn * frame_dt * 1.8, 0.0, 0.0);
        // The bodies of the scene move with the same world the runtime uses,
        // and its scripts run on the same inputs, before the demo character
        // steps. Write-back marks entities changed, so the caches follow.
        // A paused game keeps running its scripts (a menu is one) and stops
        // the world.
        if !self.state.play_paused {
            self.state.step_play_physics(delta);
        }
        let script_inputs = std::collections::BTreeMap::from([
            (
                "move".to_owned(),
                (forward * forward + right * right).sqrt(),
            ),
            ("move_forward".to_owned(), forward.abs()),
            ("move_right".to_owned(), right.abs()),
            ("sprint".to_owned(), if sprint { 1.0 } else { 0.0 }),
            ("jump".to_owned(), if jump { 1.0 } else { 0.0 }),
        ]);
        self.state.step_play_scripts(delta, &script_inputs);
        if !self.state.play_paused {
            self.state.step_play_skeletal_animations(delta);
            self.state
                .step_play_demo(delta, forward, right, sprint, jump, look);
        }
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

/// The swapchain present mode for the project's vsync setting.
///
/// `vsync: false` must not use `AutoNoVsync`: wgpu 30 resolves it to
/// `Immediate` first (wgpu-core `surface_config.rs` fallbacks are
/// `[Immediate, Mailbox, Fifo]`). Measured on this Windows/Vulkan
/// path (RTX 3060 Ti, wgpu 30.0.2): frames submit and present
/// successfully in `Immediate` and in explicit `Mailbox`, but the
/// window never composites them — it stayed blank white indefinitely
/// (Emerald Horizons / Dark Fantasy Village, both `vsync: false`).
/// `Fifo` and `FifoRelaxed` display correctly. So the no-vsync
/// choice is `FifoRelaxed` when the surface offers it (it only
/// tears when the app outruns the refresh, and the editor paces
/// itself to the project's target FPS anyway), else `Fifo`.
/// `Immediate` and `Mailbox` are never chosen.
fn presentation_mode(vsync: bool, supported: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    if vsync {
        wgpu::PresentMode::Fifo
    } else if supported.contains(&wgpu::PresentMode::FifoRelaxed) {
        wgpu::PresentMode::FifoRelaxed
    } else {
        wgpu::PresentMode::Fifo
    }
}

/// The editor's effective UI zoom: the project's UI scale times the user's
/// preference, clamped to a usable range. The monitor's native DPI is applied
/// by egui-winit, so this is a zoom factor, never a pixels-per-point value.
fn effective_ui_scale(ui_scale: f32) -> f32 {
    if ui_scale.is_finite() {
        ui_scale.clamp(0.5, 3.0)
    } else {
        1.0
    }
}

/// Keeps egui's zoom factor in step with the editor's UI scale.
///
/// egui 0.37 computes pixels-per-point as `zoom_factor * native_pixels_per_point`,
/// where the native factor comes from the window's scale factor and is owned by
/// egui-winit. Calling `Context::set_pixels_per_point(scale_factor * ui_scale)`
/// made egui divide by the *old* native factor and then multiplied by the new
/// native factor again, so on a 125/150 % display - and for one frame after
/// every DPI change - the whole interface was scaled twice. Only the zoom is
/// the editor's to set; egui-winit carries the monitor scale through every
/// frame and DPI transition.
pub(crate) fn sync_ui_scale(context: &egui::Context, ui_scale: f32) {
    let wanted = effective_ui_scale(ui_scale);
    if (context.zoom_factor() - wanted).abs() > f32::EPSILON {
        context.set_zoom_factor(wanted);
    }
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
    sample_count: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vela-editor-depth"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

fn create_msaa_color_texture(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    sample_count: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vela-editor-msaa-color"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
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
        use wgpu::PresentMode;
        assert_eq!(
            presentation_mode(true, &[PresentMode::Mailbox]),
            PresentMode::Fifo
        );
        // Regression (blank-white editor on vsync:false projects):
        // never AutoNoVsync (wgpu 30 resolves it to Immediate first)
        // and never Mailbox either — both submit+present fine on
        // Windows/Vulkan but never composite there. FifoRelaxed is
        // the no-vsync choice; without it, fall back to Fifo.
        assert_eq!(
            presentation_mode(
                false,
                &[
                    PresentMode::Immediate,
                    PresentMode::Mailbox,
                    PresentMode::Fifo
                ]
            ),
            PresentMode::Fifo
        );
        assert_eq!(
            presentation_mode(
                false,
                &[
                    PresentMode::Immediate,
                    PresentMode::Mailbox,
                    PresentMode::FifoRelaxed,
                    PresentMode::Fifo
                ]
            ),
            PresentMode::FifoRelaxed
        );
        assert_eq!(
            presentation_mode(false, &[PresentMode::Immediate, PresentMode::Fifo]),
            PresentMode::Fifo
        );
        assert_eq!(
            presentation_mode(false, &[PresentMode::FifoRelaxed, PresentMode::Fifo]),
            PresentMode::FifoRelaxed
        );
        assert_eq!(presentation_mode(false, &[]), PresentMode::Fifo);
    }

    #[test]
    fn viewport_post_follows_the_project_bloom_setting() {
        // The truth table the editor and the runtime now share: bloom on
        // means the HDR + post path (with the project's exposure,
        // threshold and intensity), bloom off keeps the direct path.
        let mut render = RenderSettings::default();
        assert!(!viewport_post_enabled(&render));
        render.bloom = true;
        assert!(viewport_post_enabled(&render));
        // Zero intensity still posts: the runtime applies exposure and
        // ACES even then, which the direct path would not.
        render.bloom_intensity = 0.0;
        assert!(viewport_post_enabled(&render));
        render.bloom = false;
        render.bloom_intensity = 0.6;
        assert!(!viewport_post_enabled(&render));
    }

    #[test]
    fn viewport_post_decision_uses_effective_preset_values() {
        // Named presets are expanded before the decision, exactly as the
        // runtime expands them: Balanced and up enable bloom, Legacy and
        // Low do not, and Custom keeps the stored values.
        for (preset, bloom) in [
            (vela_core::GraphicsPreset::Legacy, false),
            (vela_core::GraphicsPreset::Low, false),
            (vela_core::GraphicsPreset::Balanced, true),
            (vela_core::GraphicsPreset::High, true),
            (vela_core::GraphicsPreset::Ultra, true),
            (vela_core::GraphicsPreset::Cinematic, true),
        ] {
            let render = RenderSettings {
                preset,
                ..RenderSettings::default()
            }
            .effective_values();
            assert_eq!(viewport_post_enabled(&render), bloom, "{preset:?}");
        }
        let custom_on = RenderSettings {
            preset: vela_core::GraphicsPreset::Custom,
            bloom: true,
            ..RenderSettings::default()
        }
        .effective_values();
        assert!(viewport_post_enabled(&custom_on));
        let custom_off = RenderSettings {
            preset: vela_core::GraphicsPreset::Custom,
            bloom: false,
            ..RenderSettings::default()
        }
        .effective_values();
        assert!(!viewport_post_enabled(&custom_off));
    }

    /// One pass driven the way `egui_winit::State::take_egui_input` drives it:
    /// the viewport reports the monitor's native scale, the window is measured
    /// in physical pixels and converted to points with the current zoom and
    /// native scale. Returns the logical viewport rectangle egui used.
    fn winit_style_frame(
        context: &egui::Context,
        physical: egui::Vec2,
        native_scale: f32,
    ) -> egui::Rect {
        let pixels_per_point = context.zoom_factor() * native_scale;
        let mut viewports = egui::ViewportIdMap::default();
        viewports.insert(
            egui::ViewportId::ROOT,
            egui::ViewportInfo {
                native_pixels_per_point: Some(native_scale),
                ..Default::default()
            },
        );
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                physical / pixels_per_point,
            )),
            viewports,
            focused: true,
            ..Default::default()
        };
        let mut viewport = egui::Rect::NOTHING;
        let mut output = context.run_ui(input, |root| {
            viewport = root.ctx().viewport_rect();
        });
        output.textures_delta.clear();
        viewport
    }

    #[test]
    fn injected_gesture_events_run_double_click_and_drag_sequences() {
        let start = egui::pos2(10.0, 20.0);
        let target = egui::pos2(110.0, 80.0);

        let mut run = InjectedGestureRun::new(UiGesture::DoubleClick("assets".to_owned()));
        let mut kinds = Vec::new();
        while run.stage < run.completion_stage() {
            let events = injected_gesture_events(&mut run, start, target);
            assert_eq!(events.len(), 1);
            kinds.push(match &events[0] {
                egui::Event::PointerMoved(pos) => {
                    assert_eq!(*pos, start);
                    "move"
                }
                egui::Event::PointerButton {
                    pos, pressed: true, ..
                } => {
                    assert_eq!(*pos, start);
                    "down"
                }
                egui::Event::PointerButton {
                    pos,
                    pressed: false,
                    ..
                } => {
                    assert_eq!(*pos, start);
                    "up"
                }
                other => panic!("unexpected event {other:?}"),
            });
        }
        assert_eq!(kinds, ["move", "down", "up", "down", "up"]);
        assert!(injected_gesture_events(&mut run, start, target).is_empty());

        let mut run =
            InjectedGestureRun::new(UiGesture::DragToViewport("assets/hero.glb".to_owned()));
        let mut moves = Vec::new();
        let mut downs = 0;
        let mut ups = 0;
        while run.stage < run.completion_stage() {
            let events = injected_gesture_events(&mut run, start, target);
            assert_eq!(events.len(), 1);
            match &events[0] {
                egui::Event::PointerMoved(pos) => moves.push(*pos),
                egui::Event::PointerButton {
                    pos, pressed: true, ..
                } => {
                    assert_eq!(*pos, start);
                    downs += 1;
                }
                egui::Event::PointerButton {
                    pos,
                    pressed: false,
                    ..
                } => {
                    assert_eq!(*pos, target);
                    ups += 1;
                }
                other => panic!("unexpected event {other:?}"),
            }
        }
        assert_eq!((downs, ups), (1, 1));
        // Hover to the card, then six drag moves: the last lands on the
        // viewport centre, where the release (above) is delivered.
        assert_eq!(moves.len(), 7);
        assert_eq!(moves.first().copied(), Some(start));
        assert_eq!(moves.last().copied(), Some(target));
        assert_eq!(run.stage, run.completion_stage());
        assert_eq!(run.path(), "assets/hero.glb");
    }

    #[test]
    fn dpi_changes_do_not_double_apply_the_scale_factor() {
        let context = egui::Context::default();
        // Startup on a 150 % display with the editor at 100 %: egui-winit
        // reports native 1.5, the editor only owns zoom 1.0. The first frame
        // must already be 1.5 px/pt (the old set_pixels_per_point path applied
        // 1.5 x 1.5 = 2.25 on this frame).
        sync_ui_scale(&context, 1.0);
        let viewport = winit_style_frame(&context, egui::vec2(1920.0, 1080.0), 1.5);
        assert!((context.pixels_per_point() - 1.5).abs() < 1e-4);
        assert!((viewport.width() - 1280.0).abs() < 0.01, "{viewport:?}");
        assert!((viewport.height() - 720.0).abs() < 0.01, "{viewport:?}");
        // DPI change 150 % -> 200 % on the same 1280x720 logical window: the
        // very first frame after the change is 2.0, with no double-scaled jump.
        let viewport = winit_style_frame(&context, egui::vec2(2560.0, 1440.0), 2.0);
        assert!((context.pixels_per_point() - 2.0).abs() < 1e-4);
        assert!((viewport.width() - 1280.0).abs() < 0.01, "{viewport:?}");
        assert!((viewport.height() - 720.0).abs() < 0.01, "{viewport:?}");
        // DPI change down 200 % -> 125 % (1600x900 physical).
        let viewport = winit_style_frame(&context, egui::vec2(1600.0, 900.0), 1.25);
        assert!((context.pixels_per_point() - 1.25).abs() < 1e-4);
        assert!((viewport.width() - 1280.0).abs() < 0.01, "{viewport:?}");
        // Editor UI scale 1.5 on a 125 % display: 1.25 x 1.5 = 1.875 on the
        // first frame. The physical window stays 1600x900, so the screen is
        // 853.33x480 logical points (not the 1280x720 points of the 100 %
        // editor scale).
        sync_ui_scale(&context, 1.5);
        let viewport = winit_style_frame(&context, egui::vec2(1600.0, 900.0), 1.25);
        assert!((context.pixels_per_point() - 1.875).abs() < 1e-4);
        assert!((viewport.width() - 853.333).abs() < 0.05, "{viewport:?}");
        assert!((viewport.height() - 480.0).abs() < 0.05, "{viewport:?}");
        // And the zoom is stable on the following frame (no creep).
        let viewport = winit_style_frame(&context, egui::vec2(1600.0, 900.0), 1.25);
        assert!((context.pixels_per_point() - 1.875).abs() < 1e-4);
        assert!((viewport.width() - 853.333).abs() < 0.05, "{viewport:?}");
        // Invalid and out-of-range scales clamp to the same [0.5, 3.0] range.
        assert_eq!(effective_ui_scale(f32::NAN), 1.0);
        assert_eq!(effective_ui_scale(0.1), 0.5);
        assert_eq!(effective_ui_scale(9.0), 3.0);
    }

    #[test]
    fn moving_the_mouse_up_turns_the_camera_up() {
        // The mouse reports its movement with the vertical axis pointing down, so a
        // negative y means the mouse moved up, and the camera has to look up.
        let look = look_from_mouse(egui::Vec2::new(0.0, -100.0), 0.002, false);
        assert!(look.y > 0.0, "the camera must look up: {look:?}");
    }

    #[test]
    fn moving_the_mouse_right_turns_the_camera_right() {
        let look = look_from_mouse(egui::Vec2::new(100.0, 0.0), 0.002, false);
        assert!(look.x > 0.0, "the camera must turn right: {look:?}");
    }

    #[test]
    fn inverted_vertical_look_flips_the_camera() {
        let normal = look_from_mouse(egui::Vec2::new(0.0, -100.0), 0.002, false);
        let inverted = look_from_mouse(egui::Vec2::new(0.0, -100.0), 0.002, true);
        assert!(normal.y > 0.0);
        assert!(inverted.y < 0.0);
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
