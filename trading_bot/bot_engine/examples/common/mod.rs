// trading_bot/bot_engine/examples/common/mod.rs
//
// 🛠️ SHARED UTILITIES & SCAFFOLD FRAMEWORK FOR BOT ENGINE EXAMPLES

use std::error::Error;
use std::path::Path;
use std::sync::Arc;
use tracing_appender::non_blocking::WorkerGuard;

use bot_engine::data_engine::sqlite_impl::SqliteStore;
use bot_engine::models::weight_monitor::WeightMonitor;

/// Bộ bảo vệ WorkerGuard kép cho 2 luồng log không đồng bộ kèm đường dẫn thư mục log phiên
pub struct LoggingGuards {
    pub _system: WorkerGuard,
    pub _trades: WorkerGuard,
    pub log_dir: String,
}

/// Khởi tạo Logger kép vào đúng thư mục chỉ định `log_dir` (phục vụ L2 Sub-Process Worker)
#[allow(dead_code)]
pub fn init_logging_at_dir(log_dir: &Path, console_bins: &[&str]) -> Result<LoggingGuards, Box<dyn Error>> {
    let guards = bot_engine::telemetry::logging::init_dual_logging_at_dir(log_dir, console_bins)
        .map_err(|e| e as Box<dyn Error>)?;
    let resolved_dir = guards.log_dir.to_string_lossy().into_owned();

    println!("📁 [LOGGING SETUP] Thư mục log độc lập phiên này: {}", resolved_dir);

    Ok(LoggingGuards {
        _system: guards._system,
        _trades: guards._trades,
        log_dir: resolved_dir,
    })
}

/// Khởi tạo Logger kép độc lập (Dual-Appender: System Log + Trades OOS Telemetry Log + Lean Console)
/// Tự động tạo thư mục riêng biệt theo ngày giờ: examples/logs/run_{strategy_id}_{timestamp}/
pub fn init_logging(strategy_id: &str) -> Result<LoggingGuards, Box<dyn Error>> {
    let guards = bot_engine::telemetry::logging::init_dual_logging(
        "examples/logs",
        strategy_id,
        &["walk_forward_smart_seed"],
    )
    .map_err(|e| e as Box<dyn Error>)?;
    let log_dir = guards.log_dir.to_string_lossy().into_owned();

    println!("📁 [LOGGING SETUP] Thư mục log độc lập phiên này: {}", log_dir);

    Ok(LoggingGuards {
        _system: guards._system,
        _trades: guards._trades,
        log_dir,
    })
}

/// Khởi tạo Dual-Logger (Alias tiện dụng)
#[allow(dead_code)]
pub fn init_dual_logging(
    strategy_id: &str,
) -> Result<LoggingGuards, Box<dyn Error>> {
    init_logging(strategy_id)
}

/// [SCAFFOLD] Tự động dò tìm đường dẫn file cấu hình tương đối (Config Resolver)
#[allow(dead_code)]
pub fn resolve_strategy_config_path(strategy_id: &str) -> String {
    bot_engine::models::config::PathResolver::resolve_strategy_config(strategy_id)
}

/// [SCAFFOLD] Khởi tạo Database SQLite tại đường dẫn tùy biến và WeightMonitor
#[allow(dead_code)]
pub fn setup_sqlite_and_monitor_at(
    db_path: &Path,
    weight_limit: u32,
) -> Result<(Arc<SqliteStore>, Arc<WeightMonitor>), Box<dyn Error>> {
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let db_path_str = db_path.to_string_lossy();
    let db_store = Arc::new(SqliteStore::new(&db_path_str)?);
    let monitor = Arc::new(WeightMonitor::new(weight_limit));
    Ok((db_store, monitor))
}

/// [SCAFFOLD] Khởi tạo Database SQLite và WeightMonitor tiêu chuẩn cho các bài test
#[allow(dead_code)]
pub fn setup_sqlite_and_monitor(
    strategy_id: &str,
    weight_limit: u32,
) -> Result<(Arc<SqliteStore>, Arc<WeightMonitor>), Box<dyn Error>> {
    let db_path = Path::new("examples/storage").join(format!("{}.db", strategy_id));
    setup_sqlite_and_monitor_at(&db_path, weight_limit)
}
