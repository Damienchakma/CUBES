//! Cheap polling of project files for hot reload.
//!
//! No OS watcher is involved: the host asks for the changed files once in a
//! while and the stamps (modification time and size) are compared. That is
//! portable, dependency free, and a directory of a few thousand assets is
//! scanned in milliseconds.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The stamp of one file: modification time and size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    pub modified: Option<std::time::SystemTime>,
    pub len: u64,
}

impl FileStamp {
    fn of(path: &Path) -> Option<Self> {
        let metadata = std::fs::metadata(path).ok()?;
        if !metadata.is_file() {
            return None;
        }
        Some(Self {
            modified: metadata.modified().ok(),
            len: metadata.len(),
        })
    }
}

/// What changed since the last poll.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileChange {
    /// The file is new or its stamp changed.
    Changed(PathBuf),
    /// The file disappeared.
    Removed(PathBuf),
}

/// Remembers file stamps and reports what changed between polls.
#[derive(Default)]
pub struct FileWatch {
    stamps: BTreeMap<PathBuf, FileStamp>,
    primed: bool,
}

impl FileWatch {
    pub fn new() -> Self {
        Self::default()
    }

    /// Compares the files under `roots` (recursively) with the remembered
    /// stamps and returns the changes. The first poll only records a
    /// baseline and reports nothing.
    pub fn poll(&mut self, roots: &[PathBuf]) -> Vec<FileChange> {
        let mut current: BTreeMap<PathBuf, FileStamp> = BTreeMap::new();
        for root in roots {
            collect(root, &mut current);
        }
        let mut changes = Vec::new();
        if self.primed {
            for (path, stamp) in &current {
                if self.stamps.get(path) != Some(stamp) {
                    changes.push(FileChange::Changed(path.clone()));
                }
            }
            for path in self.stamps.keys() {
                if !current.contains_key(path) {
                    changes.push(FileChange::Removed(path.clone()));
                }
            }
        }
        self.stamps = current;
        self.primed = true;
        changes
    }

    /// Forgets everything, e.g. when another project opens.
    pub fn clear(&mut self) {
        self.stamps.clear();
        self.primed = false;
    }

    /// The number of files remembered.
    pub fn len(&self) -> usize {
        self.stamps.len()
    }

    /// Whether nothing has been scanned yet.
    pub fn is_empty(&self) -> bool {
        self.stamps.is_empty()
    }
}

/// Collects every file under `root`, skipping hidden directories (caches
/// such as `.vela`).
fn collect(root: &Path, out: &mut BTreeMap<PathBuf, FileStamp>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            collect(&path, out);
        } else if file_type.is_file()
            && let Some(stamp) = FileStamp::of(&path)
        {
            out.insert(path, stamp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "cubes-watch-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_first_poll_is_a_baseline_and_later_ones_report_changes() {
        let dir = temp_dir("changes");
        std::fs::create_dir_all(dir.join("models")).unwrap();
        let texture = dir.join("texture.png");
        std::fs::write(&texture, b"first").unwrap();
        std::fs::write(dir.join("models/tree.obj"), b"v 0 0 0").unwrap();
        let roots = vec![dir.clone()];

        let mut watch = FileWatch::new();
        assert!(
            watch.poll(&roots).is_empty(),
            "the baseline reports nothing"
        );
        assert_eq!(watch.len(), 2);
        assert!(watch.poll(&roots).is_empty(), "nothing changed");

        // A rewrite is a changed stamp (size differs here, so even a
        // coarse timestamp resolution notices).
        std::fs::write(&texture, b"second, longer").unwrap();
        assert_eq!(
            watch.poll(&roots),
            vec![FileChange::Changed(texture.clone())]
        );

        // A new file is a change, a deleted one a removal.
        let added = dir.join("models/rock.obj");
        std::fs::write(&added, b"v 1 1 1").unwrap();
        let changes = watch.poll(&roots);
        assert!(changes.contains(&FileChange::Changed(added)));
        std::fs::remove_file(&texture).unwrap();
        assert!(
            watch
                .poll(&roots)
                .contains(&FileChange::Removed(texture.clone()))
        );

        // Hidden directories (caches) are not watched.
        std::fs::create_dir_all(dir.join(".vela")).unwrap();
        std::fs::write(dir.join(".vela/cache.bin"), b"cache").unwrap();
        assert!(watch.poll(&roots).is_empty());
        assert_eq!(watch.len(), 2, "tree and rock remain");

        watch.clear();
        assert!(watch.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
