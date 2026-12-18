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

use std::path::Path;
use std::sync::{Arc, OnceLock};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use chrono::{TimeZone, Utc};
use tracing::{error, info, warn};

use bot_engine::controller::asset_actor::{ActorRunOutput, AssetActor};
use bot_engine::data_engine::binance_rest::InitialSync;
use bot_engine::data_engine::sqlite_impl::SqliteStore;
use bot_engine::execution::engine::{ExecutionCore, ExecutionEngine, ExecutionEngineFactory};
use bot_engine::execution::paper_engine::PaperExecutionEngine;
use bot_engine::models::bus::EventBus;
use bot_engine::models::config::EngineConfig;
use bot_engine::models::asset_spec::AssetSpec;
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

#[path = "common/mod.rs"]
mod common;

// ============================================================================
// ⚙️ BẢNG ĐIỀU KHIỂN & CẤU HÌNH TRUNG TÂM (CENTRAL TEST HARNESS CONFIG)
// ============================================================================
// 1. Nhận diện & Mục tiêu
// const SYMBOL: &str = "SOLUSDT";
const SYMBOL: &str = "ETHUSDT";
const STRATEGY_ID: &str = "walk_forward_smart_seed";

// 2. Dữ liệu & Cửa sổ thời gian
const TOTAL_FETCH_DAYS: i64 = 75;        // Tổng số ngày dữ liệu tải về: 40 ngày Train + 5 ngày OOS Paper Trade test
const TRAIN_WINDOW_DAYS: i64 = 40;       // Độ dài cửa sổ nến huấn luyện In-Sample (40 ngày, 57.600 nến 1m)
const VALIDATION_SPAN_DAYS: i64 = 0;     // Độ dài cửa sổ nến kiểm định Out-Of-Sample WFE Gate (0 = tắt WFE, dùng 100% Train)
const VALIDATION_SPAN_BARS: usize = (VALIDATION_SPAN_DAYS * 24 * 60) as usize; // 0 nến

// 3. Chu kỳ Vòng lặp Tịnh tiến
const DEFAULT_REOPT_INTERVAL_MINS: i64 = 720; // N MINUTES mặc định: 12h (cấu hình qua REOPT_INTERVAL_MINS hoặc --reopt-mins)
const BACKTEST_INTERVAL_MINS: i64 = 240;      // M MINUTES: Tần suất chạy Single Backtest chẩn đoán khi bật ENABLE_DIAG_EVAL

// 4. Tài khoản & Đòn bẩy & Quản trị Vị thế (Account, Leverage & Sizing Settings)
const INITIAL_CASH: f64 = 60.0;          // Vốn khởi tạo ($60)
const LEVERAGE: f64 = 20.0;              // Đòn bẩy tài khoản tiêu chuẩn (20x)
const RISK_PER_TRADE_PCT: f64 = 0.015;   // Ngân sách rủi ro ròng mỗi lệnh (1.5% vốn)
const MAX_CAPITAL_FRACTION: f64 = 0.10;  // Trần tỷ lệ vốn gốc phân bổ tối đa trên mỗi vị thế (10% asset_budget — khớp 1:1 với GA)
const COMMISSION_RATE: f64 = 0.0004;     // Tỷ lệ phí giao dịch (0.04% Maker/Taker Binance Futures)
const FRACTIONAL_UNIT: f64 = 0.0001;     // Đơn vị bước nhảy khối lượng

// 5. Bộ nhớ Nến & Hiệu năng Động cơ
const TRAIN_WINDOW_BARS: usize = (TRAIN_WINDOW_DAYS * 24 * 60) as usize;
const MAX_LIVE_MEM_CANDLES: usize = TRAIN_WINDOW_BARS; // Bằng đúng số nến cửa sổ huấn luyện để slice_start = 0, loại bỏ nến cụt
const BUFFER_PADDING_BARS: usize = 200;    // Số nến dự phòng an toàn
const WEIGHT_LIMIT: u32 = 2400;            // Giới hạn IP Rate Limit Binance
const CHANNEL_CAPACITY: usize = 64;        // Dung lượng kênh Backpressure Async Channel

// 6. Công tắc Tính năng
const ENABLE_PAPER_TRADE: bool = true;     // true: Bật Paper Trading ($60 vốn thật giả lập); false: Tắt (chỉ chạy Diagnostic Eval)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WalkForwardMode {
    FastChunked,
    ParityActor,
}

impl WalkForwardMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::FastChunked => "fast_chunked",
            Self::ParityActor => "parity_actor",
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct WalkForwardOptions {
    reopt_interval_mins: i64,
    mode: WalkForwardMode,
    enable_diag_eval: bool,
    active_scanners: ActiveScanners,
    active_regimes: ActiveRegimes,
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

fn parse_walk_forward_options() -> WalkForwardOptions {
    let mut reopt_interval_mins = DEFAULT_REOPT_INTERVAL_MINS;
    if let Ok(raw) = std::env::var("REOPT_INTERVAL_MINS") {
        if let Ok(parsed) = raw.trim().parse::<i64>() {
            if parsed > 0 {
                reopt_interval_mins = parsed;
            }
        }
    }

    let mut mode = WalkForwardMode::FastChunked;
    if let Ok(raw) = std::env::var("WALK_FORWARD_MODE") {
        match raw.trim().to_ascii_lowercase().as_str() {
            "parity" | "parity_actor" => mode = WalkForwardMode::ParityActor,
            "fast" | "fast_chunked" => mode = WalkForwardMode::FastChunked,
            _ => {}
        }
    }

    let mut enable_diag_eval = !ENABLE_PAPER_TRADE;
    if let Ok(raw) = std::env::var("ENABLE_DIAG_EVAL") {
        if let Some(val) = parse_bool_flag(&raw) {
            enable_diag_eval = val;
        }
    }

    let mut active_scanners = ActiveScanners::only(ScannerId::MomentumIgnition);
    if let Ok(raw) = std::env::var("WF_SCANNERS") {
        active_scanners = parse_scanners_flag(&raw);
    }

    let mut active_regimes = ActiveRegimes::only_trending();
    if let Ok(raw) = std::env::var("WF_REGIMES") {
        active_regimes = parse_regimes_flag(&raw);
    }

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--parity-mode" {
            mode = WalkForwardMode::ParityActor;
        } else if arg == "--fast-mode" {
            mode = WalkForwardMode::FastChunked;
        } else if arg == "--with-diag-eval" {
            enable_diag_eval = true;
        } else if arg == "--no-diag-eval" {
            enable_diag_eval = false;
        } else if arg == "--scanners" {
            if let Some(val) = args.next() {
                active_scanners = parse_scanners_flag(&val);
            }
        } else if let Some(val) = arg.strip_prefix("--scanners=") {
            active_scanners = parse_scanners_flag(val);
        } else if arg == "--regimes" {
            if let Some(val) = args.next() {
                active_regimes = parse_regimes_flag(&val);
            }
        } else if let Some(val) = arg.strip_prefix("--regimes=") {
            active_regimes = parse_regimes_flag(val);
        } else if arg == "--reopt-mins" {
            if let Some(val) = args.next() {
                if let Ok(parsed) = val.trim().parse::<i64>() {
                    if parsed > 0 {
                        reopt_interval_mins = parsed;
                    }
                }
            }
        } else if let Some(val) = arg.strip_prefix("--reopt-mins=") {
            if let Ok(parsed) = val.trim().parse::<i64>() {
                if parsed > 0 {
                    reopt_interval_mins = parsed;
                }
            }
        }
    }

    WalkForwardOptions {
        reopt_interval_mins,
        mode,
        enable_diag_eval,
        active_scanners,
        active_regimes,
    }
}

fn cleanup_storage_files(strategy_id: &str) {
    let prospector_db = format!("examples/storage/{}_prospector.db", strategy_id);
    let main_db = format!("examples/storage/{}.db", strategy_id);
    for path in [&prospector_db, &main_db] {
        if Path::new(path).exists() {
            let _ = std::fs::remove_file(path);
        }
        let shm = format!("{}-shm", path);
        let wal = format!("{}-wal", path);
        let _ = std::fs::remove_file(&shm);
        let _ = std::fs::remove_file(&wal);
    }
}

fn run_diag_eval_on_slice(
    window_candles: &[Candle],
    current_dna_vec: &[f64],
    shared_engine_config: &EngineConfig,
    shared_market_ctx: RuntimeMarketContext,
    current_ts: i64,
    backtest_count: usize,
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
                TRAIN_WINDOW_DAYS,
                window_candles.len(),
                result.stats.return_pct,
                result.stats.max_drawdown_pct,
                result.stats.total_trades,
                result.stats.win_rate_pct,
                eval_duration.as_secs_f64() * 1000.0,
                ENABLE_PAPER_TRADE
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
) -> usize {
    let chunk_start_ts = candles[chunk_oos_idx].timestamp;
    let warmup_target_ts = chunk_start_ts - eval_window_ms;
    let mut warmup_start_idx = candles.partition_point(|c| c.timestamp < warmup_target_ts);
    warmup_start_idx = warmup_start_idx.min(chunk_oos_idx.saturating_sub(TRAIN_WINDOW_BARS));
    if let Some(entry_ts) = open_position_entry_ts {
        if entry_ts > 0 {
            let entry_idx = candles.partition_point(|c| c.timestamp < entry_ts);
            warmup_start_idx = warmup_start_idx.min(entry_idx.saturating_sub(BUFFER_PADDING_BARS));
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
) -> DnaChannelState {
    let mut state = dna_rx.borrow().clone();
    match &mut state {
        DnaChannelState::Active(opt) if opt.dna.is_empty() => {
            if let Ok(Some(best_dna)) = db_store.get_best_dna(SYMBOL, STRATEGY_ID).await {
                opt.dna = best_dna.dna;
                opt.fitness = best_dna.fitness;
            }
        }
        DnaChannelState::Pending => {
            if let Ok(Some(best_dna)) = db_store.get_best_dna(SYMBOL, STRATEGY_ID).await {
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
    options: WalkForwardOptions,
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
    strategy_inst.set_active_scanners(options.active_scanners);
    strategy_inst.set_active_regimes(options.active_regimes);
    strategy_inst.update_market_context(&shared_market_ctx);

    let mut stats = OosRunStats::default();
    let mut is_flat_defense = false;
    let initial_state = resolve_dna_channel_state(&dna_rx, &db_store).await;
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
        SYMBOL.to_string(),
        asset_spec,
        INITIAL_CASH,
        LEVERAGE,
    );
    let mut paper_engine = PaperExecutionEngine::new(core, INITIAL_CASH, COMMISSION_RATE, None);

    let reopt_span_ms = options.reopt_interval_mins * 60 * 1000;
    let backtest_span_ms = BACKTEST_INTERVAL_MINS * 60 * 1000;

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
            let warmup_start_idx =
                build_warmup_slice_bounds(candles, inner_oos_idx, eval_window_ms, open_pos_entry_ts);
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
                SYMBOL,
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

        if options.enable_diag_eval {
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

            if let Err(e) = ProspectorRunner::run_optimization_cycle_range_for_strategy::<IsolatedHeliosStrategy>(
                SYMBOL,
                STRATEGY_ID,
                db_store.clone(),
                config_path,
                prospector_db,
                Some(dna_tx.clone()),
                opt_start_ts,
                trigger_ts,
                rank1_seed_dna,
                Some(VALIDATION_SPAN_BARS),
                Some(shared_market_ctx),
            )
            .await
            {
                warn!("⚠️ Lỗi Re-Optimize lần {}: {}", stats.reopt_count, e);
            } else {
                let reopt_label = format!("Re-Opt #{:04}", stats.reopt_count);
                let resolved_state = resolve_dna_channel_state(&dna_rx, &db_store).await;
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
    options: WalkForwardOptions,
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
    let (sync_tx, actor_handle) = if ENABLE_PAPER_TRADE {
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
        strategy_inst.set_active_scanners(options.active_scanners);
        strategy_inst.set_active_regimes(options.active_regimes);
        strategy_inst.update_market_context(&shared_market_ctx);
        let strategy = Box::new(strategy_inst);

        let engine_config = shared_engine_config.clone();

        let paper_engine = ExecutionEngineFactory::create_paper(
            SYMBOL,
            INITIAL_CASH,
            LEVERAGE,
            COMMISSION_RATE,
            asset_spec,
            Some(account_tx),
        );

        let (tx, rx) = tokio::sync::mpsc::channel::<(Candle, bool)>(CHANNEL_CAPACITY);

        let actor = AssetActor::new(
            SYMBOL.to_string(),
            STRATEGY_ID.to_string(),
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

    let reopt_span_ms = options.reopt_interval_mins * 60 * 1000;
    let backtest_span_ms = BACKTEST_INTERVAL_MINS * 60 * 1000;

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

        if options.enable_diag_eval && current_ts - last_backtest_ts >= backtest_span_ms {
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

            if let Err(e) = ProspectorRunner::run_optimization_cycle_range_for_strategy::<IsolatedHeliosStrategy>(
                SYMBOL,
                STRATEGY_ID,
                db_store.clone(),
                config_path,
                prospector_db,
                Some(dna_tx.clone()),
                opt_start_ts,
                current_ts,
                rank1_seed_dna,
                Some(VALIDATION_SPAN_BARS),
                Some(shared_market_ctx),
            )
            .await
            {
                warn!("⚠️ Lỗi Re-Optimize lần {}: {}", stats.reopt_count, e);
            } else if let Ok(Some(best_dna)) = db_store.get_best_dna(SYMBOL, STRATEGY_ID).await {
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

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = parse_walk_forward_options();
    let _ = WF_ACTIVE_SCANNERS.set(options.active_scanners);
    let _ = WF_ACTIVE_REGIMES.set(options.active_regimes);

    // 1. Khởi tạo Log hệ thống từ module dùng chung
    let guard = common::init_logging(STRATEGY_ID)?;

    info!("================================================================================");
    info!("🧪 BẮT ĐẦU ĐÁNH GIÁ CHIẾN LƯỢC TỊNH TIẾN CÓ SMART SEEDING 0.5%");
    info!("   Symbol: {}, Strategy: {}", SYMBOL, STRATEGY_ID);
    info!("   Mode: {} | Diag Eval (FEATURE B): {}", options.mode.as_str(), options.enable_diag_eval);
    info!("   🔌 Isolation: ActiveScanners={:?} | ActiveRegimes={:?}", options.active_scanners, options.active_regimes);
    info!(
        "   Total Fetch: {} days | Train Window: {} days | WFE OOS: {} days ({} bars)",
        TOTAL_FETCH_DAYS, TRAIN_WINDOW_DAYS, VALIDATION_SPAN_DAYS, VALIDATION_SPAN_BARS
    );
    info!("   📌 [N MINS] Tần suất Re-Optimize GA:       {} phút", options.reopt_interval_mins);
    info!("   📌 [M MINS] Tần suất Single Backtest Eval:  {} phút (Active: {})", BACKTEST_INTERVAL_MINS, options.enable_diag_eval);
    info!(
        "   💰 [ACCOUNT] Initial Cash: ${:.2} | Leverage: {:.0}x | Comm: {:.4}",
        INITIAL_CASH, LEVERAGE, COMMISSION_RATE
    );
    info!("   🧠 [MEMORY] Max Live Candles: {} (Đảm bảo 50+ nến MTF 4h)", MAX_LIVE_MEM_CANDLES);
    info!("   🌱 [SMART SEEDING]: Chiếm 0.5% quần thể (chỉ 1 Champion Rank 1), 99.5% cá thể mới");
    info!("================================================================================");

    // 0. Dọn dẹp sạch sẽ storage cũ trước khi khởi động bài test mới (Zero Stale State)
    cleanup_storage_files(STRATEGY_ID);

    // 2. Khởi tạo Database SQLite & Weight Monitor qua module dùng chung
    let (db_store, monitor) = common::setup_sqlite_and_monitor(STRATEGY_ID, WEIGHT_LIMIT)?;

    // 3. Nạp dữ liệu lịch sử N ngày
    info!("📥 [Data Ingestion] Đang đồng bộ dữ liệu {} ngày từ Binance...", TOTAL_FETCH_DAYS);
    let syncer = InitialSync::new(db_store.clone(), monitor);
    let _ = syncer.ensure_history(SYMBOL, TOTAL_FETCH_DAYS).await;
    let _ = syncer.fill_gap(SYMBOL, TOTAL_FETCH_DAYS).await;

    // 4. Lấy toàn bộ dải nến lịch sử vào RAM 1 lần duy nhất (Zero SQLite query lặp lại ở vòng OOS)
    let candles = db_store.get_candles_by_range(SYMBOL, 0, i64::MAX).await?;
    if candles.is_empty() {
        error!("❌ Không tìm thấy dữ liệu nến trong Database! Dừng chương trình.");
        return Ok(());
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

    // 5. HUẤN LUYỆN ĐẦU TIÊN (IN-SAMPLE) — TẢI ASSETSPEC TỪ SÀN & DỰNG 1 RUNTIME CONTEXT DUY NHẤT (Fail-Closed)
    let asset_spec = syncer.fetch_asset_spec(SYMBOL).await.map_err(|e| {
        error!("❌ [FAIL-CLOSED] Không thể tải AssetSpec cho {} từ Binance: {}", SYMBOL, e);
        e
    })?;
    let ref_price = candles.last().map(|c| c.close).unwrap_or(0.0);
    let dynamic_min_order_usd = asset_spec.min_effective_order_usd(ref_price, LEVERAGE, Some(COMMISSION_RATE));
    let dynamic_mmr = asset_spec.resolve_mmr_for_notional(INITIAL_CASH * LEVERAGE);
    let exchange_min_sl_pct = if ref_price > 0.0 && asset_spec.tick_size > 0.0 {
        Some(((2.0 * asset_spec.tick_size) / ref_price).min(0.19))
    } else {
        None
    };

    let shared_market_ctx = RuntimeMarketContext {
        leverage: Some(LEVERAGE),
        max_margin_pct: Some(MAX_CAPITAL_FRACTION),
        risk_per_trade_pct: Some(RISK_PER_TRADE_PCT),
        min_order_usd: Some(dynamic_min_order_usd),
        taker_fee_rate: Some(COMMISSION_RATE),
        slippage_allowance_pct: None,
        maintenance_margin_rate: Some(dynamic_mmr),
        live_spread_pct: None,
        exchange_min_sl_pct,
    };

    let mut shared_engine_config = EngineConfig::for_days(TRAIN_WINDOW_DAYS as u64);
    shared_engine_config.initial_cash = INITIAL_CASH;
    shared_engine_config.commission_rate = COMMISSION_RATE;
    shared_engine_config.trading_leverage = LEVERAGE;
    shared_engine_config.fractional_unit = Some(FRACTIONAL_UNIT);
    shared_engine_config.buffer_padding_bars = BUFFER_PADDING_BARS;
    #[allow(deprecated)]
    {
        shared_engine_config.opt_num_threads = 4;
    }

    info!(
        "⚙️ [UNIFIED RUNTIME CONTEXT] Leverage: {:.0}x | MaxCap: {:.0}% | Risk: {:.2}% | MinOrder: ${:.2} | MMR: {:.4} | Fee: {:.4}%",
        LEVERAGE,
        MAX_CAPITAL_FRACTION * 100.0,
        RISK_PER_TRADE_PCT * 100.0,
        dynamic_min_order_usd,
        dynamic_mmr,
        COMMISSION_RATE * 100.0
    );

    let train_start_ts = min_ts;
    let train_end_ts = min_ts + (TRAIN_WINDOW_DAYS * 24 * 60 * 60 * 1000);

    info!("--------------------------------------------------------------------------------");
    info!("🧬 [INITIAL OPTIMIZE] Chạy GA Optimizer huấn luyện ban đầu trên {} ngày...", TRAIN_WINDOW_DAYS);

    let prospector_db = format!("examples/storage/{}_prospector.db", STRATEGY_ID);
    if Path::new(&prospector_db).exists() {
        let _ = std::fs::remove_file(&prospector_db);
    }

    let config_path = common::resolve_strategy_config_path("helios");
    let (dna_tx, dna_rx) = tokio::sync::watch::channel(DnaChannelState::Pending);

    ProspectorRunner::run_optimization_cycle_range_for_strategy::<IsolatedHeliosStrategy>(
        SYMBOL,
        STRATEGY_ID,
        db_store.clone(),
        &config_path,
        &prospector_db,
        Some(dna_tx.clone()),
        train_start_ts,
        train_end_ts,
        None,
        Some(VALIDATION_SPAN_BARS),
        Some(shared_market_ctx),
    )
    .await?;

    let initial_champ = db_store.get_best_dna(SYMBOL, STRATEGY_ID).await?;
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
    let eval_window_ms = TRAIN_WINDOW_DAYS * 24 * 60 * 60 * 1000;

    let oos_stats = if ENABLE_PAPER_TRADE && options.mode == WalkForwardMode::FastChunked {
        run_fast_chunked_oos(
            &candles,
            oos_start_global,
            train_end_ts,
            options,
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
            options,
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
    info!("✅ KẾT THÚC BÀI ĐÁNH GIÁ WALK-FORWARD EVALUATOR VỚI SMART SEEDING!");
    info!("   Chế độ chạy: {}", options.mode.as_str());
    info!("   Tổng số nến OOS đã đánh giá: {}", oos_stats.total_bars_evaluated);
    info!("   Tổng số Action thực thi: {}", oos_stats.total_actions_executed);
    info!("   Tổng số lần chạy Re-Optimize ({} mins): {}", options.reopt_interval_mins, oos_stats.reopt_count);
    info!("   Tổng số lần chạy Single Backtest Eval ({} mins): {}", BACKTEST_INTERVAL_MINS, oos_stats.backtest_count);
    info!("================================================================================");

    // 7. TẠO BÁO CÁO TRỰC QUAN OOS VISUAL REPORT (HTML CANVAS 60FPS)
    info!("🎨 [VISUAL REPORT] Đang khởi tạo báo cáo tương tác OOS HTML tại {}...", guard.log_dir);
    let visual_telemetry = VisualReportTelemetry {
        sl_trajectory: &oos_stats.run_output.sl_trajectory,
        active_dna_fields: &oos_stats.final_active_dna,
        reopt_dna_history: &oos_stats.reopt_dna_history,
    };
    match VisualReportGenerator::generate_with_telemetry(
        SYMBOL,
        oos_candles,
        &oos_stats.run_output.closed_trades,
        &oos_stats.reopt_events,
        oos_stats.run_output.gatekeeper_zones_json.as_deref(),
        INITIAL_CASH,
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

    // Dọn dẹp sạch sẽ các file database SQLite trong examples/storage sau khi bài test hoàn tất
    info!("🧹 [STORAGE CLEANUP] Đang dọn dẹp các database trong examples/storage...");
    cleanup_storage_files(STRATEGY_ID);
    info!("✅ [STORAGE CLEANUP] Đã dọn dẹp sạch sẽ database storage.");

    Ok(())
}
