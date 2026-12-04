// trading_bot/bot_engine/src/optimizer/scheduler.rs
//
// Bounded concurrency & memory-aware GA optimization job scheduler.
// Isolates CPU-bound Rayon work inside a dedicated thread pool while
// protecting live WebSocket / Trailing Stop Loss tasks from CPU starvation,
// duplicate per-symbol jobs, and host memory exhaustion.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use rayon::{ThreadPool, ThreadPoolBuilder};
use thiserror::Error;
use tokio::sync::{watch, OwnedSemaphorePermit, Semaphore};
use tracing::{debug, warn};

use crate::models::config::ResourceProfileConfig;
use crate::telemetry::memory_guard::MemoryHealthState;

/// Errors returned by [`OptimizerScheduler`].
#[derive(Error, Debug, Clone, PartialEq)]
pub enum SchedulerError {
    #[error("Optimization job already active for key '{0}'")]
    DuplicateJob(String),

    #[error("Deferring optimization job due to host memory pressure: {0:?}")]
    MemoryPressure(MemoryHealthState),

    #[error("Failed to build GA Rayon thread pool: {0}")]
    PoolBuild(String),

    #[error("Optimizer scheduler semaphore closed")]
    SemaphoreClosed,

    #[error("Optimizer blocking task failed or panicked: {0}")]
    TaskJoin(String),
}

pub(crate) struct ActiveJobGuard {
    key: String,
    active_jobs: Arc<Mutex<HashSet<String>>>,
}

impl Drop for ActiveJobGuard {
    fn drop(&mut self) {
        let mut jobs = self.active_jobs.lock().unwrap_or_else(|p| p.into_inner());
        jobs.remove(&self.key);
    }
}

/// Coordinates CPU-heavy GA optimization runs with bounded concurrency,
/// isolated Rayon worker threads, per-key deduplication, and RAM backpressure.
#[derive(Clone)]
pub struct OptimizerScheduler {
    semaphore: Arc<Semaphore>,
    pool: Arc<ThreadPool>,
    active_jobs: Arc<Mutex<HashSet<String>>>,
    memory_rx: watch::Receiver<MemoryHealthState>,
    max_concurrent_jobs: usize,
    worker_threads: usize,
}

impl OptimizerScheduler {
    /// Creates a new [`OptimizerScheduler`] from a [`ResourceProfileConfig`] and
    /// a `MemoryGuard` watch receiver.
    pub fn new(
        cfg: &ResourceProfileConfig,
        memory_rx: watch::Receiver<MemoryHealthState>,
    ) -> Result<Self, SchedulerError> {
        let max_concurrent_jobs = cfg.max_concurrent_ga_jobs.max(1);
        let worker_threads = cfg.ga_worker_threads.max(1);

        let pool = ThreadPoolBuilder::new()
            .num_threads(worker_threads)
            .thread_name(|idx| format!("ga-worker-{}", idx))
            .build()
            .map_err(|err| SchedulerError::PoolBuild(err.to_string()))?;

        Ok(Self {
            semaphore: Arc::new(Semaphore::new(max_concurrent_jobs)),
            pool: Arc::new(pool),
            active_jobs: Arc::new(Mutex::new(HashSet::new())),
            memory_rx,
            max_concurrent_jobs,
            worker_threads,
        })
    }

    /// Submits a CPU-bound optimization closure under `job_key`.
    ///
    /// Guarantees:
    /// - Rejects if host memory is currently `Warning` or `Critical` (checked both
    ///   before queueing and right after acquiring a concurrency permit).
    /// - Rejects concurrent duplicate submissions for the same `job_key`.
    /// - Bounds concurrent executions to `max_concurrent_jobs` via `Semaphore`.
    /// - Runs `task` inside the dedicated `ga-worker-*` Rayon thread pool via
    ///   `tokio::task::spawn_blocking`, keeping Tokio async workers responsive.
    /// - Releases `job_key` via an RAII `Drop` guard even on failure, cancellation,
    ///   or panic.
    pub async fn submit_job<F, T>(&self, job_key: impl Into<String>, task: F) -> Result<T, SchedulerError>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        let key = job_key.into();

        // Pre-flight memory pressure check before reserving deduplication slot or waiting.
        let pre_state = self.current_memory_state();
        if pre_state.is_warning_or_critical() {
            warn!(
                job_key = %key,
                memory_state = ?pre_state,
                "Deferring GA optimization job at pre-flight due to memory pressure"
            );
            return Err(SchedulerError::MemoryPressure(pre_state));
        }

        // Register active job key atomically; guard ensures cleanup on any exit path.
        let job_guard = self.try_register_active_job(&key)?;

        // Wait for an available concurrency slot without blocking Tokio executor threads.
        let permit = self.acquire_permit().await?;

        // Post-permit memory check: host RAM may have spiked while queued for the semaphore.
        let post_state = self.current_memory_state();
        if post_state.is_warning_or_critical() {
            warn!(
                job_key = %key,
                memory_state = ?post_state,
                "Deferring GA optimization job after permit acquisition due to memory pressure"
            );
            return Err(SchedulerError::MemoryPressure(post_state));
        }

        self.execute_with_permit(permit, job_guard, task).await
    }

    /// Returns `true` if `job_key` is currently registered as active/running.
    pub(crate) fn is_job_active(&self, job_key: &str) -> bool {
        self.active_jobs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .contains(job_key)
    }

    /// Atomically registers `job_key` in `active_jobs`, returning an RAII guard
    /// that removes the key on drop (normal completion, error, cancellation, or panic).
    pub(crate) fn try_register_active_job(
        &self,
        job_key: &str,
    ) -> Result<ActiveJobGuard, SchedulerError> {
        let mut active = self.active_jobs.lock().unwrap_or_else(|p| p.into_inner());
        if !active.insert(job_key.to_string()) {
            debug!(job_key = %job_key, "Rejecting duplicate GA optimization job");
            return Err(SchedulerError::DuplicateJob(job_key.to_string()));
        }
        Ok(ActiveJobGuard {
            key: job_key.to_string(),
            active_jobs: Arc::clone(&self.active_jobs),
        })
    }

    /// Acquires an owned concurrency permit from the shared `Semaphore`.
    pub(crate) async fn acquire_permit(&self) -> Result<OwnedSemaphorePermit, SchedulerError> {
        Arc::clone(&self.semaphore)
            .acquire_owned()
            .await
            .map_err(|_| SchedulerError::SemaphoreClosed)
    }

    /// Executes `task` on the shared `ga-worker-*` Rayon thread pool via
    /// `tokio::task::spawn_blocking`, holding `permit` and `job_guard` until completion or unwind.
    pub(crate) async fn execute_with_permit<F, T>(
        &self,
        permit: OwnedSemaphorePermit,
        job_guard: ActiveJobGuard,
        task: F,
    ) -> Result<T, SchedulerError>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        let pool = Arc::clone(&self.pool);
        tokio::task::spawn_blocking(move || {
            // Declaration order ensures `job_guard` drops before `permit` on normal return or unwind.
            let _permit = permit;
            let _job_guard = job_guard;
            pool.install(task)
        })
        .await
        .map_err(|err| SchedulerError::TaskJoin(err.to_string()))
    }

    /// Returns the `ProspectorConfig::max_threads` value aligned with this scheduler's
    /// dedicated `ga-worker-*` Rayon thread pool (`ga_worker_threads`), so `ferro_trade`'s
    /// `execute_in_scoped_pool` matches cleanly without redundant pools.
    pub fn scoped_prospector_max_threads(&self) -> Option<usize> {
        Some(self.worker_threads)
    }

    pub fn active_job_count(&self) -> usize {
        self.active_jobs
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .len()
    }

    pub fn available_permits(&self) -> usize {
        self.semaphore.available_permits()
    }

    pub fn max_concurrent_jobs(&self) -> usize {
        self.max_concurrent_jobs
    }

    pub fn worker_threads(&self) -> usize {
        self.worker_threads
    }

    pub fn current_memory_state(&self) -> MemoryHealthState {
        *self.memory_rx.borrow()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    fn test_config(max_concurrent: usize, worker_threads: usize) -> ResourceProfileConfig {
        ResourceProfileConfig {
            max_concurrent_ga_jobs: max_concurrent,
            ga_worker_threads: worker_threads,
            ..ResourceProfileConfig::default()
        }
    }

    #[tokio::test]
    async fn test_scheduler_limits_concurrent_jobs_to_semaphore_cap() {
        let cfg = test_config(2, 2);
        let (_tx, rx) = watch::channel(MemoryHealthState::Normal);
        let scheduler = OptimizerScheduler::new(&cfg, rx).expect("scheduler should build");

        assert_eq!(scheduler.max_concurrent_jobs(), 2);
        assert_eq!(scheduler.worker_threads(), 2);
        assert_eq!(scheduler.available_permits(), 2);

        let current_running = Arc::new(AtomicUsize::new(0));
        let max_observed = Arc::new(AtomicUsize::new(0));

        let mut handles = Vec::new();
        for i in 0..5 {
            let sched = scheduler.clone();
            let running = Arc::clone(&current_running);
            let peak = Arc::clone(&max_observed);
            handles.push(tokio::spawn(async move {
                sched
                    .submit_job(format!("SYM{}", i), move || {
                        let thread_name = std::thread::current()
                            .name()
                            .unwrap_or_default()
                            .to_string();
                        assert!(
                            thread_name.starts_with("ga-worker-"),
                            "expected task on dedicated ga-worker pool, got '{}'",
                            thread_name
                        );

                        let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(now, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(40));
                        running.fetch_sub(1, Ordering::SeqCst);
                        i
                    })
                    .await
            }));
        }

        for (idx, h) in handles.into_iter().enumerate() {
            let res = h.await.expect("join should succeed").expect("job should succeed");
            assert_eq!(res, idx);
        }

        let observed_peak = max_observed.load(Ordering::SeqCst);
        assert!(observed_peak >= 1 && observed_peak <= 2, "peak={}", observed_peak);
        assert_eq!(scheduler.active_job_count(), 0);
        assert_eq!(scheduler.available_permits(), 2);
    }

    #[tokio::test]
    async fn test_scheduler_rejects_duplicate_job_key() {
        let cfg = test_config(2, 2);
        let (_tx, rx) = watch::channel(MemoryHealthState::Normal);
        let scheduler = OptimizerScheduler::new(&cfg, rx).expect("scheduler should build");

        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();

        let sched_first = scheduler.clone();
        let first_handle = tokio::spawn(async move {
            sched_first
                .submit_job("BTCUSDT", move || {
                    let _ = started_tx.send(());
                    let _ = release_rx.recv();
                    42usize
                })
                .await
        });

        started_rx.await.expect("first job should start");
        assert_eq!(scheduler.active_job_count(), 1);

        let dup_res = scheduler.submit_job("BTCUSDT", || 99usize).await;
        assert_eq!(
            dup_res,
            Err(SchedulerError::DuplicateJob("BTCUSDT".to_string()))
        );
        assert_eq!(scheduler.active_job_count(), 1);

        let _ = release_tx.send(());
        let first_res = first_handle
            .await
            .expect("join should succeed")
            .expect("first job should succeed");
        assert_eq!(first_res, 42);
        assert_eq!(scheduler.active_job_count(), 0);
    }

    #[tokio::test]
    async fn test_scheduler_defers_when_memory_warning_or_critical() {
        let cfg = test_config(1, 2);
        let (tx, rx) = watch::channel(MemoryHealthState::Warning { used_pct: 84.5 });
        let scheduler = OptimizerScheduler::new(&cfg, rx).expect("scheduler should build");

        let warn_res = scheduler.submit_job("ETHUSDT", || 1usize).await;
        assert_eq!(
            warn_res,
            Err(SchedulerError::MemoryPressure(MemoryHealthState::Warning {
                used_pct: 84.5
            }))
        );
        assert_eq!(scheduler.active_job_count(), 0);
        assert_eq!(scheduler.available_permits(), 1);

        tx.send(MemoryHealthState::Critical { used_pct: 93.2 })
            .expect("watch send should succeed");
        let crit_res = scheduler.submit_job("ETHUSDT", || 2usize).await;
        assert_eq!(
            crit_res,
            Err(SchedulerError::MemoryPressure(MemoryHealthState::Critical {
                used_pct: 93.2
            }))
        );
        assert_eq!(scheduler.active_job_count(), 0);

        // Also test post-permit gate when memory spikes while waiting on the semaphore
        tx.send(MemoryHealthState::Normal)
            .expect("watch send should succeed");
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();

        let sched_holder = scheduler.clone();
        let holder = tokio::spawn(async move {
            sched_holder
                .submit_job("BTCUSDT", move || {
                    let _ = started_tx.send(());
                    let _ = release_rx.recv();
                })
                .await
        });

        started_rx.await.expect("holder job should start");

        let sched_waiter = scheduler.clone();
        let waiter = tokio::spawn(async move { sched_waiter.submit_job("SOLUSDT", || 7usize).await });

        // Wait deterministically until waiter passes pre-flight, registers "SOLUSDT",
        // and parks on semaphore.acquire_owned().await.
        while scheduler.active_job_count() < 2 {
            tokio::task::yield_now().await;
        }
        tx.send(MemoryHealthState::Warning { used_pct: 82.0 })
            .expect("watch send should succeed");
        let _ = release_tx.send(());

        holder
            .await
            .expect("holder join")
            .expect("holder should succeed");
        let waiter_res = waiter.await.expect("waiter join");
        assert_eq!(
            waiter_res,
            Err(SchedulerError::MemoryPressure(MemoryHealthState::Warning {
                used_pct: 82.0
            }))
        );
        assert_eq!(scheduler.active_job_count(), 0);
        assert_eq!(scheduler.available_permits(), 1);
    }

    #[tokio::test]
    async fn test_scheduler_releases_job_key_after_completion() {
        let cfg = test_config(1, 2);
        let (_tx, rx) = watch::channel(MemoryHealthState::Normal);
        let scheduler = OptimizerScheduler::new(&cfg, rx).expect("scheduler should build");

        let first = scheduler.submit_job("SOLUSDT", || "first").await;
        assert_eq!(first, Ok("first"));
        assert_eq!(scheduler.active_job_count(), 0);
        assert_eq!(scheduler.available_permits(), 1);

        // Even after a panic inside the task, the RAII Drop guard must release job_key & permit.
        let panicked = scheduler
            .submit_job("SOLUSDT", || -> &'static str {
                panic!("simulated optimizer panic");
            })
            .await;
        assert!(matches!(panicked, Err(SchedulerError::TaskJoin(_))));
        assert_eq!(scheduler.active_job_count(), 0);
        assert_eq!(scheduler.available_permits(), 1);

        // Re-submitting the same job_key must now succeed cleanly.
        let second = scheduler.submit_job("SOLUSDT", || "second").await;
        assert_eq!(second, Ok("second"));
        assert_eq!(scheduler.active_job_count(), 0);
        assert_eq!(scheduler.available_permits(), 1);
    }
}
