//! Asynchronous asset import and dependency tracking.

use sha2::Digest;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub mod filesystem;
pub mod import_status;
pub mod loader;
pub mod procedural;

pub use filesystem::{
    AssetUid, DirectoryCache, FileCache, FileSystemCache, ImportRecord, ScanChanges,
};
pub use import_status::{ImportStatus, ReimportReason, current_importer_version, import_status};
pub use loader::AsyncLoader;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedAsset {
    pub source_path: String,
    pub kind: AssetKind,
    pub imported_path: String,
    pub checksum: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AssetKind {
    Texture,
    Model,
    Audio,
    Scene,
    Script,
}

#[derive(Debug, thiserror::Error)]
pub enum AssetError {
    #[error("unsupported asset extension: {0}")]
    UnsupportedExtension(String),
    #[error("asset is missing: {0}")]
    Missing(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid asset file name: {0}")]
    InvalidName(String),
    #[error("image import failed: {0}")]
    Image(String),
    #[error("glTF import failed: {0}")]
    Gltf(String),
    #[error("asset cache error: {0}")]
    Cache(String),
}

/// Writes a file through a temporary file in the same directory, then renames it into place.
///
/// This keeps readers from observing a half-written file when the editor refreshes the project
/// filesystem cache.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), AssetError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "asset".to_owned());
    let temporary = path.with_file_name(format!(".{file_name}.tmp"));
    std::fs::write(&temporary, bytes)?;
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    std::fs::rename(&temporary, path)?;
    Ok(())
}

pub fn import_asset(source: &Path) -> Result<ImportedAsset, AssetError> {
    if !source.exists() {
        return Err(AssetError::Missing(source.display().to_string()));
    }
    let extension = source
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let kind = match extension.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "ktx2" => AssetKind::Texture,
        "gltf" | "glb" | "obj" => AssetKind::Model,
        "wav" | "ogg" | "mp3" => AssetKind::Audio,
        "velascene" => AssetKind::Scene,
        "lua" => AssetKind::Script,
        _ => return Err(AssetError::UnsupportedExtension(extension)),
    };
    let bytes = std::fs::read(source)?;
    let checksum = format!("{:x}", sha2::Sha256::digest(&bytes));
    validate_source(source, kind, &bytes)?;
    Ok(ImportedAsset {
        source_path: source.display().to_string(),
        kind,
        imported_path: source.display().to_string(),
        checksum,
    })
}

/// Rejects a file whose contents its kind cannot use, so a broken PNG or
/// glTF is reported at import instead of failing later in a renderer.
///
/// Textures are really decoded (image crate formats) or magic-checked
/// (KTX2, which the image crate cannot read); `.gltf` must be JSON with an
/// `asset` section and `.glb` must carry the container magic.
fn validate_source(source: &Path, kind: AssetKind, bytes: &[u8]) -> Result<(), AssetError> {
    let extension = source
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match kind {
        AssetKind::Texture => {
            if extension == "ktx2" {
                // The KTX2 identifier from the specification.
                const KTX2: [u8; 12] = [
                    0xAB, b'K', b'T', b'X', b' ', b'2', b'0', 0xBB, 0x0D, 0x0A, 0x1A, 0x0A,
                ];
                if !bytes.starts_with(&KTX2) {
                    return Err(AssetError::Image(format!(
                        "{} is not a KTX2 file",
                        source.display()
                    )));
                }
            } else {
                image::load_from_memory(bytes)
                    .map_err(|error| AssetError::Image(format!("{}: {error}", source.display())))?;
            }
        }
        AssetKind::Model => match extension.as_str() {
            "gltf" => {
                let document: serde_json::Value = serde_json::from_slice(bytes)
                    .map_err(|error| AssetError::Gltf(format!("{}: {error}", source.display())))?;
                if document.get("asset").is_none() {
                    return Err(AssetError::Gltf(format!(
                        "{} has no asset section",
                        source.display()
                    )));
                }
            }
            "glb" if !bytes.starts_with(b"glTF") => {
                return Err(AssetError::Gltf(format!(
                    "{} is not a GLB container",
                    source.display()
                )));
            }
            _ => {}
        },
        _ => {}
    }
    Ok(())
}

/// Copies a validated asset into a project-owned directory.
pub fn import_asset_into(
    source: &Path,
    destination_dir: &Path,
) -> Result<ImportedAsset, AssetError> {
    import_asset_into_with(source, destination_dir, &ImportSettings::default())
}

/// Per-asset import settings, stored in the sidecar's params map.
///
/// The map used to be empty; importers read their settings from it so a
/// project can configure one import without touching the global defaults.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportSettings {
    /// Copy the buffers and images a `.gltf` references next to it.
    pub gltf_dependencies: bool,
}

impl Default for ImportSettings {
    fn default() -> Self {
        Self {
            gltf_dependencies: true,
        }
    }
}

impl ImportSettings {
    /// The sidecar key of the glTF dependency setting.
    pub const GLTF_DEPENDENCIES: &'static str = "gltfDependencies";

    /// Reads the settings recorded in a sidecar's params map.
    ///
    /// Unknown keys are ignored here but stay in the map the sidecar was
    /// read from, so another importer's settings are not lost.
    pub fn from_params(params: &BTreeMap<String, String>) -> Self {
        let mut settings = Self::default();
        if let Some(value) = params.get(Self::GLTF_DEPENDENCIES) {
            settings.gltf_dependencies = value != "false";
        }
        settings
    }

    /// The settings as sidecar params.
    pub fn to_params(&self) -> BTreeMap<String, String> {
        BTreeMap::from([(
            Self::GLTF_DEPENDENCIES.to_owned(),
            self.gltf_dependencies.to_string(),
        )])
    }
}

/// Copies a validated asset into a project-owned directory, honoring
/// `settings` (recorded in the sidecar).
pub fn import_asset_into_with(
    source: &Path,
    destination_dir: &Path,
    settings: &ImportSettings,
) -> Result<ImportedAsset, AssetError> {
    let mut asset = import_asset(source)?;
    let name = source
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| AssetError::InvalidName(source.display().to_string()))?;
    if Path::new(name).file_name().and_then(|value| value.to_str()) != Some(name)
        || name == "."
        || name == ".."
    {
        return Err(AssetError::InvalidName(name.to_owned()));
    }
    std::fs::create_dir_all(destination_dir)?;
    let destination = unique_destination(destination_dir, name)?;
    std::fs::copy(source, &destination)?;
    let is_gltf = source
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case("gltf"));
    if is_gltf && settings.gltf_dependencies {
        copy_gltf_dependencies(source, destination_dir)?;
    }
    asset.imported_path = destination.display().to_string();
    write_import_record(&destination, asset.kind, settings)?;
    Ok(asset)
}

/// Writes a Godot-style `.import` sidecar next to an imported asset.
///
/// The sidecar records the importer, resource type and stable UID so the FileSystem dock can show
/// import status and later importers can decide whether a source needs reimporting.
fn write_import_record(
    destination: &Path,
    kind: AssetKind,
    settings: &ImportSettings,
) -> Result<(), AssetError> {
    let (importer, resource_type) = match kind {
        AssetKind::Texture => ("texture", "Texture2D"),
        AssetKind::Model => ("gltf", "Mesh"),
        AssetKind::Audio => ("wav", "AudioStream"),
        AssetKind::Scene => ("scene", "PackedScene"),
        AssetKind::Script => ("script", "Script"),
    };
    let relative = destination
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .ok_or_else(|| AssetError::InvalidName(destination.display().to_string()))?;
    let record = filesystem::ImportRecord {
        importer: importer.to_owned(),
        importer_version: 1,
        resource_type: resource_type.to_owned(),
        uid: AssetUid::for_path(&relative).as_str().to_owned(),
        path: Some(relative.clone()),
        valid: true,
        source_file: relative.clone(),
        dest_files: vec![relative],
        params: settings.to_params(),
    };
    filesystem::write_import_sidecar(destination, &record)
}

/// Copies the external buffers and images a `.gltf` file references.
///
/// The relative URIs are preserved, so the imported manifest resolves its dependencies from the
/// project's assets directory without rewriting. Data URIs are already self-contained.
fn copy_gltf_dependencies(source: &Path, destination_dir: &Path) -> Result<(), AssetError> {
    let text = std::fs::read_to_string(source)?;
    let Ok(document) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Ok(());
    };
    let mut uris = Vec::new();
    for key in ["buffers", "images"] {
        if let Some(entries) = document.get(key).and_then(serde_json::Value::as_array) {
            for entry in entries {
                if let Some(uri) = entry.get("uri").and_then(serde_json::Value::as_str) {
                    uris.push(uri.to_owned());
                }
            }
        }
    }
    let source_dir = source.parent().unwrap_or(Path::new("."));
    for uri in uris {
        if uri.starts_with("data:") {
            continue;
        }
        let relative = Path::new(&uri);
        if relative.is_absolute()
            || relative
                .components()
                .any(|component| matches!(component, std::path::Component::ParentDir))
        {
            return Err(AssetError::InvalidName(uri));
        }
        let dependency = source_dir.join(relative);
        let target = destination_dir.join(relative);
        if !path_taken(&dependency) {
            return Err(AssetError::Missing(dependency.display().to_string()));
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(&dependency, &target)?;
    }
    Ok(())
}

/// Returns a free sibling path so repeated drops never overwrite an existing project asset.
fn unique_destination(destination_dir: &Path, name: &str) -> Result<PathBuf, AssetError> {
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or(name);
    let extension = path.extension().and_then(|value| value.to_str());
    let candidate = destination_dir.join(name);
    if !path_taken(&candidate) {
        return Ok(candidate);
    }
    for index in 2..10_000 {
        let file_name = match extension {
            Some(extension) => format!("{stem} ({index}).{extension}"),
            None => format!("{stem} ({index})"),
        };
        let candidate = destination_dir.join(file_name);
        if !path_taken(&candidate) {
            return Ok(candidate);
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        format!("no free import name for {name}"),
    )
    .into())
}

/// Uses metadata rather than `exists` so a dangling symlink cannot redirect a copy outside
/// the project.
fn path_taken(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn import_settings_round_trip_and_change_the_import() {
        // Params round-trip; unknown keys are ignored, not fatal.
        let settings = ImportSettings {
            gltf_dependencies: false,
        };
        let params = settings.to_params();
        assert_eq!(ImportSettings::from_params(&params), settings);
        assert_eq!(
            ImportSettings::from_params(&BTreeMap::new()),
            ImportSettings::default()
        );

        let root = std::env::temp_dir().join(format!(
            "vela-assets-settings-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("source/textures")).unwrap();
        let manifest = r#"{
  "asset": { "version": "2.0" },
  "images": [ { "uri": "textures/albedo.png" } ]
}"#;
        std::fs::write(root.join("source/model.gltf"), manifest).unwrap();
        std::fs::write(root.join("source/textures/albedo.png"), b"png").unwrap();

        // With the setting off, the dependency is not copied...
        let imported = import_asset_into_with(
            &root.join("source/model.gltf"),
            &root.join("assets"),
            &settings,
        )
        .unwrap();
        assert!(!root.join("assets/textures/albedo.png").exists());
        // ...and the sidecar records why.
        let sidecar = filesystem::read_import_sidecar(Path::new(&imported.imported_path)).unwrap();
        assert_eq!(
            sidecar.params.get(ImportSettings::GLTF_DEPENDENCIES),
            Some(&"false".to_owned())
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_broken_file_is_rejected_at_import() {
        let root = std::env::temp_dir().join(format!(
            "vela-assets-validate-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();

        // A PNG that is not an image is refused...
        let broken = root.join("broken.png");
        std::fs::write(&broken, b"not a png").unwrap();
        assert!(matches!(import_asset(&broken), Err(AssetError::Image(_))));
        // ...and a real one imports.
        let good = root.join("good.png");
        image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]))
            .save(&good)
            .unwrap();
        assert!(import_asset(&good).is_ok());

        // KTX2 is magic-checked (the image crate cannot read it).
        let broken = root.join("broken.ktx2");
        std::fs::write(&broken, b"nope").unwrap();
        assert!(matches!(import_asset(&broken), Err(AssetError::Image(_))));
        let good = root.join("good.ktx2");
        std::fs::write(
            &good,
            [
                0xAB, b'K', b'T', b'X', b' ', b'2', b'0', 0xBB, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0,
            ],
        )
        .unwrap();
        assert!(import_asset(&good).is_ok());

        // A glTF must be JSON with an asset section.
        let broken = root.join("broken.gltf");
        std::fs::write(&broken, b"{ not json").unwrap();
        assert!(matches!(import_asset(&broken), Err(AssetError::Gltf(_))));
        let broken = root.join("empty.gltf");
        std::fs::write(&broken, br#"{"scenes":[]}"#).unwrap();
        assert!(matches!(import_asset(&broken), Err(AssetError::Gltf(_))));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn import_copies_asset_and_preserves_checksum() {
        let root = std::env::temp_dir().join(format!(
            "vela-assets-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("source")).unwrap();
        let source = root.join("source/level.lua");
        std::fs::write(&source, b"function on_update() end").unwrap();

        let asset = import_asset_into(&source, &root.join("assets")).unwrap();
        assert_eq!(asset.kind, AssetKind::Script);
        assert_eq!(
            PathBuf::from(asset.imported_path),
            root.join("assets").join("level.lua")
        );
        assert_eq!(
            import_asset(&root.join("assets/level.lua"))
                .unwrap()
                .checksum,
            asset.checksum
        );

        let sidecar = filesystem::read_import_sidecar(&root.join("assets/level.lua")).unwrap();
        assert_eq!(sidecar.importer, "script");
        assert_eq!(sidecar.resource_type, "Script");
        assert!(sidecar.valid);
        assert!(sidecar.uid.starts_with("uid://"));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn gltf_import_copies_external_dependencies() {
        let root = std::env::temp_dir().join(format!(
            "vela-assets-gltf-deps-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("source/textures")).unwrap();
        let manifest = r#"{
  "asset": { "version": "2.0" },
  "buffers": [ { "uri": "mesh.bin", "byteLength": 4 } ],
  "images": [ { "uri": "textures/albedo.png" } ]
}"#;
        std::fs::write(root.join("source/model.gltf"), manifest).unwrap();
        std::fs::write(root.join("source/mesh.bin"), b"bin").unwrap();
        std::fs::write(root.join("source/textures/albedo.png"), b"png").unwrap();

        let imported =
            import_asset_into(&root.join("source/model.gltf"), &root.join("assets")).unwrap();
        let assets = PathBuf::from(imported.imported_path);
        assert!(assets.exists());
        assert!(assets.parent().unwrap().join("mesh.bin").exists());
        assert!(
            assets
                .parent()
                .unwrap()
                .join("textures/albedo.png")
                .exists()
        );

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn import_does_not_overwrite_an_existing_asset_name() {
        let root = std::env::temp_dir().join(format!(
            "vela-assets-dupe-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(root.join("source")).unwrap();
        let source = root.join("source/model.glb");
        // A minimal GLB container: the magic, then anything.
        std::fs::write(&source, b"glTF-first").unwrap();

        let first = import_asset_into(&source, &root.join("assets")).unwrap();
        std::fs::write(&source, b"glTF-second").unwrap();
        let second = import_asset_into(&source, &root.join("assets")).unwrap();

        assert_eq!(
            PathBuf::from(first.imported_path),
            root.join("assets/model.glb")
        );
        assert_eq!(
            PathBuf::from(second.imported_path),
            root.join("assets/model (2).glb")
        );
        assert_eq!(
            std::fs::read(root.join("assets/model.glb")).unwrap(),
            b"glTF-first"
        );
        assert_eq!(
            std::fs::read(root.join("assets/model (2).glb")).unwrap(),
            b"glTF-second"
        );

        std::fs::remove_dir_all(root).unwrap();
    }
}
