//! Per-user editor preferences.
//!
//! These settings live beside the user's configuration, never inside a project file. The schema is
//! versioned and every field has a safe default so a missing, old, or partially written file cannot
//! prevent the editor from starting.

use crate::{Error, Result, project::write_json_atomic};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const PREFERENCES_FILE: &str = "editor-preferences.json";
/// Schema 3 adds `windowGeometry` and `beginnerMode` (UI_SPEC §1.3, §4);
/// both carry serde defaults so schema-2 files load unchanged. The
/// `expandedByProject` outliner field (UI_SPEC §1.3/§5.3) and the
/// `tourCompleted` first-run-tour field (UI_SPEC §10.1) also carry serde
/// defaults, so schema-3 files written before them load unchanged and
/// no schema bump is needed.
const CURRENT_SCHEMA_VERSION: u32 = 3;
/// Bounds for the persisted outliner expansion map (UI_SPEC §5.3: at most
/// 4096 expanded ids per scene file, at most 64 scene files).
const MAX_EXPANDED_SCENES: usize = 64;
const MAX_EXPANDED_IDS_PER_SCENE: usize = 4096;
const FIXED_DOCK_SCHEMA_VERSION: u32 = 1;
const MAX_RECENT_PROJECTS: usize = 12;
const MIN_UI_SCALE: f32 = 0.5;
const MAX_UI_SCALE: f32 = 3.0;
const MIN_AUTOSAVE_SECONDS: u32 = 10;
const MAX_AUTOSAVE_SECONDS: u32 = 3_600;
const MAX_MCP_SERVERS: usize = 32;
/// The smallest mouse sensitivity the editor accepts, in radians per pixel of movement.
pub const MIN_LOOK_SENSITIVITY: f32 = 0.0002;
/// The largest mouse sensitivity the editor accepts, in radians per pixel of movement.
pub const MAX_LOOK_SENSITIVITY: f32 = 0.02;
/// The mouse sensitivity a new installation starts with, in radians per pixel of movement.
pub const DEFAULT_LOOK_SENSITIVITY: f32 = 0.0022;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum McpTransport {
    #[default]
    Stdio,
}

impl McpTransport {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stdio => "stdio",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BottomDockTab {
    #[default]
    Assets,
    Console,
    Profiler,
    Animation,
    Script,
    Debugger,
    Renders,
    Terrain,
}

impl<'de> Deserialize<'de> for BottomDockTab {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = Option::<String>::deserialize(deserializer)?;
        Ok(match value.as_deref() {
            Some("console") => Self::Console,
            Some("profiler") => Self::Profiler,
            Some("animation") => Self::Animation,
            Some("script") => Self::Script,
            Some("debugger") => Self::Debugger,
            Some("renders") => Self::Renders,
            Some("terrain") => Self::Terrain,
            _ => Self::Assets,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum InspectorDockTab {
    #[default]
    Object,
    World,
    History,
}

impl<'de> Deserialize<'de> for InspectorDockTab {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = Option::<String>::deserialize(deserializer)?;
        Ok(match value.as_deref() {
            Some("world") => Self::World,
            Some("history") => Self::History,
            _ => Self::Object,
        })
    }
}

/// Versioned geometry and active-tab state for the editor's fixed docks.
///
/// This is per-user editor state. Project files do not contain it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FixedDockLayout {
    pub schema_version: u32,
    pub hierarchy_width: f32,
    pub inspector_width: f32,
    pub bottom_height: f32,
    pub bottom_tab: BottomDockTab,
    pub inspector_tab: InspectorDockTab,
    /// Asset browser presentation (`grid` | `list`), persisted per user.
    pub asset_view_mode: String,
    /// Asset browser sort key, persisted per user.
    pub asset_sort: String,
    /// Asset browser kind filter, persisted per user.
    pub asset_kind_filter: String,
}

impl FixedDockLayout {
    pub const MIN_PANEL_WIDTH: f32 = 96.0;
    pub const MAX_PANEL_WIDTH: f32 = 960.0;
    pub const MIN_BOTTOM_HEIGHT: f32 = 100.0;
    pub const MAX_BOTTOM_HEIGHT: f32 = 720.0;

    pub fn validate(&mut self) {
        if self.schema_version > FIXED_DOCK_SCHEMA_VERSION {
            *self = Self::default();
            return;
        }
        self.schema_version = FIXED_DOCK_SCHEMA_VERSION;
        self.hierarchy_width = clamp_finite(
            self.hierarchy_width,
            270.0,
            Self::MIN_PANEL_WIDTH,
            Self::MAX_PANEL_WIDTH,
        );
        self.inspector_width = clamp_finite(
            self.inspector_width,
            320.0,
            Self::MIN_PANEL_WIDTH,
            Self::MAX_PANEL_WIDTH,
        );
        self.bottom_height = clamp_finite(
            self.bottom_height,
            270.0,
            Self::MIN_BOTTOM_HEIGHT,
            Self::MAX_BOTTOM_HEIGHT,
        );
        if !matches!(self.asset_view_mode.as_str(), "grid" | "list") {
            self.asset_view_mode = "grid".to_owned();
        }
        if !matches!(
            self.asset_sort.as_str(),
            "nameAsc" | "nameDesc" | "sizeDesc" | "sizeAsc" | "kind"
        ) {
            self.asset_sort = "nameAsc".to_owned();
        }
        if !matches!(
            self.asset_kind_filter.as_str(),
            "all" | "textures" | "models" | "audio" | "scenes" | "scripts"
        ) {
            self.asset_kind_filter = "all".to_owned();
        }
    }
}

impl Default for FixedDockLayout {
    fn default() -> Self {
        Self {
            schema_version: FIXED_DOCK_SCHEMA_VERSION,
            hierarchy_width: 270.0,
            inspector_width: 320.0,
            // 270pt: the bottom dock opens tall enough for the asset browser
            // (tabs, toolbar, breadcrumbs, one row of cards and the import
            // bar) while the 40% viewport-share cap keeps the centre viewport
            // the largest surface at 720p (capped to 260pt there).
            bottom_height: 270.0,
            bottom_tab: BottomDockTab::Assets,
            inspector_tab: InspectorDockTab::Object,
            asset_view_mode: "grid".to_owned(),
            asset_sort: "nameAsc".to_owned(),
            asset_kind_filter: "all".to_owned(),
        }
    }
}

/// Persisted geometry of one floating editor window, in egui points at save
/// time (UI_SPEC §1.3). Restored geometry is clamped to the current screen
/// by the editor before use, so a rectangle saved on a larger monitor can
/// never reopen off-screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WindowGeometry {
    pub pos: [f32; 2],
    pub size: [f32; 2],
}

fn clamp_finite(value: f32, default: f32, minimum: f32, maximum: f32) -> f32 {
    if value.is_finite() {
        value.clamp(minimum, maximum)
    } else {
        default
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    pub transport: McpTransport,
    pub command: String,
    pub arguments: Vec<String>,
    pub working_directory: String,
    /// Environment variable names the user permits the server to read. Values are never stored.
    pub environment_keys: Vec<String>,
    pub enabled: bool,
    pub trusted: bool,
}

impl McpServerConfig {
    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.name.trim().is_empty() || self.name.chars().count() > 80 {
            return Err("Server name must be 1-80 characters".to_owned());
        }
        if self.command.trim().is_empty() || self.command.chars().count() > 1_024 {
            return Err("Command must be 1-1024 characters".to_owned());
        }
        if self.arguments.len() > 64 {
            return Err("A server may have at most 64 arguments".to_owned());
        }
        if self.environment_keys.len() > 64 {
            return Err("A server may expose at most 64 environment variables".to_owned());
        }
        for value in self
            .arguments
            .iter()
            .chain(std::iter::once(&self.command))
            .chain(std::iter::once(&self.working_directory))
        {
            if value.contains('\0') || value.chars().count() > 4_096 {
                return Err("Command, arguments, and directory must be valid paths".to_owned());
            }
        }
        if !self.working_directory.is_empty() && !Path::new(&self.working_directory).is_absolute() {
            return Err("Working directory must be an absolute path".to_owned());
        }
        for key in &self.environment_keys {
            let mut chars = key.chars();
            let valid = chars
                .next()
                .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
                && chars.all(|character| character.is_ascii_alphanumeric() || character == '_');
            if !valid {
                return Err(format!("Invalid environment variable name: {key}"));
            }
        }
        if self.enabled && !self.trusted {
            return Err("Trust a server before enabling it".to_owned());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EditorPreferences {
    pub schema_version: u32,
    pub dark_theme: bool,
    /// Reduced-effects mode: flatter controls and tighter spacing for
    /// weaker hardware. The colour identity is unchanged.
    pub reduced_effects: bool,
    pub ui_scale: f32,
    pub show_hierarchy: bool,
    pub show_inspector: bool,
    pub show_bottom_panel: bool,
    pub show_status_bar: bool,
    pub autosave_enabled: bool,
    pub autosave_interval_seconds: u32,
    /// How fast the play-mode camera follows the mouse, in radians per pixel of movement.
    pub look_sensitivity: f32,
    /// Whether moving the mouse up turns the camera down.
    pub invert_look_y: bool,
    #[serde(default, deserialize_with = "deserialize_fixed_dock_layout")]
    pub layout: FixedDockLayout,
    /// Beginner density mode (UI_SPEC §4/§10): labelled tools and guided
    /// sections when true. Defaults to true on first run; older preference
    /// files gain the default above from `Default`, so they load unchanged.
    pub beginner_mode: bool,
    /// Whether the first-run tour (UI_SPEC §10.1) has ever been completed
    /// to the end. Tour *progress* is session-only editor state; only this
    /// completion flag persists. Dismissing the tour leaves it false so
    /// Help can restart the tour from step 1.
    pub tour_completed: bool,
    /// Floating-window geometry by window id (`"editorSettings"`, …),
    /// UI_SPEC §1.3. Empty for windows the user has never moved or resized.
    pub window_geometry: BTreeMap<String, WindowGeometry>,
    /// Outliner expansion persisted per scene file (UI_SPEC §1.3
    /// `expandedByProject`, §5.3): scene file path -> expanded entity ids
    /// in that scene. Ids that no longer exist in the scene are pruned by
    /// the editor when the scene is opened; the caps above bound the map.
    pub expanded_by_project: BTreeMap<String, Vec<u64>>,
    pub recent_projects: Vec<String>,
    pub mcp_servers: Vec<McpServerConfig>,
}

fn deserialize_fixed_dock_layout<'de, D>(
    deserializer: D,
) -> std::result::Result<FixedDockLayout, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<FixedDockLayout>::deserialize(deserializer)?.unwrap_or_default())
}

impl Default for EditorPreferences {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            dark_theme: true,
            reduced_effects: false,
            ui_scale: 1.0,
            show_hierarchy: true,
            show_inspector: true,
            show_bottom_panel: true,
            show_status_bar: true,
            autosave_enabled: false,
            autosave_interval_seconds: 120,
            look_sensitivity: DEFAULT_LOOK_SENSITIVITY,
            invert_look_y: false,
            layout: FixedDockLayout::default(),
            beginner_mode: true,
            tour_completed: false,
            window_geometry: BTreeMap::new(),
            expanded_by_project: BTreeMap::new(),
            recent_projects: Vec::new(),
            mcp_servers: Vec::new(),
        }
    }
}

impl EditorPreferences {
    /// Returns the platform-specific preferences path.
    pub fn path() -> Result<PathBuf> {
        let base = if cfg!(target_os = "windows") {
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
        } else {
            std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("HOME")
                        .map(PathBuf::from)
                        .map(|home| home.join(".config"))
                })
        }
        .ok_or_else(|| Error::Io {
            path: PathBuf::from(PREFERENCES_FILE),
            source: std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no per-user configuration directory is available",
            ),
        })?;
        Ok(base.join("cubes").join(PREFERENCES_FILE))
    }

    pub fn load() -> Result<Self> {
        Self::load_from(&Self::path()?)
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        Ok(Self::load_from_with_migration(path)?.0)
    }

    /// Loads preferences and reports whether an older root schema was upgraded in memory.
    pub fn load_from_with_migration(path: &Path) -> Result<(Self, bool)> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                return Ok((Self::default(), false));
            }
            Err(source) => {
                return Err(Error::Io {
                    path: path.to_path_buf(),
                    source,
                });
            }
        };
        let mut preferences: Self = serde_json::from_slice(&bytes)?;
        if preferences.schema_version > CURRENT_SCHEMA_VERSION {
            return Ok((Self::default(), false));
        }
        let migrated = preferences.schema_version < CURRENT_SCHEMA_VERSION;
        preferences.validate();
        Ok((preferences, migrated))
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::path()?)
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        let mut preferences = self.clone();
        preferences.validate();
        write_json_atomic(path, &preferences)
    }

    /// Clamps hand-edited values into ranges the editor can actually honour.
    pub fn validate(&mut self) {
        self.schema_version = CURRENT_SCHEMA_VERSION;
        if !self.ui_scale.is_finite() {
            self.ui_scale = 1.0;
        }
        self.ui_scale = self.ui_scale.clamp(MIN_UI_SCALE, MAX_UI_SCALE);
        self.autosave_interval_seconds = self
            .autosave_interval_seconds
            .clamp(MIN_AUTOSAVE_SECONDS, MAX_AUTOSAVE_SECONDS);
        if !self.look_sensitivity.is_finite() {
            self.look_sensitivity = DEFAULT_LOOK_SENSITIVITY;
        }
        self.look_sensitivity = self
            .look_sensitivity
            .clamp(MIN_LOOK_SENSITIVITY, MAX_LOOK_SENSITIVITY);
        self.layout.validate();
        // Window geometry is only ever written by the editor itself, but a
        // hand-edited or partially written file must not hand the window
        // system a non-finite or empty rectangle to restore from.
        self.window_geometry.retain(|key, geometry| {
            !key.is_empty()
                && geometry.pos.iter().all(|value| value.is_finite())
                && geometry
                    .size
                    .iter()
                    .all(|value| value.is_finite() && *value > 0.0)
        });
        // Outliner expansion (UI_SPEC §5.3 caps): drop blank keys, dedupe
        // and bound each id list, and keep at most MAX_EXPANDED_SCENES
        // scenes (the map is keyed by path, so truncation is deterministic
        // path order). A hand-edited file can never grow this map without
        // bound; the editor prunes ids that left the scene on load.
        self.expanded_by_project.retain(|key, _| !key.is_empty());
        for ids in self.expanded_by_project.values_mut() {
            let mut seen = Vec::with_capacity(ids.len());
            ids.retain(|id| {
                if seen.contains(id) {
                    false
                } else {
                    seen.push(*id);
                    true
                }
            });
            ids.truncate(MAX_EXPANDED_IDS_PER_SCENE);
        }
        while self.expanded_by_project.len() > MAX_EXPANDED_SCENES {
            let first = self
                .expanded_by_project
                .keys()
                .next()
                .expect("map is over the cap")
                .clone();
            self.expanded_by_project.remove(&first);
        }
        let mut seen = Vec::new();
        self.recent_projects.retain(|path| {
            if path.is_empty() || seen.contains(path) {
                return false;
            }
            seen.push(path.clone());
            true
        });
        self.recent_projects.truncate(MAX_RECENT_PROJECTS);
        self.mcp_servers.truncate(MAX_MCP_SERVERS);
        let mut ids = Vec::new();
        let mut names = Vec::new();
        self.mcp_servers.retain(|server| {
            let valid_id =
                !server.id.is_empty() && !ids.contains(&server.id) && server.validate().is_ok();
            let valid_name = !names.contains(&server.name);
            if !valid_id || !valid_name {
                return false;
            }
            ids.push(server.id.clone());
            names.push(server.name.clone());
            true
        });
    }

    fn next_mcp_server_id(&self) -> String {
        let mut next = 1_u64;
        loop {
            let id = format!("mcp-{next}");
            if !self.mcp_servers.iter().any(|server| server.id == id) {
                return id;
            }
            next += 1;
        }
    }

    pub fn add_mcp_server(
        &mut self,
        mut server: McpServerConfig,
    ) -> std::result::Result<String, String> {
        server.validate()?;
        if self.mcp_servers.len() >= MAX_MCP_SERVERS {
            return Err(format!(
                "At most {MAX_MCP_SERVERS} MCP servers can be configured"
            ));
        }
        if self
            .mcp_servers
            .iter()
            .any(|existing| existing.name == server.name)
        {
            return Err(format!(
                "An MCP server named '{}' already exists",
                server.name
            ));
        }
        server.id = self.next_mcp_server_id();
        let id = server.id.clone();
        self.mcp_servers.push(server);
        Ok(id)
    }

    pub fn update_mcp_server(
        &mut self,
        server: McpServerConfig,
    ) -> std::result::Result<(), String> {
        server.validate()?;
        let index = self
            .mcp_servers
            .iter()
            .position(|existing| existing.id == server.id)
            .ok_or_else(|| "MCP server no longer exists".to_owned())?;
        if self
            .mcp_servers
            .iter()
            .enumerate()
            .any(|(other, existing)| other != index && existing.name == server.name)
        {
            return Err(format!(
                "An MCP server named '{}' already exists",
                server.name
            ));
        }
        self.mcp_servers[index] = server;
        Ok(())
    }

    pub fn remove_mcp_server(&mut self, id: &str) {
        self.mcp_servers.retain(|server| server.id != id);
    }

    pub fn remember_project(&mut self, path: &Path) {
        let canonical = path.canonicalize().unwrap_or_else(|_| {
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                std::env::current_dir()
                    .unwrap_or_else(|_| PathBuf::from("."))
                    .join(path)
            }
        });
        let value = canonical.to_string_lossy().into_owned();
        self.recent_projects.retain(|existing| existing != &value);
        self.recent_projects.insert(0, value);
        self.recent_projects.truncate(MAX_RECENT_PROJECTS);
    }

    pub fn clear_recent_projects(&mut self) {
        self.recent_projects.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "vela-preferences-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn missing_preferences_file_uses_safe_defaults() {
        let path = temp_path("missing.json");
        let preferences = EditorPreferences::load_from(&path).unwrap();
        assert_eq!(preferences, EditorPreferences::default());
    }

    #[test]
    fn preferences_round_trip_atomically_and_clamp_invalid_values() {
        let path = temp_path("round-trip.json");
        let preferences = EditorPreferences {
            dark_theme: false,
            ui_scale: f32::NAN,
            autosave_interval_seconds: 0,
            ..EditorPreferences::default()
        };
        preferences.save_to(&path).unwrap();

        let loaded = EditorPreferences::load_from(&path).unwrap();
        assert!(!loaded.dark_theme);
        assert_eq!(loaded.ui_scale, 1.0);
        assert_eq!(loaded.autosave_interval_seconds, MIN_AUTOSAVE_SECONDS);
        assert!(!path.with_extension("tmp").exists());

        fs::remove_file(path).unwrap();
    }

    #[test]
    fn legacy_preferences_keep_visibility_and_gain_layout_defaults() {
        let path = temp_path("legacy-v1.json");
        fs::write(
            &path,
            br#"{
                "schemaVersion": 1,
                "darkTheme": false,
                "uiScale": 1.25,
                "showHierarchy": false,
                "showInspector": true,
                "showBottomPanel": false,
                "showStatusBar": true,
                "recentProjects": ["C:/projects/demo"],
                "mcpServers": [{
                    "id": "mcp-1",
                    "name": "Local tools",
                    "transport": "stdio",
                    "command": "cargo",
                    "arguments": [],
                    "workingDirectory": "",
                    "environmentKeys": [],
                    "enabled": true,
                    "trusted": true
                }]
            }"#,
        )
        .unwrap();

        let (preferences, migrated) = EditorPreferences::load_from_with_migration(&path).unwrap();
        assert!(migrated);
        assert_eq!(preferences.schema_version, CURRENT_SCHEMA_VERSION);
        assert!(!preferences.dark_theme);
        assert_eq!(preferences.ui_scale, 1.25);
        assert!(!preferences.show_hierarchy);
        assert!(preferences.show_inspector);
        assert!(!preferences.show_bottom_panel);
        assert!(preferences.show_status_bar);
        assert_eq!(preferences.layout, FixedDockLayout::default());
        assert_eq!(
            preferences.recent_projects,
            vec!["C:/projects/demo".to_owned()]
        );
        assert_eq!(preferences.mcp_servers.len(), 1);
        assert_eq!(preferences.mcp_servers[0].name, "Local tools");
        assert!(preferences.mcp_servers[0].enabled);

        preferences.save_to(&path).unwrap();
        let value = serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(value["schemaVersion"], CURRENT_SCHEMA_VERSION);
        assert!(value.get("layout").is_some());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn fixed_dock_layout_round_trips_and_clamps_invalid_values() {
        let path = temp_path("layout-round-trip.json");
        let mut preferences = EditorPreferences::default();
        preferences.layout.hierarchy_width = 333.0;
        preferences.layout.inspector_width = 444.0;
        preferences.layout.bottom_height = 222.0;
        preferences.layout.bottom_tab = BottomDockTab::Profiler;
        preferences.layout.inspector_tab = InspectorDockTab::World;
        preferences.save_to(&path).unwrap();

        let loaded = EditorPreferences::load_from(&path).unwrap();
        assert_eq!(loaded.layout.hierarchy_width, 333.0);
        assert_eq!(loaded.layout.inspector_width, 444.0);
        assert_eq!(loaded.layout.bottom_height, 222.0);
        assert_eq!(loaded.layout.bottom_tab, BottomDockTab::Profiler);
        assert_eq!(loaded.layout.inspector_tab, InspectorDockTab::World);

        let mut invalid = loaded.clone();
        invalid.layout.asset_view_mode = "list".to_owned();
        invalid.layout.asset_sort = "sizeDesc".to_owned();
        invalid.layout.asset_kind_filter = "textures".to_owned();
        invalid.save_to(&path).unwrap();
        let loaded = EditorPreferences::load_from(&path).unwrap();
        assert_eq!(loaded.layout.asset_view_mode, "list");
        assert_eq!(loaded.layout.asset_sort, "sizeDesc");
        assert_eq!(loaded.layout.asset_kind_filter, "textures");

        let mut invalid = loaded.clone();
        invalid.layout.hierarchy_width = f32::NAN;
        invalid.layout.inspector_width = 10_000.0;
        invalid.layout.bottom_height = -5.0;
        invalid.layout.asset_view_mode = "unknown".to_owned();
        invalid.layout.asset_sort = "unknown".to_owned();
        invalid.layout.asset_kind_filter = "unknown".to_owned();
        invalid.validate();
        assert_eq!(
            invalid.layout.hierarchy_width,
            FixedDockLayout::default().hierarchy_width
        );
        assert_eq!(
            invalid.layout.inspector_width,
            FixedDockLayout::MAX_PANEL_WIDTH
        );
        assert_eq!(
            invalid.layout.bottom_height,
            FixedDockLayout::MIN_BOTTOM_HEIGHT
        );
        assert_eq!(invalid.layout.asset_view_mode, "grid");
        assert_eq!(invalid.layout.asset_sort, "nameAsc");
        assert_eq!(invalid.layout.asset_kind_filter, "all");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn future_fixed_dock_version_resets_only_the_layout() {
        let path = temp_path("future-layout.json");
        let mut value = serde_json::to_value(EditorPreferences::default()).unwrap();
        value["darkTheme"] = serde_json::json!(false);
        value["layout"]["schemaVersion"] = serde_json::json!(999);
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();

        let loaded = EditorPreferences::load_from(&path).unwrap();
        assert!(!loaded.dark_theme);
        assert_eq!(loaded.layout, FixedDockLayout::default());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn unknown_fixed_dock_tabs_use_safe_defaults() {
        let path = temp_path("unknown-layout-tab.json");
        let mut value = serde_json::to_value(EditorPreferences::default()).unwrap();
        value["layout"]["bottomTab"] = serde_json::json!("future-tab");
        value["layout"]["inspectorTab"] = serde_json::json!("future-tab");
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();

        let loaded = EditorPreferences::load_from(&path).unwrap();
        assert_eq!(loaded.layout.bottom_tab, BottomDockTab::Assets);
        assert_eq!(loaded.layout.inspector_tab, InspectorDockTab::Object);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn null_layout_fields_use_safe_defaults() {
        let path = temp_path("null-layout-fields.json");
        let mut value = serde_json::to_value(EditorPreferences::default()).unwrap();
        value["layout"] = serde_json::Value::Null;
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();

        let loaded = EditorPreferences::load_from(&path).unwrap();
        assert_eq!(loaded.layout, FixedDockLayout::default());
        assert_eq!(loaded.schema_version, CURRENT_SCHEMA_VERSION);
        fs::remove_file(path).unwrap();

        let path = temp_path("null-layout-tabs.json");
        let mut value = serde_json::to_value(EditorPreferences::default()).unwrap();
        value["layout"]["bottomTab"] = serde_json::Value::Null;
        value["layout"]["inspectorTab"] = serde_json::Value::Null;
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();

        let loaded = EditorPreferences::load_from(&path).unwrap();
        assert_eq!(loaded.layout.bottom_tab, BottomDockTab::Assets);
        assert_eq!(loaded.layout.inspector_tab, InspectorDockTab::Object);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn recent_projects_are_deduplicated_and_bounded() {
        let root = temp_path("recent");
        fs::create_dir_all(&root).unwrap();
        let mut preferences = EditorPreferences::default();
        for index in 0..20 {
            let project = root.join(format!("project-{index}"));
            fs::create_dir_all(&project).unwrap();
            preferences.remember_project(&project);
        }
        let expected = root.join("project-19").canonicalize().unwrap();
        let expected = expected.to_string_lossy();
        preferences.remember_project(&root.join("project-19"));

        assert_eq!(preferences.recent_projects.len(), MAX_RECENT_PROJECTS);
        assert_eq!(preferences.recent_projects[0], expected);
        assert_eq!(
            preferences
                .recent_projects
                .iter()
                .filter(|path| path.as_str() == expected)
                .count(),
            1
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mcp_servers_are_validated_and_round_trip() {
        let path = temp_path("mcp.json");
        let mut preferences = EditorPreferences::default();
        let mut server = McpServerConfig {
            name: "Local tools".to_owned(),
            command: "cargo".to_owned(),
            arguments: vec!["run".to_owned(), "-p".to_owned(), "vela-mcp".to_owned()],
            environment_keys: vec!["RUST_LOG".to_owned()],
            enabled: true,
            ..McpServerConfig::default()
        };

        assert!(matches!(server.validate(), Err(error) if error.contains("Trust")));
        server.trusted = true;
        let id = preferences.add_mcp_server(server).unwrap();
        assert_eq!(preferences.mcp_servers[0].id, id);
        preferences.save_to(&path).unwrap();

        let loaded = EditorPreferences::load_from(&path).unwrap();
        assert_eq!(loaded.mcp_servers.len(), 1);
        assert!(loaded.mcp_servers[0].enabled);
        assert!(
            loaded.mcp_servers[0]
                .environment_keys
                .contains(&"RUST_LOG".to_owned())
        );

        let mut bad = loaded.mcp_servers[0].clone();
        bad.environment_keys.push("BAD=NAME".to_owned());
        assert!(matches!(bad.validate(), Err(error) if error.contains("Invalid environment")));

        preferences.remove_mcp_server(&id);
        assert!(preferences.mcp_servers.is_empty());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn future_schema_versions_fall_back_to_defaults() {
        let path = temp_path("future.json");
        let mut value = serde_json::to_value(EditorPreferences::default()).unwrap();
        value["schemaVersion"] = serde_json::json!(9999);
        let bytes = serde_json::to_vec(&value).unwrap();
        fs::write(&path, &bytes).unwrap();

        assert_eq!(
            EditorPreferences::load_from(&path).unwrap(),
            EditorPreferences::default()
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn window_geometry_and_beginner_mode_survive_round_trip() {
        let path = temp_path("window-geometry.json");
        let mut preferences = EditorPreferences {
            beginner_mode: false,
            ..Default::default()
        };
        preferences.window_geometry.insert(
            "editorSettings".to_owned(),
            WindowGeometry {
                pos: [120.0, 80.0],
                size: [880.0, 600.0],
            },
        );
        preferences.save_to(&path).unwrap();

        let loaded = EditorPreferences::load_from(&path).unwrap();
        assert!(!loaded.beginner_mode);
        assert_eq!(
            loaded.window_geometry.get("editorSettings"),
            Some(&WindowGeometry {
                pos: [120.0, 80.0],
                size: [880.0, 600.0],
            })
        );

        let value = serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            value["windowGeometry"]["editorSettings"]["pos"],
            serde_json::json!([120.0, 80.0])
        );
        assert_eq!(value["schemaVersion"], CURRENT_SCHEMA_VERSION);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn schema_v2_file_gains_empty_geometry_beginner_default_and_drops_invalid_entries() {
        let path = temp_path("schema-v2.json");
        fs::write(
            &path,
            br#"{
                "schemaVersion": 2,
                "darkTheme": false,
                "windowGeometry": {
                    "editorSettings": { "pos": [10, 20], "size": [880, 600] },
                    "broken": { "pos": [0, 0], "size": [0, 600] }
                }
            }"#,
        )
        .unwrap();

        let (preferences, migrated) = EditorPreferences::load_from_with_migration(&path).unwrap();
        assert!(migrated);
        assert_eq!(preferences.schema_version, CURRENT_SCHEMA_VERSION);
        assert!(preferences.beginner_mode);
        assert_eq!(preferences.window_geometry.len(), 1);
        assert_eq!(
            preferences.window_geometry.get("editorSettings"),
            Some(&WindowGeometry {
                pos: [10.0, 20.0],
                size: [880.0, 600.0],
            })
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn outliner_expansion_round_trips_and_legacy_files_gain_an_empty_map() {
        let path = temp_path("expanded-round-trip.json");
        let mut preferences = EditorPreferences::default();
        preferences.expanded_by_project.insert(
            "C:/projects/demo/scenes/main.velascene".to_owned(),
            vec![101, 102, 118],
        );
        preferences.save_to(&path).unwrap();

        let loaded = EditorPreferences::load_from(&path).unwrap();
        assert_eq!(
            loaded
                .expanded_by_project
                .get("C:/projects/demo/scenes/main.velascene"),
            Some(&vec![101, 102, 118])
        );
        let value = serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            value["expandedByProject"]["C:/projects/demo/scenes/main.velascene"],
            serde_json::json!([101, 102, 118])
        );
        fs::remove_file(path).unwrap();

        // A schema-3 file written before the field existed loads with an
        // empty map (serde default on the struct), not an error.
        let legacy = temp_path("expanded-legacy.json");
        fs::write(&legacy, br#"{"schemaVersion": 3, "darkTheme": false}"#).unwrap();
        let (preferences, migrated) = EditorPreferences::load_from_with_migration(&legacy).unwrap();
        assert!(!migrated);
        assert!(preferences.expanded_by_project.is_empty());
        fs::remove_file(legacy).unwrap();
    }

    #[test]
    fn outliner_expansion_is_deduped_and_capped_on_validate() {
        let mut preferences = EditorPreferences::default();
        // The zzz- prefix sorts after every p… key below, so this entry is
        // the one the path-order cap keeps.
        preferences.expanded_by_project.insert(
            "C:/projects/zzz-demo/main.velascene".to_owned(),
            (0..5000_u64).chain([7, 7]).collect(),
        );
        preferences
            .expanded_by_project
            .insert(String::new(), vec![1]);
        for index in 0..80_u64 {
            preferences
                .expanded_by_project
                .insert(format!("C:/projects/p{index}/main.velascene"), vec![1]);
        }
        preferences.validate();

        assert!(!preferences.expanded_by_project.contains_key(""));
        assert_eq!(preferences.expanded_by_project.len(), MAX_EXPANDED_SCENES);
        let ids = preferences
            .expanded_by_project
            .get("C:/projects/zzz-demo/main.velascene")
            .expect("the demo scene survives the path-order cap");
        assert_eq!(ids.len(), MAX_EXPANDED_IDS_PER_SCENE);
        let mut deduped = ids.clone();
        deduped.dedup();
        assert_eq!(
            ids.len(),
            deduped.len(),
            "ids must be unique after validate"
        );
    }

    #[test]
    fn tour_completed_round_trips_and_legacy_files_default_to_not_completed() {
        let path = temp_path("tour-completed.json");
        let preferences = EditorPreferences {
            tour_completed: true,
            ..EditorPreferences::default()
        };
        preferences.save_to(&path).unwrap();

        let loaded = EditorPreferences::load_from(&path).unwrap();
        assert!(loaded.tour_completed);
        let value = serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(value["tourCompleted"], serde_json::json!(true));
        assert_eq!(value["schemaVersion"], CURRENT_SCHEMA_VERSION);
        fs::remove_file(path).unwrap();

        // A schema-3 file written before the field existed loads with
        // the tour not completed (serde default on the struct), not an
        // error, and save/load is stable afterwards.
        let legacy = temp_path("tour-legacy.json");
        fs::write(&legacy, br#"{"schemaVersion": 3, "darkTheme": false}"#).unwrap();
        let (preferences, migrated) = EditorPreferences::load_from_with_migration(&legacy).unwrap();
        assert!(!migrated);
        assert!(!preferences.tour_completed);
        fs::remove_file(legacy).unwrap();
    }
}
