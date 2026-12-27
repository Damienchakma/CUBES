mod controller;

use anyhow::{Context, Result, anyhow};
use controller::{FirstPersonController, world_to_local_transform};
use gilrs::{Axis as GilrsAxis, Button as GilrsButton, EventType as GilrsEvent, GamepadId, Gilrs};
use glam::{Quat, Vec2, Vec3};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vela_core::{EntityId, Project, RenderSettings};
use vela_input::{
    ActionKind, GamepadAxis, GamepadButton, InputMap, InputState, KeyboardKey, MouseButton,
};
use vela_physics::{EventKind, ScenePhysics};
use vela_renderer::{
    BackendPolicy, Camera, CameraProjection, GpuContext, ImportedTexture, InstanceBatch,
    MaterialTextures, PostProcessor, PostTarget, RenderInstance, RenderMetrics, SceneRenderContext,
    SceneRenderer, TerrainChunkStreamer, camera_from_entity, directional_light_from_entity,
    load_model_primitive, point_light_from_entity, split_asset_key, spot_light_from_entity,
    terrain_paint_from_material, terrain_render_instance, wind_from_material, wind_height_for,
    write_rgba_png,
};
use vela_scene::{
    CameraControllerMode, CharacterInput, CharacterState, CharacterTuning, Component,
    ComponentKind, FIRST_PERSON_EYE_HEIGHT, LightType, PrimitiveKind, Scene, TerrainParams,
    WaterVolumeComponent, advance_animation, effective_heightfield, eye_position,
    sample_heightfield, step_character,
};
use vela_scripting::{SceneScripts, ScriptEvent};
use winit::application::ApplicationHandler;
use winit::event::{
    DeviceEvent, ElementState, KeyEvent, MouseButton as WinitMouseButton, WindowEvent,
};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

struct RuntimeApplication {
    session: Option<RuntimeSession>,
    project_path: Option<PathBuf>,
    error: Option<anyhow::Error>,
    /// Benchmark mode, when the runtime was started with `--benchmark`.
    benchmark: Option<BenchmarkOptions>,
    /// Whether the window is shown. A hidden window keeps a benchmark free of
    /// compositor and present-mode noise, which is what the GPU-side numbers need.
    visible: bool,
}

impl RuntimeApplication {
    fn new(project_path: Option<PathBuf>, visible: bool) -> Self {
        Self {
            session: None,
            project_path,
            error: None,
            benchmark: None,
            visible,
        }
    }
}

impl ApplicationHandler for RuntimeApplication {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.session.is_some() || self.error.is_some() {
            return;
        }
        match pollster::block_on(RuntimeSession::new(
            event_loop,
            self.project_path.take(),
            self.visible,
        )) {
            Ok(mut session) => {
                if let Some(options) = self.benchmark.clone() {
                    // A benchmark measures the renderer's own throughput, so the frame limiter
                    // and the present-mode wait are removed. The reported frame rate is then
                    // the real one instead of the requested one.
                    session.frame_interval = Duration::ZERO;
                    session.render.vsync = false;
                    // The surface captured the present mode at creation, so
                    // flipping the flag alone left Fifo in place and every
                    // benchmark silently measured the refresh rate instead
                    // of the renderer. Reconfigure it for real.
                    let supported_modes = session
                        .surface
                        .get_capabilities(&session.gpu.adapter)
                        .present_modes;
                    session.surface_config.present_mode =
                        presentation_mode(session.render.vsync, &supported_modes);
                    session
                        .surface
                        .configure(&session.gpu.device, &session.surface_config);
                    if let (Some(position), Some(target)) =
                        (options.camera_position, options.camera_target)
                    {
                        session.camera_override = Some((
                            glam::Vec3::from_array(position),
                            glam::Vec3::from_array(target),
                            options.camera_fov,
                        ));
                    }
                    // A fixed animation time makes a capture reproducible: the waves and
                    // the wind are in the same place in every run.
                    session.renderer.set_animation_time(options.animation_time);
                    log::info!(
                        "benchmark mode: {} warm-up frames, {} measured frames",
                        options.warmup_frames,
                        options.frames
                    );
                    session.benchmark = Some(options);
                }
                self.session = Some(session);
            }
            Err(error) => {
                self.error = Some(error);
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
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let redraw = matches!(event, WindowEvent::RedrawRequested);
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                session.surface_config.width = size.width;
                session.surface_config.height = size.height;
                session
                    .surface
                    .configure(&session.gpu.device, &session.surface_config);
                let (texture, view) = create_depth_texture(
                    &session.gpu.device,
                    size.width,
                    size.height,
                    session.depth_format,
                    session.sample_count,
                );
                session.depth_texture = texture;
                session.depth_view = view;
            }
            WindowEvent::KeyboardInput { event, .. } => session.handle_keyboard(&event),
            WindowEvent::MouseInput { state, button, .. } => {
                session.handle_mouse_button(state, button);
            }
            WindowEvent::CursorMoved { position, .. } => {
                session
                    .input
                    .set_mouse_position(Vec2::new(position.x as f32, position.y as f32));
            }
            WindowEvent::Focused(false) => {
                session.input.clear_held();
                session.release_cursor();
            }
            _ => {}
        }
        if redraw && let Err(error) = session.draw() {
            log::error!("runtime draw failed: {error:#}");
            self.error = Some(error);
            event_loop.exit();
        }
        if session.device_lost {
            // The device is gone. The runtime stops instead of submitting to a driver
            // that has already given up, and says why.
            let reason = session
                .device_lost_reason
                .clone()
                .unwrap_or_else(|| "the graphics device was lost".to_owned());
            log::error!("the runtime stopped: {reason}");
            self.error = Some(anyhow::anyhow!("the graphics device was lost: {reason}"));
            event_loop.exit();
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if let DeviceEvent::MouseMotion { delta } = event
            && session.cursor_grabbed
        {
            session
                .input
                .add_mouse_delta(Vec2::new(delta.0 as f32, delta.1 as f32));
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // A hidden benchmark window may never be delivered a `RedrawRequested`
        // event (the operating system does not paint an invisible window), so
        // waiting for one stalls the benchmark: the frame counter is only
        // advanced by a successful draw. Drive those frames directly instead.
        // The loop stays bounded — `record_benchmark_frame` exits the process
        // once the warm-up and measured frames are done. Every other mode
        // (interactive play, and a visible benchmark) keeps requesting redraws
        // exactly as before, so idle behaviour there is unchanged.
        let drive_directly =
            should_drive_benchmark_frame_directly(self.benchmark.is_some(), self.visible);
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if drive_directly {
            if let Err(error) = session.draw() {
                log::error!("runtime draw failed: {error:#}");
                self.error = Some(error);
                event_loop.exit();
                return;
            }
            if session.device_lost {
                // As in `window_event`: the device is gone, so stop instead of
                // drawing on it forever without ever counting a frame.
                let reason = session
                    .device_lost_reason
                    .clone()
                    .unwrap_or_else(|| "the graphics device was lost".to_owned());
                log::error!("the runtime stopped: {reason}");
                self.error = Some(anyhow::anyhow!("the graphics device was lost: {reason}"));
                event_loop.exit();
            }
        } else {
            session.request_redraw();
        }
    }
}

/// Radius of the player capsule, in metres.
const PLAYER_RADIUS: f32 = 0.35;
/// Total height of the player capsule (feet to crown), in metres.
const PLAYER_HEIGHT: f32 = 1.8;
/// The fixed substep of the character integration, matching the physics
/// world's [`vela_physics::FIXED_DELTA`]: frame time is chopped into steps
/// of at most this length, and the capsule push-out runs after each one, so
/// a frame hitch cannot tunnel the player through a thin wall.
const CHARACTER_STEP: f32 = vela_physics::FIXED_DELTA;

/// One terrain entity as a ground surface, so a world position can be
/// sampled back to a surface height: either a legacy single-sheet terrain
/// primitive (its effective heightfield - generated heights plus sculpt
/// deltas, exactly what the renderer draws - through its world transform) or
/// chunked region storage from a `Terrain` component (already in world
/// metres).
enum TerrainSurface {
    Sheet {
        params: TerrainParams,
        heights: Vec<f32>,
        world: glam::Mat4,
        inverse: glam::Mat4,
    },
    Regions(vela_scene::TerrainStorage),
}

impl TerrainSurface {
    fn from_entity(scene: &Scene, id: EntityId, paths: &vela_core::ProjectPaths) -> Option<Self> {
        let entity = scene.entity(id).ok()?;
        if let Some(Component::Terrain(terrain)) = entity.components.get(&ComponentKind::Terrain) {
            return terrain.load_storage(paths).ok().map(Self::Regions);
        }
        let Component::Mesh(mesh) = entity.components.get(&ComponentKind::Mesh)? else {
            return None;
        };
        if mesh.primitive != PrimitiveKind::Terrain {
            return None;
        }
        let world = scene.world_transform(id).ok()?;
        let inverse = world.inverse();
        if !inverse.is_finite() {
            return None;
        }
        let params = mesh.terrain_params();
        let heights = effective_heightfield(&params, &mesh.terrain_deltas);
        Some(Self::Sheet {
            params,
            heights,
            world,
            inverse,
        })
    }

    /// The surface height at a world position, or `None` outside the sheet
    /// or the authored regions.
    ///
    /// The legacy sheet is two metres across in local space (see
    /// `MeshComponent::terrain_params`); the world transform carries it to
    /// landscape size, heights included.
    fn ground_height(&self, x: f32, z: f32) -> Option<f32> {
        if !x.is_finite() || !z.is_finite() {
            return None;
        }
        match self {
            Self::Sheet {
                params,
                heights,
                world,
                inverse,
            } => {
                let local = inverse.transform_point3(Vec3::new(x, 0.0, z));
                if local.x.abs() > 1.0 || local.z.abs() > 1.0 {
                    return None;
                }
                let height = sample_heightfield(params, heights, local.x, local.z);
                let surface = world.transform_point3(Vec3::new(local.x, height, local.z));
                surface.y.is_finite().then_some(surface.y)
            }
            Self::Regions(storage) => storage.covers(x, z).then(|| storage.world_height_at(x, z)),
        }
    }
}

struct RuntimeSession {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    gpu: GpuContext,
    surface_config: wgpu::SurfaceConfiguration,
    depth_texture: wgpu::Texture,
    depth_view: wgpu::TextureView,
    depth_format: wgpu::TextureFormat,
    /// The number of samples the scene pass uses; the depth buffer has to match it.
    sample_count: u32,
    renderer: SceneRenderer,
    project: Project,
    render: RenderSettings,
    scene: Scene,
    /// The scripts of the project, bound to the entities that ask for them.
    scripts: SceneScripts,
    input_map: InputMap,
    input: InputState,
    gamepad: Option<GamepadBackend>,
    camera_controller: Option<(EntityId, FirstPersonController)>,
    /// Shared first-person character physics, identical to the editor's Play mode.
    character: Option<CharacterState>,
    character_tuning: CharacterTuning,
    /// Cached first-person camera id so the 35k-entity scene is not rescanned every frame.
    camera_entity: Option<EntityId>,
    /// All authored material textures are loaded once, not scanned every frame.
    /// Original Unity heightmap (16-bit samples) used for first-person terrain collision.
    terrain_heights: Option<(usize, usize, Vec<u16>)>,
    /// Terrain entities as ground surfaces, sampled from their effective
    /// heightfields. Preferred over the legacy PNG heightmap above.
    terrain_surfaces: Vec<TerrainSurface>,
    /// The display-only egui context of the HUD overlay (objective text).
    egui_ctx: egui::Context,
    /// The egui wgpu renderer for the HUD pass over the swapchain.
    egui_renderer: egui_wgpu::Renderer,
    /// Water bodies declared by `WaterVolume` components, used for swimming.
    water_volumes: Vec<WaterVolumeComponent>,
    /// Entities that carry an animation component; they are updated every frame.
    animated_entities: Vec<EntityId>,
    /// Entities that carry a skeletal animation component; their joint
    /// palettes are rebuilt every frame.
    skeletal_entities: Vec<EntityId>,
    /// Spatial index of renderable entities; avoids scanning 100k+ entities each frame.
    /// The values are indices into `instance_cache`. Built as a hash map,
    /// then flattened into `mesh_grid_dense` below.
    mesh_grid: HashMap<(i32, i32), Vec<usize>>,
    /// The flattened grid: row-major cells of `mesh_grid_stride` columns
    /// starting at `mesh_grid_origin`. The per-frame walk indexes this array
    /// directly instead of hashing a cell key 729 times a frame.
    mesh_grid_dense: Vec<Vec<usize>>,
    mesh_grid_origin: (i32, i32),
    mesh_grid_stride: usize,
    /// Per-entity render data cached at startup, indexed by entity id. The scene is static
    /// during a runtime session, so materials, bounds and asset keys are resolved once instead of
    /// every frame.
    instance_cache: Vec<Option<CachedInstance>>,
    /// Terrain entities are indexed at the world origin and are always submitted.
    terrain_entities: Vec<EntityId>,
    /// Cached camera entity so the camera does not require a full scene scan every frame.
    active_camera: Option<EntityId>,
    /// Cached directional light so lighting does not require a full scene scan every frame.
    active_light: Option<EntityId>,
    /// Cached point light ids, resolved at load like `active_light`. Their
    /// world positions are rebuilt per frame from these ids, so a script
    /// moving a light still tracks; adding one mid-session does not.
    point_light_ids: Vec<EntityId>,
    /// Cached spot light ids, resolved and rebuilt like `point_light_ids`.
    spot_light_ids: Vec<EntityId>,
    /// Mesh assets are loaded once; the scene is static during a runtime session.
    mesh_assets_loaded: bool,
    /// The physics world of the session, with the bodies of the entities that
    /// carry a physics component. The same bridge drives the play mode of the
    /// editor, so the two move the bodies the same way.
    physics: ScenePhysics,
    /// Audio playback; silent with no output device, never a failure path.
    audio: vela_audio::AudioEngine,
    /// Entities carrying an `AudioSource`, resolved once at cache build.
    audio_voices: Vec<CachedVoice>,
    /// Entities carrying a particle emitter, resolved once at cache build.
    particle_emitters: Vec<(EntityId, vela_scene::ParticleSpec)>,
    /// Parent -> children index, rebuilt with the cache, so a moved parent
    /// refreshes its whole subtree (entity_mut only marks the parent).
    children_index: HashMap<EntityId, Vec<EntityId>>,
    /// Per-slot last-visited epoch for the render walk's dedup: an entity
    /// spanning several cells must be drawn once, not once per cell.
    /// Stamps beat a HashSet here — tens of thousands of inserts per frame
    /// measured slower than the cell lookups they replaced.
    seen_stamps: std::cell::RefCell<Vec<u32>>,
    seen_epoch: std::cell::Cell<u32>,
    /// Live particle simulations, one per emitter entity.
    particle_world: vela_scene::ParticleWorld,
    post: PostProcessor,
    post_target: Option<PostTarget>,
    /// Draws the resolved path-traced image into the HDR target, where the
    /// post pass tone-maps it like the rasterized scene.
    image_display: vela_renderer::ImageDisplay,
    /// The path-traced mode's decision state (the plan and the scene
    /// revision it belongs to). The trace pass runs the CPU fallback; the
    /// resolved image's display is wired with the GPU session.
    path_trace: PathTraceMode,
    /// The flattened scene the CPU fallback traces, with the content
    /// revision it was built from (rebuilt when the scene changes).
    path_trace_snapshot: Option<(u64, vela_scene::SceneSnapshot)>,
    cursor_grabbed: bool,
    /// Whether the graphics device was lost. The runtime stops drawing when it is.
    device_lost: bool,
    /// The reason the device was lost.
    device_lost_reason: Option<String>,
    /// The time since the game started, in seconds. The scripts see it.
    elapsed: f32,
    last_frame: Instant,
    /// The start of the previous frame, used to measure the frame period.
    last_frame_start: Instant,
    frame_interval: Duration,
    /// Staged-capture camera override (position, target, fov degrees).
    camera_override: Option<(Vec3, Vec3, Option<f32>)>,
    last_frame_request: Instant,
    last_report: Instant,
    report_frames: u32,
    report_metrics: RenderMetrics,
    /// CPU timings for the most recent frame, reported periodically.
    frame_cpu_ms: f32,
    cull_ms: f32,
    scene_submit_ms: f32,
    post_ms: f32,
    /// The running mean of the GPU frame time of the scene pass, in milliseconds, measured
    /// with a hardware timestamp query. Zero when the device does not support the query.
    gpu_frame_ms: f32,
    /// The running mean of the GPU time of the shadow pass, in milliseconds.
    gpu_shadow_ms: f32,
    /// The number of GPU timestamp samples behind `gpu_frame_ms`.
    gpu_frame_samples: u32,
    /// Wall-clock frame times in milliseconds, used to report average and 1% low frame rates.
    frame_times_ms: Vec<f32>,
    /// Benchmark mode, when the runtime was started with `--benchmark`.
    benchmark: Option<BenchmarkOptions>,
    /// Frames rendered so far in benchmark mode.
    benchmark_frames: u32,
    /// Whether the benchmark warm-up has finished.
    benchmark_warm: bool,
    loaded_assets: HashSet<String>,
    /// Instance batch sidecars, keyed by the project-relative source path.
    /// `None` entries remember failed loads so a missing file is not re-read.
    instance_batches: HashMap<String, Option<std::sync::Arc<InstanceBatch>>>,
    /// Camera-driven chunk LOD meshes of the `Terrain` components.
    terrain_streamer: TerrainChunkStreamer,
    /// Decoded HUD image element textures, by project-relative path.
    hud_textures: HashMap<String, egui::TextureHandle>,
    /// The focused HUD element for keyboard/gamepad menus.
    hud_focus: Option<EntityId>,
    /// The HUD's offscreen colour target, used when there is no swapchain
    /// frame to draw it into (a hidden capture or benchmark): the screenshot
    /// path composites it over the tone-mapped scene.
    hud_target: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// The navigation axis of the last frame, so a held stick steps once.
    hud_navigation: Vec2,
    /// The game save file scripts persist their values into.
    save_path: PathBuf,
    /// The HDRI sky path last uploaded to the renderer.
    loaded_hdri: Option<String>,
    /// File stamps of the project for hot reload (development convenience).
    file_watch: vela_core::reload::FileWatch,
    /// When the project was last polled for changed files.
    last_file_poll: Instant,
    /// A scene a script asked to load; applied after the frame.
    pending_scene: Option<String>,
    /// Whether the world step is paused (scripts and UI keep running).
    paused: bool,
    /// Ragdolls driven by the physics world, by entity.
    ragdolls: HashMap<EntityId, vela_physics::Ragdoll>,
    /// Standalone articulated XPBD ragdolls declared via `Component::Ragdoll`.
    articulated_ragdolls: Vec<ArticulatedRagdollInstance>,
}

/// One live articulated ragdoll instance bound to a scene entity.
struct ArticulatedRagdollInstance {
    entity: EntityId,
    ragdoll: vela_physics::ArticulatedRagdoll,
    color: [f32; 4],
    initial_impulse: Vec3,
    initial_impulse_delay: f32,
    impulse_fired: bool,
    elapsed: f32,
}

impl ArticulatedRagdollInstance {
    fn from_component(
        entity: EntityId,
        spec: &vela_scene::RagdollComponent,
        world: glam::Mat4,
    ) -> Self {
        let height = spec.height.clamp(0.4, 4.0);
        let mut ragdoll = vela_physics::ArticulatedRagdoll::humanoid(height, spec.ground_y);
        let pos = world.w_axis.truncate();
        ragdoll.translate(Vec3::new(pos.x, 0.0, pos.z));
        let mode = match spec.mode {
            vela_scene::RagdollComponentMode::Off => vela_physics::RagdollMode::Off,
            vela_scene::RagdollComponentMode::Passive => vela_physics::RagdollMode::Passive,
            vela_scene::RagdollComponentMode::Active => vela_physics::RagdollMode::Active,
        };
        ragdoll.set_mode(mode);
        Self {
            entity,
            ragdoll,
            color: spec.color,
            initial_impulse: Vec3::from_array(spec.initial_impulse),
            initial_impulse_delay: spec.initial_impulse_delay.max(0.0),
            impulse_fired: false,
            elapsed: 0.0,
        }
    }

    fn step(&mut self, delta: f32) {
        if delta <= 0.0 || self.ragdoll.mode() == vela_physics::RagdollMode::Off {
            return;
        }
        self.elapsed += delta;
        if !self.impulse_fired
            && self.elapsed >= self.initial_impulse_delay
            && self.initial_impulse.length_squared() > 1e-6
        {
            self.impulse_fired = true;
            let chest = 2.min(self.ragdoll.bodies().len().saturating_sub(1));
            self.ragdoll.apply_impulse(chest, self.initial_impulse);
        }
        self.ragdoll.step(delta);
    }

    fn push_render_instances(&self, out: &mut Vec<RenderInstance>) {
        for (index, body) in self.ragdoll.bodies().iter().enumerate() {
            let bone = &self.ragdoll.spec().bones[index];
            let is_head = bone.name == "head";
            let (primitive, scale) = if is_head {
                let r = bone.radius.max(0.06) * 1.15;
                (PrimitiveKind::Sphere, Vec3::splat(r))
            } else {
                (
                    PrimitiveKind::Cylinder,
                    Vec3::new(
                        bone.radius.max(0.02),
                        bone.half_length.max(0.02),
                        bone.radius.max(0.02),
                    ),
                )
            };
            out.push(RenderInstance {
                primitive,
                model: glam::Mat4::from_scale_rotation_translation(
                    scale,
                    body.rotation,
                    body.position,
                ),
                base_color: self.color,
                roughness: 0.55,
                metallic: 0.05,
                cast_shadow: true,
                ..RenderInstance::default()
            });
        }
    }
}

/// One `AudioSource` entity with its clip already decoded and registered.
struct CachedVoice {
    entity: EntityId,
    clip: String,
    volume: f32,
    bus: String,
    spatial: bool,
    looping: bool,
}

/// Render data for one static mesh entity, resolved once when the scene is loaded.
#[derive(Clone)]
struct CachedInstance {
    model: glam::Mat4,
    /// The bounding sphere centre in the mesh's own space, used when the entity moves.
    local_center: Vec3,
    center: Vec3,
    radius: f32,
    /// Radius in local (unscaled) units, so refreshes can recompute the
    /// world radius after a scale change instead of culling with a stale one.
    local_radius: f32,
    is_grass: bool,
    /// Live visibility, refreshed from the scene's change set so a script
    /// (or animation) can hide an entity the cache was built with visible.
    /// Entities hidden at load never enter the cache, so showing one again
    /// at runtime is not supported.
    visible: bool,
    primitive: PrimitiveKind,
    terrain: Option<vela_renderer::TerrainMeshParams>,
    terrain_deltas: Vec<f32>,
    asset: Option<String>,
    texture: Option<String>,
    base_color: [f32; 4],
    metallic: f32,
    roughness: f32,
    emissive_color: [f32; 3],
    emissive_factor: [f32; 3],
    cast_shadow: bool,
    maps: MaterialTextures,
    splat_blend: bool,
    water: bool,
    alpha_cutout: bool,
    alpha_threshold: f32,
    /// The sway of the top of the mesh in world metres; zero keeps it still.
    wind: f32,
    /// The world height of the mesh, used to normalise the wind.
    wind_height: f32,
    /// Paint this surface as terrain in the scene shader; threaded from
    /// the material's `terrain_paint` flag when the cache is built.
    terrain_paint: bool,
    /// The instance batch sidecar of the entity, when it has one.
    instances: Option<std::sync::Arc<InstanceBatch>>,
}

impl CachedInstance {
    /// Builds the renderer submission for this instance.
    fn to_render_instance(&self) -> RenderInstance {
        RenderInstance {
            primitive: self.primitive,
            terrain: self.terrain,
            terrain_overrides: (!self.terrain_deltas.is_empty())
                .then(|| std::sync::Arc::from(self.terrain_deltas.as_slice())),
            asset: self.asset.clone(),
            texture: self.texture.clone(),
            model: self.model,
            base_color: self.base_color,
            metallic: self.metallic,
            roughness: self.roughness,
            emissive_color: self.emissive_color,
            cast_shadow: self.cast_shadow,
            maps: self.maps.clone(),
            emissive_factor: self.emissive_factor,
            splat_blend: self.splat_blend,
            water: self.water,
            alpha_cutout: self.alpha_cutout,
            alpha_threshold: self.alpha_threshold,
            wind: self.wind,
            wind_height: self.wind_height,
            terrain_paint: self.terrain_paint,
            instances: self.instances.clone(),
            ..RenderInstance::default()
        }
    }
}

impl RuntimeSession {
    async fn new(
        event_loop: &ActiveEventLoop,
        project_path: Option<PathBuf>,
        visible: bool,
    ) -> Result<Self> {
        let root = project_path.unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let project = Project::open(&root).context("project could not be opened")?;
        let render = project.manifest().render.effective_values();
        let input_map = project.manifest().input_map.clone();
        let scene_path = project
            .paths()
            .resolve_existing(&project.manifest().main_scene)
            .context("main scene is missing")?;
        let scene = Scene::load(scene_path).context("main scene could not be loaded")?;

        let scripts = load_scripts(&project, &scene)?;

        let attributes = Window::default_attributes()
            .with_visible(visible)
            .with_title(format!("{} - CUBES", project.manifest().name))
            .with_inner_size(winit::dpi::LogicalSize::new(
                render.window_width.max(320),
                render.window_height.max(240),
            ));
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .context("runtime window could not be created")?,
        );
        let backend_policy: BackendPolicy = render.backend.into();
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = backend_policy.backends();
        descriptor.display = Some(Box::new(event_loop.owned_display_handle()));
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
            .ok_or_else(|| anyhow!("selected adapter is not compatible with the surface"))?;
        surface_config.format = format;
        surface_config.usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        surface_config.present_mode = presentation_mode(render.vsync, &capabilities.present_modes);
        surface_config.alpha_mode = wgpu::CompositeAlphaMode::Opaque;
        surface_config.view_formats = vec![format];
        surface.configure(&gpu.device, &surface_config);

        let depth_format = wgpu::TextureFormat::Depth24Plus;
        // Only 1, 2 and 4 samples are supported everywhere.
        let sample_count = match render.msaa_samples {
            2 => 2,
            4 => 4,
            _ => 1,
        };
        let (depth_texture, depth_view) = create_depth_texture(
            &gpu.device,
            size.width.max(1),
            size.height.max(1),
            depth_format,
            sample_count,
        );
        let renderer = SceneRenderer::new(
            &gpu.device,
            &gpu.queue,
            vela_renderer::HDR_FORMAT,
            depth_format,
            render.shadow_resolution,
            render.shadow_distance,
            sample_count,
        );
        let gamepad = match GamepadBackend::new() {
            Ok(gamepad) => Some(gamepad),
            Err(error) => {
                log::warn!("gamepad support is unavailable: {error}");
                None
            }
        };

        log::info!(
            "runtime graphics adapter: {} (requested backend: {})",
            gpu.report,
            backend_policy.as_str()
        );
        if gpu.report.is_software {
            log::warn!("software rendering is active; performance will be substantially lower");
        }
        let frame_interval = frame_interval(render.target_fps);
        let post = PostProcessor::new(&gpu.device, format);
        let egui_renderer = egui_wgpu::Renderer::new(
            &gpu.device,
            format,
            egui_wgpu::RendererOptions {
                msaa_samples: 1,
                depth_stencil_format: None,
                ..Default::default()
            },
        );
        // The world has to be built before the scene moves into the session.
        let physics = ScenePhysics::bind(&scene);
        let terrain_surfaces: Vec<TerrainSurface> = scene
            .entities
            .keys()
            .copied()
            .filter_map(|id| TerrainSurface::from_entity(&scene, id, project.paths()))
            .collect();
        // Built before the settings move into the session.
        let path_trace = PathTraceMode::new(render.path_trace_samples);
        let image_display =
            vela_renderer::ImageDisplay::new(&gpu.device, vela_renderer::HDR_FORMAT);
        let mut session = Self {
            window,
            surface,
            gpu,
            surface_config,
            depth_texture,
            depth_view,
            depth_format,
            sample_count,
            renderer,
            project,
            render,
            scene,
            scripts,
            input_map,
            input: InputState::default(),
            gamepad,
            camera_controller: None,
            character: None,
            character_tuning: CharacterTuning::default(),
            camera_entity: None,
            terrain_heights: None,
            terrain_surfaces,
            egui_ctx: egui::Context::default(),
            egui_renderer,
            water_volumes: Vec::new(),
            animated_entities: Vec::new(),
            skeletal_entities: Vec::new(),
            mesh_grid: HashMap::new(),
            mesh_grid_dense: Vec::new(),
            mesh_grid_origin: (0, 0),
            mesh_grid_stride: 0,
            instance_cache: Vec::new(),
            terrain_entities: Vec::new(),
            active_camera: None,
            active_light: None,
            point_light_ids: Vec::new(),
            spot_light_ids: Vec::new(),
            mesh_assets_loaded: false,
            physics,
            audio: vela_audio::AudioEngine::new(),
            audio_voices: Vec::new(),
            particle_emitters: Vec::new(),
            particle_world: vela_scene::ParticleWorld::new(),
            children_index: HashMap::new(),
            seen_stamps: std::cell::RefCell::new(Vec::new()),
            seen_epoch: std::cell::Cell::new(0),
            post,
            image_display,
            post_target: None,
            path_trace,
            path_trace_snapshot: None,
            cursor_grabbed: false,
            device_lost: false,
            device_lost_reason: None,
            elapsed: 0.0,
            last_frame: Instant::now(),
            last_frame_start: Instant::now(),
            frame_interval,
            camera_override: None,
            last_frame_request: Instant::now(),
            last_report: Instant::now(),
            report_frames: 0,
            report_metrics: RenderMetrics::default(),
            frame_cpu_ms: 0.0,
            cull_ms: 0.0,
            scene_submit_ms: 0.0,
            post_ms: 0.0,
            gpu_frame_ms: 0.0,
            gpu_shadow_ms: 0.0,
            gpu_frame_samples: 0,
            frame_times_ms: Vec::new(),
            benchmark: None,
            benchmark_frames: 0,
            benchmark_warm: false,
            loaded_assets: HashSet::new(),
            instance_batches: HashMap::new(),
            terrain_streamer: TerrainChunkStreamer::new(),
            hud_textures: HashMap::new(),
            hud_focus: None,
            hud_target: None,
            hud_navigation: Vec2::ZERO,
            save_path: root.join(".vela").join("save.json"),
            loaded_hdri: None,
            file_watch: vela_core::reload::FileWatch::new(),
            last_file_poll: Instant::now(),
            pending_scene: None,
            paused: false,
            ragdolls: HashMap::new(),
            articulated_ragdolls: Vec::new(),
        };
        // The scripts start once the scene is in the session, so a script that
        // changes its entity changes the entity the game runs with. Their
        // events are handled after the cache and camera exist below, so an
        // `on_start` sound finds its clip registered and its listener set.
        // Saved values from the last run are visible to `vela.load` first.
        session.enter_scene()?;
        Ok(session)
    }

    /// (Re)builds everything that depends on the current scene - scripts,
    /// terrain ground, the instance cache and the cached camera/light ids -
    /// after a load or a scene change. The window and GPU resources stay.
    fn enter_scene(&mut self) -> Result<()> {
        let root = self.project.paths().root().to_path_buf();
        self.terrain_heights = None;
        let height_path = root.join("assets/terrain_height.png");
        if let Ok(decoded) = image::open(&height_path) {
            let image = decoded.to_luma16();
            let (width, height) = image.dimensions();
            self.terrain_heights = Some((width as usize, height as usize, image.as_raw().clone()));
            log::info!("loaded terrain heightmap {width}x{height} for ground collision");
        }
        self.terrain_surfaces = self
            .scene
            .entities
            .keys()
            .copied()
            .filter_map(|id| TerrainSurface::from_entity(&self.scene, id, self.project.paths()))
            .collect();
        self.terrain_streamer.clear();
        // The meshes and textures of the new scene are loaded again; the old
        // ones can never be drawn and are dropped.
        self.renderer.clear_asset_resources();
        // The file watch belongs to the content being played.
        self.file_watch.clear();
        self.last_file_poll = Instant::now();
        self.mesh_assets_loaded = false;
        self.loaded_assets.clear();
        self.instance_batches.clear();
        // The cache is indexed directly by entity id: a hash lookup per candidate was a
        // measurable cost when tens of thousands of candidates are tested every frame.
        self.build_instance_cache();
        // The camera and the sun are resolved once: scanning 114k entities per frame for them
        // was a large part of the frame cost.
        self.active_camera = self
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
            .map(|entity| entity.id)
            .or_else(|| {
                self.scene
                    .entities
                    .values()
                    .find(|entity| entity.components.contains_key(&ComponentKind::Camera))
                    .map(|entity| entity.id)
            });
        self.active_light = self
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
        self.point_light_ids = self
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
        self.spot_light_ids = self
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
        // The scene's meshes are imported before the scripts start, so an
        // on_start script already sees the components of its assets (a
        // skeleton, blend shapes).
        self.load_asset_meshes();
        self.build_instance_cache();
        self.scripts = load_scripts(&self.project, &self.scene)?;
        let saved = vela_core::read_save(&self.save_path);
        self.scripts.set_save_data(saved);
        let start_events = self.scripts.start(&mut self.scene);
        if has_first_person_camera(&self.scene) {
            self.grab_cursor();
        }
        self.handle_script_events(start_events);
        Ok(())
    }

    /// Instantiates a prefab scene from the project into the running scene.
    fn spawn_prefab(&mut self, path: &str, position: [f32; 3]) -> Result<()> {
        let resolved = self
            .project
            .paths()
            .resolve_existing(path)
            .context("the prefab path is outside the project")?;
        let prefab = Scene::load(resolved).context("the prefab could not be loaded")?;
        let root =
            vela_scene::append_prefab(&mut self.scene, &prefab, None, Vec3::from_array(position))
                .context("the prefab has no root entity")?;
        log::info!("spawned prefab '{path}' as entity {root}");
        Ok(())
    }

    /// Loads another scene of the project into the running session (a level
    /// change or a menu). The next frame uses it.
    fn switch_scene(&mut self, path: &str) -> Result<()> {
        let resolved = self
            .project
            .paths()
            .resolve_existing(path)
            .context("the scene path is outside the project")?;
        let mut scene = Scene::load(resolved).context("the scene could not be loaded")?;
        // Nested scenes are baked at play time; the editor keeps the links
        // while editing, so the file stays the source of truth.
        let project = &self.project;
        let mut loader = |path: &str| {
            project
                .paths()
                .resolve_existing(path)
                .ok()
                .and_then(|resolved| Scene::load(resolved).ok())
        };
        let expansion = vela_scene::expand_instances(&mut scene, &mut loader, 8);
        for warning in &expansion.warnings {
            log::warn!("scene instance: {warning}");
        }
        if expansion.merged > 0 {
            log::info!(
                "merged {} nested scene(s), {} entities",
                expansion.merged,
                expansion.entities
            );
        }
        self.scene = scene;
        self.character = None;
        self.camera_controller = None;
        self.elapsed = 0.0;
        // A different world: the path-traced average must not carry over.
        self.path_trace.on_scene_changed();
        self.path_trace_snapshot = None;
        self.image_display.clear();
        self.enter_scene()?;
        log::info!("scene switched to '{path}'");
        Ok(())
    }

    fn request_redraw(&mut self) {
        let now = Instant::now();
        if !self.frame_interval.is_zero() {
            // Maintain a fixed cadence. Sleeping for a whole interval after the work has already
            // been done pushed the real frame period past the requested frame rate.
            let deadline = self.last_frame_request + self.frame_interval;
            if deadline > now {
                std::thread::sleep(deadline - now);
                self.last_frame_request = deadline;
            } else {
                self.last_frame_request = now;
            }
        } else {
            self.last_frame_request = now;
        }
        self.window.request_redraw();
    }

    fn handle_keyboard(&mut self, event: &KeyEvent) {
        let PhysicalKey::Code(code) = event.physical_key else {
            return;
        };
        let key = physical_key(code);
        match event.state {
            ElementState::Pressed => self.input.press_key(key),
            ElementState::Released => self.input.release_key(&key),
        }
    }

    fn handle_mouse_button(&mut self, state: ElementState, button: WinitMouseButton) {
        let Some(button) = mouse_button(button) else {
            return;
        };
        let pressed = state == ElementState::Pressed;
        self.input.set_mouse_button(button, pressed);
        if pressed && button == MouseButton::Left && !self.cursor_grabbed {
            self.grab_cursor();
        }
    }

    fn grab_cursor(&mut self) {
        if !has_first_person_camera(&self.scene) {
            return;
        }
        let result = self
            .window
            .set_cursor_grab(CursorGrabMode::Confined)
            .or_else(|_| self.window.set_cursor_grab(CursorGrabMode::Locked));
        match result {
            Ok(()) => {
                self.window.set_cursor_visible(false);
                self.cursor_grabbed = true;
            }
            Err(error) => log::warn!("cursor could not be confined or locked: {error}"),
        }
    }

    fn release_cursor(&mut self) {
        let _ = self.window.set_cursor_grab(CursorGrabMode::None);
        self.window.set_cursor_visible(true);
        self.cursor_grabbed = false;
    }

    fn poll_gamepads(&mut self) {
        if let Some(gamepad) = self.gamepad.as_mut() {
            gamepad.poll(&mut self.input);
        }
    }

    /// Ground height at a world position.
    ///
    /// Terrain entities win: their effective heightfields (generated
    /// heights plus sculpt deltas, transformed like the rendered mesh) are
    /// sampled under the player, so the character stands on what is drawn.
    /// The imported Unity heightmap is the fallback for scenes that carry
    /// one and no terrain entity, and `None` (the character keeps falling)
    /// when neither covers the position.
    fn ground_height(&self, x: f32, z: f32) -> Option<f32> {
        let mut best: Option<f32> = None;
        for surface in &self.terrain_surfaces {
            if let Some(height) = surface.ground_height(x, z) {
                best = Some(best.map_or(height, |current| current.max(height)));
            }
        }
        if best.is_some() {
            return best;
        }
        let (width, height, samples) = self.terrain_heights.as_ref()?;
        let u = (x / 1000.0 + 0.5).clamp(0.0, 1.0);
        let v = (z / 1000.0 + 0.5).clamp(0.0, 1.0);
        let sx = ((u * (*width as f32 - 1.0)) as usize).min(width - 1);
        let sz = ((v * (*height as f32 - 1.0)) as usize).min(height - 1);
        let raw = samples[sz * width + sx] as f32;
        Some((raw - 819.0) / 65535.0 * 600.0)
    }

    /// The water surface and depth at a world position, if the position is in a water body.
    fn water_at(&self, x: f32, z: f32) -> (Option<f32>, f32) {
        let mut surface = None;
        let mut depth = 0.0f32;
        for volume in &self.water_volumes {
            if !volume.contains(x, z) {
                continue;
            }
            surface = Some(volume.level);
            let ground = self.ground_height(x, z).unwrap_or(volume.level);
            depth = depth.max(volume.depth_at(x, z, ground));
        }
        (surface, depth)
    }

    fn update_first_person_camera(&mut self, delta: f32) {
        let id = self.camera_entity.unwrap_or_else(|| {
            self.scene
                .entities
                .values()
                .find(|entity| {
                    matches!(
                        entity.components.get(&ComponentKind::Camera),
                        Some(Component::Camera(camera))
                            if camera.controller == CameraControllerMode::FirstPerson
                    )
                })
                .map(|entity| entity.id)
                .unwrap_or_default()
        });
        let Some(world) = self.scene.world_transform(id).ok() else {
            self.camera_controller = None;
            self.camera_entity = None;
            self.character = None;
            return;
        };
        self.camera_entity = Some(id);
        let (_, rotation, translation) = world.to_scale_rotation_translation();

        let mut controller = match self.camera_controller {
            Some((controller_id, controller)) if controller_id == id => controller,
            _ => FirstPersonController::from_rotation(rotation),
        };
        let look = self.input.action_axis(&self.input_map, "look");
        let mouse_look = self.input.action_delta(&self.input_map, "mouse_look");
        controller.apply_look(
            Vec3::new(look.x, look.y, 0.0) * (1.8 * delta)
                + Vec3::new(mouse_look.x, mouse_look.y, 0.0),
        );

        // The character state is created from the camera's current eye position the first
        // time it is needed, so the player does not teleport when play mode starts.
        let mut character = match self.character {
            Some(state) => state,
            None => {
                let feet = translation - Vec3::Y * FIRST_PERSON_EYE_HEIGHT;
                CharacterState {
                    position: feet,
                    ..CharacterState::default()
                }
            }
        };

        let movement = self.input.action_axis(&self.input_map, "move");
        let movement = if movement.length_squared() > 1.0 {
            movement.normalize()
        } else {
            movement
        };
        let sprinting = self.input.action_held(&self.input_map, "sprint");
        // `action_pressed` is edge triggered, which is exactly what the jump buffer needs.
        let jump = self.input.action_pressed(&self.input_map, "jump");

        // The shared controller owns acceleration, friction, air control, jump buffering,
        // coyote time, ground snapping, the landing dip and swimming. The frame is
        // integrated in fixed substeps of at most 1/60 s (the physics world's step), and
        // after each substep the player capsule is pushed horizontally out of the static
        // physics bodies: walls block, floors stay the ground sampler's job. The jump
        // edge is fed to every substep of the frame; the buffer consumes it once.
        let ground = |x: f32, z: f32| self.ground_height(x, z);
        let (water_surface, water_depth) =
            self.water_at(character.position.x, character.position.z);
        let mut remaining = delta.max(0.0);
        while remaining > 0.0 {
            let step = remaining.min(CHARACTER_STEP);
            remaining -= step;
            step_character(
                &mut character,
                &self.character_tuning,
                step,
                CharacterInput {
                    move_direction: controller.movement_direction(movement),
                    yaw: controller.yaw(),
                    jump_pressed: jump,
                    sprint: sprinting,
                    water_surface,
                    water_depth,
                },
                &ground,
            );
            let (resolved, normal) = self.physics.world().resolve_capsule_horizontal(
                character.position,
                PLAYER_RADIUS,
                PLAYER_HEIGHT,
            );
            if let Some(normal) = normal {
                character.position = resolved;
                character.velocity = cancel_velocity_into_wall(character.velocity, normal);
            }
        }

        let world_translation = eye_position(&character);
        let world_rotation = controller.rotation();
        let parent = self.scene.entity(id).ok().and_then(|entity| entity.parent);
        let parent_world = match parent {
            Some(parent) => match self.scene.world_transform(parent) {
                Ok(world) => Some(world),
                Err(_) => return,
            },
            None => None,
        };
        let (local_translation, local_rotation) = match parent_world {
            Some(parent_world) => {
                world_to_local_transform(parent_world, world_translation, world_rotation)
            }
            None => (world_translation, world_rotation),
        };

        if let Ok(Component::Transform(transform)) =
            self.scene.component_mut(id, ComponentKind::Transform)
        {
            transform.translation = local_translation;
            transform.rotation = local_rotation;
        }
        self.character = Some(character);
        self.camera_controller = Some((id, controller));
    }

    fn draw(&mut self) -> Result<()> {
        // A device that was lost cannot be used any more. Drawing on it anyway would
        // submit work to a driver that has already given up, which turns a single
        // timeout into a cascade of them. The runtime stops and says so instead.
        if self.gpu.is_device_lost() {
            self.device_lost = true;
            self.device_lost_reason = self.gpu.device_lost_reason();
            return Ok(());
        }
        let now = Instant::now();
        let delta = (now.duration_since(self.last_frame).as_secs_f32()).min(0.05);
        self.last_frame = now;

        // The HDRI sky of the scene: uploaded once per path.
        let hdri_path = self.scene.sky_hdri.clone();
        if hdri_path != self.loaded_hdri {
            self.loaded_hdri = hdri_path.clone();
            if let Some(path) = hdri_path {
                let root = self.project.paths().root().to_path_buf();
                match vela_renderer::decode_texture_file(&root.join(&path)) {
                    Ok((width, height, rgba)) => {
                        if self.renderer.set_sky_hdri(
                            &self.gpu.device,
                            &self.gpu.queue,
                            width,
                            height,
                            &rgba,
                        ) {
                            log::info!("HDRI sky loaded: {path}");
                        }
                    }
                    Err(error) => {
                        log::warn!("the HDRI sky '{path}' could not be loaded: {error}")
                    }
                }
            }
        }
        self.step(delta);
        let camera = self.camera();
        self.sync_audio(&camera);
        self.update_particles(delta);
        self.apply_hot_reload();

        // A hidden benchmark window may have no swapchain texture to present to.
        // Its frames still render into the HDR target (which is also where the
        // screenshot is read from), so such a frame proceeds without the
        // post-to-swapchain pass instead of being dropped before it can be
        // counted. Every other mode keeps the old behaviour: no texture, no frame.
        let without_surface = should_drive_benchmark_frame_directly(
            self.benchmark.is_some(),
            // Unknown visibility counts as hidden, so a benchmark whose window
            // visibility the platform cannot report still gets the fallback.
            self.window.is_visible().unwrap_or(false),
        );
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => Some(frame),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                self.surface
                    .configure(&self.gpu.device, &self.surface_config);
                Some(frame)
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface
                    .configure(&self.gpu.device, &self.surface_config);
                if without_surface {
                    None
                } else {
                    return Ok(());
                }
            }
            _ if without_surface => None,
            _ => return Ok(()),
        };
        let width = self.surface_config.width.max(1);
        let height = self.surface_config.height.max(1);
        let scale = render_scale(
            self.render.internal_render_scale,
            self.render.dynamic_resolution_scale,
        );
        let render_width = ((width as f32 * scale).round() as u32).max(1);
        let render_height = ((height as f32 * scale).round() as u32).max(1);
        if !self.mesh_assets_loaded {
            self.load_asset_meshes();
            // The real bounds of the meshes are only known after the import, so the
            // cache and the spatial index are built again with them.
            self.build_instance_cache();
        }
        if self.post_target.as_ref().is_none_or(|target| {
            let extents = target.hdr_view.texture().size();
            extents.width != render_width || extents.height != render_height
        }) {
            self.post_target = Some(self.post.create_target(
                &self.gpu.device,
                render_width,
                render_height,
                self.render.msaa_samples,
            ));
        }
        // Everything that draws the scene works in the render target's
        // pixels; only the post pass writes the full window, stretching the
        // target to it (the render scale).
        let (width, height) = (render_width, render_height);
        // The depth attachment has to match the colour target's extent, or
        // the scene pass is rejected. The resize handler creates it at the
        // window size; a render scale (or a change of it) is corrected here.
        let depth_extents = self.depth_texture.size();
        if depth_extents.width != width || depth_extents.height != height {
            let (texture, view) = create_depth_texture(
                &self.gpu.device,
                width,
                height,
                self.depth_format,
                self.sample_count,
            );
            self.depth_texture = texture;
            self.depth_view = view;
        }
        if self.render.path_tracing {
            // The CPU fallback traces the flattened scene, rebuilt only when
            // the scene changes; one bounded pass runs when the plan says it
            // is due. The resolved image's display is the GPU half, wired
            // with the GPU session.
            let revision = self.scene.content_revision;
            if trace_snapshot_is_stale(self.path_trace_snapshot.as_ref(), revision) {
                let mut provider =
                    vela_renderer::ProjectMeshProvider::new(self.project.paths().clone());
                let snapshot = vela_scene::snapshot_from_scene(
                    &self.scene,
                    &mut provider,
                    Some(self.render.exposure),
                );
                self.path_trace.on_scene_changed();
                self.path_trace_snapshot = Some((revision, snapshot));
            }
            let scene_camera = scene_camera_from_runtime(&camera);
            if let Some((_, snapshot)) = self.path_trace_snapshot.as_ref()
                && let Some(image) = self.path_trace.trace(
                    snapshot,
                    &scene_camera,
                    None,
                    (self.surface_config.width, self.surface_config.height),
                    self.render.path_trace_scale,
                    self.render.path_trace_denoise,
                )
            {
                // The resolved image (linear radiance) becomes the displayed
                // frame: the post pass tone-maps it like the rasterized scene.
                let (trace_width, trace_height) = self.path_trace.resolved_size();
                self.image_display.set_image(
                    &self.gpu.device,
                    &self.gpu.queue,
                    trace_width,
                    trace_height,
                    &image,
                );
                log::debug!("path tracing: resolved {trace_width}x{trace_height}");
            }
        } else {
            // Off means off: the last resolved image is not left on screen.
            self.image_display.clear();
        }
        let cull_start = Instant::now();
        let instances = self.render_instances(&camera);
        // Material textures stream in with the instances that use them,
        // not for the whole project at startup.
        self.ensure_instance_textures(&instances);
        self.cull_ms = cull_start.elapsed().as_secs_f32() * 1_000.0;
        let target = self.post_target.as_ref().expect("HDR target");
        // With multisampling the scene pass draws into the multisampled texture and
        // resolves into the single-sample HDR texture the post pass reads.
        let (color_view, resolve_target) = match target.msaa_view.as_ref() {
            Some(msaa_view) => (msaa_view, Some(&target.hdr_view)),
            None => (&target.hdr_view, None),
        };
        let view = frame.as_ref().map(|frame| {
            frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default())
        });
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("vela-runtime-encoder"),
            });
        // The camera and directional light were resolved at load time; re-scanning the scene
        // every frame was a measurable cost in a 114k-entity scene.
        let context = SceneRenderContext {
            environment: self.scene.effective_environment(),
            directional_light: self
                .active_light
                .and_then(|id| directional_light_from_entity(&self.scene, id)),
            point_lights: self
                .point_light_ids
                .iter()
                .filter_map(|id| point_light_from_entity(&self.scene, *id))
                .collect(),
            spot_lights: self
                .spot_light_ids
                .iter()
                .filter_map(|id| spot_light_from_entity(&self.scene, *id))
                .collect(),
            show_grid: false,
            shadows_enabled: self.render.shadows_enabled,
            legacy_background: self.scene.environment.is_none(),
            ambient_occlusion: vela_renderer::AoSettings {
                enabled: self.render.ambient_occlusion,
                radius: self.render.ambient_occlusion_radius,
                intensity: 1.0,
            },
            instance_distance: self.render.instance_distance,
        };
        let scene_start = Instant::now();
        // The uniforms, the shadow maps and the buffer of the instances are made
        // ready before the picture is drawn.
        self.renderer.prepare(
            &self.gpu.device,
            &self.gpu.queue,
            &camera,
            self.surface_config.width as f32 / self.surface_config.height as f32,
            (width, height),
            &instances,
            &context,
        );
        if context.ambient_occlusion.enabled {
            self.renderer
                .ensure_ambient_occlusion_targets(&self.gpu.device, width, height);
            self.renderer
                .render_ambient_occlusion(&mut encoder, &self.gpu.device, None);
        } else if self.renderer.frame_has_water() {
            // The occlusion is off, but the water still marches its
            // reflections against this frame's prepass depth (the scene
            // pass's own depth attachment cannot be sampled by the pass
            // writing it). Draw the depth alone — no search, no blur —
            // and make sure the history the march reads exists at this
            // size, independently of the occlusion setting.
            self.renderer
                .ensure_ssr_targets(&self.gpu.device, width, height);
            self.renderer.render_depth_prepass(&mut encoder, None);
        }
        let metrics = {
            let timestamp_writes = self.renderer.timestamp_writes();
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vela-runtime-frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color_view,
                    resolve_target,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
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
                timestamp_writes,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.renderer.draw_scene(&mut pass, &context)
        };
        // The finished HDR frame becomes next frame's reflection colour. The
        // copy joins this encoder, so the water still costs no extra submit.
        self.renderer.copy_ssr_history(
            &mut encoder,
            target.hdr_view.texture(),
            (0, 0),
            (width, height),
        );
        self.scene_submit_ms = scene_start.elapsed().as_secs_f32() * 1_000.0;
        // The resolved path-traced image replaces the rasterized frame: it is
        // drawn into the HDR target as linear radiance, so the post pass and
        // the screenshot read-back treat it exactly like the scene.
        if self.image_display.is_ready() {
            let target = self.post_target.as_ref().expect("HDR target");
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vela-runtime-traced-display"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.hdr_view,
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
            self.image_display.draw(&mut pass);
        }
        let post_start = Instant::now();
        // Without a swapchain texture (a hidden benchmark frame) there is
        // nothing to present to: the HDR target above already holds the
        // scene, which is all the measurement and the screenshot read.
        if let Some(view) = &view {
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("vela-runtime-post"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                let target = self.post_target.as_ref().expect("HDR target");
                let sun = sun_screen_position(
                    &camera,
                    width as f32 / height.max(1) as f32,
                    context.directional_light.as_ref(),
                );
                self.post.set_params(
                    &self.gpu.queue,
                    self.render.exposure,
                    self.render.bloom_threshold,
                    if self.render.bloom {
                        self.render.bloom_intensity
                    } else {
                        0.0
                    },
                    width,
                    height,
                    sun,
                );
                self.post.render(&mut pass, target);
            }
        }
        // The HUD overlay (objective/hint text from scripts) draws last. A
        // pending screenshot redirects it into the offscreen target that
        // `write_screenshot` composites: the capture reads the HDR target,
        // not the swapchain view, and a hidden window may not have one.
        let capture_hud = self
            .benchmark
            .as_ref()
            .is_some_and(|options| options.screenshot.is_some());
        if capture_hud {
            let (width, height) = (
                self.surface_config.width.max(1),
                self.surface_config.height.max(1),
            );
            let view = self.ensure_hud_target(width, height);
            self.render_hud(&mut encoder, &view, true);
        } else if let Some(view) = &view {
            self.render_hud(&mut encoder, view, false);
        }
        self.post_ms = post_start.elapsed().as_secs_f32() * 1_000.0;
        // The GPU timestamps of the scene pass are resolved after the pass has ended. The
        // value belongs to an earlier frame, because the copy of the current frame is
        // still in flight, so the samples are averaged.
        self.renderer.resolve_timestamps(&mut encoder);
        self.gpu.queue.submit([encoder.finish()]);
        if let Some(timestamps) = self.renderer.poll_timestamps(&self.gpu.device) {
            self.gpu_frame_samples += 1;
            let samples = self.gpu_frame_samples as f32;
            let previous = (self.gpu_frame_samples - 1) as f32;
            self.gpu_frame_ms = (self.gpu_frame_ms * previous + timestamps.scene_ms) / samples;
            self.gpu_shadow_ms = (self.gpu_shadow_ms * previous + timestamps.shadow_ms) / samples;
        }
        if let Some(frame) = frame {
            self.gpu.queue.present(frame);
        }
        self.frame_cpu_ms = now.elapsed().as_secs_f32() * 1_000.0;

        // A script may have asked for another scene: switch after the frame
        // so the captured/submitted one stays intact.
        if let Some(path) = self.pending_scene.take()
            && let Err(error) = self.switch_scene(&path)
        {
            log::error!("the scene '{path}' could not be loaded: {error:#}");
        }

        // The frame period is measured between the starts of consecutive frames.
        let frame_ms = now.duration_since(self.last_frame_start).as_secs_f32() * 1_000.0;
        self.last_frame_start = now;

        self.report_frames += 1;
        self.report_metrics = metrics;
        let report_elapsed = now.duration_since(self.last_report).as_secs_f32();
        if report_elapsed >= 2.0 {
            let fps = self.report_frames as f32 / report_elapsed;
            log::info!(
                "runtime: {fps:.1} FPS, {} draw calls, {} shadow draw calls, {} triangles, {} instances",
                self.report_metrics.draw_calls,
                self.report_metrics.shadow_draw_calls,
                self.report_metrics.triangles,
                self.report_metrics.instances
            );
            log::info!(
                "runtime cpu: {:.2} ms total, {:.2} ms cull, {:.2} ms scene submit, {:.2} ms post",
                self.frame_cpu_ms,
                self.cull_ms,
                self.scene_submit_ms,
                self.post_ms
            );
            if self.gpu_frame_ms > 0.0 {
                log::info!(
                    "runtime gpu: {:.2} ms scene pass, {:.2} ms shadow pass ({} samples)",
                    self.gpu_frame_ms,
                    self.gpu_shadow_ms,
                    self.gpu_frame_samples
                );
            }
            log::info!(
                "runtime gpu resources: {} unique meshes, {} unique textures, {:.1} MiB texture VRAM",
                self.renderer.unique_mesh_count(),
                self.renderer.unique_texture_count(),
                self.renderer.texture_vram_bytes() as f64 / (1024.0 * 1024.0)
            );
            self.report_frames = 0;
            self.last_report = now;
        }
        self.record_benchmark_frame(frame_ms, metrics);
        Ok(())
    }

    /// Records one frame of the benchmark measurement and reports when the run is complete.
    fn record_benchmark_frame(&mut self, frame_ms: f32, metrics: RenderMetrics) {
        let Some(options) = self.benchmark.clone() else {
            return;
        };
        self.benchmark_frames += 1;
        if self.benchmark_frames <= options.warmup_frames {
            self.benchmark_warm = false;
            return;
        }
        if !self.benchmark_warm {
            self.benchmark_warm = true;
            self.frame_times_ms.clear();
            log::info!(
                "benchmark: warm-up finished after {} frames, measuring {} frames",
                options.warmup_frames,
                options.frames
            );
        }
        self.frame_times_ms.push(frame_ms);
        if self.frame_times_ms.len() < options.frames as usize {
            return;
        }
        self.log_articulated_ragdolls();
        let report = self.benchmark_report(metrics);
        log::info!("benchmark result:\n{report}");
        if let Some(path) = self.benchmark_output_path() {
            // The report folder is not part of a project, so it has to be created.
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match std::fs::write(&path, &report) {
                Ok(()) => log::info!("benchmark report written to {}", path.display()),
                Err(error) => {
                    log::error!("benchmark report could not be written: {error}")
                }
            }
        }
        if let Some(path) = options.screenshot.clone() {
            match self.write_screenshot(&path) {
                Ok(()) => log::info!("screenshot written to {}", path.display()),
                Err(error) => log::error!("screenshot could not be written: {error:#}"),
            }
        }
        if let Some(path) = options.ibl_dump.clone() {
            match self.dump_environment_maps(&path) {
                Ok(()) => log::info!("environment maps written to {}", path.display()),
                Err(error) => log::error!("environment maps could not be written: {error:#}"),
            }
        }
        if let Some(path) = options.ao_dump.clone() {
            match self.dump_ambient_occlusion(&path) {
                Ok(()) => log::info!("ambient occlusion written to {}", path.display()),
                Err(error) => log::error!("ambient occlusion could not be written: {error:#}"),
            }
        }
        std::process::exit(0);
    }

    /// Writes the ambient occlusion of the last frame to a file.
    ///
    /// The occlusion is found by the graphics card, so the only way to check it
    /// is to read the numbers back. The file holds the width, the height and one
    /// byte per pixel, in the order of the rows and the columns.
    fn dump_ambient_occlusion(&self, path: &std::path::Path) -> Result<()> {
        let Some((width, height, pixels)) = self
            .renderer
            .read_ambient_occlusion(&self.gpu.device, &self.gpu.queue)
        else {
            return Err(anyhow::anyhow!(
                "the ambient occlusion was not computed in this frame"
            ));
        };
        let mut bytes: Vec<u8> = Vec::with_capacity(12 + pixels.len());
        bytes.extend_from_slice(b"VELAAO01");
        bytes.extend_from_slice(&width.to_le_bytes());
        bytes.extend_from_slice(&height.to_le_bytes());
        bytes.extend_from_slice(&pixels);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(path, &bytes).with_context(|| {
            format!(
                "the ambient occlusion could not be written to {}",
                path.display()
            )
        })?;
        Ok(())
    }

    /// Writes the environment maps of the image based lighting to a file.
    ///
    /// The maps are the only part of the renderer that cannot be checked by reading the
    /// code: the GPU builds them. The file holds their numbers, so they can be compared
    /// with the numbers of the replica in `tools/sky_probe.py`, face by face and texel
    /// by texel.
    fn dump_environment_maps(&self, path: &std::path::Path) -> Result<()> {
        use vela_renderer::IblCube;
        // One entry per face: the map, the face, the mip level, the size and the
        // four floats of every texel.
        type MapEntry = (u32, u32, u32, u32, Vec<[f32; 4]>);
        let mut entries: Vec<MapEntry> = Vec::new();

        let sky = self.renderer.read_environment_map(
            &self.gpu.device,
            &self.gpu.queue,
            IblCube::Sky,
            vela_renderer::SKY_CUBE_SIZE,
            0,
        );
        for (face, texels) in sky.into_iter().enumerate() {
            entries.push((0, face as u32, 0, vela_renderer::SKY_CUBE_SIZE, texels));
        }

        let irradiance = self.renderer.read_environment_map(
            &self.gpu.device,
            &self.gpu.queue,
            IblCube::Irradiance,
            vela_renderer::IRRADIANCE_SIZE,
            0,
        );
        for (face, texels) in irradiance.into_iter().enumerate() {
            entries.push((1, face as u32, 0, vela_renderer::IRRADIANCE_SIZE, texels));
        }

        for mip in 0..vela_renderer::PREFILTER_MIPS {
            let size = (vela_renderer::PREFILTER_SIZE >> mip).max(1);
            let prefiltered = self.renderer.read_environment_map(
                &self.gpu.device,
                &self.gpu.queue,
                IblCube::Prefiltered,
                size,
                mip,
            );
            for (face, texels) in prefiltered.into_iter().enumerate() {
                entries.push((2, face as u32, mip, size, texels));
            }
        }

        // The lookup table of the environment BRDF. It holds two numbers per texel,
        // so it is written as a table of its own after the cube maps.
        let brdf = self
            .renderer
            .read_environment_brdf(&self.gpu.device, &self.gpu.queue);
        let brdf_texels: Vec<[f32; 4]> = brdf
            .into_iter()
            .map(|texel| [texel[0], texel[1], 0.0, 0.0])
            .collect();

        let mut bytes: Vec<u8> = Vec::new();
        bytes.extend_from_slice(b"VELAIBL1");
        bytes.extend_from_slice(&(entries.len() as u32 + 1).to_le_bytes());
        for (map, face, mip, size, texels) in &entries {
            bytes.extend_from_slice(&map.to_le_bytes());
            bytes.extend_from_slice(&face.to_le_bytes());
            bytes.extend_from_slice(&mip.to_le_bytes());
            bytes.extend_from_slice(&size.to_le_bytes());
            for texel in texels {
                for channel in texel {
                    bytes.extend_from_slice(&channel.to_le_bytes());
                }
            }
        }
        bytes.extend_from_slice(&3u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&vela_renderer::BRDF_SIZE.to_le_bytes());
        for texel in &brdf_texels {
            for channel in texel {
                bytes.extend_from_slice(&channel.to_le_bytes());
            }
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(path, &bytes)?;
        Ok(())
    }

    /// Writes the current frame to an image file.
    ///
    /// The frame is read back from the render target with the GPU itself, so no operating
    /// system screen capture is involved. Capturing the screen from outside the process has
    /// been observed to interfere with the display driver while a swapchain is presenting.
    /// The HUD's offscreen colour target at the window size, created or
    /// resized on demand and returned as its own handle.
    ///
    /// It uses the swapchain format because the egui pipeline was built
    /// for it, and is readable so a capture can composite it over the
    /// scene.
    fn ensure_hud_target(&mut self, width: u32, height: u32) -> wgpu::TextureView {
        let recreate = self.hud_target.as_ref().is_none_or(|(texture, _)| {
            let extents = texture.size();
            extents.width != width || extents.height != height
        });
        if recreate {
            let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vela-runtime-hud-target"),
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
            self.hud_target = Some((texture, view));
        }
        self.hud_target.as_ref().expect("created above").1.clone()
    }
    fn write_screenshot(&self, path: &std::path::Path) -> Result<()> {
        let Some(target) = self.post_target.as_ref() else {
            anyhow::bail!("there is no rendered frame to capture");
        };
        // The render target's own size, not the window's: with a render
        // scale below 1 they differ, and reading the wrong extent fails.
        let extents = target.hdr_view.texture().size();
        let width = extents.width.max(1);
        let height = extents.height.max(1);
        let frame = vela_renderer::capture_hdr_texture(
            &self.gpu.device,
            &self.gpu.queue,
            &target.hdr_view,
            width,
            height,
        )?;
        // The HDR target holds linear values that have not been tone mapped yet. The same
        // exposure and ACES curve the post pass uses is applied here, so the file matches
        // what the window shows.
        let exposure = self.render.exposure;
        let mut toned = image::RgbImage::new(width, height);
        for (index, (_x, _y, pixel)) in toned.enumerate_pixels_mut().enumerate() {
            let source = index * 3;
            let tone = |value: f32| {
                let exposed = (value * exposure).max(0.0);
                let mapped = (exposed * (2.51 * exposed + 0.03))
                    / (exposed * (2.43 * exposed + 0.59) + 0.14);
                (mapped.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8
            };
            *pixel = image::Rgb([
                tone(frame.pixels[source]),
                tone(frame.pixels[source + 1]),
                tone(frame.pixels[source + 2]),
            ]);
        }
        // The HUD was drawn offscreen at the window size (a hidden frame has
        // no swapchain): stretch the scene to the window and lay the
        // premultiplied HUD over it.
        let composed = if let Some((_, hud_view)) = &self.hud_target {
            let window_width = self.surface_config.width.max(1);
            let window_height = self.surface_config.height.max(1);
            let hud = vela_renderer::capture_rgba8_texture(
                &self.gpu.device,
                &self.gpu.queue,
                hud_view,
                window_width,
                window_height,
            )?;

            let bgra = matches!(
                self.surface_config.format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
            );
            let mut composed = image::RgbImage::new(window_width, window_height);
            for (x, y, pixel) in composed.enumerate_pixels_mut() {
                let sx = (x * width / window_width).min(width - 1);
                let sy = (y * height / window_height).min(height - 1);
                let scene = toned.get_pixel(sx, sy).0;
                let base = ((y * window_width + x) * 4) as usize;
                let (r, g, b) = if bgra {
                    (hud[base + 2], hud[base + 1], hud[base])
                } else {
                    (hud[base], hud[base + 1], hud[base + 2])
                };
                let alpha = f32::from(hud[base + 3]) / 255.0;
                let blend = |overlay: u8, under: u8| {
                    (f32::from(overlay) + f32::from(under) * (1.0 - alpha)).clamp(0.0, 255.0) as u8
                };
                *pixel = image::Rgb([blend(r, scene[0]), blend(g, scene[1]), blend(b, scene[2])]);
            }
            composed
        } else {
            toned
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        composed.save(path)?;
        Ok(())
    }

    /// Builds the human-readable benchmark report.
    fn benchmark_report(&self, metrics: RenderMetrics) -> String {
        let mut times = self.frame_times_ms.clone();
        times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let count = times.len().max(1);
        let average_ms = times.iter().sum::<f32>() / count as f32;
        // The 1% low is the frame time at the 99th percentile, expressed as a frame rate.
        let low_index = ((count as f32 * 0.99) as usize)
            .saturating_sub(1)
            .min(count - 1);
        let low_ms = times[low_index];
        let width = self.surface_config.width;
        let height = self.surface_config.height;
        let preset = format!("{:?}", self.render.preset);
        format!(
            "config: {width}x{height}, preset={}, vsync={}, frame limiter=off, shadows={} \
             ({} px), msaa={}x, bloom={}, exposure={:.2}\n\
             frames: {}\n\
             average: {:.2} ms ({:.1} FPS)\n\
             1% low: {:.2} ms ({:.1} FPS)\n\
             worst frame: {:.2} ms ({:.1} FPS)\n\
             cpu per frame: {:.2} ms (cull {:.2} ms, scene submit {:.2} ms, post {:.2} ms)\n\
             gpu scene pass: {}\n\
             gpu shadow pass: {}\n\
             draw calls: {}\n\
             shadow draw calls: {}\n\
             triangles: {}\n\
             instances: {}\n\
             unique meshes: {}\n\
             unique textures: {}\n\
             texture vram: {:.1} MiB",
            preset,
            self.render.vsync,
            self.render.shadows_enabled,
            self.render.shadow_resolution,
            self.render.msaa_samples,
            self.render.bloom,
            self.render.exposure,
            self.frame_times_ms.len(),
            average_ms,
            1000.0 / average_ms.max(f32::EPSILON),
            low_ms,
            1000.0 / low_ms.max(f32::EPSILON),
            times[count - 1],
            1000.0 / times[count - 1].max(f32::EPSILON),
            self.frame_cpu_ms,
            self.cull_ms,
            self.scene_submit_ms,
            self.post_ms,
            format_gpu_pass(self.gpu_frame_ms, self.gpu_frame_samples),
            format_gpu_pass(self.gpu_shadow_ms, self.gpu_frame_samples),
            metrics.draw_calls,
            metrics.shadow_draw_calls,
            metrics.triangles,
            metrics.instances,
            self.renderer.unique_mesh_count(),
            self.renderer.unique_texture_count(),
            self.renderer.texture_vram_bytes() as f64 / (1024.0 * 1024.0),
        )
    }

    /// The path the benchmark report is written to, next to the project file.
    fn benchmark_output_path(&self) -> Option<std::path::PathBuf> {
        let root = self.project.paths().root();
        Some(
            root.join("docs")
                .join("reports")
                .join("benchmark-latest.txt"),
        )
    }

    /// Runs the scripts of the entities that ask for them.
    ///
    /// The dispatch walks the bound entities only, not the whole scene. A large
    /// scene has 113,703 entities and a handful of scripts, so the old walk cost
    /// 113,703 Lua calls every frame for a script that had no business running
    /// on most of them.
    fn update_scripts(&mut self, delta: f32) {
        if self.scripts.bound_count() == 0 {
            return;
        }
        self.elapsed += delta;
        let inputs = self.script_inputs();
        let camera_position = self.camera().position.to_array();
        // Scripts get the character's feet as the player position; without a
        // first-person character they fall back to the camera position.
        self.scripts.set_player_position(
            self.character
                .map(|character| character.position.to_array()),
        );
        let events = self.scripts.update(
            &mut self.scene,
            delta,
            self.elapsed,
            &inputs,
            Some(camera_position),
        );
        self.handle_script_events(events);
    }

    /// Plays the sounds scripts asked for and logs everything else.
    fn handle_script_events(&mut self, events: Vec<ScriptEvent>) {
        let mut logged = Vec::new();
        for event in events {
            match event {
                ScriptEvent::PlaySound {
                    entity,
                    clip,
                    volume,
                    spatial,
                    position,
                } => self.play_script_sound(entity, &clip, volume, spatial, position),
                ScriptEvent::SaveValue { .. } | ScriptEvent::EraseValue { .. } => {
                    // SceneScripts already applied the write to its copy;
                    // persist the whole file.
                    if let Err(error) =
                        vela_core::write_save(&self.save_path, self.scripts.save_data())
                    {
                        log::warn!("the game save could not be written: {error}");
                    }
                }
                ScriptEvent::LoadScene { path } => self.pending_scene = Some(path),
                ScriptEvent::StartRagdoll { entity } => self.start_ragdoll(entity),
                ScriptEvent::SelectSaveSlot { slot } => {
                    let path =
                        vela_core::save::save_slot_path(&self.project.paths().cache_dir(), &slot);
                    let data = vela_core::read_save(&path);
                    self.scripts.set_save_data(data);
                    self.save_path = path;
                    log::info!("save slot switched to '{slot}'");
                }
                ScriptEvent::SetPaused { paused } => self.paused = paused,
                ScriptEvent::SetCursorVisible { visible } => {
                    if visible {
                        self.release_cursor();
                    } else {
                        self.grab_cursor();
                    }
                }
                ScriptEvent::SpawnPrefab { path, position } => {
                    if let Err(error) = self.spawn_prefab(&path, position) {
                        log::warn!("prefab '{path}' was not spawned: {error}");
                    }
                }
                other => logged.push(other),
            }
        }
        report_script_events(logged);
    }

    fn play_script_sound(
        &self,
        entity: EntityId,
        clip: &str,
        volume: f32,
        spatial: bool,
        captured_position: [f32; 3],
    ) {
        let position = if spatial { captured_position } else { [0.0; 3] };
        let camera = self.camera();
        let listener = vela_audio::Listener {
            position: camera.position.to_array(),
            forward: (camera.target - camera.position).to_array(),
        };
        // Clips an AudioSource registered are already known; a script-only
        // clip (a bell the level plays on an event) is loaded from the
        // project on first use, so it needs no dummy audio entity.
        if !self.audio.has_clip(clip) {
            self.load_project_clip(clip);
        }
        if !self
            .audio
            .play_sound(clip, volume, spatial, position, &listener)
        {
            log::warn!("the script of {entity} asked for unknown audio clip '{clip}'");
        }
    }

    /// Loads one WAV clip from inside the project and registers it under
    /// the key scripts use. Paths escaping the project are refused, like
    /// the script loader's.
    fn load_project_clip(&self, clip: &str) {
        let root = self.project.paths().root();
        let path = root.join(clip);
        let Ok(canonical) = path.canonicalize() else {
            return;
        };
        if !canonical.starts_with(root) {
            log::warn!("the script clip '{clip}' is outside the project");
            return;
        }
        match std::fs::read(&canonical) {
            Ok(bytes) => match vela_audio::decode_wav(&bytes) {
                Ok(decoded) => {
                    log::info!(
                        "audio clip '{clip}': {:.2}s at {} Hz",
                        decoded.duration_seconds(),
                        decoded.sample_rate
                    );
                    self.audio.register_clip(clip, decoded);
                }
                Err(error) => {
                    log::warn!("audio clip '{clip}' could not be decoded: {error}");
                }
            },
            Err(error) => {
                log::warn!("audio clip '{clip}' could not be read: {error}");
            }
        }
    }

    /// Draws the script HUD — objective text top-centre, hint text under
    /// it — over the finished frame. Nothing is drawn (and no egui pass is
    /// run) until a script sets objective text, so a scene without an
    /// objective keeps the exact frame it had before.
    ///
    /// The runtime has no other overlay mechanism, so this is a small
    /// display-only egui pass: the context is fed a synthetic input (the
    /// surface rect, pixels per point, elapsed time) and no events, because
    /// the cursor is grabbed for mouse-look and there is nothing to click.
    fn render_hud(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        clear: bool,
    ) {
        let objective = self.scripts.objective_text().to_owned();
        let hint = self.scripts.hint_text().to_owned();
        // Every visible UI element, in draw order (layer, then entity id).
        let mut elements: Vec<(EntityId, vela_scene::UiElementComponent)> = self
            .scene
            .entities
            .values()
            .filter_map(
                |entity| match entity.components.get(&ComponentKind::UiElement) {
                    Some(Component::UiElement(element)) if element.visible => {
                        Some((entity.id, element.clone()))
                    }
                    _ => None,
                },
            )
            .collect();
        elements.sort_by_key(|(id, element)| (element.layer, id.raw()));
        if objective.is_empty() && elements.is_empty() {
            if clear {
                // Nothing to draw, but the offscreen target must still hold
                // transparent pixels, not uninitialised memory, for the
                // capture to composite.
                let _clear = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("vela-runtime-hud-clear"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            }
            return;
        }
        // Keyboard/gamepad focus for menus: the move axis steps through the
        // focusable elements, its edge prevents repeats while held; accept
        // activates, left/right adjust a slider. Only while the world is
        // paused - a running game keeps Space and E for gameplay.
        let mut activated: Vec<(EntityId, vela_scene::UiElementComponent)> = Vec::new();
        if self.paused {
            let axis = self.input.action_axis(&self.input_map, "move");
            let previous = self.hud_navigation;
            self.hud_navigation = axis;
            let threshold = 0.5;
            let vertical = if axis.y < -threshold && previous.y >= -threshold {
                Some(1_isize)
            } else if axis.y > threshold && previous.y <= threshold {
                Some(-1)
            } else {
                None
            };
            let horizontal = if axis.x > threshold && previous.x <= threshold {
                Some(1_isize)
            } else if axis.x < -threshold && previous.x >= -threshold {
                Some(-1)
            } else {
                None
            };
            let accept = self.input.action_pressed(&self.input_map, "jump")
                || self.input.action_pressed(&self.input_map, "interact");
            let focus_valid = self.hud_focus.is_some_and(|id| {
                elements
                    .iter()
                    .any(|(candidate, element)| *candidate == id && element.is_focusable())
            });
            if !focus_valid && elements.iter().any(|(_, element)| element.is_focusable()) {
                self.hud_focus = move_ui_focus(&elements, None, 0);
            }
            if let Some(step) = vertical {
                self.hud_focus = move_ui_focus(&elements, self.hud_focus, step);
            }
            if vertical.is_some() || horizontal.is_some() || accept {
                for (id, element) in &mut elements {
                    if Some(*id) != self.hud_focus {
                        continue;
                    }
                    let changed = match element.kind {
                        vela_scene::UiElementKind::Slider => match horizontal {
                            Some(direction) => {
                                element.value =
                                    (element.value + direction as f32 * 0.05).clamp(0.0, 1.0);
                                true
                            }
                            None => false,
                        },
                        _ if accept => element.activate(),
                        _ => false,
                    };
                    if changed {
                        activated.push((*id, element.clone()));
                    }
                }
            }
        } else {
            self.hud_focus = None;
        }
        let width = self.surface_config.width.max(1);
        let height = self.surface_config.height.max(1);
        let pixels_per_point =
            hud_pixels_per_point(self.window.scale_factor() as f32, self.render.ui_scale);
        // No animation: a HUD must be deterministic, and a fade keyed on
        // input time never completes in a benchmark's hidden frames.
        self.egui_ctx
            .all_styles_mut(|style| style.animation_time = 0.0);
        if (self.egui_ctx.pixels_per_point() - pixels_per_point).abs() > f32::EPSILON {
            self.egui_ctx.set_pixels_per_point(pixels_per_point);
        }
        let screen = [
            width as f32 / pixels_per_point,
            height as f32 / pixels_per_point,
        ];
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(screen[0], screen[1]),
            )),
            time: Some(self.elapsed as f64),
            ..Default::default()
        };
        // Image elements: decode each texture once into an egui handle.
        let mut hud_textures: HashMap<String, egui::TextureHandle> = HashMap::new();
        for (_, element) in &elements {
            if element.kind != vela_scene::UiElementKind::Image {
                continue;
            }
            let Some(path) = element.texture.as_ref() else {
                continue;
            };
            if !self.hud_textures.contains_key(path) {
                let loaded = self
                    .project
                    .paths()
                    .resolve_existing(path)
                    .ok()
                    .and_then(|resolved| image::open(resolved).ok());
                if let Some(decoded) = loaded {
                    let rgba = decoded.to_rgba8();
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [rgba.width() as usize, rgba.height() as usize],
                        rgba.as_raw(),
                    );
                    let handle =
                        self.egui_ctx
                            .load_texture(path, image, egui::TextureOptions::LINEAR);
                    self.hud_textures.insert(path.clone(), handle);
                }
            }
            if let Some(handle) = self.hud_textures.get(path) {
                hud_textures.insert(path.clone(), handle.clone());
            }
        }
        let (output, changed) = run_hud_ui(
            &self.egui_ctx,
            input,
            screen,
            &objective,
            &hint,
            &mut elements,
            &hud_textures,
            self.hud_focus,
        );
        // A widget's new value (a button press, a toggled checkbox, a moved
        // slider, typed text) is written back to its component.
        for (id, element) in activated.into_iter().chain(changed) {
            if let Ok(Component::UiElement(current)) =
                self.scene.component_mut(id, ComponentKind::UiElement)
            {
                *current = element;
            }
        }
        let clipped_primitives = self
            .egui_ctx
            .tessellate(output.shapes, output.pixels_per_point);
        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [width, height],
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
            encoder,
            &clipped_primitives,
            &screen_descriptor,
        );
        {
            let ui_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("vela-runtime-hud"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if clear {
                            wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                        } else {
                            wgpu::LoadOp::Load
                        },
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
    }

    /// The value of every input action, for the scripts.
    ///
    /// A button is 1 while it is held down. An axis is its length, so a script
    /// that only cares how far the stick is pushed does not have to know about
    /// the direction.
    fn script_inputs(&self) -> BTreeMap<String, f32> {
        let mut inputs = BTreeMap::new();
        for action in &self.input_map.actions {
            let value = match action.kind {
                ActionKind::Button => {
                    if self.input.action_pressed(&self.input_map, &action.name) {
                        1.0
                    } else {
                        0.0
                    }
                }
                ActionKind::Axis2D | ActionKind::Delta2D => self
                    .input
                    .action_axis(&self.input_map, &action.name)
                    .length(),
            };
            inputs.insert(action.name.clone(), value);
        }
        inputs
    }

    fn step(&mut self, delta: f32) {
        self.poll_gamepads();
        if self.input.action_pressed(&self.input_map, "cancel") {
            self.release_cursor();
        }
        if !self.paused {
            self.update_first_person_camera(delta);
            self.update_animations(delta);
        }
        // Scripts keep running while the world is paused: a menu is one.
        self.update_scripts(delta);
        if !self.paused {
            self.update_physics(delta);
        }
        // The ragdoll poses follow the bodies (frozen while paused).
        self.update_ragdolls();
        if !self.paused {
            for instance in &mut self.articulated_ragdolls {
                instance.step(delta);
            }
        }
        self.refresh_changed_instances();
        self.input.advance_frame();
    }

    /// Moves the bodies of the physics world and writes them back into the scene.
    ///
    /// The world runs on its own fixed timestep, so the result does not depend
    /// on how fast the frames come. The write-back itself lives in the shared
    /// bridge of `vela-physics`, so the play mode of the editor moves the
    /// bodies the same way.
    fn update_physics(&mut self, delta: f32) {
        let moved = self.physics.step(delta, &mut self.scene);
        if moved.is_empty() {
            self.report_physics_events();
            return;
        }
        // The cached render data has to follow the body, or the object would
        // move on screen but leave the culling bounds where they were.
        for entity in moved {
            let slot = entity.raw() as usize;
            let Some(cached) = self.instance_cache.get_mut(slot).and_then(|c| c.as_mut()) else {
                continue;
            };
            let Ok(world) = self.scene.world_transform(entity) else {
                continue;
            };
            cached.model = world;
            cached.center = world.transform_point3(cached.local_center);
            cached.radius = cached.local_radius * world.x_axis.length();
        }
        self.report_physics_events();
    }

    /// Follows the scene's change set into the render cache.
    ///
    /// Scripts write through `entity_mut`, which marks the entity changed;
    /// without this walk a script could move or hide an entity while the
    /// cached copy kept drawing the old body in the old place. Destroyed
    /// entities leave the cache (their grid slots are skipped from then on).
    fn refresh_changed_instances(&mut self) {
        let changed = self.scene.take_changed_entities();
        if changed.all {
            let slots: Vec<usize> = (0..self.instance_cache.len())
                .filter(|slot| self.instance_cache[*slot].is_some())
                .collect();
            for slot in slots {
                self.refresh_one_instance(EntityId(slot as u64));
            }
            return;
        }
        // Expand to descendants: entity_mut marks only the written entity,
        // but a moved parent carries its whole subtree with it.
        let mut ids: Vec<EntityId> = changed.ids.iter().copied().collect();
        let mut seen: std::collections::HashSet<EntityId> = ids.iter().copied().collect();
        let mut cursor = 0;
        while cursor < ids.len() {
            let parent = ids[cursor];
            cursor += 1;
            if let Some(children) = self.children_index.get(&parent) {
                for child in children {
                    if seen.insert(*child) {
                        ids.push(*child);
                    }
                }
            }
        }
        let mut needs_rebuild = false;
        for id in ids {
            needs_rebuild |= self.refresh_one_instance(id);
        }
        // An entity hidden at load never entered the cache; showing it from
        // a script cannot be honoured by patching a missing slot, so the
        // honest fix is one full rebuild (rare: only on such a show).
        if needs_rebuild {
            self.build_instance_cache();
        }
    }

    /// Refreshes one cache slot from the scene. Returns true when the
    /// entity is visible and mesh-bearing but has no cache slot (hidden at
    /// load), signalling the caller to rebuild the cache.
    fn refresh_one_instance(&mut self, id: EntityId) -> bool {
        let slot = id.raw() as usize;
        let Ok(entity) = self.scene.entity(id) else {
            if let Some(slot_entry) = self.instance_cache.get_mut(slot)
                && let Some(old) = slot_entry.take()
            {
                self.remove_from_grid(slot, old.center, old.radius);
            }
            return false;
        };
        let visible = entity.visible;
        let has_mesh = entity.components.contains_key(&ComponentKind::Mesh);
        let world = self.scene.world_transform(id).ok();
        let Some(cached) = self
            .instance_cache
            .get_mut(slot)
            .and_then(|entry| entry.as_mut())
        else {
            return visible && has_mesh;
        };
        let old_center = cached.center;
        let old_radius = cached.radius;
        cached.visible = visible;
        // A script that changed the material (an emissive swap included)
        // must reach the screen: the cache copies the material fields at
        // build time, so follow the live component here.
        if let Some(Component::Material(material)) = entity.components.get(&ComponentKind::Material)
        {
            cached.texture = material.base_color_texture.clone();
            cached.base_color = material.base_color;
            cached.metallic = material.metallic;
            cached.roughness = material.roughness;
            cached.emissive_color = material.emissive;
            cached.emissive_factor = material.emissive_factor;
            cached.maps = MaterialTextures {
                base_color: material.base_color_texture.clone(),
                normal: material.normal_texture.clone(),
                metallic_roughness: material.metallic_roughness_texture.clone(),
                occlusion: material.occlusion_texture.clone(),
                emissive: material.emissive_texture.clone(),
                splat: material.splat_texture.clone(),
                layer1: material.layer1_texture.clone(),
                layer2: material.layer2_texture.clone(),
                layer3: material.layer3_texture.clone(),
            };
            cached.splat_blend = material.splat_texture.is_some();
            cached.water = material.water;
            cached.alpha_cutout = material.alpha_cutout;
            cached.alpha_threshold = material.alpha_threshold;
            cached.terrain_paint = terrain_paint_from_material(material);
        }
        if let Some(world) = world {
            cached.model = world;
            cached.center = world.transform_point3(cached.local_center);
            cached.radius = cached.local_radius * world.x_axis.length();
        }
        let (new_center, new_radius) = (cached.center, cached.radius);
        if new_center != old_center || new_radius != old_radius {
            if self.terrain_entities.contains(&id) {
                // Wide entities bypass the grid entirely; nothing to move.
            } else if new_radius > 64.0 {
                self.remove_from_grid(slot, old_center, old_radius);
                self.terrain_entities.push(id);
            } else {
                self.move_in_grid(slot, old_center, old_radius, new_center, new_radius);
            }
        }
        false
    }

    fn grid_cell_range(center: Vec3, radius: f32) -> (i32, i32, i32, i32) {
        (
            ((center.x - radius) / GRID_CELL_SIZE).floor() as i32,
            ((center.x + radius) / GRID_CELL_SIZE).floor() as i32,
            ((center.z - radius) / GRID_CELL_SIZE).floor() as i32,
            ((center.z + radius) / GRID_CELL_SIZE).floor() as i32,
        )
    }

    fn dense_cell_index(&self, cell_x: i32, cell_z: i32) -> Option<usize> {
        if self.mesh_grid_stride == 0 {
            return None;
        }
        let rows = self
            .mesh_grid_dense
            .len()
            .checked_div(self.mesh_grid_stride)
            .unwrap_or(0) as i32;
        let dx = cell_x - self.mesh_grid_origin.0;
        let dz = cell_z - self.mesh_grid_origin.1;
        if dx < 0 || dz < 0 || dx >= self.mesh_grid_stride as i32 || dz >= rows {
            return None;
        }
        Some(dz as usize * self.mesh_grid_stride + dx as usize)
    }

    fn remove_from_grid(&mut self, slot: usize, center: Vec3, radius: f32) {
        let (min_x, max_x, min_z, max_z) = Self::grid_cell_range(center, radius);
        for cell_z in min_z..=max_z {
            for cell_x in min_x..=max_x {
                if let Some(index) = self.dense_cell_index(cell_x, cell_z) {
                    self.mesh_grid_dense[index].retain(|entry| *entry != slot);
                }
            }
        }
    }

    fn move_in_grid(
        &mut self,
        slot: usize,
        old_center: Vec3,
        old_radius: f32,
        new_center: Vec3,
        new_radius: f32,
    ) {
        self.remove_from_grid(slot, old_center, old_radius);
        let (min_x, max_x, min_z, max_z) = Self::grid_cell_range(new_center, new_radius);
        for cell_z in min_z..=max_z {
            for cell_x in min_x..=max_x {
                if let Some(index) = self.dense_cell_index(cell_x, cell_z)
                    && !self.mesh_grid_dense[index].contains(&slot)
                {
                    self.mesh_grid_dense[index].push(slot);
                }
            }
        }
    }

    /// Writes what happened in the physics world to the log of the engine.
    fn report_physics_events(&mut self) {
        for event in self.physics.take_events() {
            let kind = match event.kind {
                EventKind::TriggerEnter => "entered a trigger",
                EventKind::TriggerExit => "left a trigger",
                EventKind::ContactBegin => "touched",
                EventKind::ContactEnd => "stopped touching",
            };
            log::info!(
                "the bodies {} and {} {kind} at {:?}",
                event.first,
                event.second,
                event.point
            );
        }
    }

    /// Turns an entity's skeleton into a ragdoll: bodies at its joints,
    /// joined by distance constraints, posed back into the animation
    /// component every frame.
    fn start_ragdoll(&mut self, entity: EntityId) {
        if self.ragdolls.contains_key(&entity) {
            return;
        }
        let Ok(Component::SkeletalAnimation(animation)) = self
            .scene
            .component(entity, ComponentKind::SkeletalAnimation)
        else {
            log::warn!("the entity {entity} has no skeletal animation to ragdoll");
            return;
        };
        let skeleton = animation.skeleton.clone();
        let pose = animation.local_pose();
        let Ok(entity_world) = self.scene.world_transform(entity) else {
            return;
        };
        let Some(ragdoll) =
            vela_physics::Ragdoll::spawn(self.physics.world_mut(), &skeleton, &pose, entity_world)
        else {
            log::warn!("the entity {entity} has no usable joints for a ragdoll");
            return;
        };
        log::info!(
            "ragdoll started on entity {entity} ({} bodies)",
            ragdoll.body_count()
        );
        self.ragdolls.insert(entity, ragdoll);
    }

    /// Writes every ragdoll's simulated pose back into its animation
    /// component, and drops the ragdolls of entities that are gone.
    fn update_ragdolls(&mut self) {
        if self.ragdolls.is_empty() {
            return;
        }
        let ids: Vec<EntityId> = self.ragdolls.keys().copied().collect();
        let mut posed: Vec<(EntityId, Vec<vela_scene::Transform>)> = Vec::new();
        let mut dead: Vec<EntityId> = Vec::new();
        for id in ids {
            let Ok(entity_world) = self.scene.world_transform(id) else {
                dead.push(id);
                continue;
            };
            let Ok(Component::SkeletalAnimation(animation)) =
                self.scene.component(id, ComponentKind::SkeletalAnimation)
            else {
                dead.push(id);
                continue;
            };
            let base = animation.skeleton.rest_pose();
            let Some(ragdoll) = self.ragdolls.get(&id) else {
                continue;
            };
            let pose = ragdoll.pose(
                self.physics.world(),
                &animation.skeleton,
                &base,
                entity_world,
            );
            posed.push((id, pose));
        }
        for (id, pose) in posed {
            if let Ok(Component::SkeletalAnimation(animation)) = self
                .scene
                .component_mut(id, ComponentKind::SkeletalAnimation)
            {
                animation.override_pose = Some(pose);
            }
        }
        for id in dead {
            if let Some(ragdoll) = self.ragdolls.remove(&id) {
                ragdoll.despawn(self.physics.world_mut());
            }
        }
    }

    /// Logs the live state of every runtime-hosted articulated ragdoll (mode,
    /// pelvis/centre-of-mass height, balance state, solver steps and whether
    /// every body is finite). Called when a benchmark/capture completes, so a
    /// screenshot can be tied to the simulated pose instead of only to pixels.
    fn log_articulated_ragdolls(&self) {
        if self.articulated_ragdolls.is_empty() {
            return;
        }
        let fired = self
            .articulated_ragdolls
            .iter()
            .filter(|instance| instance.impulse_fired)
            .count();
        log::info!(
            "articulated ragdolls: {} live, {fired} impulse(s) fired",
            self.articulated_ragdolls.len()
        );
        for instance in &self.articulated_ragdolls {
            let bodies = instance.ragdoll.bodies();
            let finite = bodies
                .iter()
                .all(|body| body.position.is_finite() && body.rotation.is_finite());
            let lowest_y = bodies
                .iter()
                .map(|body| body.position.y)
                .fold(f32::INFINITY, f32::min);
            let pelvis_y = bodies.first().map(|body| body.position.y).unwrap_or(0.0);
            log::info!(
                "  ragdoll {}: mode={:?} balance={:?} pelvis_y={:.3} com_y={:.3} lowest_y={:.3} steps={} elapsed={:.2}s finite={}",
                instance.entity,
                instance.ragdoll.mode(),
                instance.ragdoll.balance_state(),
                pelvis_y,
                instance.ragdoll.center_of_mass().y,
                lowest_y,
                instance.ragdoll.steps,
                instance.elapsed,
                finite
            );
        }
    }

    /// Advances the keyframe animations and moves the entities they drive.
    fn update_animations(&mut self, delta: f32) {
        // Skeletons play on their own clock; crossed clip events become
        // sounds, and the palette is rebuilt each frame when the mesh is drawn.
        let mut animation_events: Vec<(EntityId, String)> = Vec::new();
        for id in self.skeletal_entities.clone() {
            // A ragdolled skeleton is posed by physics, not by its clip.
            if self.ragdolls.contains_key(&id) {
                continue;
            }
            if let Ok(Component::SkeletalAnimation(animation)) = self
                .scene
                .component_mut(id, ComponentKind::SkeletalAnimation)
            {
                animation.advance(delta);
                animation_events.extend(
                    std::mem::take(&mut animation.pending_events)
                        .into_iter()
                        .map(|event| (id, event)),
                );
            }
        }
        if !animation_events.is_empty() {
            let camera = self.camera();
            let listener = vela_audio::Listener {
                position: camera.position.to_array(),
                forward: (camera.target - camera.position).to_array(),
            };
            for (id, event) in animation_events {
                let position = self
                    .scene
                    .world_transform(id)
                    .map(|model| model.w_axis.truncate().to_array())
                    .unwrap_or_default();
                if !self.audio.has_clip(&event) {
                    self.load_project_clip(&event);
                }
                if !self
                    .audio
                    .play_sound(&event, 1.0, true, position, &listener)
                {
                    log::debug!("the animation event '{event}' of {id} is not an audio clip");
                }
            }
        }
        // Root motion: the entity moves by the pending motion (the pose was
        // compensated for it), in its own space so a turned character walks
        // where it faces.
        let mut root_motions: Vec<(EntityId, Vec3)> = Vec::new();
        for id in self.skeletal_entities.clone() {
            if let Ok(Component::SkeletalAnimation(animation)) = self
                .scene
                .component_mut(id, ComponentKind::SkeletalAnimation)
                && animation.root_motion != Vec3::ZERO
            {
                root_motions.push((id, std::mem::take(&mut animation.root_motion)));
            }
        }
        for (id, motion) in root_motions {
            let Ok(world) = self.scene.world_transform(id) else {
                continue;
            };
            let (_, rotation, _) = world.to_scale_rotation_translation();
            let parent_rotation = self
                .scene
                .entity(id)
                .ok()
                .and_then(|entity| entity.parent)
                .and_then(|parent| self.scene.world_transform(parent).ok())
                .map(|world| world.to_scale_rotation_translation().1)
                .unwrap_or(Quat::IDENTITY);
            if let Ok(Component::Transform(transform)) =
                self.scene.component_mut(id, ComponentKind::Transform)
            {
                transform.translation += parent_rotation.inverse() * rotation * motion;
            }
        }
        if self.animated_entities.is_empty() {
            return;
        }
        for id in self.animated_entities.clone() {
            let Ok(Component::Animation(animation)) =
                self.scene.component_mut(id, ComponentKind::Animation)
            else {
                continue;
            };
            let Some(sample) = advance_animation(animation, delta) else {
                continue;
            };
            if let Ok(Component::Transform(transform)) =
                self.scene.component_mut(id, ComponentKind::Transform)
            {
                sample.apply(transform);
            }
            // The cached render data has to follow the entity, or the animation would
            // move the object on screen but leave the culling bounds where they were.
            let slot = id.raw() as usize;
            let Some(cached) = self.instance_cache.get_mut(slot).and_then(|c| c.as_mut()) else {
                continue;
            };
            let Ok(world) = self.scene.world_transform(id) else {
                continue;
            };
            cached.model = world;
            cached.center = world.transform_point3(cached.local_center);
            cached.radius = cached.local_radius * world.x_axis.length();
        }
    }

    /// Builds the render cache and the spatial index from the scene.
    ///
    /// The cache is indexed directly by entity id: a hash lookup per candidate was a
    /// measurable cost when tens of thousands of candidates are tested every frame. The
    /// cache is built again once the meshes are loaded, because the real bounds of a mesh
    /// are only known after the import.
    fn build_instance_cache(&mut self) {
        self.instance_cache = vec![None; self.scene.next_entity_id as usize];
        *self.seen_stamps.borrow_mut() = vec![0; self.instance_cache.len()];
        self.mesh_grid.clear();
        self.terrain_entities.clear();
        self.water_volumes.clear();
        self.animated_entities.clear();
        self.skeletal_entities.clear();
        self.audio_voices.clear();
        self.particle_emitters.clear();
        self.particle_world.clear();
        self.articulated_ragdolls.clear();
        self.children_index.clear();
        let entities: Vec<EntityId> = self.scene.entities.keys().copied().collect();
        for id in entities {
            let Some(entity) = self.scene.entity(id).ok() else {
                continue;
            };
            if let Some(Component::WaterVolume(volume)) =
                entity.components.get(&ComponentKind::WaterVolume)
            {
                self.water_volumes.push(*volume);
            }
            if let Some(parent) = entity.parent {
                self.children_index
                    .entry(parent)
                    .or_default()
                    .push(entity.id);
            }
            if entity.components.contains_key(&ComponentKind::Animation) {
                self.animated_entities.push(entity.id);
            }
            if entity
                .components
                .contains_key(&ComponentKind::SkeletalAnimation)
            {
                self.skeletal_entities.push(entity.id);
            }
            // Audio sources resolve once here: decode the WAV and register it
            // with the engine so the per-frame sync only passes numbers.
            if entity.visible
                && let Some(Component::AudioSource(source)) =
                    entity.components.get(&ComponentKind::AudioSource)
                && let Some(asset) = &source.asset
            {
                let key = asset.clone();
                if !self.audio.has_clip(&key) {
                    let path = self.project.paths().root().join(asset);
                    match std::fs::read(&path) {
                        Ok(bytes) => match vela_audio::decode_wav(&bytes) {
                            Ok(decoded) => {
                                log::info!(
                                    "audio clip '{asset}': {:.2}s at {} Hz",
                                    decoded.duration_seconds(),
                                    decoded.sample_rate
                                );
                                self.audio.register_clip(&key, decoded);
                            }
                            Err(error) => {
                                log::warn!("audio clip '{asset}' could not be decoded: {error}");
                            }
                        },
                        Err(error) => {
                            log::warn!("audio clip '{asset}' could not be read: {error}");
                        }
                    }
                }
                if self.audio.has_clip(&key) {
                    self.audio_voices.push(CachedVoice {
                        entity: entity.id,
                        clip: key,
                        volume: source.volume,
                        bus: source.bus.clone(),
                        spatial: source.spatial,
                        looping: source.looping,
                    });
                }
            }
            if entity.visible
                && let Some(Component::Ragdoll(ragdoll)) =
                    entity.components.get(&ComponentKind::Ragdoll)
                && let Ok(world) = self.scene.world_transform(entity.id)
            {
                self.articulated_ragdolls
                    .push(ArticulatedRagdollInstance::from_component(
                        entity.id, ragdoll, world,
                    ));
            }
            if entity.visible
                && let Some(Component::Particles(particles)) =
                    entity.components.get(&ComponentKind::Particles)
            {
                self.particle_emitters.push((entity.id, particles.spec()));
            }
            if !entity.visible || !entity.components.contains_key(&ComponentKind::Mesh) {
                continue;
            }
            let Some(Component::Mesh(mesh)) = entity.components.get(&ComponentKind::Mesh) else {
                continue;
            };
            let Ok(world) = self.scene.world_transform(entity.id) else {
                continue;
            };
            let material = match entity.components.get(&ComponentKind::Material) {
                Some(Component::Material(material)) => material.clone(),
                _ => Default::default(),
            };
            let asset_key = mesh.asset.clone();
            // An instance batch: the entity's bounds are the whole batch's,
            // not the prototype mesh's, and the batch is never a grass card.
            let batch = match entity.components.get(&ComponentKind::Instances) {
                Some(Component::Instances(instances)) if !instances.source.is_empty() => {
                    let source = instances.source.clone();
                    match self.instance_batches.get(&source) {
                        Some(cached) => cached.clone(),
                        None => {
                            let path = self.project.paths().root().join(&source);
                            let loaded = match InstanceBatch::load(&path) {
                                Ok(batch) => {
                                    log::info!(
                                        "instance batch '{source}': {} instances",
                                        batch.len()
                                    );
                                    Some(std::sync::Arc::new(batch))
                                }
                                Err(error) => {
                                    log::warn!(
                                        "instance batch '{source}' could not be loaded: {error}"
                                    );
                                    None
                                }
                            };
                            self.instance_batches.insert(source, loaded.clone());
                            loaded
                        }
                    }
                }
                _ => None,
            };
            let is_terrain = asset_key
                .as_deref()
                .is_some_and(|asset| asset.contains("terrain"));
            let is_grass = batch.is_none()
                && asset_key
                    .as_deref()
                    .is_some_and(|asset| asset.contains("grass"));
            let batch_bounds = batch.as_ref().map(|batch| batch.bounds());
            let (local_center, center, radius) = batch_bounds
                .map(|(min, max)| {
                    let scale = world
                        .x_axis
                        .length()
                        .max(world.y_axis.length())
                        .max(world.z_axis.length());
                    let center = (min + max) * 0.5;
                    let radius = (max - min).length() * 0.5 * scale;
                    (center, world.transform_point3(center), radius)
                })
                .or_else(|| {
                    asset_key
                        .as_deref()
                        .and_then(|asset| self.renderer.mesh_bounds_sphere(asset))
                        .map(|(center, radius)| {
                            (
                                center,
                                world.transform_point3(center),
                                radius * world.x_axis.length(),
                            )
                        })
                })
                .unwrap_or_else(|| {
                    // Primitives have no uploaded bounds to ask: approximate
                    // from the unit shapes and scale through the transform,
                    // or a scaled primitive (a 40 m terrain) would be culled
                    // as soon as the camera left its origin.
                    let (local_center, local_radius) = match mesh.primitive {
                        PrimitiveKind::Cube => (Vec3::ZERO, 1.75),
                        PrimitiveKind::Sphere => (Vec3::ZERO, 1.0),
                        PrimitiveKind::Plane => (Vec3::ZERO, 1.42),
                        PrimitiveKind::Cylinder => (Vec3::ZERO, 1.42),
                        PrimitiveKind::Terrain => (Vec3::new(0.0, 0.21, 0.0), 1.45),
                    };
                    (
                        local_center,
                        world.transform_point3(local_center),
                        local_radius * world.x_axis.length(),
                    )
                });
            // The vegetation moves with the wind. The material's sway flag
            // decides first (full wind on flagged primitive canopies too);
            // unflagged materials keep the asset-filename heuristic. The
            // sway of the top of the mesh is a world distance, so it is not
            // changed by the scale of the instance, and the sway reaching
            // the shader is also the mark of a leaf for translucency.
            // Primitives have no uploaded height to normalise the bend by,
            // so `wind_height_for` falls back to the primitive shape's own
            // height (asset meshes keep theirs, once uploaded — the cache
            // is rebuilt after the meshes load).
            let wind =
                wind_from_material(&material, asset_key.as_deref()) * self.render.wind_strength;
            let wind_height = wind_height_for(
                asset_key.as_deref(),
                asset_key
                    .as_deref()
                    .and_then(|asset| self.renderer.mesh_local_height(asset)),
                mesh.primitive,
                world.y_axis.length(),
            );
            let slot = entity.id.raw() as usize;
            if slot >= self.instance_cache.len() {
                self.instance_cache.resize(slot + 1, None);
            }
            // Wide meshes (large terrains especially) would otherwise be
            // inserted into thousands of cells and drawn once per cell —
            // the Emerald Horizons showcase measured 16M triangles of pure
            // overdraw that way. Like the editor's wide list, they bypass
            // the grid and are always tested.
            if is_terrain || radius > 64.0 {
                self.terrain_entities.push(entity.id);
            } else {
                // The index is keyed by the mesh's own bounds, not by the entity's
                // translation. Some meshes — the pond water for instance — carry their
                // vertices in world space and sit at the origin, so the translation would
                // put them in a cell the camera never looks at.
                let min_x = ((center.x - radius) / 32.0).floor() as i32;
                let max_x = ((center.x + radius) / 32.0).floor() as i32;
                let min_z = ((center.z - radius) / 32.0).floor() as i32;
                let max_z = ((center.z + radius) / 32.0).floor() as i32;
                for cell_x in min_x..=max_x {
                    for cell_z in min_z..=max_z {
                        self.mesh_grid
                            .entry((cell_x, cell_z))
                            .or_default()
                            .push(slot);
                    }
                }
            }
            self.instance_cache[slot] = Some(CachedInstance {
                model: world,
                local_center,
                center,
                radius,
                local_radius: radius / world.x_axis.length().max(0.001),
                is_grass,
                visible: entity.visible,
                primitive: mesh.primitive,
                terrain: (mesh.primitive == PrimitiveKind::Terrain)
                    .then(|| vela_renderer::TerrainMeshParams::from_mesh_component(mesh)),
                terrain_deltas: mesh.terrain_deltas.clone(),
                asset: asset_key,
                texture: material.base_color_texture.clone(),
                base_color: material.base_color,
                metallic: material.metallic,
                roughness: material.roughness,
                emissive_color: material.emissive,
                emissive_factor: material.emissive_factor,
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
                splat_blend: material.splat_texture.is_some(),
                water: material.water,
                alpha_cutout: material.alpha_cutout,
                alpha_threshold: material.alpha_threshold,
                wind,
                wind_height,
                // The material's terrain_paint flag decides whether the
                // scene shader bands this surface by slope and height.
                terrain_paint: terrain_paint_from_material(&material),
                instances: batch,
            });
        }
        // Flatten the build-time hash map into a dense row-major array. The
        // per-frame grid walk visits up to (2r+1)² cells (r from
        // `grid_cell_radius`, clamped to the built grid below); array
        // indexing there replaced a hash lookup per cell.
        self.mesh_grid_dense.clear();
        self.mesh_grid_stride = 0;
        self.mesh_grid_origin = (0, 0);
        let cell_count = self.mesh_grid.len();
        if cell_count > 0 {
            let mut min_x = i32::MAX;
            let mut max_x = i32::MIN;
            let mut min_z = i32::MAX;
            let mut max_z = i32::MIN;
            for &(cell_x, cell_z) in self.mesh_grid.keys() {
                min_x = min_x.min(cell_x);
                max_x = max_x.max(cell_x);
                min_z = min_z.min(cell_z);
                max_z = max_z.max(cell_z);
            }
            let stride = (max_x - min_x + 1).max(0) as usize;
            let rows = (max_z - min_z + 1).max(0) as usize;
            let mut dense = vec![Vec::new(); stride * rows];
            for ((cell_x, cell_z), ids) in std::mem::take(&mut self.mesh_grid) {
                let index = (cell_z - min_z) as usize * stride + (cell_x - min_x) as usize;
                if let Some(slot) = dense.get_mut(index) {
                    *slot = ids;
                }
            }
            self.mesh_grid_dense = dense;
            self.mesh_grid_origin = (min_x, min_z);
            self.mesh_grid_stride = stride;
        }
        log::info!(
            "instance cache built: {} entities, {} cells",
            self.instance_cache
                .iter()
                .filter(|entry| entry.is_some())
                .count(),
            cell_count
        );
    }

    fn camera(&self) -> Camera {
        let base = self
            .active_camera
            .and_then(|id| camera_from_entity(&self.scene, id))
            .unwrap_or_default();
        match self.camera_override {
            Some((position, target, fov)) => Camera {
                position,
                target,
                projection: match fov {
                    Some(degrees) => CameraProjection::Perspective {
                        vertical_fov_degrees: degrees,
                    },
                    None => base.projection,
                },
                ..base
            },
            None => base,
        }
    }

    fn load_asset_meshes(&mut self) {
        if self.mesh_assets_loaded {
            return;
        }
        let root = self.project.paths().root().to_path_buf();
        // Group entities by asset: a large scene has 114k entities but only ~8 unique GLBs. Each GLB
        // is imported exactly once and the resulting material is applied to every user.
        let mut users: HashMap<String, Vec<EntityId>> = HashMap::new();
        for entity in self.scene.entities.values() {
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
        for (asset, entity_ids) in users {
            self.loaded_assets.insert(asset.clone());
            let (path_part, primitive_index) = split_asset_key(&asset);
            let path = self.project.paths().resolve_existing(path_part);
            let result = path.map_err(anyhow::Error::from).and_then(|path| {
                let imported = load_model_primitive(&path, primitive_index)?;
                if !self
                    .renderer
                    .load_asset_mesh(&self.gpu.device, &asset, &imported.data)
                {
                    anyhow::bail!(
                        "mesh '{asset}' was not uploaded because a GPU safety limit was reached"
                    );
                }
                // Batch prototype meshes draw at full detail by design; a LOD
                // or an impostor would throw away the geometry the import worked
                // to preserve.
                let is_batch_asset = entity_ids.iter().any(|id| {
                    self.scene.entity(*id).is_ok_and(|entity| {
                        entity.components.contains_key(&ComponentKind::Instances)
                    })
                });
                // A front-on baked image of the asset for its far LOD.
                if !is_batch_asset {
                    self.renderer.bake_impostor(
                        &self.gpu.device,
                        &self.gpu.queue,
                        &asset,
                        &imported.data,
                    );
                }
                // Coarser LODs for the distance selection. Skinned meshes
                // keep their base (their influences are not decimated) and
                // tiny meshes are not worth it.
                if !is_batch_asset && imported.skin.is_none() && imported.data.indices.len() >= 96 {
                    for level in 1..=2 {
                        let lod = vela_renderer::lod_mesh(&imported.data, level);
                        if lod.indices.is_empty()
                            || lod.indices.len() >= imported.data.indices.len()
                        {
                            continue;
                        }
                        let key = vela_renderer::lod_asset_key(&asset, level);
                        let _ = self.renderer.load_asset_mesh(&self.gpu.device, key, &lod);
                    }
                }
                if let Some(skin) = imported.skin {
                    for id in &entity_ids {
                        // The asset owns the skeleton and clips; an authored
                        // component keeps its playback settings.
                        match self
                            .scene
                            .component_mut(*id, ComponentKind::SkeletalAnimation)
                        {
                            Ok(Component::SkeletalAnimation(existing)) => {
                                existing.adopt_asset(skin.skeleton.clone(), skin.clips.clone());
                            }
                            _ => {
                                let mut component = vela_scene::SkeletalAnimationComponent {
                                    loop_mode: vela_scene::LoopMode::Loop,
                                    ..Default::default()
                                };
                                component.adopt_asset(skin.skeleton.clone(), skin.clips.clone());
                                let _ = self
                                    .scene
                                    .add_component(*id, Component::SkeletalAnimation(component));
                            }
                        }
                    }
                }
                if !imported.data.morph_weights.is_empty() {
                    let weights = imported.data.morph_weights.clone();
                    for id in &entity_ids {
                        // An authored weight list wins over the asset's.
                        let has = self.scene.entity(*id).is_ok_and(|entity| {
                            entity.components.contains_key(&ComponentKind::MorphWeights)
                        });
                        if has {
                            continue;
                        }
                        let _ = self.scene.add_component(
                            *id,
                            Component::MorphWeights(vela_scene::MorphWeightsComponent {
                                weights: weights.clone(),
                            }),
                        );
                    }
                }
                let Some(material) = imported.material else {
                    // The glTF has no material of its own: the material authored in the
                    // scene stays in charge. Applying the glTF default (white, fully
                    // metallic) would wipe out authored materials such as the pond water.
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
                        self.renderer.load_texture(
                            &self.gpu.device,
                            &self.gpu.queue,
                            &key,
                            &texture.rgba,
                            texture.width,
                            texture.height,
                        );
                    } else {
                        self.renderer.load_data_texture(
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
                for id in &entity_ids {
                    let current = self
                        .scene
                        .component(*id, ComponentKind::Material)
                        .ok()
                        .and_then(|component| match component {
                            Component::Material(material) => Some(material.clone()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    let mut merged = current;
                    merged.base_color = material.base_color;
                    merged.metallic = material.metallic_factor;
                    merged.roughness = material.roughness_factor;
                    merged.emissive_factor = material.emissive_factor;
                    if maps.base_color.is_some() {
                        merged.base_color_texture = maps.base_color.clone();
                    }
                    if maps.normal.is_some() {
                        merged.normal_texture = maps.normal.clone();
                    }
                    if maps.metallic_roughness.is_some() {
                        merged.metallic_roughness_texture = maps.metallic_roughness.clone();
                    }
                    if maps.occlusion.is_some() {
                        merged.occlusion_texture = maps.occlusion.clone();
                    }
                    if maps.emissive.is_some() {
                        merged.emissive_texture = maps.emissive.clone();
                    }
                    if let Ok(Component::Material(existing)) =
                        self.scene.component_mut(*id, ComponentKind::Material)
                    {
                        *existing = merged;
                    } else {
                        let _ = self.scene.add_component(*id, Component::Material(merged));
                    }
                }
                Ok(())
            });
            if let Err(error) = result {
                log::warn!("Could not load mesh '{asset}': {error}");
            }
        }
        self.mesh_assets_loaded = true;
    }

    /// Uploads PNG textures referenced directly by authored Material components.
    /// Uploads the material textures of the instances drawn this frame, each
    /// once: a texture streams in the first time something that uses it is
    /// visible, instead of the whole project being uploaded at startup.
    fn ensure_instance_textures(&mut self, instances: &[RenderInstance]) {
        let root = self.project.paths().root().to_path_buf();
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
                    && !self.renderer.has_asset_texture(path)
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
            if let Err(error) = self.renderer.load_texture_file(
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
    /// Advances every emitter system by this frame's delta.
    fn update_particles(&mut self, delta: f32) {
        if self.particle_emitters.is_empty() {
            return;
        }
        // A destroyed or hidden emitter stops emitting (and is pruned) —
        // it must never keep spawning at the world origin.
        self.particle_emitters.retain(|(entity, _)| {
            self.scene
                .entity(*entity)
                .is_ok_and(|record| record.visible)
        });
        let emitters = self.particle_emitters.clone();
        for (entity, spec) in &emitters {
            let origin = self
                .scene
                .world_transform(*entity)
                .map(|model| model.w_axis.truncate().to_array())
                .unwrap_or_default();
            self.particle_world
                .system_mut(entity.raw(), entity.raw())
                .update(spec, origin, delta);
        }
        let alive: std::collections::HashSet<u64> =
            emitters.iter().map(|(entity, _)| entity.raw()).collect();
        self.particle_world.retain(|entity| alive.contains(&entity));
    }

    /// Pushes this frame's audio voices to the engine: positions for the
    /// spatial ones, the camera as listener. A scene with no audio sources
    /// costs one emptiness check.
    fn sync_audio(&self, camera: &Camera) {
        self.audio.tick();
        if self.audio_voices.is_empty() {
            return;
        }
        let listener = vela_audio::Listener {
            position: camera.position.to_array(),
            forward: (camera.target - camera.position).to_array(),
        };
        let descriptions: Vec<vela_audio::VoiceDesc> = self
            .audio_voices
            .iter()
            .map(|voice| vela_audio::VoiceDesc {
                entity: voice.entity,
                clip: voice.clip.clone(),
                volume: voice.volume,
                bus: voice.bus.clone(),
                spatial: voice.spatial,
                looping: voice.looping,
                position: if voice.spatial {
                    self.scene
                        .world_transform(voice.entity)
                        .map(|model| model.w_axis.truncate().to_array())
                        .unwrap_or_default()
                } else {
                    [0.0; 3]
                },
            })
            .collect();
        self.audio.sync(&descriptions, &listener);
    }

    fn render_instances(&mut self, camera: &Camera) -> Vec<RenderInstance> {
        let mut instances = Vec::new();
        let mut considered = 0_usize;
        let mut hidden = 0_usize;
        let mut culled = 0_usize;
        // Skinned entities: one palette per entity for this frame.
        let mut palettes: HashMap<EntityId, Arc<[glam::Mat4]>> = HashMap::new();
        for id in &self.skeletal_entities {
            if let Ok(Component::SkeletalAnimation(animation)) =
                self.scene.component(*id, ComponentKind::SkeletalAnimation)
            {
                palettes.insert(*id, Arc::from(animation.joint_matrices()));
            }
        }
        // Blend-shape weights per entity, read live so a script's change
        // reaches the frame.
        let mut morph_weights: HashMap<EntityId, [f32; 4]> = HashMap::new();
        for entity in self.scene.entities.values() {
            if let Some(Component::MorphWeights(component)) =
                entity.components.get(&ComponentKind::MorphWeights)
            {
                morph_weights.insert(
                    entity.id,
                    [
                        component.weight(0),
                        component.weight(1),
                        component.weight(2),
                        component.weight(3),
                    ],
                );
            }
        }
        let center = (
            (camera.position.x / GRID_CELL_SIZE).floor() as i32,
            (camera.position.z / GRID_CELL_SIZE).floor() as i32,
        );
        // The reach of the grid follows the distance at which the meshes are
        // drawn: the project's view distance (2000 m by default), with the
        // foliage cap inside it for vegetation. When the two drift apart,
        // the trees appear out of nothing in the middle of the picture.
        let draw_distance = clamped_distance(self.render.view_distance, 2000.0, 100.0, 10_000.0);
        let foliage_distance = clamped_distance(self.render.foliage_distance, 420.0, 50.0, 5000.0);
        let cell_radius = grid_cell_radius(draw_distance);
        // The direction the camera looks at. It has to be a unit vector: the cone test
        // below compares it with a distance.
        let forward = (camera.target - camera.position).normalize_or_zero();
        // Visit only the part of the square walk that intersects the built
        // grid, and index the dense array directly.
        let (dx_min, dx_max, dz_min, dz_max) = if self.mesh_grid_stride > 0 {
            let rows = self
                .mesh_grid_dense
                .len()
                .checked_div(self.mesh_grid_stride)
                .unwrap_or(0) as i32;
            (
                (-cell_radius).max(self.mesh_grid_origin.0 - center.0),
                cell_radius
                    .min(self.mesh_grid_origin.0 + self.mesh_grid_stride as i32 - 1 - center.0),
                (-cell_radius).max(self.mesh_grid_origin.1 - center.1),
                cell_radius.min(self.mesh_grid_origin.1 + rows - 1 - center.1),
            )
        } else {
            (1, -1, 1, -1)
        };
        // An entity whose bounds span several cells sits in each of them;
        // without this guard it would be drawn once per overlapping cell.
        // Epoch stamps: one array write per candidate, no hashing.
        let seen_epoch = {
            let next = self.seen_epoch.get().wrapping_add(1);
            let next = if next == 0 {
                self.seen_stamps
                    .borrow_mut()
                    .iter_mut()
                    .for_each(|stamp| *stamp = 0);
                1
            } else {
                next
            };
            self.seen_epoch.set(next);
            next
        };
        for dx in dx_min..=dx_max {
            for dz in dz_min..=dz_max {
                let index = (center.1 + dz - self.mesh_grid_origin.1) as usize
                    * self.mesh_grid_stride
                    + (center.0 + dx - self.mesh_grid_origin.0) as usize;
                let Some(ids) = self.mesh_grid_dense.get(index) else {
                    continue;
                };
                for slot in ids {
                    let mut stamps = self.seen_stamps.borrow_mut();
                    if *slot >= stamps.len() {
                        stamps.resize(*slot + 1, 0);
                    }
                    if stamps[*slot] == seen_epoch {
                        continue;
                    }
                    stamps[*slot] = seen_epoch;
                    drop(stamps);
                    let Some(cached) = self.instance_cache.get(*slot).and_then(|c| c.as_ref())
                    else {
                        continue;
                    };
                    if !cached.visible {
                        hidden += 1;
                        continue;
                    }
                    considered += 1;
                    // Camera-relative culling using the mesh's real bounding sphere. Using only the
                    // entity translation culled the 1 km terrain as soon as the player walked away
                    // from the world origin.
                    let to_instance = cached.center - camera.position;
                    // One square root for the distance, not three: every test
                    // below (visibility, thinning, LOD) reads the same value.
                    let distance = to_instance.length();
                    // Grass uses the same shared distance and stable density
                    // thinning as the editor. The 32 m grid above has already
                    // limited this loop to cells around the camera; the density
                    // test then removes a distance-dependent share of the cards
                    // instead of imposing either the old 96-card cap or a hard
                    // 12 m ring. The slot is the entity id, so the surviving
                    // subset is identical in the editor viewport.
                    let max_distance = if cached.is_grass {
                        foliage_distance.min(draw_distance)
                    } else {
                        draw_distance
                    };
                    if !vela_renderer::is_visible(to_instance, forward, cached.radius, max_distance)
                    {
                        if culled < 3 {
                            log::info!(
                                "culled: center {:?} radius {:.1} distance {:.1} dot {:.1} forward {:?} max {:.0}",
                                cached.center,
                                cached.radius,
                                distance,
                                to_instance.dot(forward),
                                forward,
                                max_distance
                            );
                        }
                        culled += 1;
                        continue;
                    }
                    if cached.is_grass
                        && !vela_renderer::keep_vegetation(
                            *slot as u64,
                            (distance - cached.radius).max(0.0),
                        )
                    {
                        continue;
                    }
                    let mut instance = cached.to_render_instance();
                    // Distant meshes swap to a coarser LOD when one is uploaded.
                    // Instance batches draw their prototype at full detail and
                    // skip the impostor path.
                    let is_batch = cached.instances.is_some();
                    let level = if is_batch {
                        0
                    } else {
                        vela_renderer::lod_level_for_distance(distance.max(1.0), cached.radius)
                    };
                    if !is_batch && let Some(asset) = &cached.asset {
                        for candidate in (1..=level).rev() {
                            let key = vela_renderer::lod_asset_key(asset, candidate);
                            if self.renderer.has_asset_mesh(&key) {
                                instance.asset = Some(key);
                                break;
                            }
                        }
                        // Past the last LOD, the baked impostor faces the
                        // camera as a single cutout quad. The key is only
                        // built when it can be used: formatting it for every
                        // instance was an allocation per frame.
                        if level >= 2 {
                            let impostor = format!("impostor/{asset}");
                            if self.renderer.has_asset_texture(&impostor) {
                                instance.asset = None;
                                instance.primitive = PrimitiveKind::Plane;
                                instance.billboard = true;
                                instance.maps.base_color = Some(impostor);
                                instance.alpha_cutout = true;
                                instance.alpha_threshold = 0.2;
                                instance.cast_shadow = false;
                            }
                        }
                    }
                    // Distant primitives swap to a decimated variant.
                    instance.lod = level;
                    if let Some(palette) = palettes.get(&EntityId(*slot as u64)) {
                        instance.joints = Some(palette.clone());
                    }
                    if let Some(weights) = morph_weights.get(&EntityId(*slot as u64)) {
                        instance.morph_weights = *weights;
                    }
                    instances.push(instance);
                }
            }
        }
        // What the culling did this frame: the counts that explain a frame
        // with fewer instances than the scene has entities.
        log::info!(
            "instances: {} submitted, {} considered, {} culled by view, {} hidden",
            instances.len(),
            considered,
            culled,
            hidden
        );
        // Particles ride along as tiny emissive cubes through the normal
        // instanced path — no dedicated pipeline until they earn one.
        for (entity, spec) in &self.particle_emitters {
            let emitter_gone_or_hidden = match self.scene.entity(*entity) {
                Ok(record) => !record.visible,
                Err(_) => true,
            };
            if emitter_gone_or_hidden {
                continue;
            }
            let Some(system) = self.particle_world.get(entity.raw()) else {
                continue;
            };
            for particle in system.particles() {
                let fade = (1.0 - particle.age / particle.life.max(0.001)).clamp(0.0, 1.0);
                let scale = (particle.size * (0.4 + 0.6 * fade)).max(0.001);
                instances.push(RenderInstance {
                    primitive: PrimitiveKind::Cube,
                    model: glam::Mat4::from_scale_rotation_translation(
                        glam::Vec3::splat(scale),
                        glam::Quat::IDENTITY,
                        glam::Vec3::from_array(particle.position),
                    ),
                    base_color: [0.02, 0.02, 0.02, 1.0],
                    // The faded colour rides emissive_factor: the shader's
                    // emissive term is factor*map + base*emissive_color, and
                    // a near-black base would dim emissive_color 50x.
                    emissive_factor: [
                        spec.color[0] * fade,
                        spec.color[1] * fade,
                        spec.color[2] * fade,
                    ],
                    emissive_color: [0.0; 3],
                    cast_shadow: false,
                    ..RenderInstance::default()
                });
            }
        }
        // Articulated XPBD ragdolls render each bone capsule directly in its
        // simulated world pose (head as a sphere for readability).
        for ragdoll in &self.articulated_ragdolls {
            let hidden = matches!(self.scene.entity(ragdoll.entity), Ok(record) if !record.visible)
                || self.scene.entity(ragdoll.entity).is_err();
            if !hidden {
                ragdoll.push_render_instances(&mut instances);
            }
        }
        // Large terrain meshes are indexed at the origin; always include them regardless of grid
        // radius.
        for id in &self.terrain_entities {
            if let Some(cached) = self
                .instance_cache
                .get(id.raw() as usize)
                .and_then(|cached| cached.as_ref())
                && cached.visible
            {
                instances.push(cached.to_render_instance());
            }
        }
        // Chunked terrain components stream their LOD meshes around the camera.
        self.append_terrain_instances(&mut instances, camera, forward, draw_distance);
        // Ribbons of every Spline component.
        self.append_spline_instances(&mut instances, camera, forward, draw_distance);
        instances
    }

    /// Ribbons of every visible `Spline` component, uploaded by content and
    /// drawn through the ordinary asset-mesh path.
    fn append_spline_instances(
        &mut self,
        instances: &mut Vec<RenderInstance>,
        camera: &Camera,
        forward: Vec3,
        view_distance: f32,
    ) {
        let splines: Vec<(
            EntityId,
            vela_scene::SplineComponent,
            vela_scene::MaterialComponent,
        )> = self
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
                    _ => Default::default(),
                };
                Some((entity.id, spline.clone(), material))
            })
            .collect();
        for (id, spline, material) in splines {
            let Ok(model) = self.scene.world_transform(id) else {
                continue;
            };
            let mut minimum = Vec3::splat(f32::INFINITY);
            let mut maximum = Vec3::splat(f32::NEG_INFINITY);
            for point in &spline.spline.points {
                let world = model.transform_point3(*point);
                minimum = minimum.min(world);
                maximum = maximum.max(world);
            }
            let center = (minimum + maximum) * 0.5;
            let radius = (maximum - minimum).length() * 0.5 + spline.width;
            if !vela_renderer::is_visible(center - camera.position, forward, radius, view_distance)
            {
                continue;
            }
            let samples = ((spline.spline.length(256) / 0.5).ceil() as usize).clamp(8, 512);
            let key = vela_renderer::spline_ribbon_key(&spline.spline, spline.width, samples);
            if !self.renderer.has_asset_mesh(&key) {
                let data = vela_renderer::spline_ribbon(&spline.spline, spline.width, samples);
                let _ = self
                    .renderer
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

    /// Re-imports project files that changed on disk while the game runs (a
    /// development convenience): a texture or model is re-uploaded under its
    /// existing renderer keys. Scripts are not reloaded mid-run.
    fn apply_hot_reload(&mut self) {
        if self.last_file_poll.elapsed() < std::time::Duration::from_secs(1) {
            return;
        }
        self.last_file_poll = Instant::now();
        let roots = vec![
            self.project.paths().assets_dir(),
            self.project.paths().scripts_dir(),
        ];
        let root = self.project.paths().root().to_path_buf();
        for change in self.file_watch.poll(&roots) {
            let vela_core::reload::FileChange::Changed(path) = change else {
                continue;
            };
            let Some(relative) = path
                .strip_prefix(&root)
                .ok()
                .map(|relative| relative.to_string_lossy().replace('\\', "/"))
            else {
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
                    if self.renderer.reload_texture(
                        &self.gpu.device,
                        &self.gpu.queue,
                        &relative,
                        &rgba,
                        width,
                        height,
                    ) {
                        log::info!("hot reload: texture '{relative}'");
                    }
                }
                "glb" | "gltf" | "obj" => {
                    let keys = self.renderer.asset_mesh_keys_with_prefix(&relative);
                    for key in keys {
                        let (_, primitive_index) = split_asset_key(&key);
                        let Ok(imported) = load_model_primitive(&path, primitive_index) else {
                            continue;
                        };
                        if self
                            .renderer
                            .reload_asset_mesh(&self.gpu.device, &key, &imported.data)
                        {
                            log::info!("hot reload: mesh '{key}'");
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Streams the chunk meshes of every `Terrain` component around the camera.
    ///
    /// The chunks ride the ordinary asset-mesh path: each visible chunk is one
    /// instance with an identity model (its geometry is already in world
    /// metres). Entities sharing a source are streamed once.
    fn append_terrain_instances(
        &mut self,
        instances: &mut Vec<RenderInstance>,
        camera: &Camera,
        forward: Vec3,
        view_distance: f32,
    ) {
        let paths = self.project.paths().clone();
        let mut sources: Vec<(String, vela_scene::MaterialComponent, bool)> = Vec::new();
        let mut seen = HashSet::new();
        for entity in self.scene.entities.values() {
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
                _ => Default::default(),
            };
            sources.push((terrain.source.clone(), material, terrain.cast_shadow));
        }
        for (source, material, cast_shadow) in sources {
            let frame = self.terrain_streamer.select(
                &paths,
                &source,
                camera.position,
                forward,
                view_distance,
            );
            if let Some(splat) = &frame.splat {
                self.renderer.load_data_texture(
                    &self.gpu.device,
                    &self.gpu.queue,
                    &splat.key,
                    &splat.rgba,
                    splat.width,
                    splat.height,
                );
            }
            if let Some(error) = frame.error {
                log::error!("terrain '{source}': {error}");
            }
            for upload in &frame.uploads {
                let _ = self.renderer.load_asset_mesh(
                    &self.gpu.device,
                    upload.key.clone(),
                    &upload.data,
                );
            }
            if !frame.evicted.is_empty() {
                self.renderer.remove_asset_meshes(&frame.evicted);
            }
            for chunk in &frame.chunks {
                instances.push(terrain_render_instance(chunk, &material, cast_shadow));
            }
        }
    }
}

struct GamepadBackend {
    gilrs: Gilrs,
    active: Option<GamepadId>,
}

impl GamepadBackend {
    fn new() -> std::result::Result<Self, Box<gilrs::Error>> {
        let gilrs = Gilrs::new().map_err(Box::new)?;
        let active = gilrs.gamepads().next().map(|(id, _)| id);
        Ok(Self { gilrs, active })
    }

    fn poll(&mut self, input: &mut InputState) {
        while let Some(event) = self.gilrs.next_event() {
            match event.event {
                GilrsEvent::Connected if self.active.is_none() => {
                    self.active = Some(event.id);
                }
                GilrsEvent::Disconnected if self.active == Some(event.id) => {
                    input.clear_gamepad();
                    self.active = self.first_connected();
                }
                GilrsEvent::ButtonPressed(button, _)
                    if self.active == Some(event.id)
                        && let Some(button) = gamepad_button(button) =>
                {
                    input.set_gamepad_button(button, true);
                }
                GilrsEvent::ButtonReleased(button, _)
                    if self.active == Some(event.id)
                        && let Some(button) = gamepad_button(button) =>
                {
                    input.set_gamepad_button(button, false);
                }
                GilrsEvent::ButtonChanged(button, value, _)
                    if self.active == Some(event.id)
                        && let Some(button) = gamepad_button(button) =>
                {
                    input.set_gamepad_button(button, value > 0.0);
                }
                GilrsEvent::AxisChanged(axis, value, _)
                    if self.active == Some(event.id)
                        && let Some(axis) = gamepad_axis(axis) =>
                {
                    input.set_gamepad_axis(axis, value);
                }
                _ => {}
            }
        }
        self.gilrs.inc();
    }

    fn first_connected(&self) -> Option<GamepadId> {
        self.gilrs.gamepads().next().map(|(id, _)| id)
    }
}

fn gamepad_button(button: GilrsButton) -> Option<GamepadButton> {
    match button {
        GilrsButton::South => Some(GamepadButton::South),
        GilrsButton::East => Some(GamepadButton::East),
        GilrsButton::West => Some(GamepadButton::West),
        GilrsButton::North => Some(GamepadButton::North),
        GilrsButton::LeftTrigger => Some(GamepadButton::LeftShoulder),
        GilrsButton::RightTrigger => Some(GamepadButton::RightShoulder),
        GilrsButton::LeftTrigger2 => Some(GamepadButton::LeftTrigger),
        GilrsButton::RightTrigger2 => Some(GamepadButton::RightTrigger),
        GilrsButton::Select => Some(GamepadButton::Select),
        GilrsButton::Start => Some(GamepadButton::Start),
        GilrsButton::LeftThumb => Some(GamepadButton::LeftThumb),
        GilrsButton::RightThumb => Some(GamepadButton::RightThumb),
        GilrsButton::DPadUp => Some(GamepadButton::DPadUp),
        GilrsButton::DPadDown => Some(GamepadButton::DPadDown),
        GilrsButton::DPadLeft => Some(GamepadButton::DPadLeft),
        GilrsButton::DPadRight => Some(GamepadButton::DPadRight),
        _ => None,
    }
}

fn gamepad_axis(axis: GilrsAxis) -> Option<GamepadAxis> {
    match axis {
        GilrsAxis::LeftStickX => Some(GamepadAxis::LeftX),
        GilrsAxis::LeftStickY => Some(GamepadAxis::LeftY),
        GilrsAxis::RightStickX => Some(GamepadAxis::RightX),
        GilrsAxis::RightStickY => Some(GamepadAxis::RightY),
        _ => None,
    }
}

/// The swapchain present mode for the project's vsync setting.
///
/// Mirrors the editor's fix in `vela-editor/src/app.rs`: `vsync: false`
/// must not use `AutoNoVsync`, which wgpu 30 resolves to `Immediate`
/// first. Measured on this Windows/Vulkan path (RTX 3060 Ti, wgpu
/// 30.0.2): `Immediate` and explicit `Mailbox` submit and present
/// successfully but never composite — the window stayed blank white
/// (`vsync: false` projects). `Fifo` and `FifoRelaxed` display
/// correctly, so the no-vsync choice is `FifoRelaxed` when offered
/// (it only tears when the app outruns the refresh), else `Fifo`.
/// `Immediate` and `Mailbox` are never chosen.
/// A measured GPU pass time, or why there is none.
///
/// A zero time with samples counted means the timestamps resolved to
/// nothing (seen on the Medium preset of the Pine Forest benchmark);
/// printing 1000/0 as a frame rate is worse than saying it is unmeasured.
fn format_gpu_pass(milliseconds: f32, samples: u32) -> String {
    if samples == 0 {
        return "not measured (the device does not support timestamp queries)".to_owned();
    }
    if milliseconds.is_nan() || milliseconds <= 0.0 {
        return format!("not measured ({samples} samples resolved to no time)");
    }
    format!(
        "{milliseconds:.2} ms ({:.1} FPS, {samples} samples)",
        1000.0 / milliseconds
    )
}

fn presentation_mode(vsync: bool, supported: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    if vsync {
        wgpu::PresentMode::Fifo
    } else if supported.contains(&wgpu::PresentMode::FifoRelaxed) {
        wgpu::PresentMode::FifoRelaxed
    } else {
        wgpu::PresentMode::Fifo
    }
}

/// The sun's screen UV, whether it is on screen (1 or 0) and the strength
/// of the screen-space light shafts, from the camera and the scene's
/// directional light. `(0.5, 0.5, 0, 0)` means no shafts.
fn sun_screen_position(
    camera: &Camera,
    aspect: f32,
    light: Option<&vela_renderer::DirectionalLight>,
) -> ([f32; 2], f32, f32) {
    let Some(light) = light else {
        return ([0.5, 0.5], 0.0, 0.0);
    };
    // The light's direction is the way its rays travel: the sun is the other way.
    let toward_sun = (-light.direction).normalize_or_zero();
    if toward_sun == glam::Vec3::ZERO {
        return ([0.5, 0.5], 0.0, 0.0);
    }
    let point = camera.position + toward_sun * 1000.0;
    let clip = camera.view_projection(aspect) * point.extend(1.0);
    if clip.w <= 0.0 {
        // The sun is behind the camera.
        return ([0.5, 0.5], 0.0, 0.0);
    }
    let ndc = glam::Vec2::new(clip.x, clip.y) / clip.w;
    let uv = [ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5];
    let on_screen = (0.0..=1.0).contains(&uv[0]) && (0.0..=1.0).contains(&uv[1]);
    let intensity = (light.intensity * 0.08).clamp(0.0, 0.5);
    ([uv[0], uv[1]], if on_screen { 1.0 } else { 0.0 }, intensity)
}
/// The runtime's path-traced mode: the per-frame plan and the scene
/// revision it belongs to.
///
/// The CPU tracer is the fallback renderer, so the mode is progressive: a
/// pass is traced when the plan says one is due and the rasterized frame
/// keeps presenting in between. The display of the resolved image is the
/// GPU half, wired with the GPU session.
struct PathTraceMode {
    plan: vela_scene::PathTracePlan,
    /// Bumped whenever the scene changes (a scene switch or an edit), so
    /// the accumulation never averages two different worlds.
    epoch: u64,
}

impl PathTraceMode {
    fn new(samples: u32) -> Self {
        Self {
            plan: vela_scene::PathTracePlan::new(samples),
            epoch: 0,
        }
    }

    fn on_scene_changed(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// The resolution of the accumulated image.
    fn resolved_size(&self) -> (u32, u32) {
        self.plan.accumulator().size()
    }

    /// Runs one bounded CPU pass when the plan says one is due, and returns
    /// the resolved image (denoised when asked) once the pass is in.
    ///
    /// The pass is the offline tracer at one sample per pixel with one
    /// bounce - the fallback's quality, not the GPU tracer's. It runs on the
    /// calling thread: at the default half-resolution scale a heavy scene
    /// takes seconds per pass, which is why the mode accumulates instead of
    /// finishing in one frame.
    fn trace(
        &mut self,
        snapshot: &vela_scene::SceneSnapshot,
        camera: &vela_scene::SceneCamera,
        sky_hdri: Option<&vela_scene::HdriImage>,
        window: (u32, u32),
        scale: f32,
        denoise: bool,
    ) -> Option<Vec<[f32; 3]>> {
        let (width, height) =
            self.plan
                .begin_frame(path_trace_revision(camera, self.epoch), window, scale)?;
        let settings = vela_scene::SceneRenderSettings {
            width,
            height,
            // Each pass gets its own noise.
            seed: u64::from(self.plan.accumulator().sample_count()),
            samples_per_pixel: 1,
            shadow_samples: 1,
            hemisphere_samples: 2,
            bounce_samples: 1,
            max_bounces: 2,
            sun_angular_diameter_degrees: 2.0,
        };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let pixels =
            vela_scene::render_scene_hdr(snapshot, camera, &settings, sky_hdri, &cancel, &|_| {})
                .ok()?;
        if !self.plan.add_pass(&pixels) {
            return None;
        }
        if denoise {
            self.plan.resolved_denoised(2)
        } else {
            self.plan.resolved().map(<[[f32; 3]]>::to_vec)
        }
    }
}

/// Whether the cached trace snapshot must be rebuilt for `revision`.
fn trace_snapshot_is_stale(
    cached: Option<&(u64, vela_scene::SceneSnapshot)>,
    revision: u64,
) -> bool {
    match cached {
        Some((cached, _)) => *cached != revision,
        None => true,
    }
}

/// The runtime camera as the offline tracer's camera.
fn scene_camera_from_runtime(camera: &Camera) -> vela_scene::SceneCamera {
    vela_scene::SceneCamera {
        position: camera.position.to_array(),
        forward: (camera.target - camera.position).to_array(),
        projection: match camera.projection {
            CameraProjection::Perspective {
                vertical_fov_degrees,
            } => vela_scene::SceneProjection::Perspective {
                vertical_fov_degrees,
            },
            CameraProjection::Orthographic { vertical_size } => {
                vela_scene::SceneProjection::Orthographic { vertical_size }
            }
        },
        near: camera.near,
        far: camera.far,
    }
}

/// The identity of a path-traced view: the camera pose and the scene
/// revision, hashed (FNV-1a) so any change restarts the accumulation.
fn path_trace_revision(camera: &vela_scene::SceneCamera, scene_epoch: u64) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for value in camera.position.iter().chain(camera.forward.iter()) {
        for byte in value.to_bits().to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash ^ scene_epoch.wrapping_mul(0x9e37_79b9_7f4a_7c15)
}
fn frame_interval(target_fps: u32) -> Duration {
    if target_fps == 0 {
        Duration::ZERO
    } else {
        Duration::from_secs_f64(1.0 / f64::from(target_fps))
    }
}

/// The fraction of the window the scene is rendered at.
///
/// Both settings are multipliers (the static `internalRenderScale` and the
/// runtime-adjustable `dynamicResolutionScale`), each left at 1.0 by
/// default. The product is clamped to `[0.25, 1.0]`: below a quarter the
/// image dissolves, and above one the HDR target would outgrow the window
/// for no gain. Non-finite or non-positive values count as 1.0 so a bad
/// manifest cannot produce a zero-sized target.
fn render_scale(internal: f32, dynamic: f32) -> f32 {
    let sanitize = |value: f32| {
        if value.is_finite() && value > 0.0 {
            value
        } else {
            1.0
        }
    };
    (sanitize(internal) * sanitize(dynamic)).clamp(0.25, 1.0)
}

fn physical_key(code: KeyCode) -> KeyboardKey {
    KeyboardKey::new(format!("{code:?}"))
}

fn mouse_button(button: WinitMouseButton) -> Option<MouseButton> {
    match button {
        WinitMouseButton::Left => Some(MouseButton::Left),
        WinitMouseButton::Right => Some(MouseButton::Right),
        WinitMouseButton::Middle => Some(MouseButton::Middle),
        WinitMouseButton::Back => Some(MouseButton::Back),
        WinitMouseButton::Forward => Some(MouseButton::Forward),
        _ => None,
    }
}

fn has_first_person_camera(scene: &Scene) -> bool {
    scene.entities.values().any(|entity| {
        matches!(
            entity.components.get(&ComponentKind::Camera),
            Some(Component::Camera(camera))
                if camera.controller == CameraControllerMode::FirstPerson
        )
    })
}

/// The size of one cell of the spatial index of the scene, in metres.
///
/// The index puts every mesh in the cell that holds its middle, so the cell
/// has to be big enough that the trees of one cell can be looked at together.
const GRID_CELL_SIZE: f32 = 32.0;

/// A distance setting made safe to cull with: a non-finite or non-positive
/// value takes the fallback, anything else is clamped to the range the
/// setting itself validates to in `vela_core::RenderSettings`.
///
/// `RenderSettings::effective_values` already validates, so this is a
/// second line of defence for values that reach the runtime some other
/// way (a hand-edited manifest field the clamp changes between saves).
fn clamped_distance(value: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value.clamp(min, max)
    } else {
        fallback
    }
}

// The distance at which opaque meshes are drawn, in metres, is the
// project's `view_distance` (see `clamped_distance` above). This used to
// be a hardcoded 420 m constant, which is why the village (and its
// Presence heads) vanished wholesale between the 200 m and 500 m
// captures in `docs/reports/render-distance-investigation.md`. The grid
// reach follows this value, so the two cannot drift apart.

/// The number of cells around the camera that have to be visited.
///
/// The reach has to be at least the distance at which the meshes are drawn, so
/// the two cannot drift apart.
fn grid_cell_radius(reach: f32) -> i32 {
    ((reach / GRID_CELL_SIZE).ceil() as i32) + 1
}

/// Removes the velocity component that points into a wall the capsule was
/// pushed out of, keeping the tangential (sliding) component. `normal` is
/// the horizontal unit normal from the wall toward the capsule, exactly as
/// [`vela_physics::PhysicsWorld::resolve_capsule_horizontal`] returns it.
fn cancel_velocity_into_wall(velocity: Vec3, normal: Vec3) -> Vec3 {
    let horizontal = Vec3::new(normal.x, 0.0, normal.z);
    let into = velocity.x * horizontal.x + velocity.z * horizontal.z;
    if into >= 0.0 {
        return velocity;
    }
    Vec3::new(
        velocity.x - horizontal.x * into,
        velocity.y,
        velocity.z - horizontal.z * into,
    )
}

/// Pixels per point for the HUD overlay: the window scale factor times the
/// project's UI scale, clamped like the editor's, NaN-safe.
fn hud_pixels_per_point(scale_factor: f32, ui_scale: f32) -> f32 {
    let combined = scale_factor * ui_scale;
    if combined.is_finite() && combined > 0.0 {
        combined.clamp(0.5, 3.0)
    } else {
        1.0
    }
}

/// Writes what the scripts did to the log of the engine.
/// Moves the UI focus among the focusable elements, in draw order, wrapping
/// around. `None` starts at the first one.
fn move_ui_focus(
    elements: &[(EntityId, vela_scene::UiElementComponent)],
    current: Option<EntityId>,
    step: isize,
) -> Option<EntityId> {
    let focusable: Vec<EntityId> = elements
        .iter()
        .filter(|(_, element)| element.is_focusable())
        .map(|(id, _)| *id)
        .collect();
    if focusable.is_empty() {
        return None;
    }
    let index = current
        .and_then(|id| focusable.iter().position(|candidate| *candidate == id))
        .unwrap_or(0) as isize;
    let count = focusable.len() as isize;
    Some(focusable[(index + step).rem_euclid(count) as usize])
}

/// Lays out the HUD (objective line plus UI elements) and reports the
/// buttons that were clicked this frame.
#[allow(clippy::too_many_arguments)]
fn run_hud_ui(
    context: &egui::Context,
    input: egui::RawInput,
    screen: [f32; 2],
    objective: &str,
    hint: &str,
    elements: &mut [(EntityId, vela_scene::UiElementComponent)],
    textures: &HashMap<String, egui::TextureHandle>,
    focus: Option<EntityId>,
) -> (
    egui::FullOutput,
    Vec<(EntityId, vela_scene::UiElementComponent)>,
) {
    let mut changed = Vec::new();
    let output = context.run_ui(input, |ui| {
        if !objective.is_empty() {
            ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                ui.add_space(14.0);
                egui::Frame::new()
                    .fill(egui::Color32::from_black_alpha(165))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.label(
                            egui::RichText::new(objective)
                                .color(egui::Color32::WHITE)
                                .strong()
                                .size(20.0),
                        );
                        if !hint.is_empty() {
                            ui.label(
                                egui::RichText::new(hint)
                                    .color(egui::Color32::from_white_alpha(200))
                                    .size(14.0),
                            );
                        }
                    });
            });
        }
        for (id, element) in elements.iter_mut() {
            let before = element.clone();
            let position = element.position(screen);
            egui::Area::new(egui::Id::unique(("ui-element", id.raw())))
                .fixed_pos(egui::pos2(position[0], position[1]))
                .order(egui::Order::Foreground)
                .interactable(matches!(
                    element.kind,
                    vela_scene::UiElementKind::Button
                        | vela_scene::UiElementKind::Checkbox
                        | vela_scene::UiElementKind::Slider
                        | vela_scene::UiElementKind::TextInput
                ))
                .show(ui.ctx(), |ui| {
                    draw_ui_element(ui, element, textures, focus == Some(*id));
                });
            if *element != before {
                changed.push((*id, element.clone()));
            }
        }
    });
    (output, changed)
}

/// Draws one UI element; the caller's `Area` already placed it. The focused
/// element (keyboard/gamepad navigation) gets a highlight ring.
fn draw_ui_element(
    ui: &mut egui::Ui,
    element: &mut vela_scene::UiElementComponent,
    textures: &HashMap<String, egui::TextureHandle>,
    focused: bool,
) {
    use vela_scene::UiElementKind;
    let color = ui_color(element.color);
    let background = ui_color(element.background);
    let size = egui::vec2(element.size[0].max(0.0), element.size[1].max(0.0));
    match element.kind {
        UiElementKind::Text => {
            ui.label(egui::RichText::new(&element.text).color(color));
        }
        UiElementKind::Panel => {
            egui::Frame::new()
                .fill(background)
                .corner_radius(6.0)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    if size.x > 0.0 || size.y > 0.0 {
                        ui.set_min_size(size);
                    }
                    if !element.text.is_empty() {
                        ui.label(egui::RichText::new(&element.text).color(color));
                    }
                });
        }
        UiElementKind::Button => {
            let button =
                egui::Button::new(egui::RichText::new(&element.text).color(color)).fill(background);
            let response = if size.x > 0.0 || size.y > 0.0 {
                ui.add_sized(size, button)
            } else {
                ui.add(button)
            };
            // Scripts poll the flag; it lasts exactly the frame of the click.
            element.pressed = response.clicked();
        }
        UiElementKind::Bar => {
            let desired = egui::vec2(size.x.max(120.0), size.y.max(14.0));
            let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, 3.0, background);
            let fill = egui::Rect::from_min_size(
                rect.min,
                egui::vec2(rect.width() * element.fill(), rect.height()),
            );
            painter.rect_filled(fill, 3.0, color);
            if !element.text.is_empty() {
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    &element.text,
                    egui::FontId::proportional(12.0),
                    egui::Color32::WHITE,
                );
            }
        }
        UiElementKind::Image => {
            let handle = element.texture.as_ref().and_then(|path| textures.get(path));
            let Some(handle) = handle else {
                ui.label(egui::RichText::new("missing image").color(color).small());
                return;
            };
            let native = handle.size_vec2();
            let desired = egui::vec2(
                if size.x > 0.0 { size.x } else { native.x },
                if size.y > 0.0 { size.y } else { native.y },
            );
            ui.add(egui::Image::new((handle.id(), desired)));
        }
        UiElementKind::Checkbox => {
            let mut checked = element.value > 0.5;
            if ui.checkbox(&mut checked, &element.text).changed() {
                element.value = if checked { 1.0 } else { 0.0 };
            }
        }
        UiElementKind::Slider => {
            ui.add(egui::Slider::new(&mut element.value, 0.0..=1.0).text(&element.text));
        }
        UiElementKind::TextInput => {
            ui.text_edit_singleline(&mut element.text);
        }
    }
    if focused {
        // The Area holds exactly this element, so its content rect is the
        // element's rect: one ring around the focused widget.
        let rect = ui.min_rect().expand(2.0);
        ui.painter().rect_stroke(
            rect,
            4.0,
            egui::Stroke::new(2.0, egui::Color32::from_rgb(120, 190, 255)),
            egui::StrokeKind::Outside,
        );
    }
}

/// A scene colour (RGBA 0..1) as an egui colour: channels clamp, garbage is
/// zero, alpha is kept.
fn ui_color(value: [f32; 4]) -> egui::Color32 {
    let channel = |component: f32| {
        if component.is_finite() {
            (component.clamp(0.0, 1.0) * 255.0).round() as u8
        } else {
            0
        }
    };
    egui::Color32::from_rgba_unmultiplied(
        channel(value[0]),
        channel(value[1]),
        channel(value[2]),
        channel(value[3]),
    )
}

fn report_script_events(events: Vec<ScriptEvent>) {
    for event in events {
        match event {
            // Sounds are played by the session handler before this runs;
            // reaching this match means the clip was already handled.
            ScriptEvent::PlaySound { .. } => {}
            // The session persisted the save file before this runs.
            ScriptEvent::SaveValue { .. } | ScriptEvent::EraseValue { .. } => {}
            // The session switches the scene after the frame.
            ScriptEvent::LoadScene { .. } => {}
            // The session applied the save slot change.
            ScriptEvent::SelectSaveSlot { .. } => {}
            // The session applied the pause and cursor changes.
            ScriptEvent::SetPaused { .. } | ScriptEvent::SetCursorVisible { .. } => {}
            // The session instantiated the prefab.
            ScriptEvent::SpawnPrefab { .. } => {}
            // The session started the ragdoll.
            ScriptEvent::StartRagdoll { .. } => {}
            ScriptEvent::Log(message) => log::info!("script: {message}"),
            ScriptEvent::Diagnostic {
                entity,
                script,
                diagnostic,
            } => {
                if diagnostic.line > 0 {
                    log::warn!(
                        "the script {script} of the entity {entity} failed on line {}: {}",
                        diagnostic.line,
                        diagnostic.message
                    );
                } else {
                    log::warn!(
                        "the script {script} of the entity {entity} failed: {}",
                        diagnostic.message
                    );
                }
            }
        }
    }
}

/// Loads the scripts of the project and binds them to the entities that ask for them.
///
/// Every file in the `scripts` folder gets its own Lua state, so two scripts that
/// both define `on_update` no longer overwrite each other. A file that does not
/// compile is a warning, not a reason to refuse to start the game.
fn load_scripts(project: &Project, scene: &Scene) -> Result<SceneScripts> {
    let mut scripts = SceneScripts::new();
    let scripts_dir = project.paths().scripts_dir();
    let mut paths = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&scripts_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|extension| extension == "lua") {
                paths.push(path);
            }
        }
    }
    paths.sort();
    for path in paths {
        let Ok(canonical) = path.canonicalize() else {
            log::warn!("the script {} could not be read", path.display());
            continue;
        };
        if !canonical.starts_with(project.paths().root()) {
            continue;
        }
        let Ok(source) = std::fs::read_to_string(&canonical) else {
            log::warn!("the script {} could not be decoded", path.display());
            continue;
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        match scripts.add_script(name.clone(), &source) {
            Ok(()) => {}
            Err(error) => log::warn!("the script {name} did not compile: {error}"),
        }
    }

    let report = scripts.bind(scene);
    for (entity, path) in &report.missing {
        log::warn!("the entity {entity} asks for the script {path}, which does not exist");
    }
    Ok(scripts)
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
        label: Some("vela-runtime-depth"),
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

fn main() -> Result<()> {
    // First, before anything can fail silently: with panic="abort" an
    // unhooked panic is a silent 0xc0000409 (docs/evidence/crash-0xc0000409-investigation.md).
    vela_core::panic_log::install_panic_log("vela-runtime");
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let benchmark = parse_benchmark_options(&arguments);
    let event_loop =
        winit::event_loop::EventLoop::new().context("event loop could not be created")?;
    event_loop.set_control_flow(winit::event_loop::ControlFlow::Poll);

    let project_path =
        parse_project_argument(arguments.iter().cloned()).or_else(|| std::env::current_dir().ok());
    let mut application = RuntimeApplication::new(project_path, window_visibility(&benchmark));
    application.benchmark = benchmark;
    event_loop.run_app(&mut application)?;
    if let Some(error) = application.error {
        return Err(error);
    }
    Ok(())
}

/// Whether the window of the runtime is shown.
///
/// A hidden window keeps a benchmark free of compositor and present-mode noise,
/// which is what the GPU-side numbers need. The flag used to be parsed and then
/// thrown away, so the window was always shown.
fn window_visibility(options: &Option<BenchmarkOptions>) -> bool {
    options
        .as_ref()
        .map(|options| options.visible)
        .unwrap_or(true)
}

/// Whether benchmark frames must be driven without waiting for the window system.
///
/// A benchmark advances only inside a successful draw, and a draw normally
/// happens only on `RedrawRequested`. An invisible window may never receive
/// that event — the operating system does not paint it — so a hidden
/// benchmark that waits for it spins forever without counting a frame. Such
/// a benchmark therefore draws synchronously from `about_to_wait` and, in
/// `draw`, may render into the HDR target without a swapchain texture.
///
/// Interactive play and a visible benchmark keep the request-redraw path
/// untouched, so their idle behaviour is exactly what it was.
fn should_drive_benchmark_frame_directly(benchmark_active: bool, window_visible: bool) -> bool {
    benchmark_active && !window_visible
}

/// Options for the deterministic benchmark mode.
#[derive(Clone, Debug, PartialEq)]
pub struct BenchmarkOptions {
    /// Number of frames to measure after the warm-up.
    pub frames: u32,
    /// Number of warm-up frames that are discarded before measuring.
    pub warmup_frames: u32,
    /// Whether the window is shown. A hidden window keeps the measurement free of compositor
    /// and present-mode noise, which is what the GPU-side numbers need.
    pub visible: bool,
    /// When set, a screenshot is written to this path after the measurement.
    pub screenshot: Option<PathBuf>,
    /// A fixed animation time in seconds. It makes a capture reproducible: the waves and
    /// the wind are in the same place in every run.
    pub animation_time: Option<f32>,
    /// When set, the environment maps of the image based lighting are written to this
    /// path after the measurement. The file holds the numbers of the GPU, so they can
    /// be compared with the numbers of the replica in `tools/sky_probe.py`.
    pub ibl_dump: Option<PathBuf>,
    /// When set, the ambient occlusion of the last frame is written to this path
    /// after the measurement. The file holds one byte per pixel, so the finding
    /// of the search can be checked against the numbers of the CPU.
    pub ao_dump: Option<PathBuf>,
    /// Camera override for staged captures (cinematic shots): position,
    /// target and vertical FOV replace the scene camera for the run.
    pub camera_position: Option<[f32; 3]>,
    pub camera_target: Option<[f32; 3]>,
    pub camera_fov: Option<f32>,
}

impl Default for BenchmarkOptions {
    fn default() -> Self {
        Self {
            frames: 600,
            warmup_frames: 120,
            visible: true,
            screenshot: None,
            animation_time: None,
            ibl_dump: None,
            ao_dump: None,
            camera_position: None,
            camera_target: None,
            camera_fov: None,
        }
    }
}

/// Parses an `x,y,z` argument into three finite floats.
fn parse_xyz(value: &str) -> Option<[f32; 3]> {
    let mut parts = value.split(',');
    let x: f32 = parts.next()?.trim().parse().ok()?;
    let y: f32 = parts.next()?.trim().parse().ok()?;
    let z: f32 = parts.next()?.trim().parse().ok()?;
    if parts.next().is_some() || ![x, y, z].iter().all(|v| v.is_finite()) {
        return None;
    }
    Some([x, y, z])
}

/// Reads `--benchmark` options from the command line.
///
/// `--benchmark` alone runs the default measurement. `--benchmark-frames N` sets the number
/// of measured frames and `--benchmark-hidden` runs without showing the window.
pub fn parse_benchmark_options(arguments: &[String]) -> Option<BenchmarkOptions> {
    let mut options = BenchmarkOptions::default();
    let mut enabled = false;
    let mut index = 0;
    while index < arguments.len() {
        match arguments[index].as_str() {
            "--benchmark" => enabled = true,
            "--benchmark-hidden" => {
                enabled = true;
                options.visible = false;
            }
            "--benchmark-frames" => {
                enabled = true;
                let value = arguments
                    .get(index + 1)
                    .and_then(|value| value.parse::<u32>().ok());
                if let Some(frames) = value {
                    options.frames = frames.clamp(1, 100_000);
                    index += 1;
                }
            }
            "--benchmark-warmup" => {
                enabled = true;
                let value = arguments
                    .get(index + 1)
                    .and_then(|value| value.parse::<u32>().ok());
                if let Some(frames) = value {
                    options.warmup_frames = frames.min(10_000);
                    index += 1;
                }
            }
            "--screenshot" => {
                enabled = true;
                if let Some(path) = arguments.get(index + 1) {
                    options.screenshot = Some(PathBuf::from(path));
                    index += 1;
                }
            }
            "--animation-time" => {
                enabled = true;
                let value = arguments
                    .get(index + 1)
                    .and_then(|value| value.parse::<f32>().ok());
                if let Some(seconds) = value {
                    options.animation_time = Some(seconds.max(0.0));
                    index += 1;
                }
            }
            "--dump-ibl" => {
                enabled = true;
                if let Some(path) = arguments.get(index + 1) {
                    options.ibl_dump = Some(PathBuf::from(path));
                    index += 1;
                }
            }
            "--dump-ao" => {
                enabled = true;
                if let Some(path) = arguments.get(index + 1) {
                    options.ao_dump = Some(PathBuf::from(path));
                    index += 1;
                }
            }
            "--camera-position" => {
                enabled = true;
                if let Some(value) = arguments.get(index + 1).and_then(|v| parse_xyz(v)) {
                    options.camera_position = Some(value);
                    index += 1;
                }
            }
            "--camera-target" => {
                enabled = true;
                if let Some(value) = arguments.get(index + 1).and_then(|v| parse_xyz(v)) {
                    options.camera_target = Some(value);
                    index += 1;
                }
            }
            "--camera-fov" => {
                enabled = true;
                if let Some(value) = arguments
                    .get(index + 1)
                    .and_then(|v| v.parse::<f32>().ok())
                    .filter(|v| v.is_finite() && *v > 0.0)
                {
                    options.camera_fov = Some(value);
                    index += 1;
                }
            }
            _ => {}
        }
        index += 1;
    }
    enabled.then_some(options)
}

/// Reads the project path from the command line. Windows splits an unquoted path containing
/// spaces into several arguments, so the remaining tokens are rejoined.
fn parse_project_argument(arguments: impl Iterator<Item = String>) -> Option<PathBuf> {
    let mut parts = Vec::new();
    for argument in arguments {
        if argument.starts_with('-') {
            break;
        }
        parts.push(argument);
    }
    if parts.is_empty() {
        return None;
    }
    Some(PathBuf::from(parts.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vela_input::{AxisBinding, Binding, ButtonBinding};
    use vela_scene::{BodyType, ColliderShape, PhysicsComponent};

    #[test]
    fn the_physics_world_gets_a_body_for_every_physics_entity() {
        let mut scene = Scene::default();
        let dynamic = scene.create_entity("Ball");
        scene
            .add_component(
                dynamic,
                Component::Transform(vela_scene::Transform {
                    translation: Vec3::new(0.0, 3.0, 0.0),
                    rotation: glam::Quat::IDENTITY,
                    scale: Vec3::ONE,
                }),
            )
            .expect("the transform");
        scene
            .add_component(dynamic, Component::Physics(PhysicsComponent::default()))
            .expect("the physics");
        let resting = scene.create_entity("Crate");
        {
            let physics = PhysicsComponent {
                body_type: BodyType::Static,
                collider: ColliderShape::Box {
                    half_extents: [2.0, 0.5, 2.0],
                },
                ..PhysicsComponent::default()
            };
            scene
                .add_component(resting, Component::Physics(physics))
                .expect("the physics");
        }
        scene
            .add_component(
                resting,
                Component::Transform(vela_scene::Transform {
                    translation: Vec3::new(0.0, -0.5, 0.0),
                    rotation: glam::Quat::IDENTITY,
                    scale: Vec3::ONE,
                }),
            )
            .expect("the transform");

        let world = ScenePhysics::bind(&scene);
        assert_eq!(world.entities().len(), 2, "one body per physics entity");
        // The scene declares a body that stands still, so it gets no extra floor.
        assert_eq!(world.len(), 2, "the world has two bodies");
        let body = world
            .world()
            .body(world.entities()[0].1)
            .expect("the body is in the world");
        assert_eq!(body.position, Vec3::new(0.0, 3.0, 0.0));
        assert_eq!(body.body_type, BodyType::Dynamic);
    }

    #[test]
    fn a_scene_without_a_floor_gets_one() {
        let mut scene = Scene::default();
        let ball = scene.create_entity("Ball");
        scene
            .add_component(ball, Component::Physics(PhysicsComponent::default()))
            .expect("the physics");
        let world = ScenePhysics::bind(&scene);
        // The ball and the floor.
        assert_eq!(world.len(), 2, "the world has the ball and the floor");
        let floor = world
            .world()
            .bodies()
            .find(|body| body.body_type == BodyType::Static)
            .expect("the floor is in the world");
        assert!(
            (floor.position.y - (vela_physics::DEFAULT_FLOOR_Y - 0.5)).abs() < 1e-4,
            "the floor is at {}",
            floor.position.y
        );
    }

    #[test]
    fn the_grid_reaches_as_far_as_the_meshes_are_drawn() {
        // The meshes disappear at the draw distance (now the project's
        // view distance, not a hardcoded constant). If the grid did not
        // reach that far, the trees would appear out of nothing in the
        // middle of the picture.
        for draw_distance in [420.0, 600.0, 2000.0, 10_000.0] {
            let radius = grid_cell_radius(draw_distance);
            let reach = radius as f32 * GRID_CELL_SIZE;
            assert!(
                reach >= draw_distance,
                "the grid reaches {reach} m but the meshes are drawn to {draw_distance} m"
            );
            // The reach must not be much larger either: every cell that is
            // visited is work that is done in every frame.
            assert!(
                reach < draw_distance + 3.0 * GRID_CELL_SIZE,
                "the grid reaches {reach} m, which is far more than needed"
            );
        }
    }

    #[test]
    fn the_draw_and_foliage_distances_are_clamped_before_culling() {
        // Hand-edited or otherwise unvalidated values must not widen the
        // cull to infinity (or shrink it to nothing) for a frame.
        assert_eq!(clamped_distance(2000.0, 2000.0, 100.0, 10_000.0), 2000.0);
        assert_eq!(clamped_distance(f32::NAN, 2000.0, 100.0, 10_000.0), 2000.0);
        assert_eq!(clamped_distance(0.0, 2000.0, 100.0, 10_000.0), 2000.0);
        assert_eq!(clamped_distance(5.0, 2000.0, 100.0, 10_000.0), 100.0);
        assert_eq!(
            clamped_distance(999_999.0, 2000.0, 100.0, 10_000.0),
            10_000.0
        );
        assert_eq!(clamped_distance(f32::NAN, 420.0, 50.0, 5000.0), 420.0);
        assert_eq!(clamped_distance(10.0, 420.0, 50.0, 5000.0), 50.0);
    }

    #[test]
    fn the_layers_of_a_body_reach_the_physics_world() {
        let mut scene = Scene::default();
        let crate_entity = scene.create_entity("Crate");
        let physics = PhysicsComponent {
            layer: 4,
            mask: 0b1010,
            ..PhysicsComponent::default()
        };
        scene
            .add_component(crate_entity, Component::Physics(physics))
            .expect("the physics");
        let world = ScenePhysics::bind(&scene);
        let body = world
            .world()
            .body(world.entities()[0].1)
            .expect("the body is in the world");
        assert_eq!(
            body.layer, 4,
            "the layer of the body is the layer of the scene"
        );
        assert_eq!(
            body.mask, 0b1010,
            "the mask of the body is the mask of the scene"
        );
    }

    #[test]
    fn project_argument_rejoins_paths_with_spaces() {
        let path = parse_project_argument(
            vec![
                "C:\\Users\\damie\\CUBES\\projects\\Emerald".to_owned(),
                "Horizons".to_owned(),
            ]
            .into_iter(),
        )
        .expect("project argument");
        assert!(path.to_string_lossy().ends_with("Emerald Horizons"));
    }

    #[test]
    fn runtime_presentation_mode_follows_project_vsync() {
        use wgpu::PresentMode;
        assert_eq!(
            presentation_mode(true, &[PresentMode::Mailbox]),
            PresentMode::Fifo
        );
        // Regression (blank-white window on vsync:false projects):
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
        // Explicitly: no supported set may select the modes that
        // never composite on this platform.
        for mode in [
            presentation_mode(true, &[PresentMode::Mailbox]),
            presentation_mode(
                false,
                &[
                    PresentMode::Immediate,
                    PresentMode::Mailbox,
                    PresentMode::Fifo,
                ],
            ),
            presentation_mode(
                false,
                &[
                    PresentMode::Immediate,
                    PresentMode::Mailbox,
                    PresentMode::FifoRelaxed,
                    PresentMode::Fifo,
                ],
            ),
            presentation_mode(false, &[]),
        ] {
            assert_ne!(mode, PresentMode::AutoNoVsync);
            assert_ne!(mode, PresentMode::Mailbox);
            assert_ne!(mode, PresentMode::Immediate);
        }
    }

    #[test]
    fn the_sun_projects_on_screen_or_reports_it_cannot() {
        let camera = Camera {
            position: glam::Vec3::ZERO,
            target: glam::Vec3::new(0.0, 0.0, -1.0),
            projection: vela_renderer::CameraProjection::Perspective {
                vertical_fov_degrees: 60.0,
            },
            near: 0.1,
            far: 100.0,
        };
        let light = vela_renderer::DirectionalLight {
            // Rays travel towards +z, so the sun stands at -z: straight ahead.
            direction: glam::Vec3::new(0.0, 0.0, 1.0),
            color: [1.0, 1.0, 1.0],
            intensity: 3.0,
            cast_shadow: true,
        };
        let (uv, visible, intensity) = sun_screen_position(&camera, 16.0 / 9.0, Some(&light));
        assert!(
            (uv[0] - 0.5).abs() < 0.05 && (uv[1] - 0.5).abs() < 0.05,
            "{uv:?}"
        );
        assert_eq!(visible, 1.0);
        assert!(intensity > 0.0);
        // Looking the other way, the sun is behind the camera.
        let behind = Camera {
            target: glam::Vec3::new(0.0, 0.0, 1.0),
            ..camera
        };
        let (_, visible, _) = sun_screen_position(&behind, 16.0 / 9.0, Some(&light));
        assert_eq!(visible, 0.0);
        // No light at all means no shafts.
        assert_eq!(
            sun_screen_position(&camera, 1.0, None),
            ([0.5, 0.5], 0.0, 0.0)
        );
    }
    #[test]
    fn the_trace_snapshot_is_rebuilt_only_when_the_scene_changes() {
        assert!(trace_snapshot_is_stale(None, 3), "no cache, build it");
        let cached = (3u64, vela_scene::SceneSnapshot::default());
        assert!(!trace_snapshot_is_stale(Some(&cached), 3));
        assert!(trace_snapshot_is_stale(Some(&cached), 4));
    }

    #[test]
    fn the_runtime_camera_converts_to_the_tracer_camera() {
        let camera = Camera {
            position: glam::Vec3::new(1.0, 2.0, 3.0),
            target: glam::Vec3::new(1.0, 2.0, -1.0),
            projection: CameraProjection::Perspective {
                vertical_fov_degrees: 66.0,
            },
            near: 0.1,
            far: 900.0,
        };
        let converted = scene_camera_from_runtime(&camera);
        assert_eq!(converted.position, [1.0, 2.0, 3.0]);
        // Forward is target - position, not a unit vector: the tracer
        // normalizes.
        assert_eq!(converted.forward, [0.0, 0.0, -4.0]);
        assert_eq!((converted.near, converted.far), (0.1, 900.0));
        assert!(matches!(
            converted.projection,
            vela_scene::SceneProjection::Perspective {
                vertical_fov_degrees
            } if (vertical_fov_degrees - 66.0).abs() < 1e-6
        ));
        let orthographic = Camera {
            projection: CameraProjection::Orthographic {
                vertical_size: 10.0,
            },
            ..camera
        };
        assert!(matches!(
            scene_camera_from_runtime(&orthographic).projection,
            vela_scene::SceneProjection::Orthographic { vertical_size } if vertical_size == 10.0
        ));
    }

    #[test]
    fn the_path_trace_revision_changes_with_the_camera_and_scene() {
        let camera = vela_scene::SceneCamera::default();
        let base = path_trace_revision(&camera, 0);
        assert_eq!(base, path_trace_revision(&camera, 0));
        let moved = vela_scene::SceneCamera {
            position: [1.0, 0.0, 0.0],
            ..camera
        };
        assert_ne!(base, path_trace_revision(&moved, 0));
        assert_ne!(base, path_trace_revision(&camera, 1));
    }

    /// Two triangles facing the default camera, for the trace tests.
    fn trace_test_snapshot() -> vela_scene::SceneSnapshot {
        let material = vela_scene::SnapshotMaterial::default();
        let corners = [
            [-1.0, -1.0, -3.0],
            [1.0, -1.0, -3.0],
            [1.0, 1.0, -3.0],
            [-1.0, 1.0, -3.0],
        ];
        let triangle = |a: usize, b: usize, c: usize| vela_scene::SnapshotTriangle {
            vertices: [corners[a], corners[b], corners[c]],
            normals: [[0.0, 0.0, 1.0]; 3],
            material,
            uvs: [[0.0; 2]; 3],
            has_uvs: false,
        };
        vela_scene::SceneSnapshot {
            triangles: vec![triangle(0, 1, 2), triangle(0, 2, 3)],
            ..Default::default()
        }
    }

    #[test]
    fn the_path_trace_mode_traces_passes_and_resets_on_a_scene_change() {
        let snapshot = trace_test_snapshot();
        let camera = vela_scene::SceneCamera::default();
        let mut mode = PathTraceMode::new(2);
        // One pass: a resolved image, denoised on request.
        let first = mode
            .trace(&snapshot, &camera, None, (16, 9), 1.0, true)
            .unwrap();
        assert_eq!(first.len(), 16 * 9);
        // The second pass completes the target...
        assert!(
            mode.trace(&snapshot, &camera, None, (16, 9), 1.0, false)
                .is_some()
        );
        // ...and nothing more is due.
        assert!(
            mode.trace(&snapshot, &camera, None, (16, 9), 1.0, false)
                .is_none()
        );
        // A scene change restarts the accumulation.
        mode.on_scene_changed();
        assert!(
            mode.trace(&snapshot, &camera, None, (16, 9), 1.0, false)
                .is_some()
        );
    }
    #[test]
    fn a_gpu_pass_without_time_is_reported_as_unmeasured() {
        // The Medium preset once counted 180 samples but resolved 0 ms,
        // which printed 8388608000 FPS. Say it is unmeasured instead.
        assert!(format_gpu_pass(0.0, 0).contains("does not support"));
        assert_eq!(
            format_gpu_pass(0.0, 180),
            "not measured (180 samples resolved to no time)"
        );
        assert_eq!(format_gpu_pass(2.2, 90), "2.20 ms (454.5 FPS, 90 samples)");
        // A negative time is nonsense too, and never a division.
        assert!(format_gpu_pass(-1.0, 4).starts_with("not measured"));
    }

    #[test]
    fn target_fps_produces_a_frame_interval() {
        assert!(frame_interval(0).is_zero());
        assert!((frame_interval(60).as_secs_f64() - 1.0 / 60.0).abs() < 1e-9);
        assert!((frame_interval(120).as_secs_f64() - 1.0 / 120.0).abs() < 1e-9);
    }

    #[test]
    fn the_render_scale_multiplies_and_clamps() {
        assert_eq!(render_scale(1.0, 1.0), 1.0);
        assert_eq!(render_scale(0.5, 1.0), 0.5);
        assert_eq!(render_scale(1.0, 0.75), 0.75);
        assert_eq!(render_scale(0.8, 0.5), 0.4);
        // Never zero-sized, never above the window.
        assert_eq!(render_scale(0.1, 0.1), 0.25);
        assert_eq!(render_scale(2.0, 2.0), 1.0);
        // A bad manifest value falls back to the full size.
        assert_eq!(render_scale(f32::NAN, 1.0), 1.0);
        assert_eq!(render_scale(0.0, 1.0), 1.0);
        assert_eq!(render_scale(-0.5, 1.0), 1.0);
    }

    #[test]
    fn benchmark_flag_enables_the_measurement() {
        assert!(parse_benchmark_options(&[]).is_none());
        let options = parse_benchmark_options(&["--benchmark".to_owned()]).expect("benchmark");
        assert_eq!(options.frames, BenchmarkOptions::default().frames);
        assert_eq!(
            options.warmup_frames,
            BenchmarkOptions::default().warmup_frames
        );
    }

    #[test]
    fn benchmark_frame_count_is_read_and_clamped() {
        let options = parse_benchmark_options(&[
            "--benchmark".to_owned(),
            "--benchmark-frames".to_owned(),
            "240".to_owned(),
        ])
        .expect("benchmark");
        assert_eq!(options.frames, 240);

        let options = parse_benchmark_options(&[
            "--benchmark".to_owned(),
            "--benchmark-warmup".to_owned(),
            "2".to_owned(),
        ])
        .expect("benchmark");
        assert_eq!(options.warmup_frames, 2);

        // A nonsensical value falls back to the default instead of producing a zero-length run.
        let options = parse_benchmark_options(&[
            "--benchmark".to_owned(),
            "--benchmark-frames".to_owned(),
            "0".to_owned(),
        ])
        .expect("benchmark");
        assert_eq!(options.frames, 1);
    }

    #[test]
    fn the_animation_time_can_be_fixed_for_a_reproducible_capture() {
        let options = parse_benchmark_options(&[
            "--benchmark".to_owned(),
            "--animation-time".to_owned(),
            "12.5".to_owned(),
        ])
        .expect("benchmark");
        assert_eq!(options.animation_time, Some(12.5));

        // A negative time is meaningless, so it is clamped.
        let options = parse_benchmark_options(&[
            "--benchmark".to_owned(),
            "--animation-time".to_owned(),
            "-4".to_owned(),
        ])
        .expect("benchmark");
        assert_eq!(options.animation_time, Some(0.0));

        // Without the flag the clock runs from the start of the renderer.
        let options = parse_benchmark_options(&["--benchmark".to_owned()]).expect("benchmark");
        assert_eq!(options.animation_time, None);
    }

    #[test]
    fn benchmark_options_do_not_consume_the_project_path() {
        let arguments = vec![
            "C:\\Users\\damie\\CUBES\\projects\\Emerald Horizons".to_owned(),
            "--benchmark".to_owned(),
        ];
        let path = parse_project_argument(arguments.iter().cloned()).expect("project path");
        assert!(path.to_string_lossy().ends_with("Emerald Horizons"));
        assert!(parse_benchmark_options(&arguments).is_some());
    }

    #[test]
    fn camera_override_flags_parse_xyz_and_fov() {
        let options = parse_benchmark_options(&[
            "--benchmark".to_owned(),
            "--camera-position".to_owned(),
            "-38, 6, 62".to_owned(),
            "--camera-target".to_owned(),
            "5,18,-80".to_owned(),
            "--camera-fov".to_owned(),
            "38".to_owned(),
            "--screenshot".to_owned(),
            "shot.png".to_owned(),
        ])
        .expect("benchmark options");
        assert_eq!(options.camera_position, Some([-38.0, 6.0, 62.0]));
        assert_eq!(options.camera_target, Some([5.0, 18.0, -80.0]));
        assert_eq!(options.camera_fov, Some(38.0));
        // Malformed values are ignored, not panicked on.
        let bad = parse_benchmark_options(&[
            "--benchmark".to_owned(),
            "--camera-position".to_owned(),
            "left,down".to_owned(),
        ])
        .expect("benchmark options");
        assert_eq!(bad.camera_position, None);
    }

    #[test]
    fn the_hidden_flag_reaches_the_window() {
        // The flag used to be parsed and then thrown away, so the window was
        // always shown and the measurement always carried the compositor noise
        // the hidden window is there to remove.
        let options =
            parse_benchmark_options(&["--benchmark".to_owned(), "--benchmark-hidden".to_owned()])
                .expect("benchmark");
        assert!(!options.visible);
        assert!(!window_visibility(&Some(options.clone())));

        // Without the flag the window is shown.
        let options = parse_benchmark_options(&["--benchmark".to_owned()]).expect("benchmark");
        assert!(options.visible);
        assert!(window_visibility(&Some(options)));

        // A normal run has no benchmark options at all, and the window is shown.
        assert!(window_visibility(&None));
    }

    #[test]
    fn only_a_hidden_benchmark_drives_frames_directly() {
        // Truth table: only the hidden benchmark bypasses RedrawRequested.
        // A visible benchmark and every interactive run keep the existing
        // request-redraw path, so their idle CPU does not change.
        assert!(should_drive_benchmark_frame_directly(true, false));
        assert!(!should_drive_benchmark_frame_directly(true, true));
        assert!(!should_drive_benchmark_frame_directly(false, false));
        assert!(!should_drive_benchmark_frame_directly(false, true));

        // The parsed flags reach the same decision through the window flag.
        let hidden =
            parse_benchmark_options(&["--benchmark-hidden".to_owned()]).expect("benchmark");
        assert!(should_drive_benchmark_frame_directly(
            true,
            window_visibility(&Some(hidden))
        ));
        let visible = parse_benchmark_options(&["--benchmark".to_owned()]).expect("benchmark");
        assert!(!should_drive_benchmark_frame_directly(
            true,
            window_visibility(&Some(visible))
        ));
        assert!(!should_drive_benchmark_frame_directly(
            false,
            window_visibility(&None)
        ));
    }

    #[test]
    fn articulated_ragdoll_components_simulate_and_emit_finite_render_instances() {
        let passive_spec = vela_scene::RagdollComponent {
            mode: vela_scene::RagdollComponentMode::Passive,
            height: 1.8,
            ground_y: 0.06,
            color: [0.35, 0.50, 0.78, 1.0],
            initial_impulse: [0.0; 3],
            initial_impulse_delay: 0.0,
        };
        let active_spec = vela_scene::RagdollComponent {
            mode: vela_scene::RagdollComponentMode::Active,
            initial_impulse: [4.0, 0.0, 0.0],
            initial_impulse_delay: 0.1,
            ..passive_spec
        };
        let mut passive = ArticulatedRagdollInstance::from_component(
            EntityId(1),
            &passive_spec,
            glam::Mat4::from_translation(Vec3::new(-3.0, 0.03, 0.0)),
        );
        let mut active = ArticulatedRagdollInstance::from_component(
            EntityId(2),
            &active_spec,
            glam::Mat4::from_translation(Vec3::new(0.0, 0.03, 0.0)),
        );
        for _ in 0..60 {
            passive.step(1.0 / 60.0);
            active.step(1.0 / 60.0);
        }
        assert!(active.impulse_fired, "delayed impulse must fire once");
        assert!(
            active.ragdoll.bodies()[0].position.y > passive.ragdoll.bodies()[0].position.y + 0.15,
            "active ragdoll stays higher than passive ({:.3} vs {:.3})",
            active.ragdoll.bodies()[0].position.y,
            passive.ragdoll.bodies()[0].position.y
        );
        let mut rendered = Vec::new();
        active.push_render_instances(&mut rendered);
        assert_eq!(rendered.len(), active.ragdoll.bodies().len());
        assert!(
            rendered
                .iter()
                .all(|inst| { inst.cast_shadow && inst.model.is_finite() })
        );
        assert!(
            rendered
                .iter()
                .any(|inst| inst.primitive == PrimitiveKind::Sphere),
            "head bone should render as a sphere"
        );
    }

    #[test]
    fn physical_key_names_use_canonical_engine_identifiers() {
        for (code, name) in [
            (KeyCode::KeyZ, "KeyZ"),
            (KeyCode::Digit7, "Digit7"),
            (KeyCode::F12, "F12"),
            (KeyCode::NumpadEnter, "NumpadEnter"),
            (KeyCode::ShiftRight, "ShiftRight"),
        ] {
            let key = physical_key(code);
            assert_eq!(key.as_str(), name);
            assert!(key.is_canonical());
        }
    }

    #[test]
    fn physical_key_names_match_the_default_input_map() {
        let map = InputMap::default();
        let mut bound_names = HashSet::new();
        for action in &map.actions {
            for binding in &action.bindings {
                match binding {
                    Binding::Button(ButtonBinding::Keyboard(key)) => {
                        bound_names.insert(key.as_str().to_owned());
                    }
                    Binding::Axis(AxisBinding::Keyboard { key, .. }) => {
                        bound_names.insert(key.as_str().to_owned());
                    }
                    _ => {}
                }
            }
        }

        let expected = [
            (KeyCode::KeyW, "KeyW"),
            (KeyCode::KeyS, "KeyS"),
            (KeyCode::KeyD, "KeyD"),
            (KeyCode::KeyA, "KeyA"),
            (KeyCode::ArrowLeft, "ArrowLeft"),
            (KeyCode::ArrowRight, "ArrowRight"),
            (KeyCode::ArrowUp, "ArrowUp"),
            (KeyCode::ArrowDown, "ArrowDown"),
            (KeyCode::Space, "Space"),
            (KeyCode::ShiftLeft, "ShiftLeft"),
            (KeyCode::KeyE, "KeyE"),
            (KeyCode::Escape, "Escape"),
        ];
        for (code, name) in expected {
            assert_eq!(physical_key(code).as_str(), name);
            assert!(bound_names.contains(name));
        }
        assert_eq!(bound_names.len(), expected.len());
    }

    /// A hand-built terrain surface: a 3x3 sheet rising towards +Z, scaled
    /// 20 m across with heights multiplied by 2, sitting 1 m up.
    fn slope_fixture() -> TerrainSurface {
        let world = glam::Mat4::from_scale_rotation_translation(
            Vec3::new(10.0, 2.0, 10.0),
            glam::Quat::IDENTITY,
            Vec3::new(0.0, 1.0, 0.0),
        );
        TerrainSurface::Sheet {
            params: TerrainParams {
                seed: 1,
                resolution: 2,
                size_m: 2.0,
                mountain_height_m: 8.0,
                island: false,
            },
            heights: vec![0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0],
            world,
            inverse: world.inverse(),
        }
    }

    #[test]
    fn terrain_grounding_samples_the_slope_under_the_player() {
        let surface = slope_fixture();
        // Centre of the sheet: middle grid value 4, scaled by 2, plus the
        // 1 m translation.
        let centre = surface.ground_height(0.0, 0.0).expect("over the sheet");
        assert!((centre - 9.0).abs() < 1e-4, "centre height {centre}");
        // The -Z edge reads the first row, the +Z edge the last row.
        let low = surface.ground_height(0.0, -10.0).expect("over the sheet");
        let high = surface.ground_height(0.0, 10.0).expect("over the sheet");
        assert!((low - 3.0).abs() < 1e-4, "low edge height {low}");
        assert!((high - 15.0).abs() < 1e-4, "high edge height {high}");
        // Outside the sheet there is no ground, and the character falls.
        assert!(surface.ground_height(11.0, 0.0).is_none());
        assert!(surface.ground_height(0.0, -11.0).is_none());
    }

    #[test]
    fn a_character_stays_grounded_on_a_sloped_terrain_surface() {
        let surface = slope_fixture();
        let tuning = CharacterTuning::default();
        let mut state = CharacterState {
            position: Vec3::new(0.0, 9.0, -5.0),
            grounded: true,
            ..CharacterState::default()
        };
        let ground = |x: f32, z: f32| surface.ground_height(x, z);
        assert!(ground(0.0, -5.0).is_some());
        for _ in 0..120 {
            step_character(
                &mut state,
                &tuning,
                1.0 / 60.0,
                CharacterInput {
                    move_direction: Vec3::new(0.0, 0.0, 1.0),
                    ..CharacterInput::default()
                },
                &ground,
            );
        }
        assert!(state.grounded, "walking up the slope stays grounded");
        let expected = surface
            .ground_height(state.position.x, state.position.z)
            .unwrap();
        assert!(
            (state.position.y - expected).abs() < 0.05,
            "feet at {}, surface at {expected}",
            state.position.y
        );
        assert!(state.position.z > 0.0, "the character moved up the sheet");
    }

    #[test]
    fn walking_into_a_static_wall_stops_at_the_capsule_radius() {
        use vela_physics::{Body, PhysicsWorld, Shape};
        let mut world = PhysicsWorld::new(Vec3::ZERO);
        let mut wall = Body::new(
            0,
            Shape::Box {
                half_extents: Vec3::new(0.5, 2.0, 5.0),
            },
        );
        wall.body_type = vela_scene::BodyType::Static;
        wall.position = Vec3::new(3.0, 1.0, 0.0);
        world.add(wall);

        let tuning = CharacterTuning::default();
        let mut state = CharacterState {
            position: Vec3::new(0.0, 0.0, 0.0),
            grounded: true,
            ..CharacterState::default()
        };
        let ground = |_x: f32, _z: f32| Some(0.0);
        for _ in 0..240 {
            step_character(
                &mut state,
                &tuning,
                CHARACTER_STEP,
                CharacterInput {
                    move_direction: Vec3::new(1.0, 0.0, 0.0),
                    ..CharacterInput::default()
                },
                &ground,
            );
            let (resolved, normal) =
                world.resolve_capsule_horizontal(state.position, PLAYER_RADIUS, PLAYER_HEIGHT);
            if let Some(normal) = normal {
                state.position = resolved;
                state.velocity = cancel_velocity_into_wall(state.velocity, normal);
            }
        }
        // The wall face is at x = 2.5; the capsule centre stops a radius out.
        assert!(
            (state.position.x - (2.5 - PLAYER_RADIUS)).abs() < 0.02,
            "feet at x = {}",
            state.position.x
        );
        assert!(state.velocity.x.abs() < 0.01, "into-wall velocity is gone");
        assert!(state.grounded);
    }

    #[test]
    fn cancelling_into_wall_velocity_keeps_the_slide() {
        let velocity = Vec3::new(3.0, -1.0, 4.0);
        let cancelled = cancel_velocity_into_wall(velocity, Vec3::new(-1.0, 0.0, 0.0));
        assert_eq!(cancelled, Vec3::new(0.0, -1.0, 4.0));
        // Moving away from the wall is untouched.
        let away = cancel_velocity_into_wall(velocity, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(away, velocity);
    }

    #[test]
    fn hud_pixels_per_point_clamps_and_tolerates_garbage() {
        assert!((hud_pixels_per_point(1.0, 1.0) - 1.0).abs() < 1e-6);
        assert!((hud_pixels_per_point(2.0, 1.5) - 3.0).abs() < 1e-6);
        assert!((hud_pixels_per_point(0.1, 1.0) - 0.5).abs() < 1e-6);
        assert_eq!(hud_pixels_per_point(f32::NAN, 1.0), 1.0);
        assert_eq!(hud_pixels_per_point(1.0, 0.0), 1.0);
    }

    #[test]
    fn ui_colours_clamp_keep_alpha_and_drop_garbage() {
        assert_eq!(
            ui_color([1.0, 0.0, 0.5, 1.0]),
            egui::Color32::from_rgba_unmultiplied(255, 0, 128, 255)
        );
        assert_eq!(
            ui_color([f32::NAN, 2.0, -1.0, 0.5]),
            egui::Color32::from_rgba_unmultiplied(0, 255, 0, 128)
        );
    }

    fn hud_input(screen: [f32; 2], events: Vec<egui::Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(screen[0], screen[1]),
            )),
            time: Some(0.0),
            events,
            ..Default::default()
        }
    }

    #[test]
    fn an_image_element_without_its_texture_still_lays_out() {
        let context = egui::Context::default();
        let screen = [400.0, 300.0];
        let mut elements = vec![(
            EntityId(4),
            vela_scene::UiElementComponent {
                kind: vela_scene::UiElementKind::Image,
                texture: Some("assets/missing.png".to_owned()),
                ..Default::default()
            },
        )];
        let (mut output, pressed) = run_hud_ui(
            &context,
            hud_input(screen, Vec::new()),
            screen,
            "",
            "",
            &mut elements,
            &HashMap::new(),
            None,
        );
        output.textures_delta.clear();
        assert!(pressed.is_empty());
    }

    #[test]
    fn a_click_on_a_button_element_is_reported() {
        let context = egui::Context::default();
        let screen = [800.0, 600.0];
        let mut elements = vec![(
            EntityId(3),
            vela_scene::UiElementComponent {
                kind: vela_scene::UiElementKind::Button,
                text: "Start".to_owned(),
                anchor: vela_scene::UiAnchor::Center,
                size: [160.0, 40.0],
                ..Default::default()
            },
        )];
        // Centred: the button is (320, 280)..(480, 320) on an 800x600 screen.
        let button = egui::pos2(400.0, 300.0);
        // The first frame lays the area out; egui interacts on the next one.
        let (mut output, _) = run_hud_ui(
            &context,
            hud_input(screen, Vec::new()),
            screen,
            "",
            "",
            &mut elements,
            &HashMap::new(),
            None,
        );
        output.textures_delta.clear();
        // egui hit-tests with the pointer position known at the start of a
        // frame, so the move, the press and the release each need a frame.
        let (mut output, _) = run_hud_ui(
            &context,
            hud_input(screen, vec![egui::Event::PointerMoved(button)]),
            screen,
            "",
            "",
            &mut elements,
            &HashMap::new(),
            None,
        );
        output.textures_delta.clear();
        let press = vec![egui::Event::PointerButton {
            pos: button,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        }];
        let (mut output, _) = run_hud_ui(
            &context,
            hud_input(screen, press),
            screen,
            "",
            "",
            &mut elements,
            &HashMap::new(),
            None,
        );
        output.textures_delta.clear();
        let release = vec![egui::Event::PointerButton {
            pos: button,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        }];
        let (mut output, changed) = run_hud_ui(
            &context,
            hud_input(screen, release),
            screen,
            "",
            "",
            &mut elements,
            &HashMap::new(),
            None,
        );
        output.textures_delta.clear();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].0, EntityId(3));
        assert!(changed[0].1.pressed);
        // A click away from the button presses nothing.
        let away = egui::pos2(50.0, 50.0);
        let (mut output, _) = run_hud_ui(
            &context,
            hud_input(screen, vec![egui::Event::PointerMoved(away)]),
            screen,
            "",
            "",
            &mut elements,
            &HashMap::new(),
            None,
        );
        output.textures_delta.clear();
        let press = vec![egui::Event::PointerButton {
            pos: away,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::default(),
        }];
        let release = vec![egui::Event::PointerButton {
            pos: away,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        }];
        let (mut output, _) = run_hud_ui(
            &context,
            hud_input(screen, press),
            screen,
            "",
            "",
            &mut elements,
            &HashMap::new(),
            None,
        );
        output.textures_delta.clear();
        let (mut output, pressed) = run_hud_ui(
            &context,
            hud_input(screen, release),
            screen,
            "",
            "",
            &mut elements,
            &HashMap::new(),
            None,
        );
        output.textures_delta.clear();
        assert!(pressed.is_empty());
    }

    #[test]
    fn a_click_on_a_checkbox_writes_its_value_back() {
        let context = egui::Context::default();
        let screen = [800.0, 600.0];
        let mut elements = vec![(
            EntityId(5),
            vela_scene::UiElementComponent {
                kind: vela_scene::UiElementKind::Checkbox,
                text: "Sound".to_owned(),
                anchor: vela_scene::UiAnchor::Center,
                size: [160.0, 24.0],
                value: 0.0,
                ..Default::default()
            },
        )];
        // Centred and 160x24: the row starts at (320, 288); the box is at
        // its left.
        let point = egui::pos2(332.0, 300.0);
        let frames = [
            Vec::new(),
            vec![egui::Event::PointerMoved(point)],
            vec![egui::Event::PointerButton {
                pos: point,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            }],
            vec![egui::Event::PointerButton {
                pos: point,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            }],
        ];
        let mut changed = Vec::new();
        for events in frames {
            let (mut output, frame_changed) = run_hud_ui(
                &context,
                hud_input(screen, events),
                screen,
                "",
                "",
                &mut elements,
                &HashMap::new(),
                None,
            );
            output.textures_delta.clear();
            changed = frame_changed;
        }
        assert_eq!(changed.len(), 1, "the checkbox changed");
        assert_eq!(changed[0].0, EntityId(5));
        assert_eq!(changed[0].1.value, 1.0, "it is on now");
    }

    #[test]
    fn the_ui_focus_walks_the_focusable_elements_and_wraps() {
        let elements = vec![
            (
                EntityId(1),
                vela_scene::UiElementComponent {
                    kind: vela_scene::UiElementKind::Text,
                    ..Default::default()
                },
            ),
            (
                EntityId(2),
                vela_scene::UiElementComponent {
                    kind: vela_scene::UiElementKind::Button,
                    ..Default::default()
                },
            ),
            (
                EntityId(3),
                vela_scene::UiElementComponent {
                    kind: vela_scene::UiElementKind::Bar,
                    ..Default::default()
                },
            ),
            (
                EntityId(4),
                vela_scene::UiElementComponent {
                    kind: vela_scene::UiElementKind::Checkbox,
                    ..Default::default()
                },
            ),
        ];
        assert_eq!(move_ui_focus(&elements, None, 0), Some(EntityId(2)));
        assert_eq!(
            move_ui_focus(&elements, Some(EntityId(2)), 1),
            Some(EntityId(4))
        );
        assert_eq!(
            move_ui_focus(&elements, Some(EntityId(4)), 1),
            Some(EntityId(2)),
            "wraps"
        );
        assert_eq!(
            move_ui_focus(&elements, Some(EntityId(2)), -1),
            Some(EntityId(4)),
            "wraps back"
        );
        assert_eq!(move_ui_focus(&[], None, 1), None);
    }

    #[test]
    fn the_village_manifest_carries_the_playable_input_actions() {
        // The generated showcase project must ship the default action map:
        // an empty map means the runtime's WASD/look/jump reads are all zero
        // and the player cannot move at all.
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../projects/Dark Fantasy Village");
        let project = Project::open(&root).expect("the village project opens");
        let map = &project.manifest().input_map;
        for action in ["move", "look", "mouse_look", "jump", "sprint", "interact"] {
            assert!(
                map.action(action).is_some(),
                "the village input map has no '{action}' action"
            );
        }
        let interact = map.action("interact").unwrap();
        let binds_e = interact.bindings.iter().any(|binding| {
            matches!(
                binding,
                Binding::Button(ButtonBinding::Keyboard(key)) if key.as_str() == "KeyE"
            )
        });
        assert!(binds_e, "interact must be bound to E");
    }
}
