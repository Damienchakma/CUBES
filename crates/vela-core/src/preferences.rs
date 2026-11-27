//! Per-user editor preferences.
//!
//! These settings live beside the user's configuration, never inside a project file. The schema is
//! versioned and every field has a safe default so a missing, old, or partially written file cannot
//! prevent the editor from starting.

use crate::{Error, Result, project::write_json_atomic};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const PREFERENCES_FILE: &str = "editor-preferences.json";
const CURRENT_SCHEMA_VERSION: u32 = 1;
const MAX_RECENT_PROJECTS: usize = 12;
const MIN_UI_SCALE: f32 = 0.5;
const MAX_UI_SCALE: f32 = 3.0;
const MIN_AUTOSAVE_SECONDS: u32 = 10;
const MAX_AUTOSAVE_SECONDS: u32 = 3_600;
const MAX_MCP_SERVERS: usize = 32;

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
    pub ui_scale: f32,
    pub show_hierarchy: bool,
    pub show_inspector: bool,
    pub show_bottom_panel: bool,
    pub show_status_bar: bool,
    pub autosave_enabled: bool,
    pub autosave_interval_seconds: u32,
    pub recent_projects: Vec<String>,
    pub mcp_servers: Vec<McpServerConfig>,
}

impl Default for EditorPreferences {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            dark_theme: true,
            ui_scale: 1.0,
            show_hierarchy: true,
            show_inspector: true,
            show_bottom_panel: true,
            show_status_bar: true,
            autosave_enabled: false,
            autosave_interval_seconds: 120,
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
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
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
            return Ok(Self::default());
        }
        preferences.validate();
        Ok(preferences)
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
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();

        assert_eq!(
            EditorPreferences::load_from(&path).unwrap(),
            EditorPreferences::default()
        );
        fs::remove_file(path).unwrap();
    }
}
