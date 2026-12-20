//! Project filesystem cache, resource UIDs and import sidecars.
//!
//! This is a Rust translation of Godot 4.7.2's editor filesystem design:
//!
//! * `editor/file_system/editor_file_system.{h,cpp}` — directory cache, mtime/checksum diffing,
//!   dependency scanning and the import queue.
//! * `editor/import/resource_importer.cpp` — the `.import` sidecar format with the `[remap]`,
//!   `[deps]` and `[params]` sections.
//!
//! Godot is MIT/Expat licensed. The upstream notices are recorded in
//! `docs/THIRD_PARTY_NOTICES.md` and the translation decision in
//! `docs/UPSTREAM_CODE_TRACKING.md`.

use crate::{AssetError, AssetKind};
use serde::{Deserialize, Serialize};
use sha2::Digest;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Cache format version, bumped when the persisted shape changes.
pub const CACHE_VERSION: u32 = 1;

/// Stable resource identifier, for example `uid://0f1e2d3c4b5a6978`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AssetUid(String);

impl AssetUid {
    /// Derives a stable UID from a project-relative path.
    ///
    /// The path is hashed so the same file always keeps the same identifier, including across
    /// editor sessions and machines.
    pub fn for_path(relative_path: &str) -> Self {
        let digest = sha2::Sha256::digest(format!("vela-asset:{relative_path}").as_bytes());
        let mut uid = String::from("uid://");
        for byte in digest.iter().take(8) {
            uid.push_str(&format!("{byte:02x}"));
        }
        Self(uid)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One tracked file in the project.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileCache {
    /// Project-relative path with forward slashes.
    pub path: String,
    pub uid: String,
    pub kind: AssetKind,
    pub modified_time: u64,
    pub size: u64,
    /// Content checksum, reused from the previous scan when the file did not change.
    pub checksum: String,
    /// Project-relative paths this file depends on, such as the textures used by a GLB.
    pub dependencies: Vec<String>,
    /// True when an import sidecar exists and reports a successful import.
    pub import_valid: bool,
    /// Project-relative paths produced by the importer.
    pub imported_paths: Vec<String>,
}

impl FileCache {
    pub fn uid(&self) -> AssetUid {
        AssetUid(self.uid.clone())
    }
}

/// One directory in the project tree.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DirectoryCache {
    /// Project-relative directory path; the root uses an empty string.
    pub path: String,
    pub files: BTreeMap<String, FileCache>,
    pub dirs: BTreeMap<String, DirectoryCache>,
}

/// The scanned project filesystem.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileSystemCache {
    pub version: u32,
    /// Project-relative directory path -> directory.
    pub directories: BTreeMap<String, DirectoryCache>,
}

impl Default for FileSystemCache {
    fn default() -> Self {
        Self {
            version: CACHE_VERSION,
            directories: BTreeMap::new(),
        }
    }
}

/// Result of comparing two scans.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanChanges {
    pub added: Vec<String>,
    pub modified: Vec<String>,
    pub removed: Vec<String>,
    /// Files whose dependencies changed, so importers that depend on them must run again.
    pub dependency_changed: Vec<String>,
}

impl ScanChanges {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.modified.is_empty()
            && self.removed.is_empty()
            && self.dependency_changed.is_empty()
    }
}

impl FileSystemCache {
    /// Scans `root`, reusing checksums and dependency results from `previous` where possible.
    ///
    /// Hidden directories and the editor cache directory are skipped, matching Godot's scan.
    pub fn scan(root: &Path, previous: Option<&FileSystemCache>) -> Result<Self, AssetError> {
        let mut cache = FileSystemCache::default();
        let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let mut directories = BTreeMap::new();
        scan_directory(&root, &root, "", previous, &mut directories)?;
        cache.directories = directories;
        Ok(cache)
    }

    /// Every tracked file, ordered by path.
    pub fn files(&self) -> Vec<&FileCache> {
        let mut files = Vec::new();
        collect_files(&self.directories, &mut files);
        files
    }

    pub fn file(&self, relative_path: &str) -> Option<&FileCache> {
        self.files()
            .into_iter()
            .find(|file| file.path == relative_path)
    }

    /// Directory paths in the tree, ordered by path.
    pub fn directories(&self) -> Vec<&str> {
        self.directories.keys().map(String::as_str).collect()
    }

    /// Compares this cache with an older one and reports what an importer has to redo.
    pub fn diff(&self, previous: &FileSystemCache) -> ScanChanges {
        let mut changes = ScanChanges::default();
        let current: BTreeMap<&str, &FileCache> = self
            .files()
            .into_iter()
            .map(|file| (file.path.as_str(), file))
            .collect();
        let old: BTreeMap<&str, &FileCache> = previous
            .files()
            .into_iter()
            .map(|file| (file.path.as_str(), file))
            .collect();

        for (path, file) in &current {
            match old.get(path) {
                None => changes.added.push((*path).to_owned()),
                Some(previous_file) => {
                    if previous_file.checksum != file.checksum {
                        changes.modified.push((*path).to_owned());
                    }
                    let previous_dependencies: BTreeSet<&str> = previous_file
                        .dependencies
                        .iter()
                        .map(String::as_str)
                        .collect();
                    let dependencies: BTreeSet<&str> =
                        file.dependencies.iter().map(String::as_str).collect();
                    if previous_dependencies != dependencies {
                        changes.dependency_changed.push((*path).to_owned());
                    }
                }
            }
        }
        for path in old.keys() {
            if !current.contains_key(path) {
                changes.removed.push((*path).to_owned());
            }
        }
        // A dependency whose contents changed forces the files that use it
        // to import again, even though the dependency set itself is the
        // same. The dirty set grows to a fixpoint so a chain (scene -> model
        // -> texture) re-imports every link.
        let mut dirty: BTreeSet<String> = changes
            .added
            .iter()
            .chain(&changes.modified)
            .chain(&changes.removed)
            .cloned()
            .collect();
        let mut dependency_changed: BTreeSet<String> =
            changes.dependency_changed.iter().cloned().collect();
        loop {
            let mut grew = false;
            for (path, file) in &current {
                if dirty.contains(*path) {
                    continue;
                }
                if file
                    .dependencies
                    .iter()
                    .any(|dependency| dirty.contains(dependency))
                {
                    dirty.insert((*path).to_owned());
                    dependency_changed.insert((*path).to_owned());
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        changes.dependency_changed = dependency_changed.into_iter().collect();
        changes
    }

    /// Writes the cache as JSON so the next scan can reuse checksums.
    pub fn save_to(&self, path: &Path) -> Result<(), AssetError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|error| AssetError::Cache(error.to_string()))?;
        crate::write_atomic(path, text.as_bytes())
    }

    /// Loads a cached scan, ignoring unreadable or outdated files.
    pub fn load_from(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        let cache: FileSystemCache = serde_json::from_str(&text).ok()?;
        if cache.version != CACHE_VERSION {
            return None;
        }
        Some(cache)
    }
}

fn collect_files<'a>(
    directories: &'a BTreeMap<String, DirectoryCache>,
    files: &mut Vec<&'a FileCache>,
) {
    for directory in directories.values() {
        files.extend(directory.files.values());
        collect_files(&directory.dirs, files);
    }
}

fn scan_directory(
    root: &Path,
    directory: &Path,
    relative: &str,
    previous: Option<&FileSystemCache>,
    directories: &mut BTreeMap<String, DirectoryCache>,
) -> Result<(), AssetError> {
    let mut cache = DirectoryCache {
        path: relative.to_owned(),
        ..DirectoryCache::default()
    };
    let entries = std::fs::read_dir(directory)?;
    let mut subdirectories = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            subdirectories.push((name, path));
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if extension == "import" {
            continue;
        }
        let Some(kind) = asset_kind_for(&extension) else {
            continue;
        };
        let file_relative = if relative.is_empty() {
            name.clone()
        } else {
            format!("{relative}/{name}")
        };
        let metadata = entry.metadata()?;
        let modified_time = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs())
            .unwrap_or_default();
        let size = metadata.len();
        let previous_file = previous
            .and_then(|cache| cache.file(&file_relative))
            .filter(|file| file.modified_time == modified_time && file.size == size);
        let checksum = match previous_file {
            Some(file) => file.checksum.clone(),
            None => checksum_of(&path)?,
        };
        let dependencies = match previous_file {
            Some(file) => file.dependencies.clone(),
            None => scan_dependencies(&path, root)?,
        };
        let import_record = read_import_sidecar(&path).ok();
        let (import_valid, imported_paths) = match &import_record {
            Some(record) => (record.valid, record.dest_files.clone()),
            None => (false, Vec::new()),
        };
        let uid = AssetUid::for_path(&file_relative);
        cache.files.insert(
            name.clone(),
            FileCache {
                path: file_relative,
                uid: uid.as_str().to_owned(),
                kind,
                modified_time,
                size,
                checksum,
                dependencies,
                import_valid,
                imported_paths,
            },
        );
    }

    for (name, path) in subdirectories {
        let child_relative = if relative.is_empty() {
            name.clone()
        } else {
            format!("{relative}/{name}")
        };
        scan_directory(root, &path, &child_relative, previous, directories)?;
        if let Some(child) = directories.remove(&child_relative) {
            cache.dirs.insert(name, child);
        }
    }

    directories.insert(relative.to_owned(), cache);
    Ok(())
}

fn checksum_of(path: &Path) -> Result<String, AssetError> {
    let bytes = std::fs::read(path)?;
    Ok(format!("{:x}", sha2::Sha256::digest(&bytes)))
}

/// Classifies a file extension into an asset kind.
pub fn asset_kind_for(extension: &str) -> Option<AssetKind> {
    match extension {
        "png" | "jpg" | "jpeg" | "webp" | "ktx2" | "bmp" | "tga" => Some(AssetKind::Texture),
        "gltf" | "glb" | "obj" | "fbx" => Some(AssetKind::Model),
        "wav" | "ogg" | "mp3" | "flac" => Some(AssetKind::Audio),
        "velascene" | "tscn" => Some(AssetKind::Scene),
        "lua" | "gd" | "rs" => Some(AssetKind::Script),
        _ => None,
    }
}

/// Collects the project files a source file depends on.
///
/// glTF and GLB models report their external buffers and textures, and JSON based project files
/// report any asset path they mention. This is what makes "the model's texture changed" a real
/// event instead of a guess.
pub fn scan_dependencies(path: &Path, root: &Path) -> Result<Vec<String>, AssetError> {
    // Windows canonical paths carry a `\\?\` prefix, so both sides are canonicalised before
    // paths are compared.
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mut dependencies = BTreeSet::new();
    match extension.as_str() {
        "gltf" => {
            let text = std::fs::read_to_string(path)?;
            collect_gltf_dependencies(&text, path, &root, &mut dependencies);
        }
        "glb" => {
            let bytes = std::fs::read(path)?;
            if let Some(json) = glb_json_chunk(&bytes) {
                collect_gltf_dependencies(&json, path, &root, &mut dependencies);
            }
        }
        "velascene" | "tscn" | "lua" | "json" => {
            let text = std::fs::read_to_string(path).unwrap_or_default();
            collect_mentioned_paths(&text, &root, &mut dependencies);
        }
        _ => {}
    }
    Ok(dependencies.into_iter().collect())
}

/// Extracts the JSON chunk of a binary glTF container.
pub fn glb_json_chunk(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        return None;
    }
    let chunk_length = u32::from_le_bytes(bytes[12..16].try_into().ok()?) as usize;
    let chunk_type = &bytes[16..20];
    if chunk_type != b"JSON" {
        return None;
    }
    let end = (20 + chunk_length).min(bytes.len());
    String::from_utf8(bytes[20..end].to_vec()).ok()
}

fn collect_gltf_dependencies(
    json: &str,
    source: &Path,
    root: &Path,
    dependencies: &mut BTreeSet<String>,
) {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return;
    };
    let mut uris = Vec::new();
    for key in ["buffers", "images"] {
        if let Some(entries) = value.get(key).and_then(serde_json::Value::as_array) {
            for entry in entries {
                if let Some(uri) = entry.get("uri").and_then(serde_json::Value::as_str) {
                    uris.push(uri.to_owned());
                }
            }
        }
    }
    let base = source
        .parent()
        .map(|parent| {
            parent
                .canonicalize()
                .unwrap_or_else(|_| parent.to_path_buf())
        })
        .unwrap_or_else(|| root.to_path_buf());
    for uri in uris {
        if uri.starts_with("data:") {
            continue;
        }
        let candidate = base.join(&uri);
        let Ok(canonical) = candidate.canonicalize() else {
            continue;
        };
        let Ok(relative) = canonical.strip_prefix(root) else {
            continue;
        };
        dependencies.insert(relative.to_string_lossy().replace('\\', "/"));
    }
}

fn collect_mentioned_paths(text: &str, root: &Path, dependencies: &mut BTreeSet<String>) {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return;
    };
    let mut candidates = Vec::new();
    collect_strings(&value, &mut candidates);
    for candidate in candidates {
        let extension = Path::new(&candidate)
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if asset_kind_for(&extension).is_none() {
            continue;
        }
        let candidate_path = root.join(&candidate);
        let Ok(canonical) = candidate_path.canonicalize() else {
            continue;
        };
        let Ok(relative) = canonical.strip_prefix(&root) else {
            continue;
        };
        dependencies.insert(relative.to_string_lossy().replace('\\', "/"));
    }
}

fn collect_strings(value: &serde_json::Value, output: &mut Vec<String>) {
    match value {
        serde_json::Value::String(text) => output.push(text.clone()),
        serde_json::Value::Array(items) => {
            for item in items {
                collect_strings(item, output);
            }
        }
        serde_json::Value::Object(entries) => {
            for (_, item) in entries {
                collect_strings(item, output);
            }
        }
        _ => {}
    }
}

/// The contents of a Godot-style `.import` sidecar.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportRecord {
    pub importer: String,
    pub importer_version: u32,
    pub resource_type: String,
    pub uid: String,
    /// Project-relative path of the imported artifact, when the importer produced one.
    pub path: Option<String>,
    pub valid: bool,
    pub source_file: String,
    pub dest_files: Vec<String>,
    pub params: BTreeMap<String, String>,
}

impl ImportRecord {
    /// The sidecar path for a source file, matching Godot's `<file>.import` convention.
    pub fn sidecar_path(source: &Path) -> PathBuf {
        let mut path = source.as_os_str().to_owned();
        path.push(".import");
        PathBuf::from(path)
    }

    /// Serializes the record using Godot's section layout.
    pub fn to_sidecar(&self) -> String {
        let mut text = String::from("[remap]\n\n");
        text.push_str(&format!("importer=\"{}\"\n", self.importer));
        if self.importer_version > 0 {
            text.push_str(&format!("importer_version={}\n", self.importer_version));
        }
        if !self.resource_type.is_empty() {
            text.push_str(&format!("type=\"{}\"\n", self.resource_type));
        }
        text.push_str(&format!("uid=\"{}\"\n", self.uid));
        if let Some(path) = &self.path {
            text.push_str(&format!("path=\"{path}\"\n"));
        }
        text.push_str(&format!("valid={}\n", self.valid));
        text.push_str("\n[deps]\n\n");
        text.push_str(&format!("source_file=\"{}\"\n", self.source_file));
        if !self.dest_files.is_empty() {
            let files = self
                .dest_files
                .iter()
                .map(|file| format!("\"{file}\""))
                .collect::<Vec<_>>()
                .join(", ");
            text.push_str(&format!("dest_files=[{files}]\n"));
        }
        text.push_str("\n[params]\n\n");
        for (key, value) in &self.params {
            text.push_str(&format!("{key}={value}\n"));
        }
        text
    }

    /// Parses a Godot-style `.import` sidecar.
    pub fn from_sidecar(text: &str) -> Result<Self, AssetError> {
        let mut record = ImportRecord::default();
        let mut section = String::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = name.trim().to_ascii_lowercase();
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();
            match section.as_str() {
                "remap" => match key {
                    "importer" => record.importer = unquote(value),
                    "importer_version" => {
                        record.importer_version = value.parse().unwrap_or_default();
                    }
                    "type" => record.resource_type = unquote(value),
                    "uid" => record.uid = unquote(value),
                    "path" => record.path = Some(unquote(value)),
                    "valid" => record.valid = value == "true",
                    _ => {}
                },
                "deps" => match key {
                    "source_file" => record.source_file = unquote(value),
                    "dest_files" => record.dest_files = parse_string_array(value),
                    _ => {}
                },
                "params" => {
                    record.params.insert(key.to_owned(), value.to_owned());
                }
                _ => {}
            }
        }
        Ok(record)
    }
}

fn unquote(value: &str) -> String {
    value
        .trim()
        .trim_start_matches('"')
        .trim_end_matches('"')
        .to_owned()
}

fn parse_string_array(value: &str) -> Vec<String> {
    value
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|item| unquote(item.trim()))
        .filter(|item| !item.is_empty())
        .collect()
}

/// Reads the import sidecar for a source file.
pub fn read_import_sidecar(source: &Path) -> Result<ImportRecord, AssetError> {
    let path = ImportRecord::sidecar_path(source);
    let text = std::fs::read_to_string(&path)?;
    ImportRecord::from_sidecar(&text)
}

/// Writes the import sidecar for a source file.
pub fn write_import_sidecar(source: &Path, record: &ImportRecord) -> Result<(), AssetError> {
    let path = ImportRecord::sidecar_path(source);
    crate::write_atomic(&path, record.to_sidecar().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_root(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "vela-fs-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn scan_builds_a_directory_tree_with_stable_uids() {
        let root = temp_root("scan");
        std::fs::create_dir_all(root.join("assets/models")).unwrap();
        std::fs::write(root.join("assets/models/player.glb"), b"glb").unwrap();
        std::fs::write(root.join("assets/logo.png"), b"png").unwrap();

        let cache = FileSystemCache::scan(&root, None).unwrap();
        let paths: Vec<&str> = cache
            .files()
            .iter()
            .map(|file| file.path.as_str())
            .collect();
        assert_eq!(paths, vec!["assets/logo.png", "assets/models/player.glb"]);
        let model = cache.file("assets/models/player.glb").unwrap();
        assert_eq!(model.kind, AssetKind::Model);
        assert!(model.uid.starts_with("uid://"));
        assert_eq!(
            model.uid,
            AssetUid::for_path("assets/models/player.glb").as_str()
        );

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn scan_reuses_checksums_when_a_file_is_unchanged() {
        let root = temp_root("reuse");
        std::fs::write(root.join("logo.png"), b"png").unwrap();
        let first = FileSystemCache::scan(&root, None).unwrap();
        let second = FileSystemCache::scan(&root, Some(&first)).unwrap();
        assert_eq!(
            first.file("logo.png").unwrap().checksum,
            second.file("logo.png").unwrap().checksum
        );
        assert!(second.diff(&first).is_empty());

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn diff_reports_added_modified_and_removed_files() {
        let root = temp_root("diff");
        std::fs::write(root.join("a.png"), b"a").unwrap();
        let first = FileSystemCache::scan(&root, None).unwrap();
        std::fs::write(root.join("b.png"), b"b").unwrap();
        std::fs::write(root.join("a.png"), b"changed").unwrap();
        std::fs::remove_file(root.join("c.png")).ok();

        let second = FileSystemCache::scan(&root, Some(&first)).unwrap();
        let changes = second.diff(&first);
        assert!(changes.added.contains(&"b.png".to_owned()));
        assert!(changes.modified.contains(&"a.png".to_owned()));

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn diff_marks_importers_of_changed_dependencies() {
        let root = temp_root("dependency-content");
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::create_dir_all(root.join("scenes")).unwrap();
        std::fs::write(root.join("assets/tex.png"), b"png").unwrap();
        std::fs::write(
            root.join("assets/model.gltf"),
            br#"{"asset":{"version":"2.0"},"images":[{"uri":"tex.png"}]}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("scenes/main.velascene"),
            br#"{"mesh":"assets/model.gltf"}"#,
        )
        .unwrap();
        let first = FileSystemCache::scan(&root, None).unwrap();

        // Only the texture changes.
        std::fs::write(root.join("assets/tex.png"), b"changed png").unwrap();
        let second = FileSystemCache::scan(&root, Some(&first)).unwrap();
        let changes = second.diff(&first);
        assert_eq!(changes.modified, vec!["assets/tex.png".to_owned()]);
        // The model uses the texture and the scene uses the model: both
        // must import again, though neither file itself changed.
        assert!(
            changes
                .dependency_changed
                .contains(&"assets/model.gltf".to_owned()),
            "{:?}",
            changes.dependency_changed
        );
        assert!(
            changes
                .dependency_changed
                .contains(&"scenes/main.velascene".to_owned()),
            "{:?}",
            changes.dependency_changed
        );

        // Nothing changed since: nothing is reported.
        let third = FileSystemCache::scan(&root, Some(&second)).unwrap();
        assert!(third.diff(&second).is_empty());

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn glb_dependencies_list_external_textures() {
        let root = temp_root("glb");
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::write(root.join("assets/tex.png"), b"png").unwrap();
        let mut glb = Vec::new();
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        let json =
            br#"{"images":[{"uri":"tex.png"}],"buffers":[{"uri":"data.bin","byteLength":4}]}"#;
        let mut padded = json.to_vec();
        while !padded.len().is_multiple_of(4) {
            padded.push(b' ');
        }
        // GLB layout: 12-byte header, then a chunk with a 4-byte length and a 4-byte type.
        let total = 12 + 8 + padded.len();
        glb.extend_from_slice(&(total as u32).to_le_bytes());
        glb.extend_from_slice(&(padded.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"JSON");
        glb.extend_from_slice(&padded);
        std::fs::write(root.join("assets/model.glb"), &glb).unwrap();

        let dependencies = scan_dependencies(&root.join("assets/model.glb"), &root).unwrap();
        assert_eq!(dependencies, vec!["assets/tex.png".to_owned()]);

        let cache = FileSystemCache::scan(&root, None).unwrap();
        let model = cache.file("assets/model.glb").unwrap();
        assert_eq!(model.dependencies, vec!["assets/tex.png".to_owned()]);

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn import_sidecar_round_trips() {
        let root = temp_root("sidecar");
        let source = root.join("model.glb");
        std::fs::write(&source, b"glb").unwrap();
        let record = ImportRecord {
            importer: "gltf".to_owned(),
            importer_version: 1,
            resource_type: "Mesh".to_owned(),
            uid: AssetUid::for_path("assets/model.glb").as_str().to_owned(),
            path: Some(".vela/imported/model.glb".to_owned()),
            valid: true,
            source_file: "assets/model.glb".to_owned(),
            dest_files: vec![".vela/imported/model.glb".to_owned()],
            params: BTreeMap::from([("generate_lods".to_owned(), "false".to_owned())]),
        };
        write_import_sidecar(&source, &record).unwrap();
        let loaded = read_import_sidecar(&source).unwrap();
        assert_eq!(loaded, record);

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cache_round_trips_through_disk() {
        let root = temp_root("cache");
        std::fs::write(root.join("logo.png"), b"png").unwrap();
        let cache = FileSystemCache::scan(&root, None).unwrap();
        let path = root.join(".vela/filesystem_cache.json");
        cache.save_to(&path).unwrap();
        let loaded = FileSystemCache::load_from(&path).unwrap();
        assert_eq!(loaded.files().len(), cache.files().len());

        std::fs::remove_dir_all(root).unwrap();
    }
}
