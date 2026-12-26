use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use vela_input::InputMap;

pub const PROJECT_FILE: &str = "project.vela.json";
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// The scheme scene data uses to address files inside a project:
/// `vela://assets/terrain` is `assets/terrain` under the project root.
///
/// It names project-relative paths, not a network resource: the rest of the
/// URI after `vela://` is a plain relative path, validated by the same
/// sandbox rules as every other project path.
pub const PROJECT_URI_SCHEME: &str = "vela://";

/// On-disk project metadata. Unknown fields are preserved for forward compatibility.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectManifest {
    pub schema_version: u32,
    pub name: String,
    pub version: String,
    pub main_scene: PathBuf,
    pub target: String,
    pub render: RenderSettings,
    /// Named input actions. Missing maps in legacy manifests receive the default bindings.
    #[serde(default)]
    pub input_map: InputMap,
    /// Extension fields written by other tools are retained when CUBES saves the manifest.
    #[serde(flatten, default)]
    pub extensions: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum GraphicsBackend {
    /// Prefer a native hardware adapter, then report an actionable error if none exists.
    #[default]
    Auto,
    Vulkan,
    #[serde(rename = "opengl")]
    OpenGl,
    #[serde(rename = "d3d12")]
    Direct3D12,
    Metal,
    /// Explicitly allow a CPU/software adapter. This is never selected silently.
    Software,
}

impl GraphicsBackend {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Vulkan => "vulkan",
            Self::OpenGl => "opengl",
            Self::Direct3D12 => "d3d12",
            Self::Metal => "metal",
            Self::Software => "software",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum GraphicsPreset {
    /// Reduced renderer cost for explicitly selected legacy hardware.
    Legacy,
    Low,
    /// The former name of `Medium`, kept so existing projects still load.
    #[default]
    Balanced,
    Medium,
    High,
    Ultra,
    Cinematic,
    /// Keep the individual project values unchanged.
    Custom,
}

impl GraphicsPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Legacy => "legacy",
            Self::Low => "low",
            Self::Balanced => "balanced",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Ultra => "ultra",
            Self::Cinematic => "cinematic",
            Self::Custom => "custom",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RenderSettings {
    /// Graphics API selection used by the editor and standalone runtime.
    pub backend: GraphicsBackend,
    /// Quality preset used when explicitly applying project graphics settings.
    pub preset: GraphicsPreset,
    /// Output resolution used by exported games.
    pub width: u32,
    pub height: u32,
    /// Editor/player window resolution, independent of the output resolution.
    pub window_width: u32,
    pub window_height: u32,
    /// Reserved static internal render scale; not applied by the current editor or runtime.
    pub internal_render_scale: f32,
    /// UI scale, independent from the 3D render resolution.
    pub ui_scale: f32,
    pub target_fps: u32,
    pub vsync: bool,
    pub msaa_samples: u32,
    /// Renderer-wide shadow toggle. Scene lights still choose whether they cast shadows.
    pub shadows_enabled: bool,
    pub shadow_resolution: u32,
    /// How far the shadows reach from the camera, in metres.
    ///
    /// The renderer splits this reach into cascades and fades shadows out over
    /// the last fifth of it, so surfaces beyond the reach are simply lit: they
    /// miss their shadows gracefully instead of showing a hard cut. A shorter
    /// reach concentrates the same shadow maps on the subjects that matter;
    /// 300 m (the default, and what projects written before this field existed
    /// load as) matches the renderer's historical hardcoded reach.
    #[serde(default = "default_shadow_distance")]
    pub shadow_distance: f32,
    /// How far opaque objects are drawn from the camera, in metres.
    ///
    /// This is the editor and runtime draw cutoff (and the reach of their
    /// spatial grids): an object further than this from the camera is not
    /// submitted at all. It replaces the hardcoded 160 m editor-zoom reach
    /// and 420 m runtime cutoff that made objects vanish a short walk away
    /// (see `docs/reports/render-distance-investigation.md`). It is not the
    /// camera far plane (scene cameras keep their own `far`, and the GPU
    /// still clips there) and it is not `shadow_distance`, which only bounds
    /// shadow cascades. 2000 m on a 24-bit depth buffer with a 0.1 m near
    /// plane is workable; the clamp allows up to 10000 m at the author's
    /// own depth-precision risk.
    #[serde(default = "default_view_distance")]
    pub view_distance: f32,
    /// How far grass and other vegetation cards are drawn, in metres.
    ///
    /// Vegetation is not cut off at this distance: inside it the population
    /// is thinned gradually by density (see `vela_renderer::keep_vegetation`),
    /// so this is the far end of the thinning range, not a cliff. The
    /// historical value is 420 m, which both hosts hardcoded; raising it
    /// extends the sparse far field, lowering it removes distant cards.
    /// Objects that are not vegetation ignore this setting and follow
    /// `view_distance` instead.
    #[serde(default = "default_foliage_distance")]
    pub foliage_distance: f32,
    /// How far instances inside an `Instances` batch are drawn from the camera,
    /// in metres. `0` (the default) draws every instance — the full-fidelity
    /// mode of imported scatter scenes. A positive value bounds the per-frame
    /// instance and triangle workload of scenes with millions of instances;
    /// the original scene data is untouched, only the draw range is limited.
    #[serde(default)]
    pub instance_distance: f32,
    /// Reserved dynamic resolution factor; not applied by the current editor or runtime.
    pub dynamic_resolution_scale: f32,
    /// HDR exposure multiplier used by the post-processing pass.
    #[serde(default = "default_exposure")]
    pub exposure: f32,
    #[serde(default)]
    pub bloom: bool,
    #[serde(default = "default_bloom_threshold")]
    pub bloom_threshold: f32,
    #[serde(default = "default_bloom_intensity")]
    pub bloom_intensity: f32,
    /// Multiplier for the wind that moves the vegetation. Zero keeps the forest still.
    #[serde(default = "default_wind_strength")]
    pub wind_strength: f32,
    /// Whether the ambient occlusion is computed.
    ///
    /// The occlusion darkens the sky light where the sky is hidden: in a
    /// corner, under a table, between two walls. It costs a pass over the
    /// whole geometry and a pass over every pixel.
    #[serde(default = "default_ambient_occlusion")]
    pub ambient_occlusion: bool,
    /// Render the runtime with the path tracer instead of the rasterizer.
    ///
    /// The image accumulates progressively: each frame adds bounded samples
    /// and the accumulation resets when the camera or scene changes. Off by
    /// default; the rasterizer stays the standard renderer and the fallback.
    #[serde(default)]
    pub path_tracing: bool,
    /// Samples per pixel the progressive path tracer aims for (each frame
    /// adds one pass until the target is reached).
    #[serde(default = "default_path_trace_samples")]
    pub path_trace_samples: u32,
    /// The path-traced image's resolution as a fraction of the window.
    #[serde(default = "default_path_trace_scale")]
    pub path_trace_scale: f32,
    /// Denoise the accumulated path-traced image before display.
    ///
    /// The edge-aware filter cleans the residual noise of the average
    /// without blurring across colour edges.
    #[serde(default = "default_path_trace_denoise")]
    pub path_trace_denoise: bool,
    /// How far the search for the occlusion reaches, in metres.
    ///
    /// Only the geometry within this distance of a surface can darken it.
    #[serde(default = "default_ambient_occlusion_radius")]
    pub ambient_occlusion_radius: f32,
    /// Extension fields written by other tools are retained when CUBES saves the manifest.
    #[serde(flatten, default)]
    pub extensions: BTreeMap<String, serde_json::Value>,
}

fn default_path_trace_samples() -> u32 {
    64
}

fn default_path_trace_scale() -> f32 {
    0.5
}

fn default_path_trace_denoise() -> bool {
    true
}
impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            backend: GraphicsBackend::default(),
            preset: GraphicsPreset::default(),
            width: 1920,
            height: 1080,
            window_width: 1280,
            window_height: 720,
            internal_render_scale: 1.0,
            ui_scale: 1.0,
            target_fps: 60,
            vsync: true,
            msaa_samples: 1,
            shadows_enabled: true,
            shadow_resolution: 1024,
            shadow_distance: default_shadow_distance(),
            view_distance: default_view_distance(),
            foliage_distance: default_foliage_distance(),
            instance_distance: 0.0,
            dynamic_resolution_scale: 1.0,
            exposure: default_exposure(),
            bloom: false,
            bloom_threshold: default_bloom_threshold(),
            bloom_intensity: default_bloom_intensity(),
            wind_strength: default_wind_strength(),
            ambient_occlusion: default_ambient_occlusion(),
            path_tracing: false,
            path_trace_samples: default_path_trace_samples(),
            path_trace_scale: default_path_trace_scale(),
            path_trace_denoise: default_path_trace_denoise(),
            ambient_occlusion_radius: default_ambient_occlusion_radius(),
            extensions: BTreeMap::new(),
        }
    }
}

impl RenderSettings {
    /// Applies concrete renderer values for a named quality preset.
    ///
    /// Individual values remain editable afterwards; choosing `Custom` preserves them.
    pub fn apply_preset(&mut self) {
        // `view_distance` is deliberately preset-owned: the number of
        // candidates the spatial grid visits grows with the disc area, so
        // the weak tiers keep a short reach (600 m, just past the old
        // hardcoded 420 m runtime cutoff) and Balanced and up take the
        // 2000 m default that makes a whole village—and its Presence
        // heads ~250 m out—visible together. `foliage_distance` is not
        // preset-owned (like `shadow_distance`): every preset keeps the
        // historical 420 m thinning cap, and editing it in the UI flips
        // the preset to Custom, which is how the far field is extended.
        match self.preset {
            GraphicsPreset::Legacy => {
                self.view_distance = 600.0;
                self.shadows_enabled = false;
                self.shadow_resolution = 512;
                self.msaa_samples = 1;
                self.target_fps = 60;
                self.vsync = true;
                self.bloom = false;
                self.exposure = 1.0;
                self.ambient_occlusion = false;
            }
            GraphicsPreset::Low => {
                self.view_distance = 600.0;
                self.shadows_enabled = true;
                self.shadow_resolution = 512;
                self.msaa_samples = 1;
                self.target_fps = 60;
                self.vsync = true;
                self.bloom = false;
                self.exposure = 1.0;
                self.ambient_occlusion = false;
            }
            GraphicsPreset::Balanced | GraphicsPreset::Medium => {
                self.view_distance = default_view_distance();
                self.shadows_enabled = true;
                self.shadow_resolution = 1024;
                self.msaa_samples = 1;
                self.target_fps = 60;
                self.vsync = true;
                self.bloom = true;
                self.bloom_intensity = 0.35;
                self.exposure = 1.0;
                self.ambient_occlusion = true;
            }
            GraphicsPreset::High => {
                self.view_distance = default_view_distance();
                self.shadows_enabled = true;
                self.shadow_resolution = 2048;
                self.msaa_samples = 1;
                self.target_fps = 120;
                self.vsync = true;
                self.bloom = true;
                self.bloom_intensity = 0.55;
                self.exposure = 1.05;
                self.ambient_occlusion = true;
            }
            GraphicsPreset::Ultra => {
                self.view_distance = default_view_distance();
                self.shadows_enabled = true;
                self.shadow_resolution = 4096;
                self.msaa_samples = 1;
                self.target_fps = 180;
                self.vsync = true;
                self.bloom = true;
                self.bloom_intensity = 0.7;
                self.exposure = 1.1;
                self.ambient_occlusion = true;
            }
            GraphicsPreset::Cinematic => {
                self.view_distance = default_view_distance();
                self.shadows_enabled = true;
                self.shadow_resolution = 4096;
                self.msaa_samples = 4;
                self.target_fps = 180;
                self.vsync = true;
                self.bloom = true;
                self.bloom_intensity = 0.8;
                self.exposure = 1.15;
                self.ambient_occlusion = true;
            }
            GraphicsPreset::Custom => {}
        }
        self.validate();
    }

    /// Returns the concrete renderer values represented by this preset.
    ///
    /// Named presets are startup macros. `Custom` keeps the stored individual values.
    pub fn effective_values(&self) -> Self {
        let mut settings = self.clone();
        settings.apply_preset();
        settings
    }

    /// Clamps hand-edited values to ranges the current renderer can honour.
    pub fn validate(&mut self) {
        self.width = self.width.clamp(1, 16_384);
        self.height = self.height.clamp(1, 16_384);
        self.window_width = self.window_width.clamp(320, 7_680);
        self.window_height = self.window_height.clamp(240, 4_320);
        self.internal_render_scale = finite_scale(self.internal_render_scale, 1.0);
        self.internal_render_scale = self.internal_render_scale.clamp(0.25, 2.0);
        self.ui_scale = finite_scale(self.ui_scale, 1.0).clamp(0.5, 3.0);
        self.target_fps = self.target_fps.min(240);
        self.msaa_samples = match self.msaa_samples {
            2 => 2,
            4 => 4,
            _ => 1,
        };
        self.shadow_resolution = self.shadow_resolution.clamp(256, 4_096);
        self.shadow_distance =
            finite_scale(self.shadow_distance, default_shadow_distance()).clamp(30.0, 1000.0);
        self.view_distance =
            finite_scale(self.view_distance, default_view_distance()).clamp(100.0, 10_000.0);
        self.foliage_distance =
            finite_scale(self.foliage_distance, default_foliage_distance()).clamp(50.0, 5000.0);
        self.instance_distance = if self.instance_distance.is_finite() {
            self.instance_distance.clamp(0.0, 10_000.0)
        } else {
            0.0
        };
        self.ambient_occlusion_radius =
            finite_scale(self.ambient_occlusion_radius, 1.0).clamp(0.05, 100.0);
        self.dynamic_resolution_scale =
            finite_scale(self.dynamic_resolution_scale, 1.0).clamp(0.25, 2.0);
        self.wind_strength = finite_scale(self.wind_strength, 1.0).clamp(0.0, 8.0);
        self.path_trace_samples = self.path_trace_samples.clamp(1, 4096);
        self.path_trace_scale =
            finite_scale(self.path_trace_scale, default_path_trace_scale()).clamp(0.1, 1.0);
    }
}

/// The default reach of the shadows from the camera, in metres: the value the
/// renderer used before the reach became a project setting.
fn default_shadow_distance() -> f32 {
    300.0
}

/// The default distance opaque objects are drawn to, in metres.
///
/// Sized so a whole authored scene (the village is ~330 m across, its
/// Presence heads ~250 m from the spawn camera) is visible together;
/// the old hardcoded editor/runtime cutoffs were 160 m and 420 m.
fn default_view_distance() -> f32 {
    2000.0
}

/// The default far end of the vegetation thinning range, in metres: the
/// cap both hosts hardcoded before it became a project setting.
fn default_foliage_distance() -> f32 {
    420.0
}

fn default_exposure() -> f32 {
    1.0
}

fn default_bloom_threshold() -> f32 {
    1.15
}

fn default_bloom_intensity() -> f32 {
    0.55
}

/// The default strength of the wind that moves the vegetation.
fn default_wind_strength() -> f32 {
    1.0
}

/// The default state of the ambient occlusion.
fn default_ambient_occlusion() -> bool {
    true
}

/// The default reach of the search for the ambient occlusion, in metres.
fn default_ambient_occlusion_radius() -> f32 {
    1.0
}

fn finite_scale(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

/// Canonical project paths and sandbox checks.
#[derive(Clone, Debug)]
pub struct ProjectPaths {
    root: PathBuf,
}

impl ProjectPaths {
    pub fn new(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        let root = root.canonicalize().map_err(|source| Error::Io {
            path: root.clone(),
            source,
        })?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn manifest_path(&self) -> PathBuf {
        self.root.join(PROJECT_FILE)
    }

    pub fn assets_dir(&self) -> PathBuf {
        self.root.join("assets")
    }

    pub fn scenes_dir(&self) -> PathBuf {
        self.root.join("scenes")
    }

    pub fn scripts_dir(&self) -> PathBuf {
        self.root.join("scripts")
    }

    pub fn builds_dir(&self) -> PathBuf {
        self.root.join("builds")
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.root.join(".vela")
    }

    /// Resolve an existing project-relative path and reject traversal or symlink escapes.
    pub fn resolve_existing(&self, relative: impl AsRef<Path>) -> Result<PathBuf> {
        let relative = relative.as_ref();
        validate_relative(relative)?;
        let candidate = self.root.join(relative);
        let canonical = candidate.canonicalize().map_err(|source| Error::Io {
            path: candidate.clone(),
            source,
        })?;
        if !canonical.starts_with(&self.root) {
            return Err(Error::SandboxViolation(relative.to_path_buf()));
        }
        Ok(canonical)
    }

    /// Resolve a path whose parent exists. The final component may not exist yet.
    pub fn resolve_for_write(&self, relative: impl AsRef<Path>) -> Result<PathBuf> {
        let relative = relative.as_ref();
        validate_relative(relative)?;
        let candidate = self.root.join(relative);
        let parent = candidate
            .parent()
            .ok_or_else(|| Error::SandboxViolation(relative.to_path_buf()))?;
        let canonical_parent = parent.canonicalize().map_err(|source| Error::Io {
            path: parent.to_path_buf(),
            source,
        })?;
        if !canonical_parent.starts_with(&self.root) {
            return Err(Error::SandboxViolation(relative.to_path_buf()));
        }
        Ok(canonical_parent.join(
            candidate
                .file_name()
                .ok_or_else(|| Error::SandboxViolation(relative.to_path_buf()))?,
        ))
    }

    /// The project-relative path a `vela://` URI addresses.
    ///
    /// The scheme is optional: a plain relative path is returned unchanged,
    /// so data authored before the scheme existed keeps resolving. After
    /// `vela://` the URI is a path inside the project root
    /// (`vela://assets/terrain/0_0.velaterrain`); there is no authority
    /// component and no leading slash. Traversal and absolute paths are
    /// rejected later by the sandbox checks.
    pub fn uri_path(uri: &str) -> &Path {
        Path::new(uri.strip_prefix(PROJECT_URI_SCHEME).unwrap_or(uri))
    }

    /// Resolve an existing `vela://` URI inside the project.
    pub fn resolve_uri(&self, uri: &str) -> Result<PathBuf> {
        self.resolve_existing(Self::uri_path(uri))
    }

    /// Resolve a `vela://` URI whose parent exists (the target may not).
    pub fn resolve_uri_for_write(&self, uri: &str) -> Result<PathBuf> {
        self.resolve_for_write(Self::uri_path(uri))
    }
}

fn validate_relative(path: &Path) -> Result<()> {
    if path.as_os_str().is_empty() || path.is_absolute() {
        return Err(Error::SandboxViolation(path.to_path_buf()));
    }
    for component in path.components() {
        match component {
            Component::Normal(_) => {}
            _ => return Err(Error::SandboxViolation(path.to_path_buf())),
        }
    }
    Ok(())
}

/// An opened CUBES project.
#[derive(Clone, Debug)]
pub struct Project {
    paths: ProjectPaths,
    manifest: ProjectManifest,
    manifest_snapshot: Vec<u8>,
}

impl Project {
    pub fn create(root: impl AsRef<Path>, name: impl Into<String>) -> Result<Self> {
        let root = root.as_ref();
        fs::create_dir_all(root).map_err(|source| Error::Io {
            path: root.to_path_buf(),
            source,
        })?;
        let paths = ProjectPaths::new(root)?;
        if paths.manifest_path().exists() {
            return Err(Error::ProjectExists(paths.root().to_path_buf()));
        }

        let paths = ProjectPaths::new(root)?;
        for directory in [
            paths.assets_dir(),
            paths.scenes_dir(),
            paths.scripts_dir(),
            paths.builds_dir(),
            paths.cache_dir(),
        ] {
            fs::create_dir_all(&directory).map_err(|source| Error::Io {
                path: directory.clone(),
                source,
            })?;
        }

        let manifest = ProjectManifest {
            schema_version: CURRENT_SCHEMA_VERSION,
            name: name.into(),
            version: "0.1.0".to_owned(),
            main_scene: PathBuf::from("scenes/main.velascene"),
            target: default_target(),
            render: RenderSettings::default(),
            input_map: InputMap::default(),
            extensions: BTreeMap::new(),
        };
        write_json_atomic(&paths.manifest_path(), &manifest)?;
        let manifest_snapshot = fs::read(paths.manifest_path()).map_err(|source| Error::Io {
            path: paths.manifest_path(),
            source,
        })?;
        Ok(Self {
            paths,
            manifest,
            manifest_snapshot,
        })
    }

    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let paths = ProjectPaths::new(root)?;
        let bytes = fs::read(paths.manifest_path()).map_err(|source| Error::Io {
            path: paths.manifest_path(),
            source,
        })?;
        let mut manifest: ProjectManifest = serde_json::from_slice(&bytes)?;
        if manifest.schema_version > CURRENT_SCHEMA_VERSION {
            return Err(Error::InvalidManifest(format!(
                "schema version {} is newer than supported version {CURRENT_SCHEMA_VERSION}",
                manifest.schema_version
            )));
        }
        manifest
            .input_map
            .validate()
            .map_err(|error| Error::InvalidManifest(error.to_string()))?;
        manifest.render.validate();
        Ok(Self {
            paths,
            manifest,
            manifest_snapshot: bytes,
        })
    }

    pub fn paths(&self) -> &ProjectPaths {
        &self.paths
    }

    pub fn manifest(&self) -> &ProjectManifest {
        &self.manifest
    }

    pub fn manifest_mut(&mut self) -> &mut ProjectManifest {
        &mut self.manifest
    }

    pub fn save_manifest(&mut self) -> Result<()> {
        let path = self.paths.manifest_path();
        let current = fs::read(&path).map_err(|source| Error::Io {
            path: path.clone(),
            source,
        })?;
        if current != self.manifest_snapshot {
            return Err(Error::ManifestChanged(path));
        }
        write_json_atomic(&path, &self.manifest)?;
        self.manifest_snapshot = fs::read(&path).map_err(|source| Error::Io {
            path: path.clone(),
            source,
        })?;
        Ok(())
    }
}

fn default_target() -> String {
    let os = std::env::consts::OS;
    let architecture = match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "arm64",
        "x86" => "x86",
        other => other,
    };
    format!("{os}-{architecture}")
}

pub fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(value)?;
    write_bytes_atomic(path, &bytes)
}

/// Writes bytes through a temporary file, then renames it into place.
///
/// A reader never sees a half-written file: the temporary is complete
/// before it replaces the target.
pub fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|source| Error::Io {
        path: parent.to_path_buf(),
        source,
    })?;
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, bytes).map_err(|source| Error::Io {
        path: temporary.clone(),
        source,
    })?;
    fs::rename(&temporary, path).map_err(|source| Error::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_round_trip_and_sandbox() {
        let temporary = std::env::temp_dir().join(format!(
            "vela-project-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let project = Project::create(&temporary, "Test Game").unwrap();
        assert_eq!(project.manifest().name, "Test Game");
        assert!(project.paths().scenes_dir().is_dir());
        assert!(project.paths().resolve_existing("scenes").is_ok());
        assert!(matches!(
            project.paths().resolve_existing("../outside"),
            Err(Error::SandboxViolation(_))
        ));
        fs::remove_dir_all(temporary).unwrap();
    }

    #[test]
    fn new_projects_target_the_host_and_use_separate_render_sizes() {
        let temporary = std::env::temp_dir().join(format!(
            "vela-target-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let project = Project::create(&temporary, "Host Target").unwrap();
        let expected = format!(
            "{}-{}",
            std::env::consts::OS,
            match std::env::consts::ARCH {
                "aarch64" => "arm64",
                other => other,
            }
        );
        assert_eq!(project.manifest().target, expected);
        assert_eq!(project.manifest().render.width, 1920);
        assert_eq!(project.manifest().render.height, 1080);
        assert_eq!(project.manifest().render.window_width, 1280);
        assert_eq!(project.manifest().render.window_height, 720);
        assert!(project.manifest().input_map.action("move").is_some());
        assert!(project.manifest().input_map.action("jump").is_some());
        fs::remove_dir_all(temporary).unwrap();
    }

    #[test]
    fn legacy_render_settings_receive_safe_defaults() {
        let temporary = std::env::temp_dir().join(format!(
            "vela-legacy-render-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&temporary).unwrap();
        fs::write(
            temporary.join(PROJECT_FILE),
            serde_json::to_vec_pretty(&serde_json::json!({
                "schemaVersion": 1,
                "name": "Legacy",
                "version": "0.1.0",
                "mainScene": "scenes/main.velascene",
                "target": "linux-arm64",
                "render": {
                    "width": 1280,
                    "height": 720,
                    "targetFps": 60,
                    "vsync": true,
                    "msaaSamples": 1,
                    "shadowResolution": 1024,
                    "dynamicResolutionScale": 1.0
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let project = Project::open(&temporary).unwrap();
        assert_eq!(project.manifest().render.width, 1280);
        assert_eq!(project.manifest().render.height, 720);
        assert_eq!(project.manifest().render.window_width, 1280);
        assert_eq!(project.manifest().render.window_height, 720);
        assert_eq!(project.manifest().render.internal_render_scale, 1.0);
        assert_eq!(project.manifest().render.ui_scale, 1.0);
        assert_eq!(project.manifest().render.backend, GraphicsBackend::Auto);
        assert_eq!(project.manifest().render.preset, GraphicsPreset::Balanced);
        assert!(project.manifest().render.shadows_enabled);
        assert_eq!(project.manifest().render.shadow_distance, 300.0);
        // The manifest predates the view/foliage distances: both take
        // their serde defaults (a named preset is NOT applied on load).
        assert_eq!(project.manifest().render.view_distance, 2000.0);
        assert_eq!(project.manifest().render.foliage_distance, 420.0);
        assert_eq!(
            project.manifest().input_map,
            vela_input::InputMap::default()
        );
        fs::remove_dir_all(temporary).unwrap();
    }

    #[test]
    fn manifest_extensions_are_preserved_and_external_changes_are_refused() {
        let temporary = std::env::temp_dir().join(format!(
            "vela-manifest-extension-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let project = Project::create(&temporary, "Extensions").unwrap();
        let manifest_path = project.paths().manifest_path();
        let mut value: serde_json::Value =
            serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        value["extension"] = serde_json::json!({ "enabled": true });
        value["render"]["futureOption"] = serde_json::json!("keep-me");
        fs::write(&manifest_path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();

        let mut project = Project::open(&temporary).unwrap();
        project.manifest_mut().name = "Updated".to_owned();
        project.save_manifest().unwrap();

        let mut value: serde_json::Value =
            serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        assert_eq!(value["extension"]["enabled"], true);
        assert_eq!(value["render"]["futureOption"], "keep-me");

        value["name"] = serde_json::json!("External edit");
        fs::write(&manifest_path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
        project.manifest_mut().name = "Stale editor edit".to_owned();
        assert!(matches!(
            project.save_manifest(),
            Err(Error::ManifestChanged(_))
        ));
        let value: serde_json::Value =
            serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        assert_eq!(value["name"], "External edit");
        fs::remove_dir_all(temporary).unwrap();
    }

    #[test]
    fn quality_presets_change_concrete_renderer_values() {
        let mut settings = RenderSettings {
            preset: GraphicsPreset::Legacy,
            ..RenderSettings::default()
        };
        settings.apply_preset();
        assert!(!settings.shadows_enabled);
        assert_eq!(settings.shadow_resolution, 512);
        assert_eq!(settings.target_fps, 60);
        // Legacy keeps the grid walk short: 600 m is just past the old
        // hardcoded 420 m runtime cutoff.
        assert_eq!(settings.view_distance, 600.0);

        settings.preset = GraphicsPreset::Low;
        settings.apply_preset();
        assert!(settings.shadows_enabled);
        assert_eq!(settings.shadow_resolution, 512);
        assert_eq!(settings.view_distance, 600.0);

        settings.preset = GraphicsPreset::Balanced;
        settings.apply_preset();
        assert_eq!(settings.shadow_resolution, 1024);
        assert_eq!(settings.view_distance, 2000.0);

        settings.preset = GraphicsPreset::Medium;
        settings.apply_preset();
        assert_eq!(settings.shadow_resolution, 1024);
        assert_eq!(settings.view_distance, 2000.0);

        settings.preset = GraphicsPreset::High;
        settings.apply_preset();
        assert_eq!(settings.shadow_resolution, 2048);
        assert_eq!(settings.view_distance, 2000.0);

        settings.preset = GraphicsPreset::Ultra;
        settings.apply_preset();
        assert!(settings.shadows_enabled);
        assert_eq!(settings.shadow_resolution, 4096);
        assert_eq!(settings.target_fps, 180);
        assert_eq!(settings.view_distance, 2000.0);

        settings.preset = GraphicsPreset::Cinematic;
        settings.apply_preset();
        assert!(settings.shadows_enabled);
        assert_eq!(settings.shadow_resolution, 4096);
        assert_eq!(settings.msaa_samples, 4);
        assert_eq!(settings.target_fps, 180);
        assert_eq!(settings.view_distance, 2000.0);

        settings.preset = GraphicsPreset::Legacy;
        settings.shadow_resolution = 2048;
        let effective = settings.effective_values();
        assert!(!effective.shadows_enabled);
        assert_eq!(effective.shadow_resolution, 512);
    }

    #[test]
    fn quality_presets_are_ordered_by_cost() {
        let resolution = |preset| {
            let mut settings = RenderSettings {
                preset,
                ..RenderSettings::default()
            };
            settings.apply_preset();
            settings.shadow_resolution
        };
        assert!(resolution(GraphicsPreset::Low) < resolution(GraphicsPreset::Medium));
        assert!(resolution(GraphicsPreset::Medium) < resolution(GraphicsPreset::High));
        assert!(resolution(GraphicsPreset::High) <= resolution(GraphicsPreset::Ultra));
        assert!(resolution(GraphicsPreset::Ultra) <= resolution(GraphicsPreset::Cinematic));
    }

    #[test]
    fn the_legacy_balanced_preset_name_still_loads() {
        let settings: RenderSettings = serde_json::from_str(
            r#"{"preset":"balanced","shadowResolution":1024,"targetFps":60,"vsync":true}"#,
        )
        .expect("render settings");
        assert_eq!(settings.preset, GraphicsPreset::Balanced);
        assert_eq!(settings.effective_values().shadow_resolution, 1024);
    }

    #[test]
    fn a_manifest_without_the_wind_strength_still_loads() {
        // The wind strength was added after the first forest projects were written, so
        // an old manifest has to keep working.
        let settings: RenderSettings =
            serde_json::from_str(r#"{"preset":"high"}"#).expect("render settings");
        assert_eq!(settings.wind_strength, 1.0);
    }

    #[test]
    fn the_wind_strength_is_clamped_to_a_sane_range() {
        let mut settings = RenderSettings {
            wind_strength: -3.0,
            ..RenderSettings::default()
        };
        settings.validate();
        assert_eq!(settings.wind_strength, 0.0);

        let mut settings = RenderSettings {
            wind_strength: f32::NAN,
            ..RenderSettings::default()
        };
        settings.validate();
        assert_eq!(settings.wind_strength, 1.0);

        let mut settings = RenderSettings {
            wind_strength: 99.0,
            ..RenderSettings::default()
        };
        settings.validate();
        assert_eq!(settings.wind_strength, 8.0);
    }

    #[test]
    fn a_manifest_without_the_shadow_distance_still_loads() {
        // The shadow reach was hardcoded in the renderer before it became a
        // project setting, so an old manifest has to keep working unchanged.
        let settings: RenderSettings =
            serde_json::from_str(r#"{"preset":"high"}"#).expect("render settings");
        assert_eq!(settings.shadow_distance, 300.0);
        assert_eq!(RenderSettings::default().shadow_distance, 300.0);
    }

    #[test]
    fn the_shadow_distance_is_clamped_to_a_sane_range() {
        let mut settings = RenderSettings {
            shadow_distance: 5.0,
            ..RenderSettings::default()
        };
        settings.validate();
        assert_eq!(settings.shadow_distance, 30.0);

        let mut settings = RenderSettings {
            shadow_distance: f32::NAN,
            ..RenderSettings::default()
        };
        settings.validate();
        assert_eq!(settings.shadow_distance, 300.0);

        let mut settings = RenderSettings {
            shadow_distance: 5000.0,
            ..RenderSettings::default()
        };
        settings.validate();
        assert_eq!(settings.shadow_distance, 1000.0);

        let mut settings = RenderSettings {
            shadow_distance: 200.0,
            ..RenderSettings::default()
        };
        settings.validate();
        assert_eq!(settings.shadow_distance, 200.0);
    }

    #[test]
    fn named_presets_keep_the_default_shadow_distance() {
        // Named presets never touched the reach while it was hardcoded, so
        // applying one must not change it away from the 300 m default.
        for preset in [
            GraphicsPreset::Legacy,
            GraphicsPreset::Low,
            GraphicsPreset::Balanced,
            GraphicsPreset::Medium,
            GraphicsPreset::High,
            GraphicsPreset::Ultra,
            GraphicsPreset::Cinematic,
            GraphicsPreset::Custom,
        ] {
            let mut settings = RenderSettings {
                preset,
                ..RenderSettings::default()
            };
            settings.apply_preset();
            assert_eq!(settings.shadow_distance, 300.0, "{preset:?}");
        }
    }

    #[test]
    fn a_manifest_without_view_or_foliage_distance_still_loads() {
        // Both distances were hardcoded cutoff constants before they
        // became project settings, so an old manifest has to keep
        // working: view distance takes the new 2000 m default and the
        // foliage cap keeps its historical 420 m.
        let settings: RenderSettings =
            serde_json::from_str(r#"{"preset":"high"}"#).expect("render settings");
        assert_eq!(settings.view_distance, 2000.0);
        assert_eq!(settings.foliage_distance, 420.0);
        assert_eq!(RenderSettings::default().view_distance, 2000.0);
        assert_eq!(RenderSettings::default().foliage_distance, 420.0);
    }

    #[test]
    fn view_and_foliage_distances_are_clamped_to_sane_ranges() {
        let mut settings = RenderSettings {
            view_distance: 5.0,
            foliage_distance: 5.0,
            ..RenderSettings::default()
        };
        settings.validate();
        assert_eq!(settings.view_distance, 100.0);
        assert_eq!(settings.foliage_distance, 50.0);

        let mut settings = RenderSettings {
            view_distance: f32::NAN,
            foliage_distance: f32::NAN,
            ..RenderSettings::default()
        };
        settings.validate();
        assert_eq!(settings.view_distance, 2000.0);
        assert_eq!(settings.foliage_distance, 420.0);

        let mut settings = RenderSettings {
            view_distance: 999_999.0,
            foliage_distance: 999_999.0,
            ..RenderSettings::default()
        };
        settings.validate();
        assert_eq!(settings.view_distance, 10_000.0);
        assert_eq!(settings.foliage_distance, 5000.0);

        let mut settings = RenderSettings {
            view_distance: 750.0,
            foliage_distance: 900.0,
            ..RenderSettings::default()
        };
        settings.validate();
        assert_eq!(settings.view_distance, 750.0);
        assert_eq!(settings.foliage_distance, 900.0);
    }

    #[test]
    fn named_presets_set_view_distance_but_keep_the_foliage_cap() {
        // View distance is preset-owned on purpose: the grid walk grows
        // with its disc area, so Legacy/Low stop at 600 m while Balanced
        // and up take the 2000 m default. The foliage cap is not owned
        // by any preset (like the shadow reach): applying one must not
        // move it away from the historical 420 m thinning end. Custom
        // keeps whatever the author stored for both.
        for (preset, view) in [
            (GraphicsPreset::Legacy, 600.0),
            (GraphicsPreset::Low, 600.0),
            (GraphicsPreset::Balanced, 2000.0),
            (GraphicsPreset::Medium, 2000.0),
            (GraphicsPreset::High, 2000.0),
            (GraphicsPreset::Ultra, 2000.0),
            (GraphicsPreset::Cinematic, 2000.0),
        ] {
            let mut settings = RenderSettings {
                preset,
                ..RenderSettings::default()
            };
            settings.apply_preset();
            assert_eq!(settings.view_distance, view, "{preset:?}");
            assert_eq!(settings.foliage_distance, 420.0, "{preset:?}");
        }
        let mut settings = RenderSettings {
            preset: GraphicsPreset::Custom,
            view_distance: 750.0,
            foliage_distance: 900.0,
            ..RenderSettings::default()
        };
        settings.apply_preset();
        assert_eq!(settings.view_distance, 750.0);
        assert_eq!(settings.foliage_distance, 900.0);
    }
}
