//! Whether an imported asset is still up to date.
//!
//! A sidecar records the importer and its version at the time of the
//! import. Comparing that version with this build's tells the editor (or
//! the CLI) that an asset has to be imported again after an importer
//! changed, instead of silently using an outdated artifact.

use std::path::Path;

use crate::filesystem::{ImportRecord, read_import_sidecar};

/// Why an existing import is out of date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReimportReason {
    /// The sidecar records a failed import.
    Invalid,
    /// The importer's output changed since the import ran.
    ImporterVersion { recorded: u32, current: u32 },
    /// A file the import produced is gone.
    DestinationMissing(String),
    /// The sidecar exists but could not be read.
    Unreadable(String),
}

impl std::fmt::Display for ReimportReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid => write!(formatter, "the last import failed"),
            Self::ImporterVersion { recorded, current } => {
                write!(formatter, "importer version {recorded} -> {current}")
            }
            Self::DestinationMissing(path) => {
                write!(formatter, "the imported file is missing: {path}")
            }
            Self::Unreadable(error) => write!(formatter, "the sidecar is unreadable: {error}"),
        }
    }
}

/// The import state of one source file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportStatus {
    /// No sidecar: the engine never imported it.
    NotImported,
    /// The sidecar is current.
    Current,
    /// The sidecar exists but the import has to run again.
    Stale(ReimportReason),
}

/// The importer version this build writes for `importer`.
///
/// Bump the entry when that importer's output changes, so every existing
/// import of it is redone.
pub fn current_importer_version(importer: &str) -> u32 {
    match importer {
        // Bump an entry when that importer's output changes.
        "texture" | "gltf" | "wav" | "scene" | "script" => 1,
        _ => 1,
    }
}

/// Reads the sidecar of `source` and decides whether it is up to date.
///
/// `NotImported` is not a problem: most project files are authored, not
/// imported. `Stale` is: an importer changed, the import failed, or the
/// imported artifact vanished.
pub fn import_status(source: &Path) -> ImportStatus {
    let sidecar = ImportRecord::sidecar_path(source);
    if !sidecar.exists() {
        return ImportStatus::NotImported;
    }
    let record = match read_import_sidecar(source) {
        Ok(record) => record,
        Err(error) => return ImportStatus::Stale(ReimportReason::Unreadable(error.to_string())),
    };
    if !record.valid {
        return ImportStatus::Stale(ReimportReason::Invalid);
    }
    let current = current_importer_version(&record.importer);
    if record.importer_version != current {
        return ImportStatus::Stale(ReimportReason::ImporterVersion {
            recorded: record.importer_version,
            current,
        });
    }
    // The sidecar lists its artifacts relative to the source's directory.
    let directory = source.parent().unwrap_or(Path::new("."));
    if let Some(missing) = record
        .dest_files
        .iter()
        .find(|destination| !directory.join(destination).exists())
    {
        return ImportStatus::Stale(ReimportReason::DestinationMissing(missing.clone()));
    }
    ImportStatus::Current
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filesystem::write_import_sidecar;

    fn temp_root(label: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "vela-import-status-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn record(version: u32) -> ImportRecord {
        ImportRecord {
            importer: "texture".to_owned(),
            importer_version: version,
            resource_type: "Texture2D".to_owned(),
            uid: "uid://test".to_owned(),
            // A compressed artifact, named differently from its source.
            path: Some("tex.imported.png".to_owned()),
            valid: true,
            source_file: "tex.png".to_owned(),
            dest_files: vec!["tex.imported.png".to_owned()],
            ..ImportRecord::default()
        }
    }

    #[test]
    fn a_file_without_a_sidecar_is_not_imported() {
        let root = temp_root("bare");
        let source = root.join("tex.png");
        std::fs::write(&source, b"png").unwrap();
        assert_eq!(import_status(&source), ImportStatus::NotImported);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_current_sidecar_reports_current() {
        let root = temp_root("current");
        let source = root.join("tex.png");
        std::fs::write(&source, b"png").unwrap();
        std::fs::write(root.join("tex.imported.png"), b"artifact").unwrap();
        write_import_sidecar(&source, &record(current_importer_version("texture"))).unwrap();
        assert_eq!(import_status(&source), ImportStatus::Current);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_old_importer_version_is_stale() {
        let root = temp_root("version");
        let source = root.join("tex.png");
        std::fs::write(&source, b"png").unwrap();
        write_import_sidecar(&source, &record(0)).unwrap();
        assert_eq!(
            import_status(&source),
            ImportStatus::Stale(ReimportReason::ImporterVersion {
                recorded: 0,
                current: 1
            })
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_failed_import_is_stale() {
        let root = temp_root("invalid");
        let source = root.join("tex.png");
        std::fs::write(&source, b"png").unwrap();
        let mut failed = record(1);
        failed.valid = false;
        write_import_sidecar(&source, &failed).unwrap();
        assert_eq!(
            import_status(&source),
            ImportStatus::Stale(ReimportReason::Invalid)
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_missing_artifact_is_stale() {
        let root = temp_root("dest");
        let source = root.join("tex.png");
        std::fs::write(&source, b"png").unwrap();
        write_import_sidecar(&source, &record(1)).unwrap();
        // The artifact was never written (or was deleted): stale.
        assert_eq!(
            import_status(&source),
            ImportStatus::Stale(ReimportReason::DestinationMissing(
                "tex.imported.png".to_owned()
            ))
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_unreadable_sidecar_is_stale() {
        let root = temp_root("unreadable");
        let source = root.join("tex.png");
        std::fs::write(&source, b"png").unwrap();
        std::fs::write(ImportRecord::sidecar_path(&source), b"\xff\xfe").unwrap();
        assert!(matches!(
            import_status(&source),
            ImportStatus::Stale(ReimportReason::Unreadable(_))
        ));
        std::fs::remove_dir_all(root).unwrap();
    }
}
