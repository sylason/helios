// trading_bot/bot_engine/examples/walk_forward_smart_seed.rs
//
// 🧪 WALK-FORWARD STRATEGY EVALUATOR WITH SMART SEEDING (0.5% CHAMPION SEED INJECTION)
// Luồng thực thi:
// 1. Nạp dữ liệu nến lịch sử từ Binance REST API vào SQLite.
// 2. Huấn luyện GA Optimizer ban đầu trên cửa sổ In-Sample.
// 3. Chạy Out-Of-Sample theo 1 trong 2 chế độ:
//    - `fast_chunked` (mặc định): Gọi `HeliosBridge::evaluate_oos_chunk` trên từng đoạn `[Warmup + Chunk OOS]` giữa 2 mốc Re-Opt (~200x-500x nhanh hơn).
//    - `parity_actor` (`--parity-mode` / `WALK_FORWARD_MODE=parity_actor`): Khởi chạy EventBus, PaperTrader & AssetActor bơm từng nến để đối chiếu 1:1.
// 4. [FEATURE A - SMART SEEDING 0.5%]: Định kỳ N phút (mặc định 720p = 12h), trước khi Re-Optimize, lấy duy nhất 1 cá thể Rank 1 Champion làm Seed tiêm vào Generation 0 (chiếm 0.5% quần thể), 99.5% còn lại là cá thể mới ngẫu nhiên.
// 5. [FEATURE B - TÙY CHỌN]: Tắt mặc định khi bật Paper Trading; bật lại bằng `ENABLE_DIAG_EVAL=true` hoặc `--with-diag-eval`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use chrono::{Local, TimeZone, Utc};
use tracing::{error, info, warn};

use bot_engine::controller::asset_actor::{ActorRunOutput, AssetActor};
use bot_engine::data_engine::binance_rest::InitialSync;
use bot_engine::data_engine::sqlite_impl::SqliteStore;
use bot_engine::execution::engine::{ExecutionCore, ExecutionEngine, ExecutionEngineFactory};
use bot_engine::execution::paper_engine::PaperExecutionEngine;
use bot_engine::models::asset_spec::AssetSpec;
use bot_engine::models::bus::EventBus;
use bot_engine::models::config::EngineConfig;
use bot_engine::models::models::{Candle, DnaChannelState};
use bot_engine::models::repository::{CandleRepository, StrategyRepository};
use bot_engine::optimizer::helios_bridge::HeliosBridge;
use bot_engine::optimizer::prospector_runner::ProspectorRunner;
use bot_engine::telemetry::visual_report::{VisualReportGenerator, VisualReportTelemetry};
use ferro_trade::strategy::{InitContext, RuntimeMarketContext, Strategy, TickContext};
use helios::arbiter::{ActiveRegimes, ActiveScanners, ScannerId};
use helios::config::HeliosConfigV3;
use helios::strategy::HeliosStrategyV3;
use helios::telemetry::{format_active_dna_log_lines, resolve_active_dna_fields, ActiveDnaField};

#[path = "common/ctrader_client.rs"]
mod ctrader_client;
#[path = "common/mod.rs"]
mod common;
#[path = "common/suite_config.rs"]
mod suite_config;

use suite_config::{
    build_case_summary_report, build_failed_case_report, format_suite_scorecard_lines,
    resolve_enabled_cases, resolve_example_path, resolve_examples_root, CaseSummaryReport,
    MarketKind, ResolvedCaseConfig, SuiteCliOverrides, SuiteConfigFile, SuiteMode,
};

const DEFAULT_SUITE_REL_PATH: &str = "examples/suites/suite_quick.json";

#[derive(Debug, Clone)]
enum CliLaunchCommand {
    Suite {
        suite_path: Option<PathBuf>,
        overrides: SuiteCliOverrides,
        dry_run: bool,
    },
    Single {
        case_cfg: Box<ResolvedCaseConfig>,
    },
    Worker {
        case_config_path: PathBuf,
        log_dir: PathBuf,
    },
}

static WF_ACTIVE_SCANNERS: OnceLock<ActiveScanners> = OnceLock::new();
static WF_ACTIVE_REGIMES: OnceLock<ActiveRegimes> = OnceLock::new();

#[derive(Clone, Debug)]
struct IsolatedHeliosStrategy(HeliosStrategyV3);

impl Strategy for IsolatedHeliosStrategy {
    fn new(params: &std::collections::HashMap<String, ferro_trade::optimizer::params::ParamValue>) -> Self {
        let mut inner = HeliosStrategyV3::new(params);
        if let Some(&scanners) = WF_ACTIVE_SCANNERS.get() {
            inner.set_active_scanners(scanners);
        }
        if let Some(&regimes) = WF_ACTIVE_REGIMES.get() {
            inner.set_active_regimes(regimes);
        }
        Self(inner)
    }

    fn update_from_dna(&mut self, dna: &[f64]) {
        self.0.update_from_dna(dna);
    }

    fn update_market_context(&mut self, ctx: &RuntimeMarketContext) {
        self.0.update_market_context(ctx);
    }

    fn init(&mut self, ctx: &mut InitContext) {
        self.0.init(ctx);
    }

    fn next(&mut self, tick: &mut TickContext) {
        self.0.next(tick);
    }

    fn set_telemetry_enabled(&mut self, enabled: bool) {
        self.0.set_telemetry_enabled(enabled);
    }

    fn take_decision_telemetry(&mut self) -> Option<String> {
        self.0.take_decision_telemetry()
    }

    fn get_defense_summary(&self) -> Option<String> {
        self.0.get_defense_summary()
    }

    fn get_gatekeeper_zones_json(&self) -> Option<String> {
        self.0.get_gatekeeper_zones_json()
    }
}

fn parse_scanners_flag(raw: &str) -> ActiveScanners {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed == "all" {
        return ActiveScanners::all();
    }
    if trimmed == "none" {
        return ActiveScanners::all_disabled();
    }
    let mut mask = ActiveScanners::all_disabled();
    for part in trimmed.split(',') {
        match part.trim() {
            "momentum" | "mom" | "momentum_ign" | "momentumignition" => {
                mask = mask.with(ScannerId::MomentumIgnition, true);
            }
            "trend_pb" | "trendpb" | "pb" | "pullback" | "trendpullback" => {
                mask = mask.with(ScannerId::TrendPullback, true);
            }
            "range" | "range_osc" | "rangeosc" | "rangeoscillator" => {
                mask = mask.with(ScannerId::RangeOscillator, true);
            }
            "absorption" | "abs" | "absorptionscout" => {
                mask = mask.with(ScannerId::AbsorptionScout, true);
            }
            "reversal" | "rev" | "climax" | "climaxreversal" => {
                mask = mask.with(ScannerId::ClimaxReversal, true);
            }
            other if !other.is_empty() => {
                warn!("⚠️ [--scanners] Không nhận diện được scanner '{}', bỏ qua.", other);
            }
            _ => {}
        }
    }
    mask
}

fn parse_regimes_flag(raw: &str) -> ActiveRegimes {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed == "all" {
        return ActiveRegimes::all();
    }
    if trimmed == "none" {
        return ActiveRegimes::all_disabled();
    }
    let mut mask = ActiveRegimes::all_disabled();
    for part in trimmed.split(',') {
        match part.trim() {
            "trending" | "trend" => mask = mask.with_trending(true),
            "range" | "range_bound" | "rangebound" => mask = mask.with_range_bound(true),
            other if !other.is_empty() => {
                warn!("⚠️ [--regimes] Không nhận diện được regime '{}', bỏ qua.", other);
            }
            _ => {}
        }
    }
    mask
}

#[derive(Debug, Default)]
struct OosRunStats {
    run_output: ActorRunOutput,
    reopt_count: usize,
    backtest_count: usize,
    reopt_events: Vec<(i64, String)>,
    reopt_dna_history: Vec<(i64, String, Vec<ActiveDnaField>)>,
    final_active_dna: Vec<ActiveDnaField>,
    total_bars_evaluated: usize,
    total_actions_executed: usize,
}

fn parse_bool_flag(raw: &str) -> Option<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn parse_markets_list(raw: &str) -> Result<Vec<MarketKind>, String> {
    let mut markets = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mk = MarketKind::parse_cli_token(trimmed)?;
        if !markets.contains(&mk) {
            markets.push(mk);
        }
    }
    if markets.is_empty() {
        return Err("--market không được rỗng".to_string());
    }
    Ok(markets)
}

fn parse_cli_launch_command_from<I, S>(args_iter: I) -> Result<CliLaunchCommand, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut overrides = SuiteCliOverrides::default();
    if let Ok(raw) = std::env::var("WF_MARKETS") {
        if !raw.trim().is_empty() {
            overrides.only_markets = Some(parse_markets_list(&raw)?);
        }
    }
    if let Ok(raw) = std::env::var("REOPT_INTERVAL_MINS") {
        if let Ok(parsed) = raw.trim().parse::<i64>() {
            if parsed > 0 {
                overrides.reopt_interval_mins = Some(parsed);
            }
        }
    }
    if let Ok(raw) = std::env::var("WALK_FORWARD_MODE") {
        match raw.trim().to_ascii_lowercase().as_str() {
            "parity" | "parity_actor" => overrides.mode = Some(SuiteMode::ParityActor),
            "fast" | "fast_chunked" => overrides.mode = Some(SuiteMode::FastChunked),
            _ => {}
        }
    }
    if let Ok(raw) = std::env::var("ENABLE_DIAG_EVAL") {
        if let Some(val) = parse_bool_flag(&raw) {
            overrides.enable_diag_eval = Some(val);
        }
    }
    if let Ok(raw) = std::env::var("WF_SCANNERS") {
        if !raw.trim().is_empty() {
            overrides.scanners = Some(raw);
        }
    }
    if let Ok(raw) = std::env::var("WF_REGIMES") {
        if !raw.trim().is_empty() {
            overrides.regimes = Some(raw);
        }
    }

    let mut suite_path: Option<PathBuf> = None;
    let mut single_mode = false;
    let mut dry_run = false;
    let mut worker_case_path: Option<PathBuf> = None;
    let mut worker_log_dir: Option<PathBuf> = None;

    let mut args = args_iter.into_iter().map(Into::into);
    while let Some(arg) = args.next() {
        if arg == "--single" {
            single_mode = true;
        } else if arg == "--dry-run" {
            dry_run = true;
        } else if arg == "--parity-mode" {
            overrides.mode = Some(SuiteMode::ParityActor);
        } else if arg == "--fast-mode" {
            overrides.mode = Some(SuiteMode::FastChunked);
        } else if arg == "--mode" {
            if let Some(val) = args.next() {
                match val.trim().to_ascii_lowercase().as_str() {
                    "parity" | "parity_actor" => overrides.mode = Some(SuiteMode::ParityActor),
                    "fast" | "fast_chunked" => overrides.mode = Some(SuiteMode::FastChunked),
                    other => return Err(format!("--mode không hợp lệ: '{}'", other)),
                }
            }
        } else if let Some(val) = arg.strip_prefix("--mode=") {
            match val.trim().to_ascii_lowercase().as_str() {
                "parity" | "parity_actor" => overrides.mode = Some(SuiteMode::ParityActor),
                "fast" | "fast_chunked" => overrides.mode = Some(SuiteMode::FastChunked),
                other => return Err(format!("--mode không hợp lệ: '{}'", other)),
            }
        } else if arg == "--with-diag-eval" {
            overrides.enable_diag_eval = Some(true);
        } else if arg == "--no-diag-eval" {
            overrides.enable_diag_eval = Some(false);
        } else if arg == "--suite" {
            if let Some(val) = args.next() {
                suite_path = Some(PathBuf::from(val));
            }
        } else if let Some(val) = arg.strip_prefix("--suite=") {
            suite_path = Some(PathBuf::from(val));
        } else if arg == "--worker-case" {
            if let Some(val) = args.next() {
                worker_case_path = Some(PathBuf::from(val));
            }
        } else if let Some(val) = arg.strip_prefix("--worker-case=") {
            worker_case_path = Some(PathBuf::from(val));
        } else if arg == "--log-dir" {
            if let Some(val) = args.next() {
                worker_log_dir = Some(PathBuf::from(val));
            }
        } else if let Some(val) = arg.strip_prefix("--log-dir=") {
            worker_log_dir = Some(PathBuf::from(val));
        } else if arg == "--only" {
            if let Some(val) = args.next() {
                overrides.only_symbols = Some(val.split(',').map(|s| s.trim().to_string()).collect());
            }
        } else if let Some(val) = arg.strip_prefix("--only=") {
            overrides.only_symbols = Some(val.split(',').map(|s| s.trim().to_string()).collect());
        } else if arg == "--market" || arg == "--markets" {
            if let Some(val) = args.next() {
                overrides.only_markets = Some(parse_markets_list(&val)?);
            }
        } else if let Some(val) = arg.strip_prefix("--market=").or_else(|| arg.strip_prefix("--markets=")) {
            overrides.only_markets = Some(parse_markets_list(val)?);
        } else if arg == "--scanners" {
            if let Some(val) = args.next() {
                overrides.scanners = Some(val);
            }
        } else if let Some(val) = arg.strip_prefix("--scanners=") {
            overrides.scanners = Some(val.to_string());
        } else if arg == "--regimes" {
            if let Some(val) = args.next() {
                overrides.regimes = Some(val);
            }
        } else if let Some(val) = arg.strip_prefix("--regimes=") {
            overrides.regimes = Some(val.to_string());
        } else if arg == "--reopt-mins" {
            if let Some(val) = args.next() {
                if let Ok(parsed) = val.trim().parse::<i64>() {
                    if parsed > 0 {
                        overrides.reopt_interval_mins = Some(parsed);
                    }
                }
            }
        } else if let Some(val) = arg.strip_prefix("--reopt-mins=") {
            if let Ok(parsed) = val.trim().parse::<i64>() {
                if parsed > 0 {
                    overrides.reopt_interval_mins = Some(parsed);
                }
            }
        }
    }

    if let Some(case_path) = worker_case_path {
        let log_dir = worker_log_dir
            .ok_or_else(|| "Thiếu --log-dir khi chạy với --worker-case!".to_string())?;
        return Ok(CliLaunchCommand::Worker {
            case_config_path: case_path,
            log_dir,
        });
    }

    if single_mode {
        let mut cfg = ResolvedCaseConfig::standalone_default();
        if let Some(first_mkt) = overrides.only_markets.as_ref().and_then(|v| v.first()).copied() {
            cfg.market = first_mkt;
            if first_mkt == MarketKind::ForexCtrader {
                cfg.symbol = "EURUSD".to_string();
                cfg.folder_name = "EURUSD".to_string();
                cfg.initial_cash = 5000.0;
                cfg.commission_rate = 0.000035;
                cfg.fractional_unit = 0.01;
            }
        }
        if let Some(m) = overrides.mode {
            cfg.mode = m;
        }
        if let Some(mins) = overrides.reopt_interval_mins {
            cfg.reopt_interval_mins = mins;
        }
        if let Some(diag) = overrides.enable_diag_eval {
            cfg.enable_diag_eval = diag;
        }
        if let Some(s) = overrides.scanners {
            cfg.scanners = s;
        }
        if let Some(r) = overrides.regimes {
            cfg.regimes = r;
        }
        if let Some(ref only) = overrides.only_symbols {
            if let Some(first_sym) = only.first().filter(|s| !s.is_empty()) {
                cfg.symbol = first_sym.to_ascii_uppercase();
                cfg.folder_name = cfg.symbol.clone();
            }
        }
        return Ok(CliLaunchCommand::Single {
            case_cfg: Box::new(cfg),
        });
    }

    Ok(CliLaunchCommand::Suite {
        suite_path,
        overrides,
        dry_run,
    })
}

fn cleanup_storage_files(storage_dir: &Path, storage_stem: &str) {
    let prospector_db = storage_dir.join(format!("{}_prospector.db", storage_stem));
    let main_db = storage_dir.join(format!("{}.db", storage_stem));
    for path in [&prospector_db, &main_db] {
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
        let path_str = path.to_string_lossy();
        let _ = std::fs::remove_file(format!("{}-shm", path_str));
        let _ = std::fs::remove_file(format!("{}-wal", path_str));
    }
}

fn run_diag_eval_on_slice(
    window_candles: &[Candle],
    current_dna_vec: &[f64],
    shared_engine_config: &EngineConfig,
    shared_market_ctx: RuntimeMarketContext,
    current_ts: i64,
    backtest_count: usize,
    cfg: &ResolvedCaseConfig,
) {
    if window_candles.is_empty() || current_dna_vec.is_empty() {
        return;
    }
    let current_time_str = Utc
        .timestamp_millis_opt(current_ts)
        .unwrap()
        .format("%Y-%m-%d %H:%M")
        .to_string();

    let eval_start_instant = std::time::Instant::now();
    match HeliosBridge::diagnostic_backtest_with_context_for::<IsolatedHeliosStrategy>(
        window_candles,
        current_dna_vec,
        None,
        shared_engine_config,
        Some(shared_market_ctx),
    ) {
        Ok(result) => {
            let eval_duration = eval_start_instant.elapsed();
            info!(
                "📊 [SINGLE BACKTEST EVAL #{:04}] Time: {} | Window: {}D ({} candles) | Return: {:.2}% | Max DD: {:.2}% | Trades: {} | Win Rate: {:.2}% | Duration: {:.2}ms | Paper Trade Active: {}",
                backtest_count,
                current_time_str,
                cfg.train_window_days,
                window_candles.len(),
                result.stats.return_pct,
                result.stats.max_drawdown_pct,
                result.stats.total_trades,
                result.stats.win_rate_pct,
                eval_duration.as_secs_f64() * 1000.0,
                cfg.enable_paper_trade
            );
        }
        Err(e) => {
            error!("❌ Lỗi chạy Single Backtest Eval #{}: {}", backtest_count, e);
        }
    }
}

fn build_warmup_slice_bounds(
    candles: &[Candle],
    chunk_oos_idx: usize,
    eval_window_ms: i64,
    open_position_entry_ts: Option<i64>,
    train_window_bars: usize,
    buffer_padding_bars: usize,
) -> usize {
    let chunk_start_ts = candles[chunk_oos_idx].timestamp;
    let warmup_target_ts = chunk_start_ts - eval_window_ms;
    let mut warmup_start_idx = candles.partition_point(|c| c.timestamp < warmup_target_ts);
    warmup_start_idx = warmup_start_idx.min(chunk_oos_idx.saturating_sub(train_window_bars));
    if let Some(entry_ts) = open_position_entry_ts {
        if entry_ts > 0 {
            let entry_idx = candles.partition_point(|c| c.timestamp < entry_ts);
            warmup_start_idx = warmup_start_idx.min(entry_idx.saturating_sub(buffer_padding_bars));
        }
    }
    warmup_start_idx
}

fn log_active_dna_auto(dna: &[f64], label: &str) {
    if dna.is_empty() {
        info!("🧬 [DNA: {}] Không có Active DNA.", label);
        return;
    }
    match format_active_dna_log_lines::<HeliosConfigV3>(dna) {
        Ok(lines) => {
            info!("🧬 [ACTIVE DNA: {}] ({} genes):", label, dna.len());
            for line in lines {
                info!("   {}", line);
            }
        }
        Err(err) => {
            warn!("⚠️ [ACTIVE DNA: {}] Lỗi giải mã: {}", label, err);
        }
    }
}

async fn resolve_dna_channel_state(
    dna_rx: &tokio::sync::watch::Receiver<DnaChannelState>,
    db_store: &Arc<SqliteStore>,
    symbol: &str,
    strategy_id: &str,
) -> DnaChannelState {
    let mut state = dna_rx.borrow().clone();
    match &mut state {
        DnaChannelState::Active(opt) if opt.dna.is_empty() => {
            if let Ok(Some(best_dna)) = db_store.get_best_dna(symbol, strategy_id).await {
                opt.dna = best_dna.dna;
                opt.fitness = best_dna.fitness;
            }
        }
        DnaChannelState::Pending => {
            if let Ok(Some(best_dna)) = db_store.get_best_dna(symbol, strategy_id).await {
                state = DnaChannelState::Active(best_dna);
            }
        }
        _ => {}
    }
    state
}

fn apply_resolved_dna_state(
    state: DnaChannelState,
    strategy_inst: &mut HeliosStrategyV3,
    current_dna_vec: &mut Vec<f64>,
    is_flat_defense: &mut bool,
    context_label: &str,
) -> Option<Vec<ActiveDnaField>> {
    match state {
        DnaChannelState::Active(opt) => {
            if *is_flat_defense {
                *is_flat_defense = false;
                info!(
                    "✅ [FLAT DEFENSE CLEARED] ({}) Đã nhận Active DNA mới -> Mở khóa giao dịch.",
                    context_label
                );
            }
            if !opt.dna.is_empty() {
                *current_dna_vec = opt.dna;
            }
            if !current_dna_vec.is_empty() {
                strategy_inst.update_from_dna(current_dna_vec);
                log_active_dna_auto(current_dna_vec, context_label);
                return resolve_active_dna_fields::<HeliosConfigV3>(current_dna_vec).ok();
            }
            None
        }
        DnaChannelState::FlatDefense => {
            *is_flat_defense = true;
            if !current_dna_vec.is_empty() {
                strategy_inst.update_from_dna(current_dna_vec);
            }
            warn!(
                "🛡️ [FLAT DEFENSE ACTIVATED] ({}) WFE Gate từ chối toàn bộ Top-K -> Chặn mở lệnh mới (vẫn quản lý vị thế đang mở nếu có).",
                context_label
            );
            None
        }
        DnaChannelState::Pending => {
            if !current_dna_vec.is_empty() {
                *is_flat_defense = false;
                strategy_inst.update_from_dna(current_dna_vec);
            }
            None
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_fast_chunked_oos(
    candles: &[Candle],
    oos_start_global: usize,
    train_end_ts: i64,
    cfg: &ResolvedCaseConfig,
    active_scanners: ActiveScanners,
    active_regimes: ActiveRegimes,
    eval_window_ms: i64,
    db_store: Arc<SqliteStore>,
    config_path: &str,
    prospector_db: &str,
    dna_tx: tokio::sync::watch::Sender<DnaChannelState>,
    dna_rx: tokio::sync::watch::Receiver<DnaChannelState>,
    shared_market_ctx: RuntimeMarketContext,
    shared_engine_config: &EngineConfig,
    asset_spec: AssetSpec,
    mut current_dna_vec: Vec<f64>,
) -> Result<OosRunStats, Box<dyn std::error::Error>> {
    info!("--------------------------------------------------------------------------------");
    info!("⚡ [FAST CHUNKED OOS] Khởi tạo HeliosStrategyV3 & PaperExecutionEngine trực tiếp...");

    let mut strategy_inst = HeliosStrategyV3::new(&std::collections::HashMap::new());
    strategy_inst.debug_mode = true;
    strategy_inst.set_telemetry_enabled(true);
    strategy_inst.set_active_scanners(active_scanners);
    strategy_inst.set_active_regimes(active_regimes);
    strategy_inst.update_market_context(&shared_market_ctx);

    let mut stats = OosRunStats::default();
    let mut is_flat_defense = false;
    let initial_state =
        resolve_dna_channel_state(&dna_rx, &db_store, &cfg.symbol, &cfg.strategy_id).await;
    if let Some(fields) = apply_resolved_dna_state(
        initial_state,
        &mut strategy_inst,
        &mut current_dna_vec,
        &mut is_flat_defense,
        "Initial Opt",
    ) {
        stats
            .reopt_dna_history
            .push((train_end_ts, "Initial Opt".to_string(), fields));
    }

    let core = ExecutionCore::new(
        cfg.symbol.clone(),
        asset_spec,
        cfg.initial_cash,
        cfg.leverage,
    );
    let mut paper_engine =
        PaperExecutionEngine::new(core, cfg.initial_cash, cfg.commission_rate, None);

    let reopt_span_ms = cfg.reopt_interval_mins * 60 * 1000;
    let backtest_span_ms = cfg.backtest_interval_mins * 60 * 1000;
    let train_window_bars = cfg.train_window_bars();
    let validation_span_bars = cfg.validation_span_bars();

    let mut pending_dna_state: Option<(String, DnaChannelState)> = None;
    let mut chunk_oos_idx = oos_start_global;
    let mut last_reopt_ts = train_end_ts;
    let mut last_backtest_ts = train_end_ts;

    while chunk_oos_idx < candles.len() {
        let reopt_rel = candles[chunk_oos_idx..]
            .iter()
            .position(|c| c.timestamp - last_reopt_ts >= reopt_span_ms);
        let (chunk_end_exclusive, reopt_trigger_ts) = match reopt_rel {
            Some(rel_idx) => {
                let abs_idx = chunk_oos_idx + rel_idx;
                (abs_idx + 1, Some(candles[abs_idx].timestamp))
            }
            None => (candles.len(), None),
        };

        let mut inner_oos_idx = chunk_oos_idx;
        while inner_oos_idx < chunk_end_exclusive {
            if paper_engine.get_position().is_none() {
                if let Some((pending_label, pending_state)) = pending_dna_state.take() {
                    let unlock_ts = candles[inner_oos_idx].timestamp;
                    if let Some(fields) = apply_resolved_dna_state(
                        pending_state,
                        &mut strategy_inst,
                        &mut current_dna_vec,
                        &mut is_flat_defense,
                        &format!("Pending Unlocked ({})", pending_label),
                    ) {
                        stats.reopt_dna_history.push((
                            unlock_ts,
                            format!("{} (Activated)", pending_label),
                            fields,
                        ));
                    }
                }
            }

            let open_pos_entry_ts = paper_engine.get_position().map(|p| p.entry_timestamp);
            let warmup_start_idx = build_warmup_slice_bounds(
                candles,
                inner_oos_idx,
                eval_window_ms,
                open_pos_entry_ts,
                train_window_bars,
                cfg.buffer_padding_bars,
            );
            let window_slice = &candles[warmup_start_idx..chunk_end_exclusive];
            let oos_start_idx = inner_oos_idx - warmup_start_idx;

            let has_valid_dna = !current_dna_vec.is_empty();
            if is_flat_defense && !has_valid_dna && paper_engine.get_position().is_none() {
                // Chưa từng có DNA được WFE Gate duyệt: bỏ qua không vẽ thông tin Gatekeeper giả
                if let Some(last_c) = window_slice.last() {
                    if last_c.close.is_finite() && last_c.close > 0.0 {
                        paper_engine.last_close = last_c.close;
                    }
                }
                break;
            }

            let stop_on_flat_transition =
                pending_dna_state.is_some() && open_pos_entry_ts.is_some();
            let report = HeliosBridge::evaluate_oos_chunk_with_policy_until_flat(
                &cfg.symbol,
                window_slice,
                oos_start_idx,
                &mut strategy_inst,
                &mut paper_engine,
                is_flat_defense,
                stop_on_flat_transition,
            )
            .await
            .map_err(|e| format!("HeliosBridge::evaluate_oos_chunk_with_policy_until_flat error: {}", e))?;
            stats.total_bars_evaluated += report.bars_evaluated;
            stats.total_actions_executed += report.actions_executed;

            if report.bars_evaluated == 0 {
                break;
            }
            inner_oos_idx += report.bars_evaluated;
        }

        if cfg.enable_diag_eval {
            for idx in chunk_oos_idx..chunk_end_exclusive {
                let ts = candles[idx].timestamp;
                if ts - last_backtest_ts >= backtest_span_ms {
                    stats.backtest_count += 1;
                    last_backtest_ts = ts;
                    let diag_start = candles.partition_point(|c| c.timestamp < ts - eval_window_ms);
                    run_diag_eval_on_slice(
                        &candles[diag_start..=idx],
                        &current_dna_vec,
                        shared_engine_config,
                        shared_market_ctx,
                        ts,
                        stats.backtest_count,
                        cfg,
                    );
                }
            }
        }

        if let Some(trigger_ts) = reopt_trigger_ts {
            stats.reopt_count += 1;
            last_reopt_ts = trigger_ts;

            let opt_start_ts = trigger_ts - eval_window_ms;
            let opt_start_str = Utc
                .timestamp_millis_opt(opt_start_ts)
                .unwrap()
                .format("%Y-%m-%d %H:%M")
                .to_string();
            let opt_end_str = Utc
                .timestamp_millis_opt(trigger_ts)
                .unwrap()
                .format("%Y-%m-%d %H:%M")
                .to_string();

            info!(
                "🧬 [RE-OPTIMIZE TRIGGERED #{:04}] Cửa sổ tối ưu GA: [{} -> {}]",
                stats.reopt_count, opt_start_str, opt_end_str
            );
            stats
                .reopt_events
                .push((trigger_ts, format!("Re-Opt #{:04}", stats.reopt_count)));

            let trigger_price = candles[chunk_end_exclusive - 1].close;
            paper_engine
                .paper_trader
                .log_cumulative_report(trigger_price, &format!("Re-Opt #{} @ {}", stats.reopt_count, opt_end_str));

            let rank1_seed_dna = if !current_dna_vec.is_empty() {
                info!(
                    "🌱 [SMART SEEDING 0.5%] Đã chọn Rank 1 Champion DNA ({} chiều) làm hạt giống tinh nhuệ duy nhất.",
                    current_dna_vec.len()
                );
                Some(current_dna_vec.clone())
            } else {
                None
            };

            if let Err(e) = ProspectorRunner::run_optimization_cycle_range_for_strategy_with_cash::<IsolatedHeliosStrategy>(
                &cfg.symbol,
                &cfg.strategy_id,
                db_store.clone(),
                config_path,
                prospector_db,
                Some(dna_tx.clone()),
                opt_start_ts,
                trigger_ts,
                rank1_seed_dna,
                Some(validation_span_bars),
                Some(shared_market_ctx),
                Some(cfg.initial_cash),
            )
            .await
            {
                warn!("⚠️ Lỗi Re-Optimize lần {}: {}", stats.reopt_count, e);
            } else {
                let reopt_label = format!("Re-Opt #{:04}", stats.reopt_count);
                let resolved_state =
                    resolve_dna_channel_state(&dna_rx, &db_store, &cfg.symbol, &cfg.strategy_id)
                        .await;
                if let Some(pos) = paper_engine.get_position() {
                    let side_str = if pos.position_amt > 0.0 { "LONG" } else { "SHORT" };
                    match resolved_state {
                        DnaChannelState::FlatDefense => {
                            is_flat_defense = true;
                            pending_dna_state = None;
                            warn!(
                                "🛡️ [FLAT DEFENSE ACTIVATED] ({}) WFE Gate từ chối Top-K khi đang mở {} @ {:.2} -> Chặn mở lệnh mới nhưng vẫn giữ DNA cũ quản lý vị thế.",
                                reopt_label, side_str, pos.entry_price
                            );
                        }
                        DnaChannelState::Active(opt) => {
                            if is_flat_defense {
                                is_flat_defense = false;
                            }
                            let fitness = opt.fitness;
                            warn!(
                                "🔒 [LOCK DNA ON ACTIVE TRADE] (FastChunked) Đang giữ {} @ {:.2} -> Giữ DNA cũ quản lý Trailing SL, hoãn nạp DNA {} (Fitness: {:.2}%) tới khi đóng lệnh.",
                                side_str, pos.entry_price, reopt_label, fitness
                            );
                            pending_dna_state = Some((reopt_label, DnaChannelState::Active(opt)));
                        }
                        DnaChannelState::Pending => {}
                    }
                } else if let Some(fields) = apply_resolved_dna_state(
                    resolved_state,
                    &mut strategy_inst,
                    &mut current_dna_vec,
                    &mut is_flat_defense,
                    &reopt_label,
                ) {
                    stats.reopt_dna_history.push((trigger_ts, reopt_label, fields));
                }
            }
        }

        chunk_oos_idx = chunk_end_exclusive;
    }

    if paper_engine.get_position().is_none() {
        if let Some((pending_label, pending_state)) = pending_dna_state.take() {
            if let Some(fields) = apply_resolved_dna_state(
                pending_state,
                &mut strategy_inst,
                &mut current_dna_vec,
                &mut is_flat_defense,
                &format!("Final Unlock ({})", pending_label),
            ) {
                let final_ts = candles.last().map(|c| c.timestamp).unwrap_or(0);
                stats.reopt_dna_history.push((
                    final_ts,
                    format!("{} (Activated)", pending_label),
                    fields,
                ));
            }
        }
    }

    let last_price = candles.last().map(|c| c.close).unwrap_or(0.0);
    paper_engine
        .paper_trader
        .log_cumulative_report(last_price, "FINAL RUN SUMMARY");
    paper_engine.paper_trader.log_all_trades(last_price);
    paper_engine.paper_trader.log_final_summary(last_price);
    if let Some(summary) = strategy_inst.get_defense_summary() {
        info!(target: "quant_telemetry", "\n{}", summary);
    }
    if let Some(ref ledger) = strategy_inst.defense_ledger {
        info!(target: "quant_telemetry", "{}", ledger.format_regime_distribution());
    }
    if !current_dna_vec.is_empty() {
        log_active_dna_auto(&current_dna_vec, "FINAL ACTIVE");
        if let Ok(fields) = resolve_active_dna_fields::<HeliosConfigV3>(&current_dna_vec) {
            stats.final_active_dna = fields;
        }
    } else {
        info!("🧬 [CHAMPION DNA] Không có DNA nào vượt WFE Gate trong suốt phiên chạy.");
    }

    stats.run_output = ActorRunOutput {
        closed_trades: paper_engine.paper_trader.closed_trades,
        gatekeeper_zones_json: strategy_inst.get_gatekeeper_zones_json(),
        sl_trajectory: paper_engine.paper_trader.sl_trajectory,
    };
    Ok(stats)
}

#[allow(clippy::too_many_arguments)]
async fn run_parity_actor_oos(
    candles: &[Candle],
    oos_start_global: usize,
    train_end_ts: i64,
    cfg: &ResolvedCaseConfig,
    active_scanners: ActiveScanners,
    active_regimes: ActiveRegimes,
    eval_window_ms: i64,
    db_store: Arc<SqliteStore>,
    config_path: &str,
    prospector_db: &str,
    dna_tx: tokio::sync::watch::Sender<DnaChannelState>,
    dna_rx: tokio::sync::watch::Receiver<DnaChannelState>,
    shared_market_ctx: RuntimeMarketContext,
    shared_engine_config: &EngineConfig,
    asset_spec: AssetSpec,
    mut current_dna_vec: Vec<f64>,
) -> Result<OosRunStats, Box<dyn std::error::Error>> {
    let (sync_tx, actor_handle) = if cfg.enable_paper_trade {
        info!("--------------------------------------------------------------------------------");
        info!("🚀 [PARITY ACTOR SETUP] Khởi tạo AssetActor ở chế độ ExecutionMode::Paper...");

        let (event_bus, _trade_rx, emergency_rx, mut status_rx) = EventBus::new();
        let data_tx = event_bus.data_tx.clone();
        let status_tx = event_bus.status_tx.clone();
        let account_tx = event_bus.account_tx.clone();
        let account_rx = event_bus.account_tx.subscribe();

        tokio::spawn(async move {
            while let Some(update) = status_rx.recv().await {
                info!(
                    "📢 [UI_STATUS] [{}] {:?} -> {}",
                    update.symbol, update.state, update.message
                );
            }
        });

        let mut strategy_inst = HeliosStrategyV3::new(&std::collections::HashMap::new());
        strategy_inst.debug_mode = true;
        strategy_inst.set_active_scanners(active_scanners);
        strategy_inst.set_active_regimes(active_regimes);
        strategy_inst.update_market_context(&shared_market_ctx);
        let strategy = Box::new(strategy_inst);

        let engine_config = shared_engine_config.clone();

        let paper_engine = ExecutionEngineFactory::create_paper(
            &cfg.symbol,
            cfg.initial_cash,
            cfg.leverage,
            cfg.commission_rate,
            asset_spec,
            Some(account_tx),
        );

        let (tx, rx) = tokio::sync::mpsc::channel::<(Candle, bool)>(cfg.channel_capacity);

        let actor = AssetActor::new(
            cfg.symbol.clone(),
            cfg.strategy_id.clone(),
            db_store.clone(),
            db_store.clone(),
            dna_rx,
            data_tx,
            emergency_rx,
            status_tx,
            account_rx,
            paper_engine,
            engine_config,
        )
        .with_strategy(strategy)
        .with_sync_until(train_end_ts)
        .with_sync_data_rx(rx);

        let handle = tokio::spawn(async move { actor.run().await });
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        (Some(tx), Some(handle))
    } else {
        (None, None)
    };

    let reopt_span_ms = cfg.reopt_interval_mins * 60 * 1000;
    let backtest_span_ms = cfg.backtest_interval_mins * 60 * 1000;
    let validation_span_bars = cfg.validation_span_bars();

    let mut stats = OosRunStats::default();
    if !current_dna_vec.is_empty() {
        log_active_dna_auto(&current_dna_vec, "Initial Opt (ParityActor)");
        if let Ok(fields) = resolve_active_dna_fields::<HeliosConfigV3>(&current_dna_vec) {
            stats
                .reopt_dna_history
                .push((train_end_ts, "Initial Opt".to_string(), fields));
        }
    }
    let mut last_reopt_ts = train_end_ts;
    let mut last_backtest_ts = train_end_ts;

    for idx in oos_start_global..candles.len() {
        let candle = &candles[idx];
        let current_ts = candle.timestamp;

        if let Some(ref tx) = sync_tx {
            let _ = tx.send((candle.clone(), true)).await;
        }
        stats.total_bars_evaluated += 1;

        if cfg.enable_diag_eval && current_ts - last_backtest_ts >= backtest_span_ms {
            stats.backtest_count += 1;
            last_backtest_ts = current_ts;
            let eval_start_ts = current_ts - eval_window_ms;
            let diag_start = candles.partition_point(|c| c.timestamp < eval_start_ts);
            run_diag_eval_on_slice(
                &candles[diag_start..=idx],
                &current_dna_vec,
                shared_engine_config,
                shared_market_ctx,
                current_ts,
                stats.backtest_count,
                cfg,
            );
        }

        if current_ts - last_reopt_ts >= reopt_span_ms {
            stats.reopt_count += 1;
            last_reopt_ts = current_ts;

            let opt_start_ts = current_ts - eval_window_ms;
            let opt_start_str = Utc
                .timestamp_millis_opt(opt_start_ts)
                .unwrap()
                .format("%Y-%m-%d %H:%M")
                .to_string();
            let opt_end_str = Utc
                .timestamp_millis_opt(current_ts)
                .unwrap()
                .format("%Y-%m-%d %H:%M")
                .to_string();

            info!(
                "🧬 [RE-OPTIMIZE TRIGGERED #{:04}] Cửa sổ tối ưu GA: [{} -> {}]",
                stats.reopt_count, opt_start_str, opt_end_str
            );
            stats
                .reopt_events
                .push((current_ts, format!("Re-Opt #{:04}", stats.reopt_count)));

            let rank1_seed_dna = if !current_dna_vec.is_empty() {
                info!(
                    "🌱 [SMART SEEDING 0.5%] Đã chọn Rank 1 Champion DNA ({} chiều) làm hạt giống tinh nhuệ duy nhất.",
                    current_dna_vec.len()
                );
                Some(current_dna_vec.clone())
            } else {
                None
            };

            if let Err(e) = ProspectorRunner::run_optimization_cycle_range_for_strategy_with_cash::<IsolatedHeliosStrategy>(
                &cfg.symbol,
                &cfg.strategy_id,
                db_store.clone(),
                config_path,
                prospector_db,
                Some(dna_tx.clone()),
                opt_start_ts,
                current_ts,
                rank1_seed_dna,
                Some(validation_span_bars),
                Some(shared_market_ctx),
                Some(cfg.initial_cash),
            )
            .await
            {
                warn!("⚠️ Lỗi Re-Optimize lần {}: {}", stats.reopt_count, e);
            } else if let Ok(Some(best_dna)) =
                db_store.get_best_dna(&cfg.symbol, &cfg.strategy_id).await
            {
                current_dna_vec = best_dna.dna;
                let reopt_label = format!("Re-Opt #{:04}", stats.reopt_count);
                log_active_dna_auto(&current_dna_vec, &reopt_label);
                if let Ok(fields) = resolve_active_dna_fields::<HeliosConfigV3>(&current_dna_vec) {
                    stats.reopt_dna_history.push((current_ts, reopt_label, fields));
                }
            }
        }
    }

    drop(sync_tx);
    stats.run_output = if let Some(handle) = actor_handle {
        handle.await.unwrap_or_default()
    } else {
        ActorRunOutput::default()
    };
    if !current_dna_vec.is_empty() {
        if let Ok(fields) = resolve_active_dna_fields::<HeliosConfigV3>(&current_dna_vec) {
            stats.final_active_dna = fields;
        }
    }

    Ok(stats)
}

async fn run_single_case(
    cfg: &ResolvedCaseConfig,
    explicit_log_dir: Option<&Path>,
) -> Result<CaseSummaryReport, Box<dyn std::error::Error>> {
    cfg.validate_invariants()
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;

    let active_scanners = parse_scanners_flag(&cfg.scanners);
    let active_regimes = parse_regimes_flag(&cfg.regimes);
    let _ = WF_ACTIVE_SCANNERS.set(active_scanners);
    let _ = WF_ACTIVE_REGIMES.set(active_regimes);

    // 1. Khởi tạo Log hệ thống (ưu tiên log_dir do Orchestrator chỉ định)
    let guard = if let Some(dir) = explicit_log_dir {
        common::init_logging_at_dir(dir, &["walk_forward_smart_seed"])?
    } else {
        common::init_logging(&cfg.strategy_id)?
    };

    let started_at = std::time::Instant::now();
    let examples_root = resolve_examples_root();
    let storage_dir = examples_root.join("storage");
    let train_window_bars = cfg.train_window_bars();
    let validation_span_bars = cfg.validation_span_bars();

    info!("================================================================================");
    info!("🧪 BẮT ĐẦU ĐÁNH GIÁ CHIẾN LƯỢC TỊNH TIẾN CÓ SMART SEEDING 0.5%");
    info!(
        "   Market: {} | Symbol: {} | Folder: {} | Strategy: {}",
        cfg.market.folder_slug(),
        cfg.symbol,
        cfg.folder_name,
        cfg.strategy_id
    );
    if let Some(ref notes) = cfg.notes {
        info!("   Notes: {}", notes);
    }
    info!(
        "   Mode: {} | Diag Eval (FEATURE B): {}",
        cfg.mode.as_str(),
        cfg.enable_diag_eval
    );
    info!(
        "   🔌 Isolation: ActiveScanners={:?} | ActiveRegimes={:?}",
        active_scanners, active_regimes
    );
    info!(
        "   Total Fetch: {} days | Train Window: {} days | WFE OOS: {} days ({} bars)",
        cfg.total_fetch_days, cfg.train_window_days, cfg.validation_span_days, validation_span_bars
    );
    info!("   📌 [N MINS] Tần suất Re-Optimize GA:       {} phút", cfg.reopt_interval_mins);
    info!(
        "   📌 [M MINS] Tần suất Single Backtest Eval:  {} phút (Active: {})",
        cfg.backtest_interval_mins, cfg.enable_diag_eval
    );
    info!(
        "   💰 [ACCOUNT] Initial Cash: ${:.2} | Leverage: {:.0}x | Comm: {:.6}",
        cfg.initial_cash, cfg.leverage, cfg.commission_rate
    );
    info!(
        "   🧠 [MEMORY] Max Live Candles: {} (Đảm bảo 50+ nến MTF 4h)",
        train_window_bars
    );
    info!("   🌱 [SMART SEEDING]: Chiếm 0.5% quần thể (chỉ 1 Champion Rank 1), 99.5% cá thể mới");
    info!("================================================================================");

    // 0. Dọn dẹp sạch sẽ storage cũ theo storage_stem cô lập của case
    cleanup_storage_files(&storage_dir, &cfg.storage_stem);

    // 2. Khởi tạo Database SQLite cô lập & Weight Monitor
    let db_file_path = storage_dir.join(format!("{}.db", cfg.storage_stem));
    let (db_store, monitor) = common::setup_sqlite_and_monitor_at(&db_file_path, cfg.weight_limit)?;

    // 3. Nạp dữ liệu lịch sử N ngày & AssetSpec theo từng Market (Binance Crypto Futures vs Spotware cTrader Forex)
    let asset_spec = match cfg.market {
        MarketKind::CryptoFutures => {
            info!(
                "📥 [Data Ingestion] Đang đồng bộ dữ liệu {} ngày cho {} từ Binance...",
                cfg.total_fetch_days, cfg.symbol
            );
            let syncer = InitialSync::new(db_store.clone(), monitor);
            let _ = syncer.ensure_history(&cfg.symbol, cfg.total_fetch_days).await;
            let _ = syncer.fill_gap(&cfg.symbol, cfg.total_fetch_days).await;
            syncer.fetch_asset_spec(&cfg.symbol).await.map_err(|e| {
                error!("❌ [FAIL-CLOSED] Không thể tải AssetSpec cho {} từ Binance: {}", cfg.symbol, e);
                e
            })?
        }
        MarketKind::ForexCtrader => {
            info!(
                "📥 [Data Ingestion] Đang đồng bộ dữ liệu {} ngày cho {} từ cTrader Open API...",
                cfg.total_fetch_days, cfg.symbol
            );
            let ctrader_cfg = ctrader_client::CtraderConfig::from_env().map_err(|e| {
                error!("❌ [FAIL-CLOSED] Thiếu cấu hình cTrader: {}", e);
                std::io::Error::new(std::io::ErrorKind::InvalidInput, e)
            })?;
            let mut fx_client = ctrader_client::CtraderHistoricalClient::connect_and_auth(ctrader_cfg)
                .await
                .map_err(|e| {
                    error!("❌ [FAIL-CLOSED] Lỗi kết nối/xác thực cTrader: {}", e);
                    std::io::Error::other(e)
                })?;
            fx_client
                .sync_forex_case(
                    db_store.as_ref(),
                    &cfg.symbol,
                    cfg.total_fetch_days,
                    cfg.commission_rate,
                )
                .await
                .map_err(|e| {
                    error!("❌ [FAIL-CLOSED] Lỗi tải lịch sử/AssetSpec Forex cho {}: {}", cfg.symbol, e);
                    std::io::Error::other(e)
                })?
        }
        MarketKind::Stock => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                format!("Market '{}' chưa được hỗ trợ trong walk_forward_smart_seed", cfg.market.folder_slug()),
            )
            .into());
        }
    };

    // 4. Lấy toàn bộ dải nến lịch sử vào RAM 1 lần duy nhất
    let candles = db_store.get_candles_by_range(&cfg.symbol, 0, i64::MAX).await?;
    if candles.is_empty() {
        let msg = format!("Không tìm thấy dữ liệu nến cho {} trong Database!", cfg.symbol);
        error!("❌ {}", msg);
        cleanup_storage_files(&storage_dir, &cfg.storage_stem);
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, msg).into());
    }

    let min_ts = candles.first().unwrap().timestamp;
    let max_ts = candles.last().unwrap().timestamp;
    let start_date_str = Utc
        .timestamp_millis_opt(min_ts)
        .unwrap()
        .format("%Y-%m-%d %H:%M UTC")
        .to_string();
    let end_date_str = Utc
        .timestamp_millis_opt(max_ts)
        .unwrap()
        .format("%Y-%m-%d %H:%M UTC")
        .to_string();
    info!("📊 [Data Summary] Tổng số nến: {} | Từ {} -> Đến {}", candles.len(), start_date_str, end_date_str);

    // 5. DỰNG 1 RUNTIME CONTEXT DUY NHẤT TỪ ASSETSPEC (Fail-Closed)
    let ref_price = candles.last().map(|c| c.close).unwrap_or(0.0);
    let dynamic_min_order_usd =
        asset_spec.min_effective_order_usd(ref_price, cfg.leverage, Some(cfg.commission_rate));
    let dynamic_mmr = asset_spec.resolve_mmr_for_notional(cfg.initial_cash * cfg.leverage);
    let exchange_min_sl_pct = if ref_price > 0.0 && asset_spec.tick_size > 0.0 {
        Some(((2.0 * asset_spec.tick_size) / ref_price).min(0.19))
    } else {
        None
    };

    let shared_market_ctx = RuntimeMarketContext {
        leverage: Some(cfg.leverage),
        max_margin_pct: Some(cfg.max_capital_fraction),
        risk_per_trade_pct: Some(cfg.risk_per_trade_pct),
        min_order_usd: Some(dynamic_min_order_usd),
        taker_fee_rate: Some(cfg.commission_rate),
        slippage_allowance_pct: None,
        maintenance_margin_rate: Some(dynamic_mmr),
        live_spread_pct: None,
        exchange_min_sl_pct,
    };

    let mut shared_engine_config = EngineConfig::for_days(cfg.train_window_days as u64);
    shared_engine_config.initial_cash = cfg.initial_cash;
    shared_engine_config.commission_rate = cfg.commission_rate;
    shared_engine_config.trading_leverage = cfg.leverage;
    shared_engine_config.fractional_unit = Some(cfg.fractional_unit);
    shared_engine_config.buffer_padding_bars = cfg.buffer_padding_bars;
    #[allow(deprecated)]
    {
        shared_engine_config.opt_num_threads = 4;
    }

    info!(
        "⚙️ [UNIFIED RUNTIME CONTEXT] Leverage: {:.0}x | MaxCap: {:.0}% | Risk: {:.2}% | MinOrder: ${:.2} | MMR: {:.4} | Fee: {:.4}%",
        cfg.leverage,
        cfg.max_capital_fraction * 100.0,
        cfg.risk_per_trade_pct * 100.0,
        dynamic_min_order_usd,
        dynamic_mmr,
        cfg.commission_rate * 100.0
    );

    let train_start_ts = min_ts;
    let train_end_ts = min_ts + (cfg.train_window_days * 24 * 60 * 60 * 1000);

    info!("--------------------------------------------------------------------------------");
    info!("🧬 [INITIAL OPTIMIZE] Chạy GA Optimizer huấn luyện ban đầu trên {} ngày...", cfg.train_window_days);

    let prospector_db_path = storage_dir.join(format!("{}_prospector.db", cfg.storage_stem));
    if prospector_db_path.exists() {
        let _ = std::fs::remove_file(&prospector_db_path);
    }
    let prospector_db = prospector_db_path.to_string_lossy().into_owned();

    let config_path = common::resolve_strategy_config_path("helios");
    let (dna_tx, dna_rx) = tokio::sync::watch::channel(DnaChannelState::Pending);

    ProspectorRunner::run_optimization_cycle_range_for_strategy_with_cash::<IsolatedHeliosStrategy>(
        &cfg.symbol,
        &cfg.strategy_id,
        db_store.clone(),
        &config_path,
        &prospector_db,
        Some(dna_tx.clone()),
        train_start_ts,
        train_end_ts,
        None,
        Some(validation_span_bars),
        Some(shared_market_ctx),
        Some(cfg.initial_cash),
    )
    .await?;

    let initial_champ = db_store.get_best_dna(&cfg.symbol, &cfg.strategy_id).await?;
    let current_dna_vec = if let Some(ref champ) = initial_champ {
        let max_dd = champ.stats.get("max_drawdown").cloned().unwrap_or(0.0);
        info!("🏆 [INITIAL CHAMPION] In-Sample Return: {:.2}% | Max DD: {:.2}%", champ.fitness, max_dd);
        champ.dna.clone()
    } else {
        Vec::new()
    };

    // 6. GIAI ĐOẠN OUT-OF-SAMPLE WITH PERIODIC RE-OPT & SMART SEEDING (0.5%)
    let oos_start_global = candles.partition_point(|c| c.timestamp < train_end_ts);
    let oos_candles = &candles[oos_start_global..];
    let eval_window_ms = cfg.train_window_days * 24 * 60 * 60 * 1000;

    let oos_stats = if cfg.enable_paper_trade && cfg.mode == SuiteMode::FastChunked {
        run_fast_chunked_oos(
            &candles,
            oos_start_global,
            train_end_ts,
            cfg,
            active_scanners,
            active_regimes,
            eval_window_ms,
            db_store.clone(),
            &config_path,
            &prospector_db,
            dna_tx,
            dna_rx,
            shared_market_ctx,
            &shared_engine_config,
            asset_spec,
            current_dna_vec,
        )
        .await?
    } else {
        run_parity_actor_oos(
            &candles,
            oos_start_global,
            train_end_ts,
            cfg,
            active_scanners,
            active_regimes,
            eval_window_ms,
            db_store.clone(),
            &config_path,
            &prospector_db,
            dna_tx,
            dna_rx,
            shared_market_ctx,
            &shared_engine_config,
            asset_spec,
            current_dna_vec,
        )
        .await?
    };

    info!("================================================================================");
    info!("✅ KẾT THÚC BÀI ĐÁNH GIÁ WALK-FORWARD EVALUATOR VỚI SMART SEEDING ({})!", cfg.symbol);
    info!("   Chế độ chạy: {}", cfg.mode.as_str());
    info!("   Tổng số nến OOS đã đánh giá: {}", oos_stats.total_bars_evaluated);
    info!("   Tổng số Action thực thi: {}", oos_stats.total_actions_executed);
    info!("   Tổng số lần chạy Re-Optimize ({} mins): {}", cfg.reopt_interval_mins, oos_stats.reopt_count);
    info!("   Tổng số lần chạy Single Backtest Eval ({} mins): {}", cfg.backtest_interval_mins, oos_stats.backtest_count);
    info!("================================================================================");

    // 7. TẠO BÁO CÁO TRỰC QUAN OOS VISUAL REPORT (HTML CANVAS 60FPS)
    info!("🎨 [VISUAL REPORT] Đang khởi tạo báo cáo tương tác OOS HTML tại {}...", guard.log_dir);
    let visual_telemetry = VisualReportTelemetry {
        sl_trajectory: &oos_stats.run_output.sl_trajectory,
        active_dna_fields: &oos_stats.final_active_dna,
        reopt_dna_history: &oos_stats.reopt_dna_history,
    };
    match VisualReportGenerator::generate_with_telemetry(
        &cfg.symbol,
        oos_candles,
        &oos_stats.run_output.closed_trades,
        &oos_stats.reopt_events,
        oos_stats.run_output.gatekeeper_zones_json.as_deref(),
        cfg.initial_cash,
        &guard.log_dir,
        &visual_telemetry,
    ) {
        Ok(html_path) => {
            info!("🌟 [VISUAL REPORT] Xuất báo cáo HTML thành công: {}", html_path);
        }
        Err(e) => {
            error!("❌ [VISUAL REPORT] Lỗi khi tạo báo cáo HTML: {}", e);
        }
    }

    let summary_report = build_case_summary_report(
        cfg,
        &oos_stats.run_output.closed_trades,
        oos_stats.total_bars_evaluated,
        oos_stats.reopt_count,
        started_at.elapsed().as_secs_f64(),
    );
    let summary_path = Path::new(&guard.log_dir).join("summary.json");
    if let Ok(json_text) = serde_json::to_string_pretty(&summary_report) {
        let _ = std::fs::write(&summary_path, json_text);
    }

    // Dọn dẹp sạch sẽ các file database SQLite cô lập của case sau khi hoàn tất
    info!("🧹 [STORAGE CLEANUP] Đang dọn dẹp các database ({}) trong {:?}...", cfg.storage_stem, storage_dir);
    cleanup_storage_files(&storage_dir, &cfg.storage_stem);
    info!("✅ [STORAGE CLEANUP] Đã dọn dẹp sạch sẽ database storage.");

    Ok(summary_report)
}

async fn run_suite_orchestrator(
    suite_path_opt: Option<PathBuf>,
    overrides: &SuiteCliOverrides,
    dry_run: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let resolved_suite_path = match suite_path_opt {
        Some(p) => {
            if p.exists() {
                p
            } else {
                resolve_example_path(&p.to_string_lossy())
            }
        }
        None => resolve_example_path(DEFAULT_SUITE_REL_PATH),
    };

    if !resolved_suite_path.exists() {
        return Err(format!(
            "Không tìm thấy file cấu hình Suite JSON tại {:?}!",
            resolved_suite_path
        )
        .into());
    }

    let raw_json = std::fs::read_to_string(&resolved_suite_path)?;
    let suite_cfg: SuiteConfigFile = serde_json::from_str(&raw_json).map_err(|e| {
        format!(
            "Lỗi parse Suite JSON {:?}: {}",
            resolved_suite_path, e
        )
    })?;

    let timestamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let suite_run_id = format!("run_walk_forward_smart_seed_{}", timestamp);
    let resolved_cases = resolve_enabled_cases(&suite_cfg, &suite_run_id, overrides)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;

    let examples_root = resolve_examples_root();
    let suite_dir = examples_root.join("logs").join(&suite_run_id);

    println!("================================================================================");
    println!("🚀 [WALK-FORWARD SUITE ORCHESTRATOR (L2 SUB-PROCESS ISOLATION)]");
    println!("   Suite File : {}", resolved_suite_path.display());
    println!("   Suite Name : {}", suite_cfg.suite_name);
    println!("   Enabled    : {} case(s)", resolved_cases.len());
    println!("   Output Dir : {}", suite_dir.display());
    println!("--------------------------------------------------------------------------------");
    for c in &resolved_cases {
        println!(
            "   [{}/{}] {}/{} -> {} | Fetch: {}D | Train: {}D | Mode: {} | Lev: {:.0}x | Scanners: {}",
            c.case_index,
            resolved_cases.len(),
            c.market.folder_slug(),
            c.symbol,
            c.folder_name,
            c.total_fetch_days,
            c.train_window_days,
            c.mode.as_str(),
            c.leverage,
            c.scanners
        );
    }
    println!("================================================================================");

    if dry_run {
        println!("🧪 [--dry-run] Dừng tại bước kiểm tra cấu hình, không spawn sub-process.");
        return Ok(());
    }

    std::fs::create_dir_all(&suite_dir)?;
    let snapshot_path = suite_dir.join("suite_config_snapshot.json");
    let _ = std::fs::write(&snapshot_path, &raw_json);

    let tmp_dir = examples_root
        .join("storage")
        .join(format!("suite_tmp_{}", timestamp));
    std::fs::create_dir_all(&tmp_dir)?;

    let current_exe = std::env::current_exe()?;
    let total = resolved_cases.len();
    let mut reports: Vec<CaseSummaryReport> = Vec::with_capacity(total);

    for (pos, case_cfg) in resolved_cases.iter().enumerate() {
        let case_log_dir = suite_dir
            .join(case_cfg.market.folder_slug())
            .join(&case_cfg.folder_name);
        std::fs::create_dir_all(&case_log_dir)?;

        let case_json_path = tmp_dir.join(format!("case_{:02}_{}.json", case_cfg.case_index, case_cfg.folder_name));
        std::fs::write(&case_json_path, serde_json::to_string_pretty(case_cfg)?)?;

        println!(
            "\n▶️  [CASE {}/{}] Spawning sub-process cho {}/{} -> {}",
            pos + 1,
            total,
            case_cfg.market.folder_slug(),
            case_cfg.symbol,
            case_log_dir.display()
        );

        let case_start = std::time::Instant::now();
        let status = Command::new(&current_exe)
            .arg("--worker-case")
            .arg(&case_json_path)
            .arg("--log-dir")
            .arg(&case_log_dir)
            .status();

        let elapsed_secs = case_start.elapsed().as_secs_f64();
        let summary_path = case_log_dir.join("summary.json");

        let report = match status {
            Ok(exit_status) if exit_status.success() => {
                if let Ok(txt) = std::fs::read_to_string(&summary_path) {
                    serde_json::from_str::<CaseSummaryReport>(&txt).unwrap_or_else(|e| {
                        build_failed_case_report(
                            case_cfg,
                            elapsed_secs,
                            format!("Lỗi đọc summary.json: {}", e),
                        )
                    })
                } else {
                    build_failed_case_report(
                        case_cfg,
                        elapsed_secs,
                        "Sub-process thoát 0 nhưng thiếu summary.json".to_string(),
                    )
                }
            }
            Ok(exit_status) => {
                let fallback_msg = format!("Sub-process thoát với mã lỗi: {:?}", exit_status.code());
                if let Ok(txt) = std::fs::read_to_string(&summary_path) {
                    serde_json::from_str::<CaseSummaryReport>(&txt)
                        .unwrap_or_else(|_| build_failed_case_report(case_cfg, elapsed_secs, fallback_msg))
                } else {
                    build_failed_case_report(case_cfg, elapsed_secs, fallback_msg)
                }
            }
            Err(e) => build_failed_case_report(
                case_cfg,
                elapsed_secs,
                format!("Không thể spawn sub-process: {}", e),
            ),
        };

        reports.push(report);

        // Nghỉ ngắn giữa các case tuần tự để hệ thống & giới hạn weight Binance hạ nhiệt
        if pos + 1 < total {
            tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
        }
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);

    let scorecard_lines = format_suite_scorecard_lines(&reports);
    println!();
    for line in &scorecard_lines {
        println!("{}", line);
    }

    let summary_log_path = suite_dir.join("suite_summary.log");
    let _ = std::fs::write(&summary_log_path, scorecard_lines.join("\n"));

    let scorecard_json_path = suite_dir.join("suite_scorecard.json");
    if let Ok(json_out) = serde_json::to_string_pretty(&reports) {
        let _ = std::fs::write(&scorecard_json_path, json_out);
    }

    let failed_count = reports.iter().filter(|r| r.status != "OK").count();
    if failed_count > 0 {
        return Err(format!(
            "Suite hoàn tất nhưng có {}/{} case FAILED. Xem {}",
            failed_count,
            reports.len(),
            summary_log_path.display()
        )
        .into());
    }

    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cmd = parse_cli_launch_command_from(std::env::args().skip(1))
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;

    match cmd {
        CliLaunchCommand::Suite {
            suite_path,
            overrides,
            dry_run,
        } => run_suite_orchestrator(suite_path, &overrides, dry_run).await,
        CliLaunchCommand::Single { case_cfg } => {
            let _ = run_single_case(&case_cfg, None).await?;
            Ok(())
        }
        CliLaunchCommand::Worker {
            case_config_path,
            log_dir,
        } => {
            let raw = std::fs::read_to_string(&case_config_path)?;
            let cfg: ResolvedCaseConfig = serde_json::from_str(&raw)?;
            let started_at = std::time::Instant::now();
            if let Err(err) = run_single_case(&cfg, Some(&log_dir)).await {
                let summary_path = log_dir.join("summary.json");
                if !summary_path.exists() {
                    let failed = build_failed_case_report(
                        &cfg,
                        started_at.elapsed().as_secs_f64(),
                        err.to_string(),
                    );
                    if let Ok(json_txt) = serde_json::to_string_pretty(&failed) {
                        let _ = std::fs::create_dir_all(&log_dir);
                        let _ = std::fs::write(&summary_path, json_txt);
                    }
                }
                return Err(err);
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bot_engine::execution::paper_trader::{ExitReason, PaperTradeRecord, PositionType};

    #[test]
    fn test_suite_quick_and_full_json_parse_cleanly() {
        for rel in ["examples/suites/suite_quick.json", "examples/suites/suite_full.json"] {
            let path = resolve_example_path(rel);
            assert!(path.exists(), "Phải tồn tại file suite {:?}", path);
            let raw = std::fs::read_to_string(&path).unwrap();
            let cfg: SuiteConfigFile = serde_json::from_str(&raw).unwrap();
            let cases = resolve_enabled_cases(&cfg, "run_test", &SuiteCliOverrides::default()).unwrap();

            assert_eq!(cases.len(), 3, "{}: mặc định chỉ bật 3 crypto_futures (forex_ctrader tắt trong market_enabled)", rel);
            assert_eq!(cases[0].symbol, "ETHUSDT");
            assert_eq!(cases[1].symbol, "ADAUSDT");
            assert_eq!(cases[2].symbol, "WIFUSDT");
            assert_eq!(cases[0].market, MarketKind::CryptoFutures);
            assert_eq!(cases[0].folder_name, "ETHUSDT");
            assert_eq!(cases[1].folder_name, "ADAUSDT");
            assert_eq!(cases[2].folder_name, "WIFUSDT");
            assert_eq!(cases[0].train_window_days, 40);
            assert_eq!(cases[0].train_window_bars(), 40 * 24 * 60);

            // Bật riêng Forex qua CLI --market forex -> trả đủ EURUSD, GBPUSD, GBPJPY với market_defaults ($5,000, 20x)
            let fx_overrides = SuiteCliOverrides {
                only_markets: Some(vec![MarketKind::ForexCtrader]),
                ..Default::default()
            };
            let fx_cases = resolve_enabled_cases(&cfg, "run_fx", &fx_overrides).unwrap();
            assert_eq!(fx_cases.len(), 3, "{}: phải bật đúng 3 cặp Forex Thượng-Trung-Hạ", rel);
            assert_eq!(fx_cases[0].symbol, "EURUSD");
            assert_eq!(fx_cases[1].symbol, "GBPUSD");
            assert_eq!(fx_cases[2].symbol, "GBPJPY");
            for fc in &fx_cases {
                assert_eq!(fc.market, MarketKind::ForexCtrader);
                assert!((fc.initial_cash - 5000.0).abs() < 1e-12);
                assert!((fc.leverage - 20.0).abs() < 1e-12);
                assert!((fc.commission_rate - 0.000035).abs() < 1e-12);
                assert!((fc.fractional_unit - 0.01).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn test_defaults_override_and_duplicate_symbol_disambiguation() {
        let json = r#"{
            "suite_name": "dup_test",
            "defaults": {
                "total_fetch_days": 50,
                "train_window_days": 40,
                "leverage": 20.0
            },
            "cases": [
                { "enabled": true, "id": "lev20", "market": "crypto_futures", "symbol": "ethusdt" },
                { "enabled": true, "id": "lev50", "market": "futures", "symbol": "ETHUSDT", "leverage": 50.0, "mode": "parity_actor" }
            ]
        }"#;
        let parsed: SuiteConfigFile = serde_json::from_str(json).unwrap();
        let resolved = resolve_enabled_cases(&parsed, "run_dup", &SuiteCliOverrides::default()).unwrap();
        assert_eq!(resolved.len(), 2);
        assert_eq!(resolved[0].market, MarketKind::CryptoFutures);
        assert_eq!(resolved[1].market, MarketKind::CryptoFutures);
        assert_eq!(resolved[0].folder_name, "ETHUSDT__lev20");
        assert_eq!(resolved[1].folder_name, "ETHUSDT__lev50");
        assert!((resolved[0].leverage - 20.0).abs() < 1e-12);
        assert!((resolved[1].leverage - 50.0).abs() < 1e-12);
        assert_eq!(resolved[1].mode, SuiteMode::ParityActor);
        assert_ne!(resolved[0].storage_stem, resolved[1].storage_stem);
    }

    #[test]
    fn test_unsupported_enabled_market_fails_closed() {
        let json = r#"{
            "suite_name": "stock_test",
            "defaults": { "total_fetch_days": 50, "train_window_days": 40 },
            "cases": [
                { "enabled": true, "market": "stock", "symbol": "AAPL" }
            ]
        }"#;
        let parsed: SuiteConfigFile = serde_json::from_str(json).unwrap();
        let err = resolve_enabled_cases(&parsed, "run_stock", &SuiteCliOverrides::default()).unwrap_err();
        assert!(err.contains("stock"), "Phải Fail-Closed báo rõ market chưa hỗ trợ: {}", err);
    }

    #[test]
    fn test_cli_launch_command_parsing_modes() {
        let worker_cmd = parse_cli_launch_command_from([
            "--worker-case",
            "tmp/case.json",
            "--log-dir",
            "logs/run_1/crypto_futures/ETHUSDT",
        ])
        .unwrap();
        assert!(matches!(worker_cmd, CliLaunchCommand::Worker { .. }));

        let suite_cmd = parse_cli_launch_command_from([
            "--suite",
            "examples/suites/suite_full.json",
            "--market",
            "crypto_futures,forex",
            "--only",
            "ETHUSDT,EURUSD,GBPJPY",
            "--dry-run",
        ])
        .unwrap();
        match suite_cmd {
            CliLaunchCommand::Suite { overrides, dry_run, .. } => {
                assert!(dry_run);
                assert_eq!(
                    overrides.only_markets,
                    Some(vec![MarketKind::CryptoFutures, MarketKind::ForexCtrader])
                );
                assert_eq!(
                    overrides.only_symbols,
                    Some(vec!["ETHUSDT".to_string(), "EURUSD".to_string(), "GBPJPY".to_string()])
                );
            }
            other => panic!("Expected Suite cmd, got {:?}", other),
        }
    }

    #[test]
    fn test_case_summary_and_scorecard_formatting() {
        let cfg = ResolvedCaseConfig::standalone_default();
        let trades = vec![
            PaperTradeRecord {
                id: 1,
                pos_type: PositionType::Long,
                entry_price: 100.0,
                exit_price: 105.0,
                entry_timestamp: 1000,
                exit_timestamp: 2000,
                bars_held: 10,
                exit_reason: ExitReason::TrailingStopLoss,
                opening_playbook_tag: Some("MOM".to_string()),
                net_pnl: 6.0,
                pnl_pct: 10.0,
                equity_after: 66.0,
                mfe_pct: 12.0,
                mae_pct: -1.0,
            },
            PaperTradeRecord {
                id: 2,
                pos_type: PositionType::Short,
                entry_price: 105.0,
                exit_price: 106.0,
                entry_timestamp: 3000,
                exit_timestamp: 4000,
                bars_held: 5,
                exit_reason: ExitReason::HardStopLoss,
                opening_playbook_tag: Some("MOM".to_string()),
                net_pnl: -2.0,
                pnl_pct: -3.0,
                equity_after: 64.0,
                mfe_pct: 0.5,
                mae_pct: -3.5,
            },
        ];
        let summary = build_case_summary_report(&cfg, &trades, 1000, 3, 12.5);
        assert_eq!(summary.total_trades, 2);
        assert_eq!(summary.long_trades, 1);
        assert_eq!(summary.short_trades, 1);
        assert_eq!(summary.tsl_win_count, 1);
        assert_eq!(summary.hard_sl_count, 1);
        assert!((summary.net_pnl_usd - 4.0).abs() < 1e-12);
        let lines = format_suite_scorecard_lines(&[summary]);
        let joined = lines.join("\n");
        assert!(joined.contains("SUITE SCORECARD"));
        assert!(joined.contains("ETHUSDT"));
        assert!(joined.contains("Completed OK: 1/1"));
    }
}
