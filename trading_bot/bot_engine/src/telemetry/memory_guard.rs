// trading_bot/bot_engine/src/telemetry/memory_guard.rs
//
// Host RAM/CPU detection and background MemoryGuard publisher over tokio::sync::watch.
// Uses direct OS inspection (Windows GlobalMemoryStatusEx via kernel32, Linux /proc/meminfo)
// with zero external crate dependency.

use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tracing::{error, info, warn};

use crate::models::config::ResourceProfileConfig;
pub use crate::models::config::{detect_host_hardware, read_system_memory_pct};

/// Current host memory pressure state published by `MemoryGuard`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MemoryHealthState {
    Normal,
    Warning { used_pct: f64 },
    Critical { used_pct: f64 },
}

impl MemoryHealthState {
    pub fn is_normal(&self) -> bool {
        matches!(self, Self::Normal)
    }

    pub fn is_warning_or_critical(&self) -> bool {
        !self.is_normal()
    }

    pub fn is_critical(&self) -> bool {
        matches!(self, Self::Critical { .. })
    }

    pub fn used_pct(&self) -> Option<f64> {
        match *self {
            Self::Normal => None,
            Self::Warning { used_pct } | Self::Critical { used_pct } => Some(used_pct),
        }
    }
}

/// Evaluates system memory usage percentage against warning and critical thresholds.
///
/// Non-finite inputs (`NaN`, `+/-inf`) or invalid thresholds safely fall back to
/// `MemoryHealthState::Normal` so bad sensor readings never propagate `NaN` or trigger
/// false panic states.
pub fn evaluate_threshold(used_pct: f64, warn_pct: f64, crit_pct: f64) -> MemoryHealthState {
    if !used_pct.is_finite() || !warn_pct.is_finite() || !crit_pct.is_finite() {
        return MemoryHealthState::Normal;
    }
    if used_pct < 0.0 {
        return MemoryHealthState::Normal;
    }
    if used_pct >= crit_pct {
        MemoryHealthState::Critical { used_pct }
    } else if used_pct >= warn_pct {
        MemoryHealthState::Warning { used_pct }
    } else {
        MemoryHealthState::Normal
    }
}

/// Background host memory watchdog publishing `MemoryHealthState` over a `watch` channel.
pub struct MemoryGuard {
    rx: watch::Receiver<MemoryHealthState>,
    shutdown_tx: Option<watch::Sender<bool>>,
    handle: Option<JoinHandle<()>>,
}

impl MemoryGuard {
    /// Starts the background memory monitor task if a Tokio runtime is active.
    pub fn start(warn_pct: f64, crit_pct: f64, check_interval_secs: u64) -> Self {
        let initial_state = read_system_memory_pct()
            .map(|pct| evaluate_threshold(pct, warn_pct, crit_pct))
            .unwrap_or(MemoryHealthState::Normal);

        let (tx, rx) = watch::channel(initial_state);
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

        let handle = match Handle::try_current() {
            Ok(rt) => {
                let interval_secs = check_interval_secs.max(1);
                Some(rt.spawn(async move {
                    let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
                    // Consume the immediate first tick since we already sampled initial_state.
                    ticker.tick().await;
                    let mut last_state = initial_state;

                    loop {
                        tokio::select! {
                            _ = shutdown_rx.changed() => {
                                if *shutdown_rx.borrow() {
                                    break;
                                }
                            }
                            _ = ticker.tick() => {
                                if let Some(used_pct) = read_system_memory_pct() {
                                    let next_state = evaluate_threshold(used_pct, warn_pct, crit_pct);
                                    Self::log_transition(last_state, next_state);
                                    if next_state != last_state {
                                        last_state = next_state;
                                        let _ = tx.send(next_state);
                                    }
                                }
                            }
                        }
                    }
                }))
            }
            Err(_) => {
                warn!("MemoryGuard::start called outside Tokio runtime; background polling disabled");
                None
            }
        };

        Self {
            rx,
            shutdown_tx: Some(shutdown_tx),
            handle,
        }
    }

    pub fn from_config(cfg: &ResourceProfileConfig) -> Self {
        Self::start(
            cfg.memory_warn_threshold_pct,
            cfg.memory_critical_threshold_pct,
            cfg.memory_check_interval_secs,
        )
    }

    fn log_transition(prev: MemoryHealthState, next: MemoryHealthState) {
        match (prev, next) {
            (_, MemoryHealthState::Critical { used_pct }) => {
                error!(
                    "🚨 [MEMORY GUARD CRITICAL] Host RAM at {:.1}% — pausing new GA jobs and requesting cache release",
                    used_pct
                );
            }
            (MemoryHealthState::Normal, MemoryHealthState::Warning { used_pct }) => {
                warn!(
                    "⚠️ [MEMORY GUARD WARNING] Host RAM at {:.1}% — deferring new GA jobs while keeping live WS/SL active",
                    used_pct
                );
            }
            (MemoryHealthState::Warning { .. } | MemoryHealthState::Critical { .. }, MemoryHealthState::Normal) => {
                info!("✅ [MEMORY GUARD RECOVERED] Host RAM pressure returned to Normal");
            }
            _ => {}
        }
    }

    pub fn subscribe(&self) -> watch::Receiver<MemoryHealthState> {
        self.rx.clone()
    }

    pub fn current_state(&self) -> MemoryHealthState {
        *self.rx.borrow()
    }

    pub fn stop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(true);
        }
        if let Some(handle) = self.handle.take() {
            handle.abort();
        }
    }
}

impl Drop for MemoryGuard {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_evaluate_threshold_boundaries_and_nan() {
        assert_eq!(evaluate_threshold(50.0, 80.0, 90.0), MemoryHealthState::Normal);
        assert_eq!(evaluate_threshold(79.99, 80.0, 90.0), MemoryHealthState::Normal);
        assert_eq!(
            evaluate_threshold(80.0, 80.0, 90.0),
            MemoryHealthState::Warning { used_pct: 80.0 }
        );
        assert_eq!(
            evaluate_threshold(89.99, 80.0, 90.0),
            MemoryHealthState::Warning { used_pct: 89.99 }
        );
        assert_eq!(
            evaluate_threshold(90.0, 80.0, 90.0),
            MemoryHealthState::Critical { used_pct: 90.0 }
        );
        assert_eq!(
            evaluate_threshold(97.5, 80.0, 90.0),
            MemoryHealthState::Critical { used_pct: 97.5 }
        );

        // Non-finite and negative values must safely evaluate to Normal without propagating NaN
        assert_eq!(evaluate_threshold(f64::NAN, 80.0, 90.0), MemoryHealthState::Normal);
        assert_eq!(evaluate_threshold(f64::INFINITY, 80.0, 90.0), MemoryHealthState::Normal);
        assert_eq!(evaluate_threshold(f64::NEG_INFINITY, 80.0, 90.0), MemoryHealthState::Normal);
        assert_eq!(evaluate_threshold(-5.0, 80.0, 90.0), MemoryHealthState::Normal);
        assert_eq!(evaluate_threshold(85.0, f64::NAN, 90.0), MemoryHealthState::Normal);
    }

    #[test]
    fn test_read_system_memory_pct_and_hardware() {
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        {
            let pct = read_system_memory_pct().expect("OS memory query should succeed");
            assert!(pct.is_finite() && (0.0..=100.0).contains(&pct));

            let (cpus, ram_gb) = detect_host_hardware();
            assert!(cpus >= 1);
            assert!(ram_gb.is_finite() && ram_gb > 0.0);
        }
    }

    #[tokio::test]
    async fn test_memory_guard_lifecycle() {
        let mut guard = MemoryGuard::start(80.0, 90.0, 60);
        let rx = guard.subscribe();
        let state = *rx.borrow();
        // Verify valid variant without assuming host load level
        match state {
            MemoryHealthState::Normal => {}
            MemoryHealthState::Warning { used_pct } | MemoryHealthState::Critical { used_pct } => {
                assert!(used_pct.is_finite());
            }
        }
        guard.stop();
    }
}
