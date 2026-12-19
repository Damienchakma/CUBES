//! Stable engine-wide types, project format, and filesystem sandboxing.

pub mod error;
pub mod ids;
pub mod math;
pub mod panic_log;
pub mod preferences;
pub mod project;
pub mod reload;
pub mod save;

pub use error::{Error, Result};
pub use ids::{AssetId, EntityId, SceneId};
pub use math::{Degrees, Radians};
pub use preferences::{
    BottomDockTab, DEFAULT_LOOK_SENSITIVITY, EditorPreferences, FixedDockLayout, InspectorDockTab,
    MAX_LOOK_SENSITIVITY, MIN_LOOK_SENSITIVITY, McpServerConfig, McpTransport,
};
pub use project::{
    GraphicsBackend, GraphicsPreset, Project, ProjectManifest, ProjectPaths, RenderSettings,
};
pub use save::{read_save, write_save};
