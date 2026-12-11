// trading_bot/bot_engine/src/telemetry/logging.rs
//
// Shared 3-layer Dual-Logging setup (stdout, system.log, trades.log)
// Matching examples/common/mod.rs filtering & formatting so binaries and examples stay DRY.

use std::collections::HashSet;
use std::error::Error;
use std::path::{Path, PathBuf};
use chrono::Local;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::filter::Directive;
use tracing_subscriber::{fmt, prelude::*, EnvFilter};

/// Holds async non-blocking writer guards for `system.log` and `trades.log`
/// along with the created run log directory path.
pub struct DualLoggingGuards {
    pub _system: WorkerGuard,
    pub _trades: WorkerGuard,
    pub log_dir: PathBuf,
}

fn parse_directive(raw: &str) -> Result<Directive, Box<dyn Error + Send + Sync>> {
    raw.parse::<Directive>()
        .map_err(|e| format!("Invalid log directive '{}': {}", raw, e).into())
}

fn add_unique_info_directives(
    mut filter: EnvFilter,
    targets: &[&str],
    seen: &mut HashSet<String>,
) -> Result<EnvFilter, Box<dyn Error + Send + Sync>> {
    for &target in targets {
        let trimmed = target.trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            let directive = parse_directive(&format!("{}=info", trimmed))?;
            filter = filter.add_directive(directive);
        }
    }
    Ok(filter)
}

fn build_system_filter(console_bins: &[&str]) -> Result<EnvFilter, Box<dyn Error + Send + Sync>> {
    if let Ok(env_filter) = EnvFilter::try_from_default_env() {
        return Ok(env_filter);
    }

    let mut filter = EnvFilter::new("warn")
        .add_directive(parse_directive("bot_engine=info")?)
        .add_directive(parse_directive("quant_telemetry=info")?)
        .add_directive(parse_directive("helios=warn")?)
        .add_directive(parse_directive("binance_sdk=warn")?)
        .add_directive(parse_directive("reqwest=warn")?)
        .add_directive(parse_directive("hyper=warn")?)
        .add_directive(parse_directive("hyper_util=warn")?);

    let mut seen = HashSet::from([
        "bot_engine".to_string(),
        "quant_telemetry".to_string(),
    ]);
    filter = add_unique_info_directives(filter, console_bins, &mut seen)?;
    Ok(filter)
}

fn build_trades_filter(console_bins: &[&str]) -> Result<EnvFilter, Box<dyn Error + Send + Sync>> {
    let mut filter = EnvFilter::new("off")
        .add_directive(parse_directive("bot_engine::execution::paper_trader=info")?)
        .add_directive(parse_directive("bot_engine::execution::live_engine=info")?)
        .add_directive(parse_directive("bot_engine::controller::asset_actor=info")?)
        .add_directive(parse_directive("quant_telemetry=info")?);

    let mut seen = HashSet::from([
        "bot_engine::execution::paper_trader".to_string(),
        "bot_engine::execution::live_engine".to_string(),
        "bot_engine::controller::asset_actor".to_string(),
        "quant_telemetry".to_string(),
    ]);
    filter = add_unique_info_directives(filter, console_bins, &mut seen)?;
    Ok(filter)
}

fn build_stdout_filter(console_bins: &[&str]) -> Result<EnvFilter, Box<dyn Error + Send + Sync>> {
    let mut filter = EnvFilter::new("warn")
        .add_directive(parse_directive("bot_engine::execution::paper_trader=info")?)
        .add_directive(parse_directive("bot_engine::execution::live_engine=info")?)
        .add_directive(parse_directive("bot_engine::controller::asset_actor=info")?)
        .add_directive(parse_directive("quant_telemetry=info")?)
        .add_directive(parse_directive("binance_sdk=warn")?)
        .add_directive(parse_directive("reqwest=warn")?)
        .add_directive(parse_directive("hyper=warn")?)
        .add_directive(parse_directive("hyper_util=warn")?);

    let mut seen = HashSet::from([
        "bot_engine::execution::paper_trader".to_string(),
        "bot_engine::execution::live_engine".to_string(),
        "bot_engine::controller::asset_actor".to_string(),
        "quant_telemetry".to_string(),
    ]);
    filter = add_unique_info_directives(filter, console_bins, &mut seen)?;
    Ok(filter)
}

/// Initializes the 3-layer Dual-Logging pipeline (`stdout`, `system.log`, `trades.log`) inside an exact `log_dir`.
///
/// Uses `try_init()` so repeated invocations (e.g. across unit tests) remain idempotent
/// without panicking.
pub fn init_dual_logging_at_dir(
    log_dir: &Path,
    console_bins: &[&str],
) -> Result<DualLoggingGuards, Box<dyn Error + Send + Sync>> {
    std::fs::create_dir_all(log_dir)?;

    let system_appender = tracing_appender::rolling::never(log_dir, "system.log");
    let (system_non_blocking, system_guard) = tracing_appender::non_blocking(system_appender);
    let system_filter = build_system_filter(console_bins)?;
    let system_layer = fmt::layer()
        .with_writer(system_non_blocking)
        .with_ansi(false)
        .with_filter(system_filter);

    let trades_appender = tracing_appender::rolling::never(log_dir, "trades.log");
    let (trades_non_blocking, trades_guard) = tracing_appender::non_blocking(trades_appender);
    let trades_filter = build_trades_filter(console_bins)?;
    let trades_layer = fmt::layer()
        .with_writer(trades_non_blocking)
        .with_ansi(false)
        .with_filter(trades_filter);

    let stdout_filter = build_stdout_filter(console_bins)?;
    let stdout_layer = fmt::layer()
        .with_writer(std::io::stdout)
        .with_filter(stdout_filter);

    let _ = tracing_subscriber::registry()
        .with(stdout_layer)
        .with(system_layer)
        .with(trades_layer)
        .try_init();

    Ok(DualLoggingGuards {
        _system: system_guard,
        _trades: trades_guard,
        log_dir: log_dir.to_path_buf(),
    })
}

/// Initializes the 3-layer Dual-Logging pipeline (`stdout`, `system.log`, `trades.log`).
///
/// Uses `try_init()` so repeated invocations (e.g. across unit tests) remain idempotent
/// without panicking.
pub fn init_dual_logging(
    log_root: &str,
    strategy_id: &str,
    console_bins: &[&str],
) -> Result<DualLoggingGuards, Box<dyn Error + Send + Sync>> {
    let clean_strategy = if strategy_id.trim().is_empty() {
        "default"
    } else {
        strategy_id.trim()
    };
    let timestamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let log_dir = Path::new(log_root).join(format!("run_{}_{}", clean_strategy, timestamp));
    init_dual_logging_at_dir(&log_dir, console_bins)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_init_dual_logging_is_idempotent() {
        let temp_root = std::env::temp_dir().join(format!(
            "bot_engine_logging_test_{}",
            uuid::Uuid::new_v4()
        ));
        let root_str = temp_root.to_string_lossy().into_owned();

        let first = init_dual_logging(&root_str, "helios_v3", &["bot_engine", "walk_forward_smart_seed"]);
        assert!(first.is_ok(), "first init_dual_logging failed: {:?}", first.err());
        let g1 = first.unwrap();
        assert!(g1.log_dir.exists());

        // Second call in same process must not panic thanks to try_init()
        let second = init_dual_logging(&root_str, "helios_v3", &["bot_engine"]);
        assert!(second.is_ok(), "second init_dual_logging failed: {:?}", second.err());
        let g2 = second.unwrap();
        assert!(g2.log_dir.exists());

        drop(g1);
        drop(g2);
        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn test_init_dual_logging_at_dir_creates_exact_directory() {
        let exact_dir = std::env::temp_dir().join(format!(
            "bot_engine_exact_dir_{}",
            uuid::Uuid::new_v4()
        ));

        let res = init_dual_logging_at_dir(&exact_dir, &["walk_forward_smart_seed"]);
        assert!(res.is_ok(), "init_dual_logging_at_dir failed: {:?}", res.err());
        let guard = res.unwrap();
        assert_eq!(guard.log_dir, exact_dir);
        assert!(exact_dir.exists());

        drop(guard);
        let _ = std::fs::remove_dir_all(&exact_dir);
    }

    #[test]
    fn test_filter_builders_accept_valid_bins() {
        assert!(build_system_filter(&["bot_engine", "live_demo_runner"]).is_ok());
        assert!(build_trades_filter(&["walk_forward_smart_seed"]).is_ok());
        assert!(build_stdout_filter(&["bot_engine"]).is_ok());
    }
}
