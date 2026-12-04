// trading_bot/bot_engine/src/optimizer/opt_queue.rs
//
// Priority & Staleness-Fair GA Optimization Queue for 100+ asset scale.
// Wraps `OptimizerScheduler` to reuse its single `Semaphore`, `ga-worker-*`
// Rayon thread pool, `active_jobs` deduplication set, and `MemoryHealthState`
// watch receiver without duplicating thread pools or memory monitors.

use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use tokio::runtime::Handle;
use tokio::sync::{oneshot, Notify};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

use crate::optimizer::scheduler::{ActiveJobGuard, OptimizerScheduler, SchedulerError};
use crate::telemetry::memory_guard::MemoryHealthState;

/// Dispatch priority tier for GA optimization requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OptPriority {
    PeriodicRefresh = 1,
    AdaptiveRecovery = 2,
    UrgentColdStart = 3,
}

/// Scheduling metadata for a queued GA optimization job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptJobMeta {
    pub job_key: String,
    pub priority: OptPriority,
    /// Timestamp (ms) of the last completed optimization for this key.
    /// Smaller values represent staler assets and are scheduled first within the same priority.
    pub last_opt_ts_ms: i64,
    /// Enqueue timestamp (ms) used as a FIFO tie-breaker within equal priority and staleness.
    pub enqueued_at_ms: i64,
}

impl OptJobMeta {
    pub fn new(
        job_key: impl Into<String>,
        priority: OptPriority,
        last_opt_ts_ms: i64,
        enqueued_at_ms: i64,
    ) -> Self {
        Self {
            job_key: job_key.into(),
            priority,
            last_opt_ts_ms,
            enqueued_at_ms,
        }
    }
}

/// Outcome of a queued optimization request, supporting fast conditional skips.
#[derive(Debug, Clone, PartialEq)]
pub enum OptRunOutcome<T> {
    Executed(T),
    SkippedHealthy { reason: String },
}

/// Future handle returned by [`PriorityOptQueue::enqueue`] and
/// [`PriorityOptQueue::enqueue_with_health_check`].
pub struct OptJobTicket<T> {
    rx: oneshot::Receiver<Result<OptRunOutcome<T>, SchedulerError>>,
}

impl<T> Future for OptJobTicket<T> {
    type Output = Result<OptRunOutcome<T>, SchedulerError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match Pin::new(&mut self.rx).poll(cx) {
            Poll::Ready(Ok(res)) => Poll::Ready(res),
            Poll::Ready(Err(_)) => Poll::Ready(Err(SchedulerError::TaskJoin(
                "optimization queue closed before job completion".to_string(),
            ))),
            Poll::Pending => Poll::Pending,
        }
    }
}

/// Max-Heap key enforcing strict total order:
/// 1. Higher `priority` first (`UrgentColdStart > AdaptiveRecovery > PeriodicRefresh`)
/// 2. Smaller `last_opt_ts_ms` first (`Staleness-First`)
/// 3. Smaller `enqueued_at_ms` first (FIFO), then monotonic `seq`
#[derive(Debug, Clone, PartialEq, Eq)]
struct HeapEntry {
    priority: OptPriority,
    last_opt_ts_ms: i64,
    enqueued_at_ms: i64,
    seq: u64,
    job_key: String,
}

impl HeapEntry {
    fn sort_key(&self) -> (OptPriority, Reverse<i64>, Reverse<i64>, Reverse<u64>) {
        (
            self.priority,
            Reverse(self.last_opt_ts_ms),
            Reverse(self.enqueued_at_ms),
            Reverse(self.seq),
        )
    }
}

impl Ord for HeapEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        self.sort_key().cmp(&other.sort_key())
    }
}

impl PartialOrd for HeapEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

type PostExecuteDelivery = Box<dyn FnOnce() + Send + 'static>;
type ErrorDelivery = Box<dyn FnOnce(SchedulerError) + Send + 'static>;

trait QueuedJobRunner: Send + 'static {
    fn run_on_pool(self: Box<Self>) -> PostExecuteDelivery;
}

struct TypedQueuedJob<F, H, T> {
    priority: OptPriority,
    health_check: Option<H>,
    task: F,
    tx: Arc<Mutex<Option<oneshot::Sender<Result<OptRunOutcome<T>, SchedulerError>>>>>,
}

impl<F, H, T> QueuedJobRunner for TypedQueuedJob<F, H, T>
where
    F: FnOnce() -> T + Send + 'static,
    H: FnOnce() -> Option<String> + Send + 'static,
    T: Send + 'static,
{
    fn run_on_pool(self: Box<Self>) -> PostExecuteDelivery {
        let Self {
            priority,
            health_check,
            task,
            tx,
        } = *self;

        // Only PeriodicRefresh jobs can short-circuit via Conditional Skip;
        // UrgentColdStart and AdaptiveRecovery always execute optimization.
        let outcome = if priority == OptPriority::PeriodicRefresh {
            if let Some(hc) = health_check {
                if let Some(reason) = hc() {
                    OptRunOutcome::SkippedHealthy { reason }
                } else {
                    OptRunOutcome::Executed(task())
                }
            } else {
                OptRunOutcome::Executed(task())
            }
        } else {
            OptRunOutcome::Executed(task())
        };

        Box::new(move || {
            if let Some(sender) = tx.lock().unwrap_or_else(|p| p.into_inner()).take() {
                let _ = sender.send(Ok(outcome));
            }
        })
    }
}

struct PendingJob {
    version: u64,
    meta: OptJobMeta,
    runner: Box<dyn QueuedJobRunner>,
    fail_delivery: ErrorDelivery,
}

#[derive(Default)]
struct QueueState {
    heap: BinaryHeap<HeapEntry>,
    pending: HashMap<String, PendingJob>,
    next_seq: u64,
}

struct QueueInner {
    scheduler: OptimizerScheduler,
    state: Mutex<QueueState>,
    notify: Notify,
    closed: AtomicBool,
}

struct DispatcherGuard {
    inner: Arc<QueueInner>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl DispatcherGuard {
    fn ensure_started(&self) {
        let mut guard = self.handle.lock().unwrap_or_else(|p| p.into_inner());
        if guard.is_none() {
            if let Ok(rt) = Handle::try_current() {
                let inner = Arc::clone(&self.inner);
                *guard = Some(rt.spawn(dispatcher_loop(inner)));
            }
        }
    }
}

impl Drop for DispatcherGuard {
    fn drop(&mut self) {
        self.inner.closed.store(true, AtomicOrdering::SeqCst);
        self.inner.notify.notify_waiters();
        if let Some(handle) = self.handle.lock().unwrap_or_else(|p| p.into_inner()).take() {
            handle.abort();
        }
    }
}

/// Priority- and staleness-aware GA optimization queue wrapping [`OptimizerScheduler`].
///
/// Reuses the underlying scheduler's `Semaphore`, `ga-worker-*` Rayon thread pool,
/// `active_jobs` set, and `MemoryHealthState` watch receiver.
#[derive(Clone)]
pub struct PriorityOptQueue {
    inner: Arc<QueueInner>,
    dispatcher: Arc<DispatcherGuard>,
}

impl PriorityOptQueue {
    /// Creates a new [`PriorityOptQueue`] backed by `scheduler` and spawns its
    /// background dispatcher if a Tokio runtime is active.
    pub fn new(scheduler: OptimizerScheduler) -> Self {
        let inner = Arc::new(QueueInner {
            scheduler,
            state: Mutex::new(QueueState::default()),
            notify: Notify::new(),
            closed: AtomicBool::new(false),
        });
        let dispatcher = Arc::new(DispatcherGuard {
            inner: Arc::clone(&inner),
            handle: Mutex::new(None),
        });
        dispatcher.ensure_started();
        Self { inner, dispatcher }
    }

    pub fn scheduler(&self) -> &OptimizerScheduler {
        &self.inner.scheduler
    }

    /// Delegates to [`OptimizerScheduler::scoped_prospector_max_threads`].
    pub fn scoped_prospector_max_threads(&self) -> Option<usize> {
        self.inner.scheduler.scoped_prospector_max_threads()
    }

    /// Number of unique `job_key` entries currently waiting in the pending priority heap.
    pub fn pending_len(&self) -> usize {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .pending
            .len()
    }

    /// Number of jobs currently active/executing on the underlying [`OptimizerScheduler`].
    pub fn active_job_count(&self) -> usize {
        self.inner.scheduler.active_job_count()
    }

    /// Returns the currently queued priority for `job_key`, if pending.
    pub fn queued_priority(&self, job_key: &str) -> Option<OptPriority> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .pending
            .get(job_key)
            .map(|entry| entry.meta.priority)
    }

    /// Enqueues an optimization job synchronously into the priority heap and returns
    /// an [`OptJobTicket`] future resolving to [`OptRunOutcome<T>`].
    pub fn enqueue<F, T>(
        &self,
        meta: OptJobMeta,
        task: F,
    ) -> Result<OptJobTicket<T>, SchedulerError>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        self.enqueue_internal(meta, None::<fn() -> Option<String>>, task)
    }

    /// Enqueues an optimization job with an optional `health_check` closure.
    ///
    /// For [`OptPriority::PeriodicRefresh`] jobs, if `health_check()` returns `Some(reason)`
    /// once a concurrency permit is acquired, heavy Rayon execution is skipped and
    /// [`OptRunOutcome::SkippedHealthy`] is returned immediately.
    pub fn enqueue_with_health_check<F, H, T>(
        &self,
        meta: OptJobMeta,
        health_check: H,
        task: F,
    ) -> Result<OptJobTicket<T>, SchedulerError>
    where
        H: FnOnce() -> Option<String> + Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        self.enqueue_internal(meta, Some(health_check), task)
    }

    /// Submits an optimization job and awaits its [`OptRunOutcome<T>`].
    pub async fn submit<F, T>(
        &self,
        meta: OptJobMeta,
        task: F,
    ) -> Result<OptRunOutcome<T>, SchedulerError>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        self.enqueue(meta, task)?.await
    }

    /// Submits an optimization job with a `Conditional Skip` health check and awaits its outcome.
    pub async fn submit_with_health_check<F, H, T>(
        &self,
        meta: OptJobMeta,
        health_check: H,
        task: F,
    ) -> Result<OptRunOutcome<T>, SchedulerError>
    where
        H: FnOnce() -> Option<String> + Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        self.enqueue_with_health_check(meta, health_check, task)?
            .await
    }

    fn enqueue_internal<F, H, T>(
        &self,
        meta: OptJobMeta,
        health_check: Option<H>,
        task: F,
    ) -> Result<OptJobTicket<T>, SchedulerError>
    where
        H: FnOnce() -> Option<String> + Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        self.dispatcher.ensure_started();

        // Pre-flight memory guard before touching queue state.
        let pre_state = self.inner.scheduler.current_memory_state();
        if pre_state.is_warning_or_critical() {
            warn!(
                job_key = %meta.job_key,
                priority = ?meta.priority,
                memory_state = ?pre_state,
                "Deferring prioritized GA job at pre-flight due to memory pressure"
            );
            return Err(SchedulerError::MemoryPressure(pre_state));
        }

        let (tx, rx) = oneshot::channel();
        let shared_tx = Arc::new(Mutex::new(Some(tx)));
        let fail_tx = Arc::clone(&shared_tx);
        let fail_delivery: ErrorDelivery = Box::new(move |err| {
            if let Some(sender) = fail_tx.lock().unwrap_or_else(|p| p.into_inner()).take() {
                let _ = sender.send(Err(err));
            }
        });

        let runner: Box<dyn QueuedJobRunner> = Box::new(TypedQueuedJob {
            priority: meta.priority,
            health_check,
            task,
            tx: shared_tx,
        });

        let mut superseded_delivery: Option<(String, ErrorDelivery)> = None;
        {
            let mut state = self.inner.state.lock().unwrap_or_else(|p| p.into_inner());

            // Lock order invariant: always `queue.state` -> `scheduler.active_jobs`.
            if self.inner.scheduler.is_job_active(&meta.job_key) {
                debug!(
                    job_key = %meta.job_key,
                    "Rejecting queued job because job_key is currently executing"
                );
                return Err(SchedulerError::DuplicateJob(meta.job_key));
            }

            if let Some(existing) = state.pending.get(&meta.job_key) {
                if existing.meta.priority >= meta.priority {
                    debug!(
                        job_key = %meta.job_key,
                        existing_priority = ?existing.meta.priority,
                        submitted_priority = ?meta.priority,
                        "Rejecting duplicate queued job with equal or lower priority"
                    );
                    return Err(SchedulerError::DuplicateJob(meta.job_key));
                }
                // Upgrade priority cleanly: supersede the lower-priority queued entry without running twice.
                if let Some(old_entry) = state.pending.remove(&meta.job_key) {
                    superseded_delivery = Some((meta.job_key.clone(), old_entry.fail_delivery));
                }
            }

            state.next_seq = state.next_seq.wrapping_add(1);
            let seq = state.next_seq;

            let heap_entry = HeapEntry {
                priority: meta.priority,
                last_opt_ts_ms: meta.last_opt_ts_ms,
                enqueued_at_ms: meta.enqueued_at_ms,
                seq,
                job_key: meta.job_key.clone(),
            };

            state.pending.insert(
                meta.job_key.clone(),
                PendingJob {
                    version: seq,
                    meta,
                    runner,
                    fail_delivery,
                },
            );
            state.heap.push(heap_entry);
        }

        if let Some((key, old_fail)) = superseded_delivery {
            old_fail(SchedulerError::DuplicateJob(key));
        }

        self.inner.notify.notify_one();
        Ok(OptJobTicket { rx })
    }
}

enum PoppedDispatch {
    Ready {
        job_key: String,
        job_guard: ActiveJobGuard,
        runner: Box<dyn QueuedJobRunner>,
        fail_delivery: ErrorDelivery,
    },
    Rejected {
        err: SchedulerError,
        fail_delivery: ErrorDelivery,
    },
    Empty,
}

fn pop_next_valid_job(inner: &QueueInner) -> PoppedDispatch {
    let mut state = inner.state.lock().unwrap_or_else(|p| p.into_inner());
    while let Some(entry) = state.heap.pop() {
        let is_current = state
            .pending
            .get(&entry.job_key)
            .is_some_and(|pending| pending.version == entry.seq);
        if !is_current {
            // Discard stale heap entries left behind by priority upgrades.
            continue;
        }

        let pending = state
            .pending
            .remove(&entry.job_key)
            .expect("verified pending key exists");

        // Post-permit memory pressure check before registering active slot or spawning work.
        let post_state: MemoryHealthState = inner.scheduler.current_memory_state();
        if post_state.is_warning_or_critical() {
            warn!(
                job_key = %pending.meta.job_key,
                memory_state = ?post_state,
                "Deferring queued GA job after permit acquisition due to memory pressure"
            );
            return PoppedDispatch::Rejected {
                err: SchedulerError::MemoryPressure(post_state),
                fail_delivery: pending.fail_delivery,
            };
        }

        // Transition atomically from `pending` -> `scheduler.active_jobs` while holding `state` lock.
        match inner.scheduler.try_register_active_job(&pending.meta.job_key) {
            Ok(job_guard) => {
                return PoppedDispatch::Ready {
                    job_key: pending.meta.job_key,
                    job_guard,
                    runner: pending.runner,
                    fail_delivery: pending.fail_delivery,
                };
            }
            Err(err) => {
                return PoppedDispatch::Rejected {
                    err,
                    fail_delivery: pending.fail_delivery,
                };
            }
        }
    }

    PoppedDispatch::Empty
}

async fn wait_until_non_empty(inner: &QueueInner) -> bool {
    loop {
        if inner.closed.load(AtomicOrdering::SeqCst) {
            return false;
        }
        let notified = inner.notify.notified();
        {
            let state = inner.state.lock().unwrap_or_else(|p| p.into_inner());
            if !state.pending.is_empty() {
                return true;
            }
        }
        notified.await;
    }
}

async fn dispatcher_loop(inner: Arc<QueueInner>) {
    loop {
        if !wait_until_non_empty(&inner).await {
            break;
        }

        // Acquire permit BEFORE popping from BinaryHeap so late UrgentColdStart jobs
        // can jump to the front of the heap while existing permits are busy.
        let Ok(permit) = inner.scheduler.acquire_permit().await else {
            break;
        };

        if inner.closed.load(AtomicOrdering::SeqCst) {
            break;
        }

        match pop_next_valid_job(&inner) {
            PoppedDispatch::Ready {
                job_key,
                job_guard,
                runner,
                fail_delivery,
            } => {
                let scheduler = inner.scheduler.clone();
                tokio::spawn(async move {
                    let result = scheduler
                        .execute_with_permit(permit, job_guard, move || runner.run_on_pool())
                        .await;
                    // Delivered strictly AFTER `execute_with_permit` returns so
                    // `active_job_count` and `available_permits` are already released.
                    match result {
                        Ok(deliver) => deliver(),
                        Err(err) => {
                            warn!(job_key = %job_key, error = %err, "Prioritized GA job failed");
                            fail_delivery(err);
                        }
                    }
                });
            }
            PoppedDispatch::Rejected { err, fail_delivery } => {
                drop(permit);
                fail_delivery(err);
            }
            PoppedDispatch::Empty => {
                drop(permit);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use tokio::sync::watch;

    use crate::models::config::ResourceProfileConfig;

    fn test_config(max_concurrent: usize, worker_threads: usize) -> ResourceProfileConfig {
        ResourceProfileConfig {
            max_concurrent_ga_jobs: max_concurrent,
            ga_worker_threads: worker_threads,
            ..ResourceProfileConfig::default()
        }
    }

    #[tokio::test]
    async fn test_priority_queue_urgent_preempts_periodic_backlog() {
        let cfg = test_config(1, 2);
        let (_tx, rx) = watch::channel(MemoryHealthState::Normal);
        let scheduler = OptimizerScheduler::new(&cfg, rx).expect("scheduler should build");
        assert_eq!(scheduler.scoped_prospector_max_threads(), Some(2));

        let queue = PriorityOptQueue::new(scheduler.clone());
        assert_eq!(queue.scoped_prospector_max_threads(), Some(2));

        // 1. Occupy the single permit with a blocking holder job.
        let (started_tx, started_rx) = oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let holder_ticket = queue
            .enqueue(
                OptJobMeta::new("HOLDER", OptPriority::PeriodicRefresh, 0, 0),
                move || {
                    let _ = started_tx.send(());
                    let _ = release_rx.recv();
                    "holder_done"
                },
            )
            .expect("holder enqueue should succeed");
        started_rx.await.expect("holder should start");
        assert_eq!(queue.active_job_count(), 1);
        assert_eq!(scheduler.available_permits(), 0);

        // 2. Enqueue 100 PeriodicRefresh jobs into the backlog.
        let execution_order = Arc::new(Mutex::new(Vec::<String>::with_capacity(101)));
        let mut tickets = Vec::with_capacity(101);
        for idx in 0..100i64 {
            let key = format!("ASSET_{:03}", idx);
            let log = Arc::clone(&execution_order);
            let key_clone = key.clone();
            let ticket = queue
                .enqueue(
                    OptJobMeta::new(key, OptPriority::PeriodicRefresh, 10_000 + idx, idx),
                    move || {
                        let thread_name = std::thread::current()
                            .name()
                            .unwrap_or_default()
                            .to_string();
                        assert!(
                            thread_name.starts_with("ga-worker-"),
                            "expected ga-worker-* thread, got '{}'",
                            thread_name
                        );
                        log.lock().unwrap().push(key_clone);
                    },
                )
                .expect("periodic enqueue should succeed");
            tickets.push(ticket);
        }
        assert_eq!(queue.pending_len(), 100);

        // 3. Submit 1 UrgentColdStart job after all 100 PeriodicRefresh jobs.
        let urgent_log = Arc::clone(&execution_order);
        let urgent_ticket = queue
            .enqueue(
                OptJobMeta::new("URGENT_COLD_START", OptPriority::UrgentColdStart, 999_999, 999),
                move || {
                    urgent_log
                        .lock()
                        .unwrap()
                        .push("URGENT_COLD_START".to_string());
                },
            )
            .expect("urgent enqueue should succeed");
        tickets.push(urgent_ticket);
        assert_eq!(queue.pending_len(), 101);

        // 4. Release the holder and await all 101 jobs.
        let _ = release_tx.send(());
        assert_eq!(
            holder_ticket.await,
            Ok(OptRunOutcome::Executed("holder_done"))
        );
        for ticket in tickets {
            assert_eq!(ticket.await, Ok(OptRunOutcome::Executed(())));
        }

        let order = execution_order.lock().unwrap();
        assert_eq!(order.len(), 101);
        assert_eq!(
            order[0], "URGENT_COLD_START",
            "UrgentColdStart must preempt all 100 PeriodicRefresh jobs, got {:?}",
            &order[..5]
        );
        assert_eq!(queue.pending_len(), 0);
        assert_eq!(queue.active_job_count(), 0);
        assert_eq!(scheduler.available_permits(), 1);
    }

    #[tokio::test]
    async fn test_priority_queue_staleness_first_fairness_within_same_priority() {
        let cfg = test_config(1, 2);
        let (_tx, rx) = watch::channel(MemoryHealthState::Normal);
        let scheduler = OptimizerScheduler::new(&cfg, rx).expect("scheduler should build");
        let queue = PriorityOptQueue::new(scheduler.clone());

        let (started_tx, started_rx) = oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let holder = queue
            .enqueue(
                OptJobMeta::new("HOLDER", OptPriority::UrgentColdStart, 0, 0),
                move || {
                    let _ = started_tx.send(());
                    let _ = release_rx.recv();
                },
            )
            .expect("holder enqueue");
        started_rx.await.expect("holder started");

        let order = Arc::new(Mutex::new(Vec::<String>::new()));
        let specs = vec![
            ("FRESH", OptPriority::PeriodicRefresh, 3_000, 10),
            ("MID", OptPriority::PeriodicRefresh, 2_000, 20),
            ("STALE_FIFO_2", OptPriority::PeriodicRefresh, 1_000, 40),
            ("STALE_FIFO_1", OptPriority::PeriodicRefresh, 1_000, 30),
            ("ADAPTIVE", OptPriority::AdaptiveRecovery, 9_999, 50),
        ];

        let mut tickets = Vec::new();
        for (key, prio, last_ts, enq_ts) in specs {
            let log = Arc::clone(&order);
            let k = key.to_string();
            tickets.push(
                queue
                    .enqueue(OptJobMeta::new(key, prio, last_ts, enq_ts), move || {
                        log.lock().unwrap().push(k);
                    })
                    .expect("enqueue should succeed"),
            );
        }

        let _ = release_tx.send(());
        holder.await.expect("holder ok");
        for ticket in tickets {
            assert_eq!(ticket.await, Ok(OptRunOutcome::Executed(())));
        }

        let actual = order.lock().unwrap().clone();
        assert_eq!(
            actual,
            vec!["ADAPTIVE", "STALE_FIFO_1", "STALE_FIFO_2", "MID", "FRESH"]
        );
    }

    #[tokio::test]
    async fn test_priority_queue_dedup_and_memory_pressure_rejection() {
        let cfg = test_config(1, 2);
        let (mem_tx, mem_rx) = watch::channel(MemoryHealthState::Normal);
        let scheduler = OptimizerScheduler::new(&cfg, mem_rx).expect("scheduler should build");
        let queue = PriorityOptQueue::new(scheduler.clone());

        // 1. Duplicate rejection while job_key is executing, plus queued priority upgrade without double-run.
        let (started_tx, started_rx) = oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let btc_ticket = queue
            .enqueue(
                OptJobMeta::new("BTCUSDT", OptPriority::PeriodicRefresh, 100, 1),
                move || {
                    let _ = started_tx.send(());
                    let _ = release_rx.recv();
                    "btc"
                },
            )
            .expect("btc enqueue");
        started_rx.await.expect("btc started");

        // Submitting same key while running must return DuplicateJob.
        let dup_running = queue
            .submit(
                OptJobMeta::new("BTCUSDT", OptPriority::UrgentColdStart, 100, 2),
                || "dup",
            )
            .await;
        assert_eq!(
            dup_running,
            Err(SchedulerError::DuplicateJob("BTCUSDT".to_string()))
        );

        // Queue ETHUSDT at PeriodicRefresh, reject equal-priority duplicate, then upgrade to UrgentColdStart.
        let eth_runs = Arc::new(AtomicUsize::new(0));
        let eth_runs_1 = Arc::clone(&eth_runs);
        let eth_periodic = queue
            .enqueue(
                OptJobMeta::new("ETHUSDT", OptPriority::PeriodicRefresh, 500, 10),
                move || {
                    eth_runs_1.fetch_add(1, AtomicOrdering::SeqCst);
                    "eth_periodic"
                },
            )
            .expect("eth periodic enqueue");

        let eth_dup = queue
            .enqueue(
                OptJobMeta::new("ETHUSDT", OptPriority::PeriodicRefresh, 500, 11),
                || "eth_dup",
            )
            .err()
            .expect("equal-priority duplicate must fail");
        assert_eq!(eth_dup, SchedulerError::DuplicateJob("ETHUSDT".to_string()));

        let eth_runs_2 = Arc::clone(&eth_runs);
        let eth_urgent = queue
            .enqueue(
                OptJobMeta::new("ETHUSDT", OptPriority::UrgentColdStart, 500, 12),
                move || {
                    eth_runs_2.fetch_add(1, AtomicOrdering::SeqCst);
                    "eth_urgent"
                },
            )
            .expect("higher-priority upgrade must succeed");
        assert_eq!(queue.queued_priority("ETHUSDT"), Some(OptPriority::UrgentColdStart));
        assert_eq!(queue.pending_len(), 1);
        assert_eq!(
            eth_periodic.await,
            Err(SchedulerError::DuplicateJob("ETHUSDT".to_string()))
        );

        let _ = release_tx.send(());
        assert_eq!(btc_ticket.await, Ok(OptRunOutcome::Executed("btc")));
        assert_eq!(eth_urgent.await, Ok(OptRunOutcome::Executed("eth_urgent")));
        assert_eq!(eth_runs.load(AtomicOrdering::SeqCst), 1);

        // 2. Pre-flight memory pressure rejection.
        mem_tx
            .send(MemoryHealthState::Warning { used_pct: 85.0 })
            .expect("mem send");
        let warn_res = queue
            .submit(
                OptJobMeta::new("SOLUSDT", OptPriority::UrgentColdStart, 0, 20),
                || 1usize,
            )
            .await;
        assert_eq!(
            warn_res,
            Err(SchedulerError::MemoryPressure(MemoryHealthState::Warning {
                used_pct: 85.0
            }))
        );
        assert_eq!(queue.pending_len(), 0);
        assert_eq!(queue.active_job_count(), 0);

        // 3. Post-permit memory pressure rejection when RAM spikes while waiting for permit.
        mem_tx.send(MemoryHealthState::Normal).expect("mem normal");
        let (hold_tx, hold_rx) = oneshot::channel();
        let (unhold_tx, unhold_rx) = std::sync::mpsc::channel::<()>();
        let holder = queue
            .enqueue(
                OptJobMeta::new("HOLDER2", OptPriority::PeriodicRefresh, 0, 30),
                move || {
                    let _ = hold_tx.send(());
                    let _ = unhold_rx.recv();
                },
            )
            .expect("holder2 enqueue");
        hold_rx.await.expect("holder2 started");

        let sol_ran = Arc::new(AtomicUsize::new(0));
        let sol_ran_clone = Arc::clone(&sol_ran);
        let sol_ticket = queue
            .enqueue(
                OptJobMeta::new("SOLUSDT", OptPriority::UrgentColdStart, 0, 31),
                move || {
                    sol_ran_clone.fetch_add(1, AtomicOrdering::SeqCst);
                },
            )
            .expect("sol enqueue");
        assert_eq!(queue.pending_len(), 1);

        mem_tx
            .send(MemoryHealthState::Critical { used_pct: 94.5 })
            .expect("mem critical");
        let _ = unhold_tx.send(());

        assert_eq!(holder.await, Ok(OptRunOutcome::Executed(())));
        assert_eq!(
            sol_ticket.await,
            Err(SchedulerError::MemoryPressure(MemoryHealthState::Critical {
                used_pct: 94.5
            }))
        );
        assert_eq!(sol_ran.load(AtomicOrdering::SeqCst), 0);

        // 4. Panic RAII cleanup releases key and permit.
        mem_tx.send(MemoryHealthState::Normal).expect("mem normal");
        let panic_res = queue
            .submit(
                OptJobMeta::new("PANIC_SYM", OptPriority::UrgentColdStart, 0, 40),
                || -> &'static str { panic!("simulated queue panic") },
            )
            .await;
        assert!(matches!(panic_res, Err(SchedulerError::TaskJoin(_))));
        assert_eq!(queue.pending_len(), 0);
        assert_eq!(queue.active_job_count(), 0);
        assert_eq!(scheduler.available_permits(), 1);

        let recovered = queue
            .submit(
                OptJobMeta::new("PANIC_SYM", OptPriority::UrgentColdStart, 0, 41),
                || "recovered",
            )
            .await;
        assert_eq!(recovered, Ok(OptRunOutcome::Executed("recovered")));
    }

    #[tokio::test]
    async fn test_priority_queue_conditional_skip_healthy_dna() {
        let cfg = test_config(1, 2);
        let (_tx, rx) = watch::channel(MemoryHealthState::Normal);
        let scheduler = OptimizerScheduler::new(&cfg, rx).expect("scheduler should build");
        let queue = PriorityOptQueue::new(scheduler.clone());

        let task_calls = Arc::new(AtomicUsize::new(0));

        // 1. Healthy DNA on PeriodicRefresh -> skipped without calling heavy GA task.
        let calls_1 = Arc::clone(&task_calls);
        let skipped = queue
            .submit_with_health_check(
                OptJobMeta::new("BTCUSDT", OptPriority::PeriodicRefresh, 1_000, 1),
                || Some("OOS Sharpe 2.10 >= threshold".to_string()),
                move || {
                    calls_1.fetch_add(1, AtomicOrdering::SeqCst);
                    "should_not_run"
                },
            )
            .await;
        assert_eq!(
            skipped,
            Ok(OptRunOutcome::SkippedHealthy {
                reason: "OOS Sharpe 2.10 >= threshold".to_string()
            })
        );
        assert_eq!(task_calls.load(AtomicOrdering::SeqCst), 0);
        assert_eq!(queue.pending_len(), 0);
        assert_eq!(queue.active_job_count(), 0);
        assert_eq!(scheduler.available_permits(), 1);

        // 2. Unhealthy DNA on PeriodicRefresh -> executes full GA task.
        let calls_2 = Arc::clone(&task_calls);
        let executed = queue
            .submit_with_health_check(
                OptJobMeta::new("BTCUSDT", OptPriority::PeriodicRefresh, 1_000, 2),
                || None,
                move || {
                    calls_2.fetch_add(1, AtomicOrdering::SeqCst);
                    "reoptimized_dna"
                },
            )
            .await;
        assert_eq!(executed, Ok(OptRunOutcome::Executed("reoptimized_dna")));
        assert_eq!(task_calls.load(AtomicOrdering::SeqCst), 1);

        // 3. UrgentColdStart must NEVER be skipped even if a health_check closure returns Some(...).
        let calls_3 = Arc::clone(&task_calls);
        let urgent = queue
            .submit_with_health_check(
                OptJobMeta::new("BTCUSDT", OptPriority::UrgentColdStart, 1_000, 3),
                || Some("would skip if periodic".to_string()),
                move || {
                    calls_3.fetch_add(1, AtomicOrdering::SeqCst);
                    "cold_start_dna"
                },
            )
            .await;
        assert_eq!(urgent, Ok(OptRunOutcome::Executed("cold_start_dna")));
        assert_eq!(task_calls.load(AtomicOrdering::SeqCst), 2);
        assert_eq!(queue.pending_len(), 0);
        assert_eq!(queue.active_job_count(), 0);
        assert_eq!(scheduler.available_permits(), 1);
    }
}
