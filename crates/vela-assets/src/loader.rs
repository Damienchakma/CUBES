//! A worker pool with a completion queue the main loop drains.
//!
//! Disk reads and decodes are slow; a frame that waits on them drops. Jobs
//! are submitted as closures that produce a value, worker threads run them,
//! and the main loop collects finished values once per frame without ever
//! blocking on the disk.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

type Job<T> = Box<dyn FnOnce() -> T + Send>;

/// A pool of loader threads with a completion queue.
///
/// Completed values arrive in completion order, not submission order.
/// A job that panics loses its worker and its pending count; the pool keeps
/// running with the remaining threads.
pub struct AsyncLoader<T> {
    /// `None` once [`AsyncLoader::shutdown`] ran or the pool is dropping.
    jobs: Option<Sender<Job<T>>>,
    completions: Receiver<T>,
    /// Submitted and not yet drained.
    pending: Arc<AtomicUsize>,
    workers: Vec<JoinHandle<()>>,
}

impl<T: Send + 'static> AsyncLoader<T> {
    /// Creates a pool with `threads` workers (clamped to `1..=32`).
    pub fn new(threads: usize) -> Self {
        let threads = threads.clamp(1, 32);
        let (jobs, job_queue) = channel::<Job<T>>();
        let job_queue = Arc::new(Mutex::new(job_queue));
        let (completion_sender, completions) = channel::<T>();
        let pending = Arc::new(AtomicUsize::new(0));
        let workers = (0..threads)
            .map(|_| {
                let job_queue = Arc::clone(&job_queue);
                let completion_sender = completion_sender.clone();
                std::thread::spawn(move || {
                    loop {
                        // The lock is held only while taking the next job.
                        let job = match job_queue.lock() {
                            Ok(queue) => queue.recv(),
                            Err(_) => return,
                        };
                        let Ok(job) = job else {
                            return;
                        };
                        let value = job();
                        if completion_sender.send(value).is_err() {
                            return;
                        }
                    }
                })
            })
            .collect();
        // The workers hold the only senders; the receiver closes with them.
        drop(completion_sender);
        Self {
            jobs: Some(jobs),
            completions,
            pending,
            workers,
        }
    }

    /// Queues `job`, whose value will arrive in the completion queue.
    /// Returns false when the pool has shut down.
    pub fn submit(&self, job: impl FnOnce() -> T + Send + 'static) -> bool {
        let Some(sender) = &self.jobs else {
            return false;
        };
        if sender.send(Box::new(job)).is_err() {
            return false;
        }
        self.pending.fetch_add(1, Ordering::AcqRel);
        true
    }

    /// Every value that finished since the last drain, without waiting.
    pub fn drain(&self) -> Vec<T> {
        let mut done = Vec::new();
        while let Ok(value) = self.completions.try_recv() {
            done.push(value);
            self.pending.fetch_sub(1, Ordering::AcqRel);
        }
        done
    }

    /// Jobs submitted and not yet drained.
    pub fn pending(&self) -> usize {
        self.pending.load(Ordering::Acquire)
    }
}

impl<T> AsyncLoader<T> {
    /// Stops accepting jobs and waits for the queued ones to finish.
    pub fn shutdown(&mut self) {
        self.jobs = None;
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

impl<T> Drop for AsyncLoader<T> {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Drains until `count` values arrived, bounded by a deadline.
    fn drain_until<T: Send + 'static>(loader: &AsyncLoader<T>, count: usize) -> Vec<T> {
        let mut got = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while got.len() < count {
            got.extend(loader.drain());
            assert!(Instant::now() < deadline, "jobs never completed");
            std::thread::yield_now();
        }
        got
    }

    #[test]
    fn submitted_jobs_run_and_their_values_drain() {
        let loader = AsyncLoader::new(2);
        for value in 0..4u32 {
            assert!(loader.submit(move || value * 10));
        }
        let mut got = drain_until(&loader, 4);
        got.sort_unstable();
        assert_eq!(got, vec![0, 10, 20, 30]);
        assert_eq!(loader.pending(), 0);
        assert!(loader.drain().is_empty());
    }

    #[test]
    fn draining_never_blocks_on_unfinished_jobs() {
        let loader = AsyncLoader::new(1);
        let (release, wait) = channel::<()>();
        assert!(loader.submit(move || {
            let _ = wait.recv();
            7u32
        }));
        // The job is running or queued: drain returns immediately.
        assert!(loader.drain().is_empty());
        assert_eq!(loader.pending(), 1);
        release.send(()).unwrap();
        assert_eq!(drain_until(&loader, 1), vec![7]);
        assert_eq!(loader.pending(), 0);
    }

    #[test]
    fn a_job_without_a_value_runs_too() {
        let loader = AsyncLoader::<()>::new(1);
        let ran = Arc::new(AtomicUsize::new(0));
        let flag = Arc::clone(&ran);
        assert!(loader.submit(move || {
            flag.fetch_add(1, Ordering::AcqRel);
        }));
        let deadline = Instant::now() + Duration::from_secs(10);
        while ran.load(Ordering::Acquire) == 0 {
            assert!(Instant::now() < deadline, "the job never ran");
            std::thread::yield_now();
        }
        assert_eq!(ran.load(Ordering::Acquire), 1);
    }

    #[test]
    fn shutdown_joins_the_workers_and_refuses_new_jobs() {
        let mut loader = AsyncLoader::<u32>::new(2);
        assert!(loader.submit(|| 1));
        loader.shutdown();
        assert!(!loader.submit(|| 2), "a shut-down pool takes no jobs");
        drop(loader);
    }
}
