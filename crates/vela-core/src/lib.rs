//! Stable engine-wide types, project format, and filesystem sandboxing.

pub mod error;
pub mod ids;
pub mod math;
pub mod preferences;
pub mod project;

pub use error::{Error, Result};
pub use ids::{AssetId, EntityId, SceneId};
pub use math::{Degrees, Radians};
pub use preferences::{EditorPreferences, McpServerConfig, McpTransport};
pub use project::{
    GraphicsBackend, GraphicsPreset, Project, ProjectManifest, ProjectPaths, RenderSettings,
};
