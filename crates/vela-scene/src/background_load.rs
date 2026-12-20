//! Loading a scene in the background: the main loop never blocks on the
//! parse.
//!
//! [`BackgroundSceneLoad`] parses a scene file on a worker thread through
//! [`Scene::load_streaming`] and hands each entity record over a channel, so
//! a host can add entities to its display scene frame by frame and only join
//! the worker when it wants the finished result.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;

use crate::scene::{EntityRecord, Scene, SceneError};

/// A scene parsing on a worker thread.
pub struct BackgroundSceneLoad {
    parts: Receiver<EntityRecord>,
    result: Receiver<Result<Scene, SceneError>>,
    worker: Option<JoinHandle<()>>,
}

impl BackgroundSceneLoad {
    /// Starts loading `path` on a worker thread.
    pub fn start(path: PathBuf) -> Self {
        let (parts, partial) = channel();
        let (result, finished) = channel();
        let worker = std::thread::spawn(move || {
            let outcome = std::fs::File::open(&path)
                .map_err(SceneError::from)
                .and_then(|file| {
                    Scene::load_streaming(std::io::BufReader::new(file), |record| {
                        // The host may stop listening; the parse goes on.
                        let _ = parts.send(record.clone());
                    })
                });
            let _ = result.send(outcome);
        });
        Self {
            parts: partial,
            result: finished,
            worker: Some(worker),
        }
    }

    /// Inserts every entity that arrived since the last call into `scene`.
    ///
    /// Returns how many were inserted. The partial scene is for progressive
    /// display: a child can arrive before its parent, and only
    /// [`Self::finish`] returns the authoritative scene. The entity id
    /// counter is advanced past what arrived, so a host creating entities
    /// meanwhile never collides.
    pub fn drain(&self, scene: &mut Scene) -> usize {
        let mut count = 0;
        while let Ok(record) = self.parts.try_recv() {
            let id = record.id;
            scene.next_entity_id = scene.next_entity_id.max(id.raw() + 1);
            scene.entities.insert(id, std::sync::Arc::new(record));
            count += 1;
        }
        if count > 0 {
            scene.hierarchy_revision += count as u64;
            scene.content_revision += count as u64;
            scene.changed_all = true;
        }
        count
    }

    /// Whether the worker has finished (the result may not be drained yet).
    pub fn is_finished(&self) -> bool {
        self.worker
            .as_ref()
            .is_none_or(std::thread::JoinHandle::is_finished)
    }

    /// Joins the worker and returns the loaded scene, or the parse error.
    pub fn finish(mut self) -> Result<Scene, SceneError> {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        // The worker sends its result before it ends, so after the join the
        // message is in the channel (or the channel is closed).
        self.result.recv().unwrap_or_else(|_| {
            Err(SceneError::Io(std::io::Error::other(
                "the loader ended without a result",
            )))
        })
    }
}

impl Drop for BackgroundSceneLoad {
    fn drop(&mut self) {
        // Bounded by the parse of the file; the receivers closing makes the
        // per-entity sends fail harmlessly.
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::time::{Duration, Instant};

    fn temp_root(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "vela-background-load-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn write_scene(root: &Path, entities: usize) -> PathBuf {
        let mut scene = Scene::default();
        for index in 0..entities {
            scene.create_entity(format!("Entity {index}"));
        }
        let path = root.join("main.velascene");
        scene.save(&path).unwrap();
        path
    }

    #[test]
    fn entities_arrive_in_parts_and_the_final_scene_matches() {
        let root = temp_root("parts");
        let path = write_scene(&root, 50);
        let load = BackgroundSceneLoad::start(path.clone());
        let mut partial = Scene::default();
        let mut received = 0;
        let deadline = Instant::now() + Duration::from_secs(10);
        while received < 50 && Instant::now() < deadline {
            received += load.drain(&mut partial);
            std::thread::yield_now();
        }
        assert_eq!(received, 50, "every entity arrived");
        assert_eq!(partial.entities.len(), 50);
        // Later creations never collide with the arrived ids.
        assert!(partial.next_entity_id > 50);
        // The joined result is the authoritative scene.
        let finished = load.finish().unwrap();
        assert_eq!(finished.entities.len(), 50);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_missing_file_finishes_with_the_error() {
        let root = temp_root("missing");
        let error = BackgroundSceneLoad::start(root.join("gone.velascene")).finish();
        assert!(error.is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
