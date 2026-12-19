//! The game save file: the named values scripts persist between runs.
//!
//! The file is one JSON object at a project-relative path (the runtime and
//! the editor both use `<project>/.vela/save.json`). A missing or malformed
//! file reads as an empty save, never a failure to start; a write is atomic,
//! like every other project file.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use crate::error::Result;
/// Reads the saved values. A missing or malformed file is an empty save.
pub fn read_save(path: &Path) -> BTreeMap<String, Value> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|value| match value {
            Value::Object(map) => Some(map.into_iter().collect()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Writes the saved values atomically.
pub fn write_save(path: &Path, data: &BTreeMap<String, Value>) -> Result<()> {
    let object: serde_json::Map<String, Value> = data
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    crate::project::write_json_atomic(path, &Value::Object(object))
}

/// The file of one named save slot under a project's cache directory. The
/// slot is sanitised to a file name (letters, digits, `-` and `_`; anything
/// else becomes `_`), and an empty one is `default`.
pub fn save_slot_path(cache_dir: &Path, slot: &str) -> std::path::PathBuf {
    let cleaned: String = slot
        .trim()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = if cleaned.is_empty() {
        "default".to_owned()
    } else {
        cleaned
    };
    cache_dir.join("saves").join(format!("{cleaned}.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(label: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "cubes-save-{label}-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn a_save_round_trips_and_a_broken_file_reads_empty() {
        let path = temp_path("roundtrip");
        assert!(read_save(&path).is_empty(), "missing reads empty");
        let mut data = BTreeMap::new();
        data.insert("chapter".to_owned(), Value::from(2));
        data.insert(
            "inventory".to_owned(),
            serde_json::json!(["lantern", "bell"]),
        );
        write_save(&path, &data).unwrap();
        assert_eq!(read_save(&path), data);

        std::fs::write(&path, b"not json").unwrap();
        assert!(read_save(&path).is_empty(), "malformed reads empty");
        std::fs::write(&path, b"[1, 2]").unwrap();
        assert!(read_save(&path).is_empty(), "non-object reads empty");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_save_slot_is_a_sanitised_file_name() {
        let cache = Path::new("project/.vela");
        assert_eq!(
            save_slot_path(cache, "slot 2"),
            cache.join("saves").join("slot_2.json")
        );
        // Traversal characters cannot leave the saves directory.
        assert_eq!(
            save_slot_path(cache, "../escape"),
            cache.join("saves").join("___escape.json")
        );
        assert_eq!(
            save_slot_path(cache, ""),
            cache.join("saves").join("default.json")
        );
        assert_eq!(
            save_slot_path(cache, "  "),
            cache.join("saves").join("default.json")
        );
    }
}
