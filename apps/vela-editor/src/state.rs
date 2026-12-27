use crate::hierarchy::HierarchyIndex;
use crate::properties::PropertyKey;
use anyhow::{Context, Result};
use glam::{EulerRot, Mat4, Quat, Vec3, Vec4};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use vela_core::{
    BottomDockTab, EditorPreferences, EntityId, InspectorDockTab, McpServerConfig, Project,
    RenderSettings,
};
use vela_input::{AxisBinding, Binding, ButtonBinding, InputMap, KeyboardKey};
use vela_mcp::{McpCapabilities, McpStatus};
use vela_physics::ScenePhysics;
use vela_renderer::{Camera, CameraProjection};
use vela_scene::{
    AnimationComponent, AnimationProperty, CameraComponent, CameraControllerMode, CharacterInput,
    CharacterState, CharacterTuning, Component, ComponentKind, EntityRecord, Interpolation,
    LightComponent, MaterialComponent, MeshComponent, PhysicsComponent, PrimitiveKind, Scene,
    SceneError, Transform, WaterVolumeComponent, WorldEnvironment, apply_brush, apply_smooth,
    effective_heightfield, eye_position, sample_animation, sample_heightfield, step_character,
};
use vela_scripting::ScriptDiagnostic;

fn mark_if_mixed<T: PartialEq>(
    scene: &Scene,
    ids: &[EntityId],
    key: PropertyKey,
    mut get: impl FnMut(&Scene, EntityId) -> Option<T>,
    result: &mut BTreeSet<PropertyKey>,
) {
    let values: Vec<Option<T>> = ids.iter().map(|id| get(scene, *id)).collect();
    // A property only compares when every selected node actually has it.
    if values.iter().any(|value| value.is_none()) {
        return;
    }
    let Some(primary) = values[0].as_ref() else {
        return;
    };
    if values
        .iter()
        .skip(1)
        .any(|value| value.as_ref() != Some(primary))
    {
        result.insert(key);
    }
}

type DuplicateSource = (
    EntityId,
    String,
    Option<EntityId>,
    BTreeMap<ComponentKind, Component>,
);

const EDITOR_VERTICAL_FOV_DEGREES: f32 = 60.0;
const VIEWPORT_PICK_TOLERANCE_PIXELS: f32 = 8.0;
const VIEWPORT_DRAG_THRESHOLD_PIXELS: f32 = 4.0;

/// One `AudioSource` of the scene being played, resolved at Play start.
#[derive(Clone, Debug)]
struct PlayVoice {
    entity: vela_core::EntityId,
    clip: String,
    volume: f32,
    bus: String,
    spatial: bool,
    looping: bool,
}

#[derive(Clone, Copy, Debug)]
struct LocalBounds {
    min: Vec3,
    max: Vec3,
}

impl LocalBounds {
    fn primitive(kind: PrimitiveKind) -> Self {
        match kind {
            PrimitiveKind::Plane => Self {
                min: Vec3::new(-1.0, 0.0, -1.0),
                max: Vec3::new(1.0, 0.0, 1.0),
            },
            PrimitiveKind::Terrain => Self {
                min: Vec3::new(-1.0, 0.0, -1.0),
                max: Vec3::new(1.0, 0.42, 1.0),
            },
            PrimitiveKind::Cube | PrimitiveKind::Sphere | PrimitiveKind::Cylinder => Self {
                min: Vec3::splat(-1.0),
                max: Vec3::splat(1.0),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayMode {
    #[default]
    Editing,
    Playing,
    Paused,
}

/// One step of the first-run tour (UI_SPEC §10.1). The instruction copy
/// is the spec table's Instruction column verbatim; every step is gated
/// on a state predicate over existing editor state, never on a
/// tour-only command.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TourStep {
    #[default]
    Starter,
    Orbit,
    Select,
    Move,
    Terrain,
    Emerald,
    Play,
    Save,
}

impl TourStep {
    pub const ALL: [Self; 8] = [
        Self::Starter,
        Self::Orbit,
        Self::Select,
        Self::Move,
        Self::Terrain,
        Self::Emerald,
        Self::Play,
        Self::Save,
    ];

    /// Zero-based position, for the `Step n of 8` progress label.
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|step| *step == self).unwrap_or(0)
    }

    pub fn next(self) -> Option<Self> {
        Self::ALL.get(self.index() + 1).copied()
    }

    pub fn previous(self) -> Option<Self> {
        self.index()
            .checked_sub(1)
            .and_then(|index| Self::ALL.get(index).copied())
    }

    /// Short card title for the step.
    pub fn title(self) -> &'static str {
        match self {
            Self::Starter => "Basic 3D Starter",
            Self::Orbit => "Orbit the camera",
            Self::Select => "Select Player Cube",
            Self::Move => "Move the selection",
            Self::Terrain => "Add terrain",
            Self::Emerald => "Emerald Horizons",
            Self::Play => "Playtest",
            Self::Save => "Save your scene",
        }
    }

    /// The one-sentence instruction from the UI_SPEC §10.1 table.
    pub fn instruction(self) -> &'static str {
        match self {
            Self::Starter => "Start from the Basic 3D Starter.",
            Self::Orbit => "Orbit: right-drag in the viewport, scroll to zoom.",
            Self::Select => "Click Player Cube in the Scene tree.",
            Self::Move => "Press W, drag the red X arrow.",
            Self::Terrain => "Add ▸ Terrain island.",
            Self::Emerald => "Open the World tab, click Emerald Horizons.",
            Self::Play => "Press F6 to play, F8 to stop.",
            Self::Save => "Save with Ctrl+S.",
        }
    }
}

/// Camera movement (metres of position or target) that satisfies the
/// Orbit tour predicate — above any floating-point wander of an
/// untouched orbit camera, far below one deliberate drag or zoom tick.
const TOUR_CAMERA_EPSILON_METERS: f32 = 0.01;
/// Selection movement (metres) that satisfies the Move tour predicate.
const TOUR_MOVE_EPSILON_METERS: f32 = 0.0001;

/// Session-only first-run tour state (UI_SPEC §10.1: current step lives
/// in `EditorState`, not in preferences; only `tour_completed` persists).
/// The snapshots are the minimal extra state the snapshot predicates
/// (orbit camera, gizmo move) and the play latch need: they are captured
/// when a step becomes current, so a step the user already performed
/// before starting the tour simply reads as complete and the tour
/// auto-advances past it instead of demanding busywork.
#[derive(Clone, Debug, Default)]
pub struct TourState {
    pub active: bool,
    pub step: TourStep,
    /// Latched while the Play step is current and Play mode is reached;
    /// the step completes only once Play has been seen *and* the editor
    /// is back in Editing.
    pub play_seen: bool,
    /// Set by Back: while the user is revisiting an earlier step the
    /// per-frame poll must not bounce them forward again — the Next
    /// button (enabled only by a true predicate) is the way forward.
    pub manual_back: bool,
    camera_snapshot: Option<(Vec3, Vec3)>,
    move_snapshot: Option<(EntityId, Vec3)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    Appearance,
    Interface,
    Project,
    Input,
    Mcp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TransformTool {
    #[default]
    Translate,
    Rotate,
    Scale,
    /// Raises/lowers the selected terrain under the pointer instead of
    /// dragging the gizmo.
    Sculpt,
}

impl TransformTool {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Translate => "Move",
            Self::Rotate => "Rotate",
            Self::Scale => "Scale",
            Self::Sculpt => "Sculpt",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoAxis {
    X,
    Y,
    Z,
}

impl GizmoAxis {
    pub fn vector(self) -> Vec3 {
        match self {
            Self::X => Vec3::X,
            Self::Y => Vec3::Y,
            Self::Z => Vec3::Z,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
}

#[derive(Clone, Debug)]
pub struct GizmoDrag {
    pub tool: TransformTool,
    pub axis: GizmoAxis,
    pub start_transform: TransformSnapshot,
    /// Starting transforms of every selected entity, so a drag can move the whole selection.
    pub start_transforms: Vec<(EntityId, TransformSnapshot)>,
    pub start_pointer: egui::Pos2,
}

#[derive(Clone, Copy, Debug)]
pub enum EditorCamera {
    Orbit { yaw: f32, pitch: f32, distance: f32 },
}

impl Default for EditorCamera {
    fn default() -> Self {
        Self::Orbit {
            yaw: 0.72,
            pitch: 0.48,
            distance: 10.0,
        }
    }
}

/// Orthonormal camera directions used by viewport fly and pan navigation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraBasis {
    /// Unit vector the camera looks along, from the camera towards the orbit target.
    pub forward: Vec3,
    /// Unit vector pointing to the camera's right.
    pub right: Vec3,
    /// Unit vector pointing to the camera's up.
    pub up: Vec3,
}

impl EditorCamera {
    pub fn orbit(&mut self, delta_yaw: f32, delta_pitch: f32, delta_distance: f32) {
        let Self::Orbit {
            yaw,
            pitch,
            distance,
        } = self;
        *yaw += delta_yaw;
        *pitch = (*pitch + delta_pitch).clamp(-1.45, 1.45);
        *distance = (*distance + delta_distance).clamp(0.5, 100.0);
    }

    /// Camera directions in world space.
    ///
    /// The orbit camera sits at `target + offset`, so `forward` points from the camera back at
    /// the target. `right` and `up` complete a right-handed basis, matching the renderer.
    pub fn basis(&self) -> CameraBasis {
        let Self::Orbit { yaw, pitch, .. } = self;
        let offset = Vec3::new(
            yaw.cos() * pitch.cos(),
            pitch.sin(),
            yaw.sin() * pitch.cos(),
        );
        let forward = -offset.normalize();
        let right = forward.cross(Vec3::Y).normalize();
        let up = right.cross(forward).normalize();
        CameraBasis { forward, right, up }
    }

    /// Moves the camera rig (camera and orbit target together) along the view directions.
    ///
    /// This mirrors Godot's viewport fly keys: `W`/`S` move along the view direction including
    /// pitch, `A`/`D` strafe along the camera's right axis, and `Q`/`E` move along world up.
    pub fn fly(
        &mut self,
        target: &mut Vec3,
        forward: f32,
        right: f32,
        up: f32,
        delta_seconds: f32,
        fast: bool,
    ) {
        let basis = self.basis();
        let speed = self.fly_speed() * delta_seconds * if fast { 4.0 } else { 1.0 };
        *target += (basis.forward * forward + basis.right * right + Vec3::Y * up) * speed;
    }

    /// Pans the orbit target along the camera's right/up axes, like Godot's middle-drag pan.
    pub fn pan(&mut self, target: &mut Vec3, delta_x: f32, delta_y: f32) {
        let basis = self.basis();
        let scale = self.pan_scale();
        *target += basis.right * (-delta_x * scale) + basis.up * (delta_y * scale);
    }

    /// Zooms towards the orbit target. Positive `delta` zooms in, matching a wheel-up gesture.
    pub fn zoom(&mut self, delta: f32) {
        let scale = (1.0 - delta * 0.15).clamp(0.5, 2.0);
        let current_distance = match self {
            Self::Orbit { distance, .. } => *distance,
        };
        self.orbit(0.0, 0.0, current_distance * (scale - 1.0));
    }

    fn fly_speed(&self) -> f32 {
        match self {
            Self::Orbit { distance, .. } => 4.0 + distance * 0.25,
        }
    }

    fn pan_scale(&self) -> f32 {
        match self {
            Self::Orbit { distance, .. } => distance * 0.0018 + 0.01,
        }
    }

    pub fn position(&self, target: Vec3) -> Vec3 {
        match self {
            Self::Orbit {
                yaw,
                pitch,
                distance,
            } => {
                let yaw = *yaw;
                let pitch = *pitch;
                let distance = *distance;
                target
                    + Vec3::new(
                        yaw.cos() * pitch.cos() * distance,
                        pitch.sin() * distance,
                        yaw.sin() * pitch.cos() * distance,
                    )
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct LogEntry {
    pub level: LogLevel,
    pub message: String,
    /// Seconds since the editor started, used by the Output dock's timestamps.
    pub timestamp: f64,
    /// Number of times an identical message was emitted in a row.
    pub count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warning,
    Error,
}

/// Eye height above the terrain for the first-person player.
const FIRST_PERSON_EYE_HEIGHT: f32 = vela_scene::FIRST_PERSON_EYE_HEIGHT;

/// Play-mode character state, driven by editor input and the terrain heightmap.
#[derive(Clone, Debug)]
pub struct PlayDemo {
    /// The camera entity, which is also the player in first-person mode.
    pub camera: EntityId,
    /// Shared character physics, identical to the standalone runtime.
    pub character: CharacterState,
    pub yaw: f32,
    pub pitch: f32,
    pub grounded: bool,
}

impl PlayDemo {
    pub fn new(camera: EntityId, yaw: f32) -> Self {
        Self {
            camera,
            character: CharacterState::default(),
            yaw,
            pitch: 0.18,
            grounded: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PerformanceStats {
    pub frames_per_second: f32,
    pub frame_time_milliseconds: f32,
    /// CPU time spent building the egui interface (including the inspector) this frame.
    pub ui_time_milliseconds: f32,
    /// CPU time spent recording the 3D scene render pass this frame.
    pub render_time_milliseconds: f32,
    /// CPU time spent building and uploading the 3D overlay this frame.
    pub overlay_time_milliseconds: f32,
    pub draw_calls: u32,
    pub shadow_draw_calls: u32,
    pub triangles: u64,
    pub instances: u32,
}

#[derive(Clone, Debug, Default)]
pub struct GraphicsStatus {
    pub adapter: String,
    /// Backend policy used when this editor process started.
    pub requested_backend: String,
    /// Backend requested by the currently open project; applies after restart.
    pub project_backend: String,
    pub backend: String,
    pub driver: String,
    pub driver_info: String,
    pub device_type: String,
    pub discovered_backends: Vec<String>,
    pub hardware_tier: String,
    pub ray_query_supported: bool,
    pub ray_tracing_pipeline_supported: bool,
    pub acceleration_structure_supported: bool,
    pub is_software: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct TransformSnapshot {
    pub translation: [f32; 3],
    pub rotation_degrees: [f32; 3],
    pub scale: [f32; 3],
}

#[derive(Clone, Debug)]
pub struct InspectorSnapshot {
    pub id: EntityId,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub transform: TransformSnapshot,
    pub mesh: Option<MeshComponent>,
    pub material: Option<MaterialComponent>,
    pub camera: Option<CameraComponent>,
    pub light: Option<LightComponent>,
    pub physics: Option<PhysicsComponent>,
    pub particles: Option<vela_scene::ParticleEmitterComponent>,
    pub terrain: Option<vela_scene::TerrainComponent>,
    pub skeletal: Option<vela_scene::SkeletalAnimationComponent>,
    pub morph_weights: Option<vela_scene::MorphWeightsComponent>,
    pub ui_element: Option<vela_scene::UiElementComponent>,
    pub spline: Option<vela_scene::SplineComponent>,
    pub water_volume: Option<WaterVolumeComponent>,
    pub script: Option<vela_scene::ScriptComponent>,
    pub audio: Option<vela_scene::AudioSourceComponent>,
    pub component_kinds: Vec<ComponentKind>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorModal {
    None,
    NewProject,
    OpenProject,
}

/// The creative workspaces of the single CUBES application (UI_SPEC
/// §3/§10): a workspace is a saved arrangement of the existing docks,
/// not a separate product. The active workspace is read back from the
/// dock state; an arrangement matching no workspace reads back as
/// `None` and the UI shows an honest `Custom` pill for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Workspace {
    Studio,
    WorldLab,
    RenderLab,
    GameStudio,
}

impl Workspace {
    pub fn label(self) -> &'static str {
        match self {
            Self::Studio => "Studio",
            Self::WorldLab => "World Lab",
            Self::RenderLab => "Render Lab",
            Self::GameStudio => "Game Studio",
        }
    }
}

/// The action a generic confirm modal will carry out when confirmed
/// (UI_SPEC §1.2 "Confirm (generic)" table row).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmAction {
    ResetLayout,
    /// Deletes the PNG named by `EditorState::pending_delete_render`.
    /// The payload stays outside this copyable enum on purpose: the
    /// generic confirm (and its existing tests) treat `PendingConfirm`
    /// as a plain copyable value.
    DeleteRender,
}

/// A pending generic confirm modal (UI_SPEC §1.2/§1.7): static copy so
/// the modal renderer needs no owned strings. `confirm_label` names the
/// destructive verb itself (e.g. "Reset layout"), never a bare "OK".
#[derive(Clone, Copy, Debug)]
pub struct PendingConfirm {
    pub title: &'static str,
    pub message: &'static str,
    pub confirm_label: &'static str,
    pub action: ConfirmAction,
}

impl PendingConfirm {
    /// The Reset Workspace Layout confirmation (UI_SPEC §1.7: the single
    /// modal use of "Reset layout?" with Reset/Cancel).
    pub fn reset_layout() -> Self {
        Self {
            title: "Reset layout?",
            message: "Restore the active workspace arrangement and clear saved \
                      window positions? Theme, scale, projects and MCP servers \
                      are unchanged.",
            confirm_label: "Reset layout",
            action: ConfirmAction::ResetLayout,
        }
    }

    /// The gallery Delete confirmation (UI_SPEC §9): the same generic
    /// modal as Reset Layout, with the destructive verb as its label.
    /// The file to delete travels in `EditorState::pending_delete_render`.
    pub fn delete_render() -> Self {
        Self {
            title: "Delete render?",
            message: "Delete this PNG from assets/renders? This cannot be undone.",
            confirm_label: "Delete render",
            action: ConfirmAction::DeleteRender,
        }
    }
}

/// Default CPU proof size queued from the Render Lab (UI_SPEC §9/§10):
/// the same modest size the synchronous proof used, now on a worker.
pub const RENDER_PROOF_DEFAULT_WIDTH: u32 = 640;
pub const RENDER_PROOF_DEFAULT_HEIGHT: u32 = 360;
/// Bounds for the editor camera's vertical FOV (the proof renderer uses
/// the same value, so the shot you frame is the shot you queue).
pub const CAMERA_FOV_MIN_DEGREES: f32 = 5.0;
pub const CAMERA_FOV_MAX_DEGREES: f32 = 120.0;
/// Shot-recipe lens chips for the Render Lab (UI_SPEC §10 Beginner row):
/// `(label, focal length in mm)`. Only the two named recipes ship.
pub const LENS_PRESETS: [(&str, f32); 2] = [("Vista 24mm", 24.0), ("Still 48mm", 48.0)];
/// Full-frame sensor height the lens focal lengths are judged against.
const FULL_FRAME_SENSOR_HEIGHT_MM: f32 = 24.0;

/// The source line a one-based diagnostic line points at, trimmed, for the
/// debugger panel. Out-of-range lines (a stale error after the script was
/// edited) read `None` instead of panicking.
pub fn source_line(source: &str, line: u32) -> Option<&str> {
    let index = usize::try_from(line.checked_sub(1)?).ok()?;
    source.lines().nth(index).map(str::trim)
}

/// Vertical FOV in degrees for a focal length on a full-frame sensor:
/// `2·atan(sensor_height / (2·focal))`. Non-finite or non-positive focal
/// lengths fall back to the editor's default FOV instead of poisoning
/// the camera projection.
pub fn lens_vertical_fov_degrees(focal_mm: f32) -> f32 {
    if !focal_mm.is_finite() || focal_mm <= 0.0 {
        return EDITOR_VERTICAL_FOV_DEGREES;
    }
    let vfov = 2.0
        * (FULL_FRAME_SENSOR_HEIGHT_MM / (2.0 * focal_mm))
            .atan()
            .to_degrees();
    vfov.clamp(CAMERA_FOV_MIN_DEGREES, CAMERA_FOV_MAX_DEGREES)
}

/// Formats a Unix timestamp (UTC) as `YYYYMMDD-HHMMSS` for proof file
/// names (UI_SPEC §9: `proof-YYYYMMDD-HHMMSS.png`, never overwritten).
/// Pure civil-date arithmetic so the naming is unit-testable without a
/// clock or a date crate.
pub fn proof_timestamp_name(unix_seconds: i64) -> String {
    let days = unix_seconds.div_euclid(86_400);
    let seconds_of_day = unix_seconds.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days (proleptic Gregorian calendar).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    if month <= 2 {
        year += 1;
    }
    let hour = seconds_of_day / 3600;
    let minute = (seconds_of_day % 3600) / 60;
    let second = seconds_of_day % 60;
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

/// The first `dir/stem.png`, `dir/stem-1.png`, … that does not exist yet:
/// a queued proof never overwrites an earlier render on disk.
pub fn unique_render_path(dir: &Path, stem: &str) -> PathBuf {
    let mut candidate = dir.join(format!("{stem}.png"));
    let mut suffix = 1_u32;
    while candidate.exists() {
        candidate = dir.join(format!("{stem}-{suffix}.png"));
        suffix += 1;
    }
    candidate
}

/// Lifecycle of one queued CPU landscape proof (UI_SPEC §9 queue model).
/// `Rendering` covers the spec's "Running": exactly one job at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderJobState {
    Queued,
    Rendering,
    Done,
    Failed,
    Cancelled,
}

impl RenderJobState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Rendering => "Rendering",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

/// How a worker run ended, reported back to the editor thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderFinish {
    Done(PathBuf),
    Failed(String),
    Cancelled,
}

/// One message from the render worker thread to the editor thread.
#[derive(Clone, Debug)]
pub enum RenderWorkerEvent {
    /// Real progress: finished row bands over the job height (0..=1).
    Progress {
        job_id: u64,
        fraction: f32,
    },
    Finished {
        job_id: u64,
        outcome: RenderFinish,
    },
}

/// One queued CPU render. The offline payload is taken out when the job
/// starts running, so a queued job that is cancelled first never pays for
/// (or keeps) its copy.
#[derive(Debug)]
pub struct RenderJob {
    pub id: u64,
    pub label: String,
    pub width: u32,
    pub height: u32,
    /// Real progress in `0.0..=1.0` (finished rows / height); 1.0 when done.
    pub progress: f32,
    pub state: RenderJobState,
    pub output: Option<PathBuf>,
    pub error: Option<String>,
    /// Wired straight into the offline renderer's cancel flag.
    pub cancel: Arc<AtomicBool>,
    payload: Option<SceneRenderJob>,
}

/// One CPU full-scene render payload: the flattened scene snapshot, the
/// camera and the render settings. The snapshot is built when the job is
/// queued (bounded CPU work on the editor thread, like the CLI's
/// `render-scene`), so the worker only rasterises and writes the PNG.
#[derive(Debug)]
pub struct SceneRenderJob {
    pub width: u32,
    pub height: u32,
    pub snapshot: vela_scene::SceneSnapshot,
    pub camera: vela_scene::SceneCamera,
    pub settings: vela_scene::SceneRenderSettings,
}

impl RenderJob {
    pub fn new(id: u64, label: String, job: SceneRenderJob, output: PathBuf) -> Self {
        Self {
            width: job.width,
            height: job.height,
            id,
            label,
            progress: 0.0,
            state: RenderJobState::Queued,
            output: Some(output),
            error: None,
            cancel: Arc::new(AtomicBool::new(false)),
            payload: Some(job),
        }
    }

    pub fn cancel_requested(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// The payload a worker thread needs for one started job.
#[derive(Debug)]
pub struct RenderJobStart {
    pub job_id: u64,
    pub job: SceneRenderJob,
    pub output: PathBuf,
    pub cancel: Arc<AtomicBool>,
}

/// The Render Lab's render queue (UI_SPEC §9): FIFO, one running job at
/// a time. Pure state machine — the worker thread only consumes
/// [`RenderQueue::start_next`] payloads and reports back through
/// [`RenderQueue::apply_progress`] / [`RenderQueue::finish`], so every
/// transition is unit-testable without spawning anything.
#[derive(Debug, Default)]
pub struct RenderQueue {
    jobs: VecDeque<RenderJob>,
    next_id: u64,
}

impl RenderQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }

    pub fn len(&self) -> usize {
        self.jobs.len()
    }

    pub fn jobs(&self) -> &VecDeque<RenderJob> {
        &self.jobs
    }

    pub fn get(&self, job_id: u64) -> Option<&RenderJob> {
        self.jobs.iter().find(|job| job.id == job_id)
    }

    pub fn running(&self) -> Option<&RenderJob> {
        self.jobs
            .iter()
            .find(|job| job.state == RenderJobState::Rendering)
    }

    pub fn is_running(&self) -> bool {
        self.running().is_some()
    }

    /// Appends a queued job and returns its id (ids start at 1 and never
    /// repeat within a session, so worker events can be matched safely
    /// even after earlier jobs were cleared).
    pub fn enqueue(&mut self, label: String, job: SceneRenderJob, output: PathBuf) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.jobs.push_back(RenderJob::new(id, label, job, output));
        id
    }

    /// Cancels one job. A queued job finishes as `Cancelled` at once; a
    /// running job only gets its cancel flag set — it becomes `Cancelled`
    /// when the worker reports back, because only the worker knows
    /// whether the flag landed before the last band.
    pub fn cancel(&mut self, job_id: u64) -> bool {
        let Some(job) = self.jobs.iter_mut().find(|job| job.id == job_id) else {
            return false;
        };
        match job.state {
            RenderJobState::Queued => {
                job.cancel.store(true, Ordering::Relaxed);
                job.payload = None;
                job.state = RenderJobState::Cancelled;
                true
            }
            RenderJobState::Rendering => {
                job.cancel.store(true, Ordering::Relaxed);
                true
            }
            RenderJobState::Done | RenderJobState::Failed | RenderJobState::Cancelled => false,
        }
    }

    /// Starts the oldest queued job if nothing is running, handing its
    /// payload to the caller (the worker thread).
    pub fn start_next(&mut self) -> Option<RenderJobStart> {
        if self.is_running() {
            return None;
        }
        let job = self
            .jobs
            .iter_mut()
            .find(|job| job.state == RenderJobState::Queued)?;
        let payload = job.payload.take()?;
        let output = job.output.clone()?;
        job.state = RenderJobState::Rendering;
        job.progress = 0.0;
        Some(RenderJobStart {
            job_id: job.id,
            job: payload,
            output,
            cancel: Arc::clone(&job.cancel),
        })
    }

    /// Applies one worker progress report. Progress never moves backwards
    /// and never leaves `0.0..=1.0`; reports for jobs that are not the
    /// running one are ignored.
    pub fn apply_progress(&mut self, job_id: u64, fraction: f32) -> bool {
        let Some(job) = self.jobs.iter_mut().find(|job| job.id == job_id) else {
            return false;
        };
        if job.state != RenderJobState::Rendering || !fraction.is_finite() {
            return false;
        }
        job.progress = job.progress.max(fraction.clamp(0.0, 1.0));
        true
    }

    /// Applies a worker finish report and frees the running slot.
    pub fn finish(&mut self, job_id: u64, outcome: RenderFinish) -> bool {
        let Some(job) = self.jobs.iter_mut().find(|job| job.id == job_id) else {
            return false;
        };
        job.payload = None;
        match outcome {
            RenderFinish::Done(path) => {
                job.state = RenderJobState::Done;
                job.progress = 1.0;
                job.output = Some(path);
                job.error = None;
            }
            RenderFinish::Failed(message) => {
                job.state = RenderJobState::Failed;
                job.error = Some(message);
            }
            RenderFinish::Cancelled => {
                job.state = RenderJobState::Cancelled;
            }
        }
        true
    }

    /// Drops finished jobs (the gallery keeps the files; only the queue
    /// rows go away).
    pub fn clear_finished(&mut self) {
        self.jobs.retain(|job| !job.state.is_terminal());
    }
}

/// Scene totals for the inspector empty-state summary card (UI_SPEC §6.2),
/// computed from the scene's component kinds. `meshes` counts entities
/// with a Mesh component whose primitive is not Terrain; `terrains`
/// counts the Terrain-primitive subset, so meshes + terrains is the full
/// Mesh-kind population.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneSummary {
    pub name: String,
    pub entities: usize,
    pub meshes: usize,
    pub terrains: usize,
    pub lights: usize,
    pub cameras: usize,
    pub particles: usize,
    /// Active artistic preset name when the environment matches one
    /// exactly, else `"Custom sky"` (UI_SPEC §6.2).
    pub environment_label: String,
}

/// Computes the empty-state summary for a scene. Pure, so the counts are
/// unit-testable on a fixture scene without an editor.
pub fn summarize_scene(scene: &Scene) -> SceneSummary {
    let mut summary = SceneSummary {
        name: scene.name.clone(),
        entities: scene.entities.len(),
        meshes: 0,
        terrains: 0,
        lights: 0,
        cameras: 0,
        particles: 0,
        environment_label: "Custom sky".to_owned(),
    };
    for entity in scene.entities.values() {
        match entity.components.get(&ComponentKind::Mesh) {
            Some(Component::Mesh(mesh)) if mesh.primitive == PrimitiveKind::Terrain => {
                summary.terrains += 1;
            }
            Some(Component::Mesh(_)) => summary.meshes += 1,
            _ => {}
        }
        if entity.components.contains_key(&ComponentKind::Light) {
            summary.lights += 1;
        }
        if entity.components.contains_key(&ComponentKind::Camera) {
            summary.cameras += 1;
        }
        if entity.components.contains_key(&ComponentKind::Particles) {
            summary.particles += 1;
        }
    }
    let environment = scene.effective_environment();
    if let Some((name, _)) = vela_scene::artistic_presets()
        .iter()
        .find(|(_, preset)| *preset == environment)
    {
        summary.environment_label = (*name).to_owned();
    }
    summary
}

/// The group key from a name prefix (UI_SPEC §5.1): the token before the
/// first `_`, `-`, `/` or space (`Rock_03` -> `Rock`, `Tree-Pine` ->
/// `Tree`). Names without a separator, or starting with one, return
/// `None` and fall back to the type rule.
pub fn name_prefix_token(name: &str) -> Option<String> {
    let end = name.find(['_', '-', '/', ' '])?;
    let token = name[..end].trim();
    if token.is_empty() {
        None
    } else {
        Some(token.to_owned())
    }
}

/// Whether an entity is group-like in the UI sense (UI_SPEC §5.1): it
/// carries no renderable or special components — only a Transform (older
/// scenes may carry none at all). Callers also require >= 1 child before
/// treating it as a group.
pub fn entity_is_group_like(entity: &EntityRecord) -> bool {
    entity
        .components
        .keys()
        .all(|kind| *kind == ComponentKind::Transform)
}

/// The dominant component-kind priority of an entity (UI_SPEC §5.2 type
/// icon priority, first match wins): Camera > Light > AudioSource >
/// WaterVolume > Animation > Particles > Script > Physics > Mesh
/// (Terrain split out for its own glyph) > Material-only > group-like >
/// empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityKindPriority {
    Camera,
    Light,
    Audio,
    Water,
    Animation,
    Particles,
    Script,
    Physics,
    Material,
    Terrain,
    Mesh,
    Group,
    Empty,
}

impl EntityKindPriority {
    /// Singular label for tooltips and inspector subtitles.
    pub fn label(self) -> &'static str {
        match self {
            Self::Camera => "Camera",
            Self::Light => "Light",
            Self::Audio => "AudioSource",
            Self::Water => "Water",
            Self::Animation => "Animation",
            Self::Particles => "Particles",
            Self::Script => "Script",
            Self::Physics => "Physics",
            Self::Material => "Material",
            Self::Terrain => "Terrain",
            Self::Mesh => "Mesh",
            Self::Group => "Group",
            Self::Empty => "Node",
        }
    }

    /// Plural label used as the group name by the Group-by-type rule.
    pub fn group_label(self) -> &'static str {
        match self {
            Self::Camera => "Cameras",
            Self::Light => "Lights",
            Self::Audio => "Audio",
            Self::Water => "Water",
            Self::Animation => "Animations",
            Self::Particles => "Particles",
            Self::Script => "Scripts",
            Self::Physics => "Physics",
            Self::Material => "Materials",
            Self::Terrain => "Terrains",
            Self::Mesh => "Meshes",
            Self::Group => "Groups",
            Self::Empty => "Nodes",
        }
    }
}

/// The §5.2 priority kind of one entity; `is_group` must already fold in
/// the >= 1 child condition (group-like *and* a parent).
pub fn entity_kind_priority(entity: &EntityRecord, is_group: bool) -> EntityKindPriority {
    let has = |kind: ComponentKind| entity.components.contains_key(&kind);
    if has(ComponentKind::Camera) {
        EntityKindPriority::Camera
    } else if has(ComponentKind::Light) {
        EntityKindPriority::Light
    } else if has(ComponentKind::AudioSource) {
        EntityKindPriority::Audio
    } else if has(ComponentKind::WaterVolume) {
        EntityKindPriority::Water
    } else if has(ComponentKind::Animation) {
        EntityKindPriority::Animation
    } else if has(ComponentKind::Particles) {
        EntityKindPriority::Particles
    } else if has(ComponentKind::Script) {
        EntityKindPriority::Script
    } else if has(ComponentKind::Physics) {
        EntityKindPriority::Physics
    } else if has(ComponentKind::SkeletalAnimation) {
        EntityKindPriority::Animation
    } else if has(ComponentKind::Terrain) {
        EntityKindPriority::Terrain
    } else if has(ComponentKind::Mesh) {
        match entity.components.get(&ComponentKind::Mesh) {
            Some(Component::Mesh(mesh)) if mesh.primitive == PrimitiveKind::Terrain => {
                EntityKindPriority::Terrain
            }
            _ => EntityKindPriority::Mesh,
        }
    } else if has(ComponentKind::Material) {
        EntityKindPriority::Material
    } else if is_group {
        EntityKindPriority::Group
    } else {
        EntityKindPriority::Empty
    }
}

/// Which rule a Group-by operation applies (UI_SPEC §5.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupingRule {
    /// Split names on the first separator; no separator falls back to type.
    Prefix,
    /// Dominant component kind by the §5.2 priority.
    Type,
}

impl GroupingRule {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Prefix => "prefix",
            Self::Type => "type",
        }
    }
}

/// The `expandedByProject` persistence key for a scene file (UI_SPEC
/// §1.3): the joined root + main-scene path with forward slashes and any
/// Windows verbatim (`\\?\`) prefix stripped, so the key is stable across
/// sessions on the same machine.
pub fn outliner_key(root: &Path, main_scene: &Path) -> String {
    let joined = root.join(main_scene);
    let text = joined.to_string_lossy().replace('\\', "/");
    text.strip_prefix("//?/").unwrap_or(&text).to_owned()
}

/// The render worker body: runs the existing CPU landscape renderer on
/// a background thread, forwards real per-row-band progress (throttled
/// to whole percents so the channel stays small), then writes the PNG
/// into `assets/renders/` and reports the finish. Pure CPU + filesystem:
/// no GPU path is ever touched from here.
fn run_render_job(
    job: SceneRenderJob,
    output: PathBuf,
    cancel: Arc<AtomicBool>,
    job_id: u64,
    tx: mpsc::Sender<RenderWorkerEvent>,
) {
    let height = job.settings.height.max(1);
    let last_percent = std::cell::Cell::new(-1_i32);
    let result = vela_scene::render_scene(
        &job.snapshot,
        &job.camera,
        &job.settings,
        None,
        &cancel,
        &|row| {
            let percent = ((row as i64 * 100) / height as i64).min(100) as i32;
            if percent != last_percent.get() {
                last_percent.set(percent);
                let _ = tx.send(RenderWorkerEvent::Progress {
                    job_id,
                    fraction: row as f32 / height as f32,
                });
            }
        },
    );
    let outcome = match result {
        Ok(pixels) => {
            let write_result: Result<(), String> = (|| {
                if let Some(dir) = output.parent() {
                    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
                }
                image::save_buffer(
                    &output,
                    &pixels,
                    job.settings.width,
                    job.settings.height,
                    image::ColorType::Rgba8,
                )
                .map_err(|error| error.to_string())
            })();
            match write_result {
                Ok(()) => RenderFinish::Done(output),
                Err(error) => {
                    RenderFinish::Failed(format!("could not write {}: {error}", output.display()))
                }
            }
        }
        Err(vela_scene::OfflineRenderError::Cancelled) => RenderFinish::Cancelled,
        Err(vela_scene::OfflineRenderError::TooLarge) => RenderFinish::Failed(
            "image exceeds the offline render budget (16,384² / 64 Mpx)".to_owned(),
        ),
    };
    let _ = tx.send(RenderWorkerEvent::Finished { job_id, outcome });
}

/// One terrain stroke, kept beside the scene snapshot of the same undo step.
///
/// Region terrain lives in files, not in the scene, so the scene history
/// alone cannot undo it. Each stroke records the vertices it touched with
/// the height on both sides, and the terrain history is kept in lockstep
/// with the scene history (one entry per checkpoint).
#[derive(Clone, Debug)]
pub struct TerrainStroke {
    /// The `vela://` source directory the stroke was made in.
    pub source: String,
    /// `(vertex x, vertex z, before, after)` per touched height.
    pub vertices: Vec<(i64, i64, f32, f32)>,
    /// `(vertex x, vertex z, before, after)` per touched layer weight.
    pub weights: Vec<(i64, i64, [u8; 4], [u8; 4])>,
}

/// Ordering of the asset browser entries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AssetSort {
    #[default]
    NameAsc,
    NameDesc,
    SizeDesc,
    SizeAsc,
    Kind,
}

impl AssetSort {
    pub const ALL: [AssetSort; 5] = [
        AssetSort::NameAsc,
        AssetSort::NameDesc,
        AssetSort::SizeDesc,
        AssetSort::SizeAsc,
        AssetSort::Kind,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AssetSort::NameAsc => "Name (A–Z)",
            AssetSort::NameDesc => "Name (Z–A)",
            AssetSort::SizeDesc => "Size (largest first)",
            AssetSort::SizeAsc => "Size (smallest first)",
            AssetSort::Kind => "Type",
        }
    }

    pub fn as_preference_str(self) -> &'static str {
        match self {
            AssetSort::NameAsc => "nameAsc",
            AssetSort::NameDesc => "nameDesc",
            AssetSort::SizeDesc => "sizeDesc",
            AssetSort::SizeAsc => "sizeAsc",
            AssetSort::Kind => "kind",
        }
    }

    pub fn from_preference_str(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|sort| sort.as_preference_str() == value)
            .unwrap_or_default()
    }
}

/// Type filter of the asset browser: buttons that narrow the grid to one
/// asset kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AssetKindFilter {
    #[default]
    All,
    Textures,
    Models,
    Audio,
    Scenes,
    Scripts,
}

impl AssetKindFilter {
    pub const ALL: [AssetKindFilter; 6] = [
        AssetKindFilter::All,
        AssetKindFilter::Textures,
        AssetKindFilter::Models,
        AssetKindFilter::Audio,
        AssetKindFilter::Scenes,
        AssetKindFilter::Scripts,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AssetKindFilter::All => "All",
            AssetKindFilter::Textures => "Textures",
            AssetKindFilter::Models => "Models",
            AssetKindFilter::Audio => "Audio",
            AssetKindFilter::Scenes => "Scenes",
            AssetKindFilter::Scripts => "Scripts",
        }
    }

    pub fn matches(self, kind: vela_assets::AssetKind) -> bool {
        use vela_assets::AssetKind;
        match self {
            AssetKindFilter::All => true,
            AssetKindFilter::Textures => kind == AssetKind::Texture,
            AssetKindFilter::Models => kind == AssetKind::Model,
            AssetKindFilter::Audio => kind == AssetKind::Audio,
            AssetKindFilter::Scenes => kind == AssetKind::Scene,
            AssetKindFilter::Scripts => kind == AssetKind::Script,
        }
    }

    pub fn as_preference_str(self) -> &'static str {
        match self {
            AssetKindFilter::All => "all",
            AssetKindFilter::Textures => "textures",
            AssetKindFilter::Models => "models",
            AssetKindFilter::Audio => "audio",
            AssetKindFilter::Scenes => "scenes",
            AssetKindFilter::Scripts => "scripts",
        }
    }

    pub fn from_preference_str(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|filter| filter.as_preference_str() == value)
            .unwrap_or_default()
    }
}

/// Presentation of the asset browser body.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AssetViewMode {
    #[default]
    Grid,
    List,
}

impl AssetViewMode {
    pub fn as_preference_str(self) -> &'static str {
        match self {
            AssetViewMode::Grid => "grid",
            AssetViewMode::List => "list",
        }
    }

    pub fn from_preference_str(value: &str) -> Self {
        match value {
            "list" => AssetViewMode::List,
            _ => AssetViewMode::Grid,
        }
    }
}

/// Maximum number of decoded image thumbnails kept alive by the asset browser
/// (the LRU evicts the oldest texture handles beyond this).
pub const ASSET_THUMBNAIL_CACHE_ENTRIES: usize = 96;
/// Edge length in pixels of a decoded asset thumbnail.
pub const ASSET_THUMBNAIL_PX: u32 = 72;
/// Pixel budget of the thumbnail LRU (entries × 72 × 72 × RGBA8).
pub const ASSET_THUMBNAIL_CACHE_BYTES: usize = ASSET_THUMBNAIL_CACHE_ENTRIES
    * (ASSET_THUMBNAIL_PX as usize)
    * (ASSET_THUMBNAIL_PX as usize)
    * 4;
/// Source files larger than this are never decoded for a thumbnail.
pub const ASSET_THUMBNAIL_SOURCE_MAX_BYTES: u64 = 12 * 1024 * 1024;
/// Source images with an edge longer than this are never decoded.
pub const ASSET_THUMBNAIL_SOURCE_MAX_SIDE: u32 = 8192;
/// Decoded thumbnails requested per frame (keeps scrolling smooth on large
/// folders: the rest appear over the following frames).
pub const ASSET_THUMBNAIL_DECODES_PER_FRAME: usize = 3;

/// Whether a file extension has a raster thumbnail decoder in the editor's
/// `image` feature set (png, jpeg, webp). Other textures (ktx2, bmp, tga)
/// and the HDR probe previews keep their generic glyph.
pub fn asset_thumbnail_supported(extension: &str) -> bool {
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp"
    )
}

/// Decodes a bounded, downscaled RGBA thumbnail of an image file.
///
/// Hard limits: only PNG/JPEG/WebP, files above
/// [`ASSET_THUMBNAIL_SOURCE_MAX_BYTES`] are refused before any decoding,
/// headers with an edge above [`ASSET_THUMBNAIL_SOURCE_MAX_SIDE`] are
/// refused, and the decoder's allocation limit is capped. Returns
/// `(width, height, rgba)` of the thumbnail, at most 72 px on its long edge.
pub fn decode_asset_thumbnail(path: &Path) -> Option<(usize, usize, Vec<u8>)> {
    let extension = path.extension().and_then(|value| value.to_str())?;
    if !asset_thumbnail_supported(extension) {
        return None;
    }
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > ASSET_THUMBNAIL_SOURCE_MAX_BYTES {
        return None;
    }
    let reader = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let (width, height) = reader.into_dimensions().ok()?;
    if width == 0 || height == 0 {
        return None;
    }
    if width > ASSET_THUMBNAIL_SOURCE_MAX_SIDE || height > ASSET_THUMBNAIL_SOURCE_MAX_SIDE {
        return None;
    }
    let mut reader = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(ASSET_THUMBNAIL_SOURCE_MAX_SIDE);
    limits.max_image_height = Some(ASSET_THUMBNAIL_SOURCE_MAX_SIDE);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let thumbnail = decoded
        .thumbnail(ASSET_THUMBNAIL_PX, ASSET_THUMBNAIL_PX)
        .to_rgba8();
    Some((
        thumbnail.width() as usize,
        thumbnail.height() as usize,
        thumbnail.into_raw(),
    ))
}

pub struct EditorState {
    pub scene: Scene,
    /// The index of the hierarchy of the scene.
    ///
    /// It is built when the hierarchy changes and thrown away when the scene is
    /// replaced, so the tree of a large imported scene is not walked every frame.
    hierarchy_index: Option<Arc<HierarchyIndex>>,
    /// A number that changes whenever the scene is replaced.
    ///
    /// The number of the contents of the scene is not enough to tell two states
    /// apart: the undo history restores an older copy of the scene, and that copy
    /// carries the number it had when it was taken. Two different states can have
    /// the same number, so a cache that is keyed by it would keep the wrong
    /// contents. This number never repeats, so it tells the states apart.
    scene_epoch: u64,
    pub project: Option<Project>,
    /// The scene file that is being edited (project-relative, forward
    /// slashes). Save writes here; it starts as the manifest's main scene
    /// and follows Open Scene / New Scene.
    pub current_scene_path: Option<String>,
    /// Primary selection; `selected_ids` holds the full scene-tree selection.
    pub selected: Option<EntityId>,
    pub selected_ids: BTreeSet<EntityId>,
    pub selection_anchor: Option<EntityId>,
    /// Expanded outliner parents; absence means collapsed. Persisted per
    /// scene file in `preferences.expanded_by_project` (UI_SPEC §5.3).
    pub expanded_entities: BTreeSet<EntityId>,
    /// Cached empty-state scene summary, keyed by scene identity plus its
    /// content/hierarchy revisions, so the counts are not recomputed by
    /// walking every entity on every frame (UI_SPEC §6.2). `scene_epoch`
    /// alone is not enough: in-place edits keep the epoch but bump the
    /// scene revisions.
    scene_summary_cache: Option<((u64, u64, u64, usize), SceneSummary)>,
    pub rename_target: Option<EntityId>,
    pub rename_buffer: String,
    pub camera: EditorCamera,
    pub camera_target: Vec3,
    /// Vertical FOV of the editor camera in degrees. The Render Lab's
    /// numeric field and lens chips write here, and the CPU proof reads
    /// the same value, so framing in the viewport is framing in the
    /// queued render.
    pub camera_vertical_fov_degrees: f32,
    pub play_mode: PlayMode,
    pub hierarchy_search: String,
    pub inspector_search: String,
    pub settings_search: String,
    pub settings_tab: SettingsTab,
    pub settings_draft: Option<EditorPreferences>,
    pub render_draft: Option<RenderSettings>,
    /// The refresh rate of the display the window is on, in Hz, captured at
    /// startup. `None` when the platform does not report one. Offered as a
    /// frame-rate cap next to the numeric target.
    pub display_refresh_hz: Option<u32>,
    pub mcp_editor: McpServerConfig,
    pub mcp_editor_new: bool,
    pub mcp_arguments_text: String,
    pub mcp_environment_text: String,
    pub mcp_validation: Option<String>,
    pub mcp_status: HashMap<String, McpStatus>,
    pub mcp_capabilities: HashMap<String, McpCapabilities>,
    pub mcp_connect_request: Option<String>,
    pub mcp_disconnect_request: Option<String>,
    pub mcp_log: Vec<String>,
    pub input_map_draft: Option<InputMap>,
    pub input_action_index: usize,
    pub input_binding_index: usize,
    pub input_capture: bool,
    pub input_validation: Option<String>,
    pub asset_search: String,
    pub asset_import_path: String,
    /// Output dock filter state.
    pub console_search: String,
    pub console_show_info: bool,
    pub console_show_warning: bool,
    pub console_show_error: bool,
    /// Fixed-size history of frame measurements for the profiler graph.
    pub frame_history: std::collections::VecDeque<PerformanceStats>,
    /// Scanned project filesystem, following Godot's editor file system cache design.
    pub assets: Option<vela_assets::FileSystemCache>,
    /// Project-relative path of the asset selected in the FileSystem dock.
    pub selected_asset: Option<String>,
    /// Expanded directories in the FileSystem dock.
    pub expanded_asset_dirs: BTreeSet<String>,
    /// The folder the asset grid shows (project-relative; empty = root).
    pub asset_grid_dir: String,
    /// Ordering chosen in the asset browser toolbar.
    pub asset_sort: AssetSort,
    /// Type filter chosen in the asset browser toolbar.
    pub asset_kind_filter: AssetKindFilter,
    /// Grid or list presentation of the asset browser.
    pub asset_view_mode: AssetViewMode,
    /// Every selected asset path (multi-select). `selected_asset` stays the
    /// primary selection so single-selection commands keep working.
    pub asset_selection: BTreeSet<String>,
    /// Anchor of a Shift-click range in the asset browser.
    asset_selection_anchor: Option<String>,
    /// Last asset-scan error, shown as an error state in the browser.
    pub asset_scan_error: Option<String>,
    /// LRU bookkeeping for `asset_thumbnails`.
    pub asset_thumbnail_cache: crate::design::ThumbnailCache,
    pub logs: Vec<LogEntry>,
    pub dirty: bool,
    pub dark_theme: bool,
    pub reduced_effects: bool,
    pub modal: EditorModal,
    pub modal_path: String,
    pub modal_name: String,
    /// A pending generic confirm modal (UI_SPEC §1.2), if one is armed.
    pub pending_confirm: Option<PendingConfirm>,
    pub command_palette_open: bool,
    pub command_palette_query: String,
    pub command_palette_selected: usize,
    pub command_palette_focus_requested: bool,
    pub close_requested: bool,
    /// Whether the graphics device was lost. The editor stops drawing when it is.
    pub device_lost: bool,
    /// The reason the device was lost.
    pub device_lost_reason: Option<String>,
    pub viewport_rect: egui::Rect,
    /// The screen area of the play-mode controls, so the mouse capture never grabs
    /// the cursor while the user wants to press Pause or Stop.
    pub play_controls_rect: Option<egui::Rect>,
    pub last_input_time: Option<f64>,
    /// File stamps of the project for hot reload (assets and scripts).
    file_watch: vela_core::reload::FileWatch,
    /// When the project was last polled for changed files.
    last_file_poll: Instant,
    pub performance: PerformanceStats,
    pub graphics: GraphicsStatus,
    pub play_backup: Option<Scene>,
    /// Play-mode demo player (third-person character + camera follow).
    pub play_demo: Option<PlayDemo>,
    /// The physics world of Play mode. It holds the bodies of the entities
    /// that carry a physics component, and it is the same bridge the runtime
    /// uses, so Play mode moves the bodies the way the game does.
    pub physics: Option<ScenePhysics>,
    /// The audio engine of Play mode, built when Play starts and dropped
    /// with the world it belongs to, exactly like the physics one.
    pub audio: Option<vela_audio::AudioEngine>,
    /// `AudioSource` entities of the scene being played, clips registered.
    play_audio_voices: Vec<PlayVoice>,
    /// The Lua scripts of Play mode, bound when Play starts. The editor
    /// previews the same scripts the runtime runs, with the same bridge.
    play_scripts: Option<vela_scripting::SceneScripts>,
    /// Seconds since Play started, handed to scripts as `vela.time`.
    play_elapsed: f32,
    /// Whether Play mode's world step is paused (scripts keep running).
    pub play_paused: bool,
    /// A script's request for the mouse cursor: `Some(true)` means show it.
    pub play_cursor_request: Option<bool>,
    /// The save file Play mode currently writes (a chosen slot), if any.
    play_save_path: Option<PathBuf>,
    /// The terrain being sculpted by the current pointer drag, if any.
    sculpt_active: Option<vela_core::EntityId>,
    /// Region terrain loaded for the viewport and the tools, by `vela://`
    /// source. The viewport streams these live copies while they exist.
    pub terrain_storages: HashMap<String, vela_scene::TerrainStorage>,
    /// Content revision per terrain source; bumped on every edit so the
    /// viewport streamer rehashes and rebuilds only the changed chunks.
    pub terrain_revisions: HashMap<String, u64>,
    /// The region stroke in progress: its source and the vertices touched.
    terrain_stroke: Option<(String, vela_scene::TerrainEdit)>,
    /// Which material layer the terrain brush paints: `None` sculpts heights,
    /// `Some(layer)` paints that layer's weights.
    pub terrain_paint_layer: Option<usize>,
    /// The region-terrain brush radius, in metres.
    pub terrain_brush_radius: f32,
    /// The region-terrain brush strength multiplier.
    pub terrain_brush_strength: f32,
    /// Whether the editor window is fullscreen (mirrored from the window).
    pub editor_fullscreen: bool,
    /// Whether gizmo drags snap to the grid and the angle step.
    pub transform_snap: bool,
    /// The grid step of snapping, in metres.
    pub snap_translation_m: f32,
    /// The angle step of snapping, in degrees.
    pub snap_rotation_degrees: f32,
    /// Whether the viewport draws the ground grid.
    pub viewport_grid: bool,
    /// Viewport display modes: lighting, shadows and global illumination.
    pub viewport_lit: bool,
    pub viewport_shadows: bool,
    pub viewport_gi: bool,
    /// A pending fullscreen change the window applies next frame.
    pub fullscreen_request: Option<bool>,
    /// Terrain strokes per undo entry, parallel to `undo_stack`.
    terrain_history: Vec<Vec<TerrainStroke>>,
    /// Terrain strokes per redo entry, parallel to `redo_stack`.
    terrain_redo: Vec<Vec<TerrainStroke>>,
    /// Particle emitters of the scene being played, with live systems.
    play_particle_emitters: Vec<(vela_core::EntityId, vela_scene::ParticleSpec)>,
    play_particle_world: vela_scene::ParticleWorld,
    /// Original terrain heightmap for play-mode ground collision.
    pub terrain_heights: Option<(usize, usize, Vec<u16>)>,
    /// Water bodies declared by `WaterVolume` components, cached for play-mode swimming.
    water_volumes: Vec<WaterVolumeComponent>,
    /// The scene revision the water cache was built for.
    water_volumes_key: (usize, u64),
    /// The clip shown in the animation timeline.
    pub animation_clip: usize,
    /// The track selected in the animation timeline.
    pub animation_track: usize,
    /// The keyframe selected in the animation timeline.
    pub animation_keyframe: usize,
    /// Whether the animation timeline plays.
    pub animation_playing: bool,
    /// The project-relative path of the script open in the script editor.
    pub script_path: Option<String>,
    /// The source shown in the script editor.
    pub script_source: String,
    /// The source as it was last read from disk, used to spot unsaved changes.
    pub script_saved_source: String,
    /// The problems found in the script.
    pub script_diagnostics: Vec<ScriptDiagnostic>,
    /// The errors the script raised the last time it was run in the editor.
    pub script_runtime_errors: Vec<ScriptDiagnostic>,
    pub show_welcome: bool,
    pub show_help: bool,
    pub show_templates: bool,
    pub show_about: bool,
    /// First-run tour session state (UI_SPEC §10.1); progress is never
    /// persisted, only `preferences.tour_completed` is.
    pub tour: TourState,
    /// Narrow-window panel overlays (UI_SPEC §2.2): in the 640–900pt band
    /// the hierarchy dock is effectively hidden and in minimal mode
    /// (<640pt) the inspector and bottom dock too; these session-only
    /// flags open the same panel content as a tier-3 overlay from the
    /// app bar. They never touch persisted visibility or widths.
    pub hierarchy_overlay_open: bool,
    pub inspector_overlay_open: bool,
    pub bottom_overlay_open: bool,
    pub gizmo_axis: Option<GizmoAxis>,
    pub gizmo_drag: Option<GizmoDrag>,
    pub transform_tool: TransformTool,
    pub undo_stack: Vec<Scene>,
    pub redo_stack: Vec<Scene>,
    pub preferences: EditorPreferences,
    preferences_path: PathBuf,
    preferences_dirty: bool,
    layout_save_at: Option<Instant>,
    asset_bounds: HashMap<String, LocalBounds>,
    /// Decoded gallery thumbnails, bounded by `gallery_thumbnail_cache`.
    gallery_textures: HashMap<PathBuf, egui::TextureHandle>,
    /// Decoded thumbnail textures of the asset browser, by project-relative
    /// path. `None` caches a file that is not an image or cannot be decoded.
    pub asset_thumbnails: HashMap<String, Option<egui::TextureHandle>>,
    /// Pure LRU bookkeeping for `gallery_textures` (design.rs): the
    /// insert/touch/remove calls there decide which texture handles
    /// stay alive.
    gallery_thumbnail_cache: crate::design::ThumbnailCache,
    /// The Render Lab queue (UI_SPEC §9). Lives here, not in a panel, so
    /// jobs keep running across workspace switches.
    pub render_queue: RenderQueue,
    /// Size of the next queued CPU proof.
    pub render_width: u32,
    pub render_height: u32,
    /// Events from the one running render worker, drained by
    /// `poll_render_queue` each frame.
    render_event_rx: Option<mpsc::Receiver<RenderWorkerEvent>>,
    render_worker_handle: Option<std::thread::JoinHandle<()>>,
    /// Gallery selection: the file shown in the preview strip.
    pub selected_render_path: Option<PathBuf>,
    /// The PNG a Delete confirmation will remove (see `ConfirmAction`).
    pending_delete_render: Option<PathBuf>,
    viewport_press_origin: Option<egui::Pos2>,
    viewport_last_pointer: Option<egui::Pos2>,
    viewport_dragging: bool,
    /// True while the viewport owns the mouse for camera navigation (right or middle drag).
    viewport_navigation: bool,
    environment_edit_active: bool,
    environment_edit_checkpointed: bool,
}

impl Default for EditorState {
    fn default() -> Self {
        // shortcut: debug-only preselection via CUBES_SELECT; upgrade to a command flag if exposed to users
        let selected = std::env::var("CUBES_SELECT")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .map(EntityId);
        // shortcut: debug-only tool selection via CUBES_TOOL; upgrade to a command flag if exposed to users
        let transform_tool = match std::env::var("CUBES_TOOL").as_deref() {
            Ok("rotate") => TransformTool::Rotate,
            Ok("scale") => TransformTool::Scale,
            _ => TransformTool::Translate,
        };
        // shortcut: debug-only mesh assignment via CUBES_MESH_ASSET; upgrade to a command flag if exposed to users
        let mut scene = Scene::starter_scene();
        if let Ok(asset) = std::env::var("CUBES_MESH_ASSET") {
            let ids: Vec<_> = scene.entities.keys().copied().collect();
            for id in ids {
                let Ok(entity) = scene.entity_mut(id) else {
                    continue;
                };
                if let Some(Component::Mesh(mesh)) = entity.components.get_mut(&ComponentKind::Mesh)
                    && mesh.primitive == PrimitiveKind::Cube
                {
                    mesh.asset = Some(asset.clone());
                }
            }
        }
        Self {
            scene,
            hierarchy_index: None,
            scene_epoch: 0,
            project: None,
            current_scene_path: None,
            selected,
            selected_ids: selected.into_iter().collect(),
            selection_anchor: selected,
            expanded_entities: BTreeSet::new(),
            scene_summary_cache: None,
            rename_target: None,
            rename_buffer: String::new(),
            camera: EditorCamera::Orbit {
                yaw: 0.72,
                pitch: 0.48,
                distance: 10.0,
            },
            camera_target: Vec3::ZERO,
            camera_vertical_fov_degrees: EDITOR_VERTICAL_FOV_DEGREES,
            play_mode: PlayMode::Editing,
            hierarchy_search: String::new(),
            inspector_search: String::new(),
            settings_search: String::new(),
            settings_tab: SettingsTab::default(),
            settings_draft: None,
            render_draft: None,
            display_refresh_hz: None,
            mcp_editor: McpServerConfig::default(),
            mcp_editor_new: true,
            mcp_arguments_text: String::new(),
            mcp_environment_text: String::new(),
            mcp_validation: None,
            mcp_status: HashMap::new(),
            mcp_capabilities: HashMap::new(),
            mcp_connect_request: None,
            mcp_disconnect_request: None,
            mcp_log: Vec::new(),
            input_map_draft: None,
            input_action_index: 0,
            input_binding_index: 0,
            input_capture: false,
            input_validation: None,
            asset_search: String::new(),
            asset_import_path: String::new(),
            console_search: String::new(),
            console_show_info: true,
            console_show_warning: true,
            console_show_error: true,
            frame_history: std::collections::VecDeque::with_capacity(240),
            assets: None,
            selected_asset: None,
            expanded_asset_dirs: BTreeSet::new(),
            asset_grid_dir: String::new(),
            logs: Vec::new(),
            dirty: false,
            dark_theme: true,
            reduced_effects: false,
            modal: EditorModal::None,
            modal_path: String::new(),
            modal_name: "Untitled Game".to_owned(),
            pending_confirm: None,
            command_palette_open: false,
            command_palette_query: String::new(),
            command_palette_selected: 0,
            command_palette_focus_requested: false,
            close_requested: false,
            device_lost: false,
            device_lost_reason: None,
            viewport_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0)),
            play_controls_rect: None,
            last_input_time: None,
            file_watch: vela_core::reload::FileWatch::new(),
            last_file_poll: Instant::now(),
            performance: PerformanceStats::default(),
            graphics: GraphicsStatus::default(),
            play_backup: None,
            play_demo: None,
            physics: None,
            audio: None,
            play_audio_voices: Vec::new(),
            play_scripts: None,
            play_elapsed: 0.0,
            play_paused: false,
            play_cursor_request: None,
            play_save_path: None,
            sculpt_active: None,
            terrain_storages: HashMap::new(),
            terrain_revisions: HashMap::new(),
            terrain_stroke: None,
            terrain_paint_layer: None,
            terrain_brush_radius: 10.0,
            terrain_brush_strength: 1.0,
            editor_fullscreen: false,
            fullscreen_request: None,
            transform_snap: false,
            snap_translation_m: 0.5,
            snap_rotation_degrees: 15.0,
            viewport_grid: true,
            viewport_lit: true,
            viewport_shadows: true,
            viewport_gi: true,
            terrain_history: Vec::new(),
            terrain_redo: Vec::new(),
            play_particle_emitters: Vec::new(),
            play_particle_world: vela_scene::ParticleWorld::new(),
            terrain_heights: None,
            water_volumes: Vec::new(),
            water_volumes_key: (0, 0),
            animation_clip: 0,
            animation_track: 0,
            animation_keyframe: 0,
            animation_playing: false,
            script_path: None,
            script_source: String::new(),
            script_saved_source: String::new(),
            script_diagnostics: Vec::new(),
            script_runtime_errors: Vec::new(),
            show_welcome: !welcome_marker_exists(),
            show_help: false,
            show_templates: false,
            show_about: false,
            tour: TourState::default(),
            hierarchy_overlay_open: false,
            inspector_overlay_open: false,
            bottom_overlay_open: false,
            gizmo_axis: None,
            gizmo_drag: None,
            transform_tool,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            preferences: EditorPreferences::default(),
            preferences_path: EditorPreferences::path()
                .unwrap_or_else(|_| PathBuf::from("editor-preferences.json")),
            preferences_dirty: false,
            layout_save_at: None,
            asset_bounds: HashMap::new(),
            gallery_textures: HashMap::new(),
            asset_thumbnails: HashMap::new(),
            asset_sort: AssetSort::default(),
            asset_kind_filter: AssetKindFilter::default(),
            asset_view_mode: AssetViewMode::default(),
            asset_selection: BTreeSet::new(),
            asset_selection_anchor: None,
            asset_scan_error: None,
            asset_thumbnail_cache: crate::design::ThumbnailCache::new(
                ASSET_THUMBNAIL_CACHE_ENTRIES,
                ASSET_THUMBNAIL_CACHE_BYTES,
            ),
            gallery_thumbnail_cache: crate::design::ThumbnailCache::default(),
            render_queue: RenderQueue::new(),
            render_width: RENDER_PROOF_DEFAULT_WIDTH,
            render_height: RENDER_PROOF_DEFAULT_HEIGHT,
            render_event_rx: None,
            render_worker_handle: None,
            selected_render_path: None,
            pending_delete_render: None,
            viewport_press_origin: None,
            viewport_last_pointer: None,
            viewport_dragging: false,
            viewport_navigation: false,
            environment_edit_active: false,
            environment_edit_checkpointed: false,
        }
    }
}

impl EditorState {
    /// Replaces the scene and throws away the caches that belong to the old one.
    ///
    /// The index of the hierarchy is built from a scene, so it cannot outlive it.
    pub fn set_scene(&mut self, scene: Scene) {
        self.scene = scene;
        self.hierarchy_index = None;
        // The bodies of the old scene are gone: a world that holds their
        // numbers would move entities of the new one by mistake.
        self.physics = None;
        self.audio = None;
        self.play_audio_voices.clear();
        self.play_particle_world.clear();
        self.play_particle_emitters.clear();
        self.play_scripts = None;
        self.play_elapsed = 0.0;
        self.sculpt_active = None;
        // The new scene is a different one, even when the old one was restored
        // from the undo history. The number tells the caches apart.
        self.scene_epoch += 1;
    }

    /// The number that tells the current scene apart from every other one.
    pub fn scene_epoch(&self) -> u64 {
        self.scene_epoch
    }

    /// The index of the hierarchy of the scene.
    ///
    /// The index is built when it is missing or when the hierarchy of the scene
    /// changed since it was built. It is handed out as a shared pointer so the
    /// caller can hold on to it while it reads the rest of the state.
    pub fn hierarchy_index(&mut self) -> Arc<HierarchyIndex> {
        let stale = self
            .hierarchy_index
            .as_ref()
            .is_none_or(|index| !index.matches(&self.scene));
        if stale {
            self.hierarchy_index = Some(Arc::new(HierarchyIndex::build(&self.scene)));
        }
        Arc::clone(
            self.hierarchy_index
                .as_ref()
                .expect("the index was just built"),
        )
    }

    pub fn load_preferences(&mut self) {
        match EditorPreferences::load_from_with_migration(&self.preferences_path) {
            Ok((preferences, migrated)) => {
                self.apply_preferences(preferences, false);
                self.preferences_dirty = migrated;
            }
            Err(error) => self.log(
                LogLevel::Warning,
                format!("Editor preferences could not be loaded: {error:#}"),
            ),
        }
    }

    pub fn capture_input_key(&mut self, key: KeyboardKey) {
        let Some(map) = self.input_map_draft.as_mut() else {
            return;
        };
        let Some(action_name) = map
            .actions
            .get(self.input_action_index)
            .map(|action| action.name.clone())
        else {
            return;
        };
        let Some(existing) = map
            .actions
            .get(self.input_action_index)
            .and_then(|action| action.bindings.get(self.input_binding_index))
        else {
            return;
        };
        let binding = match existing {
            Binding::Button(ButtonBinding::Keyboard(_)) => {
                Binding::Button(ButtonBinding::Keyboard(key))
            }
            Binding::Axis(AxisBinding::Keyboard { direction, .. }) => {
                Binding::Axis(AxisBinding::Keyboard {
                    key,
                    direction: *direction,
                })
            }
            _ => {
                self.input_validation =
                    Some("Only keyboard bindings can be captured with a key".to_owned());
                self.input_capture = false;
                return;
            }
        };
        let result = map.rebind(&action_name, self.input_binding_index, binding);
        self.input_validation = result.err().map(|error| error.to_string());
        self.input_capture = false;
    }

    fn apply_preferences(&mut self, mut preferences: EditorPreferences, save: bool) -> bool {
        preferences.validate();
        self.dark_theme = preferences.dark_theme;
        self.reduced_effects = preferences.reduced_effects;
        self.asset_view_mode =
            AssetViewMode::from_preference_str(&preferences.layout.asset_view_mode);
        self.asset_sort = AssetSort::from_preference_str(&preferences.layout.asset_sort);
        self.asset_kind_filter =
            AssetKindFilter::from_preference_str(&preferences.layout.asset_kind_filter);
        self.preferences = preferences;
        if save {
            if let Err(error) = self.preferences.save_to(&self.preferences_path) {
                self.log(
                    LogLevel::Error,
                    format!("Editor preferences could not be saved: {error:#}"),
                );
                return false;
            }
            self.preferences_dirty = false;
            self.layout_save_at = None;
        }
        true
    }

    /// Updates the asset browser view mode and marks preferences dirty so the
    /// chosen presentation survives editor restarts.
    pub fn set_asset_view_mode(&mut self, mode: AssetViewMode) {
        if self.asset_view_mode == mode {
            return;
        }
        self.asset_view_mode = mode;
        self.preferences.layout.asset_view_mode = mode.as_preference_str().to_owned();
        self.preferences_dirty = true;
    }

    /// Updates the asset browser sort order and persists it.
    pub fn set_asset_sort(&mut self, sort: AssetSort) {
        if self.asset_sort == sort {
            return;
        }
        self.asset_sort = sort;
        self.preferences.layout.asset_sort = sort.as_preference_str().to_owned();
        self.preferences_dirty = true;
    }

    /// Updates the asset browser kind filter and persists it.
    pub fn set_asset_kind_filter(&mut self, filter: AssetKindFilter) {
        if self.asset_kind_filter == filter {
            return;
        }
        self.asset_kind_filter = filter;
        self.preferences.layout.asset_kind_filter = filter.as_preference_str().to_owned();
        self.preferences_dirty = true;
    }

    pub fn toggle_dark_theme(&mut self) {
        self.dark_theme = !self.dark_theme;
        self.preferences.dark_theme = self.dark_theme;
        if let Some(draft) = self.settings_draft.as_mut() {
            draft.dark_theme = self.dark_theme;
        }
        self.preferences_dirty = true;
    }

    pub fn set_hierarchy_visible(&mut self, visible: bool) {
        if self.preferences.show_hierarchy == visible {
            return;
        }
        self.preferences.show_hierarchy = visible;
        if let Some(draft) = self.settings_draft.as_mut() {
            draft.show_hierarchy = visible;
        }
        self.preferences_dirty = true;
    }

    pub fn set_inspector_visible(&mut self, visible: bool) {
        if self.preferences.show_inspector == visible {
            return;
        }
        self.preferences.show_inspector = visible;
        if let Some(draft) = self.settings_draft.as_mut() {
            draft.show_inspector = visible;
        }
        self.preferences_dirty = true;
    }

    pub fn set_bottom_panel_visible(&mut self, visible: bool) {
        if self.preferences.show_bottom_panel == visible {
            return;
        }
        self.preferences.show_bottom_panel = visible;
        if let Some(draft) = self.settings_draft.as_mut() {
            draft.show_bottom_panel = visible;
        }
        self.preferences_dirty = true;
    }

    pub fn set_status_bar_visible(&mut self, visible: bool) {
        if self.preferences.show_status_bar == visible {
            return;
        }
        self.preferences.show_status_bar = visible;
        if let Some(draft) = self.settings_draft.as_mut() {
            draft.show_status_bar = visible;
        }
        self.preferences_dirty = true;
    }

    pub fn set_bottom_tab(&mut self, tab: BottomDockTab) {
        if self.preferences.layout.bottom_tab == tab {
            return;
        }
        self.preferences.layout.bottom_tab = tab;
        self.sync_layout_to_draft();
        self.preferences_dirty = true;
    }

    pub fn set_inspector_tab(&mut self, tab: InspectorDockTab) {
        if self.preferences.layout.inspector_tab == tab {
            return;
        }
        self.preferences.layout.inspector_tab = tab;
        self.sync_layout_to_draft();
        self.preferences_dirty = true;
    }

    /// The named workspace whose arrangement the current dock state
    /// matches, or `None` for an honest `Custom` arrangement
    /// (UI_SPEC §3/§10; widths may differ freely without becoming
    /// Custom — only visibility flags and tab selection count).
    pub fn current_workspace(&self) -> Option<Workspace> {
        let layout = &self.preferences.layout;
        match (layout.inspector_tab, layout.bottom_tab) {
            (InspectorDockTab::Object, BottomDockTab::Assets)
                if self.preferences.show_hierarchy =>
            {
                Some(Workspace::Studio)
            }
            (InspectorDockTab::World, BottomDockTab::Terrain) => Some(Workspace::WorldLab),
            (InspectorDockTab::World, BottomDockTab::Renders) => Some(Workspace::RenderLab),
            (InspectorDockTab::Object, BottomDockTab::Script) => Some(Workspace::GameStudio),
            _ => None,
        }
    }

    /// Applies a named workspace's factory arrangement (UI_SPEC §10):
    /// panel visibility plus the inspector/bottom tab selections.
    /// Panel widths are left alone — switching workspace is not a reset.
    pub fn apply_workspace(&mut self, workspace: Workspace) {
        use BottomDockTab as Bottom;
        use InspectorDockTab as Inspector;
        match workspace {
            Workspace::Studio => {
                self.set_hierarchy_visible(true);
                self.set_inspector_visible(true);
                self.set_bottom_panel_visible(true);
                self.set_inspector_tab(Inspector::Object);
                self.set_bottom_tab(Bottom::Assets);
            }
            Workspace::WorldLab => {
                self.set_hierarchy_visible(true);
                self.set_inspector_visible(true);
                self.set_bottom_panel_visible(true);
                self.set_inspector_tab(Inspector::World);
                // World building: the terrain tools are the point of this
                // workspace, and the grid helps read the ground.
                self.set_bottom_tab(Bottom::Terrain);
                self.viewport_grid = true;
            }
            Workspace::RenderLab => {
                // The viewport gets the room; environment and performance stay.
                self.set_hierarchy_visible(false);
                self.set_inspector_visible(true);
                self.set_bottom_panel_visible(true);
                self.set_inspector_tab(Inspector::World);
                self.set_bottom_tab(Bottom::Renders);
                // A clean frame for judging renders: no editor grid.
                self.viewport_grid = false;
            }
            Workspace::GameStudio => {
                self.set_hierarchy_visible(true);
                self.set_inspector_visible(true);
                self.set_bottom_panel_visible(true);
                self.set_inspector_tab(Inspector::Object);
                self.set_bottom_tab(Bottom::Script);
            }
        }
    }

    /// Arms a generic confirm modal (UI_SPEC §1.2). Arming never runs
    /// the action — `confirm_pending` does, `cancel_confirm` drops it.
    pub fn request_confirm(&mut self, confirm: PendingConfirm) {
        self.pending_confirm = Some(confirm);
    }

    /// Drops a pending confirm without running its action (Cancel,
    /// title-bar × and Esc all funnel here).
    pub fn cancel_confirm(&mut self) {
        self.pending_confirm = None;
        self.pending_delete_render = None;
    }

    /// Runs the pending confirm's action and clears it. The confirmed
    /// effect lives here, behind the modal, so the View menu, the
    /// palette and Settings → Interface all share one code path:
    /// `commands::execute(ResetLayout)` arms the confirm, this runs it.
    pub fn confirm_pending(&mut self) {
        let Some(pending) = self.pending_confirm.take() else {
            return;
        };
        match pending.action {
            ConfirmAction::ResetLayout => {
                self.reset_workspace_layout();
            }
            ConfirmAction::DeleteRender => {
                if let Some(path) = self.pending_delete_render.take() {
                    self.delete_render_file(&path);
                }
            }
        }
    }

    /// Resets the workspace layout to its factory default (UI_SPEC
    /// §1.7): the active workspace's dock layout (widths, tabs and
    /// visibility) is restored, all saved floating-window geometry is
    /// cleared, and the open scene's outliner expansion is cleared
    /// (in memory and in `expanded_by_project`). A Custom arrangement
    /// resets to Studio, the default workspace. Theme, scale,
    /// beginner mode, projects, recent projects and MCP servers are
    /// untouched. An open Settings draft is re-synced on exactly the
    /// layout fields so unsaved draft edits elsewhere survive.
    /// Returns the workspace that was restored.
    pub fn reset_workspace_layout(&mut self) -> Workspace {
        let active = self.current_workspace().unwrap_or(Workspace::Studio);
        self.preferences.layout = vela_core::FixedDockLayout::default();
        self.sync_layout_to_draft();
        self.apply_workspace(active);
        self.set_status_bar_visible(true);
        self.preferences.window_geometry.clear();
        self.expanded_entities.clear();
        self.record_expanded_entities();
        if let Some(draft) = self.settings_draft.as_mut() {
            // The setters above only sync a draft field when the applied
            // value changed; force the reset layout into the draft so
            // Apply cannot resurrect the pre-reset arrangement.
            draft.layout = self.preferences.layout.clone();
            draft.show_hierarchy = self.preferences.show_hierarchy;
            draft.show_inspector = self.preferences.show_inspector;
            draft.show_bottom_panel = self.preferences.show_bottom_panel;
            draft.show_status_bar = self.preferences.show_status_bar;
            draft.window_geometry.clear();
        }
        self.preferences_dirty = true;
        self.log(LogLevel::Info, format!("Layout reset ({})", active.label()));
        active
    }

    pub fn record_hierarchy_width(&mut self, width: f32) {
        if !width.is_finite() || (self.preferences.layout.hierarchy_width - width).abs() < 0.5 {
            return;
        }
        self.preferences.layout.hierarchy_width = width;
        self.preferences.layout.validate();
        self.sync_layout_to_draft();
        self.schedule_layout_save();
    }

    pub fn record_inspector_width(&mut self, width: f32) {
        if !width.is_finite() || (self.preferences.layout.inspector_width - width).abs() < 0.5 {
            return;
        }
        self.preferences.layout.inspector_width = width;
        self.preferences.layout.validate();
        self.sync_layout_to_draft();
        self.schedule_layout_save();
    }

    pub fn record_bottom_height(&mut self, height: f32) {
        if !height.is_finite() || (self.preferences.layout.bottom_height - height).abs() < 0.5 {
            return;
        }
        self.preferences.layout.bottom_height = height;
        self.preferences.layout.validate();
        self.sync_layout_to_draft();
        self.schedule_layout_save();
    }

    fn sync_layout_to_draft(&mut self) {
        if let Some(draft) = self.settings_draft.as_mut() {
            draft.layout = self.preferences.layout.clone();
        }
    }

    fn schedule_layout_save(&mut self) {
        self.layout_save_at = Some(Instant::now() + Duration::from_millis(300));
    }

    pub fn open_command_palette(&mut self) {
        self.command_palette_open = true;
        self.command_palette_query.clear();
        self.command_palette_selected = 0;
        self.command_palette_focus_requested = true;
    }

    pub fn close_command_palette(&mut self) {
        self.command_palette_open = false;
        self.command_palette_focus_requested = false;
    }

    pub fn open_settings(&mut self) {
        self.show_welcome = false;
        self.show_help = false;
        self.show_templates = false;
        self.show_about = false;
        self.settings_draft = Some(self.preferences.clone());
        self.render_draft = self.project.as_ref().map(|project| {
            let mut render = project.manifest().render.clone();
            render.apply_preset();
            render
        });
        self.settings_search.clear();
        self.settings_tab = SettingsTab::default();
        self.mcp_editor = McpServerConfig::default();
        self.mcp_editor_new = true;
        self.mcp_arguments_text.clear();
        self.mcp_environment_text.clear();
        self.mcp_validation = None;
        self.input_map_draft = self
            .project
            .as_ref()
            .map(|project| project.manifest().input_map.clone());
        self.input_action_index = 0;
        self.input_binding_index = 0;
        self.input_capture = false;
        self.input_validation = None;
    }

    pub fn cancel_settings(&mut self) {
        self.settings_draft = None;
        self.render_draft = None;
    }

    pub fn apply_settings(&mut self) {
        let input_map = self.input_map_draft.clone();
        if let Some(map) = input_map.as_ref()
            && let Err(error) = map.validate()
        {
            self.input_validation = Some(error.to_string());
            self.log(LogLevel::Error, format!("Input map was not saved: {error}"));
            return;
        }
        let Some(draft) = self.settings_draft.take() else {
            return;
        };
        if !self.apply_preferences(draft.clone(), true) {
            self.settings_draft = Some(draft);
            return;
        }
        let render = self.render_draft.clone();
        if input_map.is_none() && render.is_none() {
            self.log(LogLevel::Info, "Editor preferences saved");
            return;
        }
        let Some(project) = self.project.as_mut() else {
            self.log(
                LogLevel::Warning,
                "Project graphics and input map changes require an open project; editor preferences were saved",
            );
            return;
        };
        let original_input_map = project.manifest().input_map.clone();
        let original_render = project.manifest().render.clone();
        let mut changed = false;
        if let Some(input_map) = input_map
            && project.manifest().input_map != input_map
        {
            project.manifest_mut().input_map = input_map;
            changed = true;
        }
        if let Some(mut render) = render {
            render.validate();
            if project.manifest().render != render {
                project.manifest_mut().render = render;
                changed = true;
            }
        }
        if changed && let Err(error) = project.save_manifest() {
            project.manifest_mut().input_map = original_input_map;
            project.manifest_mut().render = original_render;
            self.settings_draft = Some(draft);
            self.log(
                LogLevel::Error,
                format!("Project settings could not be saved: {error:#}"),
            );
            return;
        }
        self.graphics.project_backend = project.manifest().render.backend.as_str().to_owned();
        self.render_draft = None;
        self.log(
            LogLevel::Info,
            "Editor preferences and project settings saved; restart to apply graphics changes",
        );
    }

    pub fn reset_settings_draft(&mut self) {
        self.settings_draft = Some(EditorPreferences::default());
    }

    fn remember_project(&mut self, path: &Path) {
        self.preferences.remember_project(path);
        self.preferences_dirty = true;
    }

    pub fn save_preferences_if_dirty(&mut self) {
        if let Some(deadline) = self.layout_save_at
            && Instant::now() >= deadline
        {
            self.layout_save_at = None;
            self.preferences_dirty = true;
        }
        if !self.preferences_dirty {
            return;
        }
        if let Err(error) = self.preferences.save_to(&self.preferences_path) {
            self.log(
                LogLevel::Error,
                format!("Editor preferences could not be saved: {error:#}"),
            );
        } else {
            self.preferences_dirty = false;
        }
    }

    pub fn save_preferences_now(&mut self) {
        if self.layout_save_at.take().is_some() {
            self.preferences_dirty = true;
        }
        self.save_preferences_if_dirty();
    }

    pub fn request_mcp_connect(&mut self, id: String) {
        self.mcp_disconnect_request = None;
        self.mcp_connect_request = Some(id);
    }

    pub fn request_mcp_disconnect(&mut self, id: String) {
        self.mcp_connect_request = None;
        self.mcp_disconnect_request = Some(id);
    }

    pub fn log_mcp(&mut self, message: impl Into<String>) {
        let message = message.into();
        if self.mcp_log.len() >= 100 {
            self.mcp_log.remove(0);
        }
        self.mcp_log.push(message);
    }

    pub fn log(&mut self, level: LogLevel, message: impl Into<String>) {
        let message = message.into();
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs_f64())
            .unwrap_or_default();
        // Godot-style run-length coalescing: identical consecutive messages share one row.
        if let Some(last) = self.logs.last_mut()
            && last.level == level
            && last.message == message
            && timestamp - last.timestamp < 1.0
        {
            last.count += 1;
            last.timestamp = timestamp;
            return;
        }
        if self.logs.len() >= 10_000 {
            self.logs.remove(0);
        }
        self.logs.push(LogEntry {
            level,
            message,
            timestamp,
            count: 1,
        });
    }

    /// Clears the Output dock.
    pub fn clear_console(&mut self) {
        self.logs.clear();
    }

    /// Appends a frame measurement to the profiler history, keeping a fixed-size window.
    pub fn record_performance(&mut self, stats: PerformanceStats) {
        self.performance = stats;
        if self.frame_history.len() == self.frame_history.capacity() {
            self.frame_history.pop_front();
        }
        self.frame_history.push_back(stats);
    }

    /// All selected entities in stable ID order. The primary selection is always first.
    pub fn selection_ids(&self) -> Vec<EntityId> {
        let mut ids: Vec<EntityId> = self.selected_ids.iter().copied().collect();
        if let Some(primary) = self.selected {
            ids.retain(|id| *id != primary);
            ids.insert(0, primary);
        }
        ids
    }

    pub fn selected_count(&self) -> usize {
        self.selected_ids.len()
    }

    /// Replaces the selection, like a plain click in a scene tree.
    pub fn select_only(&mut self, id: EntityId) {
        self.selected = Some(id);
        self.selected_ids.clear();
        self.selected_ids.insert(id);
        self.selection_anchor = Some(id);
    }

    /// Ctrl/Cmd-click: toggles one entity without losing the rest of the selection.
    pub fn toggle_selected(&mut self, id: EntityId) {
        if self.selected_ids.remove(&id) {
            self.selected = self.selected_ids.iter().next().copied();
            self.selection_anchor = self.selected;
        } else {
            self.selected_ids.insert(id);
            self.selected = Some(id);
            self.selection_anchor = Some(id);
        }
    }

    /// Shift-click over an ordered row list: selects from the anchor to the target.
    pub fn select_range_to(&mut self, id: EntityId, ordered: &[EntityId]) {
        let Some(anchor) = self.selection_anchor else {
            self.select_only(id);
            return;
        };
        let Some(anchor_index) = ordered.iter().position(|candidate| *candidate == anchor) else {
            self.select_only(id);
            return;
        };
        let Some(target_index) = ordered.iter().position(|candidate| *candidate == id) else {
            return;
        };
        let (start, end) = if anchor_index <= target_index {
            (anchor_index, target_index)
        } else {
            (target_index, anchor_index)
        };
        self.selected_ids = ordered[start..=end].iter().copied().collect();
        self.selected = Some(id);
    }

    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.selected_ids.clear();
        self.selection_anchor = None;
    }

    fn prune_selection(&mut self) {
        self.selected_ids
            .retain(|id| self.scene.entities.contains_key(id));
        if self
            .selected
            .is_some_and(|id| !self.selected_ids.contains(&id))
        {
            self.selected = self.selected_ids.iter().next().copied();
        }
        if self
            .selection_anchor
            .is_some_and(|id| !self.selected_ids.contains(&id))
        {
            self.selection_anchor = None;
        }
        if self
            .rename_target
            .is_some_and(|id| !self.scene.entities.contains_key(&id))
        {
            self.rename_target = None;
        }
    }

    /// How often the project's files are checked for hot reload.
    pub const HOT_RELOAD_INTERVAL: Duration = Duration::from_secs(1);

    /// Polls the project's asset and script folders for changed files.
    ///
    /// Throttled to [`Self::HOT_RELOAD_INTERVAL`]; the first poll after a
    /// project opens only records a baseline. Returns what changed since the
    /// last poll, in path order.
    pub fn poll_asset_changes(&mut self) -> Vec<vela_core::reload::FileChange> {
        let roots = {
            let Some(project) = self.project.as_ref() else {
                return Vec::new();
            };
            vec![project.paths().assets_dir(), project.paths().scripts_dir()]
        };
        if self.last_file_poll.elapsed() < Self::HOT_RELOAD_INTERVAL {
            return Vec::new();
        }
        self.last_file_poll = Instant::now();
        self.file_watch.poll(&roots)
    }

    pub fn checkpoint(&mut self) {
        self.undo_stack.push(self.scene.clone());
        // The terrain history is kept in lockstep with the scene history:
        // one entry per checkpoint, filled by the terrain strokes that
        // happen before the next one.
        self.terrain_history.push(Vec::new());
        if self.undo_stack.len() > 64 {
            self.undo_stack.remove(0);
            self.terrain_history.remove(0);
        }
        self.redo_stack.clear();
        self.terrain_redo.clear();
    }

    /// Forgets the checkpoint just pushed (an action that turned out invalid).
    fn discard_last_checkpoint(&mut self) {
        self.undo_stack.pop();
        self.terrain_history.pop();
    }

    /// Empties both histories, e.g. when another project is opened.
    fn clear_history(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.terrain_history.clear();
        self.terrain_redo.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(scene) = self.undo_stack.pop() else {
            return false;
        };
        let strokes = self.terrain_history.pop().unwrap_or_default();
        self.redo_stack.push(self.scene.clone());
        for stroke in strokes.iter().rev() {
            self.apply_terrain_stroke(stroke, false);
        }
        self.terrain_redo.push(strokes);
        self.restore_scene(scene);
        self.log(LogLevel::Info, "Undo");
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(scene) = self.redo_stack.pop() else {
            return false;
        };
        let strokes = self.terrain_redo.pop().unwrap_or_default();
        self.undo_stack.push(self.scene.clone());
        for stroke in &strokes {
            self.apply_terrain_stroke(stroke, true);
        }
        self.terrain_history.push(strokes);
        self.restore_scene(scene);
        self.log(LogLevel::Info, "Redo");
        true
    }

    fn restore_scene(&mut self, scene: Scene) {
        self.set_scene(scene);
        self.load_terrain_heightmap();
        self.environment_edit_active = false;
        self.environment_edit_checkpointed = false;
        self.prune_selection();
        self.dirty = true;
    }

    pub fn set_play_mode(&mut self, mode: PlayMode) {
        match mode {
            PlayMode::Editing => {
                if let Some(scene) = self.play_backup.take() {
                    self.set_scene(scene);
                    self.load_terrain_heightmap();
                }
                self.play_paused = false;
                self.play_cursor_request = None;
                self.play_demo = None;
                self.physics = None;
                self.audio = None;
                self.play_audio_voices.clear();
                self.play_particle_world.clear();
                self.play_particle_emitters.clear();
                self.play_scripts = None;
                self.play_elapsed = 0.0;
                self.play_mode = PlayMode::Editing;
            }
            PlayMode::Playing => {
                if self.play_mode == PlayMode::Editing {
                    self.play_backup = Some(self.scene.clone());
                    self.spawn_play_demo();
                    // Region terrains under the scene load before the world
                    // is built, so the character stands on them.
                    self.load_region_terrains();
                    // The world is built after the demo moved the camera to
                    // its feet, so the bodies start where the scene says.
                    self.physics = Some(ScenePhysics::bind(&self.scene));
                    self.bind_play_audio();
                    self.bind_play_scripts();
                    self.bind_play_particles();
                }
                self.play_mode = PlayMode::Playing;
            }
            PlayMode::Paused => self.play_mode = PlayMode::Paused,
        }
    }

    pub fn dismiss_welcome(&mut self) {
        self.show_welcome = false;
        mark_welcome_seen();
    }

    pub fn start_starter_template(&mut self) {
        self.dismiss_welcome();
        self.show_templates = false;
        self.modal = EditorModal::NewProject;
        self.modal_name = "CUBES Game".to_owned();
    }

    /// Starts (or restarts) the first-run tour from step 1, closing the
    /// Quick Start and Templates windows that launch it. Abandoning a
    /// tour and relaunching always restarts at step 1 with predicates
    /// re-evaluated (UI_SPEC §10.1); steps already done in state are
    /// skipped by the poll that runs immediately.
    pub fn start_tour(&mut self) {
        self.show_help = false;
        self.show_templates = false;
        self.tour = TourState {
            active: true,
            step: TourStep::Starter,
            ..TourState::default()
        };
        self.capture_tour_step_snapshot();
        self.poll_tour();
    }

    /// Dismisses the tour without completing it (Skip tour, the ×, or
    /// Esc — UI_SPEC §10.1: one press, no confirm). `tour_completed`
    /// keeps its previous value, and relaunching from Help restarts at
    /// step 1.
    pub fn dismiss_tour(&mut self) {
        if !self.tour.active {
            return;
        }
        self.tour = TourState::default();
        self.log(
            LogLevel::Info,
            "Tour dismissed — restart it anytime from Help → First-run tour",
        );
    }

    /// Captures the snapshot the current step's predicate compares
    /// against. Called every time a step becomes current (start,
    /// auto-advance, Back, Next), so revisiting a snapshot step with
    /// Back honestly requires doing it again from there.
    fn capture_tour_step_snapshot(&mut self) {
        match self.tour.step {
            TourStep::Orbit => {
                let camera = self.editor_camera();
                self.tour.camera_snapshot = Some((camera.position, self.camera_target));
            }
            TourStep::Move => {
                self.tour.move_snapshot = self.tour_selected_translation();
            }
            TourStep::Play => {
                self.tour.play_seen = false;
            }
            _ => {}
        }
    }

    fn tour_selected_translation(&self) -> Option<(EntityId, Vec3)> {
        let id = self.selected?;
        let snapshot = self.transform_snapshot_for(id)?;
        Some((id, Vec3::from_array(snapshot.translation)))
    }

    /// The UI_SPEC §10.1 predicate for one tour step, read literally
    /// over existing state. Pure: it never mutates, so the tour card can
    /// poll it every frame and `advance_tour_step` can gate Next on it.
    pub fn tour_step_predicate(&self, step: TourStep) -> bool {
        match step {
            // Starter scene entities present (Player Cube / Main Camera).
            TourStep::Starter => self
                .scene
                .entities
                .values()
                .any(|entity| entity.name == "Player Cube" || entity.name == "Main Camera"),
            // Camera position/target moved > ε from the step-start snapshot.
            TourStep::Orbit => {
                let Some((position, target)) = self.tour.camera_snapshot else {
                    return false;
                };
                let camera = self.editor_camera();
                camera.position.distance(position) > TOUR_CAMERA_EPSILON_METERS
                    || self.camera_target.distance(target) > TOUR_CAMERA_EPSILON_METERS
            }
            // `selected.is_some()` — any selection satisfies the step.
            TourStep::Select => self.selected.is_some(),
            // The selected entity's translation changed from step-start.
            TourStep::Move => {
                let Some((id, translation)) = self.tour.move_snapshot else {
                    return false;
                };
                self.selected == Some(id)
                    && self
                        .tour_selected_translation()
                        .is_some_and(|(current_id, current)| {
                            current_id == id
                                && current.distance(translation) > TOUR_MOVE_EPSILON_METERS
                        })
            }
            // A Terrain mesh entity exists.
            TourStep::Terrain => self.scene.entities.values().any(|entity| {
                matches!(
                    entity.components.get(&ComponentKind::Mesh),
                    Some(Component::Mesh(mesh)) if mesh.primitive == PrimitiveKind::Terrain
                )
            }),
            // Environment equals the Emerald preset (preset-name match helper).
            TourStep::Emerald => vela_scene::artistic_preset("Emerald Horizons")
                .is_some_and(|preset| preset == self.scene.effective_environment()),
            // Play reached Playing/Pausing once, then returned to Editing.
            TourStep::Play => self.tour.play_seen && self.play_mode == PlayMode::Editing,
            // Not dirty.
            TourStep::Save => !self.dirty,
        }
    }

    /// Whether the current step's predicate is true right now.
    pub fn current_tour_step_complete(&self) -> bool {
        self.tour.active && self.tour_step_predicate(self.tour.step)
    }

    /// Per-frame tour advance (UI_SPEC §10.1: checked each frame for
    /// manual predicates, which also covers after every command). While
    /// the current predicate holds, the tour auto-advances — so a step
    /// done before the tour started is skipped, never repeated. The
    /// Play latch updates even while parked on a Back revisit.
    pub fn poll_tour(&mut self) {
        if !self.tour.active {
            return;
        }
        if self.tour.step == TourStep::Play && self.play_mode != PlayMode::Editing {
            self.tour.play_seen = true;
        }
        // The Move snapshot is taken at step entry when a selection
        // exists; if the user selects only after arriving, capture then
        // (the predicate still requires a later movement).
        if self.tour.step == TourStep::Move && self.tour.move_snapshot.is_none() {
            self.tour.move_snapshot = self.tour_selected_translation();
        }
        if self.tour.manual_back {
            return;
        }
        // At most eight advances can happen (Starter..Save); the bound
        // also guards against a predicate loop ever forming.
        for _ in 0..TourStep::ALL.len() {
            if !self.tour.active || !self.tour_step_predicate(self.tour.step) {
                return;
            }
            match self.tour.step.next() {
                Some(next) => {
                    self.tour.step = next;
                    self.capture_tour_step_snapshot();
                    if next == TourStep::Play && self.play_mode != PlayMode::Editing {
                        self.tour.play_seen = true;
                    }
                }
                None => {
                    self.complete_tour();
                    return;
                }
            }
        }
    }

    /// The card's Next button: advances only when the predicate is
    /// already true — Next never advances on its own authority
    /// (UI_SPEC §10.1). Manual Back parking clears here.
    pub fn advance_tour_step(&mut self) -> bool {
        if !self.current_tour_step_complete() {
            return false;
        }
        self.tour.manual_back = false;
        match self.tour.step.next() {
            Some(next) => {
                self.tour.step = next;
                self.capture_tour_step_snapshot();
                self.poll_tour();
                true
            }
            None => {
                self.complete_tour();
                true
            }
        }
    }

    /// The card's Back button: revisit the previous step's instruction
    /// with a fresh snapshot, parked against auto-advance until Next.
    pub fn tour_back(&mut self) -> bool {
        if !self.tour.active {
            return false;
        }
        let Some(previous) = self.tour.step.previous() else {
            return false;
        };
        self.tour.step = previous;
        self.tour.manual_back = true;
        self.capture_tour_step_snapshot();
        true
    }

    /// Finishing the Save step persists completion through the existing
    /// preferences dirty flag (saved by `save_preferences_if_dirty`)
    /// and logs the spec's completion line.
    fn complete_tour(&mut self) {
        self.tour = TourState::default();
        self.preferences.tour_completed = true;
        self.preferences_dirty = true;
        self.log(LogLevel::Info, "Tour complete — press F6 anytime to play");
    }

    /// The editor camera's vertical FOV, normalised for projection: a
    /// non-finite stored value (only reachable by writing the field
    /// directly) falls back to the default instead of breaking the
    /// projection math.
    pub fn camera_fov_degrees(&self) -> f32 {
        if self.camera_vertical_fov_degrees.is_finite() {
            self.camera_vertical_fov_degrees
                .clamp(CAMERA_FOV_MIN_DEGREES, CAMERA_FOV_MAX_DEGREES)
        } else {
            EDITOR_VERTICAL_FOV_DEGREES
        }
    }

    /// Sets the editor camera's vertical FOV, clamped to the supported
    /// range. Non-finite input is ignored.
    pub fn set_camera_vertical_fov_degrees(&mut self, degrees: f32) {
        if degrees.is_finite() {
            self.camera_vertical_fov_degrees =
                degrees.clamp(CAMERA_FOV_MIN_DEGREES, CAMERA_FOV_MAX_DEGREES);
        }
    }

    /// Applies one Render Lab lens preset (`LENS_PRESETS` focal lengths)
    /// and returns the vertical FOV it set.
    pub fn apply_lens_preset(&mut self, focal_mm: f32) -> f32 {
        let vfov = lens_vertical_fov_degrees(focal_mm);
        self.set_camera_vertical_fov_degrees(vfov);
        self.camera_fov_degrees()
    }

    /// Rebuilds the orbit camera from an explicit position/target pair
    /// (the Render Lab's numeric camera fields). Yaw/pitch/distance are
    /// derived from `position - target` under the same clamps `orbit`
    /// uses interactively, so the numeric editor and the viewport can
    /// never disagree about where the camera is. A degenerate or
    /// non-finite offset keeps the current orbit angles.
    pub fn set_editor_camera_position_target(&mut self, position: Vec3, target: Vec3) {
        if !position.is_finite() || !target.is_finite() {
            return;
        }
        self.camera_target = target;
        let offset = position - target;
        let distance = offset.length();
        if distance < 1e-4 {
            return;
        }
        let pitch = (offset.y / distance)
            .clamp(-1.0, 1.0)
            .asin()
            .clamp(-1.45, 1.45);
        let yaw = offset.z.atan2(offset.x);
        self.camera = EditorCamera::Orbit {
            yaw,
            pitch,
            distance: distance.clamp(0.5, 100.0),
        };
    }

    pub fn editor_camera(&self) -> Camera {
        Camera {
            position: self.camera.position(self.camera_target),
            target: self.camera_target,
            projection: CameraProjection::Perspective {
                vertical_fov_degrees: self.camera_fov_degrees(),
            },
            near: 0.05,
            far: 500.0,
        }
    }

    pub fn begin_viewport_press(&mut self, pointer: egui::Pos2) {
        self.viewport_press_origin = Some(pointer);
        self.viewport_last_pointer = Some(pointer);
        self.viewport_dragging = false;
    }

    pub fn viewport_press_active(&self) -> bool {
        self.viewport_press_origin.is_some()
    }

    pub fn viewport_pointer(&self) -> Option<egui::Pos2> {
        self.viewport_last_pointer
    }

    /// Claims the mouse for camera navigation after a right/middle press inside the viewport.
    pub fn begin_viewport_navigation(&mut self) {
        self.viewport_navigation = true;
    }

    /// Releases the mouse back to the editor once the navigation button is released.
    pub fn end_viewport_navigation(&mut self) {
        self.viewport_navigation = false;
    }

    pub fn viewport_navigation_active(&self) -> bool {
        self.viewport_navigation
    }

    pub fn update_viewport_pointer(&mut self, pointer: egui::Pos2) -> bool {
        let Some(origin) = self.viewport_press_origin else {
            return false;
        };
        if pointer.distance(origin) > VIEWPORT_DRAG_THRESHOLD_PIXELS {
            self.viewport_dragging = true;
        }
        self.viewport_last_pointer = Some(pointer);
        self.viewport_dragging
    }

    pub fn finish_viewport_press(&mut self) -> Option<(egui::Pos2, bool)> {
        let origin = self.viewport_press_origin.take()?;
        let dragging = self.viewport_dragging;
        self.viewport_last_pointer = None;
        self.viewport_dragging = false;
        Some((origin, dragging))
    }

    pub fn set_asset_bounds(&mut self, asset: &str, min: Vec3, max: Vec3) {
        self.asset_bounds.insert(
            asset.to_owned(),
            LocalBounds {
                min: min.min(max),
                max: min.max(max),
            },
        );
    }

    pub fn pick_entity(&mut self, pointer: egui::Pos2, viewport: egui::Rect) -> Option<EntityId> {
        let hit = self.pick_at(pointer, viewport);
        match hit {
            Some(id) => self.select_only(id),
            None => self.clear_selection(),
        }
        hit
    }

    /// Viewport picking with scene-tree style Ctrl/Cmd and Shift modifiers.
    pub fn pick_entity_with_modifiers(
        &mut self,
        pointer: egui::Pos2,
        viewport: egui::Rect,
        additive: bool,
        extend: bool,
    ) -> Option<EntityId> {
        if !additive && !extend {
            return self.pick_entity(pointer, viewport);
        }
        let hit = self.pick_at(pointer, viewport);
        match hit {
            Some(id) if additive => self.toggle_selected(id),
            Some(id) if extend => {
                self.selected_ids.insert(id);
                self.selected = Some(id);
            }
            Some(id) => self.select_only(id),
            None if !additive && !extend => self.clear_selection(),
            None => {}
        }
        hit
    }

    fn pick_at(&mut self, pointer: egui::Pos2, viewport: egui::Rect) -> Option<EntityId> {
        let camera = self.editor_camera();
        let (origin, direction) = pointer_ray(&camera, pointer, viewport)?;
        let mut nearest: Option<(f32, u8, EntityId)> = None;

        // Region terrain is not a mesh entity: it is hit by marching its
        // authored storage, which loads on demand (once per source).
        let terrains: Vec<(EntityId, String)> = self
            .scene
            .entities
            .values()
            .filter_map(|entity| {
                if !entity.visible || entity.locked {
                    return None;
                }
                match entity.components.get(&ComponentKind::Terrain) {
                    Some(Component::Terrain(terrain)) if terrain.visible => {
                        Some((entity.id, terrain.source.clone()))
                    }
                    _ => None,
                }
            })
            .collect();
        for (id, source) in terrains {
            let Some(storage) = self.terrain_storage(&source) else {
                continue;
            };
            let Some(hit) = Self::region_ray_hit(storage, origin, direction) else {
                continue;
            };
            let distance = (hit - origin).length();
            if nearest.is_none_or(|(current, _, _)| distance < current) {
                nearest = Some((distance, 0, id));
            }
        }

        for entity in self.scene.entities.values() {
            if !entity.visible || entity.locked {
                continue;
            }
            let Some(Component::Mesh(mesh)) = entity.components.get(&ComponentKind::Mesh) else {
                continue;
            };
            if !mesh.visible {
                continue;
            }
            let Ok(world) = self.scene.world_transform(entity.id) else {
                continue;
            };

            let asset_bounds = mesh
                .asset
                .as_deref()
                .and_then(|asset| self.asset_bounds.get(asset).copied());
            let bounds = asset_bounds.unwrap_or_else(|| LocalBounds::primitive(mesh.primitive));
            let inverse = world.inverse();
            let local_origin = inverse.transform_point3(origin);
            let local_end = inverse.transform_point3(origin + direction);
            let local_direction = (local_end - local_origin).normalize_or_zero();
            let exact_distance = if asset_bounds.is_none() && mesh.primitive == PrimitiveKind::Plane
            {
                ray_plane(local_origin, local_direction, bounds)
            } else {
                ray_box(local_origin, local_direction, bounds)
            };

            let (distance, rank) = if let Some(distance) = exact_distance {
                let hit = world.transform_point3(local_origin + local_direction * distance);
                ((hit - origin).length(), 0)
            } else if asset_bounds.is_some() || mesh.primitive != PrimitiveKind::Plane {
                let Some(screen_distance) =
                    projected_hull_distance(&world, bounds, &camera, viewport, pointer)
                else {
                    continue;
                };
                if screen_distance > VIEWPORT_PICK_TOLERANCE_PIXELS {
                    continue;
                }
                let center = world.transform_point3((bounds.min + bounds.max) * 0.5);
                let distance = (center - origin).dot(direction);
                if distance <= 0.0 {
                    continue;
                }
                (distance, 1)
            } else {
                continue;
            };

            if nearest.is_none_or(|(current_distance, current_rank, _)| {
                distance < current_distance || (distance == current_distance && rank < current_rank)
            }) {
                nearest = Some((distance, rank, entity.id));
            }
        }

        nearest.map(|(_, _, id)| id)
    }

    pub fn gizmo_origin(&self) -> Option<Vec3> {
        let id = self.selected?;
        self.scene
            .world_transform(id)
            .ok()
            .map(|transform| transform.w_axis.truncate())
    }

    pub fn transform_snapshot_for(&self, id: EntityId) -> Option<TransformSnapshot> {
        let entity = self.scene.entities.get(&id)?;
        let transform = match entity.components.get(&ComponentKind::Transform) {
            Some(Component::Transform(transform)) => *transform,
            _ => Transform::default(),
        };
        let (rx, ry, rz) = transform.rotation.to_euler(EulerRot::XYZ);
        Some(TransformSnapshot {
            translation: translation_array(transform.translation),
            rotation_degrees: [rx.to_degrees(), ry.to_degrees(), rz.to_degrees()],
            scale: scale_array(transform.scale),
        })
    }

    pub fn selected_transform_snapshot(&self) -> Option<TransformSnapshot> {
        self.transform_snapshot_for(self.selected?)
    }

    /// Local-space bounds of the current selection, used by the 3D overlay pass.
    pub fn selection_local_bounds(&self) -> Vec<(EntityId, Vec3, Vec3)> {
        self.selection_ids()
            .into_iter()
            .filter_map(|id| {
                let entity = self.scene.entity(id).ok()?;
                let bounds = match entity.components.get(&ComponentKind::Mesh) {
                    Some(Component::Mesh(mesh)) => mesh
                        .asset
                        .as_deref()
                        .and_then(|asset| self.asset_bounds.get(asset).copied())
                        .unwrap_or_else(|| LocalBounds::primitive(mesh.primitive)),
                    _ => LocalBounds {
                        min: Vec3::splat(-0.25),
                        max: Vec3::splat(0.25),
                    },
                };
                Some((id, bounds.min, bounds.max))
            })
            .collect()
    }

    pub fn selection_transform_snapshots(&self) -> Vec<(EntityId, TransformSnapshot)> {
        self.selection_ids()
            .into_iter()
            .filter_map(|id| {
                self.transform_snapshot_for(id)
                    .map(|snapshot| (id, snapshot))
            })
            .collect()
    }

    /// Creates the visible player and follow camera used while Play mode is active.
    pub fn spawn_play_demo(&mut self) {
        let camera_id = self.scene.entities.values().find_map(|entity| {
            matches!(
                entity.components.get(&ComponentKind::Camera),
                Some(Component::Camera(camera))
                    if camera.controller == CameraControllerMode::FirstPerson
            )
            .then_some(entity.id)
        });
        let Some(camera_id) = camera_id else {
            return;
        };
        let camera_transform = self
            .scene
            .world_transform(camera_id)
            .unwrap_or(Mat4::IDENTITY);
        let (_, _, position) = camera_transform.to_scale_rotation_translation();
        let ground = self.ground_height(position.x, position.z).unwrap_or(0.0);
        let feet = Vec3::new(position.x, ground, position.z);
        // First-person: the camera entity is the player, with no visible body mesh.
        if let Ok(Component::Transform(transform)) = self
            .scene
            .component_mut(camera_id, ComponentKind::Transform)
        {
            transform.translation = feet + Vec3::Y * FIRST_PERSON_EYE_HEIGHT;
        }
        let yaw = 0.0_f32;
        let mut demo = PlayDemo::new(camera_id, yaw);
        demo.character = CharacterState {
            position: feet,
            grounded: true,
            ..CharacterState::default()
        };
        self.play_demo = Some(demo);
        self.dirty = false;
    }

    /// Builds the audio engine for Play mode and registers every
    /// `AudioSource` clip of the scene, mirroring the runtime's cache.
    /// Missing or unreadable clips are logged and skipped, never fatal.
    fn bind_play_audio(&mut self) {
        let engine = vela_audio::AudioEngine::new();
        let mut specs: Vec<PlayVoice> = Vec::new();
        for entity in self.scene.entities.values() {
            if !entity.visible {
                continue;
            }
            let Some(Component::AudioSource(source)) =
                entity.components.get(&ComponentKind::AudioSource)
            else {
                continue;
            };
            let Some(asset) = &source.asset else {
                continue;
            };
            specs.push(PlayVoice {
                entity: entity.id,
                clip: asset.clone(),
                volume: source.volume,
                bus: source.bus.clone(),
                spatial: source.spatial,
                looping: source.looping,
            });
        }
        let mut voices = Vec::new();
        for spec in specs {
            if !engine.has_clip(&spec.clip) {
                let path = match &self.project {
                    Some(project) => project.paths().root().join(&spec.clip),
                    None => PathBuf::from(&spec.clip),
                };
                match std::fs::read(&path) {
                    Ok(bytes) => match vela_audio::decode_wav(&bytes) {
                        Ok(decoded) => engine.register_clip(&spec.clip, decoded),
                        Err(error) => {
                            log::warn!("audio clip '{}' could not be decoded: {error}", spec.clip);
                            continue;
                        }
                    },
                    Err(error) => {
                        log::warn!("audio clip '{}' could not be read: {error}", spec.clip);
                        continue;
                    }
                }
            }
            voices.push(spec);
        }
        self.audio = Some(engine);
        self.play_audio_voices = voices;
    }

    /// Loads the project's scripts and binds them for Play mode, following
    /// the runtime's rules: every `.lua` file in `scripts/` gets its own
    /// state, a file that does not compile is a warning, and an entity
    /// whose script is missing is reported once here instead of failing
    /// every frame. `on_start` runs now, with the audio engine already up
    /// so a start-up sound can play.
    fn bind_play_scripts(&mut self) {
        let mut scripts = vela_scripting::SceneScripts::new();
        if let Some(project) = &self.project {
            let scripts_dir = project.paths().root().join("scripts");
            if let Ok(entries) = std::fs::read_dir(&scripts_dir) {
                let mut paths: Vec<PathBuf> = entries
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| {
                        path.extension()
                            .is_some_and(|extension| extension.eq_ignore_ascii_case("lua"))
                    })
                    .collect();
                paths.sort();
                for path in paths {
                    let Some(name) = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                    else {
                        continue;
                    };
                    match std::fs::read_to_string(&path) {
                        Ok(source) => {
                            if let Err(error) = scripts.add_script(name.clone(), &source) {
                                self.log(
                                    LogLevel::Warning,
                                    format!("script {name} could not be loaded: {error}"),
                                );
                            }
                        }
                        Err(error) => {
                            self.log(
                                LogLevel::Warning,
                                format!("script {name} could not be read: {error}"),
                            );
                        }
                    }
                }
            }
        }
        let report = scripts.bind(&self.scene);
        for (entity, path) in &report.missing {
            self.log(
                LogLevel::Warning,
                format!("the script {path} of entity {entity} does not exist"),
            );
        }
        // The last run's saved values are visible to `vela.load`.
        if let Some(path) = self.game_save_path() {
            scripts.set_save_data(vela_core::read_save(&path));
        }
        self.play_elapsed = 0.0;
        let events = scripts.start(&mut self.scene);
        self.play_scripts = Some(scripts);
        self.handle_play_script_events(events);
    }

    /// The save file of the open project, when one is open: the chosen slot,
    /// or the default save.
    fn game_save_path(&self) -> Option<PathBuf> {
        self.play_save_path.clone().or_else(|| {
            self.project
                .as_ref()
                .map(|project| project.paths().cache_dir().join("save.json"))
        })
    }

    /// Advances every skeletal animation of the scene in Play mode.
    ///
    /// Playback is presentation, not an edit: the scene is not marked dirty
    /// and no checkpoint is taken.
    pub fn step_play_skeletal_animations(&mut self, delta: f32) {
        if self.play_mode != PlayMode::Playing {
            return;
        }
        let ids: Vec<EntityId> = self
            .scene
            .entities
            .values()
            .filter(|entity| {
                entity
                    .components
                    .contains_key(&ComponentKind::SkeletalAnimation)
            })
            .map(|entity| entity.id)
            .collect();
        for id in ids {
            // Root motion: the entity moves by the pending motion (the pose
            // was compensated for it), in its own space so a turned character
            // walks where it faces - exactly like the runtime.
            let mut motion = Vec3::ZERO;
            let mut events: Vec<String> = Vec::new();
            if let Ok(Component::SkeletalAnimation(animation)) = self
                .scene
                .component_mut(id, ComponentKind::SkeletalAnimation)
            {
                animation.advance(delta);
                events = std::mem::take(&mut animation.pending_events);
                motion = std::mem::take(&mut animation.root_motion);
            }
            for event in events {
                self.log(
                    LogLevel::Info,
                    format!("animation event '{event}' on entity {id}"),
                );
            }
            if motion != Vec3::ZERO
                && let Ok(world) = self.scene.world_transform(id)
            {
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
        }
    }

    /// Runs one frame of Play-mode scripts with the given input actions.
    /// Called from the app's play preview with the same key state that
    /// drives the demo character.
    pub fn step_play_scripts(
        &mut self,
        delta: f32,
        inputs: &std::collections::BTreeMap<String, f32>,
    ) {
        if self.play_mode != PlayMode::Playing {
            return;
        }
        self.play_elapsed += delta.max(0.0);
        let camera_position = self.editor_camera().position.to_array();
        let Some(scripts) = self.play_scripts.as_mut() else {
            return;
        };
        let events = scripts.update(
            &mut self.scene,
            delta,
            self.play_elapsed,
            inputs,
            Some(camera_position),
        );
        self.handle_play_script_events(events);
    }

    fn handle_play_script_events(&mut self, events: Vec<vela_scripting::ScriptEvent>) {
        use vela_scripting::ScriptEvent;
        for event in events {
            match event {
                ScriptEvent::Log(message) => {
                    self.log(LogLevel::Info, format!("script: {message}"));
                }
                ScriptEvent::Diagnostic {
                    entity,
                    script,
                    diagnostic,
                } => {
                    self.log(
                        LogLevel::Warning,
                        format!(
                            "the script {script} of entity {entity} failed on line {}: {}",
                            diagnostic.line, diagnostic.message
                        ),
                    );
                }
                ScriptEvent::PlaySound {
                    entity,
                    clip,
                    volume,
                    spatial,
                    position: captured_position,
                } => {
                    let position = if spatial { captured_position } else { [0.0; 3] };
                    let camera = self.editor_camera();
                    let listener = vela_audio::Listener {
                        position: camera.position.to_array(),
                        forward: (camera.target - camera.position).to_array(),
                    };
                    let played = self.audio.as_ref().is_some_and(|engine| {
                        engine.play_sound(&clip, volume, spatial, position, &listener)
                    });
                    if !played {
                        self.log(
                            LogLevel::Warning,
                            format!("the script of {entity} asked for unknown audio clip '{clip}'"),
                        );
                    }
                }
                ScriptEvent::SaveValue { .. } | ScriptEvent::EraseValue { .. } => {
                    // The script set already applied the write; persist it.
                    if let (Some(path), Some(scripts)) =
                        (self.game_save_path(), self.play_scripts.as_ref())
                        && let Err(error) = vela_core::write_save(&path, scripts.save_data())
                    {
                        self.log(
                            LogLevel::Warning,
                            format!("the game save could not be written: {error}"),
                        );
                    }
                }
                ScriptEvent::LoadScene { path } => {
                    self.log(
                        LogLevel::Warning,
                        format!(
                            "the script asked for scene '{path}': scene changes run in the \
                             standalone runtime, not in the editor preview"
                        ),
                    );
                }
                ScriptEvent::SelectSaveSlot { slot } => {
                    if let Some(path) = self.project.as_ref().map(|project| {
                        vela_core::save::save_slot_path(&project.paths().cache_dir(), &slot)
                    }) {
                        let data = vela_core::read_save(&path);
                        if let Some(scripts) = self.play_scripts.as_mut() {
                            scripts.set_save_data(data);
                        }
                        self.play_save_path = Some(path);
                        self.log(LogLevel::Info, format!("save slot switched to '{slot}'"));
                    }
                }
                ScriptEvent::SetPaused { paused } => self.play_paused = paused,
                ScriptEvent::SetCursorVisible { visible } => {
                    self.play_cursor_request = Some(visible);
                }
                ScriptEvent::SpawnPrefab { path, position } => {
                    match self.spawn_play_prefab(&path, position) {
                        Ok(root) => self.log(
                            LogLevel::Info,
                            format!("spawned prefab '{path}' as entity {root}"),
                        ),
                        Err(error) => self.log(
                            LogLevel::Warning,
                            format!("prefab '{path}' was not spawned: {error}"),
                        ),
                    }
                }
                ScriptEvent::StartRagdoll { entity } => {
                    self.log(
                        LogLevel::Warning,
                        format!(
                            "the script of {entity} asked for a ragdoll: run it in the \
                             standalone runtime, not the editor preview"
                        ),
                    );
                }
            }
        }
    }

    /// Instantiates a prefab scene from the project into the Play scene.
    fn spawn_play_prefab(&mut self, path: &str, position: [f32; 3]) -> Result<u64> {
        let project = self.project.as_ref().context("no project is open")?;
        let resolved = project
            .paths()
            .resolve_existing(path)
            .context("the prefab path is outside the project")?;
        let prefab = Scene::load(resolved).context("the prefab could not be loaded")?;
        let root =
            vela_scene::append_prefab(&mut self.scene, &prefab, None, Vec3::from_array(position))
                .context("the prefab has no root entity")?;
        Ok(root.raw())
    }

    /// Collects the scene's particle emitters for Play mode.
    fn bind_play_particles(&mut self) {
        self.play_particle_world.clear();
        self.play_particle_emitters.clear();
        for entity in self.scene.entities.values() {
            if !entity.visible {
                continue;
            }
            if let Some(Component::Particles(particles)) =
                entity.components.get(&ComponentKind::Particles)
            {
                self.play_particle_emitters
                    .push((entity.id, particles.spec()));
            }
        }
    }

    fn step_play_particles(&mut self, delta: f32) {
        if self.play_particle_emitters.is_empty() {
            return;
        }
        let emitters = self.play_particle_emitters.clone();
        for (entity, spec) in &emitters {
            let origin = self
                .scene
                .world_transform(*entity)
                .map(|model| model.w_axis.truncate().to_array())
                .unwrap_or_default();
            self.play_particle_world
                .system_mut(entity.raw(), entity.raw())
                .update(spec, origin, delta);
        }
    }

    /// The live particles as render instances, for the preview viewport.
    pub fn particle_render_instances(&self) -> Vec<vela_renderer::RenderInstance> {
        let mut instances = Vec::new();
        for (entity, spec) in &self.play_particle_emitters {
            let Some(system) = self.play_particle_world.get(entity.raw()) else {
                continue;
            };
            for particle in system.particles() {
                let fade = (1.0 - particle.age / particle.life.max(0.001)).clamp(0.0, 1.0);
                let scale = (particle.size * (0.4 + 0.6 * fade)).max(0.001);
                instances.push(vela_renderer::RenderInstance {
                    primitive: PrimitiveKind::Cube,
                    model: Mat4::from_scale_rotation_translation(
                        Vec3::splat(scale),
                        Quat::IDENTITY,
                        Vec3::from_array(particle.position),
                    ),
                    base_color: [0.02, 0.02, 0.02, 1.0],
                    emissive_factor: [
                        spec.color[0] * fade,
                        spec.color[1] * fade,
                        spec.color[2] * fade,
                    ],
                    emissive_color: [0.0; 3],
                    cast_shadow: false,
                    ..vela_renderer::RenderInstance::default()
                });
            }
        }
        instances
    }

    /// Pushes this frame's Play-mode voices to the audio engine, with the
    /// play camera as the listener — the same sync the runtime performs.
    fn sync_play_audio(&self) {
        let Some(engine) = &self.audio else {
            return;
        };
        engine.tick();
        if self.play_audio_voices.is_empty() {
            return;
        }
        let camera = self.editor_camera();
        let listener = vela_audio::Listener {
            position: camera.position.to_array(),
            forward: (camera.target - camera.position).to_array(),
        };
        let descriptions: Vec<vela_audio::VoiceDesc> = self
            .play_audio_voices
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
        engine.sync(&descriptions, &listener);
    }

    /// Advances the physics world of Play mode and writes the moving bodies
    /// back into the scene.
    ///
    /// The world is the same bridge the runtime uses, so a crate falls and
    /// bounces the same way in the editor as in the game. The write-back
    /// marks the entities as changed, so the caches of the editor follow.
    pub fn step_play_physics(&mut self, delta: f32) {
        if self.play_mode != PlayMode::Playing {
            return;
        }
        if let Some(physics) = self.physics.as_mut() {
            physics.step(delta, &mut self.scene);
        }
        self.sync_play_audio();
        self.step_play_particles(delta);
    }

    /// Advances the playable character: input-driven movement, gravity and terrain collision.
    ///
    /// The physics comes from the shared `vela_scene` character controller, so Play mode
    /// and the standalone runtime move the player identically.
    pub fn step_play_demo(
        &mut self,
        delta: f32,
        forward_input: f32,
        right_input: f32,
        sprint: bool,
        jump: bool,
        look_delta: Vec3,
    ) {
        let Some(mut demo) = self.play_demo.clone() else {
            return;
        };
        demo.yaw += look_delta.x;
        demo.pitch = (demo.pitch + look_delta.y).clamp(-1.45, 1.45);

        // The requested direction is expressed in the character's local frame: forward is
        // -Z and right is +X, matching the runtime's camera-relative input.
        let move_dir = Vec3::new(0.0, 0.0, -forward_input) + Vec3::new(right_input, 0.0, 0.0);

        let (water_surface, water_depth) =
            self.water_at(demo.character.position.x, demo.character.position.z);
        let ground = |x: f32, z: f32| self.ground_height(x, z);
        step_character(
            &mut demo.character,
            &CharacterTuning::default(),
            delta,
            CharacterInput {
                move_direction: move_dir,
                yaw: -demo.yaw,
                jump_pressed: jump,
                sprint,
                water_surface,
                water_depth,
            },
            &ground,
        );
        demo.grounded = demo.character.grounded;

        // First-person camera is the player: no follow offset, no visible body.
        let eye = eye_position(&demo.character);
        let rotation = Quat::from_rotation_y(-demo.yaw) * Quat::from_rotation_x(demo.pitch);
        if let Ok(Component::Transform(transform)) = self
            .scene
            .component_mut(demo.camera, ComponentKind::Transform)
        {
            transform.translation = eye;
            transform.rotation = rotation;
        }
        self.play_demo = Some(demo);
    }

    /// The water surface and depth at a world position, if the position is in a water body.
    ///
    /// The water bodies are cached and only rebuilt when the scene changes, because the
    /// forest scene holds more than a hundred thousand entities.
    pub fn water_at(&mut self, x: f32, z: f32) -> (Option<f32>, f32) {
        let key = (self.scene.entities.len(), self.scene.next_entity_id);
        if self.water_volumes_key != key {
            self.water_volumes = self
                .scene
                .entities
                .values()
                .filter_map(
                    |entity| match entity.components.get(&ComponentKind::WaterVolume) {
                        Some(Component::WaterVolume(volume)) => Some(*volume),
                        _ => None,
                    },
                )
                .collect();
            self.water_volumes_key = key;
        }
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

    /// Loads the original Unity 16-bit heightmap from the project for play collision.
    pub fn load_terrain_heightmap(&mut self) {
        self.terrain_heights = None;
        let Some(project) = self.project.as_ref() else {
            return;
        };
        let path = project.paths().root().join("assets/terrain_height.png");
        let Ok(decoded) = image::open(path) else {
            return;
        };
        let image = decoded.to_luma16();
        let (width, height) = image.dimensions();
        self.terrain_heights = Some((width as usize, height as usize, image.as_raw().clone()));
    }

    /// Ground height in world space for Play mode: the highest authored
    /// region terrain under the point wins, then the imported legacy
    /// heightmap. `None` when neither covers it.
    pub fn ground_height(&self, x: f32, z: f32) -> Option<f32> {
        let mut best: Option<f32> = None;
        for storage in self.terrain_storages.values() {
            if storage.covers(x, z) {
                let height = storage.world_height_at(x, z);
                best = Some(best.map_or(height, |current: f32| current.max(height)));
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
        Some((samples[sz * width + sx] as f32 - 819.0) / 65535.0 * 600.0)
    }

    fn transform_from_snapshot(snapshot: TransformSnapshot) -> Transform {
        Transform {
            translation: Vec3::from_array(snapshot.translation),
            rotation: Quat::from_euler(
                EulerRot::XYZ,
                snapshot.rotation_degrees[0].to_radians(),
                snapshot.rotation_degrees[1].to_radians(),
                snapshot.rotation_degrees[2].to_radians(),
            ),
            scale: Vec3::from_array(snapshot.scale),
        }
    }

    pub fn apply_gizmo_drag(&mut self, drag: GizmoDrag, axis_delta: f32, rotation_delta: f32) {
        // Snapping rounds the gesture to the grid (metres) and the angle step
        // (degrees) before it is applied. Scale keeps its raw delta.
        let (axis_delta, rotation_delta) = if self.transform_snap {
            (
                (axis_delta / self.snap_translation_m).round() * self.snap_translation_m,
                (rotation_delta.to_degrees() / self.snap_rotation_degrees).round()
                    * self.snap_rotation_degrees
                    * std::f32::consts::PI
                    / 180.0,
            )
        } else {
            (axis_delta, rotation_delta)
        };
        let mut primary = drag.start_transform;
        match drag.tool {
            TransformTool::Translate => {
                primary.translation[drag.axis.index()] += axis_delta;
            }
            TransformTool::Scale => {
                let index = drag.axis.index();
                primary.scale[index] = (primary.scale[index] + axis_delta).max(0.01);
            }
            TransformTool::Rotate => {
                primary.rotation_degrees[drag.axis.index()] += rotation_delta.to_degrees();
            }
            // Sculpting never starts a gizmo drag (the viewport handles it
            // first); keep the match exhaustive without inventing motion.
            TransformTool::Sculpt => {}
        }
        let delta = Self::transform_from_snapshot(primary).local_matrix()
            * Self::transform_from_snapshot(drag.start_transform)
                .local_matrix()
                .inverse();
        let Some(primary_id) = self.selected else {
            return;
        };
        let starts = if drag.start_transforms.is_empty() {
            vec![(primary_id, drag.start_transform)]
        } else {
            drag.start_transforms
        };
        for (id, start) in starts {
            let matrix = delta * Self::transform_from_snapshot(start).local_matrix();
            let (scale, rotation, translation) = matrix.to_scale_rotation_translation();
            let (rx, ry, rz) = rotation.to_euler(EulerRot::XYZ);
            self.set_transform_for(
                id,
                TransformSnapshot {
                    translation: translation_array(translation),
                    rotation_degrees: [rx.to_degrees(), ry.to_degrees(), rz.to_degrees()],
                    scale: scale_array(scale),
                },
            );
        }
        self.dirty = true;
    }

    fn set_transform_for(&mut self, id: EntityId, snapshot: TransformSnapshot) {
        if self.scene.entity(id).is_ok_and(|entity| entity.locked) {
            return;
        }
        let transform = Self::transform_from_snapshot(snapshot);
        if let Ok(Component::Transform(current)) =
            self.scene.component_mut(id, ComponentKind::Transform)
        {
            *current = transform;
        }
    }

    pub fn open_project(&mut self, path: &Path) -> Result<()> {
        let project = Project::open(path).context("project could not be opened")?;
        let scene_path = project
            .paths()
            .resolve_existing(&project.manifest().main_scene)
            .context("main scene is missing")?;
        let scene = Scene::load(scene_path).context("main scene could not be loaded")?;
        self.graphics.project_backend = project.manifest().render.backend.as_str().to_owned();
        self.current_scene_path = Some(
            project
                .manifest()
                .main_scene
                .to_string_lossy()
                .replace('\\', "/"),
        );
        self.project = Some(project);
        // The content folder is what a creator wants first.
        self.expanded_asset_dirs.insert("assets".to_owned());
        self.set_scene(scene);
        self.load_terrain_heightmap();
        self.clear_selection();
        self.restore_outliner_expansion();
        // The debug-only CUBES_SELECT preselection must survive loading the startup project.
        if let Some(id) = std::env::var("CUBES_SELECT")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .map(EntityId)
            && self.scene.entity(id).is_ok()
        {
            self.selected = Some(id);
            self.selected_ids.insert(id);
        }
        self.dirty = false;
        self.clear_history();
        self.terrain_storages.clear();
        self.terrain_revisions.clear();
        // The file watch belongs to the opened project.
        self.file_watch.clear();
        self.last_file_poll = Instant::now();
        // Thumbnail textures belong to the previous project's files.
        self.asset_thumbnails.clear();
        self.asset_thumbnail_cache = crate::design::ThumbnailCache::new(
            ASSET_THUMBNAIL_CACHE_ENTRIES,
            ASSET_THUMBNAIL_CACHE_BYTES,
        );
        self.asset_selection.clear();
        self.asset_selection_anchor = None;
        self.asset_grid_dir.clear();
        self.asset_scan_error = None;
        self.asset_bounds.clear();
        self.viewport_press_origin = None;
        self.viewport_last_pointer = None;
        self.viewport_dragging = false;
        self.environment_edit_active = false;
        self.environment_edit_checkpointed = false;
        self.remember_project(path);
        self.log(LogLevel::Info, "Project opened");
        if let Err(error) = self.refresh_asset_database() {
            self.log(
                LogLevel::Warning,
                format!("Project files could not be scanned: {error}"),
            );
        }
        Ok(())
    }

    pub fn create_project(&mut self, path: &Path, name: &str) -> Result<()> {
        let project = Project::create(path, name).context("project creation failed")?;
        let scene_path = project
            .paths()
            .resolve_for_write(&project.manifest().main_scene)
            .context("main scene path is outside the project")?;
        Scene::starter_scene().save(&scene_path)?;
        self.graphics.project_backend = project.manifest().render.backend.as_str().to_owned();
        self.current_scene_path = Some(
            project
                .manifest()
                .main_scene
                .to_string_lossy()
                .replace('\\', "/"),
        );
        self.project = Some(project);
        // The content folder is what a creator wants first.
        self.expanded_asset_dirs.insert("assets".to_owned());
        self.set_scene(Scene::starter_scene());
        self.clear_selection();
        self.restore_outliner_expansion();
        self.dirty = false;
        self.modal = EditorModal::None;
        self.clear_history();
        self.terrain_storages.clear();
        self.terrain_revisions.clear();
        // The file watch belongs to the opened project.
        self.file_watch.clear();
        self.last_file_poll = Instant::now();
        // Thumbnail textures belong to the previous project's files.
        self.asset_thumbnails.clear();
        self.asset_thumbnail_cache = crate::design::ThumbnailCache::new(
            ASSET_THUMBNAIL_CACHE_ENTRIES,
            ASSET_THUMBNAIL_CACHE_BYTES,
        );
        self.asset_selection.clear();
        self.asset_selection_anchor = None;
        self.asset_grid_dir.clear();
        self.asset_scan_error = None;
        self.asset_bounds.clear();
        self.viewport_press_origin = None;
        self.viewport_last_pointer = None;
        self.viewport_dragging = false;
        self.environment_edit_active = false;
        self.environment_edit_checkpointed = false;
        self.remember_project(path);
        self.log(LogLevel::Info, format!("Created project '{name}'"));
        if let Err(error) = self.refresh_asset_database() {
            self.log(
                LogLevel::Warning,
                format!("Project files could not be scanned: {error}"),
            );
        }
        Ok(())
    }

    /// Saves the project's render settings (the Game Settings panel) with
    /// the same validate-and-rollback rule as the Settings window. Returns
    /// whether the manifest now holds them.
    pub fn apply_render_settings(&mut self, mut render: RenderSettings) -> bool {
        render.validate();
        let Some(project) = self.project.as_mut() else {
            self.log(LogLevel::Warning, "Project settings need an open project");
            return false;
        };
        if project.manifest().render == render {
            return true;
        }
        let original = project.manifest().render.clone();
        project.manifest_mut().render = render;
        if let Err(error) = project.save_manifest() {
            project.manifest_mut().render = original;
            self.log(
                LogLevel::Error,
                format!("Project settings could not be saved: {error:#}"),
            );
            return false;
        }
        self.graphics.project_backend = project.manifest().render.backend.as_str().to_owned();
        self.log(
            LogLevel::Info,
            "Project settings saved; restart to apply graphics changes",
        );
        true
    }

    /// Moves the history to a step: back by undoing, forward by redoing.
    /// Step 0 is the oldest state, undo_stack.len() the current one.
    pub fn go_to_history_step(&mut self, step: usize) {
        while self.undo_stack.len() > step && self.undo() {}
        while self.undo_stack.len() < step && self.redo() {}
    }

    pub fn save_scene(&mut self) -> Result<()> {
        if self.play_backup.is_some() {
            self.log(
                LogLevel::Warning,
                "Save skipped: stop play mode before saving",
            );
            return Ok(());
        }
        let Some(project) = &self.project else {
            self.log(LogLevel::Warning, "Save skipped: no project is open");
            return Ok(());
        };
        // The scene being edited, not always the startup one: an opened
        // scene file must save back to itself.
        let relative = self.current_scene_path.clone().unwrap_or_else(|| {
            project
                .manifest()
                .main_scene
                .to_string_lossy()
                .replace('\\', "/")
        });
        let path = project
            .paths()
            .resolve_for_write(&relative)
            .context("scene path is outside the project")?;
        self.scene.save(&path)?;
        self.dirty = false;
        self.log(LogLevel::Info, format!("Scene saved to '{relative}'"));
        Ok(())
    }

    /// Returns the environment shown by the viewport without converting legacy scenes.
    pub fn environment_snapshot(&self) -> WorldEnvironment {
        self.scene.effective_environment()
    }

    /// Whether the scene has an explicit environment or is using the legacy camera fallback.
    pub fn uses_legacy_environment(&self) -> bool {
        self.scene.environment.is_none()
    }

    /// Commits a discrete environment edit as one undoable operation.
    pub fn set_environment(&mut self, environment: WorldEnvironment) {
        self.update_environment(environment);
        self.end_environment_edit();
    }

    /// Starts a continuous environment edit. The first changed value creates one undo checkpoint.
    pub fn begin_environment_edit(&mut self) {
        if !self.environment_edit_active {
            self.environment_edit_active = true;
            self.environment_edit_checkpointed = false;
        }
    }

    /// Updates the environment, coalescing a continuous edit into one undo operation.
    pub fn update_environment(&mut self, environment: WorldEnvironment) {
        if self.scene.environment == Some(environment) {
            return;
        }
        if self.environment_edit_active {
            if !self.environment_edit_checkpointed {
                self.checkpoint();
                self.environment_edit_checkpointed = true;
            }
        } else {
            self.checkpoint();
        }
        self.scene.environment = Some(environment);
        self.dirty = true;
    }

    /// Ends a continuous environment edit so the next change starts a new undo operation.
    pub fn end_environment_edit(&mut self) {
        self.environment_edit_active = false;
        self.environment_edit_checkpointed = false;
    }

    pub fn add_entity(&mut self, kind: NewEntityKind) -> EntityId {
        self.checkpoint();
        let id = match kind {
            NewEntityKind::Empty => self.scene.create_entity("Empty"),
            NewEntityKind::Cube => self.scene.create_entity("Cube"),
            NewEntityKind::Plane => self.scene.create_entity("Plane"),
            NewEntityKind::Camera => self.scene.create_entity("Camera"),
            NewEntityKind::Light => self.scene.create_entity("Light"),
            NewEntityKind::Terrain => self.scene.create_entity("Terrain Island"),
        };
        match kind {
            NewEntityKind::Cube => {
                let _ = self.scene.add_component(
                    id,
                    Component::Mesh(MeshComponent {
                        primitive: PrimitiveKind::Cube,
                        ..MeshComponent::default()
                    }),
                );
                let _ = self
                    .scene
                    .add_component(id, Component::Material(MaterialComponent::default()));
            }
            NewEntityKind::Plane => {
                let _ = self.scene.add_component(
                    id,
                    Component::Mesh(MeshComponent {
                        primitive: PrimitiveKind::Plane,
                        ..MeshComponent::default()
                    }),
                );
                let _ = self
                    .scene
                    .add_component(id, Component::Material(MaterialComponent::default()));
            }
            NewEntityKind::Camera => {
                let _ = self
                    .scene
                    .add_component(id, Component::Camera(CameraComponent::default()));
            }
            NewEntityKind::Light => {
                let _ = self
                    .scene
                    .add_component(id, Component::Light(LightComponent::default()));
            }
            NewEntityKind::Terrain => {
                let _ = self.scene.add_component(
                    id,
                    Component::Mesh(MeshComponent {
                        primitive: PrimitiveKind::Terrain,
                        ..MeshComponent::default()
                    }),
                );
                // A fresh island reads at landscape scale, not as a 2 m
                // decal: the primitive is a unit sheet, so spawn it 40 m
                // across and let the inspector restyle it from there.
                let _ = self.scene.add_component(
                    id,
                    Component::Transform(Transform {
                        scale: Vec3::splat(40.0),
                        ..Default::default()
                    }),
                );
                let _ = self.scene.add_component(
                    id,
                    Component::Material(MaterialComponent {
                        base_color: [0.34, 0.54, 0.28, 1.0],
                        roughness: 1.0,
                        ..MaterialComponent::default()
                    }),
                );
            }
            NewEntityKind::Empty => {}
        }
        self.select_only(id);
        self.dirty = true;
        self.log(LogLevel::Info, format!("Created entity {id}"));
        id
    }

    /// Scatters deterministic rocks over the selected terrain.
    ///
    /// Placement is a seeded splitmix stream, so the same seed on the same
    /// terrain puts every rock in the same place; heights come from the
    /// same generator the mesh was built from, so rocks sit on the visible
    /// surface instead of guessing. One checkpoint covers the whole batch,
    /// so a single undo removes every rock. Returns the rocks created, or
    /// zero when the selection is not a terrain.
    pub fn scatter_rocks_on_selected_terrain(&mut self, count: u32, seed: u64) -> usize {
        let Some(id) = self.selected else {
            return 0;
        };
        let Ok(entity) = self.scene.entity(id) else {
            return 0;
        };
        let Some(Component::Mesh(mesh)) = entity.components.get(&ComponentKind::Mesh) else {
            return 0;
        };
        if mesh.primitive != PrimitiveKind::Terrain {
            return 0;
        }
        let params = mesh.terrain_params();
        // Cloned before the checkpoint: the scatter must sit on the sculpted
        // surface, and the checkpoint needs the scene mutably.
        let terrain_deltas = mesh.terrain_deltas.clone();
        let Ok(world) = self.scene.world_transform(id) else {
            return 0;
        };
        let center = world.w_axis.truncate();
        let scale_x = world.x_axis.length().max(0.001);
        let scale_y = world.y_axis.length();
        let count = count.clamp(1, 2000);
        self.checkpoint();
        // Placement itself lives in vela-scene, shared with the MCP tool:
        // one deterministic definition of where scattered things land.
        let placements = vela_scene::scatter_placements(
            &params,
            center.to_array(),
            scale_x,
            scale_y,
            count,
            seed,
            &terrain_deltas,
        );
        let mut created = 0_usize;
        for placement in placements {
            let rock = self.scene.create_entity("Rock");
            let _ = self.scene.add_component(
                rock,
                Component::Mesh(MeshComponent {
                    primitive: PrimitiveKind::Sphere,
                    ..MeshComponent::default()
                }),
            );
            let _ = self.scene.add_component(
                rock,
                Component::Transform(Transform {
                    translation: Vec3::from_array(placement.position),
                    rotation: Quat::from_rotation_y(placement.yaw),
                    scale: Vec3::new(placement.scale, placement.scale * 0.7, placement.scale),
                }),
            );
            let _ = self.scene.add_component(
                rock,
                Component::Material(MaterialComponent {
                    base_color: [
                        placement.shade,
                        placement.shade * 1.02,
                        placement.shade * 0.96,
                        1.0,
                    ],
                    roughness: 1.0,
                    ..MaterialComponent::default()
                }),
            );
            created += 1;
        }
        self.dirty = true;
        self.log(
            LogLevel::Info,
            format!("Scattered {created} rocks on terrain {id} (seed {seed})"),
        );
        created
    }

    /// The `vela://` source of the selected entity's `Terrain` component.
    fn selected_region_terrain_source(&self) -> Option<String> {
        let id = self.selected?;
        match self
            .scene
            .entity(id)
            .ok()?
            .components
            .get(&ComponentKind::Terrain)
        {
            Some(Component::Terrain(terrain)) => Some(terrain.source.clone()),
            _ => None,
        }
    }

    /// Loads (once) the region storage of a source into the editor cache and
    /// returns it. `None` without a project or when the source cannot load.
    pub fn terrain_storage(&mut self, source: &str) -> Option<&vela_scene::TerrainStorage> {
        if !self.terrain_storages.contains_key(source) {
            let project = self.project.as_ref()?;
            let component = vela_scene::TerrainComponent {
                source: source.to_owned(),
                ..vela_scene::TerrainComponent::default()
            };
            let storage = component.load_storage(project.paths()).ok()?;
            self.terrain_storages.insert(source.to_owned(), storage);
            self.terrain_revisions.entry(source.to_owned()).or_insert(1);
        }
        self.terrain_storages.get(source)
    }

    /// The content revision of a terrain source; it changes with every edit,
    /// so the viewport streamer knows when to rebuild its chunk meshes.
    pub fn terrain_revision(&self, source: &str) -> u64 {
        self.terrain_revisions.get(source).copied().unwrap_or(1)
    }

    fn bump_terrain_revision(&mut self, source: &str) {
        let revision = self.terrain_revisions.entry(source.to_owned()).or_insert(1);
        *revision += 1;
    }

    /// Loads every visible region terrain of the scene into the cache
    /// (Play mode needs them all for ground collision, not just the
    /// selected one).
    fn load_region_terrains(&mut self) {
        let sources: Vec<String> = self
            .scene
            .entities
            .values()
            .filter_map(
                |entity| match entity.components.get(&ComponentKind::Terrain) {
                    Some(Component::Terrain(terrain)) if terrain.visible => {
                        Some(terrain.source.clone())
                    }
                    _ => None,
                },
            )
            .collect();
        for source in sources {
            let _ = self.terrain_storage(&source);
        }
    }

    /// Writes the cached regions of a source back to its project files.
    fn persist_terrain(&mut self, source: &str) -> bool {
        let result = match (self.terrain_storages.get(source), self.project.as_ref()) {
            (Some(storage), Some(project)) => Some(
                vela_scene::TerrainComponent {
                    source: source.to_owned(),
                    ..vela_scene::TerrainComponent::default()
                }
                .save_storage(project.paths(), storage),
            ),
            _ => None,
        };
        match result {
            Some(Ok(regions)) => {
                self.log(
                    LogLevel::Info,
                    format!("Terrain {source} saved ({regions} regions)"),
                );
                true
            }
            Some(Err(error)) => {
                self.log(
                    LogLevel::Error,
                    format!("Terrain {source} could not be saved: {error}"),
                );
                false
            }
            None => false,
        }
    }

    /// Applies one recorded terrain stroke, forwards (redo) or backwards
    /// (undo), and persists the result.
    fn apply_terrain_stroke(&mut self, stroke: &TerrainStroke, forward: bool) {
        let Some(storage) = self.terrain_storages.get_mut(&stroke.source) else {
            return;
        };
        for &(x, z, before, after) in &stroke.vertices {
            storage.set_vertex(x, z, if forward { after } else { before });
        }
        for &(x, z, before, after) in &stroke.weights {
            storage.set_layer_weight_bytes(x, z, if forward { after } else { before });
        }
        self.bump_terrain_revision(&stroke.source);
        self.persist_terrain(&stroke.source);
    }

    /// Begins a sculpt drag on the selected terrain: checkpoints once so
    /// the whole stroke is one undo step, then applies the first dab.
    pub fn sculpt_begin(
        &mut self,
        pointer: egui::Pos2,
        viewport: egui::Rect,
        amount: f32,
        smooth: bool,
    ) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        // Region terrain has to be loaded before it can be hit.
        if let Some(source) = self.selected_region_terrain_source() {
            let _ = self.terrain_storage(&source);
        }
        let Some(hit) = self.sculpt_hit_at(id, pointer, viewport) else {
            return false;
        };
        if let Some(source) = self.selected_region_terrain_source() {
            self.checkpoint();
            self.sculpt_active = Some(id);
            self.terrain_stroke = Some((source.clone(), vela_scene::TerrainEdit::default()));
            self.apply_region_sculpt(&source, hit, amount, smooth);
            return true;
        }
        self.checkpoint();
        self.sculpt_active = Some(id);
        self.apply_sculpt_at(id, hit, amount, smooth)
    }

    /// Continues the sculpt drag. Returns true while a drag is active,
    /// even when the pointer has left the terrain, so the camera does not
    /// start orbiting mid-stroke.
    pub fn sculpt_drag_to(
        &mut self,
        pointer: egui::Pos2,
        viewport: egui::Rect,
        amount: f32,
        smooth: bool,
    ) -> bool {
        let Some(id) = self.sculpt_active else {
            return false;
        };
        if let Some(hit) = self.sculpt_hit_at(id, pointer, viewport) {
            self.apply_sculpt_at(id, hit, amount, smooth);
        }
        true
    }

    /// Erodes the selected terrain in place (one undo step). Returns false
    /// when the selection is not a terrain.
    /// Scatters simple two-part trees (trunk + canopy) over the selected
    /// terrain, placed by the same seeded placements as the rocks so the
    /// editor, MCP and runtime agree on where vegetation stands. Each tree
    /// is two primitive entities; the whole batch is one undo step.
    /// Returns the number of trees planted.
    pub fn scatter_trees_on_selected_terrain(&mut self, count: u32, seed: u64) -> usize {
        let Some(id) = self.selected else {
            return 0;
        };
        let Ok(entity) = self.scene.entity(id) else {
            return 0;
        };
        let Some(Component::Mesh(mesh)) = entity.components.get(&ComponentKind::Mesh) else {
            return 0;
        };
        if mesh.primitive != PrimitiveKind::Terrain {
            return 0;
        }
        let params = mesh.terrain_params();
        // Cloned before the checkpoint: the scatter must sit on the sculpted
        // surface, and the checkpoint needs the scene mutably.
        let terrain_deltas = mesh.terrain_deltas.clone();
        let Ok(world) = self.scene.world_transform(id) else {
            return 0;
        };
        let center = world.w_axis.truncate();
        let scale_x = world.x_axis.length().max(0.001);
        let scale_y = world.y_axis.length();
        let count = count.clamp(1, 1000);
        self.checkpoint();
        let placements = vela_scene::scatter_placements(
            &params,
            center.to_array(),
            scale_x,
            scale_y,
            count,
            seed,
            &terrain_deltas,
        );
        let mut planted = 0_usize;
        for placement in placements {
            // Placement y includes the rock sink offset (+scale*0.35);
            // undo it to recover ground level.
            let ground_y = placement.position[1] - placement.scale * 0.35;
            let ground = Vec3::new(placement.position[0], ground_y, placement.position[2]);
            let trunk_h = placement.scale * 6.0;
            let trunk = self.scene.create_entity("Tree Trunk");
            let _ = self.scene.add_component(
                trunk,
                Component::Mesh(MeshComponent {
                    primitive: PrimitiveKind::Cylinder,
                    ..MeshComponent::default()
                }),
            );
            let _ = self.scene.add_component(
                trunk,
                Component::Transform(Transform {
                    translation: ground + Vec3::new(0.0, trunk_h * 0.5 - 0.3, 0.0),
                    rotation: Quat::from_rotation_y(placement.yaw),
                    scale: Vec3::new(
                        placement.scale * 0.35,
                        trunk_h * 0.5,
                        placement.scale * 0.35,
                    ),
                }),
            );
            let _ = self.scene.add_component(
                trunk,
                Component::Material(MaterialComponent {
                    base_color: [0.32, 0.22, 0.14, 1.0],
                    roughness: 1.0,
                    ..MaterialComponent::default()
                }),
            );
            let canopy = self.scene.create_entity("Tree Canopy");
            let _ = self.scene.add_component(
                canopy,
                Component::Mesh(MeshComponent {
                    primitive: PrimitiveKind::Sphere,
                    ..MeshComponent::default()
                }),
            );
            let shade = placement.shade;
            let _ = self.scene.add_component(
                canopy,
                Component::Transform(Transform {
                    translation: ground + Vec3::new(0.0, trunk_h * 0.95, 0.0),
                    rotation: Quat::from_rotation_y(placement.yaw),
                    scale: Vec3::new(
                        placement.scale * 2.2,
                        placement.scale * 3.0,
                        placement.scale * 2.2,
                    ),
                }),
            );
            let _ = self.scene.add_component(
                canopy,
                Component::Material(MaterialComponent {
                    base_color: [shade * 0.55, shade * 1.15, shade * 0.5, 1.0],
                    roughness: 1.0,
                    // The canopy is foliage: it sways in the wind and lets
                    // sunlight through (leaf translucency keys off the
                    // sway reaching the shader). The trunk above stays
                    // still — its material keeps the default `sway: false`.
                    sway: true,
                    ..MaterialComponent::default()
                }),
            );
            planted += 1;
        }
        self.dirty = true;
        self.log(
            LogLevel::Info,
            format!("Scattered {planted} trees on terrain {id} (seed {seed})"),
        );
        planted
    }

    pub fn erode_selected_terrain(&mut self) -> bool {
        let Some(id) = self.selected else {
            return false;
        };
        let Ok(entity) = self.scene.entity(id) else {
            return false;
        };
        let Some(Component::Mesh(mesh)) = entity.components.get(&ComponentKind::Mesh) else {
            return false;
        };
        if mesh.primitive != PrimitiveKind::Terrain {
            return false;
        }
        let params = mesh.terrain_params();
        let eroded = vela_scene::erode_deltas(&params, &mesh.terrain_deltas, 6, 0.015);
        self.checkpoint();
        if let Ok(Component::Mesh(mesh)) = self.scene.component_mut(id, ComponentKind::Mesh) {
            mesh.terrain_deltas = eroded;
        } else {
            return false;
        }
        self.dirty = true;
        true
    }

    pub fn sculpt_end(&mut self) {
        self.sculpt_active = None;
        self.finish_terrain_stroke();
    }

    /// Records the region stroke just finished into the current undo entry
    /// and writes the edited regions to disk.
    fn finish_terrain_stroke(&mut self) {
        let Some((source, edit)) = self.terrain_stroke.take() else {
            return;
        };
        if edit.is_empty() {
            return;
        }
        let Some(storage) = self.terrain_storages.get(&source) else {
            return;
        };
        let vertices: Vec<(i64, i64, f32, f32)> = edit
            .before_heights()
            .iter()
            .filter_map(|(&(x, z), &before)| {
                storage
                    .vertex_height(x, z)
                    .map(|after| (x, z, before, after))
            })
            .collect();
        let weights: Vec<(i64, i64, [u8; 4], [u8; 4])> = edit
            .before_layer_weights()
            .iter()
            .filter_map(|(&(x, z), &before)| {
                storage
                    .layer_weight_bytes(x, z)
                    .map(|after| (x, z, before, after))
            })
            .collect();
        if vertices.is_empty() && weights.is_empty() {
            return;
        }
        if let Some(entry) = self.terrain_history.last_mut() {
            entry.push(TerrainStroke {
                source: source.clone(),
                vertices,
                weights,
            });
        }
        self.persist_terrain(&source);
    }

    pub fn sculpt_active(&self) -> bool {
        self.sculpt_active.is_some()
    }

    fn sculpt_hit_at(
        &self,
        terrain_id: vela_core::EntityId,
        pointer: egui::Pos2,
        viewport: egui::Rect,
    ) -> Option<Vec3> {
        let camera = self.editor_camera();
        let (origin, direction) = pointer_ray(&camera, pointer, viewport)?;
        self.sculpt_ray_hit(terrain_id, origin, direction)
    }

    /// Marches a ray against region storage, skipping cells with no
    /// authored ground so the implicit flat zero plane is never hit.
    fn region_ray_hit(
        storage: &vela_scene::TerrainStorage,
        origin: Vec3,
        direction: Vec3,
    ) -> Option<Vec3> {
        let mut distance = 0.0_f32;
        while distance < 4000.0 {
            let step = (distance * 0.02).max(0.1);
            distance += step;
            let point = origin + direction * distance;
            if !storage.covers(point.x, point.z) {
                continue;
            }
            let surface = storage.world_height_at(point.x, point.z);
            if point.y <= surface {
                return Some(Vec3::new(point.x, surface, point.z));
            }
        }
        None
    }

    /// One brush dab on region terrain: raises/lowers or smooths the cached
    /// storage around the point, recording into the stroke in progress.
    /// `amount` is scaled by the terrain's own height scale so the brush
    /// feels the same as on a legacy sheet.
    fn apply_region_sculpt(
        &mut self,
        source: &str,
        world_point: Vec3,
        amount: f32,
        smooth: bool,
    ) -> bool {
        let radius = self.terrain_brush_radius.clamp(1.0, 64.0);
        let strength_scale = self.terrain_brush_strength.clamp(0.1, 4.0);
        let Some((_, edit)) = self.terrain_stroke.as_mut() else {
            return false;
        };
        let Some(storage) = self.terrain_storages.get_mut(source) else {
            return false;
        };
        let changed = if smooth {
            storage.smooth(
                world_point.x,
                world_point.z,
                radius,
                0.5 * strength_scale,
                edit,
            )
        } else if let Some(layer) = self.terrain_paint_layer {
            // Painting adds the brush's share to one layer and renormalises
            // the rest; the amount scales like the height brush.
            let strength = (amount * 60.0 * strength_scale).clamp(0.02, 1.0);
            storage.paint_layer(world_point.x, world_point.z, radius, layer, strength, edit)
        } else {
            let strength = amount * storage.height_scale_m.max(0.001) * strength_scale;
            storage.sculpt(world_point.x, world_point.z, radius, strength, edit)
        };
        if changed > 0 {
            self.bump_terrain_revision(source);
        }
        changed > 0
    }

    /// Marches a ray against the terrain's effective heightfield.
    fn sculpt_ray_hit(
        &self,
        terrain_id: vela_core::EntityId,
        origin: Vec3,
        direction: Vec3,
    ) -> Option<Vec3> {
        let entity = self.scene.entity(terrain_id).ok()?;
        if let Some(Component::Terrain(terrain)) = entity.components.get(&ComponentKind::Terrain)
            && let Some(storage) = self.terrain_storages.get(&terrain.source)
        {
            return Self::region_ray_hit(storage, origin, direction);
        }
        let Component::Mesh(mesh) = entity.components.get(&ComponentKind::Mesh)? else {
            return None;
        };
        if mesh.primitive != PrimitiveKind::Terrain {
            return None;
        }
        let params = mesh.terrain_params();
        let heights = effective_heightfield(&params, &mesh.terrain_deltas);
        let world = self.scene.world_transform(terrain_id).ok()?;
        let center = world.w_axis.truncate();
        let scale_x = world.x_axis.length().max(0.001);
        let scale_y = world.y_axis.length();
        let sample_params = vela_scene::TerrainParams {
            size_m: 2.0 * scale_x,
            ..params
        };
        let mut distance = 0.0_f32;
        while distance < 4000.0 {
            let step = (distance * 0.02).max(0.1);
            distance += step;
            let point = origin + direction * distance;
            let local_x = (point.x - center.x) / scale_x;
            let local_z = (point.z - center.z) / scale_x;
            if local_x.abs() > 1.3 || local_z.abs() > 1.3 {
                continue;
            }
            let height = sample_heightfield(
                &sample_params,
                &heights,
                point.x - center.x,
                point.z - center.z,
            );
            let surface_y = center.y + height * scale_y;
            if point.y <= surface_y {
                return Some(Vec3::new(point.x, surface_y, point.z));
            }
        }
        None
    }

    /// Applies one brush dab at a world point on the given terrain.
    /// `amount` is in local sheet metres (the canonical mountain is 0.42),
    /// so callers scale by the terrain's own proportions, not the screen.
    pub fn apply_sculpt_at(
        &mut self,
        terrain_id: vela_core::EntityId,
        world_point: Vec3,
        amount: f32,
        smooth: bool,
    ) -> bool {
        if let Ok(entity) = self.scene.entity(terrain_id)
            && let Some(Component::Terrain(terrain)) =
                entity.components.get(&ComponentKind::Terrain)
        {
            let source = terrain.source.clone();
            return self.apply_region_sculpt(&source, world_point, amount, smooth);
        }
        let world = match self.scene.world_transform(terrain_id) {
            Ok(world) => world,
            Err(_) => return false,
        };
        let center = world.w_axis.truncate();
        let scale_x = world.x_axis.length().max(0.001);
        let u = ((world_point.x - center.x) / (2.0 * scale_x) + 0.5).clamp(0.0, 1.0);
        let v = ((world_point.z - center.z) / (2.0 * scale_x) + 0.5).clamp(0.0, 1.0);
        let Ok(Component::Mesh(mesh)) = self.scene.component_mut(terrain_id, ComponentKind::Mesh)
        else {
            return false;
        };
        if mesh.primitive != PrimitiveKind::Terrain {
            return false;
        }
        let params = mesh.terrain_params();
        let expected = params.sample_count();
        if mesh.terrain_deltas.len() != expected {
            mesh.terrain_deltas = vec![0.0; expected];
        }
        let changed = if smooth {
            apply_smooth(&mut mesh.terrain_deltas, params.resolution, u, v, 0.12, 0.5)
        } else {
            apply_brush(
                &mut mesh.terrain_deltas,
                params.resolution,
                u,
                v,
                0.12,
                amount,
            )
        };
        if changed > 0 {
            self.dirty = true;
        }
        changed > 0
    }

    /// Loads (once per path) a gallery thumbnail texture for the Renders
    /// tab, downscaled through `design::thumbnail_dimensions` and kept
    /// under the pure `ThumbnailCache` bounds: evicted entries lose
    /// their texture handles here.
    pub fn gallery_texture(
        &mut self,
        path: &std::path::Path,
        ctx: &egui::Context,
    ) -> Option<egui::TextureHandle> {
        if let Some(texture) = self.gallery_textures.get(path) {
            let handle = texture.clone();
            self.gallery_thumbnail_cache.touch(path);
            return Some(handle);
        }
        let image = image::ImageReader::open(path).ok()?.decode().ok()?;
        let (max_w, max_h) = (
            crate::design::THUMBNAIL_MAX_WIDTH,
            crate::design::THUMBNAIL_MAX_HEIGHT,
        );
        let (thumb_w, thumb_h) =
            crate::design::thumbnail_dimensions(image.width(), image.height(), max_w, max_h);
        if thumb_w == 0 || thumb_h == 0 {
            return None;
        }
        let thumb = image.thumbnail(thumb_w, thumb_h);
        let rgba = thumb.as_rgba8()?;
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [thumb.width() as usize, thumb.height() as usize],
            rgba.as_raw(),
        );
        let handle = ctx.load_texture(
            path.to_string_lossy().into_owned(),
            color,
            egui::TextureOptions::default(),
        );
        let decoded_bytes = thumb.width() as usize * thumb.height() as usize * 4;
        let evicted = self
            .gallery_thumbnail_cache
            .insert(path.to_path_buf(), decoded_bytes);
        for victim in &evicted {
            self.gallery_textures.remove(victim);
        }
        if self.gallery_thumbnail_cache.contains(path) {
            self.gallery_textures
                .insert(path.to_path_buf(), handle.clone());
        }
        Some(handle)
    }

    /// Drops one cached gallery texture (after its file was deleted or a
    /// fresh render replaced it), keeping the cache accounting in sync.
    pub fn forget_gallery_texture(&mut self, path: &Path) {
        self.gallery_textures.remove(path);
        self.gallery_thumbnail_cache.remove(path);
    }

    /// Arms the generic confirm modal for deleting one gallery render
    /// (UI_SPEC §9). Nothing is removed until `confirm_pending`.
    pub fn request_delete_render(&mut self, path: PathBuf) {
        self.pending_delete_render = Some(path);
        self.request_confirm(PendingConfirm::delete_render());
    }

    /// Deletes one gallery render file and every cache/selection entry
    /// that names it. Returns false (and logs) when the removal fails.
    pub fn delete_render_file(&mut self, path: &Path) -> bool {
        match std::fs::remove_file(path) {
            Ok(()) => {
                self.forget_gallery_texture(path);
                if self.selected_render_path.as_deref() == Some(path) {
                    self.selected_render_path = None;
                }
                self.log(LogLevel::Info, format!("Deleted render {}", path.display()));
                true
            }
            Err(error) => {
                self.log(
                    LogLevel::Error,
                    format!("Could not delete {}: {error}", path.display()),
                );
                false
            }
        }
    }

    /// Selects one gallery file for the preview strip.
    pub fn select_render(&mut self, path: PathBuf) {
        self.selected_render_path = Some(path);
    }

    /// Whether a full-scene render can be queued right now: an open project
    /// (the output folder and the asset paths) and a scene camera to frame
    /// the shot.
    pub fn can_queue_scene_render(&self) -> bool {
        self.project.is_some() && vela_renderer::scene_camera(&self.scene).is_some()
    }

    /// Sets the size of the next queued proof, clamped to the sizes the
    /// offline renderer accepts comfortably (its hard budget is
    /// 16,384² / 64 Mpx, far above these bounds).
    pub fn set_render_size(&mut self, width: u32, height: u32) {
        self.render_width = width.clamp(16, 3840);
        self.render_height = height.clamp(16, 2160);
    }

    /// Queues one full-scene CPU render at the current render size, writing
    /// `scene-YYYYMMDD-HHMMSS.png` (never overwriting) into
    /// `assets/renders/` when it finishes. The job runs on a background
    /// thread; see `poll_render_queue`. Returns the job id, or `None` (with
    /// a console reason) when no project is open or the scene has no camera.
    pub fn enqueue_scene_render(&mut self) -> Option<u64> {
        let Some(project) = self.project.as_ref() else {
            self.log(
                LogLevel::Warning,
                "Open a project before queueing a full-scene render.",
            );
            return None;
        };
        let Some(job) = self.scene_render_job(self.render_width, self.render_height) else {
            self.log(
                LogLevel::Warning,
                "Add a camera before queueing a full-scene render.",
            );
            return None;
        };
        let dir = project.paths().root().join("assets").join("renders");
        let stem = format!(
            "scene-{}",
            proof_timestamp_name(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|duration| duration.as_secs() as i64)
                    .unwrap_or_default()
            )
        );
        let mut output = unique_render_path(&dir, &stem);
        let mut suffix = 1_u32;
        while self
            .render_queue
            .jobs()
            .iter()
            .any(|queued| queued.output.as_deref() == Some(output.as_path()))
        {
            output = dir.join(format!("{stem}-{suffix}.png"));
            suffix += 1;
        }
        let label = format!("Full-scene render {}×{}", job.width, job.height);
        let job = self.render_queue.enqueue(label.clone(), job, output);
        self.log(
            LogLevel::Info,
            format!("Queued full-scene CPU render ({label})"),
        );
        self.start_next_render_job();
        Some(job)
    }

    /// Cancels one queued/running job (see `RenderQueue::cancel`).
    pub fn cancel_render_job(&mut self, job_id: u64) -> bool {
        self.render_queue.cancel(job_id)
    }

    /// The currently running job, if any (status-bar / queue-strip mirror).
    pub fn running_render_job(&self) -> Option<&RenderJob> {
        self.render_queue.running()
    }

    pub fn clear_finished_render_jobs(&mut self) {
        self.render_queue.clear_finished();
    }

    /// Starts the next queued job on a worker thread when the slot is
    /// free. The worker runs the existing CPU `render_landscape` (no GPU
    /// path), reports real per-row progress over a channel, and writes
    /// the PNG itself so the editor thread never blocks on it.
    fn start_next_render_job(&mut self) {
        if self.render_worker_handle.is_some() || self.render_queue.is_running() {
            return;
        }
        let Some(start) = self.render_queue.start_next() else {
            return;
        };
        let (tx, rx) = mpsc::channel::<RenderWorkerEvent>();
        self.render_event_rx = Some(rx);
        let job_id = start.job_id;
        match std::thread::Builder::new()
            .name("cubes-render-proof".to_owned())
            .spawn(move || {
                run_render_job(start.job, start.output, start.cancel, job_id, tx);
            }) {
            Ok(handle) => {
                self.render_worker_handle = Some(handle);
            }
            Err(error) => {
                self.render_event_rx = None;
                self.render_queue.finish(
                    job_id,
                    RenderFinish::Failed(format!("Could not start the render worker: {error}")),
                );
                self.log(
                    LogLevel::Error,
                    format!("CPU terrain study failed to start: {error}"),
                );
            }
        }
    }

    /// Drains worker events (progress + finish), logs the outcome, and
    /// starts the next queued job. Called once per frame from `ui::show`
    /// so the queue survives workspace switches and play mode alike.
    pub fn poll_render_queue(&mut self) {
        self.start_next_render_job();
        let Some(rx) = self.render_event_rx.take() else {
            return;
        };
        let mut terminal: Option<(u64, RenderFinish)> = None;
        let mut disconnected = false;
        loop {
            match rx.try_recv() {
                Ok(RenderWorkerEvent::Progress { job_id, fraction }) => {
                    self.render_queue.apply_progress(job_id, fraction);
                }
                Ok(RenderWorkerEvent::Finished { job_id, outcome }) => {
                    terminal = Some((job_id, outcome));
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        if terminal.is_none() && !disconnected {
            self.render_event_rx = Some(rx);
            return;
        }
        // The worker is done (or gone): drop this receiver, join the
        // thread, then apply the outcome before starting the next job.
        drop(rx);
        if let Some(handle) = self.render_worker_handle.take() {
            let _ = handle.join();
        }
        let outcome = match terminal {
            Some((job_id, outcome)) => Some((job_id, outcome)),
            None => self.render_queue.running().map(|job| {
                (
                    job.id,
                    RenderFinish::Failed("the render worker stopped unexpectedly".to_owned()),
                )
            }),
        };
        if let Some((job_id, outcome)) = outcome {
            self.render_queue.finish(job_id, outcome.clone());
            match &outcome {
                RenderFinish::Done(path) => {
                    self.forget_gallery_texture(path);
                    self.selected_render_path = Some(path.clone());
                    self.log(
                        LogLevel::Info,
                        format!("Rendered CPU terrain study to {}", path.display()),
                    );
                }
                RenderFinish::Failed(message) => {
                    self.log(
                        LogLevel::Error,
                        format!("CPU terrain study failed: {message}"),
                    );
                }
                RenderFinish::Cancelled => {
                    self.log(LogLevel::Warning, "CPU terrain study cancelled");
                }
            }
        }
        self.start_next_render_job();
    }

    /// Builds one full-scene render payload for the Render Lab queue: the
    /// scene flattened through the renderer's own mesh provider (the same
    /// primitive/terrain/glTF code the realtime renderer draws), the scene
    /// camera and the offline settings. `None` when no project is open (the
    /// output folder and asset paths) or the scene has no camera.
    pub fn scene_render_job(&self, width: u32, height: u32) -> Option<SceneRenderJob> {
        let project = self.project.as_ref()?;
        let camera = vela_renderer::scene_camera(&self.scene)?;
        let exposure = project.manifest().render.effective_values().exposure;
        let mut provider = vela_renderer::ProjectMeshProvider::new(project.paths().clone());
        let snapshot = vela_scene::snapshot_from_scene(&self.scene, &mut provider, Some(exposure));
        let scene_camera = vela_scene::SceneCamera {
            position: camera.position.to_array(),
            forward: (camera.target - camera.position).to_array(),
            projection: match camera.projection {
                vela_renderer::CameraProjection::Perspective {
                    vertical_fov_degrees,
                } => vela_scene::SceneProjection::Perspective {
                    vertical_fov_degrees,
                },
                vela_renderer::CameraProjection::Orthographic { vertical_size } => {
                    vela_scene::SceneProjection::Orthographic { vertical_size }
                }
            },
            near: camera.near,
            far: camera.far,
        };
        let width = width.max(16);
        let height = height.max(16);
        let settings = vela_scene::SceneRenderSettings {
            width,
            height,
            seed: 0,
            samples_per_pixel: 2,
            shadow_samples: 1,
            hemisphere_samples: 4,
            bounce_samples: 1,
            max_bounces: 4,
            sun_angular_diameter_degrees: 2.0,
        };
        Some(SceneRenderJob {
            width,
            height,
            snapshot,
            camera: scene_camera,
            settings,
        })
    }

    /// Saves the selected subtree as a reusable prefab scene under
    /// `assets/prefabs/`. The scene itself is not modified; the file can be
    /// instantiated again from the MCP tool or the asset browser later.
    pub fn make_prefab_from_selection(&mut self) -> Option<PathBuf> {
        let root_id = self.selected?;
        let prefab = vela_scene::collect_subtree(&self.scene, root_id)?;
        let project = self.project.as_ref()?;
        let name = prefab.name.clone();
        let safe: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let safe = if safe.trim_matches('_').is_empty() {
            "prefab".to_owned()
        } else {
            safe
        };
        let dir = project.paths().root().join("assets").join("prefabs");
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(format!("{safe}.velascene"));
        prefab.save(&path).ok()?;
        self.log(
            LogLevel::Info,
            format!("Saved prefab '{}' to {}", prefab.name, path.display()),
        );
        Some(path)
    }

    pub fn delete_selected(&mut self) {
        let ids = self.selection_ids();
        if ids.is_empty() {
            return;
        }
        self.checkpoint();
        let mut deleted = 0;
        for id in ids {
            // Deleting an ancestor also deletes its children; avoid duplicate work.
            if self.scene.entity(id).is_err() {
                continue;
            }
            if self.scene.delete_entity(id).is_ok() {
                deleted += 1;
            }
        }
        self.clear_selection();
        if deleted > 0 {
            self.dirty = true;
            self.log(
                LogLevel::Info,
                format!(
                    "Deleted {deleted} selected entit{}",
                    if deleted == 1 { "y" } else { "ies" }
                ),
            );
        }
    }

    pub fn duplicate_selected(&mut self) {
        let sources: Vec<DuplicateSource> = self
            .selection_ids()
            .into_iter()
            .filter_map(|id| {
                self.scene.entities.get(&id).map(|entity| {
                    (
                        id,
                        entity.name.clone(),
                        entity.parent,
                        entity.components.clone(),
                    )
                })
            })
            .collect();
        if sources.is_empty() {
            return;
        }
        self.checkpoint();
        let mut duplicates = Vec::new();
        for (source_id, name, parent, components) in sources {
            // Keep a selected subtree intact: an already-duplicated ancestor is the new parent.
            let parent = duplicates
                .iter()
                .find(|(old, _)| Some(*old) == parent)
                .map(|(_, new)| *new)
                .or(parent);
            let id = self.scene.create_entity(format!("{name} Copy"));
            let _ = self.scene.set_parent(id, parent);
            if let Ok(entity) = self.scene.entity_mut(id) {
                entity.components = components;
            }
            duplicates.push((source_id, id));
        }
        let first = duplicates.first().map(|(_, id)| *id);
        self.selected_ids = duplicates.into_iter().map(|(_, id)| id).collect();
        self.selected = first;
        self.selection_anchor = first;
        self.dirty = true;
        self.log(
            LogLevel::Info,
            format!("Duplicated {} selected entities", self.selected_ids.len()),
        );
    }

    pub fn focus_selected(&mut self) {
        if let Some(id) = self.selected
            && let Ok(transform) = self.scene.world_transform(id)
        {
            self.camera_target = transform.w_axis.truncate();
            self.log(LogLevel::Info, "Focused selected entity");
        }
    }

    pub fn inspector_snapshot(&self) -> Option<InspectorSnapshot> {
        let id = self.selected?;
        let entity = self.scene.entities.get(&id)?;
        let transform = match entity.components.get(&ComponentKind::Transform) {
            Some(Component::Transform(transform)) => *transform,
            _ => Transform::default(),
        };
        let (rx, ry, rz) = transform.rotation.to_euler(EulerRot::XYZ);
        let component = |kind| entity.components.get(&kind).cloned();
        let mesh = match component(ComponentKind::Mesh) {
            Some(Component::Mesh(mesh)) => Some(mesh),
            _ => None,
        };
        let material = match component(ComponentKind::Material) {
            Some(Component::Material(material)) => Some(material),
            _ => None,
        };
        let camera = match component(ComponentKind::Camera) {
            Some(Component::Camera(camera)) => Some(camera),
            _ => None,
        };
        let light = match component(ComponentKind::Light) {
            Some(Component::Light(light)) => Some(light),
            _ => None,
        };
        let physics = match component(ComponentKind::Physics) {
            Some(Component::Physics(physics)) => Some(physics),
            _ => None,
        };
        let water_volume = match component(ComponentKind::WaterVolume) {
            Some(Component::WaterVolume(volume)) => Some(volume),
            _ => None,
        };
        let particles = match component(ComponentKind::Particles) {
            Some(Component::Particles(particles)) => Some(particles),
            _ => None,
        };
        let terrain = match component(ComponentKind::Terrain) {
            Some(Component::Terrain(terrain)) => Some(terrain),
            _ => None,
        };
        let skeletal = match component(ComponentKind::SkeletalAnimation) {
            Some(Component::SkeletalAnimation(skeletal)) => Some(skeletal),
            _ => None,
        };
        let morph_weights = match component(ComponentKind::MorphWeights) {
            Some(Component::MorphWeights(component)) => Some(component),
            _ => None,
        };
        let ui_element = match component(ComponentKind::UiElement) {
            Some(Component::UiElement(element)) => Some(element),
            _ => None,
        };
        let spline = match component(ComponentKind::Spline) {
            Some(Component::Spline(spline)) => Some(spline),
            _ => None,
        };
        let script = match component(ComponentKind::Script) {
            Some(Component::Script(script)) => Some(script),
            _ => None,
        };
        let audio = match component(ComponentKind::AudioSource) {
            Some(Component::AudioSource(audio)) => Some(audio),
            _ => None,
        };
        Some(InspectorSnapshot {
            id,
            name: entity.name.clone(),
            visible: entity.visible,
            locked: entity.locked,
            transform: TransformSnapshot {
                translation: translation_array(transform.translation),
                rotation_degrees: [rx.to_degrees(), ry.to_degrees(), rz.to_degrees()],
                scale: scale_array(transform.scale),
            },
            mesh,
            material,
            camera,
            light,
            physics,
            particles,
            terrain,
            skeletal,
            morph_weights,
            ui_element,
            spline,
            water_volume,
            script,
            audio,
            component_kinds: entity.components.keys().copied().collect(),
        })
    }

    /// Applies a mutation to every selected entity. Callers take the undo checkpoint before this
    /// so a whole selection gesture stays one undo step.
    fn for_each_selected(&mut self, mut apply: impl FnMut(&mut Scene, EntityId) -> bool) -> bool {
        let ids = self.selection_ids();
        let mut any_changed = false;
        for id in ids {
            // A locked node is authoring-protected; its visibility/lock flags remain editable.
            if self.scene.entity(id).is_ok_and(|entity| entity.locked) {
                continue;
            }
            any_changed |= apply(&mut self.scene, id);
        }
        if any_changed {
            self.dirty = true;
        }
        any_changed
    }

    pub fn apply_transform(&mut self, snapshot: TransformSnapshot) {
        let transform = Self::transform_from_snapshot(snapshot);
        self.for_each_selected(|scene, id| {
            if let Ok(Component::Transform(current)) =
                scene.component_mut(id, ComponentKind::Transform)
            {
                *current = transform;
                true
            } else {
                false
            }
        });
    }

    /// Properties whose values differ across the current selection, like Godot's "mixed" fields.
    pub fn mixed_properties(&self) -> BTreeSet<PropertyKey> {
        use PropertyKey as K;
        let mut result = BTreeSet::new();
        let ids = self.selection_ids();
        if ids.len() < 2 {
            return result;
        }
        let scene = &self.scene;
        mark_if_mixed(
            scene,
            &ids,
            K::Visible,
            |scene, id| scene.entity(id).ok().map(|entity| entity.visible),
            &mut result,
        );
        mark_if_mixed(
            scene,
            &ids,
            K::Locked,
            |scene, id| scene.entity(id).ok().map(|entity| entity.locked),
            &mut result,
        );
        mark_if_mixed(
            scene,
            &ids,
            K::Position,
            |scene, id| {
                scene
                    .component(id, ComponentKind::Transform)
                    .ok()
                    .and_then(|component| match component {
                        Component::Transform(transform) => Some(transform.translation),
                        _ => None,
                    })
            },
            &mut result,
        );
        mark_if_mixed(
            scene,
            &ids,
            K::Rotation,
            |scene, id| {
                scene
                    .component(id, ComponentKind::Transform)
                    .ok()
                    .and_then(|component| match component {
                        Component::Transform(transform) => Some(transform.rotation),
                        _ => None,
                    })
            },
            &mut result,
        );
        mark_if_mixed(
            scene,
            &ids,
            K::Scale,
            |scene, id| {
                scene
                    .component(id, ComponentKind::Transform)
                    .ok()
                    .and_then(|component| match component {
                        Component::Transform(transform) => Some(transform.scale),
                        _ => None,
                    })
            },
            &mut result,
        );
        mark_if_mixed(
            scene,
            &ids,
            K::MeshPrimitive,
            |scene, id| {
                scene.component(id, ComponentKind::Mesh).ok().and_then(
                    |component| match component {
                        Component::Mesh(mesh) => {
                            Some((mesh.primitive, mesh.asset.clone(), mesh.visible))
                        }
                        _ => None,
                    },
                )
            },
            &mut result,
        );
        mark_if_mixed(
            scene,
            &ids,
            K::MaterialColor,
            |scene, id| {
                scene
                    .component(id, ComponentKind::Material)
                    .ok()
                    .and_then(|component| match component {
                        Component::Material(material) => Some((
                            material.base_color,
                            material.metallic,
                            material.roughness,
                            material.base_color_texture.clone(),
                        )),
                        _ => None,
                    })
            },
            &mut result,
        );
        mark_if_mixed(
            scene,
            &ids,
            K::LightIntensity,
            |scene, id| {
                scene
                    .component(id, ComponentKind::Light)
                    .ok()
                    .and_then(|component| match component {
                        Component::Light(light) => {
                            Some((light.light_type, light.intensity, light.color, light.range))
                        }
                        _ => None,
                    })
            },
            &mut result,
        );
        mark_if_mixed(
            scene,
            &ids,
            K::Fov,
            |scene, id| {
                scene.component(id, ComponentKind::Camera).ok().and_then(
                    |component| match component {
                        Component::Camera(camera) => {
                            Some((camera.controller, camera.vertical_fov_degrees))
                        }
                        _ => None,
                    },
                )
            },
            &mut result,
        );
        mark_if_mixed(
            scene,
            &ids,
            K::Mass,
            |scene, id| {
                scene
                    .component(id, ComponentKind::Physics)
                    .ok()
                    .and_then(|component| match component {
                        Component::Physics(physics) => Some((
                            physics.body_type,
                            physics.mass,
                            physics.friction,
                            physics.restitution,
                            physics.is_trigger,
                        )),
                        _ => None,
                    })
            },
            &mut result,
        );
        result
    }

    /// True when any selected entity has a non-default value for this property.
    pub fn property_is_modified(&self, key: PropertyKey) -> bool {
        self.selection_ids()
            .into_iter()
            .any(|id| self.property_is_modified_for(id, key))
    }

    fn property_is_modified_for(&self, id: EntityId, key: PropertyKey) -> bool {
        let Ok(entity) = self.scene.entity(id) else {
            return false;
        };
        let fallback = WorldEnvironment::default();
        let environment = self.scene.environment.as_ref().unwrap_or(&fallback);
        key.get_entity(entity, environment)
            .is_some_and(|value| value != key.default_value())
    }

    /// Restores one property to its typed default on every selected entity as one undo step.
    pub fn revert_property(&mut self, key: PropertyKey) {
        if !self.property_is_modified(key) {
            return;
        }
        self.checkpoint();
        let ids = self.selection_ids();
        if key.is_world() {
            if let Some(id) = ids.first() {
                self.revert_property_for(*id, key);
            }
        } else {
            for id in ids {
                self.revert_property_for(id, key);
            }
        }
        self.dirty = true;
        self.log(
            LogLevel::Info,
            format!("Reverted {} on selected nodes", key.descriptor().label),
        );
    }

    fn revert_property_for(&mut self, id: EntityId, key: PropertyKey) {
        let is_world = key.is_world();
        if !is_world && self.scene.entity(id).is_ok_and(|entity| entity.locked) {
            return;
        }
        let value = key.default_value();
        if is_world {
            let environment = self
                .scene
                .environment
                .get_or_insert_with(WorldEnvironment::default);
            let _ = key.set_world(environment, value);
        } else if let Ok(entity) = self.scene.entity_mut(id) {
            let _ = key.set_entity(entity, value);
        }
    }
    /// Renames every selected entity as one undoable action.
    pub fn rename_selection(&mut self, name: String) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let ids: Vec<EntityId> = self
            .selection_ids()
            .into_iter()
            .filter(|id| {
                self.scene
                    .entity(*id)
                    .is_ok_and(|entity| entity.name != name)
            })
            .collect();
        if ids.is_empty() {
            return;
        }
        self.checkpoint();
        for id in ids {
            if let Ok(entity) = self.scene.entity_mut(id) {
                entity.name = name.to_owned();
            }
        }
        self.dirty = true;
        self.log(
            LogLevel::Info,
            format!("Renamed {} selected entities", self.selected_ids.len()),
        );
    }

    /// Validates first, then applies a batch parent change as one undoable action.
    pub fn reparent_selected(&mut self, parent: Option<EntityId>) -> Result<(), SceneError> {
        let ids = self.selection_ids();
        if ids.is_empty() {
            return Ok(());
        }
        let changes: Vec<(EntityId, Option<EntityId>)> =
            ids.into_iter().map(|id| (id, parent)).collect();
        self.scene.can_reparent_many(&changes)?;
        self.checkpoint();
        // Validation is deterministic, so this cannot fail after the first call succeeds.
        let _ = self.scene.reparent_many(&changes);
        self.dirty = true;
        self.log(
            LogLevel::Info,
            format!("Reparented {} selected entities", self.selected_ids.len()),
        );
        Ok(())
    }

    /// The empty-state scene summary (UI_SPEC §6.2), cached against the
    /// scene identity and revisions so a 100k-entity scene is walked only
    /// when its contents actually changed.
    pub fn scene_summary(&mut self) -> SceneSummary {
        let key = (
            self.scene_epoch,
            self.scene.content_revision,
            self.scene.hierarchy_revision,
            self.scene.entities.len(),
        );
        if let Some((cached_key, summary)) = &self.scene_summary_cache
            && *cached_key == key
        {
            return summary.clone();
        }
        let summary = summarize_scene(&self.scene);
        self.scene_summary_cache = Some((key, summary.clone()));
        summary
    }

    /// Ctrl+A in the outliner (UI_SPEC §5.3): selects exactly the given
    /// visible rows. The first row becomes the primary selection/anchor.
    pub fn select_all_visible(&mut self, ids: &[EntityId]) {
        self.selected_ids = ids
            .iter()
            .copied()
            .filter(|id| self.scene.entities.contains_key(id))
            .collect();
        self.selected = ids.first().copied();
        self.selection_anchor = self.selected;
    }

    /// The persistence key of the open scene file, or `None` without a
    /// project (expansion then lives in memory only).
    fn outliner_persistence_key(&self) -> Option<String> {
        let project = self.project.as_ref()?;
        Some(outliner_key(
            project.paths().root(),
            &project.manifest().main_scene,
        ))
    }

    /// Writes the current expansion set to preferences (pruning ids that
    /// left the scene), following the layout-save pattern: mark dirty so
    /// `save_preferences_if_dirty` persists it, and mirror into an open
    /// Settings draft so Apply cannot resurrect the older map.
    fn record_expanded_entities(&mut self) {
        self.expanded_entities
            .retain(|id| self.scene.entities.contains_key(id));
        let Some(key) = self.outliner_persistence_key() else {
            return;
        };
        let mut ids: Vec<u64> = self.expanded_entities.iter().map(|id| id.raw()).collect();
        ids.sort_unstable();
        self.preferences.expanded_by_project.insert(key, ids);
        if let Some(draft) = self.settings_draft.as_mut() {
            draft.expanded_by_project = self.preferences.expanded_by_project.clone();
        }
        self.preferences_dirty = true;
    }

    /// Restores the persisted expansion for the just-opened scene,
    /// pruning ids that no longer exist in it (UI_SPEC §5.3). Called by
    /// project open/create, next to `set_scene`.
    fn restore_outliner_expansion(&mut self) {
        let Some(key) = self.outliner_persistence_key() else {
            self.expanded_entities.clear();
            return;
        };
        let ids = self
            .preferences
            .expanded_by_project
            .get(&key)
            .cloned()
            .unwrap_or_default();
        self.expanded_entities = ids
            .into_iter()
            .map(EntityId)
            .filter(|id| self.scene.entities.contains_key(id))
            .collect();
        // Persist the pruned set back so dead ids do not round-trip forever.
        self.record_expanded_entities();
    }

    /// Expands or collapses one outliner parent and persists the set.
    pub fn set_outliner_expanded(&mut self, id: EntityId, expanded: bool) {
        if expanded {
            self.expanded_entities.insert(id);
        } else {
            self.expanded_entities.remove(&id);
        }
        self.record_expanded_entities();
    }

    /// Expands every parent in the scene (view-only: no scene mutation,
    /// no undo checkpoint, UI_SPEC §5.3).
    pub fn expand_all_outliner(&mut self) {
        self.expanded_entities = self
            .scene
            .entities
            .values()
            .filter_map(|entity| entity.parent)
            .collect();
        self.record_expanded_entities();
    }

    /// Collapses every parent in the scene (view-only, like expand-all).
    pub fn collapse_all_outliner(&mut self) {
        self.expanded_entities.clear();
        self.record_expanded_entities();
    }

    /// Groups the selection (or every root entity when nothing is
    /// selected) under freshly created group parents, in one undo
    /// checkpoint (UI_SPEC §5.1). Groups are created under the members'
    /// existing parent, so world transforms are preserved. Only groups
    /// of two or more members are created: a one-child wrapper hides
    /// nothing and adds a node, so singletons stay where they are and
    /// stay reachable. Returns the number of groups created.
    pub fn group_selected(&mut self, rule: GroupingRule) -> usize {
        let mut child_counts: HashMap<EntityId, usize> = HashMap::new();
        for entity in self.scene.entities.values() {
            if let Some(parent) = entity.parent {
                *child_counts.entry(parent).or_default() += 1;
            }
        }
        let type_pair = |entity: &EntityRecord| {
            let is_group = entity_is_group_like(entity)
                && child_counts.get(&entity.id).copied().unwrap_or(0) > 0;
            let label = entity_kind_priority(entity, is_group).group_label();
            (label.to_ascii_lowercase(), label.to_owned())
        };

        let selected = self.selection_ids();
        let mut candidates: Vec<EntityId> = if selected.is_empty() {
            self.scene
                .entities
                .values()
                .filter(|entity| entity.parent.is_none())
                .map(|entity| entity.id)
                .collect()
        } else {
            selected
        };
        candidates.retain(|id| self.scene.entities.contains_key(id));
        candidates.sort_unstable_by_key(|id| id.raw());
        candidates.dedup();
        // Only topmost candidates: grouping an ancestor and its descendant
        // into different new groups would invert their relationship.
        let candidate_set: HashSet<EntityId> = candidates.iter().copied().collect();
        candidates.retain(|id| {
            let mut current = self.scene.entity(*id).ok().and_then(|entity| entity.parent);
            while let Some(parent) = current {
                if candidate_set.contains(&parent) {
                    return false;
                }
                current = self
                    .scene
                    .entity(parent)
                    .ok()
                    .and_then(|entity| entity.parent);
            }
            true
        });
        if candidates.is_empty() {
            self.log(
                LogLevel::Warning,
                format!(
                    "Group by {}: nothing selected and no root entities to group",
                    rule.as_str()
                ),
            );
            return 0;
        }

        struct PlannedGroup {
            display: String,
            parent: Option<EntityId>,
            members: Vec<EntityId>,
        }
        let mut planned: BTreeMap<(Option<EntityId>, String), PlannedGroup> = BTreeMap::new();
        for id in &candidates {
            let Ok(entity) = self.scene.entity(*id) else {
                continue;
            };
            let (key, display) = match rule {
                GroupingRule::Prefix => match name_prefix_token(&entity.name) {
                    Some(token) => (token.to_ascii_lowercase(), token),
                    None => type_pair(entity),
                },
                GroupingRule::Type => type_pair(entity),
            };
            planned
                .entry((entity.parent, key))
                .or_insert_with(|| PlannedGroup {
                    display: display.clone(),
                    parent: entity.parent,
                    members: Vec::new(),
                })
                .members
                .push(*id);
        }
        let planned: Vec<PlannedGroup> = planned
            .into_values()
            .filter(|group| group.members.len() >= 2)
            .collect();
        if planned.is_empty() {
            self.log(
                LogLevel::Warning,
                format!(
                    "Group by {}: no shared {} groups of two or more under the same parent; entities left in place",
                    rule.as_str(),
                    match rule {
                        GroupingRule::Prefix => "prefix",
                        GroupingRule::Type => "type",
                    }
                ),
            );
            return 0;
        }
        // Every planned parent is some candidate's current parent; a
        // dangling parent in loaded data must fail before any checkpoint.
        if planned.iter().any(|group| {
            group
                .parent
                .is_some_and(|parent| !self.scene.entities.contains_key(&parent))
        }) {
            self.log(
                LogLevel::Error,
                format!(
                    "Group by {} rejected: a member's parent no longer exists",
                    rule.as_str()
                ),
            );
            return 0;
        }

        self.checkpoint();
        let mut group_ids = Vec::new();
        let mut changes: Vec<(EntityId, Option<EntityId>)> = Vec::new();
        for group in &planned {
            let group_id = match group.parent {
                Some(parent) => self
                    .scene
                    .create_entity_with_parent(group.display.clone(), parent),
                None => Ok(self.scene.create_entity(group.display.clone())),
            };
            match group_id {
                Ok(group_id) => {
                    group_ids.push(group_id);
                    changes.extend(group.members.iter().map(|member| (*member, Some(group_id))));
                }
                Err(error) => {
                    self.discard_last_checkpoint();
                    for created in &group_ids {
                        let _ = self.scene.delete_entity(*created);
                    }
                    self.log(
                        LogLevel::Error,
                        format!("Group by {} rejected: {error}", rule.as_str()),
                    );
                    return 0;
                }
            }
        }
        if let Err(error) = self.scene.can_reparent_many(&changes) {
            self.discard_last_checkpoint();
            for created in &group_ids {
                let _ = self.scene.delete_entity(*created);
            }
            self.log(
                LogLevel::Error,
                format!("Group by {} rejected: {error}", rule.as_str()),
            );
            return 0;
        }
        let moved: usize = planned.iter().map(|group| group.members.len()).sum();
        let _ = self.scene.reparent_many(&changes);
        self.dirty = true;
        // The new groups stay collapsed (fresh ids are not expanded), so a
        // flat scene reads as a handful of group rows; the groups become
        // the selection so the result is immediately visible/actionable.
        self.selected_ids = group_ids.iter().copied().collect();
        self.selected = group_ids.first().copied();
        self.selection_anchor = self.selected;
        let created = group_ids.len();
        self.log(
            LogLevel::Info,
            format!(
                "Grouped {moved} entities into {created} groups by {}",
                rule.as_str()
            ),
        );
        created
    }

    /// Lifts the children of every selected group to the group's parent
    /// (skipping any other selected groups being ungrouped) and deletes
    /// the emptied groups, in one undo checkpoint (UI_SPEC §5.1). Returns
    /// the number of groups ungrouped.
    pub fn ungroup_selected(&mut self) -> usize {
        let mut child_map: HashMap<EntityId, Vec<EntityId>> = HashMap::new();
        for entity in self.scene.entities.values() {
            if let Some(parent) = entity.parent {
                child_map.entry(parent).or_default().push(entity.id);
            }
        }
        let targets: Vec<EntityId> = self
            .selection_ids()
            .into_iter()
            .filter(|id| {
                self.scene.entity(*id).is_ok_and(entity_is_group_like)
                    && child_map
                        .get(id)
                        .is_some_and(|children| !children.is_empty())
            })
            .collect();
        if targets.is_empty() {
            self.log(
                LogLevel::Warning,
                "Ungroup: select a group (a parent carrying only a Transform) first",
            );
            return 0;
        }
        let target_set: HashSet<EntityId> = targets.iter().copied().collect();
        let mut destinations: HashMap<EntityId, Option<EntityId>> = HashMap::new();
        for target in &targets {
            let mut current = self
                .scene
                .entity(*target)
                .ok()
                .and_then(|entity| entity.parent);
            while current.is_some_and(|parent| target_set.contains(&parent)) {
                current = current
                    .and_then(|parent| self.scene.entity(parent).ok())
                    .and_then(|entity| entity.parent);
            }
            destinations.insert(*target, current);
        }
        let mut changes: Vec<(EntityId, Option<EntityId>)> = Vec::new();
        let mut lifted: BTreeSet<EntityId> = BTreeSet::new();
        for target in &targets {
            if let Some(children) = child_map.get(target) {
                for child in children {
                    changes.push((*child, destinations[target]));
                    lifted.insert(*child);
                }
            }
        }
        if let Err(error) = self.scene.can_reparent_many(&changes) {
            self.log(LogLevel::Error, format!("Ungroup rejected: {error}"));
            return 0;
        }
        self.checkpoint();
        if let Err(error) = self.scene.reparent_many(&changes) {
            self.discard_last_checkpoint();
            self.log(LogLevel::Error, format!("Ungroup rejected: {error}"));
            return 0;
        }
        // Every target is childless now (its children were lifted past any
        // other ungrouped target), so recursive delete cannot take lifted
        // entities with it.
        for target in &targets {
            let _ = self.scene.delete_entity(*target);
            self.expanded_entities.remove(target);
        }
        for destination in destinations.values().flatten() {
            self.expanded_entities.insert(*destination);
        }
        let lifted_count = lifted.len();
        self.selected_ids = lifted;
        self.selected = self.selected_ids.first().copied();
        self.selection_anchor = self.selected;
        self.dirty = true;
        self.record_expanded_entities();
        let ungrouped = targets.len();
        self.log(
            LogLevel::Info,
            format!("Ungrouped {ungrouped} groups ({lifted_count} entities lifted)"),
        );
        ungrouped
    }

    /// Applies a visibility/lock change to the whole selection with one undo checkpoint.
    pub fn set_selection_flags(&mut self, visible: bool, locked: bool) {
        let ids: Vec<EntityId> = self
            .selection_ids()
            .into_iter()
            .filter(|id| {
                self.scene
                    .entity(*id)
                    .is_ok_and(|entity| entity.visible != visible || entity.locked != locked)
            })
            .collect();
        if ids.is_empty() {
            return;
        }
        self.checkpoint();
        for id in ids {
            if let Ok(entity) = self.scene.entity_mut(id) {
                entity.visible = visible;
                entity.locked = locked;
            }
        }
        self.dirty = true;
    }

    pub fn set_entity_flags(&mut self, visible: bool, locked: bool) {
        self.set_selection_flags(visible, locked);
    }

    /// Applies a visibility/lock change to exactly one entity with one
    /// undo checkpoint (outliner eye/lock when the clicked row is not in
    /// the selection, UI_SPEC §5.2). No-op when nothing would change.
    pub fn set_entity_flags_for(&mut self, id: EntityId, visible: bool, locked: bool) {
        let Ok(entity) = self.scene.entity(id) else {
            return;
        };
        if entity.visible == visible && entity.locked == locked {
            return;
        }
        self.checkpoint();
        if let Ok(entity) = self.scene.entity_mut(id) {
            entity.visible = visible;
            entity.locked = locked;
        }
        self.dirty = true;
    }

    pub fn set_mesh(&mut self, mesh: MeshComponent) {
        self.checkpoint();
        self.for_each_selected(|scene, id| {
            if let Ok(Component::Mesh(current)) = scene.component_mut(id, ComponentKind::Mesh)
                && *current != mesh
            {
                *current = mesh.clone();
                true
            } else {
                false
            }
        });
    }

    /// Applies a full imported PBR map set to one entity without creating an undo checkpoint.
    pub fn set_imported_material_maps(
        &mut self,
        id: EntityId,
        base_color: [f32; 4],
        metallic: f32,
        roughness: f32,
        emissive_factor: [f32; 3],
        maps: vela_renderer::MaterialTextures,
    ) {
        let mut material = self
            .scene
            .component(id, ComponentKind::Material)
            .ok()
            .and_then(|component| match component {
                Component::Material(material) => Some(material.clone()),
                _ => None,
            })
            .unwrap_or_default();
        material.base_color = base_color;
        material.metallic = metallic;
        material.roughness = roughness;
        material.emissive_factor = emissive_factor;
        // Only override authored map paths when the imported material actually has that map.
        if maps.base_color.is_some() {
            material.base_color_texture = maps.base_color;
        }
        if maps.normal.is_some() {
            material.normal_texture = maps.normal;
        }
        if maps.metallic_roughness.is_some() {
            material.metallic_roughness_texture = maps.metallic_roughness;
        }
        if maps.occlusion.is_some() {
            material.occlusion_texture = maps.occlusion;
        }
        if maps.emissive.is_some() {
            material.emissive_texture = maps.emissive;
        }
        if self
            .scene
            .entity(id)
            .is_ok_and(|entity| !entity.components.contains_key(&ComponentKind::Material))
        {
            let _ = self.scene.add_component(id, Component::Material(material));
        } else if let Ok(Component::Material(current)) =
            self.scene.component_mut(id, ComponentKind::Material)
        {
            *current = material;
        }
        self.dirty = true;
    }

    pub fn set_material(&mut self, material: MaterialComponent) {
        self.checkpoint();
        self.for_each_selected(|scene, id| {
            if let Ok(Component::Material(current)) =
                scene.component_mut(id, ComponentKind::Material)
            {
                *current = material.clone();
                true
            } else {
                false
            }
        });
    }

    pub fn set_particles(&mut self, particles: vela_scene::ParticleEmitterComponent) {
        self.checkpoint();
        self.for_each_selected(|scene, id| {
            if let Ok(Component::Particles(current)) =
                scene.component_mut(id, ComponentKind::Particles)
            {
                *current = particles;
                true
            } else {
                false
            }
        });
    }

    pub fn set_light(&mut self, light: LightComponent) {
        self.checkpoint();
        self.for_each_selected(|scene, id| {
            if let Ok(Component::Light(current)) = scene.component_mut(id, ComponentKind::Light) {
                *current = light;
                true
            } else {
                false
            }
        });
    }

    /// Writes a script component (inspector Script section, §6.3),
    /// mirroring [`Self::set_light`]: one checkpoint, applied to every
    /// selected entity that carries the component.
    pub fn set_script(&mut self, script: vela_scene::ScriptComponent) {
        self.checkpoint();
        self.for_each_selected(|scene, id| {
            if let Ok(Component::Script(current)) = scene.component_mut(id, ComponentKind::Script) {
                *current = script.clone();
                true
            } else {
                false
            }
        });
    }

    /// Writes an audio source component (inspector AudioSource section,
    /// §6.3), mirroring [`Self::set_light`].
    pub fn set_audio(&mut self, audio: vela_scene::AudioSourceComponent) {
        self.checkpoint();
        self.for_each_selected(|scene, id| {
            if let Ok(Component::AudioSource(current)) =
                scene.component_mut(id, ComponentKind::AudioSource)
            {
                *current = audio.clone();
                true
            } else {
                false
            }
        });
    }

    pub fn set_camera(&mut self, camera: CameraComponent) {
        self.checkpoint();
        self.for_each_selected(|scene, id| {
            if let Ok(Component::Camera(current)) = scene.component_mut(id, ComponentKind::Camera)
                && (current.vertical_fov_degrees != camera.vertical_fov_degrees
                    || current.controller != camera.controller
                    || current.near != camera.near
                    || current.far != camera.far
                    || current.projection != camera.projection
                    || current.clear_color != camera.clear_color)
            {
                *current = camera;
                true
            } else {
                false
            }
        });
    }

    pub fn set_physics(&mut self, physics: PhysicsComponent) {
        self.checkpoint();
        self.for_each_selected(|scene, id| {
            if let Ok(Component::Physics(current)) = scene.component_mut(id, ComponentKind::Physics)
            {
                *current = physics;
                true
            } else {
                false
            }
        });
    }

    pub fn set_water_volume(&mut self, volume: WaterVolumeComponent) {
        self.checkpoint();
        self.for_each_selected(|scene, id| {
            if let Ok(Component::WaterVolume(current)) =
                scene.component_mut(id, ComponentKind::WaterVolume)
            {
                *current = volume;
                true
            } else {
                false
            }
        });
    }

    pub fn set_terrain(&mut self, terrain: vela_scene::TerrainComponent) {
        self.checkpoint();
        self.for_each_selected(|scene, id| {
            if let Ok(Component::Terrain(current)) = scene.component_mut(id, ComponentKind::Terrain)
            {
                *current = terrain.clone();
                true
            } else {
                false
            }
        });
    }

    /// Attaches an imported object animation to the entity, merged with any
    /// clip already there (a clip of the same name is not duplicated).
    pub fn adopt_object_animation(&mut self, id: EntityId, clip: vela_scene::AnimationClip) {
        let Ok(entity) = self.scene.entity_mut(id) else {
            return;
        };
        match entity.components.get_mut(&ComponentKind::Animation) {
            Some(Component::Animation(animation)) => {
                if !animation
                    .clips
                    .iter()
                    .any(|existing| existing.name == clip.name)
                {
                    animation.clips.push(clip);
                }
            }
            _ => {
                entity.components.insert(
                    ComponentKind::Animation,
                    Component::Animation(vela_scene::AnimationComponent {
                        clips: vec![clip],
                        ..Default::default()
                    }),
                );
            }
        }
    }

    /// Folds an imported skin into an entity's skeletal component: the asset
    /// owns the skeleton and clips, while the scene keeps its playback
    /// settings (chosen clip, weights, root motion, ...).
    pub fn adopt_skeletal_asset(
        &mut self,
        id: EntityId,
        skeleton: vela_scene::Skeleton,
        clips: Vec<vela_scene::SkeletalClip>,
    ) {
        let Ok(entity) = self.scene.entity_mut(id) else {
            return;
        };
        match entity.components.get_mut(&ComponentKind::SkeletalAnimation) {
            Some(Component::SkeletalAnimation(animation)) => {
                animation.adopt_asset(skeleton, clips);
            }
            _ => {
                let mut component = vela_scene::SkeletalAnimationComponent {
                    loop_mode: vela_scene::LoopMode::Loop,
                    ..Default::default()
                };
                component.adopt_asset(skeleton, clips);
                entity.components.insert(
                    ComponentKind::SkeletalAnimation,
                    Component::SkeletalAnimation(component),
                );
            }
        }
    }

    /// Writes the selected entities' skeletal animation component back
    /// (clip choice, time, speed, play state), one undo step.
    pub fn update_skeletal_animation(&mut self, component: vela_scene::SkeletalAnimationComponent) {
        self.checkpoint();
        self.for_each_selected(|scene, id| {
            if let Ok(Component::SkeletalAnimation(current)) =
                scene.component_mut(id, ComponentKind::SkeletalAnimation)
            {
                *current = component.clone();
                true
            } else {
                false
            }
        });
    }

    /// Writes the selected entities' UI element back, one undo step.
    pub fn update_ui_element(&mut self, element: vela_scene::UiElementComponent) {
        self.checkpoint();
        self.for_each_selected(|scene, id| {
            if let Ok(Component::UiElement(current)) =
                scene.component_mut(id, ComponentKind::UiElement)
            {
                *current = element.clone();
                true
            } else {
                false
            }
        });
    }

    /// Writes the selected entities' spline back, one undo step.
    pub fn update_spline(&mut self, spline: vela_scene::SplineComponent) {
        self.checkpoint();
        self.for_each_selected(|scene, id| {
            if let Ok(Component::Spline(current)) = scene.component_mut(id, ComponentKind::Spline) {
                *current = spline.clone();
                true
            } else {
                false
            }
        });
    }

    /// Turns the selected spline into terrain: a `Path` flattens the ground
    /// to the curve (a road), a `River` carves it down (a channel). One undo
    /// step, saved like any terrain stroke. Returns a summary line.
    pub fn apply_spline_to_terrain(&mut self) -> Result<String, String> {
        let spline_id = self
            .selected
            .ok_or_else(|| "select a spline entity first".to_owned())?;
        let entity = self
            .scene
            .entity(spline_id)
            .map_err(|_| "the selected entity is gone".to_owned())?;
        let Some(Component::Spline(spline)) = entity.components.get(&ComponentKind::Spline) else {
            return Err("the selected entity has no Spline component".to_owned());
        };
        if spline.spline.points.len() < 2 {
            return Err("the spline needs at least two points".to_owned());
        }
        let spline = spline.clone();
        let world = self
            .scene
            .world_transform(spline_id)
            .map_err(|error| error.to_string())?;
        let samples = spline.spline.resample(2.0);
        if samples.is_empty() {
            return Err("the spline is empty".to_owned());
        }
        let source = self
            .scene
            .entities
            .values()
            .find_map(
                |entity| match entity.components.get(&ComponentKind::Terrain) {
                    Some(Component::Terrain(terrain)) => Some(terrain.source.clone()),
                    _ => None,
                },
            )
            .ok_or_else(|| "the scene has no Terrain component".to_owned())?;
        let _ = self.terrain_storage(&source);
        self.checkpoint();
        self.terrain_stroke = Some((source.clone(), vela_scene::TerrainEdit::default()));
        let radius = (spline.width * 0.5 + 1.0).max(1.0);
        let mut touched = 0;
        for point in &samples {
            let world_point = world.transform_point3(*point);
            touched += match spline.kind {
                vela_scene::SplineKind::Path => {
                    let Some((_, edit)) = self.terrain_stroke.as_mut() else {
                        break;
                    };
                    match self.terrain_storages.get_mut(&source) {
                        Some(storage) => storage.flatten(
                            world_point.x,
                            world_point.z,
                            radius,
                            world_point.y,
                            0.6,
                            edit,
                        ),
                        None => break,
                    }
                }
                vela_scene::SplineKind::River => {
                    let Some((_, edit)) = self.terrain_stroke.as_mut() else {
                        break;
                    };
                    match self.terrain_storages.get_mut(&source) {
                        Some(storage) => storage.sculpt(
                            world_point.x,
                            world_point.z,
                            radius,
                            -spline.depth * 0.2,
                            edit,
                        ),
                        None => break,
                    }
                }
            };
        }
        self.sculpt_end();
        Ok(format!(
            "Applied the spline to {source}: {touched} vertices changed"
        ))
    }

    /// Sets an entity's blend-shape weights (an import keeps the asset's
    /// defaults; scripts and the inspector can change them).
    pub fn set_morph_weights(&mut self, id: EntityId, weights: Vec<f32>) {
        if let Ok(entity) = self.scene.entity_mut(id) {
            entity.components.insert(
                ComponentKind::MorphWeights,
                Component::MorphWeights(vela_scene::MorphWeightsComponent { weights }),
            );
        }
    }

    /// Writes the selected entities' blend-shape weights back, one undo step.
    pub fn update_morph_weights(&mut self, component: vela_scene::MorphWeightsComponent) {
        self.checkpoint();
        self.for_each_selected(|scene, id| {
            if let Ok(Component::MorphWeights(current)) =
                scene.component_mut(id, ComponentKind::MorphWeights)
            {
                *current = component.clone();
                true
            } else {
                false
            }
        });
    }

    /// The animation component of the selected entity, if it has one.
    pub fn animation_snapshot(&self) -> Option<AnimationComponent> {
        let id = self.selected?;
        match self.scene.component(id, ComponentKind::Animation) {
            Ok(Component::Animation(component)) => Some(component.clone()),
            _ => None,
        }
    }

    /// Writes an animation component back to the selected entity.
    pub fn set_animation(&mut self, component: AnimationComponent) {
        let Some(id) = self.selected else {
            return;
        };
        self.checkpoint();
        if let Ok(Component::Animation(current)) =
            self.scene.component_mut(id, ComponentKind::Animation)
        {
            *current = component;
            self.dirty = true;
        }
    }

    /// Writes an animation component without taking an undo checkpoint.
    ///
    /// The timeline uses this for the playhead, which changes every frame while it plays.
    fn write_animation_quietly(&mut self, component: &AnimationComponent) {
        let Some(id) = self.selected else {
            return;
        };
        if let Ok(Component::Animation(current)) =
            self.scene.component_mut(id, ComponentKind::Animation)
        {
            *current = component.clone();
        }
    }

    /// Moves the playhead of the active clip.
    pub fn set_animation_time(&mut self, time: f32) {
        let Some(mut component) = self.animation_snapshot() else {
            return;
        };
        let duration = component.duration();
        component.time = if duration > 0.0 {
            time.clamp(0.0, duration)
        } else {
            0.0
        };
        self.write_animation_quietly(&component);
        self.apply_animation_preview(&component);
    }

    /// Starts or stops the timeline.
    pub fn set_animation_playing(&mut self, playing: bool) {
        self.animation_playing = playing;
    }

    /// Moves the timeline forward and writes the sampled values into the entity.
    pub fn advance_animation_timeline(&mut self, delta: f32) {
        if !self.animation_playing {
            return;
        }
        let Some(mut component) = self.animation_snapshot() else {
            return;
        };
        component.playing = true;
        let duration = component.duration();
        component.time += delta;
        if duration > 0.0 {
            component.time = component.time.rem_euclid(duration);
        }
        self.write_animation_quietly(&component);
        self.apply_animation_preview(&component);
    }

    /// Writes the sampled animation values into the entity's transform.
    fn apply_animation_preview(&mut self, component: &AnimationComponent) {
        let Some(id) = self.selected else {
            return;
        };
        let Some(sample) = sample_animation(component) else {
            return;
        };
        if let Ok(Component::Transform(transform)) =
            self.scene.component_mut(id, ComponentKind::Transform)
        {
            sample.apply(transform);
        }
    }

    /// Adds a keyframe to a track at the current playhead position.
    ///
    /// The value comes from the entity's transform, so the keyframe starts where the
    /// object actually is.
    pub fn add_animation_keyframe(&mut self, property: AnimationProperty) {
        let Some(mut component) = self.animation_snapshot() else {
            return;
        };
        let time = component.time.max(0.0);
        let Some(clip) = component.active_clip_mut() else {
            return;
        };
        let value = match property {
            AnimationProperty::Position => self
                .selected
                .and_then(|id| self.transform_of(id))
                .map(|transform| transform.translation.to_array())
                .unwrap_or([0.0; 3]),
            AnimationProperty::Rotation => self
                .selected
                .and_then(|id| self.transform_of(id))
                .map(|transform| {
                    let (x, y, z) = transform.rotation.to_euler(glam::EulerRot::XYZ);
                    [x.to_degrees(), y.to_degrees(), z.to_degrees()]
                })
                .unwrap_or([0.0; 3]),
            AnimationProperty::Scale => self
                .selected
                .and_then(|id| self.transform_of(id))
                .map(|transform| transform.scale.to_array())
                .unwrap_or([1.0; 3]),
        };
        clip.track_mut(property)
            .insert_keyframe(vela_scene::Keyframe::new(time, value));
        self.animation_keyframe = clip
            .track_index(property)
            .map(|index| clip.tracks[index].keyframes.len().saturating_sub(1))
            .unwrap_or(0);
        self.set_animation(component);
    }

    /// Changes how the keyframes of a track move to the next one.
    pub fn set_animation_interpolation(&mut self, track: usize, interpolation: Interpolation) {
        let Some(mut component) = self.animation_snapshot() else {
            return;
        };
        let Some(clip) = component.active_clip_mut() else {
            return;
        };
        let Some(track) = clip.tracks.get_mut(track) else {
            return;
        };
        for keyframe in &mut track.keyframes {
            keyframe.interpolation = interpolation;
        }
        self.set_animation(component);
    }

    /// Removes the selected keyframe from the selected track.
    pub fn remove_animation_keyframe(&mut self) {
        let Some(mut component) = self.animation_snapshot() else {
            return;
        };
        let Some(clip) = component.active_clip_mut() else {
            return;
        };
        let Some(track) = clip.tracks.get_mut(self.animation_track) else {
            return;
        };
        if !track.remove_keyframe(self.animation_keyframe) {
            return;
        }
        self.animation_keyframe = self
            .animation_keyframe
            .min(track.keyframes.len().saturating_sub(1));
        self.set_animation(component);
    }

    /// Adds an empty clip and makes it the active one.
    pub fn add_animation_clip(&mut self) {
        let Some(mut component) = self.animation_snapshot() else {
            return;
        };
        let name = format!("Animation {}", component.clips.len() + 1);
        component
            .clips
            .push(vela_scene::AnimationClip::new(name, 1.0));
        component.active = component.clips.len() - 1;
        component.time = 0.0;
        self.animation_clip = component.active;
        self.animation_track = 0;
        self.animation_keyframe = 0;
        self.set_animation(component);
    }

    /// Removes the active clip.
    pub fn remove_animation_clip(&mut self) {
        let Some(mut component) = self.animation_snapshot() else {
            return;
        };
        if component.clips.len() <= 1 {
            return;
        }
        component.clips.remove(component.active);
        component.active = component.active.min(component.clips.len() - 1);
        component.time = 0.0;
        self.animation_clip = component.active;
        self.animation_track = 0;
        self.animation_keyframe = 0;
        self.set_animation(component);
    }

    /// Selects a clip and resets the track and keyframe selection.
    pub fn select_animation_clip(&mut self, index: usize) {
        self.animation_clip = index;
        self.animation_track = 0;
        self.animation_keyframe = 0;
        if let Some(mut component) = self.animation_snapshot() {
            component.active = index;
            component.time = 0.0;
            self.write_animation_quietly(&component);
        }
    }

    /// Selects a track of the active clip.
    pub fn select_animation_track(&mut self, index: usize) {
        self.animation_track = index;
        self.animation_keyframe = 0;
    }

    /// Selects a keyframe of the selected track.
    pub fn select_animation_keyframe(&mut self, index: usize) {
        self.animation_keyframe = index;
    }

    /// The local transform of an entity, if it has one.
    fn transform_of(&self, id: EntityId) -> Option<Transform> {
        match self.scene.component(id, ComponentKind::Transform) {
            Ok(Component::Transform(transform)) => Some(*transform),
            _ => None,
        }
    }

    /// Opens a script from the project in the script editor.
    pub fn open_script(&mut self, path: &str) {
        let Some(root) = self
            .project
            .as_ref()
            .map(|project| project.paths().root().to_path_buf())
        else {
            self.log(LogLevel::Warning, "no project is open");
            return;
        };
        let full = root.join(path);
        match std::fs::read_to_string(&full) {
            Ok(source) => {
                self.script_path = Some(path.to_owned());
                self.script_source = source.clone();
                self.script_saved_source = source;
                self.check_script();
                self.log(LogLevel::Info, format!("opened {path}"));
            }
            Err(error) => {
                self.log(
                    LogLevel::Error,
                    format!("{path} could not be read: {error}"),
                );
            }
        }
    }

    /// Writes the script back to disk.
    pub fn save_script(&mut self) {
        let Some(path) = self.script_path.clone() else {
            return;
        };
        let Some(root) = self
            .project
            .as_ref()
            .map(|project| project.paths().root().to_path_buf())
        else {
            self.log(LogLevel::Warning, "no project is open");
            return;
        };
        let full = root.join(&path);
        if let Some(parent) = full.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match std::fs::write(&full, &self.script_source) {
            Ok(()) => {
                self.script_saved_source = self.script_source.clone();
                self.log(LogLevel::Info, format!("saved {path}"));
            }
            Err(error) => {
                self.log(
                    LogLevel::Error,
                    format!("{path} could not be saved: {error}"),
                );
            }
        }
    }

    /// Compiles the script and collects the problems.
    pub fn check_script(&mut self) {
        self.script_diagnostics = vela_scripting::diagnose(&self.script_source);
        let errors = self.script_diagnostics.len();
        if errors == 0 {
            self.log(LogLevel::Info, "the script has no problems");
        } else {
            self.log(
                LogLevel::Warning,
                format!("the script has {errors} problem(s)"),
            );
        }
    }

    /// Whether the script in the editor differs from the file on disk.
    pub fn script_has_changes(&self) -> bool {
        self.script_source != self.script_saved_source
    }

    /// Runs the open script in a sandbox and collects the errors it raises.
    ///
    /// The script runs in the same safe Lua environment as the game, so a script that
    /// works here works in the project. The errors are reported with the line they
    /// happened on, which is what the debugger dock shows.
    pub fn run_script(&mut self) {
        let mut runtime = vela_scripting::ScriptInstance::new("script");
        match runtime.execute(&self.script_source) {
            Ok(()) => {
                self.script_runtime_errors.clear();
                self.log(LogLevel::Info, "the script ran without errors");
            }
            Err(error) => {
                let diagnostic = vela_scripting::runtime_diagnostic(&error);
                self.script_runtime_errors = vec![diagnostic.clone()];
                self.log(
                    LogLevel::Error,
                    format!(
                        "script error on line {}: {}",
                        diagnostic.line, diagnostic.message
                    ),
                );
            }
        }
    }

    pub fn add_component(&mut self, kind: ComponentKind) {
        if kind == ComponentKind::Transform {
            return;
        }
        self.checkpoint();
        let mut count = 0;
        for id in self.selection_ids() {
            if self.scene.entity(id).is_ok_and(|entity| entity.locked) {
                continue;
            }
            let component = match kind {
                ComponentKind::Material => Component::Material(MaterialComponent::default()),
                ComponentKind::Camera => Component::Camera(CameraComponent::default()),
                ComponentKind::Light => Component::Light(LightComponent::default()),
                ComponentKind::Physics => Component::Physics(PhysicsComponent::default()),
                ComponentKind::Mesh => Component::Mesh(MeshComponent::default()),
                ComponentKind::Script => Component::Script(vela_scene::ScriptComponent {
                    path: "scripts/main.lua".to_owned(),
                    enabled: true,
                }),
                ComponentKind::AudioSource => {
                    Component::AudioSource(vela_scene::AudioSourceComponent::default())
                }
                ComponentKind::WaterVolume => {
                    Component::WaterVolume(WaterVolumeComponent::default())
                }
                ComponentKind::Animation => {
                    Component::Animation(vela_scene::AnimationComponent::default())
                }
                ComponentKind::Particles => {
                    Component::Particles(vela_scene::ParticleEmitterComponent::default())
                }
                ComponentKind::Terrain => {
                    Component::Terrain(vela_scene::TerrainComponent::default())
                }
                ComponentKind::SkeletalAnimation => {
                    Component::SkeletalAnimation(vela_scene::SkeletalAnimationComponent::default())
                }
                ComponentKind::UiElement => {
                    Component::UiElement(vela_scene::UiElementComponent::default())
                }
                ComponentKind::Joint => Component::Joint(vela_scene::JointComponent::default()),
                ComponentKind::Spline => Component::Spline(vela_scene::SplineComponent::default()),
                ComponentKind::MorphWeights => {
                    Component::MorphWeights(vela_scene::MorphWeightsComponent::default())
                }
                ComponentKind::Instances => {
                    Component::Instances(vela_scene::InstancesComponent::default())
                }
                ComponentKind::Ragdoll => {
                    Component::Ragdoll(vela_scene::RagdollComponent::default())
                }
                ComponentKind::Transform => unreachable!(),
            };
            if self.scene.add_component(id, component).is_ok() {
                count += 1;
            }
        }
        if count > 0 {
            self.dirty = true;
            self.log(
                LogLevel::Info,
                format!("Added {} component to {count} nodes", kind.as_str()),
            );
        }
    }

    pub fn remove_component(&mut self, kind: ComponentKind) {
        self.checkpoint();
        let mut count = 0;
        for id in self.selection_ids() {
            if self.scene.entity(id).is_ok_and(|entity| entity.locked) {
                continue;
            }
            if self.scene.remove_component(id, kind).is_ok() {
                count += 1;
            }
        }
        if count > 0 {
            self.dirty = true;
            self.log(
                LogLevel::Info,
                format!("Removed {} component from {count} nodes", kind.as_str()),
            );
        }
    }

    pub fn set_selected_mesh_asset(&mut self, asset: String) {
        let Some(id) = self.selected else {
            return;
        };
        let changed = self
            .scene
            .component(id, ComponentKind::Mesh)
            .ok()
            .is_some_and(|component| match component {
                Component::Mesh(mesh) => mesh.asset.as_deref() != Some(asset.as_str()),
                _ => false,
            });
        if !changed {
            return;
        }
        self.checkpoint();
        if let Ok(Component::Mesh(mesh)) = self.scene.component_mut(id, ComponentKind::Mesh) {
            mesh.asset = Some(asset);
            self.dirty = true;
        }
    }

    /// Expands a directory (and every ancestor) in the asset browser, so a
    /// favorite jump reveals its contents. An empty path collapses all.
    pub fn reveal_asset_dir(&mut self, path: &str) {
        self.expanded_asset_dirs.clear();
        let mut prefix = String::new();
        for part in path.split('/').filter(|part| !part.is_empty()) {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            self.expanded_asset_dirs.insert(prefix.clone());
        }
    }

    fn project_asset_path(project: &Project, asset: &vela_assets::ImportedAsset) -> Result<String> {
        let relative = Path::new(&asset.imported_path)
            .strip_prefix(project.paths().root())
            .context("imported asset is outside the project")?;
        Ok(relative.to_string_lossy().replace('\\', "/"))
    }

    fn import_asset_into_project(
        &mut self,
        source: &Path,
    ) -> Result<(vela_assets::ImportedAsset, String)> {
        let (asset, relative) = {
            let project = self
                .project
                .as_ref()
                .context("open a project before importing assets")?;
            let asset = vela_assets::import_asset_into(source, &project.paths().assets_dir())?;
            let relative = Self::project_asset_path(project, &asset)?;
            (asset, relative)
        };
        self.log(
            LogLevel::Info,
            format!(
                "Imported {:?} asset '{relative}' ({})",
                asset.kind, asset.checksum
            ),
        );
        if let Err(error) = self.refresh_asset_database() {
            self.log(
                LogLevel::Warning,
                format!("Project files could not be rescanned: {error}"),
            );
        }
        Ok((asset, relative))
    }

    pub fn import_asset(&mut self, source: &Path) -> Result<vela_assets::ImportedAsset> {
        let (asset, relative) = self.import_asset_into_project(source)?;
        if asset.kind == vela_assets::AssetKind::Model {
            self.set_selected_mesh_asset(relative.clone());
            if self
                .selected
                .and_then(|id| self.scene.component(id, ComponentKind::Mesh).ok())
                .is_some_and(|component| {
                    matches!(component, Component::Mesh(mesh) if mesh.asset.as_deref() == Some(relative.as_str()))
                })
            {
                self.log(LogLevel::Info, "Assigned imported mesh to selected object");
            }
        }
        Ok(asset)
    }

    /// Imports native file drops. Winit emits one event per file, so this accepts a slice for
    /// batch callers and tests while the window handler passes a single path.
    pub fn drop_files(&mut self, sources: &[PathBuf]) {
        if sources.is_empty() {
            return;
        }
        if self.project.is_none() {
            self.log(
                LogLevel::Error,
                "Open a project before dropping files into the editor",
            );
            self.set_bottom_tab(BottomDockTab::Console);
            return;
        }
        let editing = self.play_mode == PlayMode::Editing;
        if !editing {
            self.log(
                LogLevel::Warning,
                "Files were imported, but play mode prevented changes to the scene",
            );
        }

        let mut failures = 0;
        for source in sources {
            match self.import_asset_into_project(source) {
                Ok((asset, relative)) => {
                    let renderable_model = matches!(
                        source
                            .extension()
                            .and_then(|extension| extension.to_str())
                            .map(str::to_ascii_lowercase)
                            .as_deref(),
                        Some("glb" | "gltf" | "obj" | "fbx")
                    );
                    if asset.kind == vela_assets::AssetKind::Model && renderable_model {
                        if editing {
                            self.add_dropped_model(&relative);
                        } else {
                            self.log(
                                LogLevel::Warning,
                                format!("Stop play mode to add '{relative}' to the scene"),
                            );
                        }
                    } else if asset.kind == vela_assets::AssetKind::Model {
                        self.log(
                            LogLevel::Warning,
                            format!("Imported '{relative}', but only glTF/GLB models can be scene instances yet"),
                        );
                    }
                }
                Err(error) => {
                    failures += 1;
                    self.log(
                        LogLevel::Error,
                        format!(
                            "Could not import dropped file '{}': {error:#}",
                            source.display()
                        ),
                    );
                }
            }
        }
        if failures > 0 {
            self.set_bottom_tab(BottomDockTab::Console);
        } else {
            self.set_bottom_tab(BottomDockTab::Assets);
        }
    }

    /// Adds every mesh primitive of a model to the scene, each as its own entity.
    ///
    /// Primitives are addressed by `path#index`; a single-primitive model keeps the plain path so
    /// old scenes keep loading.
    fn add_dropped_model(&mut self, asset: &str) {
        self.checkpoint();
        let base_name = Path::new(asset)
            .file_stem()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("Imported model")
            .to_owned();
        let count = self
            .project
            .as_ref()
            .and_then(|project| project.paths().resolve_existing(asset).ok())
            .and_then(|path| vela_renderer::model_primitive_count(&path).ok())
            .unwrap_or(1);
        let mut first_id = None;
        for index in 0..count {
            let asset_key = if count == 1 {
                asset.to_owned()
            } else {
                format!("{asset}#{index}")
            };
            let name = if count == 1 {
                base_name.clone()
            } else {
                format!("{base_name} #{index}")
            };
            let id = self.scene.create_entity(name);
            let _ = self.scene.add_component(
                id,
                Component::Mesh(MeshComponent {
                    asset: Some(asset_key),
                    ..MeshComponent::default()
                }),
            );
            let _ = self
                .scene
                .add_component(id, Component::Material(MaterialComponent::default()));
            if let Ok(Component::Transform(transform)) =
                self.scene.component_mut(id, ComponentKind::Transform)
            {
                transform.translation = self.camera_target;
            }
            if first_id.is_none() {
                first_id = Some(id);
            }
        }
        self.selected = first_id;
        self.dirty = true;
        self.log(
            LogLevel::Info,
            format!("Added {count} mesh primitive(s) from '{asset}' to the scene"),
        );
    }

    /// Rescans the project filesystem and stores the result in the editor cache.
    ///
    /// The scan reuses checksums for unchanged files, reports what changed since the previous
    /// scan and keeps the cache in the project's `.vela` directory.
    pub fn refresh_asset_database(&mut self) -> Result<String, String> {
        let Some(project) = self.project.as_ref() else {
            return Err("open a project before scanning project files".to_owned());
        };
        let root = project.paths().root().to_path_buf();
        let cache_path = project.paths().cache_dir().join("filesystem_cache.json");
        let previous = vela_assets::FileSystemCache::load_from(&cache_path);
        let cache = match vela_assets::FileSystemCache::scan(&root, previous.as_ref()) {
            Ok(cache) => cache,
            Err(error) => {
                self.asset_scan_error = Some(error.to_string());
                return Err(error.to_string());
            }
        };
        self.asset_scan_error = None;
        let changes = previous
            .as_ref()
            .map(|previous| cache.diff(previous))
            .unwrap_or_default();
        cache
            .save_to(&cache_path)
            .map_err(|error| error.to_string())?;
        let file_count = cache.files().len();
        self.assets = Some(cache);
        let stale = self.stale_imports();
        let stale_note = match stale.first() {
            None => String::new(),
            Some((path, reason)) => format!(
                "; {} stale import(s), first: {path} ({reason})",
                stale.len()
            ),
        };
        Ok(format!(
            "Scanned {file_count} project files ({} added, {} changed, {} removed, {} to re-import){stale_note}",
            changes.added.len(),
            changes.modified.len(),
            changes.removed.len(),
            changes.dependency_changed.len()
        ))
    }

    /// The assets whose imports are out of date - an importer version changed,
    /// the import failed, or its artifact is missing - with the reason.
    ///
    /// Content changes are the scan diff's business; this is the sidecar's.
    pub fn stale_imports(&self) -> Vec<(String, vela_assets::ReimportReason)> {
        let (Some(project), Some(cache)) = (self.project.as_ref(), self.assets.as_ref()) else {
            return Vec::new();
        };
        let root = project.paths().root();
        cache
            .files()
            .into_iter()
            .filter_map(
                |file| match vela_assets::import_status(&root.join(&file.path)) {
                    vela_assets::ImportStatus::Stale(reason) => Some((file.path.clone(), reason)),
                    _ => None,
                },
            )
            .collect()
    }

    /// Selects an asset in the FileSystem dock as the only selection.
    pub fn select_asset(&mut self, path: &str) {
        self.selected_asset = Some(path.to_owned());
        self.asset_selection.clear();
        self.asset_selection.insert(path.to_owned());
        self.asset_selection_anchor = Some(path.to_owned());
    }

    /// Applies a click on an asset entry with standard file-browser
    /// modifiers: plain click replaces the selection, Ctrl/Cmd toggles the
    /// entry, Shift extends from the anchor through `path` in the current
    /// display order `ordered`. `selected_asset` always follows the primary
    /// (last clicked) entry so single-selection commands keep working.
    pub fn click_asset(&mut self, path: &str, modifiers: egui::Modifiers, ordered: &[String]) {
        if modifiers.shift && !ordered.is_empty() {
            let anchor = self
                .asset_selection_anchor
                .clone()
                .unwrap_or_else(|| path.to_owned());
            let anchor_index = ordered.iter().position(|entry| entry == &anchor);
            let target_index = ordered.iter().position(|entry| entry == path);
            match (anchor_index, target_index) {
                (Some(a), Some(b)) => {
                    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                    self.asset_selection = ordered[lo..=hi].iter().cloned().collect();
                    self.selected_asset = Some(path.to_owned());
                    if !self.asset_selection.contains(path) {
                        self.asset_selection.insert(path.to_owned());
                    }
                }
                _ => self.select_asset(path),
            }
        } else if modifiers.ctrl || modifiers.command {
            if self.asset_selection.remove(path) {
                if self.selected_asset.as_deref() == Some(path) {
                    self.selected_asset = self.asset_selection.iter().next().cloned();
                }
            } else {
                self.asset_selection.insert(path.to_owned());
                self.selected_asset = Some(path.to_owned());
            }
            self.asset_selection_anchor = Some(path.to_owned());
        } else {
            self.select_asset(path);
        }
    }

    /// Clears the asset selection (click on empty browser space, Esc).
    pub fn clear_asset_selection(&mut self) {
        self.selected_asset = None;
        self.asset_selection.clear();
        self.asset_selection_anchor = None;
    }

    /// Whether `path` is part of the asset browser's selection.
    pub fn asset_is_selected(&self, path: &str) -> bool {
        self.asset_selection.contains(path)
    }

    /// Returns the cached thumbnail texture of an image asset, decoding and
    /// caching it on first use. Non-images, oversized files/sources and
    /// undecodable images return `None` (the card then shows its glyph).
    /// Texture handles are bounded by the thumbnail LRU.
    pub fn asset_thumbnail(
        &mut self,
        ctx: &egui::Context,
        relative: &str,
    ) -> Option<egui::TextureHandle> {
        let key = PathBuf::from(relative);
        if let Some(cached) = self.asset_thumbnails.get(relative) {
            if cached.is_some() {
                self.asset_thumbnail_cache.touch(&key);
            }
            return cached.clone();
        }
        let root = self
            .project
            .as_ref()
            .map(|project| project.paths().root().to_path_buf());
        let loaded = root.and_then(|root| {
            let (width, height, rgba) = decode_asset_thumbnail(&root.join(relative))?;
            let color = egui::ColorImage::from_rgba_unmultiplied([width, height], &rgba);
            Some(ctx.load_texture(
                format!("asset-thumb/{relative}"),
                color,
                egui::TextureOptions::LINEAR,
            ))
        });
        let decoded = loaded.is_some();
        self.asset_thumbnails
            .insert(relative.to_owned(), loaded.clone());
        if decoded {
            let bytes = (ASSET_THUMBNAIL_PX * ASSET_THUMBNAIL_PX * 4) as usize;
            for evicted in self.asset_thumbnail_cache.insert(key, bytes) {
                self.asset_thumbnails
                    .remove(evicted.to_string_lossy().as_ref());
            }
        }
        loaded
    }

    /// Toggles a directory in the FileSystem dock.
    pub fn toggle_asset_dir(&mut self, path: &str) {
        if !self.expanded_asset_dirs.remove(path) {
            self.expanded_asset_dirs.insert(path.to_owned());
        }
    }

    /// Opens a scene from the project, replacing the current one.
    pub fn open_scene(&mut self, path: &str) -> Result<(), String> {
        if self.dirty {
            return Err("save the current scene before opening another one".to_owned());
        }
        let resolved = {
            let project = self
                .project
                .as_ref()
                .ok_or_else(|| "open a project before opening a scene".to_owned())?;
            project
                .paths()
                .resolve_existing(path)
                .map_err(|error| error.to_string())?
        };
        let scene = Scene::load(&resolved)
            .map_err(|error| format!("could not open scene '{path}': {error}"))?;
        self.set_scene(scene);
        self.current_scene_path = Some(path.replace('\\', "/"));
        self.load_terrain_heightmap();
        self.clear_selection();
        self.clear_history();
        self.dirty = false;
        self.log(LogLevel::Info, format!("Opened scene '{path}'"));
        Ok(())
    }

    /// Creates a starter scene under `scenes/` and opens it. The name is
    /// slugified into the file name and made unique with a numeric suffix.
    /// Refuses while the current scene has unsaved changes or during play.
    /// Returns the project-relative path of the new scene.
    pub fn new_scene(&mut self, name: &str) -> Result<String, String> {
        if self.play_mode != PlayMode::Editing {
            return Err("stop play mode before creating a scene".to_owned());
        }
        if self.dirty {
            return Err("save the current scene before creating another one".to_owned());
        }
        let project = self
            .project
            .as_ref()
            .ok_or_else(|| "open a project before creating a scene".to_owned())?;
        let slug: String = name
            .trim()
            .to_ascii_lowercase()
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() {
                    character
                } else {
                    '-'
                }
            })
            .collect::<String>();
        let slug = slug.trim_matches('-');
        let slug = if slug.is_empty() { "scene" } else { slug };
        let mut relative = format!("scenes/{slug}.velascene");
        let mut suffix = 2;
        while project.paths().root().join(&relative).exists() {
            relative = format!("scenes/{slug}-{suffix}.velascene");
            suffix += 1;
            if suffix > 1000 {
                return Err("no free scene name".to_owned());
            }
        }
        let path = project
            .paths()
            .resolve_for_write(&relative)
            .map_err(|error| error.to_string())?;
        let mut scene = Scene::starter_scene();
        scene.name = name.trim().to_owned();
        scene
            .save(&path)
            .map_err(|error| format!("the scene could not be written: {error}"))?;
        self.open_scene(&relative)?;
        if let Err(error) = self.refresh_asset_database() {
            self.log(
                LogLevel::Warning,
                format!("Project files could not be rescanned: {error}"),
            );
        }
        Ok(relative)
    }

    /// Makes the open scene the project's startup scene (the one the runtime
    /// boots). Returns its project-relative path.
    pub fn set_main_scene(&mut self) -> Result<String, String> {
        let relative = self
            .current_scene_path
            .clone()
            .ok_or_else(|| "no scene is open".to_owned())?;
        let project = self
            .project
            .as_mut()
            .ok_or_else(|| "no project is open".to_owned())?;
        project.manifest_mut().main_scene = PathBuf::from(&relative);
        project
            .save_manifest()
            .map_err(|error| format!("the project manifest could not be saved: {error}"))?;
        self.log(
            LogLevel::Info,
            format!("'{relative}' is now the startup scene"),
        );
        Ok(relative)
    }

    /// Opens the selected asset: models are added to the scene, scenes are loaded.
    pub fn open_selected_asset(&mut self) -> Result<String, String> {
        let Some(path) = self.selected_asset.clone() else {
            return Err("select an asset first".to_owned());
        };
        let extension = Path::new(&path)
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match extension.as_str() {
            "glb" | "gltf" => {
                if self.play_mode != PlayMode::Editing {
                    return Err("stop play mode before adding a model".to_owned());
                }
                self.add_dropped_model(&path);
                Ok(format!("Added '{path}' to the scene"))
            }
            "velascene" | "tscn" => self.open_scene(&path).map(|()| format!("Opened '{path}'")),
            _ => Err(format!("'{path}' cannot be opened directly")),
        }
    }

    /// Handles an asset path dragged from the asset browser onto the viewport.
    ///
    /// Models are added to the current scene and scenes are opened; other asset
    /// kinds produce an actionable message instead of silently doing nothing.
    pub fn drop_asset_onto_viewport(&mut self, path: &str) -> Result<String, String> {
        if self.play_mode != PlayMode::Editing {
            return Err("stop play mode before placing assets".to_owned());
        }
        let extension = Path::new(path)
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match extension.as_str() {
            "glb" | "gltf" => {
                self.add_dropped_model(path);
                Ok(format!("Placed '{path}' in the scene"))
            }
            "velascene" | "tscn" => self.open_scene(path).map(|()| format!("Opened '{path}'")),
            _ => Err(format!(
                "'{path}' cannot be placed in the viewport — drop a glTF/GLB model or a scene"
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewEntityKind {
    Empty,
    Cube,
    Plane,
    Camera,
    Light,
    Terrain,
}

fn pointer_ray(camera: &Camera, pointer: egui::Pos2, viewport: egui::Rect) -> Option<(Vec3, Vec3)> {
    if viewport.width() <= 0.0 || viewport.height() <= 0.0 {
        return None;
    }
    let ndc_x = (pointer.x - viewport.min.x) / viewport.width() * 2.0 - 1.0;
    let ndc_y = 1.0 - (pointer.y - viewport.min.y) / viewport.height() * 2.0;
    let aspect = viewport.width() / viewport.height();
    let inverse = camera.inverse_view_projection(aspect);
    let near = inverse * Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
    let far = inverse * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
    if near.w.abs() <= f32::EPSILON || far.w.abs() <= f32::EPSILON {
        return None;
    }
    let near = near.truncate() / near.w;
    let far = far.truncate() / far.w;
    let direction = (far - near).normalize_or_zero();
    (direction != Vec3::ZERO).then_some((camera.position, direction))
}

fn ray_box(origin: Vec3, direction: Vec3, bounds: LocalBounds) -> Option<f32> {
    let origin = origin.to_array();
    let direction = direction.to_array();
    let min = bounds.min.to_array();
    let max = bounds.max.to_array();
    let mut near = f32::NEG_INFINITY;
    let mut far = f32::INFINITY;
    for axis in 0..3 {
        if direction[axis].abs() < f32::EPSILON {
            if origin[axis] < min[axis] || origin[axis] > max[axis] {
                return None;
            }
            continue;
        }
        let first = (min[axis] - origin[axis]) / direction[axis];
        let second = (max[axis] - origin[axis]) / direction[axis];
        near = near.max(first.min(second));
        far = far.min(first.max(second));
        if near > far {
            return None;
        }
    }
    Some(if near >= 0.0 { near } else { far.max(0.0) })
}

fn ray_plane(origin: Vec3, direction: Vec3, bounds: LocalBounds) -> Option<f32> {
    if direction.y.abs() < f32::EPSILON {
        return None;
    }
    let distance = -origin.y / direction.y;
    if distance < 0.0 {
        return None;
    }
    let point = origin + direction * distance;
    (point.x >= bounds.min.x
        && point.x <= bounds.max.x
        && point.z >= bounds.min.z
        && point.z <= bounds.max.z)
        .then_some(distance)
}

fn projected_hull_distance(
    world: &Mat4,
    bounds: LocalBounds,
    camera: &Camera,
    viewport: egui::Rect,
    pointer: egui::Pos2,
) -> Option<f32> {
    let hull = projected_hull(world, bounds, camera, viewport)?;
    Some(point_polygon_distance(pointer, &hull))
}

fn projected_hull(
    world: &Mat4,
    bounds: LocalBounds,
    camera: &Camera,
    viewport: egui::Rect,
) -> Option<Vec<egui::Pos2>> {
    if viewport.width() <= 0.0 || viewport.height() <= 0.0 {
        return None;
    }
    let view_projection = camera.view_projection(viewport.width() / viewport.height());
    let mut points = Vec::with_capacity(8);
    for x in [bounds.min.x, bounds.max.x] {
        for y in [bounds.min.y, bounds.max.y] {
            for z in [bounds.min.z, bounds.max.z] {
                let world_point = world.transform_point3(Vec3::new(x, y, z));
                let clip = view_projection * world_point.extend(1.0);
                if clip.w <= 0.0 {
                    return None;
                }
                let ndc = clip.truncate() / clip.w;
                points.push(egui::Pos2::new(
                    viewport.min.x + (ndc.x + 1.0) * 0.5 * viewport.width(),
                    viewport.min.y + (1.0 - ndc.y) * 0.5 * viewport.height(),
                ));
            }
        }
    }
    Some(convex_hull(points))
}

fn convex_hull(mut points: Vec<egui::Pos2>) -> Vec<egui::Pos2> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.y.total_cmp(&b.y)));
    points.dedup_by(|a, b| (a.x - b.x).abs() < 0.001 && (a.y - b.y).abs() < 0.001);

    if points.len() <= 2 {
        return points;
    }

    let mut lower = Vec::with_capacity(points.len());
    for point in points.iter().copied() {
        while lower.len() >= 2
            && cross(lower[lower.len() - 2], lower[lower.len() - 1], point) <= 0.0
        {
            lower.pop();
        }
        lower.push(point);
    }

    let mut upper = Vec::with_capacity(points.len());
    for point in points.iter().rev().copied() {
        while upper.len() >= 2
            && cross(upper[upper.len() - 2], upper[upper.len() - 1], point) <= 0.0
        {
            upper.pop();
        }
        upper.push(point);
    }

    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

fn cross(a: egui::Pos2, b: egui::Pos2, c: egui::Pos2) -> f32 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn point_polygon_distance(point: egui::Pos2, polygon: &[egui::Pos2]) -> f32 {
    match polygon.len() {
        0 => return f32::INFINITY,
        1 => return point.distance(polygon[0]),
        2 => return distance_to_segment(point, polygon[0], polygon[1]),
        _ => {}
    }

    let mut all_positive = true;
    let mut all_negative = true;
    for index in 0..polygon.len() {
        let a = polygon[index];
        let b = polygon[(index + 1) % polygon.len()];
        let value = cross(a, b, point);
        all_positive &= value >= -0.001;
        all_negative &= value <= 0.001;
    }
    if all_positive || all_negative {
        return 0.0;
    }

    polygon
        .iter()
        .copied()
        .enumerate()
        .map(|(index, a)| {
            let b = polygon[(index + 1) % polygon.len()];
            distance_to_segment(point, a, b)
        })
        .fold(f32::INFINITY, f32::min)
}

fn distance_to_segment(point: egui::Pos2, start: egui::Pos2, end: egui::Pos2) -> f32 {
    let segment = end - start;
    let length_squared = segment.length_sq();
    if length_squared <= 0.0 {
        return point.distance(start);
    }
    let t = ((point - start).dot(segment) / length_squared).clamp(0.0, 1.0);
    point.distance(start + segment * t)
}

fn welcome_marker_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|base| base.join("cubes").join("welcome-seen"))
    }

    #[cfg(not(target_os = "windows"))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
        Some(base.join("cubes").join("welcome-seen"))
    }
}

fn welcome_marker_exists() -> bool {
    welcome_marker_path().is_some_and(|path| path.exists())
}

fn mark_welcome_seen() {
    if let Some(path) = welcome_marker_path()
        && let Some(parent) = path.parent()
    {
        let _ = std::fs::create_dir_all(parent);
        let _ = std::fs::write(path, b"seen");
    }
}

fn translation_array(value: Vec3) -> [f32; 3] {
    [value.x, value.y, value.z]
}

fn scale_array(value: Vec3) -> [f32; 3] {
    [value.x, value.y, value.z]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_ray_is_the_inverse_of_the_projection() {
        // Project a point to the screen exactly as the editor's test helper
        // does, then shoot the picker's ray through that pixel: it must pass
        // through the point, at any viewport aspect.
        let camera = Camera {
            position: Vec3::new(3.0, 2.0, 5.0),
            target: Vec3::new(0.5, 0.5, -1.0),
            ..Camera::default()
        };
        for (width, height) in [(696.0, 477.0), (696.0, 300.0), (800.0, 800.0)] {
            let viewport =
                egui::Rect::from_min_size(egui::Pos2::new(10.0, 20.0), egui::vec2(width, height));
            let point = Vec3::new(0.3, 0.6, -0.2);
            let clip =
                camera.view_projection(viewport.width() / viewport.height()) * point.extend(1.0);
            let ndc = clip.truncate() / clip.w;
            let pointer = egui::Pos2::new(
                viewport.min.x + (ndc.x + 1.0) * 0.5 * viewport.width(),
                viewport.min.y + (1.0 - ndc.y) * 0.5 * viewport.height(),
            );
            let (origin, direction) = pointer_ray(&camera, pointer, viewport).expect("a ray");
            let to_point = point - origin;
            let closest = origin + direction * to_point.dot(direction);
            assert!(
                (closest - point).length() < 0.01,
                "{width}x{height}: {closest} vs {point}"
            );
        }
    }

    #[test]
    fn play_mode_binds_and_syncs_audio_voices_then_drops_them() {
        // A silent WAV: the test proves registration and voice lifetime
        // without making a sound on the developer's speakers.
        let (root, mut state) = open_drop_test_project("audio-play");
        let assets = root.join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&u32::MAX.to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16_u32.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1_u16.to_le_bytes()); // mono
        wav.extend_from_slice(&8000_u32.to_le_bytes());
        wav.extend_from_slice(&16000_u32.to_le_bytes());
        wav.extend_from_slice(&2_u16.to_le_bytes());
        wav.extend_from_slice(&16_u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&32_u32.to_le_bytes());
        wav.extend_from_slice(&[0_u8; 32]); // sixteen silent samples
        std::fs::write(assets.join("tone.wav"), &wav).unwrap();

        let id = state.scene.create_entity("Tone");
        let _ = state.scene.add_component(
            id,
            Component::AudioSource(vela_scene::AudioSourceComponent {
                asset: Some("assets/tone.wav".to_owned()),
                volume: 0.5,
                spatial: false,
                looping: true,
                ..Default::default()
            }),
        );
        state.set_play_mode(PlayMode::Playing);
        assert!(state.audio.is_some(), "Play must build the audio engine");
        assert_eq!(state.play_audio_voices.len(), 1);
        let engine = state.audio.as_ref().unwrap();
        assert!(engine.has_clip("assets/tone.wav"));
        engine.set_master_gain(0.0);
        state.step_play_physics(0.016);
        assert_eq!(
            state.audio.as_ref().unwrap().voice_count(),
            1,
            "the looping voice must be sounding (silently)"
        );

        state.set_play_mode(PlayMode::Editing);
        assert!(state.audio.is_none(), "stopping Play must drop the engine");
        assert!(state.play_audio_voices.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn play_mode_runs_project_scripts_on_its_entities() {
        let (root, mut state) = open_drop_test_project("scripts-play");
        let scripts_dir = root.join("scripts");
        std::fs::create_dir_all(&scripts_dir).unwrap();
        std::fs::write(
            scripts_dir.join("mover.lua"),
            "function on_update() vela.move(0.0, vela.delta, 0.0) end",
        )
        .unwrap();
        let id = state.scene.create_entity("Mover");
        let _ = state.scene.add_component(
            id,
            Component::Script(vela_scene::ScriptComponent {
                path: "scripts/mover.lua".to_owned(),
                enabled: true,
            }),
        );
        state.set_play_mode(PlayMode::Playing);
        assert!(state.play_scripts.is_some(), "Play must bind the scripts");
        let inputs = std::collections::BTreeMap::new();
        state.step_play_scripts(0.5, &inputs);
        let Component::Transform(transform) = state
            .scene
            .component(id, ComponentKind::Transform)
            .expect("transform")
        else {
            panic!("not a transform");
        };
        assert!(
            (transform.translation.y - 0.5).abs() < 1e-4,
            "script moved entity to y={}",
            transform.translation.y
        );
        state.set_play_mode(PlayMode::Editing);
        assert!(state.play_scripts.is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn play_mode_tolerates_a_missing_audio_clip() {
        let mut state = EditorState::default();
        let id = state.scene.create_entity("Mute");
        let _ = state.scene.add_component(
            id,
            Component::AudioSource(vela_scene::AudioSourceComponent {
                asset: Some("assets/does-not-exist.wav".to_owned()),
                ..Default::default()
            }),
        );
        state.set_play_mode(PlayMode::Playing);
        assert!(state.audio.is_some());
        assert!(
            state.play_audio_voices.is_empty(),
            "a clip that cannot be read must not become a voice"
        );
        state.step_play_physics(0.016);
        assert_eq!(state.audio.as_ref().unwrap().voice_count(), 0);
    }

    #[test]
    fn play_mode_builds_the_physics_world_and_it_moves_a_falling_body() {
        let mut state = EditorState::default();
        let id = state.scene.create_entity("Crate".to_owned());
        let _ = state.scene.add_component(
            id,
            Component::Transform(Transform {
                translation: Vec3::new(0.0, 2.0, 0.0),
                ..Default::default()
            }),
        );
        let _ = state.scene.add_component(
            id,
            Component::Physics(PhysicsComponent {
                collider: vela_scene::ColliderShape::Box {
                    half_extents: [0.5, 0.5, 0.5],
                },
                ..Default::default()
            }),
        );
        state.set_play_mode(PlayMode::Playing);
        let Some(physics) = state.physics.as_ref() else {
            panic!("play mode builds the world");
        };
        // The starter scene can carry physics entities of its own, so the
        // crate is looked up by its entity and not by the count.
        assert!(
            physics.entities().iter().any(|(entity, _)| *entity == id),
            "the crate became a body"
        );

        state.step_play_physics(1.0);
        let Component::Transform(transform) = state
            .scene
            .component(id, ComponentKind::Transform)
            .expect("the crate keeps its transform")
        else {
            panic!("the component is a transform");
        };
        assert!(
            transform.translation.y < 2.0,
            "the crate fell: it is at {:?}",
            transform.translation
        );
        let changed = state.scene.take_changed_entities();
        assert!(changed.ids.contains(&id), "the editor caches are told");
    }

    #[test]
    fn the_physics_of_play_mode_does_not_step_while_editing_or_paused() {
        let mut state = EditorState::default();
        let id = state.scene.create_entity("Crate".to_owned());
        let _ = state
            .scene
            .add_component(id, Component::Physics(PhysicsComponent::default()));
        // While editing there is no world at all, and a step does nothing.
        state.step_play_physics(1.0);
        assert!(state.physics.is_none(), "editing mode has no world");

        state.set_play_mode(PlayMode::Playing);
        state.set_play_mode(PlayMode::Paused);
        let before = state
            .scene
            .component(id, ComponentKind::Transform)
            .ok()
            .and_then(|component| match component {
                Component::Transform(transform) => Some(transform.translation),
                _ => None,
            });
        state.step_play_physics(1.0);
        let after = state
            .scene
            .component(id, ComponentKind::Transform)
            .ok()
            .and_then(|component| match component {
                Component::Transform(transform) => Some(transform.translation),
                _ => None,
            });
        assert_eq!(before, after, "a paused world does not move");
    }

    #[test]
    fn leaving_play_mode_throws_the_world_away() {
        let mut state = EditorState::default();
        state.set_play_mode(PlayMode::Playing);
        assert!(state.physics.is_some());
        // The play session adds a body of its own.
        let id = state.scene.create_entity("Session Crate".to_owned());
        let _ = state
            .scene
            .add_component(id, Component::Physics(PhysicsComponent::default()));
        state.set_play_mode(PlayMode::Editing);
        assert!(
            state.physics.is_none(),
            "the world of the old scene is gone"
        );
        // The scene of the editor is the backup again, without the changes of
        // the play session.
        assert!(
            state.scene.component(id, ComponentKind::Physics).is_err(),
            "the crate of the play session is not in the editing scene"
        );
    }

    #[test]
    fn replacing_the_scene_throws_the_stale_world_away() {
        let mut state = EditorState::default();
        let id = state.scene.create_entity("Crate".to_owned());
        let _ = state
            .scene
            .add_component(id, Component::Physics(PhysicsComponent::default()));
        state.set_play_mode(PlayMode::Playing);
        assert!(state.physics.is_some());
        state.set_scene(Scene::default());
        assert!(
            state.physics.is_none(),
            "a stale world would move new entities"
        );
        assert!(state.scene.component(id, ComponentKind::Physics).is_err());
    }

    #[test]
    fn the_terrain_component_is_added_edited_and_snapshotted() {
        let mut state = EditorState::default();
        let id = state.scene.create_entity("Terrain".to_owned());
        state.select_only(id);
        state.add_component(ComponentKind::Terrain);
        let snapshot = state.inspector_snapshot().expect("snapshot");
        let terrain = snapshot.terrain.expect("terrain component");
        assert_eq!(terrain.source, "vela://assets/terrain");
        assert!(terrain.visible && terrain.cast_shadow);

        state.set_terrain(vela_scene::TerrainComponent {
            source: "vela://assets/terrain/forest".to_owned(),
            visible: false,
            cast_shadow: false,
        });
        let snapshot = state.inspector_snapshot().expect("snapshot");
        let terrain = snapshot.terrain.expect("terrain component");
        assert_eq!(terrain.source, "vela://assets/terrain/forest");
        assert!(!terrain.visible && !terrain.cast_shadow);
    }

    #[test]
    fn the_skeletal_animation_component_round_trips_through_properties_and_undo() {
        use crate::properties::{PropertyKey, PropertyValue};
        let mut state = EditorState::default();
        let id = state.scene.create_entity("Rig".to_owned());
        state.select_only(id);
        state.add_component(ComponentKind::SkeletalAnimation);
        let snapshot = state.inspector_snapshot().expect("snapshot");
        let skeletal = snapshot.skeletal.expect("skeletal component");
        assert_eq!(skeletal.speed, 1.0, "default playback speed");

        // The property registry reads and writes the same component.
        let mut record = (*state.scene.entity(id).unwrap()).clone();
        assert_eq!(
            PropertyKey::SkeletalSpeed.get_entity(&record, &WorldEnvironment::default()),
            Some(PropertyValue::Float(1.0))
        );
        assert!(PropertyKey::SkeletalSpeed.set_entity(&mut record, PropertyValue::Float(2.5)));
        let Some(Component::SkeletalAnimation(animation)) =
            record.components.get(&ComponentKind::SkeletalAnimation)
        else {
            panic!("component");
        };
        assert_eq!(animation.speed, 2.5);

        // A state edit is one undo step.
        state.update_skeletal_animation(vela_scene::SkeletalAnimationComponent {
            speed: 2.0,
            playing: true,
            ..Default::default()
        });
        assert_eq!(
            state.inspector_snapshot().unwrap().skeletal.unwrap().speed,
            2.0
        );
        assert!(state.undo());
        assert_eq!(
            state.inspector_snapshot().unwrap().skeletal.unwrap().speed,
            1.0
        );
    }

    #[test]
    fn the_ui_element_component_is_edited_through_properties_and_undo() {
        use crate::properties::{PropertyKey, PropertyValue};
        let mut state = EditorState::default();
        let id = state.scene.create_entity("Health Bar".to_owned());
        state.select_only(id);
        state.add_component(ComponentKind::UiElement);
        let snapshot = state.inspector_snapshot().expect("snapshot");
        let element = snapshot.ui_element.expect("ui element");
        assert!(element.visible);
        assert_eq!(element.anchor, vela_scene::UiAnchor::Center);

        let mut record = (*state.scene.entity(id).unwrap()).clone();
        assert_eq!(
            PropertyKey::UiKind.get_entity(&record, &WorldEnvironment::default()),
            Some(PropertyValue::Choice("text".to_owned()))
        );
        assert!(
            PropertyKey::UiAnchor
                .set_entity(&mut record, PropertyValue::Choice("bottomLeft".to_owned()))
        );
        assert!(PropertyKey::UiValue.set_entity(&mut record, PropertyValue::Float(0.25)));
        let Some(Component::UiElement(element)) = record.components.get(&ComponentKind::UiElement)
        else {
            panic!("component");
        };
        assert_eq!(element.anchor, vela_scene::UiAnchor::BottomLeft);
        assert_eq!(element.fill(), 0.25);

        // A state edit is one undo step.
        state.update_ui_element(vela_scene::UiElementComponent {
            kind: vela_scene::UiElementKind::Bar,
            text: "Health".to_owned(),
            value: 0.5,
            ..Default::default()
        });
        let edited = state.inspector_snapshot().unwrap().ui_element.unwrap();
        assert_eq!(edited.kind, vela_scene::UiElementKind::Bar);
        assert!(state.undo());
        let restored = state.inspector_snapshot().unwrap().ui_element.unwrap();
        assert_eq!(restored.kind, vela_scene::UiElementKind::Text);
    }

    #[test]
    fn applying_a_spline_flattens_the_terrain_along_it() {
        let root = std::env::temp_dir().join(format!(
            "cubes-spline-terrain-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let project = vela_core::Project::create(&root, "Spline Terrain").unwrap();
        let mut state = EditorState {
            project: Some(project),
            ..EditorState::default()
        };
        let terrain = state.scene.create_entity("Terrain");
        state
            .scene
            .add_component(
                terrain,
                Component::Terrain(vela_scene::TerrainComponent {
                    source: "vela://assets/terrain".to_owned(),
                    ..Default::default()
                }),
            )
            .unwrap();
        // Flat ground at 10 m world height.
        let mut seeded = vela_scene::TerrainStorage::new(1.0, 20.0, 0.0);
        for x in 0..24 {
            for z in 0..24 {
                seeded.set_vertex(x, z, 0.5);
            }
        }
        state
            .terrain_storages
            .insert("vela://assets/terrain".to_owned(), seeded);
        state
            .terrain_revisions
            .insert("vela://assets/terrain".to_owned(), 1);

        let road = state.scene.create_entity("Road");
        state
            .scene
            .add_component(
                road,
                Component::Spline(vela_scene::SplineComponent {
                    spline: vela_scene::Spline {
                        points: vec![
                            glam::Vec3::new(4.0, 5.0, 4.0),
                            glam::Vec3::new(16.0, 5.0, 4.0),
                        ],
                        interpolation: vela_scene::SplineInterpolation::Linear,
                        ..vela_scene::Spline::default()
                    },
                    width: 4.0,
                    ..vela_scene::SplineComponent::default()
                }),
            )
            .unwrap();
        state.select_only(road);
        let summary = state.apply_spline_to_terrain().expect("the spline applies");
        assert!(summary.contains("vertices changed"), "{summary}");

        let storage = &state.terrain_storages["vela://assets/terrain"];
        // On the curve the ground is pulled from 10 m towards 5 m...
        let on = storage.sample_height(10.0, 4.0) * 20.0;
        assert!(on < 9.0, "not flattened: {on} m");
        // ...while ground away from it is untouched.
        assert!((storage.sample_height(20.0, 20.0) - 0.5).abs() < 1e-4);
        // The whole road is one undo step.
        assert!(state.undo());
        assert!(
            (state.terrain_storages["vela://assets/terrain"].sample_height(10.0, 4.0) - 0.5).abs()
                < 1e-4
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_history_browses_back_and_forth() {
        let mut state = EditorState::default();
        state.scene.create_entity("First".to_owned());
        state.checkpoint();
        state.scene.create_entity("Second".to_owned());
        state.checkpoint();
        state.scene.create_entity("Third".to_owned());
        assert_eq!(state.undo_stack.len(), 2);
        let now = state.scene.entities.len();
        // Step 0 is the oldest state.
        state.go_to_history_step(0);
        assert_eq!(state.scene.entities.len(), now - 2);
        assert_eq!(state.redo_stack.len(), 2);
        // And forward again to the present.
        state.go_to_history_step(2);
        assert_eq!(state.scene.entities.len(), now);
    }

    #[test]
    fn a_favorite_jump_expands_the_folder_and_its_ancestors() {
        let mut state = EditorState::default();
        state.reveal_asset_dir("assets/models/hero");
        assert_eq!(
            state
                .expanded_asset_dirs
                .iter()
                .cloned()
                .collect::<Vec<_>>(),
            vec![
                "assets".to_owned(),
                "assets/models".to_owned(),
                "assets/models/hero".to_owned()
            ]
        );
        // The project root collapses everything.
        state.reveal_asset_dir("");
        assert!(state.expanded_asset_dirs.is_empty());
    }

    #[test]
    fn the_hot_reload_poller_reports_changed_project_files() {
        let root = std::env::temp_dir().join(format!(
            "cubes-hot-reload-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let project = vela_core::Project::create(&root, "Hot Reload").unwrap();
        let texture = root.join("assets").join("tone.png");
        std::fs::write(&texture, b"a").unwrap();
        let mut state = EditorState {
            project: Some(project),
            ..EditorState::default()
        };
        // The first poll records the baseline silently.
        state.last_file_poll = Instant::now() - Duration::from_secs(10);
        assert!(state.poll_asset_changes().is_empty());
        // A rewrite is reported once the throttle window has passed.
        std::fs::write(&texture, b"bb").unwrap();
        state.last_file_poll = Instant::now() - Duration::from_secs(10);
        let expected = vela_core::reload::FileChange::Changed(texture.canonicalize().unwrap());
        assert_eq!(state.poll_asset_changes(), vec![expected]);
        // Inside the window nothing is scanned at all.
        std::fs::write(&texture, b"ccc").unwrap();
        assert!(state.poll_asset_changes().is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_animation_timeline_adds_and_removes_keyframes() {
        let mut state = EditorState::default();
        let id = state.scene.create_entity("Crate".to_owned());
        state.select_only(id);
        state.add_component(ComponentKind::Animation);
        assert!(state.animation_snapshot().is_some());

        state.set_animation_time(0.5);
        state.add_animation_keyframe(AnimationProperty::Position);
        let component = state.animation_snapshot().expect("animation");
        let clip = component.active_clip().expect("clip");
        assert_eq!(clip.tracks.len(), 1);
        assert_eq!(clip.tracks[0].keyframes.len(), 1);
        assert!((clip.tracks[0].keyframes[0].time - 0.5).abs() < 1.0e-6);

        state.select_animation_track(0);
        state.select_animation_keyframe(0);
        state.remove_animation_keyframe();
        let component = state.animation_snapshot().expect("animation");
        assert_eq!(
            component.active_clip().expect("clip").tracks[0]
                .keyframes
                .len(),
            0
        );
    }

    #[test]
    fn scrubbing_the_timeline_moves_the_entity() {
        let mut state = EditorState::default();
        let id = state.scene.create_entity("Crate".to_owned());
        state.select_only(id);
        state.add_component(ComponentKind::Animation);
        let mut component = state.animation_snapshot().expect("animation");
        component.active_clip_mut().expect("clip").duration = 2.0;
        component
            .active_clip_mut()
            .expect("clip")
            .track_mut(AnimationProperty::Position)
            .insert_keyframe(vela_scene::Keyframe::new(0.0, [0.0, 0.0, 0.0]));
        component
            .active_clip_mut()
            .expect("clip")
            .track_mut(AnimationProperty::Position)
            .insert_keyframe(vela_scene::Keyframe::new(2.0, [10.0, 0.0, 0.0]));
        state.set_animation(component);

        state.set_animation_time(1.0);
        let transform = state
            .scene
            .component(id, ComponentKind::Transform)
            .ok()
            .and_then(|component| match component {
                Component::Transform(transform) => Some(*transform),
                _ => None,
            })
            .expect("transform");
        assert!((transform.translation.x - 5.0).abs() < 1.0e-4);
    }

    #[test]
    fn source_lines_are_one_based_and_bounded() {
        let source = "first\n  second  \nthird";
        assert_eq!(source_line(source, 1), Some("first"));
        assert_eq!(source_line(source, 2), Some("second"));
        assert_eq!(source_line(source, 3), Some("third"));
        assert_eq!(source_line(source, 0), None);
        assert_eq!(source_line(source, 4), None);
    }

    #[test]
    fn the_script_editor_reports_the_problems_of_a_broken_script() {
        let mut state = EditorState {
            script_source: "local x = 1\nlocal y = =\n".to_owned(),
            ..EditorState::default()
        };
        state.check_script();
        assert_eq!(state.script_diagnostics.len(), 1);
        assert_eq!(state.script_diagnostics[0].line, 2);

        state.script_source = "function on_start() end\n".to_owned();
        state.check_script();
        assert!(state.script_diagnostics.is_empty());
    }

    #[test]
    fn the_play_camera_looks_up_when_the_look_movement_points_up() {
        let mut state = EditorState {
            terrain_heights: Some((2, 2, vec![819, 819, 819, 819])),
            ..EditorState::default()
        };
        state.set_play_mode(PlayMode::Playing);
        let camera = state
            .play_demo
            .as_ref()
            .expect("the play demo must exist")
            .camera;

        // A positive vertical look movement has to raise the camera, and a negative one
        // has to lower it. The sign of the vertical axis must not be flipped anywhere
        // between the mouse and the camera.
        state.step_play_demo(1.0 / 60.0, 0.0, 0.0, false, false, Vec3::new(0.0, 0.2, 0.0));
        let up = state
            .scene
            .world_transform(camera)
            .unwrap()
            .to_scale_rotation_translation()
            .1
            * Vec3::NEG_Z;
        assert!(up.y > 0.0, "the camera must look up: {up:?}");

        state.step_play_demo(
            1.0 / 60.0,
            0.0,
            0.0,
            false,
            false,
            Vec3::new(0.0, -0.4, 0.0),
        );
        let down = state
            .scene
            .world_transform(camera)
            .unwrap()
            .to_scale_rotation_translation()
            .1
            * Vec3::NEG_Z;
        assert!(down.y < 0.0, "the camera must look down: {down:?}");
    }

    #[test]
    fn play_demo_spawns_player_and_stays_above_the_terrain() {
        let mut state = EditorState::default();
        let camera = state.scene.create_entity("Player Camera".to_owned());
        state
            .scene
            .add_component(
                camera,
                Component::Camera(CameraComponent {
                    controller: CameraControllerMode::FirstPerson,
                    ..CameraComponent::default()
                }),
            )
            .unwrap();
        state
            .scene
            .add_component(camera, Component::Transform(Transform::default()))
            .unwrap();
        state.terrain_heights = Some((2, 2, vec![819, 819, 819, 819]));
        let before = state.scene.entities.len();
        state.set_play_mode(PlayMode::Playing);
        // First-person has no visible proxy entity; the camera itself is the player.
        assert_eq!(state.scene.entities.len(), before);
        let demo = state.play_demo.clone().expect("play demo");
        let start = state
            .scene
            .world_transform(demo.camera)
            .unwrap()
            .w_axis
            .truncate();
        assert!(start.y >= 1.5, "first-person eye height must be applied");
        for _ in 0..120 {
            state.step_play_demo(1.0 / 60.0, 1.0, 0.0, false, false, Vec3::ZERO);
        }
        let end = state
            .scene
            .world_transform(demo.camera)
            .unwrap()
            .w_axis
            .truncate();
        assert!(end.y >= 1.5, "player must not fall through terrain");
        assert!((end - start).length() > 1.0, "player must move with WASD");
        // Jump rises, then gravity brings the eye height back to the ground level.
        state.step_play_demo(1.0 / 60.0, 0.0, 0.0, false, true, Vec3::ZERO);
        let jumped = state.scene.world_transform(demo.camera).unwrap().w_axis.y;
        assert!(jumped > end.y);
        for _ in 0..180 {
            state.step_play_demo(1.0 / 60.0, 0.0, 0.0, false, false, Vec3::ZERO);
        }
        let landed = state.scene.world_transform(demo.camera).unwrap().w_axis.y;
        assert!(landed < jumped);
        state.set_play_mode(PlayMode::Editing);
        assert!(state.play_demo.is_none());
        assert_eq!(state.scene.entities.len(), before);
    }

    #[test]
    fn viewport_fly_moves_along_the_camera_view_directions() {
        let mut camera = EditorCamera::Orbit {
            yaw: 0.0,
            pitch: 0.4,
            distance: 10.0,
        };
        let basis = camera.basis();

        let mut forward_target = Vec3::ZERO;
        camera.fly(&mut forward_target, 1.0, 0.0, 0.0, 0.1, false);
        assert!(forward_target.dot(basis.forward) > 0.0);
        assert!(forward_target.x < 0.0);

        let mut right_target = Vec3::ZERO;
        camera.fly(&mut right_target, 0.0, 1.0, 0.0, 0.1, false);
        assert!(right_target.dot(basis.right) > 0.0);

        let mut up_target = Vec3::ZERO;
        camera.fly(&mut up_target, 0.0, 0.0, 1.0, 0.1, false);
        assert!(up_target.y > 0.0);

        let mut slow_target = Vec3::ZERO;
        let mut fast_target = Vec3::ZERO;
        camera.fly(&mut slow_target, 1.0, 0.0, 0.0, 0.1, false);
        camera.fly(&mut fast_target, 1.0, 0.0, 0.0, 0.1, true);
        assert!(fast_target.length() > slow_target.length());
    }

    #[test]
    fn camera_basis_is_orthonormal_and_right_handed() {
        let camera = EditorCamera::Orbit {
            yaw: 0.72,
            pitch: 0.48,
            distance: 10.0,
        };
        let basis = camera.basis();
        assert!((basis.forward.length() - 1.0).abs() < 1e-5);
        assert!((basis.right.length() - 1.0).abs() < 1e-5);
        assert!((basis.up.length() - 1.0).abs() < 1e-5);
        assert!(basis.forward.dot(basis.right).abs() < 1e-5);
        assert!(basis.forward.dot(basis.up).abs() < 1e-5);
        assert!(basis.right.dot(basis.up).abs() < 1e-5);
        assert!((basis.right.cross(basis.forward).dot(basis.up) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn viewport_pan_moves_along_the_camera_right_and_up_axes() {
        let mut camera = EditorCamera::Orbit {
            yaw: 0.0,
            pitch: 0.0,
            distance: 10.0,
        };
        let basis = camera.basis();

        let mut target = Vec3::ZERO;
        camera.pan(&mut target, 10.0, 0.0);
        assert!(target.dot(basis.right) < 0.0);

        let mut target = Vec3::ZERO;
        camera.pan(&mut target, 0.0, 10.0);
        assert!(target.dot(basis.up) > 0.0);
    }

    #[test]
    fn ctrl_and_shift_selection_use_one_primary_and_a_full_set() {
        let mut state = EditorState::default();
        let ids: Vec<EntityId> = state.scene.entities.keys().copied().collect();
        let first = ids[0];
        let second = ids[1];
        let third = ids[2];

        state.select_only(first);
        assert_eq!(state.selection_ids(), vec![first]);
        state.toggle_selected(second);
        assert_eq!(state.selected_count(), 2);
        assert_eq!(state.selected, Some(second));
        state.toggle_selected(second);
        assert_eq!(state.selection_ids(), vec![first]);

        state.select_range_to(third, &ids);
        assert_eq!(state.selected_count(), 3);
        assert_eq!(state.selected, Some(third));
        assert_eq!(
            state.selected_ids.iter().copied().collect::<Vec<_>>(),
            ids[..3]
        );
    }

    #[test]
    fn rename_selection_uses_one_undo_checkpoint() {
        let mut state = EditorState::default();
        let ids: Vec<EntityId> = state.scene.entities.keys().copied().take(2).collect();
        state.selected_ids = ids.iter().copied().collect();
        state.selected = Some(ids[0]);
        let before = state.undo_stack.len();

        state.rename_selection("Renamed".to_owned());

        assert_eq!(state.undo_stack.len(), before + 1);
        for id in &ids {
            assert_eq!(state.scene.entity(*id).unwrap().name, "Renamed");
        }
        assert!(state.undo());
        for id in &ids {
            assert_ne!(state.scene.entity(*id).unwrap().name, "Renamed");
        }
    }

    #[test]
    fn delete_and_duplicate_selection_use_one_checkpoint_each() {
        let mut state = EditorState::default();
        let ids: Vec<EntityId> = state.scene.entities.keys().copied().take(2).collect();
        state.selected_ids = ids.iter().copied().collect();
        state.selected = Some(ids[0]);
        let before = state.undo_stack.len();

        state.delete_selected();
        assert_eq!(state.undo_stack.len(), before + 1);
        assert_eq!(state.scene.entities.len(), 2);
        assert!(state.selected_ids.is_empty());
        assert!(state.undo());
        assert_eq!(state.scene.entities.len(), 4);

        state.selected_ids = ids.iter().copied().collect();
        state.selected = Some(ids[0]);
        state.duplicate_selected();
        assert_eq!(state.undo_stack.len(), before + 1);
        assert_eq!(state.scene.entities.len(), 6);
        assert_eq!(state.selected_count(), 2);
    }

    #[test]
    fn reparent_selection_validates_before_checkpointing() {
        let mut state = EditorState::default();
        let ids: Vec<EntityId> = state.scene.entities.keys().copied().collect();
        let child = ids[3];
        let parent = ids[2];
        state.select_only(child);
        let before = state.undo_stack.len();

        assert!(state.reparent_selected(Some(child)).is_err());
        assert_eq!(state.undo_stack.len(), before);
        assert_eq!(state.scene.entity(child).unwrap().parent, None);

        state.reparent_selected(Some(parent)).unwrap();
        assert_eq!(state.undo_stack.len(), before + 1);
        assert_eq!(state.scene.entity(child).unwrap().parent, Some(parent));
        assert!(state.undo());
        assert_eq!(state.scene.entity(child).unwrap().parent, None);
    }

    fn state_with_roots(names: &[&str]) -> (EditorState, Vec<EntityId>) {
        let mut state = EditorState {
            scene: Scene::default(),
            ..EditorState::default()
        };
        let ids = names
            .iter()
            .map(|name| state.scene.create_entity(*name))
            .collect();
        (state, ids)
    }

    fn add_mesh(state: &mut EditorState, id: EntityId, primitive: PrimitiveKind) {
        state
            .scene
            .add_component(
                id,
                Component::Mesh(MeshComponent {
                    primitive,
                    ..MeshComponent::default()
                }),
            )
            .expect("mesh component");
    }

    #[test]
    fn name_prefix_token_splits_on_the_first_separator() {
        assert_eq!(name_prefix_token("Rock_03").as_deref(), Some("Rock"));
        assert_eq!(name_prefix_token("Rock-03").as_deref(), Some("Rock"));
        assert_eq!(name_prefix_token("Rock/03").as_deref(), Some("Rock"));
        assert_eq!(name_prefix_token("Rock 03").as_deref(), Some("Rock"));
        assert_eq!(name_prefix_token("Tree_Pine_2").as_deref(), Some("Tree"));
        assert_eq!(name_prefix_token("A_B").as_deref(), Some("A"));
        // No separator (or a leading one) falls back to the type rule.
        assert_eq!(name_prefix_token("Rock"), None);
        assert_eq!(name_prefix_token("_Rock"), None);
        assert_eq!(name_prefix_token(""), None);
    }

    #[test]
    fn group_by_prefix_groups_roots_deterministically_without_losing_entities() {
        let (mut state, ids) = state_with_roots(&[
            "Rock_01",
            "Rock_02",
            "Rock_03",
            "Tree_Pine_1",
            "Tree_Pine_2",
            "Solo",
        ]);
        for id in &ids[..5] {
            add_mesh(&mut state, *id, PrimitiveKind::Cube);
        }
        state
            .scene
            .add_component(ids[5], Component::Camera(CameraComponent::default()))
            .expect("camera component");
        let before = state.undo_stack.len();

        // Nothing selected: all roots are candidates.
        assert_eq!(state.group_selected(GroupingRule::Prefix), 2);
        assert_eq!(state.undo_stack.len(), before + 1, "one checkpoint");
        assert_eq!(
            state.scene.entities.len(),
            8,
            "6 members + 2 groups, none lost"
        );

        let parent_name = |state: &EditorState, id: EntityId| {
            state
                .scene
                .entity(id)
                .unwrap()
                .parent
                .map(|parent| state.scene.entity(parent).unwrap().name.clone())
        };
        for id in &ids[..3] {
            assert_eq!(parent_name(&state, *id).as_deref(), Some("Rock"));
        }
        for id in &ids[3..5] {
            assert_eq!(parent_name(&state, *id).as_deref(), Some("Tree"));
        }
        // Singletons (Solo has no separator and shares no type with
        // another root) stay put and stay reachable.
        assert_eq!(parent_name(&state, ids[5]), None);
        let groups: Vec<EntityId> = state.selected_ids.iter().copied().collect();
        assert_eq!(groups.len(), 2, "the new groups become the selection");
        for group in &groups {
            assert!(entity_is_group_like(state.scene.entity(*group).unwrap()));
        }

        assert!(state.undo());
        assert_eq!(state.scene.entities.len(), 6);
        for id in &ids {
            assert_eq!(
                parent_name(&state, *id),
                None,
                "undo restores the flat roots"
            );
        }
    }

    #[test]
    fn group_by_prefix_only_groups_the_selection() {
        let (mut state, ids) = state_with_roots(&["Rock_1", "Rock_2", "Rock_3"]);
        for id in &ids {
            add_mesh(&mut state, *id, PrimitiveKind::Cube);
        }
        state.selected_ids = ids[..2].iter().copied().collect();
        state.selected = Some(ids[0]);

        assert_eq!(state.group_selected(GroupingRule::Prefix), 1);
        assert_eq!(state.scene.entity(ids[0]).unwrap().parent, state.selected);
        assert_eq!(
            state.scene.entity(ids[2]).unwrap().parent,
            None,
            "unselected roots are not candidates"
        );
    }

    #[test]
    fn group_by_prefix_with_only_singletons_takes_no_checkpoint() {
        let (mut state, ids) = state_with_roots(&["Alpha_1", "Beta_2"]);
        let before = state.undo_stack.len();

        assert_eq!(state.group_selected(GroupingRule::Prefix), 0);
        assert_eq!(state.undo_stack.len(), before);
        for id in &ids {
            assert_eq!(state.scene.entity(*id).unwrap().parent, None);
        }
    }

    #[test]
    fn group_by_type_uses_the_priority_kinds() {
        let (mut state, ids) = state_with_roots(&["A", "B", "Sun", "Moon", "Cam"]);
        add_mesh(&mut state, ids[0], PrimitiveKind::Cube);
        add_mesh(&mut state, ids[1], PrimitiveKind::Sphere);
        for id in &ids[2..4] {
            state
                .scene
                .add_component(*id, Component::Light(LightComponent::default()))
                .expect("light component");
        }
        state
            .scene
            .add_component(ids[4], Component::Camera(CameraComponent::default()))
            .expect("camera component");

        assert_eq!(state.group_selected(GroupingRule::Type), 2);
        let parent_name = |state: &EditorState, id: EntityId| {
            state
                .scene
                .entity(id)
                .unwrap()
                .parent
                .map(|parent| state.scene.entity(parent).unwrap().name.clone())
        };
        assert_eq!(parent_name(&state, ids[0]).as_deref(), Some("Meshes"));
        assert_eq!(parent_name(&state, ids[1]).as_deref(), Some("Meshes"));
        assert_eq!(parent_name(&state, ids[2]).as_deref(), Some("Lights"));
        assert_eq!(parent_name(&state, ids[3]).as_deref(), Some("Lights"));
        assert_eq!(
            parent_name(&state, ids[4]),
            None,
            "a lone camera stays a root"
        );
    }

    #[test]
    fn ungroup_lifts_children_deletes_the_group_and_undoes_as_one_step() {
        let mut state = EditorState {
            scene: Scene::default(),
            ..EditorState::default()
        };
        let group = state.scene.create_entity("Rock");
        let child_a = state
            .scene
            .create_entity_with_parent("Rock_01", group)
            .expect("child");
        let child_b = state
            .scene
            .create_entity_with_parent("Rock_02", group)
            .expect("child");
        add_mesh(&mut state, child_a, PrimitiveKind::Cube);
        add_mesh(&mut state, child_b, PrimitiveKind::Cube);
        state.select_only(group);
        let before = state.undo_stack.len();

        assert_eq!(state.ungroup_selected(), 1);
        assert_eq!(state.undo_stack.len(), before + 1);
        assert_eq!(state.scene.entities.len(), 2);
        assert!(state.scene.entity(group).is_err());
        assert_eq!(state.scene.entity(child_a).unwrap().parent, None);
        assert_eq!(state.scene.entity(child_b).unwrap().parent, None);

        assert!(state.undo());
        assert_eq!(state.scene.entities.len(), 3);
        assert_eq!(state.scene.entity(child_a).unwrap().parent, Some(group));
    }

    #[test]
    fn ungroup_without_a_selected_group_is_a_no_op() {
        let (mut state, ids) = state_with_roots(&["Meshy"]);
        add_mesh(&mut state, ids[0], PrimitiveKind::Cube);
        state.select_only(ids[0]);
        let before = state.undo_stack.len();

        assert_eq!(state.ungroup_selected(), 0);
        assert_eq!(state.undo_stack.len(), before);
        assert_eq!(state.scene.entities.len(), 1);
    }

    #[test]
    fn outliner_expansion_persists_pruned_and_round_trips() {
        let root = std::env::temp_dir().join(format!(
            "vela-outliner-persist-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let project = Project::create(&root, "Persist").expect("project");
        let key = outliner_key(project.paths().root(), &project.manifest().main_scene);

        let mut state = EditorState {
            scene: Scene::default(),
            ..EditorState::default()
        };
        let parent = state.scene.create_entity("Parent");
        let child = state
            .scene
            .create_entity_with_parent("Child", parent)
            .expect("child");
        state.project = Some(project);
        // A stale id from a previous life of the scene rides along.
        state
            .preferences
            .expanded_by_project
            .insert(key.clone(), vec![parent.raw(), 999_999, child.raw()]);

        state.restore_outliner_expansion();
        assert_eq!(state.expanded_entities, BTreeSet::from([parent, child]));
        assert_eq!(
            state.preferences.expanded_by_project.get(&key),
            Some(&vec![parent.raw(), child.raw()]),
            "restore prunes the stored map"
        );

        state.set_outliner_expanded(child, false);
        assert_eq!(
            state.preferences.expanded_by_project.get(&key),
            Some(&vec![parent.raw()])
        );

        let path = root.join("prefs.json");
        state.preferences.save_to(&path).unwrap();
        let loaded = EditorPreferences::load_from(&path).unwrap();
        assert_eq!(
            loaded.expanded_by_project.get(&key),
            Some(&vec![parent.raw()]),
            "expansion survives a preferences round trip"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scene_summary_counts_a_fixture_scene_by_kind() {
        let mut scene = Scene {
            name: "Fixture".to_owned(),
            ..Scene::default()
        };
        let cube = scene.create_entity("Cube");
        scene
            .add_component(
                cube,
                Component::Mesh(MeshComponent {
                    primitive: PrimitiveKind::Cube,
                    ..MeshComponent::default()
                }),
            )
            .expect("mesh");
        let terrain = scene.create_entity("Island");
        scene
            .add_component(
                terrain,
                Component::Mesh(MeshComponent {
                    primitive: PrimitiveKind::Terrain,
                    ..MeshComponent::default()
                }),
            )
            .expect("terrain");
        let light = scene.create_entity("Sun");
        scene
            .add_component(light, Component::Light(LightComponent::default()))
            .expect("light");
        let camera = scene.create_entity("Cam");
        scene
            .add_component(camera, Component::Camera(CameraComponent::default()))
            .expect("camera");
        let particles = scene.create_entity("Motes");
        scene
            .add_component(
                particles,
                Component::Particles(vela_scene::ParticleEmitterComponent::default()),
            )
            .expect("particles");
        scene.create_entity("Empty");

        let mut custom = vela_scene::artistic_presets()[0].1;
        custom.fog_density = 0.123;
        scene.environment = Some(custom);
        let summary = summarize_scene(&scene);
        assert_eq!(summary.name, "Fixture");
        assert_eq!(summary.entities, 6);
        assert_eq!(summary.meshes, 1);
        assert_eq!(summary.terrains, 1);
        assert_eq!(summary.lights, 1);
        assert_eq!(summary.cameras, 1);
        assert_eq!(summary.particles, 1);
        assert_eq!(summary.environment_label, "Custom sky");

        scene.environment = Some(vela_scene::artistic_presets()[1].1);
        assert_eq!(
            summarize_scene(&scene).environment_label,
            vela_scene::artistic_presets()[1].0
        );
    }

    #[test]
    fn scene_summary_cache_reflects_in_place_edits() {
        let mut state = EditorState {
            scene: Scene::default(),
            ..EditorState::default()
        };
        state.scene.create_entity("Only");
        assert_eq!(state.scene_summary().entities, 1);
        assert_eq!(state.scene_summary().cameras, 0);

        let id = state.scene.entities.keys().next().copied().unwrap();
        state
            .scene
            .add_component(id, Component::Camera(CameraComponent::default()))
            .expect("camera");
        assert_eq!(
            state.scene_summary().cameras,
            1,
            "content edits bust the cache"
        );
    }

    #[test]
    fn single_entity_flags_leave_the_rest_of_the_selection_alone() {
        let (mut state, ids) = state_with_roots(&["A", "B"]);
        state.selected_ids = ids.iter().copied().collect();
        state.selected = Some(ids[0]);
        let before = state.undo_stack.len();

        state.set_entity_flags_for(ids[1], false, true);
        assert_eq!(state.undo_stack.len(), before + 1);
        assert!(state.scene.entity(ids[0]).unwrap().visible);
        assert!(!state.scene.entity(ids[0]).unwrap().locked);
        assert!(!state.scene.entity(ids[1]).unwrap().visible);
        assert!(state.scene.entity(ids[1]).unwrap().locked);

        state.set_entity_flags_for(ids[1], false, true);
        assert_eq!(
            state.undo_stack.len(),
            before + 1,
            "no change, no checkpoint"
        );
    }

    #[test]
    fn inspector_edits_apply_to_the_whole_selection_with_one_checkpoint() {
        let mut state = EditorState::default();
        let ids: Vec<EntityId> = state
            .scene
            .entities
            .values()
            .filter(|entity| entity.components.contains_key(&ComponentKind::Material))
            .map(|entity| entity.id)
            .take(2)
            .collect();
        assert_eq!(ids.len(), 2);
        state.selected_ids = ids.iter().copied().collect();
        state.selected = Some(ids[0]);
        let original: Vec<f32> = ids
            .iter()
            .map(
                |id| match state.scene.component(*id, ComponentKind::Material) {
                    Ok(Component::Material(material)) => material.roughness,
                    _ => -1.0,
                },
            )
            .collect();
        let before = state.undo_stack.len();

        state.set_material(MaterialComponent {
            roughness: 0.9,
            ..MaterialComponent::default()
        });

        assert_eq!(state.undo_stack.len(), before + 1);
        for id in &ids {
            let roughness = match state.scene.component(*id, ComponentKind::Material) {
                Ok(Component::Material(material)) => material.roughness,
                _ => -1.0,
            };
            assert_eq!(roughness, 0.9);
        }
        assert!(state.undo());
        for (id, original) in ids.iter().zip(original) {
            let roughness = match state.scene.component(*id, ComponentKind::Material) {
                Ok(Component::Material(material)) => material.roughness,
                _ => -1.0,
            };
            assert_eq!(roughness, original);
        }
    }

    #[test]
    fn gizmo_drag_moves_every_selected_entity_by_the_same_delta() {
        let mut state = EditorState::default();
        let ids: Vec<EntityId> = state.scene.entities.keys().copied().take(2).collect();
        state.selected_ids = ids.iter().copied().collect();
        state.selected = Some(ids[0]);
        let starts = state.selection_transform_snapshots();
        state.checkpoint();
        let drag = GizmoDrag {
            tool: TransformTool::Translate,
            axis: GizmoAxis::X,
            start_transform: starts[0].1,
            start_transforms: starts.clone(),
            start_pointer: egui::Pos2::ZERO,
        };

        state.apply_gizmo_drag(drag, 1.5, 0.0);

        for (id, start) in &starts {
            let current = state.transform_snapshot_for(*id).unwrap();
            assert!((current.translation[0] - start.translation[0] - 1.5).abs() < 0.001);
        }
    }

    #[test]
    fn mixed_properties_reports_values_that_differ_across_selection() {
        use crate::properties::PropertyKey as K;

        let mut state = EditorState::default();
        let first = state.scene.create_entity("First");
        let second = state.scene.create_entity("Second");
        let ids = [first, second];
        state.selected_ids = ids.into_iter().collect();
        state.selected = Some(first);
        assert!(state.mixed_properties().is_empty());

        if let Some(Component::Transform(transform)) = state
            .scene
            .entity_mut(ids[1])
            .unwrap()
            .components
            .get_mut(&ComponentKind::Transform)
        {
            transform.translation.x = 7.0;
        }
        let mixed = state.mixed_properties();
        assert!(mixed.contains(&K::Position));
        assert!(!mixed.contains(&K::Rotation));
    }

    #[test]
    fn locked_nodes_are_protected_from_inspector_and_gizmo_edits() {
        let mut state = EditorState::default();
        let ids: Vec<EntityId> = state
            .scene
            .entities
            .values()
            .filter(|entity| entity.components.contains_key(&ComponentKind::Material))
            .map(|entity| entity.id)
            .take(2)
            .collect();
        assert_eq!(ids.len(), 2);
        state.selected_ids = ids.iter().copied().collect();
        state.selected = Some(ids[0]);
        state.scene.entity_mut(ids[1]).unwrap().locked = true;
        let original_locked_roughness = match state.scene.component(ids[1], ComponentKind::Material)
        {
            Ok(Component::Material(material)) => material.roughness,
            _ => -1.0,
        };

        state.set_material(MaterialComponent {
            roughness: 0.9,
            ..MaterialComponent::default()
        });
        let roughness = |id| match state.scene.component(id, ComponentKind::Material) {
            Ok(Component::Material(material)) => material.roughness,
            _ => -1.0,
        };
        assert_eq!(roughness(ids[0]), 0.9);
        assert_eq!(roughness(ids[1]), original_locked_roughness);

        let starts = state.selection_transform_snapshots();
        let drag = GizmoDrag {
            tool: TransformTool::Translate,
            axis: GizmoAxis::X,
            start_transform: starts[0].1,
            start_transforms: starts.clone(),
            start_pointer: egui::Pos2::ZERO,
        };
        state.apply_gizmo_drag(drag, 1.0, 0.0);
        let translation_x = |id| match state.scene.component(id, ComponentKind::Transform) {
            Ok(Component::Transform(transform)) => transform.translation.x,
            _ => f32::NAN,
        };
        assert!((translation_x(ids[0]) - starts[0].1.translation[0] - 1.0).abs() < 0.001);
        assert!((translation_x(ids[1]) - starts[1].1.translation[0]).abs() < 0.001);
    }

    #[test]
    fn property_revert_restores_defaults_with_one_checkpoint() {
        use crate::properties::PropertyKey as K;

        let mut state = EditorState::default();
        let id = *state.scene.entities.keys().next().unwrap();
        state.select_only(id);
        let before = state.undo_stack.len();

        state.scene.entity_mut(id).unwrap().visible = false;
        assert!(state.property_is_modified(K::Visible));
        state.revert_property(K::Visible);
        assert!(state.scene.entity(id).unwrap().visible);
        assert_eq!(state.undo_stack.len(), before + 1);
        assert!(state.undo());
        assert!(!state.scene.entity(id).unwrap().visible);

        let default = Transform::default();
        if let Some(Component::Transform(transform)) = state
            .scene
            .entity_mut(id)
            .unwrap()
            .components
            .get_mut(&ComponentKind::Transform)
        {
            transform.scale = Vec3::splat(4.0);
        }
        assert!(state.property_is_modified(K::Scale));
        let before = state.undo_stack.len();
        state.revert_property(K::Scale);
        let scale = match state
            .scene
            .entity(id)
            .unwrap()
            .components
            .get(&ComponentKind::Transform)
        {
            Some(Component::Transform(transform)) => transform.scale,
            _ => Vec3::ZERO,
        };
        assert_eq!(scale, default.scale);
        assert_eq!(state.undo_stack.len(), before + 1);
    }

    #[test]
    fn world_property_revert_uses_default_environment() {
        use crate::properties::PropertyKey as K;

        let mut state = EditorState::default();
        let mut environment = state.scene.effective_environment();
        environment.exposure = 3.0;
        state.scene.environment = Some(environment);
        let id = *state.scene.entities.keys().next().unwrap();
        state.select_only(id);
        assert!(state.property_is_modified(K::Exposure));

        state.revert_property(K::Exposure);
        assert_eq!(state.scene.environment.unwrap().exposure, 1.0);
        assert!(state.undo());
        assert_eq!(state.scene.environment.unwrap().exposure, 3.0);
    }

    #[test]
    fn hierarchy_flags_are_undoable_for_the_whole_selection() {
        let mut state = EditorState::default();
        let ids: Vec<EntityId> = state.scene.entities.keys().copied().take(2).collect();
        state.selected_ids = ids.iter().copied().collect();
        state.selected = Some(ids[0]);
        let before = state.undo_stack.len();

        state.set_selection_flags(false, true);
        assert_eq!(state.undo_stack.len(), before + 1);
        for id in &ids {
            let entity = state.scene.entity(*id).unwrap();
            assert!(!entity.visible);
            assert!(entity.locked);
        }
        assert!(state.undo());
        for id in &ids {
            assert!(state.scene.entity(*id).unwrap().visible);
        }
    }

    #[test]
    fn environment_snapshot_does_not_convert_legacy_scenes() {
        let mut state = EditorState::default();
        state.scene.environment = None;

        assert!(state.uses_legacy_environment());
        assert_eq!(
            state.environment_snapshot(),
            state.scene.effective_environment()
        );
        assert!(state.scene.environment.is_none());
    }

    #[test]
    fn explicit_environment_is_undoable() {
        let mut state = EditorState::default();
        state.scene.environment = None;
        state.dirty = false;

        state.set_environment(WorldEnvironment::default());

        assert!(state.dirty);
        assert!(!state.uses_legacy_environment());
        assert!(state.can_undo());
        assert!(state.undo());
        assert!(state.uses_legacy_environment());
    }

    #[test]
    fn continuous_environment_edits_create_one_undo_checkpoint() {
        let mut state = EditorState::default();
        state.scene.environment = None;
        state.dirty = false;

        let first = WorldEnvironment {
            exposure: 1.25,
            ..WorldEnvironment::default()
        };
        let second = WorldEnvironment {
            exposure: 1.5,
            ..first
        };
        state.begin_environment_edit();
        state.update_environment(first);
        state.update_environment(second);
        state.end_environment_edit();

        assert_eq!(state.undo_stack.len(), 1);
        assert!(state.undo());
        assert!(state.uses_legacy_environment());
    }

    #[test]
    fn non_drag_environment_updates_are_still_undoable() {
        let mut state = EditorState::default();
        state.scene.environment = None;
        state.dirty = false;

        let environment = WorldEnvironment {
            exposure: 1.25,
            ..WorldEnvironment::default()
        };
        state.update_environment(environment);

        assert!(state.can_undo());
        assert!(state.undo());
        assert!(state.uses_legacy_environment());
    }

    #[test]
    fn stopping_play_restores_the_edited_scene() {
        let mut state = EditorState::default();
        let id = EntityId(1);
        state.scene.entity_mut(id).unwrap().name = "Before play".to_owned();

        state.set_play_mode(PlayMode::Playing);
        state.scene.entity_mut(id).unwrap().name = "Preview".to_owned();
        state.set_play_mode(PlayMode::Editing);

        assert_eq!(state.scene.entity(id).unwrap().name, "Before play");
        assert!(state.play_backup.is_none());
    }

    #[test]
    fn dragging_down_moves_orbit_camera_above_the_target() {
        let mut camera = EditorCamera::default();
        let before = camera.position(Vec3::ZERO).y;
        camera.orbit(0.0, 0.1, 0.0);
        assert!(camera.position(Vec3::ZERO).y > before);
    }

    #[test]
    fn wheel_zoom_changes_the_orbit_distance_in_the_expected_direction() {
        let mut camera = EditorCamera::default();
        let EditorCamera::Orbit { distance, .. } = camera;
        let before = distance;
        // Wheel up (positive scroll delta) zooms in, wheel down zooms out.
        camera.zoom(1.0);
        let EditorCamera::Orbit { distance, .. } = camera;
        assert!(distance < before);
        let zoomed_in = distance;
        camera.zoom(-1.0);
        let EditorCamera::Orbit { distance, .. } = camera;
        assert!(distance > zoomed_in);
    }

    #[test]
    fn clicking_viewport_center_selects_an_object() {
        let mut state = EditorState::default();
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        assert!(state.pick_entity(viewport.center(), viewport).is_some());
    }

    #[test]
    fn picking_uses_the_renderer_projection_for_off_center_objects() {
        let mut state = EditorState::default();
        let viewport =
            egui::Rect::from_min_size(egui::Pos2::new(270.0, 42.0), egui::vec2(690.0, 578.0));
        let cube = selected_cube(&state);
        state.scene.entity_mut(cube).unwrap().components.insert(
            ComponentKind::Transform,
            Component::Transform(Transform {
                translation: Vec3::new(2.5, 0.25, -1.0),
                ..Transform::default()
            }),
        );
        let screen = project_world_point(&state, Vec3::new(2.5, 0.25, -1.0), viewport);

        assert!(screen.distance(viewport.center()) > 20.0);
        assert_eq!(state.pick_entity(screen, viewport), Some(cube));
    }

    #[test]
    fn a_small_near_miss_selects_the_near_object_instead_of_the_ground() {
        let mut state = EditorState::default();
        let viewport =
            egui::Rect::from_min_size(egui::Pos2::new(270.0, 42.0), egui::vec2(690.0, 578.0));
        let cube = selected_cube(&state);
        let world = state.scene.world_transform(cube).unwrap();
        let hull = projected_hull(
            &world,
            LocalBounds::primitive(PrimitiveKind::Cube),
            &state.editor_camera(),
            viewport,
        )
        .unwrap();
        let click = point_outside_hull(&hull, 4.0);

        assert!(point_polygon_distance(click, &hull) > 0.0);
        assert_eq!(state.pick_entity(click, viewport), Some(cube));
    }

    #[test]
    fn clicking_empty_space_clears_the_viewport_selection() {
        let mut state = EditorState::default();
        let viewport =
            egui::Rect::from_min_size(egui::Pos2::new(270.0, 42.0), egui::vec2(690.0, 578.0));
        state.selected = Some(selected_cube(&state));

        assert_eq!(state.pick_entity(viewport.left_top(), viewport), None);
        assert_eq!(state.selected, None);
    }

    #[test]
    fn imported_asset_bounds_are_used_for_viewport_picking() {
        let mut state = EditorState::default();
        let viewport =
            egui::Rect::from_min_size(egui::Pos2::new(270.0, 42.0), egui::vec2(690.0, 578.0));
        let cube = selected_cube(&state);
        if let Ok(Component::Mesh(mesh)) = state.scene.component_mut(cube, ComponentKind::Mesh) {
            mesh.asset = Some("assets/offset.glb".to_owned());
        }
        state.set_asset_bounds(
            "assets/offset.glb",
            Vec3::new(8.0, 0.0, 8.0),
            Vec3::new(10.0, 2.0, 10.0),
        );
        let screen = project_world_point(&state, Vec3::new(9.0, 1.0, 9.0), viewport);

        assert_eq!(state.pick_entity(screen, viewport), Some(cube));
    }

    #[test]
    fn viewport_press_tracks_the_original_click_position() {
        let mut state = EditorState::default();
        let press = egui::Pos2::new(12.0, 34.0);

        state.begin_viewport_press(press);
        assert!(state.viewport_press_active());
        assert_eq!(state.finish_viewport_press(), Some((press, false)));
        assert!(!state.viewport_press_active());
    }

    #[test]
    fn viewport_pointer_motion_crosses_the_drag_threshold() {
        let mut state = EditorState::default();
        let press = egui::Pos2::new(12.0, 34.0);

        state.begin_viewport_press(press);
        assert!(!state.update_viewport_pointer(press + egui::vec2(3.0, 0.0)));
        assert!(state.update_viewport_pointer(press + egui::vec2(5.0, 0.0)));
        assert_eq!(state.finish_viewport_press(), Some((press, true)));
    }

    #[test]
    fn snapping_rounds_gizmo_drags_to_the_grid_and_the_angle_step() {
        let mut state = EditorState::default();
        let id = state.scene.create_entity("Crate".to_owned());
        state.select_only(id);
        let start = state.selected_transform_snapshot().unwrap();
        let translate = GizmoDrag {
            tool: TransformTool::Translate,
            axis: GizmoAxis::X,
            start_transform: start,
            start_transforms: vec![(id, start)],
            start_pointer: egui::Pos2::ZERO,
        };
        // Without snapping the raw delta applies.
        state.apply_gizmo_drag(translate.clone(), 0.7, 0.0);
        let moved = state.selected_transform_snapshot().unwrap();
        assert!((moved.translation[0] - 0.7).abs() < 1e-4, "{moved:?}");
        // With a 0.5 m grid it rounds to the nearest step.
        state.transform_snap = true;
        state.snap_translation_m = 0.5;
        state.apply_gizmo_drag(translate.clone(), 0.7, 0.0);
        let moved = state.selected_transform_snapshot().unwrap();
        assert!((moved.translation[0] - 0.5).abs() < 1e-4, "{moved:?}");
        // Rotation snaps to its own 15 degree step.
        let rotate = GizmoDrag {
            tool: TransformTool::Rotate,
            ..translate
        };
        state.apply_gizmo_drag(rotate, 0.0, 20f32.to_radians());
        let moved = state.selected_transform_snapshot().unwrap();
        assert!((moved.rotation_degrees[0] - 15.0).abs() < 1e-3, "{moved:?}");
    }

    fn selected_cube(state: &EditorState) -> EntityId {
        state
            .scene
            .entities
            .values()
            .find(|entity| {
                entity
                    .components
                    .get(&ComponentKind::Mesh)
                    .is_some_and(|component| {
                        matches!(component, Component::Mesh(mesh) if mesh.primitive == PrimitiveKind::Cube)
                    })
            })
            .map(|entity| entity.id)
            .unwrap()
    }

    fn project_world_point(state: &EditorState, point: Vec3, viewport: egui::Rect) -> egui::Pos2 {
        let camera = state.editor_camera();
        let clip = camera.view_projection(viewport.width() / viewport.height()) * point.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        egui::Pos2::new(
            viewport.min.x + (ndc.x + 1.0) * 0.5 * viewport.width(),
            viewport.min.y + (1.0 - ndc.y) * 0.5 * viewport.height(),
        )
    }

    fn point_outside_hull(hull: &[egui::Pos2], distance: f32) -> egui::Pos2 {
        let edge_index = (0..hull.len())
            .max_by(|&a, &b| {
                let a_length = (hull[(a + 1) % hull.len()] - hull[a]).length_sq();
                let b_length = (hull[(b + 1) % hull.len()] - hull[b]).length_sq();
                a_length.total_cmp(&b_length)
            })
            .unwrap_or(0);
        let start = hull[edge_index];
        let end = hull[(edge_index + 1) % hull.len()];
        let segment = end - start;
        let midpoint = start + segment * 0.5;
        let normal = egui::Vec2::new(-segment.y, segment.x).normalized();
        let positive = midpoint + normal * distance;
        let negative = midpoint - normal * distance;
        if point_polygon_distance(positive, hull) > point_polygon_distance(negative, hull) {
            positive
        } else {
            negative
        }
    }

    #[test]
    fn gizmo_translation_moves_the_selected_object() {
        let mut state = EditorState::default();
        state.selected = Some(selected_cube(&state));
        let start = state.selected_transform_snapshot().unwrap();
        let drag = GizmoDrag {
            tool: TransformTool::Translate,
            axis: GizmoAxis::X,
            start_transform: start,
            start_transforms: Vec::new(),
            start_pointer: egui::Pos2::ZERO,
        };
        state.apply_gizmo_drag(drag, 0.5, 0.0);
        assert_eq!(
            state.selected_transform_snapshot().unwrap().translation[0],
            start.translation[0] + 0.5
        );
    }

    #[test]
    fn gizmo_scale_and_rotate_change_the_selected_object() {
        let mut state = EditorState::default();
        state.selected = Some(selected_cube(&state));
        let start = state.selected_transform_snapshot().unwrap();
        state.apply_gizmo_drag(
            GizmoDrag {
                tool: TransformTool::Scale,
                axis: GizmoAxis::X,
                start_transform: start,
                start_transforms: Vec::new(),
                start_pointer: egui::Pos2::ZERO,
            },
            0.5,
            0.0,
        );
        assert_eq!(
            state.selected_transform_snapshot().unwrap().scale[0],
            start.scale[0] + 0.5
        );

        state.apply_gizmo_drag(
            GizmoDrag {
                tool: TransformTool::Rotate,
                axis: GizmoAxis::Y,
                start_transform: start,
                start_transforms: Vec::new(),
                start_pointer: egui::Pos2::ZERO,
            },
            0.0,
            std::f32::consts::FRAC_PI_2,
        );
        assert!(
            (state
                .selected_transform_snapshot()
                .unwrap()
                .rotation_degrees[1]
                - 90.0)
                .abs()
                < 0.01
        );
    }

    #[test]
    fn adding_terrain_spawns_a_scaled_island_with_its_own_material() {
        let mut state = EditorState::default();
        let id = state.add_entity(NewEntityKind::Terrain);
        let entity = state.scene.entity(id).expect("terrain entity exists");
        match entity.components.get(&ComponentKind::Mesh) {
            Some(Component::Mesh(mesh)) => {
                assert_eq!(mesh.primitive, PrimitiveKind::Terrain);
            }
            other => panic!("expected a terrain mesh, got {other:?}"),
        }
        match entity.components.get(&ComponentKind::Transform) {
            Some(Component::Transform(transform)) => {
                assert_eq!(transform.scale, Vec3::splat(40.0));
            }
            other => panic!("expected a transform, got {other:?}"),
        }
        match entity.components.get(&ComponentKind::Material) {
            Some(Component::Material(material)) => {
                assert!(material.base_color[1] > material.base_color[0]);
                assert_eq!(material.roughness, 1.0);
            }
            other => panic!("expected a material, got {other:?}"),
        }
        assert_eq!(state.selected, Some(id));
    }

    #[test]
    fn scattering_rocks_is_deterministic_and_one_undo_step() {
        fn rock_positions(state: &EditorState) -> Vec<Vec3> {
            let mut positions: Vec<Vec3> = state
                .scene
                .entities
                .values()
                .filter(|entity| entity.name == "Rock")
                .filter_map(
                    |entity| match entity.components.get(&ComponentKind::Transform) {
                        Some(Component::Transform(transform)) => Some(transform.translation),
                        _ => None,
                    },
                )
                .collect();
            positions.sort_by(|a, b| {
                a.x.partial_cmp(&b.x)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.z.partial_cmp(&b.z).unwrap_or(std::cmp::Ordering::Equal))
            });
            positions
        }

        let mut first = EditorState::default();
        first.add_entity(NewEntityKind::Terrain);
        let before = first.scene.entities.len();
        assert_eq!(first.scatter_rocks_on_selected_terrain(8, 42), 8);
        assert_eq!(first.scene.entities.len(), before + 8);
        let positions_first = rock_positions(&first);
        assert_eq!(positions_first.len(), 8);
        for position in &positions_first {
            assert!(
                position.x.abs() <= 34.0 && position.z.abs() <= 34.0,
                "{position} off terrain"
            );
            assert!(
                position.y.is_finite() && position.y > 0.0,
                "{position} under terrain"
            );
        }
        // One undo removes the whole batch.
        assert!(first.undo());
        assert_eq!(first.scene.entities.len(), before);
        assert!(first.redo());
        assert_eq!(first.scene.entities.len(), before + 8);

        // Same seed on a fresh scene: same rocks.
        let mut second = EditorState::default();
        second.add_entity(NewEntityKind::Terrain);
        assert_eq!(second.scatter_rocks_on_selected_terrain(8, 42), 8);
        assert_eq!(rock_positions(&second), positions_first);

        // Nothing selected / not terrain: no-op.
        let mut empty = EditorState::default();
        assert_eq!(empty.scatter_rocks_on_selected_terrain(4, 1), 0);
    }

    #[test]
    fn sculpting_raises_the_selected_terrain_and_undoes_as_one_stroke() {
        let mut state = EditorState::default();
        let id = state.add_entity(NewEntityKind::Terrain);
        // A vertical ray over the centre hits the generated surface.
        let hit = state
            .sculpt_ray_hit(id, Vec3::new(0.0, 60.0, 0.0), Vec3::NEG_Y)
            .expect("the downward ray must hit the island");
        assert!(hit.y > 0.0 && hit.y < 30.0, "hit height was {}", hit.y);

        state.checkpoint();
        assert!(state.apply_sculpt_at(id, Vec3::ZERO, 0.05, false));
        let mesh = match state.scene.component(id, ComponentKind::Mesh) {
            Ok(Component::Mesh(mesh)) => mesh,
            _ => panic!("expected the terrain mesh"),
        };
        assert_eq!(mesh.terrain_deltas.len(), 49 * 49);
        let peak_delta = mesh.terrain_deltas.iter().copied().fold(f32::MIN, f32::max);
        assert!(
            peak_delta > 0.04,
            "brush barely moved the centre: {peak_delta}"
        );
        // A smooth dab lowers that peak toward its neighbours.
        assert!(state.apply_sculpt_at(id, Vec3::ZERO, 0.0, true));
        let mesh = match state.scene.component(id, ComponentKind::Mesh) {
            Ok(Component::Mesh(mesh)) => mesh,
            _ => panic!("expected the terrain mesh"),
        };
        let smoothed_peak = mesh.terrain_deltas.iter().copied().fold(f32::MIN, f32::max);
        assert!(
            smoothed_peak < peak_delta,
            "smooth must lower the peak: {smoothed_peak} !< {peak_delta}"
        );

        assert!(state.undo());
        let mesh = match state.scene.component(id, ComponentKind::Mesh) {
            Ok(Component::Mesh(mesh)) => mesh,
            _ => panic!("expected the terrain mesh"),
        };
        assert!(
            mesh.terrain_deltas.is_empty(),
            "undo must restore untouched terrain"
        );
    }

    #[test]
    fn play_ground_samples_region_terrain() {
        let mut state = EditorState::default();
        let mut storage = vela_scene::TerrainStorage::new(1.0, 10.0, -2.0);
        storage.set_vertex(5, 5, 0.5);
        state
            .terrain_storages
            .insert("vela://live".to_owned(), storage);
        let ground = state.ground_height(5.0, 5.0).expect("region ground");
        assert!((ground - 3.0).abs() < 1e-3, "{ground}"); // -2 + 0.5 * 10
        assert!(
            state.ground_height(500.0, 500.0).is_none(),
            "no region and no legacy heightmap there"
        );
    }

    #[test]
    fn region_terrain_is_pickable_in_the_viewport() {
        let mut state = EditorState::default();
        let id = state.scene.create_entity("Terrain");
        state
            .scene
            .add_component(
                id,
                Component::Terrain(vela_scene::TerrainComponent {
                    source: "vela://live".to_owned(),
                    ..Default::default()
                }),
            )
            .unwrap();
        // Flat ground at 10 m (0.5 * 20 m height scale), pre-cached so the
        // pick needs no project.
        let mut storage = vela_scene::TerrainStorage::new(1.0, 20.0, 0.0);
        for x in 0..64 {
            for z in 0..64 {
                storage.set_vertex(x, z, 0.5);
            }
        }
        state
            .terrain_storages
            .insert("vela://live".to_owned(), storage);

        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
        let pointer = project_world_point(&state, Vec3::new(8.0, 10.0, 8.0), viewport);
        assert_eq!(state.pick_at(pointer, viewport), Some(id));
    }

    #[test]
    fn a_region_terrain_stroke_is_one_undoable_saved_step() {
        let root = std::env::temp_dir().join(format!(
            "cubes-region-stroke-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let project = vela_core::Project::create(&root, "Region Stroke").unwrap();
        let scene_path = project
            .paths()
            .resolve_for_write(&project.manifest().main_scene)
            .unwrap();
        let mut state = EditorState {
            project: Some(project),
            ..EditorState::default()
        };
        let mut scene = Scene::default();
        let id = scene.create_entity("Terrain");
        scene
            .add_component(
                id,
                Component::Terrain(vela_scene::TerrainComponent {
                    source: "vela://assets/terrain".to_owned(),
                    ..Default::default()
                }),
            )
            .unwrap();
        scene.save(&scene_path).unwrap();
        state.set_scene(scene);
        state.select_only(id);
        let source = "vela://assets/terrain";

        // Seed a flat region so there is ground to brush, and persist it.
        let mut seeded = vela_scene::TerrainStorage::new(1.0, 20.0, 0.0);
        for x in 0..16 {
            for z in 0..16 {
                seeded.set_vertex(x, z, 0.5);
            }
        }
        state.terrain_storages.insert(source.to_owned(), seeded);
        state.terrain_revisions.insert(source.to_owned(), 1);
        assert!(state.persist_terrain(source));

        state.checkpoint();
        state.terrain_stroke = Some((source.to_owned(), vela_scene::TerrainEdit::default()));
        assert!(state.apply_sculpt_at(id, Vec3::new(8.0, 0.5, 8.0), 0.0025, false));
        state.sculpt_end();
        let raised = state.terrain_storages[source].sample_height(8.0, 8.0);
        assert!(raised > 0.5, "the brush did not raise: {raised}");

        // Undo restores memory and the region files.
        assert!(state.undo());
        assert!((state.terrain_storages[source].sample_height(8.0, 8.0) - 0.5).abs() < 1e-4);
        let disk = vela_scene::TerrainComponent {
            source: source.to_owned(),
            ..Default::default()
        }
        .load_storage(state.project.as_ref().unwrap().paths())
        .unwrap();
        assert!((disk.sample_height(8.0, 8.0) - 0.5).abs() < 1e-4);

        // Redo applies the stroke again.
        assert!(state.redo());
        let again = state.terrain_storages[source].sample_height(8.0, 8.0);
        assert!((again - raised).abs() < 1e-4, "{again} vs {raised}");

        // A layer paint stroke is another undoable, persisted step.
        state.terrain_paint_layer = Some(1);
        state.checkpoint();
        state.terrain_stroke = Some((source.to_owned(), vela_scene::TerrainEdit::default()));
        assert!(state.apply_sculpt_at(id, Vec3::new(8.0, 0.5, 8.0), 0.0025, false));
        state.sculpt_end();
        let painted = state.terrain_storages[source].sample_layers(8.0, 8.0)[1];
        assert!(painted > 0.1, "the layer was not painted: {painted}");
        assert!(state.undo());
        let unpainted = state.terrain_storages[source].sample_layers(8.0, 8.0)[1];
        assert!(unpainted < 1e-5, "undo left {unpainted} of the layer");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scene_render_job_needs_a_project_and_camera() {
        let mut state = EditorState::default();
        assert!(state.scene_render_job(320, 180).is_none());
        assert!(!state.can_queue_scene_render());
        state.add_entity(NewEntityKind::Terrain);
        assert!(
            state.scene_render_job(320, 180).is_none(),
            "terrain alone is not renderable: the full-scene renderer needs a camera"
        );
    }

    #[test]
    fn eroding_the_selected_terrain_is_one_undo_step() {
        let mut state = EditorState::default();
        let id = state.add_entity(NewEntityKind::Terrain);
        // Raise a spike first so erosion has something to move.
        assert!(state.apply_sculpt_at(id, Vec3::ZERO, 0.2, false));
        let peak_before = match state.scene.component(id, ComponentKind::Mesh) {
            Ok(Component::Mesh(mesh)) => {
                vela_scene::effective_heightfield(&mesh.terrain_params(), &mesh.terrain_deltas)
                    .iter()
                    .copied()
                    .fold(f32::MIN, f32::max)
            }
            _ => panic!("terrain mesh"),
        };
        assert!(state.erode_selected_terrain());
        let peak_after = match state.scene.component(id, ComponentKind::Mesh) {
            Ok(Component::Mesh(mesh)) => {
                vela_scene::effective_heightfield(&mesh.terrain_params(), &mesh.terrain_deltas)
                    .iter()
                    .copied()
                    .fold(f32::MIN, f32::max)
            }
            _ => panic!("terrain mesh"),
        };
        assert!(
            peak_after < peak_before,
            "erosion must lower the peak: {peak_before} -> {peak_after}"
        );
        // A cube selection is not terrain: no-op.
        let cube = state.add_entity(NewEntityKind::Cube);
        assert!(!state.erode_selected_terrain());
        let _ = cube;
    }

    #[test]
    fn scattering_trees_plants_trunk_canopy_pairs_deterministically() {
        fn trunk_positions(state: &EditorState) -> Vec<Vec3> {
            let mut positions: Vec<Vec3> = state
                .scene
                .entities
                .values()
                .filter(|entity| entity.name == "Tree Trunk")
                .filter_map(
                    |entity| match entity.components.get(&ComponentKind::Transform) {
                        Some(Component::Transform(transform)) => Some(transform.translation),
                        _ => None,
                    },
                )
                .collect();
            positions.sort_by(|a, b| {
                a.x.partial_cmp(&b.x)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.z.partial_cmp(&b.z).unwrap_or(std::cmp::Ordering::Equal))
            });
            positions
        }

        let mut state = EditorState::default();
        state.add_entity(NewEntityKind::Terrain);
        let before = state.scene.entities.len();
        assert_eq!(state.scatter_trees_on_selected_terrain(6, 99), 6);
        assert_eq!(state.scene.entities.len(), before + 12);
        let trunks = trunk_positions(&state);
        assert_eq!(trunks.len(), 6);
        // Every canopy sits above its trunk's base area.
        let canopies: Vec<Vec3> = state
            .scene
            .entities
            .values()
            .filter(|entity| entity.name == "Tree Canopy")
            .filter_map(
                |entity| match entity.components.get(&ComponentKind::Transform) {
                    Some(Component::Transform(transform)) => Some(transform.translation),
                    _ => None,
                },
            )
            .collect();
        assert_eq!(canopies.len(), 6);
        // Canopies are flagged foliage (sway drives the wind bend and the
        // leaf translucency in the shader); trunks keep the default still.
        let mut canopy_sway = 0;
        let mut trunk_still = 0;
        for entity in state.scene.entities.values() {
            let Some(Component::Material(material)) =
                entity.components.get(&ComponentKind::Material)
            else {
                continue;
            };
            match entity.name.as_str() {
                "Tree Canopy" if material.sway => canopy_sway += 1,
                "Tree Trunk" if !material.sway => trunk_still += 1,
                _ => {}
            }
        }
        assert_eq!(canopy_sway, 6, "every canopy material sways");
        assert_eq!(trunk_still, 6, "every trunk material stays still");
        for canopy in &canopies {
            assert!(
                trunks.iter().any(|trunk| {
                    (trunk.x - canopy.x).abs() < 1e-3
                        && (trunk.z - canopy.z).abs() < 1e-3
                        && canopy.y > trunk.y
                }),
                "canopy without a matching trunk: {canopy}"
            );
        }
        // One undo removes the whole planting.
        assert!(state.undo());
        assert_eq!(state.scene.entities.len(), before);

        // Same seed, same grove.
        let mut again = EditorState::default();
        again.add_entity(NewEntityKind::Terrain);
        assert_eq!(again.scatter_trees_on_selected_terrain(6, 99), 6);
        assert_eq!(trunk_positions(&again), trunks);
    }

    #[test]
    fn making_a_prefab_writes_the_selected_subtree_to_assets() {
        let (root, mut state) = open_drop_test_project("make-prefab");
        let parent = state.scene.create_entity("Pine Tree");
        let _child = state
            .scene
            .create_entity_with_parent("Canopy", parent)
            .unwrap();
        state.select_only(parent);
        let path = state
            .make_prefab_from_selection()
            .expect("a prefab file should be written");
        assert!(
            path.ends_with("assets/prefabs/Pine_Tree.velascene"),
            "{path:?}"
        );
        let loaded = Scene::load(&path).expect("the prefab loads");
        assert_eq!(loaded.entities.len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn undo_and_redo_restore_scene_operations() {
        let mut state = EditorState::default();
        let before = state.scene.entities.len();
        state.checkpoint();
        state.add_entity(NewEntityKind::Cube);
        assert_eq!(state.scene.entities.len(), before + 1);
        assert!(state.undo());
        assert_eq!(state.scene.entities.len(), before);
        assert!(state.redo());
        assert_eq!(state.scene.entities.len(), before + 1);
    }

    fn drop_test_root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "cubes-drop-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    fn open_drop_test_project(label: &str) -> (PathBuf, EditorState) {
        let root = drop_test_root(label);
        let project = Project::create(&root, "Drop Test").unwrap();
        let state = EditorState {
            selected: None,
            project: Some(project),
            ..EditorState::default()
        };
        (root, state)
    }

    #[test]
    fn selection_local_bounds_cover_meshes_and_empty_nodes() {
        let mut state = EditorState::default();
        let mesh = state.scene.create_entity("Mesh".to_owned());
        state
            .scene
            .add_component(mesh, Component::Mesh(MeshComponent::default()))
            .unwrap();
        let empty = state.scene.create_entity("Empty".to_owned());
        state.selected = Some(mesh);
        state.selected_ids.insert(mesh);
        state.selected_ids.insert(empty);

        let bounds = state.selection_local_bounds();
        assert_eq!(bounds.len(), 2);
        assert_eq!(bounds[0].0, mesh);
        assert_eq!(bounds[0].1, Vec3::splat(-1.0));
        assert_eq!(bounds[1].0, empty);
        assert_eq!(bounds[1].2, Vec3::splat(0.25));
    }

    #[test]
    fn console_coalesces_identical_consecutive_messages() {
        let mut state = EditorState::default();
        state.log(LogLevel::Info, "engine ready");
        state.log(LogLevel::Info, "engine ready");
        state.log(LogLevel::Warning, "camera missing");
        state.log(LogLevel::Info, "engine ready");

        assert_eq!(state.logs.len(), 3);
        assert_eq!(state.logs[0].count, 2);
        assert_eq!(state.logs[0].message, "engine ready");
        assert_eq!(state.logs[1].level, LogLevel::Warning);
        assert_eq!(state.logs[2].count, 1);
        state.clear_console();
        assert!(state.logs.is_empty());
    }

    #[test]
    fn profiler_history_keeps_a_fixed_window() {
        let mut state = EditorState::default();
        for index in 0..300 {
            state.record_performance(PerformanceStats {
                frame_time_milliseconds: index as f32,
                ..PerformanceStats::default()
            });
        }
        assert_eq!(state.frame_history.len(), state.frame_history.capacity());
        assert_eq!(state.performance.frame_time_milliseconds, 299.0);
        assert!(
            state
                .frame_history
                .front()
                .is_some_and(|frame| frame.frame_time_milliseconds > 0.0)
        );
    }

    #[test]
    fn project_file_scan_lists_assets_and_reports_changes() {
        let (root, mut state) = open_drop_test_project("scan");
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::write(root.join("assets/logo.png"), b"png").unwrap();

        let summary = state.refresh_asset_database().unwrap();
        assert!(summary.contains("project files"));

        let cache = state
            .assets
            .as_ref()
            .expect("scan should fill the database");
        let paths = cache
            .files()
            .iter()
            .map(|file| file.path.clone())
            .collect::<Vec<_>>();
        assert!(paths.iter().any(|path| path.ends_with("logo.png")));

        // A second scan reports no changes and a new file is reported as added.
        let summary = state.refresh_asset_database().unwrap();
        assert!(summary.contains("0 added"));
        std::fs::write(root.join("assets/second.png"), b"png2").unwrap();
        let summary = state.refresh_asset_database().unwrap();
        assert!(summary.contains("1 added"));

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_project_scan_reports_stale_imports() {
        let (root, mut state) = open_drop_test_project("stale-scan");
        std::fs::create_dir_all(root.join("assets")).unwrap();
        let source = root.join("assets/tex.png");
        std::fs::write(&source, b"png").unwrap();
        let record = vela_assets::ImportRecord {
            importer: "texture".to_owned(),
            importer_version: 0,
            valid: true,
            ..Default::default()
        };
        vela_assets::filesystem::write_import_sidecar(&source, &record).unwrap();

        let summary = state.refresh_asset_database().unwrap();
        assert!(summary.contains("1 stale import"), "{summary}");
        assert!(summary.contains("importer version 0 -> 1"), "{summary}");
        assert_eq!(state.stale_imports().len(), 1);

        // Imported by this build: the scan no longer flags it.
        vela_assets::filesystem::write_import_sidecar(
            &source,
            &vela_assets::ImportRecord {
                importer_version: vela_assets::current_importer_version("texture"),
                ..record
            },
        )
        .unwrap();
        let summary = state.refresh_asset_database().unwrap();
        assert!(!summary.contains("stale import"), "{summary}");
        assert!(state.stale_imports().is_empty());

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn adopting_an_object_animation_merges_clips_by_name() {
        let (root, mut state) = open_drop_test_project("object-animation");
        let id = state.scene.create_entity("Animated");
        let clip = |name: &str| vela_scene::AnimationClip {
            name: name.to_owned(),
            duration: 1.0,
            loop_mode: vela_scene::LoopMode::default(),
            tracks: Vec::new(),
        };
        state.adopt_object_animation(id, clip("Spin"));
        state.adopt_object_animation(id, clip("Spin"));
        state.adopt_object_animation(id, clip("Bob"));
        let Some(Component::Animation(animation)) = state
            .scene
            .entity(id)
            .unwrap()
            .components
            .get(&ComponentKind::Animation)
        else {
            panic!("no animation component");
        };
        assert_eq!(
            animation.clips.len(),
            2,
            "the duplicate name is not added twice"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn opening_a_scene_from_the_file_system_replaces_the_current_scene() {
        let (root, mut state) = open_drop_test_project("open-scene");
        let scene_path = root.join("scenes/other.velascene");
        let mut scene = Scene::default();
        let entity = scene.create_entity("Only".to_owned());
        scene.save(&scene_path).unwrap();
        state.refresh_asset_database().unwrap();

        state.select_asset("scenes/other.velascene");
        state.open_selected_asset().unwrap();

        assert_eq!(state.scene.entities.len(), 1);
        assert!(state.scene.entity(entity).is_ok());
        assert!(!state.dirty);
        assert!(state.undo_stack.is_empty());

        // Unsaved changes are never silently discarded.
        state.dirty = true;
        assert!(state.open_scene("scenes/other.velascene").is_err());

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn saving_writes_the_open_scene_not_the_startup_one() {
        let (root, mut state) = open_drop_test_project("save-open-scene");
        let main_relative = "scenes/main.velascene";
        let mut main_scene = Scene::default();
        main_scene.create_entity("Main Marker");
        main_scene.save(root.join(main_relative)).unwrap();
        state.current_scene_path = Some(main_relative.to_owned());

        let other_relative = "scenes/other.velascene";
        let mut other = Scene::default();
        other.create_entity("Other Marker");
        other.save(root.join(other_relative)).unwrap();

        state.open_scene(other_relative).unwrap();
        assert_eq!(state.current_scene_path.as_deref(), Some(other_relative));
        state.scene.create_entity("New Thing");
        state.dirty = true;
        state.save_scene().unwrap();

        let saved = Scene::load(root.join(other_relative)).unwrap();
        assert!(
            saved
                .entities
                .values()
                .any(|entity| entity.name == "New Thing")
        );
        // The startup scene was not touched.
        let main_after = Scene::load(root.join(main_relative)).unwrap();
        assert_eq!(main_after.entities.len(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_new_scene_is_created_opened_and_unique() {
        let (root, mut state) = open_drop_test_project("new-scene");
        let first = state.new_scene("My Level").unwrap();
        assert_eq!(first, "scenes/my-level.velascene");
        assert_eq!(state.current_scene_path.as_deref(), Some(first.as_str()));
        assert_eq!(state.scene.name, "My Level");
        assert!(!state.dirty);
        assert!(root.join(&first).is_file());
        // The same name gets a numeric suffix.
        let second = state.new_scene("My Level").unwrap();
        assert_eq!(second, "scenes/my-level-2.velascene");
        // Unsaved changes block a new scene.
        state.dirty = true;
        assert!(state.new_scene("Third").is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_open_scene_can_become_the_startup_scene() {
        let (root, mut state) = open_drop_test_project("set-main-scene");
        let other = Scene::default();
        other.save(root.join("scenes/other.velascene")).unwrap();
        state.open_scene("scenes/other.velascene").unwrap();
        let chosen = state.set_main_scene().unwrap();
        assert_eq!(chosen, "scenes/other.velascene");
        let project = state.project.as_ref().unwrap();
        assert_eq!(
            project.manifest().main_scene,
            PathBuf::from("scenes/other.velascene")
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn opening_a_selected_model_adds_it_to_the_scene() {
        let (root, mut state) = open_drop_test_project("open-asset");
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::write(root.join("assets/robot.glb"), b"glb").unwrap();
        state.refresh_asset_database().unwrap();
        let before = state.scene.entities.len();

        state.select_asset("assets/robot.glb");
        state.open_selected_asset().unwrap();

        assert_eq!(state.scene.entities.len(), before + 1);
        let id = state.selected.expect("the model should be selected");
        assert!(matches!(
            state.scene.entity(id).unwrap().components.get(&ComponentKind::Mesh),
            Some(Component::Mesh(mesh)) if mesh.asset.as_deref() == Some("assets/robot.glb")
        ));

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn dropping_a_multi_primitive_model_creates_one_entity_per_primitive() {
        let (root, mut state) = open_drop_test_project("multi-primitive");
        let incoming = root.join("incoming");
        std::fs::create_dir_all(&incoming).unwrap();
        // An embedded data URI keeps the imported file self-contained; external .bin files are
        // not copied by the import step yet.
        let manifest = r#"{
  "asset": { "version": "2.0" },
  "scene": 0,
  "scenes": [ { "nodes": [0] } ],
  "nodes": [ { "mesh": 0 } ],
  "meshes": [ { "name": "parts", "primitives": [
    { "attributes": { "POSITION": 0 }, "mode": 4 },
    { "attributes": { "POSITION": 0 }, "mode": 4 }
  ] } ],
  "accessors": [
    { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0,0,0], "max": [1,1,0] }
  ],
  "bufferViews": [ { "buffer": 0, "byteOffset": 0, "byteLength": 36 } ],
  "buffers": [ { "uri": "data:application/octet-stream;base64,AAAAAAAAAAAAAAAAAACAPwAAAAAAAAAAAAAAAAAAgD8AAAAA", "byteLength": 36 } ]
}"#;
        let source = incoming.join("parts.gltf");
        std::fs::write(&source, manifest).unwrap();
        let before = state.scene.entities.len();

        state.drop_files(std::slice::from_ref(&source));

        assert_eq!(state.scene.entities.len(), before + 2);
        let assets = state
            .scene
            .entities
            .values()
            .filter_map(|entity| match entity.components.get(&ComponentKind::Mesh) {
                Some(Component::Mesh(mesh)) => mesh.asset.clone(),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(assets.iter().any(|asset| asset == "assets/parts.gltf#0"));
        assert!(assets.iter().any(|asset| asset == "assets/parts.gltf#1"));

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn dropping_a_model_imports_it_and_adds_a_selected_scene_entity() {
        let (root, mut state) = open_drop_test_project("model");
        let incoming = root.join("incoming");
        std::fs::create_dir_all(&incoming).unwrap();
        let source = incoming.join("robot.glb");
        std::fs::write(&source, b"glTF import test").unwrap();

        state.drop_files(std::slice::from_ref(&source));

        assert!(root.join("assets/robot.glb").exists());
        let id = state.selected.expect("dropped model should be selected");
        let entity = state.scene.entity(id).unwrap();
        assert_eq!(entity.name, "robot");
        assert!(matches!(
            entity.components.get(&ComponentKind::Mesh),
            Some(Component::Mesh(mesh)) if mesh.asset.as_deref() == Some("assets/robot.glb")
        ));
        assert!(state.dirty);
        assert!(state.can_undo());
        assert_eq!(state.preferences.layout.bottom_tab, BottomDockTab::Assets);
        assert!(state.logs.iter().any(|entry| {
            entry
                .message
                .contains("Added 1 mesh primitive(s) from 'assets/robot.glb'")
        }));

        assert!(state.undo());
        assert!(state.scene.entity(id).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn dropping_a_texture_imports_without_adding_an_entity() {
        let (root, mut state) = open_drop_test_project("texture");
        let incoming = root.join("incoming");
        std::fs::create_dir_all(&incoming).unwrap();
        let source = incoming.join("palette.png");
        // A real 2x2 image: imports are validated now.
        image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]))
            .save(&source)
            .unwrap();
        let before = state.scene.entities.len();

        state.drop_files(&[source]);

        assert!(root.join("assets/palette.png").exists());
        assert_eq!(state.scene.entities.len(), before);
        assert_eq!(state.preferences.layout.bottom_tab, BottomDockTab::Assets);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn unsupported_dropped_files_are_reported() {
        let (root, mut state) = open_drop_test_project("unsupported");
        let source = root.join("notes.txt");
        std::fs::write(&source, b"not an asset").unwrap();
        let before = state.scene.entities.len();

        state.drop_files(&[source]);

        assert_eq!(state.scene.entities.len(), before);
        let tracked = state
            .assets
            .as_ref()
            .map(|cache| {
                cache
                    .files()
                    .iter()
                    .map(|file| file.path.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        assert!(!tracked.iter().any(|path| path.contains("notes.txt")));
        assert_eq!(state.preferences.layout.bottom_tab, BottomDockTab::Console);
        assert!(
            state
                .logs
                .iter()
                .any(|entry| entry.message.contains("unsupported asset extension: txt"))
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn dragging_a_model_asset_onto_the_viewport_places_it_in_the_scene() {
        let (root, mut state) = open_drop_test_project("viewport-drag");
        let model = root.join("assets/prop.glb");
        std::fs::write(&model, b"glTF import test").unwrap();
        let before = state.scene.entities.len();

        let message = state
            .drop_asset_onto_viewport("assets/prop.glb")
            .expect("model drag should place the asset");
        assert!(message.contains("assets/prop.glb"));
        assert_eq!(state.scene.entities.len(), before + 1);
        let id = state.selected.expect("placed model should be selected");
        assert!(matches!(
            state.scene.entity(id).unwrap().components.get(&ComponentKind::Mesh),
            Some(Component::Mesh(mesh)) if mesh.asset.as_deref() == Some("assets/prop.glb")
        ));
        assert!(state.undo());
        assert_eq!(state.scene.entities.len(), before);

        assert!(
            state
                .drop_asset_onto_viewport("assets/palette.png")
                .is_err()
        );
        assert_eq!(state.scene.entities.len(), before);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn dropping_files_without_a_project_is_reported() {
        let mut state = EditorState {
            project: None,
            ..EditorState::default()
        };
        let source = drop_test_root("no-project-source").join("robot.glb");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"glb import test").unwrap();

        state.drop_files(std::slice::from_ref(&source));

        assert_eq!(state.preferences.layout.bottom_tab, BottomDockTab::Console);
        assert!(state.logs.iter().any(|entry| {
            entry
                .message
                .contains("Open a project before dropping files")
        }));
        assert!(source.exists());
        std::fs::remove_dir_all(source.parent().unwrap()).unwrap();
    }

    #[test]
    fn duplicate_drops_do_not_overwrite_existing_assets() {
        let (root, mut state) = open_drop_test_project("duplicate");
        let source = root.join("robot.glb");
        // A minimal GLB container: the magic, then anything.
        std::fs::write(&source, b"glTF-first").unwrap();

        state.drop_files(std::slice::from_ref(&source));
        let first_id = state.selected.unwrap();
        std::fs::write(&source, b"glTF-second").unwrap();
        state.drop_files(&[source]);

        let names = state
            .assets
            .as_ref()
            .map(|cache| {
                cache
                    .files()
                    .iter()
                    .map(|file| file.path.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        assert!(names.iter().any(|path| path.ends_with("robot.glb")));
        assert!(names.iter().any(|path| path.ends_with("robot (2).glb")));
        assert_eq!(
            std::fs::read(root.join("assets/robot.glb")).unwrap(),
            b"glTF-first"
        );
        assert_eq!(
            std::fs::read(root.join("assets/robot (2).glb")).unwrap(),
            b"glTF-second"
        );
        let second_id = state.selected.unwrap();
        assert_ne!(first_id, second_id);
        assert!(matches!(
            state.scene.component(second_id, ComponentKind::Mesh).unwrap(),
            Component::Mesh(mesh) if mesh.asset.as_deref() == Some("assets/robot (2).glb")
        ));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn editor_settings_apply_persists_and_cancel_discards() {
        let path = drop_test_root("preferences").join("editor-preferences.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut state = EditorState {
            preferences_path: path.clone(),
            ..EditorState::default()
        };
        state.open_settings();

        let draft = state.settings_draft.as_mut().unwrap();
        draft.dark_theme = false;
        draft.ui_scale = 1.5;
        draft.show_hierarchy = false;
        draft.autosave_enabled = true;
        state.apply_settings();

        assert!(!state.dark_theme);
        assert_eq!(state.preferences.ui_scale, 1.5);
        assert!(!state.preferences.show_hierarchy);
        assert!(state.preferences.autosave_enabled);
        let saved = EditorPreferences::load_from(&path).unwrap();
        assert_eq!(saved.ui_scale, 1.5);
        assert!(saved.autosave_enabled);

        state.open_settings();
        state.settings_draft.as_mut().unwrap().ui_scale = 3.0;
        state.cancel_settings();
        assert_eq!(state.preferences.ui_scale, 1.5);
        assert!(state.settings_draft.is_none());

        state.open_settings();
        state.reset_settings_draft();
        assert_eq!(state.settings_draft, Some(EditorPreferences::default()));
        state.cancel_settings();
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn loading_schema_one_preferences_schedules_a_safe_migration() {
        let root = drop_test_root("preferences-v1");
        std::fs::create_dir_all(&root).unwrap();
        let preferences_path = root.join("editor-preferences.json");
        std::fs::write(
            &preferences_path,
            br#"{
                "schemaVersion": 1,
                "showHierarchy": false,
                "showInspector": true,
                "showBottomPanel": false,
                "showStatusBar": true
            }"#,
        )
        .unwrap();
        let mut state = EditorState {
            preferences_path: preferences_path.clone(),
            ..EditorState::default()
        };

        state.load_preferences();
        assert!(!state.preferences.show_hierarchy);
        state.save_preferences_now();

        let saved = EditorPreferences::load_from(&preferences_path).unwrap();
        assert_eq!(saved.schema_version, 3);
        assert!(!saved.show_hierarchy);
        assert_eq!(saved.layout, vela_core::FixedDockLayout::default());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fixed_dock_changes_are_persisted() {
        let root = drop_test_root("fixed-dock");
        let preferences_path = root.join("editor-preferences.json");
        let mut state = EditorState {
            preferences_path: preferences_path.clone(),
            ..EditorState::default()
        };

        state.set_hierarchy_visible(false);
        state.set_bottom_tab(BottomDockTab::Profiler);
        state.set_inspector_tab(InspectorDockTab::World);
        state.record_hierarchy_width(333.0);
        state.record_inspector_width(444.0);
        state.record_bottom_height(222.0);
        state.save_preferences_now();

        let saved = EditorPreferences::load_from(&preferences_path).unwrap();
        assert!(!saved.show_hierarchy);
        assert_eq!(saved.layout.hierarchy_width, 333.0);
        assert_eq!(saved.layout.inspector_width, 444.0);
        assert_eq!(saved.layout.bottom_height, 222.0);
        assert_eq!(saved.layout.bottom_tab, BottomDockTab::Profiler);
        assert_eq!(saved.layout.inspector_tab, InspectorDockTab::World);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn asset_browser_view_sort_and_filter_are_persisted() {
        let root = drop_test_root("asset-browser-prefs");
        let preferences_path = root.join("editor-preferences.json");
        let mut state = EditorState {
            preferences_path: preferences_path.clone(),
            ..EditorState::default()
        };

        state.set_asset_view_mode(AssetViewMode::List);
        state.set_asset_sort(AssetSort::SizeDesc);
        state.set_asset_kind_filter(AssetKindFilter::Textures);
        state.save_preferences_now();

        let saved = EditorPreferences::load_from(&preferences_path).unwrap();
        assert_eq!(saved.layout.asset_view_mode, "list");
        assert_eq!(saved.layout.asset_sort, "sizeDesc");
        assert_eq!(saved.layout.asset_kind_filter, "textures");

        // A fresh session restores the exact presentation from preferences.
        let mut restored = EditorState {
            preferences_path,
            ..EditorState::default()
        };
        restored.load_preferences();
        assert_eq!(restored.asset_view_mode, AssetViewMode::List);
        assert_eq!(restored.asset_sort, AssetSort::SizeDesc);
        assert_eq!(restored.asset_kind_filter, AssetKindFilter::Textures);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn opening_a_project_records_it_for_the_next_session() {
        let root = drop_test_root("recent-project");
        let preferences_path = root.join("editor-preferences.json");
        let project_path = root.join("game");
        let mut state = EditorState {
            preferences_path: preferences_path.clone(),
            ..EditorState::default()
        };

        state.create_project(&project_path, "Recent").unwrap();
        state.save_preferences_if_dirty();

        let preferences = EditorPreferences::load_from(&preferences_path).unwrap();
        assert_eq!(preferences.recent_projects.len(), 1);
        assert_eq!(
            PathBuf::from(&preferences.recent_projects[0]),
            project_path.canonicalize().unwrap()
        );
        state.save_preferences_if_dirty();
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn input_capture_rebinds_and_rejects_conflicts() {
        let mut state = EditorState {
            input_map_draft: Some(InputMap::default()),
            input_action_index: 3,
            input_binding_index: 0,
            ..EditorState::default()
        };
        state.capture_input_key(KeyboardKey::new("KeyQ"));
        assert!(state.input_validation.is_none());

        state.input_action_index = 4;
        state.input_binding_index = 0;
        state.capture_input_key(KeyboardKey::new("KeyQ"));
        assert!(state.input_validation.is_some());
    }

    #[test]
    fn applying_settings_saves_the_project_input_map() {
        let root = drop_test_root("input-map");
        let project_path = root.join("game");
        let preferences_path = root.join("editor-preferences.json");
        let mut state = EditorState {
            preferences_path,
            ..EditorState::default()
        };
        state.create_project(&project_path, "Input").unwrap();
        state.open_settings();
        let actions = &mut state.input_map_draft.as_mut().unwrap().actions;
        let jump = actions
            .iter_mut()
            .find(|action| action.name == "jump")
            .unwrap();
        jump.bindings[0] = Binding::Button(ButtonBinding::Keyboard(KeyboardKey::new("KeyJ")));

        state.apply_settings();

        let project = Project::open(&project_path).unwrap();
        let jump = project.manifest().input_map.action("jump").unwrap();
        assert_eq!(
            jump.bindings[0],
            Binding::Button(ButtonBinding::Keyboard(KeyboardKey::new("KeyJ")))
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn applying_settings_saves_project_graphics() {
        let root = drop_test_root("graphics-settings");
        let project_path = root.join("game");
        let preferences_path = root.join("editor-preferences.json");
        let mut state = EditorState {
            preferences_path,
            ..EditorState::default()
        };
        state.create_project(&project_path, "Graphics").unwrap();
        assert_eq!(state.graphics.project_backend, "auto");
        state.open_settings();
        let render = state.render_draft.as_mut().unwrap();
        render.backend = vela_core::GraphicsBackend::Software;
        render.preset = vela_core::GraphicsPreset::Legacy;
        render.apply_preset();

        state.apply_settings();

        let project = Project::open(&project_path).unwrap();
        assert_eq!(
            project.manifest().render.backend,
            vela_core::GraphicsBackend::Software
        );
        assert_eq!(
            project.manifest().render.preset,
            vela_core::GraphicsPreset::Legacy
        );
        assert!(!project.manifest().render.shadows_enabled);
        assert_eq!(project.manifest().render.shadow_resolution, 512);
        assert_eq!(state.graphics.project_backend, "software");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn failed_project_graphics_save_keeps_the_draft_and_rolls_back() {
        let root = drop_test_root("graphics-settings-failure");
        let project_path = root.join("game");
        let mut state = EditorState {
            preferences_path: root.join("editor-preferences.json"),
            ..EditorState::default()
        };
        state.create_project(&project_path, "Graphics").unwrap();
        state.open_settings();
        state.render_draft.as_mut().unwrap().backend = vela_core::GraphicsBackend::Software;
        std::fs::create_dir(project_path.join("project.vela.tmp")).unwrap();

        state.apply_settings();

        let project = Project::open(&project_path).unwrap();
        assert_eq!(
            project.manifest().render.backend,
            vela_core::GraphicsBackend::Auto
        );
        assert_eq!(
            state.project.as_ref().unwrap().manifest().render.backend,
            vela_core::GraphicsBackend::Auto
        );
        assert!(state.settings_draft.is_some());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn external_manifest_changes_block_stale_editor_saves() {
        let root = drop_test_root("graphics-settings-external-change");
        let project_path = root.join("game");
        let mut state = EditorState {
            preferences_path: root.join("editor-preferences.json"),
            ..EditorState::default()
        };
        state.create_project(&project_path, "Graphics").unwrap();
        state.open_settings();
        state.render_draft.as_mut().unwrap().backend = vela_core::GraphicsBackend::Software;

        let manifest_path = project_path.join("project.vela.json");
        let manifest = std::fs::read_to_string(&manifest_path).unwrap();
        std::fs::write(
            &manifest_path,
            manifest.replace("\"name\": \"Graphics\"", "\"name\": \"External edit\""),
        )
        .unwrap();

        state.apply_settings();

        assert!(state.settings_draft.is_some());
        assert_eq!(state.graphics.project_backend, "auto");
        let project = Project::open(&project_path).unwrap();
        assert_eq!(project.manifest().name, "External edit");
        assert_eq!(
            project.manifest().render.backend,
            vela_core::GraphicsBackend::Auto
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn invalid_input_map_apply_keeps_the_settings_draft_open() {
        let root = drop_test_root("invalid-input-map");
        let project_path = root.join("game");
        let preferences_path = root.join("editor-preferences.json");
        let mut state = EditorState {
            preferences_path,
            ..EditorState::default()
        };
        state.create_project(&project_path, "Input").unwrap();
        state.open_settings();
        let jump = state
            .input_map_draft
            .as_mut()
            .unwrap()
            .actions
            .iter_mut()
            .find(|action| action.name == "jump")
            .unwrap();
        jump.bindings
            .push(Binding::Button(ButtonBinding::Keyboard(KeyboardKey::new(
                "Space",
            ))));

        state.apply_settings();

        assert!(state.settings_draft.is_some());
        assert!(state.input_validation.is_some());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reset_workspace_layout_clears_geometry_and_restores_factory_dock() {
        let mut state = EditorState::default();
        // Drift from every factory value the reset owns.
        state.preferences.layout.hierarchy_width = 999.0;
        state.preferences.layout.inspector_width = 150.0;
        state.preferences.layout.bottom_height = 500.0;
        state.set_bottom_tab(BottomDockTab::Console);
        state.set_hierarchy_visible(false);
        state.set_status_bar_visible(false);
        state.preferences.window_geometry.insert(
            "editorSettings".to_owned(),
            vela_core::preferences::WindowGeometry {
                pos: [1.0, 2.0],
                size: [880.0, 600.0],
            },
        );
        state.preferences.window_geometry.insert(
            "welcome".to_owned(),
            vela_core::preferences::WindowGeometry {
                pos: [3.0, 4.0],
                size: [440.0, 320.0],
            },
        );
        let expanded_id = *state.scene.entities.keys().next().unwrap();
        state.expanded_entities.insert(expanded_id);
        state.preferences.expanded_by_project.insert(
            "C:/elsewhere/main.velascene".to_owned(),
            vec![expanded_id.raw()],
        );
        // Values the reset must not touch (UI_SPEC §1.7).
        state.dark_theme = false;
        state.preferences.dark_theme = false;
        state.preferences.ui_scale = 1.5;
        state.preferences.beginner_mode = false;
        state.preferences.recent_projects = vec!["C:/projects/demo".to_owned()];
        state.preferences.mcp_servers = vec![McpServerConfig::default()];

        // A Custom arrangement (Console tab, hierarchy hidden) resets
        // to Studio, the default workspace.
        let restored = state.reset_workspace_layout();

        assert_eq!(restored, Workspace::Studio);
        assert_eq!(state.current_workspace(), Some(Workspace::Studio));
        assert_eq!(
            state.preferences.layout,
            vela_core::FixedDockLayout::default()
        );
        assert!(state.preferences.show_hierarchy);
        assert!(state.preferences.show_inspector);
        assert!(state.preferences.show_bottom_panel);
        assert!(state.preferences.show_status_bar);
        assert!(state.preferences.window_geometry.is_empty());
        assert!(state.expanded_entities.is_empty());
        // Only the open scene's expansion is cleared: other scenes'
        // persisted expansion entries survive untouched.
        assert_eq!(
            state
                .preferences
                .expanded_by_project
                .get("C:/elsewhere/main.velascene"),
            Some(&vec![expanded_id.raw()])
        );
        // Theme, scale, beginner mode, projects and MCP servers are
        // not the reset's business (§1.7).
        assert!(!state.dark_theme);
        assert!(!state.preferences.dark_theme);
        assert_eq!(state.preferences.ui_scale, 1.5);
        assert!(!state.preferences.beginner_mode);
        assert_eq!(state.preferences.recent_projects, vec!["C:/projects/demo"]);
        assert_eq!(state.preferences.mcp_servers.len(), 1);
        assert!(state.logs.iter().any(|entry| {
            entry.level == LogLevel::Info && entry.message == "Layout reset (Studio)"
        }));
    }

    #[test]
    fn reset_workspace_layout_restores_the_active_named_workspace() {
        let mut state = EditorState::default();
        state.apply_workspace(Workspace::RenderLab);
        state.preferences.layout.hierarchy_width = 123.0;
        state.preferences.layout.bottom_height = 700.0;
        state.preferences.show_inspector = false;

        let restored = state.reset_workspace_layout();

        assert_eq!(restored, Workspace::RenderLab);
        assert_eq!(state.current_workspace(), Some(Workspace::RenderLab));
        let expected = vela_core::FixedDockLayout {
            inspector_tab: InspectorDockTab::World,
            bottom_tab: BottomDockTab::Renders,
            ..Default::default()
        };
        assert_eq!(state.preferences.layout, expected);
        assert!(!state.preferences.show_hierarchy);
        assert!(state.preferences.show_inspector);
        assert!(state.preferences.show_bottom_panel);
        assert!(state.logs.iter().any(|entry| {
            entry.level == LogLevel::Info && entry.message == "Layout reset (Render Lab)"
        }));
    }

    #[test]
    fn reset_confirm_cancel_discards_and_confirm_runs_the_reset() {
        let mut state = EditorState::default();
        state.preferences.window_geometry.insert(
            "about".to_owned(),
            vela_core::preferences::WindowGeometry {
                pos: [0.0, 0.0],
                size: [360.0, 220.0],
            },
        );
        state.set_bottom_tab(BottomDockTab::Profiler);

        state.request_confirm(PendingConfirm::reset_layout());
        state.cancel_confirm();
        assert!(state.pending_confirm.is_none());
        assert!(!state.preferences.window_geometry.is_empty());
        assert_eq!(state.preferences.layout.bottom_tab, BottomDockTab::Profiler);

        state.request_confirm(PendingConfirm::reset_layout());
        state.confirm_pending();
        assert!(state.pending_confirm.is_none());
        assert!(state.preferences.window_geometry.is_empty());
        assert_eq!(
            state.preferences.layout,
            vela_core::FixedDockLayout::default()
        );

        // Confirming with nothing armed is a no-op.
        state.confirm_pending();
        assert!(state.pending_confirm.is_none());
    }

    #[test]
    fn reset_workspace_layout_resyncs_an_open_settings_draft() {
        let mut state = EditorState::default();
        state.open_settings();
        let draft = state.settings_draft.as_mut().unwrap();
        // An unsaved draft edit unrelated to layout must survive.
        draft.dark_theme = false;
        draft.window_geometry.insert(
            "editorSettings".to_owned(),
            vela_core::preferences::WindowGeometry {
                pos: [9.0, 9.0],
                size: [880.0, 600.0],
            },
        );
        // Applied-layout drift the draft has not seen (direct field
        // writes bypass the setters' draft sync on purpose).
        state.preferences.show_hierarchy = false;
        state.preferences.layout.hierarchy_width = 111.0;
        state.preferences.window_geometry.insert(
            "welcome".to_owned(),
            vela_core::preferences::WindowGeometry::default(),
        );

        state.reset_workspace_layout();

        let draft = state.settings_draft.as_ref().unwrap();
        assert_eq!(draft.layout, vela_core::FixedDockLayout::default());
        assert!(draft.show_hierarchy);
        assert!(draft.show_inspector);
        assert!(draft.show_bottom_panel);
        assert!(draft.show_status_bar);
        assert!(draft.window_geometry.is_empty());
        assert!(!draft.dark_theme);
    }

    fn tiny_scene_job() -> SceneRenderJob {
        SceneRenderJob {
            width: 64,
            height: 36,
            snapshot: vela_scene::SceneSnapshot::default(),
            camera: vela_scene::SceneCamera {
                position: [0.0, 0.0, 0.0],
                forward: [0.0, 0.0, -1.0],
                projection: vela_scene::SceneProjection::Perspective {
                    vertical_fov_degrees: 60.0,
                },
                near: 0.1,
                far: 100.0,
            },
            settings: vela_scene::SceneRenderSettings {
                width: 64,
                height: 36,
                seed: 0,
                samples_per_pixel: 1,
                shadow_samples: 1,
                hemisphere_samples: 1,
                bounce_samples: 0,
                max_bounces: 4,
                sun_angular_diameter_degrees: 2.0,
            },
        }
    }

    #[test]
    fn render_queue_runs_one_job_at_a_time_to_done() {
        let mut queue = RenderQueue::new();
        let first = queue.enqueue(
            "first".to_owned(),
            tiny_scene_job(),
            PathBuf::from("proof-1.png"),
        );
        let second = queue.enqueue(
            "second".to_owned(),
            tiny_scene_job(),
            PathBuf::from("proof-2.png"),
        );
        assert_eq!(queue.get(first).unwrap().state, RenderJobState::Queued);

        let start = queue.start_next().expect("first job starts");
        assert_eq!(start.job_id, first);
        assert_eq!(queue.get(first).unwrap().state, RenderJobState::Rendering);
        assert!(queue.start_next().is_none(), "one running job at a time");

        assert!(queue.apply_progress(first, 0.5));
        assert!(queue.apply_progress(first, 0.25), "reports still apply");
        assert_eq!(
            queue.get(first).unwrap().progress,
            0.5,
            "progress never moves backwards"
        );
        assert!(queue.finish(first, RenderFinish::Done(start.output.clone())));
        let done = queue.get(first).unwrap();
        assert_eq!(done.state, RenderJobState::Done);
        assert_eq!(done.progress, 1.0);
        assert_eq!(done.output.as_deref(), Some(start.output.as_path()));

        let next = queue.start_next().expect("second job starts after done");
        assert_eq!(next.job_id, second);
    }

    #[test]
    fn render_queue_cancel_queued_is_terminal_and_running_sets_the_flag() {
        let mut queue = RenderQueue::new();
        let queued = queue.enqueue(
            "queued".to_owned(),
            tiny_scene_job(),
            PathBuf::from("proof-q.png"),
        );
        let running = queue.enqueue(
            "running".to_owned(),
            tiny_scene_job(),
            PathBuf::from("proof-r.png"),
        );
        // Cancel the second job while it is still queued: terminal now,
        // and its payload is dropped without ever starting.
        assert!(queue.cancel(running));
        assert_eq!(queue.get(running).unwrap().state, RenderJobState::Cancelled);
        assert!(queue.get(running).unwrap().cancel_requested());
        assert!(!queue.cancel(running), "terminal jobs cannot re-cancel");

        let start = queue.start_next().expect("the remaining job starts");
        assert_eq!(start.job_id, queued);
        // Cancelling the running job only sets the flag the offline
        // renderer polls between row bands; the worker's finish report
        // is what lands the Cancelled state.
        assert!(queue.cancel(queued));
        assert!(start.cancel.load(Ordering::Relaxed));
        assert!(queue.finish(queued, RenderFinish::Cancelled));
        assert_eq!(queue.get(queued).unwrap().state, RenderJobState::Cancelled);
    }

    #[test]
    fn render_queue_failure_keeps_the_error_and_frees_the_slot() {
        let mut queue = RenderQueue::new();
        let failing = queue.enqueue(
            "failing".to_owned(),
            tiny_scene_job(),
            PathBuf::from("proof-f.png"),
        );
        let next = queue.enqueue(
            "next".to_owned(),
            tiny_scene_job(),
            PathBuf::from("proof-n.png"),
        );
        let _ = queue.start_next().unwrap();
        assert!(queue.finish(
            failing,
            RenderFinish::Failed("could not write proof-f.png: disk full".to_owned()),
        ));
        let failed = queue.get(failing).unwrap();
        assert_eq!(failed.state, RenderJobState::Failed);
        assert_eq!(
            failed.error.as_deref(),
            Some("could not write proof-f.png: disk full")
        );
        assert_eq!(queue.start_next().expect("next job starts").job_id, next);
        // Clearing finished rows keeps queued/running work.
        queue.clear_finished();
        assert_eq!(queue.len(), 1);
        assert_eq!(queue.jobs()[0].id, next);
    }

    #[test]
    fn proof_timestamp_and_unique_path_never_overwrite() {
        assert_eq!(proof_timestamp_name(0), "19700101-000000");
        assert_eq!(proof_timestamp_name(1_735_689_600), "20250101-000000");
        assert_eq!(
            proof_timestamp_name(1_735_689_600 + 3_661),
            "20250101-010101"
        );
        let dir = std::env::temp_dir().join(format!(
            "cubes-proof-name-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("proof-x.png"), b"first").unwrap();
        std::fs::write(dir.join("proof-x-1.png"), b"second").unwrap();
        assert_eq!(
            unique_render_path(&dir, "proof-x"),
            dir.join("proof-x-2.png")
        );
        assert_eq!(std::fs::read(dir.join("proof-x.png")).unwrap(), b"first");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_lab_camera_fields_round_trip_position_target_and_fov() {
        let mut state = EditorState::default();
        assert_eq!(state.camera_fov_degrees(), EDITOR_VERTICAL_FOV_DEGREES);
        state.set_editor_camera_position_target(Vec3::new(10.0, 5.0, 0.0), Vec3::ZERO);
        let camera = state.editor_camera();
        assert!(camera.position.distance(Vec3::new(10.0, 5.0, 0.0)) < 1e-3);
        assert_eq!(camera.target, Vec3::ZERO);
        // Moving the target keeps the position the numeric field showed.
        state.set_editor_camera_position_target(
            state.editor_camera().position,
            Vec3::new(0.0, 0.0, 4.0),
        );
        assert_eq!(state.camera_target, Vec3::new(0.0, 0.0, 4.0));

        state.set_camera_vertical_fov_degrees(999.0);
        assert_eq!(state.camera_fov_degrees(), CAMERA_FOV_MAX_DEGREES);
        state.set_camera_vertical_fov_degrees(f32::NAN);
        assert_eq!(state.camera_fov_degrees(), CAMERA_FOV_MAX_DEGREES);

        let vista = state.apply_lens_preset(24.0);
        assert!((vista - 53.13).abs() < 0.05, "Vista 24mm vfov: {vista}");
        let still = state.apply_lens_preset(48.0);
        assert!((still - 28.07).abs() < 0.05, "Still 48mm vfov: {still}");
        assert_eq!(
            state.editor_camera().projection,
            CameraProjection::Perspective {
                vertical_fov_degrees: still,
            }
        );
        assert_eq!(lens_vertical_fov_degrees(0.0), EDITOR_VERTICAL_FOV_DEGREES);
    }

    #[test]
    fn render_lab_preset_picker_updates_the_environment() {
        // The Atmosphere picker applies through `set_environment`, the
        // same discrete path as the World inspector. (The queued job now
        // carries a flattened snapshot; the snapshot's environment
        // handling is covered by the vela-scene snapshot tests.)
        let mut state = EditorState::default();
        let presets = vela_scene::artistic_presets();
        state.set_environment(presets[6].1);
        assert_eq!(state.environment_snapshot(), presets[6].1);

        state.set_environment(presets[0].1);
        assert_eq!(state.environment_snapshot(), presets[0].1);
    }

    #[test]
    fn queued_render_runs_on_the_worker_and_survives_workspace_switches() {
        let (root, mut state) = open_drop_test_project("render-queue");
        state.add_entity(NewEntityKind::Camera);
        state.set_render_size(64, 36);
        assert!(state.can_queue_scene_render());
        let job_id = state.enqueue_scene_render().expect("render queued");

        // The queue lives in EditorState, not the panel: switching
        // workspaces (away and back) must not drop or restart it.
        state.apply_workspace(Workspace::Studio);
        assert_eq!(state.render_queue.len(), 1);
        state.apply_workspace(Workspace::RenderLab);
        assert_eq!(state.current_workspace(), Some(Workspace::RenderLab));

        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            state.poll_render_queue();
            let job = state.render_queue.get(job_id).expect("job stays queued");
            if job.state.is_terminal() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "worker did not finish: {:?}",
                job.state
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let job = state.render_queue.get(job_id).unwrap();
        assert_eq!(job.state, RenderJobState::Done);
        assert_eq!(job.progress, 1.0);
        let output = job.output.clone().expect("done job names its output");
        assert!(
            output
                .to_string_lossy()
                .replace('\\', "/")
                .contains("assets/renders/scene-"),
            "output lands in assets/renders: {output:?}"
        );
        assert_eq!(output.extension().and_then(|ext| ext.to_str()), Some("png"));
        assert!(output.exists(), "worker wrote {output:?}");
        let decoded = image::ImageReader::open(&output).unwrap().decode().unwrap();
        assert_eq!((decoded.width(), decoded.height()), (64, 36));
        assert_eq!(
            state.selected_render_path.as_deref(),
            Some(output.as_path())
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn deleting_a_render_requires_the_confirm_before_the_file_goes() {
        let (root, mut state) = open_drop_test_project("render-delete");
        let dir = root.join("assets/renders");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("proof-delete-me.png");
        std::fs::write(&path, b"png").unwrap();
        state.select_render(path.clone());

        state.request_delete_render(path.clone());
        assert_eq!(
            state.pending_confirm.map(|pending| pending.action),
            Some(ConfirmAction::DeleteRender)
        );
        assert!(path.exists(), "arming the confirm deletes nothing");
        state.cancel_confirm();
        assert!(path.exists(), "cancelling keeps the file");

        state.request_delete_render(path.clone());
        state.confirm_pending();
        assert!(!path.exists());
        assert_eq!(state.selected_render_path, None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn tour_steps_are_the_spec_eight_in_order() {
        assert_eq!(
            TourStep::ALL,
            [
                TourStep::Starter,
                TourStep::Orbit,
                TourStep::Select,
                TourStep::Move,
                TourStep::Terrain,
                TourStep::Emerald,
                TourStep::Play,
                TourStep::Save,
            ]
        );
        assert_eq!(TourStep::Starter.index(), 0);
        assert_eq!(TourStep::Save.index(), 7);
        assert_eq!(TourStep::Starter.next(), Some(TourStep::Orbit));
        assert_eq!(TourStep::Save.next(), None);
        assert_eq!(TourStep::Save.previous(), Some(TourStep::Play));
        assert_eq!(TourStep::Starter.previous(), None);
        for step in TourStep::ALL {
            assert!(!step.title().is_empty());
            assert!(!step.instruction().is_empty());
        }
        assert_eq!(
            TourStep::Emerald.instruction(),
            "Open the World tab, click Emerald Horizons."
        );
        assert_eq!(
            TourStep::Play.instruction(),
            "Press F6 to play, F8 to stop."
        );
    }

    #[test]
    fn tour_walkthrough_completes_only_through_true_predicates() {
        let mut state = EditorState {
            selected: None,
            selected_ids: BTreeSet::new(),
            selection_anchor: None,
            dirty: true,
            ..EditorState::default()
        };

        // A fresh editor already has the starter scene, so step 1 is
        // done before the tour starts and the card opens on Orbit —
        // the tour never demands busywork (§10.1).
        state.start_tour();
        assert!(state.tour.active);
        assert_eq!(state.tour.step, TourStep::Orbit);
        assert!(!state.current_tour_step_complete());

        // Orbit: moving the editor camera satisfies the snapshot.
        let camera = state.editor_camera();
        state.set_editor_camera_position_target(
            camera.position + Vec3::new(1.0, 0.0, 0.0),
            state.camera_target,
        );
        state.poll_tour();
        assert_eq!(state.tour.step, TourStep::Select);
        assert!(!state.current_tour_step_complete());

        // Select: any selection satisfies the literal predicate.
        let cube = state
            .scene
            .entities
            .iter()
            .find(|(_, entity)| entity.name == "Player Cube")
            .map(|(id, _)| *id)
            .expect("starter scene has Player Cube");
        state.select_only(cube);
        state.poll_tour();
        assert_eq!(state.tour.step, TourStep::Move);
        assert!(
            !state.current_tour_step_complete(),
            "selecting alone must not complete the Move step"
        );

        // Move: the selected entity's translation must change from the
        // step-start snapshot (the starter cube has no Transform, so
        // its snapshot is the origin; giving it one at X=1 is a move).
        state
            .scene
            .add_component(
                cube,
                Component::Transform(Transform {
                    translation: Vec3::X,
                    ..Transform::default()
                }),
            )
            .expect("cube gains a transform");
        state.poll_tour();
        assert_eq!(state.tour.step, TourStep::Terrain);

        // Terrain: a Terrain mesh entity must exist.
        state.add_entity(NewEntityKind::Terrain);
        state.poll_tour();
        assert_eq!(state.tour.step, TourStep::Emerald);

        // Emerald: the environment must equal the Emerald preset.
        let emerald = vela_scene::artistic_preset("Emerald Horizons").expect("preset exists");
        state.set_environment(emerald);
        state.poll_tour();
        assert_eq!(state.tour.step, TourStep::Play);
        assert!(!state.tour.play_seen);

        // Play: reaching Playing latches, but the step completes only
        // once the editor is back in Editing.
        state.set_play_mode(PlayMode::Playing);
        state.poll_tour();
        assert_eq!(state.tour.step, TourStep::Play);
        assert!(state.tour.play_seen);
        assert!(!state.current_tour_step_complete());
        state.set_play_mode(PlayMode::Editing);
        // The fixture's direct state writes never set the dirty flag
        // the way commands do; a real tour arrives at Save dirty.
        state.dirty = true;
        state.poll_tour();
        assert_eq!(state.tour.step, TourStep::Save);

        // Save: completion below requires !dirty, so the step parks
        // while the scene stays dirty...
        assert!(state.dirty);
        assert!(!state.current_tour_step_complete());
        // ...and saving completes the tour, persists the flag through
        // the dirty flag, and logs the spec's completion line.
        state.dirty = false;
        state.poll_tour();
        assert!(!state.tour.active);
        assert!(state.preferences.tour_completed);
        assert!(state.preferences_dirty);
        assert!(state.logs.iter().any(|entry| {
            entry.level == LogLevel::Info
                && entry.message == "Tour complete — press F6 anytime to play"
        }));
    }

    #[test]
    fn tour_next_never_advances_without_its_predicate_and_back_parks() {
        let mut state = EditorState::default();
        state.set_scene(Scene::default());
        state.dirty = true;

        state.start_tour();
        assert_eq!(state.tour.step, TourStep::Starter);
        assert!(!state.advance_tour_step(), "Next must not advance");
        assert_eq!(state.tour.step, TourStep::Starter);
        assert!(!state.tour_back(), "no step before Starter");

        // Doing step 1 in state auto-advances the poll to Orbit.
        state.scene.create_entity("Player Cube");
        state.poll_tour();
        assert_eq!(state.tour.step, TourStep::Orbit);

        // Back revisits Starter parked: even though its predicate is
        // true, the poll must not bounce forward again.
        assert!(state.tour_back());
        assert_eq!(state.tour.step, TourStep::Starter);
        assert!(state.tour.manual_back);
        state.poll_tour();
        assert_eq!(state.tour.step, TourStep::Starter);
        // Next (predicate true) is the way forward again.
        assert!(state.advance_tour_step());
        assert_eq!(state.tour.step, TourStep::Orbit);
        assert!(!state.tour.manual_back);
    }

    #[test]
    fn tour_dismiss_keeps_completion_false_and_restart_resets_to_step_one() {
        let mut state = EditorState::default();
        state.set_scene(Scene::default());
        state.dirty = true;

        state.start_tour();
        assert!(state.tour.active);
        state.dismiss_tour();
        assert!(!state.tour.active);
        assert!(!state.preferences.tour_completed);
        assert!(
            state
                .logs
                .iter()
                .any(|entry| entry.message.contains("Tour dismissed"))
        );
        // Dismissing an inactive tour is a no-op (no duplicate log).
        let log_count = state.logs.len();
        state.dismiss_tour();
        assert_eq!(state.logs.len(), log_count);

        // Relaunch restarts at step 1 with predicates re-evaluated:
        // the empty scene holds the tour on Starter again.
        state.start_tour();
        assert!(state.tour.active);
        assert_eq!(state.tour.step, TourStep::Starter);
    }

    #[test]
    fn tour_play_step_needs_playing_seen_then_editing() {
        let mut state = EditorState::default();
        state.tour.active = true;
        state.tour.step = TourStep::Play;
        // Already Editing but Play was never reached on this step.
        state.poll_tour();
        assert_eq!(state.tour.step, TourStep::Play);
        assert!(!state.current_tour_step_complete());

        state.set_play_mode(PlayMode::Paused);
        state.poll_tour();
        assert!(
            state.tour.play_seen,
            "Paused also proves Playing was reached"
        );
        assert!(!state.current_tour_step_complete());
        assert_eq!(state.tour.step, TourStep::Play);
    }

    #[test]
    fn tour_completion_survives_a_preferences_round_trip() {
        let root = drop_test_root("tour-completion");
        let preferences_path = root.join("editor-preferences.json");
        let mut state = EditorState {
            preferences_path: preferences_path.clone(),
            ..EditorState::default()
        };
        // Park on the final step in a clean scene: one poll completes.
        state.tour.active = true;
        state.tour.step = TourStep::Save;
        state.dirty = false;
        state.poll_tour();
        assert!(!state.tour.active);
        assert!(state.preferences.tour_completed);

        state.save_preferences_if_dirty();
        let loaded = EditorPreferences::load_from(&preferences_path).unwrap();
        assert!(loaded.tour_completed);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn asset_selection_supports_plain_ctrl_and_shift_clicks() {
        let mut state = EditorState::default();
        let ordered: Vec<String> = [
            "assets/a.png",
            "assets/b.png",
            "assets/c.png",
            "assets/d.png",
        ]
        .iter()
        .map(|path| (*path).to_owned())
        .collect();
        // Plain click selects one entry and makes it primary.
        state.click_asset("assets/b.png", egui::Modifiers::NONE, &ordered);
        assert_eq!(state.selected_asset.as_deref(), Some("assets/b.png"));
        assert_eq!(state.asset_selection.len(), 1);
        assert!(state.asset_is_selected("assets/b.png"));
        // Ctrl-click adds to the selection; the primary follows the click.
        let ctrl = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        state.click_asset("assets/d.png", ctrl, &ordered);
        assert_eq!(state.asset_selection.len(), 2);
        assert!(state.asset_is_selected("assets/b.png") && state.asset_is_selected("assets/d.png"));
        assert_eq!(state.selected_asset.as_deref(), Some("assets/d.png"));
        // Ctrl-clicking a selected entry removes it again.
        state.click_asset("assets/d.png", ctrl, &ordered);
        assert!(!state.asset_is_selected("assets/d.png"));
        assert_eq!(state.asset_selection.len(), 1);
        // Shift-click selects the range from the anchor (b) through c.
        state.click_asset("assets/b.png", egui::Modifiers::NONE, &ordered);
        let shift = egui::Modifiers {
            shift: true,
            ..Default::default()
        };
        state.click_asset("assets/c.png", shift, &ordered);
        assert_eq!(
            state.asset_selection.iter().cloned().collect::<Vec<_>>(),
            ["assets/b.png", "assets/c.png"]
        );
        assert_eq!(state.selected_asset.as_deref(), Some("assets/c.png"));
        // Shift-clicking backwards spans the same range.
        state.click_asset("assets/a.png", shift, &ordered);
        assert_eq!(state.asset_selection.len(), 2);
        assert!(state.asset_is_selected("assets/a.png") && state.asset_is_selected("assets/b.png"));
        // Clearing empties both the set and the primary selection.
        state.clear_asset_selection();
        assert!(state.selected_asset.is_none() && state.asset_selection.is_empty());
        // The single-selection API stays in sync with the set.
        state.select_asset("assets/c.png");
        assert_eq!(state.asset_selection.len(), 1);
        assert!(state.asset_is_selected("assets/c.png"));
    }

    #[test]
    fn asset_thumbnail_decode_is_bounded_and_rejects_non_images() {
        let root = drop_test_root("asset-thumb");
        std::fs::create_dir_all(&root).unwrap();
        // A real 160x80 PNG decodes to a 72x36 thumbnail (aspect preserved).
        let image = image::RgbaImage::from_fn(160, 80, |x, y| {
            image::Rgba([(x % 256) as u8, (y % 256) as u8, 120, 255])
        });
        let png = root.join("small.png");
        image.save(&png).unwrap();
        let (width, height, rgba) = decode_asset_thumbnail(&png).expect("PNG thumbnail");
        assert_eq!((width, height), (72, 36));
        assert_eq!(rgba.len(), width * height * 4);
        // Text files are refused by extension before any decoding.
        let lua = root.join("script.lua");
        std::fs::write(&lua, b"print('hi')").unwrap();
        assert!(decode_asset_thumbnail(&lua).is_none());
        // A file whose extension lies fails gracefully (None, no panic).
        let fake = root.join("fake.png");
        std::fs::write(&fake, b"not a png").unwrap();
        assert!(decode_asset_thumbnail(&fake).is_none());
        // Source files above the byte limit are refused before decoding.
        let huge = root.join("huge.png");
        std::fs::write(
            &huge,
            vec![0u8; ASSET_THUMBNAIL_SOURCE_MAX_BYTES as usize + 1],
        )
        .unwrap();
        assert!(decode_asset_thumbnail(&huge).is_none());
        // Only the formats the image feature set decodes get thumbnails.
        assert!(asset_thumbnail_supported("PNG"));
        assert!(asset_thumbnail_supported("jpeg"));
        assert!(!asset_thumbnail_supported("ktx2"));
        assert!(!asset_thumbnail_supported("hdr"));
        std::fs::remove_dir_all(root).unwrap();
    }
}
