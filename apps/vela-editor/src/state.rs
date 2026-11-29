use crate::properties::PropertyKey;
use anyhow::{Context, Result};
use glam::{EulerRot, Mat4, Quat, Vec3, Vec4};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vela_core::{
    BottomDockTab, EditorPreferences, EntityId, InspectorDockTab, McpServerConfig, Project,
    RenderSettings,
};
use vela_input::{AxisBinding, Binding, ButtonBinding, InputMap, KeyboardKey};
use vela_mcp::{McpCapabilities, McpStatus};
use vela_renderer::{Camera, CameraProjection};
use vela_scene::{
    BodyType, CameraComponent, CameraControllerMode, Component, ComponentKind, LightComponent,
    LightType, MaterialComponent, MeshComponent, PhysicsComponent, PrimitiveKind, Scene,
    SceneError, SkyMode, ToneMappingMode, Transform, WorldEnvironment,
};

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
}

impl TransformTool {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Translate => "Move",
            Self::Rotate => "Rotate",
            Self::Scale => "Scale",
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

#[derive(Clone, Copy, Debug, Default)]
pub struct PerformanceStats {
    pub frames_per_second: f32,
    pub frame_time_milliseconds: f32,
    pub draw_calls: u32,
    pub shadow_draw_calls: u32,
    pub triangles: u32,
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
    pub component_kinds: Vec<ComponentKind>,
}

pub enum EditorModal {
    None,
    NewProject,
    OpenProject,
}

pub struct EditorState {
    pub scene: Scene,
    pub project: Option<Project>,
    /// Primary selection; `selected_ids` holds the full scene-tree selection.
    pub selected: Option<EntityId>,
    pub selected_ids: BTreeSet<EntityId>,
    pub selection_anchor: Option<EntityId>,
    pub expanded_entities: BTreeSet<EntityId>,
    pub rename_target: Option<EntityId>,
    pub rename_buffer: String,
    pub camera: EditorCamera,
    pub camera_target: Vec3,
    pub play_mode: PlayMode,
    pub hierarchy_search: String,
    pub inspector_search: String,
    pub settings_search: String,
    pub settings_tab: SettingsTab,
    pub settings_draft: Option<EditorPreferences>,
    pub render_draft: Option<RenderSettings>,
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
    pub logs: Vec<LogEntry>,
    pub dirty: bool,
    pub dark_theme: bool,
    pub modal: EditorModal,
    pub modal_path: String,
    pub modal_name: String,
    pub command_palette_open: bool,
    pub command_palette_query: String,
    pub command_palette_selected: usize,
    pub command_palette_focus_requested: bool,
    pub close_requested: bool,
    pub viewport_rect: egui::Rect,
    pub last_input_time: Option<f64>,
    pub performance: PerformanceStats,
    pub graphics: GraphicsStatus,
    pub play_backup: Option<Scene>,
    pub show_welcome: bool,
    pub show_help: bool,
    pub show_templates: bool,
    pub show_about: bool,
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
            for entity in scene.entities.values_mut() {
                if let Some(Component::Mesh(mesh)) = entity.components.get_mut(&ComponentKind::Mesh)
                    && mesh.primitive == PrimitiveKind::Cube
                {
                    mesh.asset = Some(asset.clone());
                }
            }
        }
        Self {
            scene,
            project: None,
            selected,
            selected_ids: selected.into_iter().collect(),
            selection_anchor: selected,
            expanded_entities: BTreeSet::new(),
            rename_target: None,
            rename_buffer: String::new(),
            camera: EditorCamera::Orbit {
                yaw: 0.72,
                pitch: 0.48,
                distance: 10.0,
            },
            camera_target: Vec3::ZERO,
            play_mode: PlayMode::Editing,
            hierarchy_search: String::new(),
            inspector_search: String::new(),
            settings_search: String::new(),
            settings_tab: SettingsTab::default(),
            settings_draft: None,
            render_draft: None,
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
            logs: Vec::new(),
            dirty: false,
            dark_theme: true,
            modal: EditorModal::None,
            modal_path: String::new(),
            modal_name: "Untitled Game".to_owned(),
            command_palette_open: false,
            command_palette_query: String::new(),
            command_palette_selected: 0,
            command_palette_focus_requested: false,
            close_requested: false,
            viewport_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0)),
            last_input_time: None,
            performance: PerformanceStats::default(),
            graphics: GraphicsStatus::default(),
            play_backup: None,
            show_welcome: !welcome_marker_exists(),
            show_help: false,
            show_templates: false,
            show_about: false,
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

    pub fn checkpoint(&mut self) {
        self.undo_stack.push(self.scene.clone());
        if self.undo_stack.len() > 64 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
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
        self.redo_stack.push(self.scene.clone());
        self.restore_scene(scene);
        self.log(LogLevel::Info, "Undo");
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(scene) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(self.scene.clone());
        self.restore_scene(scene);
        self.log(LogLevel::Info, "Redo");
        true
    }

    fn restore_scene(&mut self, scene: Scene) {
        self.scene = scene;
        self.environment_edit_active = false;
        self.environment_edit_checkpointed = false;
        self.prune_selection();
        self.dirty = true;
    }

    pub fn set_play_mode(&mut self, mode: PlayMode) {
        match mode {
            PlayMode::Editing => {
                if let Some(scene) = self.play_backup.take() {
                    self.scene = scene;
                }
                self.play_mode = PlayMode::Editing;
            }
            PlayMode::Playing => {
                if self.play_mode == PlayMode::Editing {
                    self.play_backup = Some(self.scene.clone());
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

    pub fn editor_camera(&self) -> Camera {
        Camera {
            position: self.camera.position(self.camera_target),
            target: self.camera_target,
            projection: CameraProjection::Perspective {
                vertical_fov_degrees: EDITOR_VERTICAL_FOV_DEGREES,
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

    fn pick_at(&self, pointer: egui::Pos2, viewport: egui::Rect) -> Option<EntityId> {
        let camera = self.editor_camera();
        let (origin, direction) = pointer_ray(&camera, pointer, viewport)?;
        let mut nearest: Option<(f32, u8, EntityId)> = None;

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
        self.project = Some(project);
        self.scene = scene;
        self.clear_selection();
        self.dirty = false;
        self.undo_stack.clear();
        self.redo_stack.clear();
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
        self.project = Some(project);
        self.scene = Scene::starter_scene();
        self.clear_selection();
        self.dirty = false;
        self.modal = EditorModal::None;
        self.undo_stack.clear();
        self.redo_stack.clear();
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
        let path = project
            .paths()
            .resolve_for_write(&project.manifest().main_scene)
            .context("main scene path is outside the project")?;
        self.scene.save(&path)?;
        self.dirty = false;
        self.log(LogLevel::Info, "Scene saved");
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
            NewEntityKind::Empty => {}
        }
        self.select_only(id);
        self.dirty = true;
        self.log(LogLevel::Info, format!("Created entity {id}"));
        id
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
        use PropertyKey as K;
        let Ok(entity) = self.scene.entity(id) else {
            return false;
        };
        let get = |kind: ComponentKind| entity.components.get(&kind);
        let transform = get(ComponentKind::Transform).and_then(|component| match component {
            Component::Transform(value) => Some(value),
            _ => None,
        });
        let default_transform = Transform::default();

        match key {
            K::Visible => !entity.visible,
            K::Locked => entity.locked,
            K::Position | K::Rotation | K::Scale => {
                let Some(transform) = transform else {
                    return false;
                };
                match key {
                    K::Position => transform.translation != default_transform.translation,
                    K::Rotation => transform.rotation != default_transform.rotation,
                    _ => transform.scale != default_transform.scale,
                }
            }
            K::MeshPrimitive | K::MeshAsset | K::MeshVisible | K::CastShadow => {
                let Some(Component::Mesh(mesh)) = get(ComponentKind::Mesh) else {
                    return false;
                };
                let default = MeshComponent::default();
                match key {
                    K::MeshPrimitive => mesh.primitive != default.primitive,
                    K::MeshAsset => mesh.asset != default.asset,
                    K::MeshVisible => mesh.visible != default.visible,
                    _ => mesh.cast_shadow != default.cast_shadow,
                }
            }
            K::MaterialColor | K::Metallic | K::Roughness | K::Emissive | K::BaseColorTexture => {
                let Some(Component::Material(material)) = get(ComponentKind::Material) else {
                    return false;
                };
                let default = MaterialComponent::default();
                match key {
                    K::MaterialColor => material.base_color != default.base_color,
                    K::Metallic => material.metallic != default.metallic,
                    K::Roughness => material.roughness != default.roughness,
                    K::Emissive => material.emissive != default.emissive,
                    _ => material.base_color_texture != default.base_color_texture,
                }
            }
            K::LightType | K::LightColor | K::LightIntensity | K::LightRange => {
                let Some(Component::Light(light)) = get(ComponentKind::Light) else {
                    return false;
                };
                let default = LightComponent::default();
                match key {
                    K::LightType => light.light_type != default.light_type,
                    K::LightColor => light.color != default.color,
                    K::LightIntensity => light.intensity != default.intensity,
                    _ => light.range != default.range,
                }
            }
            K::CameraController | K::Fov => {
                let Some(Component::Camera(camera)) = get(ComponentKind::Camera) else {
                    return false;
                };
                let default = CameraComponent::default();
                match key {
                    K::CameraController => camera.controller != default.controller,
                    _ => camera.vertical_fov_degrees != default.vertical_fov_degrees,
                }
            }
            K::PhysicsBody | K::Mass | K::Friction | K::Restitution | K::Trigger => {
                let Some(Component::Physics(physics)) = get(ComponentKind::Physics) else {
                    return false;
                };
                let default = PhysicsComponent::default();
                match key {
                    K::PhysicsBody => physics.body_type != default.body_type,
                    K::Mass => physics.mass != default.mass,
                    K::Friction => physics.friction != default.friction,
                    K::Restitution => physics.restitution != default.restitution,
                    _ => physics.is_trigger != default.is_trigger,
                }
            }
            K::SkyMode
            | K::SkyTopColor
            | K::SkyHorizonColor
            | K::SkyBottomColor
            | K::SunDisc
            | K::AmbientColor
            | K::AmbientIntensity
            | K::Exposure
            | K::ToneMapping
            | K::FogColor
            | K::FogDensity => {
                let environment = self.scene.environment.unwrap_or_default();
                let default = WorldEnvironment::default();
                match key {
                    K::SkyMode => environment.sky.mode != default.sky.mode,
                    K::SkyTopColor => environment.sky.top_color != default.sky.top_color,
                    K::SkyHorizonColor => {
                        environment.sky.horizon_color != default.sky.horizon_color
                    }
                    K::SkyBottomColor => environment.sky.bottom_color != default.sky.bottom_color,
                    K::SunDisc => {
                        environment.sky.sun_disc_intensity != default.sky.sun_disc_intensity
                    }
                    K::AmbientColor => environment.ambient_color != default.ambient_color,
                    K::AmbientIntensity => {
                        environment.ambient_intensity != default.ambient_intensity
                    }
                    K::Exposure => environment.exposure != default.exposure,
                    K::ToneMapping => environment.tone_mapping != default.tone_mapping,
                    K::FogColor => environment.fog_color != default.fog_color,
                    _ => environment.fog_density != default.fog_density,
                }
            }
        }
    }

    /// Restores one property to its typed default on every selected entity as one undo step.
    pub fn revert_property(&mut self, key: PropertyKey) {
        if !self.property_is_modified(key) {
            return;
        }
        self.checkpoint();
        let is_world = matches!(
            key,
            PropertyKey::SkyMode
                | PropertyKey::SkyTopColor
                | PropertyKey::SkyHorizonColor
                | PropertyKey::SkyBottomColor
                | PropertyKey::SunDisc
                | PropertyKey::AmbientColor
                | PropertyKey::AmbientIntensity
                | PropertyKey::Exposure
                | PropertyKey::ToneMapping
                | PropertyKey::FogColor
                | PropertyKey::FogDensity
        );
        let ids = self.selection_ids();
        if is_world {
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
        let world = matches!(
            key,
            PropertyKey::SkyMode
                | PropertyKey::SkyTopColor
                | PropertyKey::SkyHorizonColor
                | PropertyKey::SkyBottomColor
                | PropertyKey::SunDisc
                | PropertyKey::AmbientColor
                | PropertyKey::AmbientIntensity
                | PropertyKey::Exposure
                | PropertyKey::ToneMapping
                | PropertyKey::FogColor
                | PropertyKey::FogDensity
        );
        if !world && self.scene.entity(id).is_ok_and(|entity| entity.locked) {
            return;
        }
        {
            let world = matches!(
                key,
                PropertyKey::SkyMode
                    | PropertyKey::SkyTopColor
                    | PropertyKey::SkyHorizonColor
                    | PropertyKey::SkyBottomColor
                    | PropertyKey::SunDisc
                    | PropertyKey::AmbientColor
                    | PropertyKey::AmbientIntensity
                    | PropertyKey::Exposure
                    | PropertyKey::ToneMapping
                    | PropertyKey::FogColor
                    | PropertyKey::FogDensity
            );
            if world {
                let default = WorldEnvironment::default();
                let environment = self
                    .scene
                    .environment
                    .get_or_insert_with(WorldEnvironment::default);
                match key {
                    PropertyKey::SkyMode => environment.sky.mode = SkyMode::Procedural,
                    PropertyKey::SkyTopColor => environment.sky.top_color = default.sky.top_color,
                    PropertyKey::SkyHorizonColor => {
                        environment.sky.horizon_color = default.sky.horizon_color
                    }
                    PropertyKey::SkyBottomColor => {
                        environment.sky.bottom_color = default.sky.bottom_color
                    }
                    PropertyKey::SunDisc => {
                        environment.sky.sun_disc_intensity = default.sky.sun_disc_intensity
                    }
                    PropertyKey::AmbientColor => environment.ambient_color = default.ambient_color,
                    PropertyKey::AmbientIntensity => {
                        environment.ambient_intensity = default.ambient_intensity
                    }
                    PropertyKey::Exposure => environment.exposure = default.exposure,
                    PropertyKey::ToneMapping => environment.tone_mapping = ToneMappingMode::Aces,
                    PropertyKey::FogColor => environment.fog_color = default.fog_color,
                    _ => environment.fog_density = default.fog_density,
                }
            } else if let Ok(entity) = self.scene.entity_mut(id) {
                match key {
                    PropertyKey::Visible => entity.visible = true,
                    PropertyKey::Locked => entity.locked = false,
                    PropertyKey::Position | PropertyKey::Rotation | PropertyKey::Scale => {
                        if let Some(Component::Transform(transform)) =
                            entity.components.get_mut(&ComponentKind::Transform)
                        {
                            let default = Transform::default();
                            match key {
                                PropertyKey::Position => {
                                    transform.translation = default.translation
                                }
                                PropertyKey::Rotation => transform.rotation = default.rotation,
                                _ => transform.scale = default.scale,
                            }
                        }
                    }
                    PropertyKey::MeshPrimitive
                    | PropertyKey::MeshAsset
                    | PropertyKey::MeshVisible
                    | PropertyKey::CastShadow => {
                        if let Some(Component::Mesh(mesh)) =
                            entity.components.get_mut(&ComponentKind::Mesh)
                        {
                            let default = MeshComponent::default();
                            match key {
                                PropertyKey::MeshPrimitive => mesh.primitive = default.primitive,
                                PropertyKey::MeshAsset => mesh.asset = default.asset,
                                PropertyKey::MeshVisible => mesh.visible = default.visible,
                                _ => mesh.cast_shadow = default.cast_shadow,
                            }
                        }
                    }
                    PropertyKey::MaterialColor
                    | PropertyKey::Metallic
                    | PropertyKey::Roughness
                    | PropertyKey::Emissive
                    | PropertyKey::BaseColorTexture => {
                        if let Some(Component::Material(material)) =
                            entity.components.get_mut(&ComponentKind::Material)
                        {
                            let default = MaterialComponent::default();
                            match key {
                                PropertyKey::MaterialColor => {
                                    material.base_color = default.base_color
                                }
                                PropertyKey::Metallic => material.metallic = default.metallic,
                                PropertyKey::Roughness => material.roughness = default.roughness,
                                PropertyKey::Emissive => material.emissive = default.emissive,
                                _ => material.base_color_texture = default.base_color_texture,
                            }
                        }
                    }
                    PropertyKey::LightType
                    | PropertyKey::LightColor
                    | PropertyKey::LightIntensity
                    | PropertyKey::LightRange => {
                        if let Some(Component::Light(light)) =
                            entity.components.get_mut(&ComponentKind::Light)
                        {
                            let default = LightComponent::default();
                            match key {
                                PropertyKey::LightType => light.light_type = LightType::Directional,
                                PropertyKey::LightColor => light.color = default.color,
                                PropertyKey::LightIntensity => light.intensity = default.intensity,
                                _ => light.range = default.range,
                            }
                        }
                    }
                    PropertyKey::CameraController | PropertyKey::Fov => {
                        if let Some(Component::Camera(camera)) =
                            entity.components.get_mut(&ComponentKind::Camera)
                        {
                            let default = CameraComponent::default();
                            match key {
                                PropertyKey::CameraController => {
                                    camera.controller = CameraControllerMode::Fixed
                                }
                                _ => camera.vertical_fov_degrees = default.vertical_fov_degrees,
                            }
                        }
                    }
                    PropertyKey::PhysicsBody
                    | PropertyKey::Mass
                    | PropertyKey::Friction
                    | PropertyKey::Restitution
                    | PropertyKey::Trigger => {
                        if let Some(Component::Physics(physics)) =
                            entity.components.get_mut(&ComponentKind::Physics)
                        {
                            let default = PhysicsComponent::default();
                            match key {
                                PropertyKey::PhysicsBody => physics.body_type = BodyType::Dynamic,
                                PropertyKey::Mass => physics.mass = default.mass,
                                PropertyKey::Friction => physics.friction = default.friction,
                                PropertyKey::Restitution => {
                                    physics.restitution = default.restitution
                                }
                                _ => physics.is_trigger = default.is_trigger,
                            }
                        }
                    }
                    _ => {}
                }
            }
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

    pub fn set_imported_material(&mut self, id: EntityId, base_color: [f32; 4], texture: String) {
        let mut changed = self
            .scene
            .entity(id)
            .is_ok_and(|entity| !entity.components.contains_key(&ComponentKind::Material));
        if !changed
            && let Ok(Component::Material(material)) =
                self.scene.component(id, ComponentKind::Material)
        {
            changed = material.base_color != base_color
                || material.base_color_texture.as_deref() != Some(texture.as_str());
        }
        if !changed {
            return;
        }
        self.checkpoint();
        if self
            .scene
            .entity(id)
            .is_ok_and(|entity| !entity.components.contains_key(&ComponentKind::Material))
        {
            let _ = self.scene.add_component(
                id,
                Component::Material(MaterialComponent {
                    base_color,
                    base_color_texture: Some(texture),
                    ..MaterialComponent::default()
                }),
            );
        } else if let Ok(Component::Material(material)) =
            self.scene.component_mut(id, ComponentKind::Material)
        {
            material.base_color = base_color;
            material.base_color_texture = Some(texture);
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

    pub fn set_camera(&mut self, camera: CameraComponent) {
        self.checkpoint();
        self.for_each_selected(|scene, id| {
            if let Ok(Component::Camera(current)) = scene.component_mut(id, ComponentKind::Camera)
                && (current.vertical_fov_degrees != camera.vertical_fov_degrees
                    || current.controller != camera.controller)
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
                        Some("glb" | "gltf")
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
            .and_then(|path| vela_renderer::gltf_primitive_count(&path).ok())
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
        let cache = vela_assets::FileSystemCache::scan(&root, previous.as_ref())
            .map_err(|error| error.to_string())?;
        let changes = previous
            .as_ref()
            .map(|previous| cache.diff(previous))
            .unwrap_or_default();
        cache
            .save_to(&cache_path)
            .map_err(|error| error.to_string())?;
        let file_count = cache.files().len();
        self.assets = Some(cache);
        Ok(format!(
            "Scanned {file_count} project files ({} added, {} changed, {} removed)",
            changes.added.len(),
            changes.modified.len(),
            changes.removed.len()
        ))
    }

    /// Selects an asset in the FileSystem dock.
    pub fn select_asset(&mut self, path: &str) {
        self.selected_asset = Some(path.to_owned());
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
        self.scene = scene;
        self.clear_selection();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.dirty = false;
        self.log(LogLevel::Info, format!("Opened scene '{path}'"));
        Ok(())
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewEntityKind {
    Empty,
    Cube,
    Plane,
    Camera,
    Light,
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
        std::fs::write(&source, b"glb import test").unwrap();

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
        std::fs::write(&source, b"png import test").unwrap();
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
        std::fs::write(&source, b"first").unwrap();

        state.drop_files(std::slice::from_ref(&source));
        let first_id = state.selected.unwrap();
        std::fs::write(&source, b"second").unwrap();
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
            b"first"
        );
        assert_eq!(
            std::fs::read(root.join("assets/robot (2).glb")).unwrap(),
            b"second"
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
        assert_eq!(saved.schema_version, 2);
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
}
