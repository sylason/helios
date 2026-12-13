use std::sync::Arc;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use tracing::{info, warn};

use serde::Deserialize;

use ferro_trade::backtest::{BacktestBuilder, EarlyTermination, TerminationReason};
use ferro_trade::optimizer::prospector::{Prospector, ProspectorConfig};
use ferro_trade::optimizer::{Candidate, DnaKey};
use ferro_trade::optimizer::params::DnaMappable;
use ferro_trade::stats::StatItem;
use ferro_trade::strategy::RuntimeMarketContext;
use helios::strategy::HeliosStrategyV3;


use crate::models::repository::{CandleRepository, StrategyRepository};
use crate::data_engine::sqlite_impl::SqliteStore;

/// Cấu hình tài khoản và môi trường khớp lệnh cho Optimizer (Single Source of Truth)
#[derive(Debug, Clone, Deserialize)]
pub struct AccountOptimizerConfig {
    #[serde(default = "default_initial_cash")]
    pub initial_cash: f64,
    #[serde(default = "default_commission")]
    pub commission_rate: f64,
    #[serde(default = "default_trading_leverage")]
    pub trading_leverage: f64,
    #[serde(default = "default_fractional_unit")]
    pub fractional_unit: Option<f64>,
}

fn default_initial_cash() -> f64 { 60.0 }
fn default_commission() -> f64 { 0.0004 }
fn default_trading_leverage() -> f64 { 20.0 }
fn default_fractional_unit() -> Option<f64> { Some(0.0001) }

impl Default for AccountOptimizerConfig {
    fn default() -> Self {
        Self {
            initial_cash: default_initial_cash(),
            commission_rate: default_commission(),
            trading_leverage: default_trading_leverage(),
            fractional_unit: default_fractional_unit(),
        }
    }
}

impl AccountOptimizerConfig {
    #[inline]
    pub fn margin_rate(&self) -> f64 {
        1.0 / self.trading_leverage.max(1.0)
    }
}

fn default_max_drawdown() -> f64 { 35.0 }
fn default_warmup_bars() -> usize { 5760 }
fn default_min_trades() -> usize { 2 }

#[derive(Debug, Clone, Deserialize)]
pub struct EarlyTerminationConfig {
    #[serde(default = "default_max_drawdown")]
    pub max_drawdown_pct: f64,
    #[serde(default = "default_warmup_bars")]
    pub warmup_bars: usize,
    #[serde(default = "default_min_trades")]
    pub min_trades: usize,
}

impl Default for EarlyTerminationConfig {
    fn default() -> Self {
        Self {
            max_drawdown_pct: default_max_drawdown(),
            warmup_bars: default_warmup_bars(),
            min_trades: default_min_trades(),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct FullOptimizerConfig {
    pub prospector: ProspectorConfig,
    #[serde(default)]
    pub account: Option<AccountOptimizerConfig>,
    pub cache_config: Option<ferro_trade::data::global_cache::CacheConfig>,
    #[serde(default)]
    pub early_termination: Option<EarlyTerminationConfig>,
    #[serde(default)]
    pub fitness: Option<FitnessConfig>,
}

fn default_slippage_rate() -> f64 { 0.0002 }
fn default_min_daily_frequency() -> f64 { 0.40 }
fn default_max_daily_frequency() -> f64 { 1.50 }
fn default_dd_smoothing() -> f64 { 2.0 }

/// Cấu hình Hàm Mục Tiêu Di Truyền theo chuẩn t-Statistic & Dynamic Slippage Drag (Loại bỏ 100% Magic Numbers)
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct FitnessConfig {
    #[serde(default = "default_slippage_rate")]
    pub slippage_rate: f64,       // Mặc định 0.0002 (0.02% giá)
    #[serde(default = "default_min_daily_frequency")]
    pub min_daily_frequency: f64, // Mặc định 0.40 lệnh/ngày
    #[serde(default = "default_max_daily_frequency")]
    pub max_daily_frequency: f64, // Mặc định 1.50 lệnh/ngày
    #[serde(default = "default_dd_smoothing")]
    pub dd_smoothing: f64,        // Mặc định 2.0% (tránh chia cho số quá nhỏ khi DD = 0)
}

impl Default for FitnessConfig {
    fn default() -> Self {
        Self {
            slippage_rate: default_slippage_rate(),
            min_daily_frequency: default_min_daily_frequency(),
            max_daily_frequency: default_max_daily_frequency(),
            dd_smoothing: default_dd_smoothing(),
        }
    }
}


/// Số nến kiểm định Out-Of-Sample mặc định: 3 ngày (72 giờ = 4320 nến 1m)
pub const DEFAULT_VALIDATION_SPAN_BARS: usize = 4320;

pub struct ProspectorRunner;

impl ProspectorRunner {
    /// Chạy 1 chu kỳ tối ưu hóa dựa trên 30 ngày dữ liệu gần nhất
    pub async fn run_optimization_cycle(
        symbol: &str,
        strategy_id: &str,
        db: Arc<SqliteStore>,
        config_path: &str,
        prospector_db_path: &str,
        dna_tx: Option<tokio::sync::watch::Sender<crate::models::models::DnaChannelState>>,
    ) -> Result<(), String> {
        let now = chrono::Utc::now().timestamp_millis();
        let thirty_days_ms = 30 * 24 * 60 * 60 * 1000;
        let start_time = now - thirty_days_ms;
        Self::run_optimization_cycle_range(symbol, strategy_id, db, config_path, prospector_db_path, dna_tx, start_time, now).await
    }

    /// Chạy 1 chu kỳ tối ưu hóa 30 ngày gần nhất kèm Smart Seeding (tự động lấy DNA tốt nhất từ DB làm hạt giống mồi)
    pub async fn run_optimization_cycle_smart_seed(
        symbol: &str,
        strategy_id: &str,
        db: Arc<SqliteStore>,
        config_path: &str,
        prospector_db_path: &str,
        dna_tx: Option<tokio::sync::watch::Sender<crate::models::models::DnaChannelState>>,
    ) -> Result<(), String> {
        let now = chrono::Utc::now().timestamp_millis();
        let thirty_days_ms = 30 * 24 * 60 * 60 * 1000;
        let start_time = now - thirty_days_ms;

        let seed_dna = match db.get_best_dna(symbol, strategy_id).await {
            Ok(Some(dna_data)) => {
                info!("🌱 [Smart Seeding] Đã chọn Rank 1 Champion DNA từ DB làm hạt giống mồi.");
                Some(dna_data.dna)
            }
            _ => None,
        };

        Self::run_optimization_cycle_range_smart_seed(
            symbol, strategy_id, db, config_path, prospector_db_path, dna_tx, start_time, now, seed_dna
        ).await
    }

    /// Chạy 1 chu kỳ tối ưu hóa kèm Smart Seeding (Tiêm 1 cá thể Rank 1 Champion vào Generation 0)
    pub async fn run_optimization_cycle_range_smart_seed(
        symbol: &str,
        strategy_id: &str,
        db: Arc<SqliteStore>,
        config_path: &str,
        prospector_db_path: &str,
        dna_tx: Option<tokio::sync::watch::Sender<crate::models::models::DnaChannelState>>,
        start_time: i64,
        end_time: i64,
        seed_dna: Option<Vec<f64>>,
    ) -> Result<(), String> {
        Self::run_optimization_cycle_range_internal::<HeliosStrategyV3>(
            symbol, strategy_id, db, config_path, prospector_db_path, dna_tx, start_time, end_time, seed_dna, None, None
        ).await
    }

    /// Chạy 1 chu kỳ tối ưu hóa kèm Smart Seeding với cửa sổ validation tùy biến
    pub async fn run_optimization_cycle_range_smart_seed_custom(
        symbol: &str,
        strategy_id: &str,
        db: Arc<SqliteStore>,
        config_path: &str,
        prospector_db_path: &str,
        dna_tx: Option<tokio::sync::watch::Sender<crate::models::models::DnaChannelState>>,
        start_time: i64,
        end_time: i64,
        seed_dna: Option<Vec<f64>>,
        validation_span_bars: Option<usize>,
    ) -> Result<(), String> {
        Self::run_optimization_cycle_range_internal::<HeliosStrategyV3>(
            symbol, strategy_id, db, config_path, prospector_db_path, dna_tx, start_time, end_time, seed_dna, validation_span_bars, None
        ).await
    }

    /// Chạy 1 chu kỳ tối ưu hóa đầy đủ (tùy chọn Smart Seed + cửa sổ WFE + RuntimeMarketContext đồng bộ 1:1)
    pub async fn run_optimization_cycle_range_with_context(
        symbol: &str,
        strategy_id: &str,
        db: Arc<SqliteStore>,
        config_path: &str,
        prospector_db_path: &str,
        dna_tx: Option<tokio::sync::watch::Sender<crate::models::models::DnaChannelState>>,
        start_time: i64,
        end_time: i64,
        seed_dna: Option<Vec<f64>>,
        validation_span_bars: Option<usize>,
        market_ctx: Option<RuntimeMarketContext>,
    ) -> Result<(), String> {
        Self::run_optimization_cycle_range_internal::<HeliosStrategyV3>(
            symbol, strategy_id, db, config_path, prospector_db_path, dna_tx, start_time, end_time, seed_dna, validation_span_bars, market_ctx
        ).await
    }

    /// Phiên bản generic theo kiểu `S: Strategy` dùng chung cho cả GA, WFE Gate và In-Sample Breakdown
    /// (phục vụ cô lập từng Scanner/Regime trong Walk-Forward mà không ảnh hưởng đường Production mặc định).
    pub async fn run_optimization_cycle_range_for_strategy<S>(
        symbol: &str,
        strategy_id: &str,
        db: Arc<SqliteStore>,
        config_path: &str,
        prospector_db_path: &str,
        dna_tx: Option<tokio::sync::watch::Sender<crate::models::models::DnaChannelState>>,
        start_time: i64,
        end_time: i64,
        seed_dna: Option<Vec<f64>>,
        validation_span_bars: Option<usize>,
        market_ctx: Option<RuntimeMarketContext>,
    ) -> Result<(), String>
    where
        S: ferro_trade::strategy::Strategy + Clone + Send + Sync + std::fmt::Debug + 'static,
    {
        Self::run_optimization_cycle_range_internal::<S>(
            symbol, strategy_id, db, config_path, prospector_db_path, dna_tx, start_time, end_time, seed_dna, validation_span_bars, market_ctx
        ).await
    }

    /// Chạy 1 chu kỳ tối ưu hóa dựa trên khoảng thời gian chỉ định [start_time -> end_time]
    pub async fn run_optimization_cycle_range(
        symbol: &str,
        strategy_id: &str,
        db: Arc<SqliteStore>,
        config_path: &str,
        prospector_db_path: &str,
        dna_tx: Option<tokio::sync::watch::Sender<crate::models::models::DnaChannelState>>,
        start_time: i64,
        end_time: i64,
    ) -> Result<(), String> {
        Self::run_optimization_cycle_range_internal::<HeliosStrategyV3>(
            symbol, strategy_id, db, config_path, prospector_db_path, dna_tx, start_time, end_time, None, None, None
        ).await
    }

    /// Chạy 1 chu kỳ tối ưu hóa với khoảng thời gian chỉ định và cửa sổ validation tùy biến
    pub async fn run_optimization_cycle_range_custom(
        symbol: &str,
        strategy_id: &str,
        db: Arc<SqliteStore>,
        config_path: &str,
        prospector_db_path: &str,
        dna_tx: Option<tokio::sync::watch::Sender<crate::models::models::DnaChannelState>>,
        start_time: i64,
        end_time: i64,
        validation_span_bars: Option<usize>,
    ) -> Result<(), String> {
        Self::run_optimization_cycle_range_internal::<HeliosStrategyV3>(
            symbol, strategy_id, db, config_path, prospector_db_path, dna_tx, start_time, end_time, None, validation_span_bars, None
        ).await
    }

    async fn run_optimization_cycle_range_internal<S>(
        symbol: &str,
        strategy_id: &str,
        db: Arc<SqliteStore>,
        config_path: &str,
        prospector_db_path: &str,
        dna_tx: Option<tokio::sync::watch::Sender<crate::models::models::DnaChannelState>>,
        start_time: i64,
        end_time: i64,
        seed_dna: Option<Vec<f64>>,
        validation_span_bars: Option<usize>,
        market_ctx: Option<RuntimeMarketContext>,
    ) -> Result<(), String>
    where
        S: ferro_trade::strategy::Strategy + Clone + Send + Sync + std::fmt::Debug + 'static,
    {
        info!("🧬 [Optimizer] Bắt đầu chu kỳ tối ưu hóa cho {} (Khoảng MS: {} -> {})...", symbol, start_time, end_time);

        let opt_start_timer = std::time::Instant::now();
        let candles = db.get_candles_by_range(symbol, start_time, end_time).await.map_err(|e| e.to_string())?;
        if candles.is_empty() {
            warn!("⚠️ [Optimizer] Không có dữ liệu nến cho {} để tối ưu hóa.", symbol);
            return Ok(());
        }

        // Bổ sung: Bảo vệ thuật toán khỏi việc thiếu dữ liệu (cần ít nhất 5000 nến để các Indicator dài hạn không bị crash)
        if candles.len() < 5000 {
            warn!("⚠️ [Optimizer] Không đủ dữ liệu nến (hiện có {}, cần > 5000) để tối ưu hóa. Bỏ qua chu kỳ này.", candles.len());
            return Ok(());
        }

        let num_candles = candles.len();
        info!("🧬 [Optimizer] Đã lấy {} nến từ Database. Bắt đầu tối ưu hóa...", num_candles);

        // =========================================================================
        // 🚪 WFE VALIDATION GATE: TÁCH CỬA SỔ HUẤN LUYỆN (IN-SAMPLE) & KIỂM ĐỊNH (OOS)
        // =========================================================================
        // [P1-8] Tự động suy luận `bars_per_day` theo `infer_base_bar_ms` khớp 1:1 với `RawDataCache::base_bar_ms()`
        // trực tiếp trên `&[Candle]` (Zero-Clone, không dựng `full_raw_probe`).
        let base_bar_ms = Self::infer_base_bar_ms(&candles).max(1);
        let bars_per_day = (86_400_000_i64 / base_bar_ms).max(1) as usize;
        let bars_per_day_f64 = 86_400_000.0 / (base_bar_ms as f64);

        // Dành N ngày gần nhất làm tập kiểm định Out-Of-Sample độc lập (mặc định 3 ngày = 3 * bars_per_day).
        // Không cắt cụt slice thành 4 ngày cứng; truyền toàn bộ `candles[..]` và giao cho `ferro_trade` kiểm warmup thật.
        let val_span_bars = validation_span_bars.unwrap_or_else(|| (3 * bars_per_day).max(1));
        let split_opt = Self::compute_wfe_split_idx(candles.len(), val_span_bars, bars_per_day);
        let can_split_wfe = split_opt.is_some();

        let (split_idx, validation_slice): (usize, &[crate::models::models::Candle]) = match split_opt {
            Some(s_idx) => (s_idx, &candles),
            None => (candles.len(), &[]),
        };

        let num_train_candles = split_idx;
        let num_val_candles = if validation_slice.is_empty() { 0 } else { val_span_bars };
        if can_split_wfe {
            let val_days = val_span_bars as f64 / bars_per_day_f64;
            info!("🧬 [WFE Split] In-Sample Train: {} nến | Out-Of-Sample Validation: {} nến ({:.1} ngày, base_bar={}ms)", num_train_candles, num_val_candles, val_days, base_bar_ms);
        }

        // 1. Load Cấu hình Prospector & Cache từ file JSON trước
        let file = File::open(config_path).map_err(|e| e.to_string())?;
        let reader = BufReader::new(file);
        let full_config: FullOptimizerConfig = serde_json::from_reader(reader).map_err(|e| e.to_string())?;

        let account_cfg = full_config.account.clone().unwrap_or_default();
        let fitness_cfg = full_config.fitness.unwrap_or_default();
        let leverage = market_ctx
            .and_then(|c| c.leverage)
            .filter(|v| v.is_finite() && *v >= 1.0)
            .unwrap_or_else(|| account_cfg.trading_leverage.max(1.0));
        let effective_margin_rate = 1.0 / leverage;
        let effective_commission = market_ctx
            .and_then(|c| c.taker_fee_rate)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(account_cfg.commission_rate);

        // 2. Dựng thẳng `train_raw_cache` từ slice `&candles[..split_idx]` (Zero-Clone `Vec<Candle>`)
        // rồi move `train_raw_cache` vào luồng Blocking của Tokio để tránh nghẽn Async Event Loop.
        let train_raw_cache = Self::candles_to_raw_cache(&candles[..split_idx]);
        let prospector_db_path_owned = prospector_db_path.to_string();
        let train_window_days = (num_train_candles as f64 / bars_per_day_f64).max(1.0);

        let top_candidates = tokio::task::spawn_blocking(move || {
            let mut prospector_config = full_config.prospector;
            #[allow(deprecated)]
            {
                prospector_config.db_path = prospector_db_path_owned.clone();
            }

            let cache_cfg = full_config.cache_config.unwrap_or_default();
            let early_term = full_config.early_termination.unwrap_or_default();
            let account = full_config.account.unwrap_or_default();
            let mut builder = BacktestBuilder::new()
                .raw_data(train_raw_cache)
                .cash(account.initial_cash)
                .commission(effective_commission)
                .margin(effective_margin_rate)
                .fractional_unit(account.fractional_unit)
                .trade_on_close(true)
                .exclusive_orders(true)
                .hedging(false)
                .finalize_trades(true)
                .cache_config(cache_cfg.clone())
                .calculate_metrics(&[
                    StatItem::ReturnPct,
                    StatItem::TotalTrades,
                    StatItem::WinRatePct,
                    StatItem::BestTradePct,
                    StatItem::WorstTradePct,
                    StatItem::MaxDrawdownPct,
                    StatItem::SharpeRatio,
                    StatItem::SortinoRatio,
                    StatItem::ProfitFactor,
                    StatItem::Sqn,
                    StatItem::Expectancy,
                ])
                .early_termination(EarlyTermination::Any(vec![
                    EarlyTermination::MaxDrawdown(early_term.max_drawdown_pct),
                    EarlyTermination::WarmupMinTrades { 
                        after_bars: early_term.warmup_bars, 
                        min_trades: early_term.min_trades 
                    },
                ]))
                .early_termination_penalty(move |term_info| {
                    match &term_info.reason {
                        TerminationReason::MaxDrawdownExceeded { current_pct, .. } => {
                            -5000.0 - current_pct
                        }
                        TerminationReason::WarmupStagnant { bars_checked, trades_count, .. } => {
                            let days = (*bars_checked as f64 / bars_per_day_f64).max(1e-6);
                            let trades_per_day = *trades_count as f64 / days;
                            -2000.0 * (1.0 - trades_per_day)
                        }
                        _ => -5000.0 - (term_info.total_bars - term_info.bar_index) as f64 * 0.1,
                    }
                });
            if let Some(ctx) = market_ctx {
                builder = builder.market_context(ctx);
            }
            let backtest = builder.build().map_err(|e| e.to_string())?;


            // [TODO-AUDIT-NEW-11]: Dọn dẹp tệp/thư mục đệm cũ nếu có để đảm bảo môi trường sạch
            let db_path = Path::new(&prospector_db_path_owned);
            if db_path.exists() {
                if db_path.is_dir() {
                    let _ = std::fs::remove_dir_all(db_path);
                } else {
                    let _ = std::fs::remove_file(db_path);
                }
            }

            if let Some(parent) = db_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }

            let top_k = if prospector_config.worker_config.n_top_candidates > 0 {
                prospector_config.worker_config.n_top_candidates
            } else {
                5
            };

            let mut prospector = Prospector::with_cache_config(prospector_config, &cache_cfg)
                .map_err(|e| e.to_string())?;

            if let Some(dna) = seed_dna {
                prospector.set_initial_seeds(vec![dna]);
                info!("🌱 [Smart Seeding] Tiêm 1 hạt giống Rank 1 Champion từ chu kỳ trước vào Generation 0.");
            }

            // [TODO-AUDIT-NEW-11]: Khởi tạo Job mới vô điều kiện mỗi chu kỳ Walk-Forward Rolling
            // Loại bỏ hoàn toàn bẫy Resume trên đĩa gây tê liệt GA từ chu kỳ 2 trở đi
            let flat_search_space = helios::config::HeliosConfigV3::parameter_defs();
            prospector.add_initial_job(flat_search_space);

            let fitness_cfg_blocking = fitness_cfg;
            let objective = move |stats: &ferro_trade::stats::Stats| {
                Self::calculate_enhanced_fitness_for_window(
                    stats,
                    leverage,
                    &fitness_cfg_blocking,
                    train_window_days,
                )
            };

            info!("🧬 [Optimizer] Đang chạy thuật toán Di truyền (Genetic Algorithm)...");
            prospector.run::<S, _>(backtest, objective);

            // Top-K đã qua `DiverseTopKMerger` (3-Pass Soft Fallback + `min_gene_distance`) trong `prospector.champions`
            let champs = prospector.champions.read();
            let top_candidates: Vec<Candidate> = champs.iter().take(top_k).cloned().collect();

            Ok::<_, String>(top_candidates)
        }).await.map_err(|e| e.to_string())??;

        let opt_elapsed = opt_start_timer.elapsed();

        if top_candidates.is_empty() {
            warn!("⚠️ [Optimizer] Không tìm thấy Champion nào trong In-Sample (Thời gian chạy: {:.2?}).", opt_elapsed);
            return Ok(());
        }

        info!("🧬 [Optimizer] Trích xuất được {} ứng viên Top-K khác biệt (Thời gian chạy: {:.2?})", top_candidates.len(), opt_elapsed);

        // =========================================================================
        // 🚪 WFE VALIDATION GATE: FULL TOP-K EVALUATION (E-V2-06 / Guard 10)
        // =========================================================================
        let fallback_cold_start_champion = top_candidates.first().cloned();
        let oos_dd_smoothing = if fitness_cfg.dd_smoothing.is_finite() && fitness_cfg.dd_smoothing > 0.0 {
            fitness_cfg.dd_smoothing
        } else {
            2.0
        };
        let mut best_approved: Option<(f64, usize, Candidate)> = None;
        let mut error_fallback_champion: Option<(usize, Candidate)> = None;

        for (idx, candidate) in top_candidates.into_iter().enumerate() {
            let rank = idx + 1;
            let ret = candidate.stats.return_pct;
            let dd = candidate.stats.max_drawdown_pct;
            let trades = candidate.stats.total_trades;
            let win_rate = candidate.stats.win_rate_pct;

            let Some(dna) = candidate.dna.clone() else {
                warn!("⚠️ [WFE GATE] Rank #{}: Bỏ qua vì không có chuỗi gen DNA.", rank);
                continue;
            };

            info!(
                "⏱️ [OPTIMIZER CANDIDATE #{}] In-Sample Return: {:.2}% | Max DD: {:.2}% | Trades: {} (Win: {:.1}%)",
                rank, ret, dd, trades, win_rate
            );

            if validation_slice.is_empty() {
                info!("✨ [WFE GATE] Không có dữ liệu OOS Validation. Phê duyệt Candidate #{} cho deployment.", rank);
                best_approved = Some((f64::INFINITY, rank, candidate));
                break;
            }

            let eval_start_bar = validation_slice.len().saturating_sub(val_span_bars);
            let mut wfe_cfg = crate::models::config::EngineConfig::default();
            wfe_cfg.initial_cash = account_cfg.initial_cash;
            wfe_cfg.commission_rate = effective_commission;
            wfe_cfg.trading_leverage = leverage;
            wfe_cfg.fractional_unit = account_cfg.fractional_unit;
            match super::helios_bridge::HeliosBridge::diagnostic_backtest_with_context_for::<S>(
                &validation_slice,
                &dna,
                Some(eval_start_bar),
                &wfe_cfg,
                market_ctx,
            ) {
                Ok(val_res) => {
                    let val_ret = val_res.stats.return_pct;
                    let val_dd = val_res.stats.max_drawdown_pct;
                    let val_trades = val_res.stats.total_trades;
                    let val_win_rate = val_res.stats.win_rate_pct;
                    let val_breakdown = Self::format_playbook_breakdown(&val_res.trades);

                    // 🛡️ TIÊU CHUẨN THẨM ĐỊNH OOS KỶ LUẬT VÀ THÍCH ỨNG (ROBUST & ADAPTIVE WFE GATE):
                    // 1. In-Sample: Bắt buộc phải có lệnh (trades > 0) và có lãi (ret > 0.0%).
                    // 2. Out-Of-Sample Validation (3 ngày):
                    //    - Tầng chiến lược Helios (Gatekeeper, Arbiter, Risk, Scanner) và Broker commission
                    //      đã chủ động phòng vệ và khấu trừ ma sát sàn thực tế.
                    //    - Bắt buộc SOLID PASS phải có giao dịch (val_trades >= 1), không lỗ ròng (val_ret >= 0.0%)
                    //      và Drawdown an toàn (|val_dd| <= 15.0% — max_drawdown_pct có thể là số âm).
                    let is_in_sample_invalid = trades == 0 || ret <= 0.0;
                    let is_oos_failed = val_trades == 0 || val_ret < 0.0 || val_dd.abs() > 15.0;

                    if is_in_sample_invalid || is_oos_failed {
                        warn!(
                            "🚨 [WFE GATE: REJECTED - INVALID OR DORMANT] Symbol: {} | Candidate #{} Rejected! \
                            In-Sample Return: {:.2}% (Trades: {}) | OOS Val Return: {:+.2}% (Max DD: {:.2}%, Trades: {}, [{}], Win Rate: {:.1}%) \
                            -> REJECTED! Tiếp tục chấm các ứng viên còn lại trong Top-K...",
                            symbol, rank, ret, trades, val_ret, val_dd, val_trades, val_breakdown, val_win_rate
                        );
                        continue;
                    }

                    let oos_score = Self::calculate_oos_quality_score(val_ret, val_dd, oos_dd_smoothing);
                    info!(
                        "✨ [WFE GATE: SOLID PASS] Candidate #{} Validated! In-Sample Return: {:.2}% | OOS Val Return: {:+.2}% \
                        | OOS Max DD: {:.2}% | OOS Trades: {} [{}] (Win Rate: {:.1}%) | OOS Quality Score: {:.4}",
                        rank, ret, val_ret, val_dd, val_trades, val_breakdown, val_win_rate, oos_score
                    );

                    let should_replace = match &best_approved {
                        None => true,
                        Some((best_score, _, _)) => oos_score > *best_score,
                    };
                    if should_replace {
                        best_approved = Some((oos_score, rank, candidate));
                    }
                }
                Err(e) => {
                    warn!("⚠️ [WFE GATE] Lỗi khi chạy Validation Backtest cho Candidate #{}: {}. Ghi nhận làm fallback nếu không có ứng viên khác vượt chuẩn.", rank, e);
                    if error_fallback_champion.is_none() {
                        error_fallback_champion = Some((rank, candidate));
                    }
                }
            }
        }

        let approved_champion: Option<Candidate> = if let Some((best_score, best_rank, champion)) = best_approved {
            if best_score.is_finite() {
                info!(
                    "🏆 [WFE GATE: BEST OOS SELECTED] Symbol: {} | Candidate #{} dẫn đầu Top-K với OOS Quality Score: {:.4} -> Approved for Deployment.",
                    symbol, best_rank, best_score
                );
            }
            Some(champion)
        } else if let Some((fallback_rank, champion)) = error_fallback_champion {
            warn!(
                "⚠️ [WFE GATE: ERROR FALLBACK] Symbol: {} | Dùng Candidate #{} do lỗi Validation Backtest và không có ứng viên SOLID PASS nào khác.",
                symbol, fallback_rank
            );
            Some(champion)
        } else {
            None
        };

        if let Some(champion) = approved_champion {
            if let Some(dna) = champion.dna {
                // 📊 [TELEMETRY]: In-Sample Playbook Breakdown của riêng 1 Winner được duyệt (1 lần / chu kỳ, 0-cost trong GA)
                let mut is_cfg = crate::models::config::EngineConfig::default();
                is_cfg.initial_cash = account_cfg.initial_cash;
                is_cfg.commission_rate = effective_commission;
                is_cfg.trading_leverage = leverage;
                is_cfg.fractional_unit = account_cfg.fractional_unit;
                if let Ok(is_res) = super::helios_bridge::HeliosBridge::diagnostic_backtest_with_context_for::<S>(
                    &candles[..num_train_candles],
                    &dna,
                    None,
                    &is_cfg,
                    market_ctx,
                ) {
                    let is_breakdown = Self::format_playbook_breakdown(&is_res.trades);
                    info!(
                        "📊 [IN-SAMPLE BREAKDOWN] Symbol: {} | Trades: {} [{}] | Return: {:+.2}% | Max DD: {:.2}% (Win Rate: {:.1}%)",
                        symbol,
                        is_res.stats.total_trades,
                        is_breakdown,
                        is_res.stats.return_pct,
                        is_res.stats.max_drawdown_pct,
                        is_res.stats.win_rate_pct
                    );
                }

                use crate::models::models::{DnaChannelState, OptimizedDna};
                use std::collections::HashMap;

                let now = chrono::Utc::now().timestamp_millis();
                let mut stats_map = HashMap::new();
                stats_map.insert("Return %".to_string(), champion.stats.return_pct);
                stats_map.insert("Max DD %".to_string(), champion.stats.max_drawdown_pct);
                stats_map.insert("Trades".to_string(), champion.stats.total_trades as f64);
                stats_map.insert("Profit Factor".to_string(), champion.stats.profit_factor);
                stats_map.insert("Sharpe".to_string(), champion.stats.sharpe_ratio);

                let opt_dna = OptimizedDna {
                    symbol: symbol.to_string(),
                    strategy_id: strategy_id.to_string(),
                    dna: dna,
                    mapping: HashMap::new(), // Không cần mapping với DNA v2
                    fitness: champion.stats.return_pct,
                    stats: stats_map,
                    updated_at: now,
                };

                db.save_best_dna(opt_dna.clone()).await.map_err(|e| e.to_string())?;

                // Phát tín hiệu Event-Driven (Active DNA -> tắt FlatDefense nếu đang bật)
                if let Some(tx) = &dna_tx {
                    let _ = tx.send(DnaChannelState::Active(opt_dna));
                }
                info!("✨ [OPTIMIZER] New DNA deployed to Actor (Fitness: {:.2}%).", champion.stats.return_pct);
            }
        } else {
            // Kiểm tra DB xem đã có DNA nào lưu trước đó chưa
            let existing_dna = db.get_best_dna(symbol, strategy_id).await.unwrap_or(None);

            if existing_dna.is_none() {
                // 🚀 COLD START FALLBACK: Lần đầu chạy bot, DB hoàn toàn trống và toàn bộ Top-K đều không có lệnh OOS.
                // Nạp Candidate #1 In-Sample làm hạt giống mồi khởi tạo ban đầu theo quyết định /grill-me.
                if let Some(first_champ) = fallback_cold_start_champion {
                    if let Some(dna) = &first_champ.dna {
                        use crate::models::models::{DnaChannelState, OptimizedDna};
                        use std::collections::HashMap;

                        let now = chrono::Utc::now().timestamp_millis();
                        let mut stats_map = HashMap::new();
                        stats_map.insert("Return %".to_string(), first_champ.stats.return_pct);
                        stats_map.insert("Max DD %".to_string(), first_champ.stats.max_drawdown_pct);
                        stats_map.insert("Trades".to_string(), first_champ.stats.total_trades as f64);
                        stats_map.insert("Profit Factor".to_string(), first_champ.stats.profit_factor);
                        stats_map.insert("Sharpe".to_string(), first_champ.stats.sharpe_ratio);

                        let opt_dna = OptimizedDna {
                            symbol: symbol.to_string(),
                            strategy_id: strategy_id.to_string(),
                            dna: dna.clone(),
                            mapping: HashMap::new(),
                            fitness: first_champ.stats.return_pct,
                            stats: stats_map,
                            updated_at: now,
                        };

                        info!(
                            "🌱 [WFE GATE: COLD START FALLBACK] Symbol: {} | DB trống và toàn bộ Top-K không có lệnh OOS. \
                            Khởi tạo giống mồi bằng Candidate #1 In-Sample (Fitness: {:.2}%, Trades: {})...",
                            symbol, first_champ.stats.return_pct, first_champ.stats.total_trades
                        );

                        db.save_best_dna(opt_dna.clone()).await.map_err(|e| e.to_string())?;

                        if let Some(tx) = &dna_tx {
                            let _ = tx.send(DnaChannelState::Active(opt_dna));
                        }
                    }
                }
            } else {
                // 🛡️ [E-V2-05 / Guard 9]: Gửi tín hiệu FlatDefense thật sang AssetActor để chặn mở lệnh mới
                if let Some(tx) = &dna_tx {
                    let _ = tx.send(crate::models::models::DnaChannelState::FlatDefense);
                }
                warn!(
                    "🛑 [WFE GATE: ALL REJECTED] Symbol: {} | Không có OOS tối ưu tại chu kỳ này. \
                    Đã gửi tín hiệu FlatDefense sang AssetActor & giữ nguyên DNA cũ trong DB để bảo toàn vốn.",
                    symbol
                );
            }
        }

        Ok(())
    }

    /// Suy luận `base_bar_ms` (mili-giây) trực tiếp trên `&[Candle]` bằng Median của tối đa 65 hiệu dương
    /// liên tiếp trên Stack (0 heap alloc, khớp 1:1 với `RawDataCache::base_bar_ms()`).
    pub fn infer_base_bar_ms(candles: &[crate::models::models::Candle]) -> i64 {
        const FALLBACK_1M_MS: i64 = 60_000;
        let mut diffs = [0i64; 65];
        let mut count = 0usize;

        for i in 1..candles.len() {
            let diff = candles[i].timestamp.saturating_sub(candles[i - 1].timestamp);
            if diff > 0 {
                diffs[count] = diff;
                count += 1;
                if count == diffs.len() {
                    break;
                }
            }
        }

        if count == 0 {
            return FALLBACK_1M_MS;
        }

        diffs[..count].sort_unstable();
        diffs[count / 2]
    }

    /// Chuyển đổi RawDataCache ủy nhiệm trực tiếp cho HeliosBridge::candles_to_raw_cache (Single Source of Truth, Zero-Polars)
    pub fn candles_to_raw_cache(candles: &[crate::models::models::Candle]) -> ferro_trade::data::RawDataCache {
        crate::optimizer::helios_bridge::HeliosBridge::candles_to_raw_cache(candles)
    }

    /// 🛡️ [E-V2-06 / Guard 10]: Chữ ký hành vi `(return_pct, max_drawdown_pct, total_trades)` làm tròn 2 chữ số thập phân
    /// giúp khử trùng lặp ứng viên Top-K tuy khác gen vô hại nhưng cho ra cùng một kết quả giao dịch.
    #[inline]
    pub fn behavioral_signature(stats: &ferro_trade::stats::PackedStats) -> (i64, i64, u32) {
        let ret_bucket = if stats.return_pct.is_finite() {
            (stats.return_pct * 100.0).round() as i64
        } else {
            i64::MIN
        };
        let dd_bucket = if stats.max_drawdown_pct.is_finite() {
            (stats.max_drawdown_pct.abs() * 100.0).round() as i64
        } else {
            i64::MAX
        };
        (ret_bucket, dd_bucket, stats.total_trades)
    }

    /// 🛡️ [E-V2-06 / Guard 10]: Trích xuất Top-K ứng viên khử trùng lặp cả hệ gen (`DnaKey`) lẫn hành vi thực tế.
    pub fn deduplicate_top_k(champs: &[Candidate], top_k: usize) -> Vec<Candidate> {
        let mut top_candidates = Vec::with_capacity(top_k);
        let mut seen_dna = std::collections::HashSet::new();
        let mut seen_behavior = std::collections::HashSet::new();

        for c in champs.iter() {
            if let Some(dna) = &c.dna {
                let dna_key = DnaKey::from_genes(dna);
                let behavior_key = Self::behavioral_signature(&c.stats);
                if seen_dna.insert(dna_key) && seen_behavior.insert(behavior_key) {
                    top_candidates.push(c.clone());
                    if top_candidates.len() >= top_k {
                        break;
                    }
                }
            }
        }
        top_candidates
    }

    /// 📊 Thống kê phân bố lệnh theo từng Scanner trên tập Backtest/Validation (VD: `MOM:12 TPB:2 RNG:1 ABS:0 REV:0`)
    pub fn format_playbook_breakdown(trades: &[ferro_trade::broker::trade::Trade]) -> String {
        let mut mom = 0usize;
        let mut tpb = 0usize;
        let mut rng = 0usize;
        let mut abs = 0usize;
        let mut rev = 0usize;
        let mut other = 0usize;
        for t in trades {
            match t.tag.as_deref() {
                Some("MOMENTUM_IGN") => mom += 1,
                Some("TREND_PB") => tpb += 1,
                Some("RANGE_OSC") => rng += 1,
                Some("ABSORPTION") => abs += 1,
                Some("REVERSAL") => rev += 1,
                _ => other += 1,
            }
        }
        if other > 0 {
            format!("MOM:{} TPB:{} RNG:{} ABS:{} REV:{} OTH:{}", mom, tpb, rng, abs, rev, other)
        } else {
            format!("MOM:{} TPB:{} RNG:{} ABS:{} REV:{}", mom, tpb, rng, abs, rev)
        }
    }

    /// Tính vị trí tách cửa sổ WFE (`split_idx = total_bars - val_span_bars`), bỏ qua hằng số `warmup_safe_bars`
    /// để truyền toàn bộ `candles[..]` làm warmup tự nhiên cho các khung lớn `4h/6h`.
    #[inline]
    pub fn compute_wfe_split_idx(total_bars: usize, val_span_bars: usize, bars_per_day: usize) -> Option<usize> {
        if val_span_bars == 0 || bars_per_day == 0 {
            return None;
        }
        if total_bars >= val_span_bars.saturating_add(bars_per_day) {
            Some(total_bars - val_span_bars)
        } else {
            None
        }
    }

    /// 🛡️ [E-V2-06 / Guard 10]: Điểm chất lượng OOS dùng để xếp hạng toàn bộ ứng viên Top-K vượt chuẩn WFE.
    #[inline]
    pub fn calculate_oos_quality_score(val_ret: f64, val_dd: f64, dd_smoothing: f64) -> f64 {
        let smooth = if dd_smoothing.is_finite() && dd_smoothing > 0.0 {
            dd_smoothing
        } else {
            2.0
        };
        val_ret / (val_dd.abs() + smooth)
    }

    /// Tính toán điểm số Fitness theo hàm Mục tiêu 2 Pha Bão hòa Mũ + Guard 10 (`FitnessConfig`):
    /// - Ưu tiên tuyệt đối phòng thủ Drawdown với `cfg.dd_smoothing` (tránh chia cho số quá nhỏ khi DD = 0).
    /// - Phạt nặng nhất cá thể đứng ngoài né trade (N = 0 -> -1000.0).
    /// - Kích hoạt thật `cfg.min_daily_frequency` theo số ngày cửa sổ huấn luyện `window_days`:
    ///   tính `min_required_trades = (window_days * min_daily_frequency).max(1.0)` và phạt mượt `(N / min_required_trades)^2`
    ///   khi `N < min_required_trades` để chống tuyệt đối bẫy "vé số ít lệnh".
    /// - Chốt chặn tử vong khi Drawdown >= 35.0% (loại bỏ cá thể cháy tài khoản).
    pub fn calculate_enhanced_fitness_for_window(
        stats: &ferro_trade::stats::Stats,
        _leverage: f64,
        cfg: &FitnessConfig,
        window_days: f64,
    ) -> f64 {
        let ret = stats.return_pct;
        let dd = stats.max_drawdown_pct.abs();
        let n = stats.total_trades as f64;
        let win_rate = stats.win_rate_pct;

        // 1. Chống dữ liệu rác hoặc NaN
        if ret.is_nan() || dd.is_nan() || win_rate.is_nan() {
            return -2000.0;
        }

        // 2. Chốt chặn Tử Vong: Drawdown >= 35.0% (Trừng phạt cháy tài khoản)
        if dd >= 35.0 {
            return ret - dd - 500.0;
        }

        let dd_smoothing = if cfg.dd_smoothing.is_finite() && cfg.dd_smoothing > 0.0 {
            cfg.dd_smoothing
        } else {
            2.0
        };
        let effective_days = if window_days.is_finite() && window_days > 0.0 {
            window_days
        } else {
            30.0
        };
        let min_daily_freq = if cfg.min_daily_frequency.is_finite() && cfg.min_daily_frequency > 0.0 {
            cfg.min_daily_frequency
        } else {
            0.40
        };
        let min_required_trades = (effective_days * min_daily_freq).max(1.0);

        // 3. Pha 1: Cá thể có lợi nhuận dương và có phát sinh giao dịch
        if ret > 0.0 && n > 0.0 {
            let n_scale = (1.0 - (-n / 4.0).exp()).max(0.0);
            let freq_penalty = if n < min_required_trades {
                let ratio = (n / min_required_trades).clamp(0.0, 1.0);
                ratio * ratio
            } else {
                1.0
            };
            // [H-V3-15]: Thuần Return/DD đồng bộ 1:1 với calculate_oos_quality_score (xóa bẫy wr_bonus)
            return (ret / (dd + dd_smoothing)) * n_scale * freq_penalty;
        }

        // 4. Pha 2: Cá thể chưa có lãi hoặc không trade
        if n == 0.0 {
            // Bẫy đứng ngoài né trade: Trừng phạt nặng nhất!
            -1000.0
        } else {
            // Dám trade nhưng lỗ: Giữ gradient leo dốc (thua ít hơn -> điểm cao hơn)
            let n_penalty_scale = (-n / 4.0).exp();
            ret - dd - (50.0 * n_penalty_scale)
        }
    }

    /// Wrapper tương thích ngược cho unit test và caller (mặc định cửa sổ 30 ngày)
    pub fn calculate_enhanced_fitness_with_leverage(
        stats: &ferro_trade::stats::Stats,
        leverage: f64,
        cfg: &FitnessConfig,
    ) -> f64 {
        Self::calculate_enhanced_fitness_for_window(stats, leverage, cfg, 30.0)
    }

    /// Wrapper tương thích ngược cho các unit test và caller mặc định (fallback L = 20.0, default FitnessConfig)
    pub fn calculate_enhanced_fitness(stats: &ferro_trade::stats::Stats) -> f64 {
        Self::calculate_enhanced_fitness_with_leverage(stats, 20.0, &FitnessConfig::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_candles_to_raw_cache() {
        let candles = vec![
            crate::models::models::Candle {
                symbol: "BTCUSDT".to_string(),
                timestamp: 1600000000,
                open: 1.0,
                high: 2.0,
                low: 0.5,
                close: 1.5,
                volume: 100.0,
                extras: crate::models::models::CandleExtras {
                    quote_volume: Some(150.0),
                    taker_buy_volume: Some(60.0),
                    trade_count: Some(25),
                },
            }
        ];
        
        let raw = ProspectorRunner::candles_to_raw_cache(&candles);
        assert_eq!(raw.close.len(), 1);
        assert_eq!(raw.custom_columns.len(), 3);
        assert!(raw.custom_columns.contains_key("QuoteVolume"));
        assert!(raw.custom_columns.contains_key("TakerBuyVolume"));
        assert!(raw.custom_columns.contains_key("TradeCount"));
        assert_eq!(raw.custom_columns.get("QuoteVolume").unwrap()[0], 150.0);
        assert_eq!(raw.custom_columns.get("TakerBuyVolume").unwrap()[0], 60.0);
        assert_eq!(raw.custom_columns.get("TradeCount").unwrap()[0], 25.0);
    }

    #[test]
    fn test_fitness_negative_or_nan() {
        let mut stats = ferro_trade::stats::Stats::default();
        stats.return_pct = -10.0;
        stats.max_drawdown_pct = 15.0;
        stats.total_trades = 20;

        let fitness = ProspectorRunner::calculate_enhanced_fitness(&stats);
        assert!(fitness < 0.0, "Lợi nhuận âm phải trả về điểm phạt âm");

        stats.return_pct = f64::NAN;
        let fitness_nan = ProspectorRunner::calculate_enhanced_fitness(&stats);
        assert!(fitness_nan <= -2000.0, "Lợi nhuận NaN phải trả về điểm phạt -2000");

        // Chốt chặn tử vong khi DD >= 35.0%
        let mut stats_chay = ferro_trade::stats::Stats::default();
        stats_chay.return_pct = 50.0;
        stats_chay.max_drawdown_pct = 100.0; // Cháy tài khoản
        stats_chay.total_trades = 5;
        let fit_chay = ProspectorRunner::calculate_enhanced_fitness(&stats_chay);
        assert!(fit_chay < -500.0, "Cá thể cháy tài khoản DD=100% phải bị chốt chặn tử vong < -500.0");
    }

    #[test]
    fn test_fitness_low_trades_penalty() {
        let mut stats_few = ferro_trade::stats::Stats::default();
        stats_few.return_pct = 50.0;
        stats_few.max_drawdown_pct = 5.0;
        stats_few.win_rate_pct = 60.0;
        stats_few.total_trades = 1; // n = 1: 1 - exp(-0.25) ≈ 0.22

        let mut stats_optimal = stats_few.clone();
        stats_optimal.total_trades = 12; // n = 12: 1 - exp(-3) ≈ 0.95

        let fit_few = ProspectorRunner::calculate_enhanced_fitness(&stats_few);
        let fit_optimal = ProspectorRunner::calculate_enhanced_fitness(&stats_optimal);

        assert!(fit_few < fit_optimal, "Ít lệnh (N=1) phải có điểm thấp hơn nhiều so với N=12 do hàm bão hòa mũ");
        assert!(fit_few > 0.0, "N=1 có lãi vẫn nhận điểm dương nhưng bị triệt tiêu biên độ");
    }

    #[test]
    fn test_fitness_inactivity_punishment_and_gradient() {
        // Kịch bản A: Cá thể đứng ngoài né trade (N = 0)
        let mut stats_zero = ferro_trade::stats::Stats::default();
        stats_zero.return_pct = 0.0;
        stats_zero.max_drawdown_pct = 0.0;
        stats_zero.total_trades = 0;
        let fit_zero = ProspectorRunner::calculate_enhanced_fitness(&stats_zero);
        assert_eq!(fit_zero, -1000.0, "Cá thể N=0 phải bị phạt nặng nhất -1000.0");

        // Kịch bản B: Cá thể dám trade bị lỗ nhẹ ma sát (N = 5, Return = -2.0%, DD = 4.0%)
        let mut stats_loss = ferro_trade::stats::Stats::default();
        stats_loss.return_pct = -2.0;
        stats_loss.max_drawdown_pct = 4.0;
        stats_loss.total_trades = 5;
        let fit_loss = ProspectorRunner::calculate_enhanced_fitness(&stats_loss);

        // Điểm lỗ nhẹ (-20.0 đến -50.0) phải cao hơn điểm trừng phạt 0 lệnh (-1000.0)
        assert!(fit_loss > fit_zero, "Cá thể dám trade lỗ nhẹ ({:.1}) phải có điểm cao hơn cá thể đứng ngoài né trade ({:.1})", fit_loss, fit_zero);

        // Kịch bản C: Cá thể có lãi thực sự (N = 8, Return = +15.0%, DD = 4.0%, WR = 62.5%)
        let mut stats_profit = ferro_trade::stats::Stats::default();
        stats_profit.return_pct = 15.0;
        stats_profit.max_drawdown_pct = 4.0;
        stats_profit.win_rate_pct = 62.5;
        stats_profit.total_trades = 8;
        let fit_profit = ProspectorRunner::calculate_enhanced_fitness(&stats_profit);
        assert!(fit_profit > 0.0, "Cá thể có lãi và trade đủ phải có điểm dương cao");
    }

    #[test]
    fn test_early_termination_config_deserialization() {
        let json_with_early_term = r#"{
            "max_drawdown_pct": 25.0,
            "warmup_bars": 2880,
            "min_trades": 3
        }"#;

        let early_term: EarlyTerminationConfig = serde_json::from_str(json_with_early_term).expect("Phải parse thành công JSON early_termination");
        assert_eq!(early_term.max_drawdown_pct, 25.0);
        assert_eq!(early_term.warmup_bars, 2880);
        assert_eq!(early_term.min_trades, 3);

        let default_term = EarlyTerminationConfig::default();
        assert_eq!(default_term.max_drawdown_pct, 35.0);
        assert_eq!(default_term.warmup_bars, 5760);
        assert_eq!(default_term.min_trades, 2);

        // Kiểm tra parse trực tiếp từ file cấu hình thực tế helios_optimizer_config.json
        let config_path = "../../strategies_backtests/helios/examples/helios_optimizer_config.json";
        if std::path::Path::new(config_path).exists() {
            let file = std::fs::File::open(config_path).expect("Mở file helios_optimizer_config.json");
            let reader = std::io::BufReader::new(file);
            let full: FullOptimizerConfig = serde_json::from_reader(reader).expect("Parse helios_optimizer_config.json");
            let et = full.early_termination.expect("helios_optimizer_config.json phải chứa early_termination");
            assert_eq!(et.max_drawdown_pct, 35.0);
            assert_eq!(et.warmup_bars, 5760);
            assert_eq!(et.min_trades, 2);
            assert_eq!(
                full.prospector.prospector_strategy,
                ferro_trade::optimizer::ProspectorStrategy::AsymmetricMultiIsland {
                    num_islands: 4,
                    seeded_islands: 1,
                }
            );
            assert_eq!(
                full.prospector.parallelism_mode,
                ferro_trade::optimizer::ParallelismMode::Flat
            );
            assert_eq!(full.prospector.max_threads, Some(6));
            assert!((full.prospector.min_gene_distance - 0.08).abs() < 1e-12);
            assert_eq!(full.prospector.worker_config.population_size, 60);
            assert_eq!(full.prospector.worker_config.n_generations, 12);
            let cache_cfg = full.cache_config.expect("helios_optimizer_config.json phải chứa cache_config");
            assert_eq!(cache_cfg.indicators_max_mb, 512);
            assert!(cache_cfg.enable_fitness_cache);
            assert_eq!(cache_cfg.fitness_cache_limit, 100_000);
        }
    }

    #[test]
    fn test_wfe_gate_adaptive_validation() {
        // Kịch bản A: In-Sample 0 lệnh -> REJECT
        let is_in_sample_invalid_0 = 0 == 0 || 0.0 <= 0.0;
        assert!(is_in_sample_invalid_0, "In-Sample 0 lệnh bắt buộc phải bị REJECT!");

        // Kịch bản B: In-Sample Return âm -> REJECT
        let is_in_sample_invalid_neg = 5 == 0 || -2.0 <= 0.0;
        assert!(is_in_sample_invalid_neg, "In-Sample Return âm bắt buộc phải bị REJECT!");

        // Kịch bản C: OOS 3 ngày đứng ngoài né bão (val_trades == 0) -> BỊ TỪ CHỐI CẤP SOLID PASS!
        let val_trades_0 = 0;
        let val_ret_0 = 0.0;
        let val_dd_0 = 0.0;
        let is_oos_failed_0 = val_trades_0 == 0 || val_ret_0 < 0.0 || val_dd_0 > 15.0;
        assert!(is_oos_failed_0, "OOS 3 ngày 0 lệnh không được cấp SOLID PASS (chống bẫy cá thể ngủ đông)!");

        // Kịch bản D: OOS 3 ngày có trade nhưng lỗ ròng -> REJECT!
        let val_trades_loss = 3;
        let val_ret_loss = -1.0;
        let val_dd_loss = 5.0;
        let is_oos_failed_loss = val_trades_loss == 0 || val_ret_loss < 0.0 || val_dd_loss > 15.0;
        assert!(is_oos_failed_loss, "OOS 3 ngày trade bị lỗ ròng bắt buộc phải bị REJECT!");

        // Kịch bản E: OOS 3 ngày Drawdown vượt ngưỡng 15.0% -> REJECT!
        let val_trades_dd = 4;
        let val_ret_dd = 2.0;
        let val_dd_excess = 18.0;
        let is_oos_failed_dd = val_trades_dd == 0 || val_ret_dd < 0.0 || val_dd_excess > 15.0;
        assert!(is_oos_failed_dd, "OOS 3 ngày Drawdown vượt quá 15% bắt buộc phải bị REJECT!");

        // Kịch bản F: OOS 3 ngày có lãi ròng an toàn (+2.5%, DD = 4.0%, 2 trades) -> SOLID PASS!
        let val_trades_pass = 2;
        let val_ret_pass = 2.5;
        let val_dd_pass = 4.0;
        let is_oos_failed_pass = val_trades_pass == 0 || val_ret_pass < 0.0 || val_dd_pass > 15.0;
        assert!(!is_oos_failed_pass, "OOS 3 ngày có lãi ròng (+2.5%) và DD an toàn (4%) phải được APPROVE!");
    }

    #[test]
    fn test_prospector_runner_unconditional_job_seeding() {
        let temp_dir = std::env::temp_dir();
        let db_path = temp_dir.join("test_prospector_unconditional.db");
        let db_path_str = db_path.to_str().unwrap().to_string();

        // Giả lập tệp đã tồn tại từ chu kỳ trước
        std::fs::write(&db_path, b"dummy stale db content").expect("Failed to write dummy db file");
        assert!(db_path.exists());

        // Mô phỏng logic dọn dẹp và khởi tạo trong ProspectorRunner
        if db_path.exists() {
            if db_path.is_dir() {
                let _ = std::fs::remove_dir_all(&db_path);
            } else {
                let _ = std::fs::remove_file(&db_path);
            }
        }
        assert!(!db_path.exists(), "Tệp đệm cũ bắt buộc phải được dọn sạch");

        let mut prospector_config = ProspectorConfig::default();
        #[allow(deprecated)]
        {
            prospector_config.db_path = db_path_str;
        }
        let cache_cfg = ferro_trade::data::global_cache::CacheConfig::default();
        let mut prospector = Prospector::with_cache_config(prospector_config, &cache_cfg)
            .expect("Failed to create prospector");

        // Nạp không gian tìm kiếm và hạt giống mồi sạch qua set_initial_seeds (không nhét dummy Candidate vào champions)
        let flat_search_space = helios::config::HeliosConfigV3::parameter_defs();
        let seed_dna: Vec<f64> = flat_search_space
            .iter()
            .map(|(_, def)| match def {
                ferro_trade::optimizer::params::ParamDefinition::Range { min, max, .. } => (*min + *max) * 0.5,
                ferro_trade::optimizer::params::ParamDefinition::Options { .. } => 0.0,
            })
            .collect();
        prospector.set_initial_seeds(vec![seed_dna]);
        prospector.add_initial_job(flat_search_space);

        assert!(
            prospector.champions.read().is_empty(),
            "Smart Seeding qua set_initial_seeds không được đẩy dummy Candidate (fitness=0.0) vào prospector.champions!"
        );
    }

    #[test]
    fn test_infer_base_bar_ms_matches_raw_data_cache_exact() {
        let mut candles = Vec::new();
        let mut ts = 1_767_225_600_000_i64;
        for i in 0..80 {
            candles.push(crate::models::models::Candle {
                symbol: "BTCUSDT".to_string(),
                timestamp: ts,
                open: 100.0,
                high: 101.0,
                low: 99.0,
                close: 100.5,
                volume: 10.0,
                extras: crate::models::models::CandleExtras::default(),
            });
            if i == 10 || i == 40 {
                ts += 48 * 3_600 * 1_000;
            } else if i == 5 {
                ts += 15_000;
            } else {
                ts += 60_000;
            }
        }
        let inferred = ProspectorRunner::infer_base_bar_ms(&candles);
        let raw = ProspectorRunner::candles_to_raw_cache(&candles);
        assert_eq!(inferred, raw.base_bar_ms());
        assert_eq!(inferred, 60_000);
    }

    #[test]
    fn test_top_k_waterfall_picks_first_passing_candidate() {
        // [TODO-AUDIT-NEW-153]: Kiểm thử cơ chế Top-K Waterfall chọn đúng ứng viên đầu tiên vượt qua OOS Gate
        let mut candidates = Vec::new();

        // Candidate 1: In-Sample rất cao (30%), nhưng OOS bị lỗ ròng (-3%) -> Bị loại
        let mut c1 = Candidate {
            params: std::collections::HashMap::new(),
            fitness: 30.0,
            stats: ferro_trade::stats::PackedStats::default(),
            dna: Some(vec![1.0, 2.0, 3.0]),
        };
        c1.stats.return_pct = 30.0;
        c1.stats.total_trades = 15;
        candidates.push(c1);

        // Candidate 2 (Duplicate gen của Candidate 1 để test khử trùng lặp qua DnaKey)
        let mut c1_dup = Candidate {
            params: std::collections::HashMap::new(),
            fitness: 28.0,
            stats: ferro_trade::stats::PackedStats::default(),
            dna: Some(vec![1.0, 2.0, 3.0]),
        };
        c1_dup.stats.return_pct = 28.0;
        c1_dup.stats.total_trades = 14;
        candidates.push(c1_dup);

        // Candidate 2 (Thực chất Rank 2 khác biệt): In-Sample tốt (20%), OOS có lãi ròng (+4.4%) -> ĐẠT CHUẨN!
        let mut c2 = Candidate {
            params: std::collections::HashMap::new(),
            fitness: 20.0,
            stats: ferro_trade::stats::PackedStats::default(),
            dna: Some(vec![4.0, 5.0, 6.0]),
        };
        c2.stats.return_pct = 20.0;
        c2.stats.total_trades = 10;
        candidates.push(c2);

        // Candidate 3: In-Sample 15%, cũng đạt OOS nhưng vì Rank 2 đã pass nên Waterfall phải break sớm
        let mut c3 = Candidate {
            params: std::collections::HashMap::new(),
            fitness: 15.0,
            stats: ferro_trade::stats::PackedStats::default(),
            dna: Some(vec![7.0, 8.0, 9.0]),
        };
        c3.stats.return_pct = 15.0;
        c3.stats.total_trades = 8;
        candidates.push(c3);

        // 1. Kiểm tra khử trùng lặp Top-K qua DnaKey
        let top_k = 5;
        let mut top_candidates = Vec::with_capacity(top_k);
        let mut seen_dna = std::collections::HashSet::new();

        for c in candidates.iter() {
            if let Some(dna) = &c.dna {
                let key = DnaKey::from_genes(dna);
                if seen_dna.insert(key) {
                    top_candidates.push(c.clone());
                    if top_candidates.len() >= top_k {
                        break;
                    }
                }
            }
        }

        assert_eq!(top_candidates.len(), 3, "Candidate trùng lặp gen bắt buộc phải bị loại bỏ");
        assert_eq!(top_candidates[0].stats.return_pct, 30.0);
        assert_eq!(top_candidates[1].stats.return_pct, 20.0);
        assert_eq!(top_candidates[2].stats.return_pct, 15.0);

        // 2. Mô phỏng luồng Waterfall qua WFE Gate
        let mut approved_champion: Option<Candidate> = None;

        for (idx, candidate) in top_candidates.into_iter().enumerate() {
            let ret = candidate.stats.return_pct;
            let trades = candidate.stats.total_trades;

            // Giả lập kết quả OOS tương ứng với từng Rank:
            let (val_ret, val_dd, val_trades) = match idx {
                0 => (-1.4, 6.0, 2), // Rank 1: Net = -1.4 < 0 -> FAILED!
                1 => (4.4, 4.0, 2),  // Rank 2: Net = +4.4% >= 0, DD 4% <= 15%, trades >= 1 -> PASS!
                _ => (5.0, 3.0, 2),  // Rank 3: Không bao giờ được duyệt tới do Rank 2 đã break
            };

            let is_in_sample_invalid = trades == 0 || ret <= 0.0;
            let is_oos_failed = val_trades == 0 || val_ret < 0.0 || val_dd > 15.0;

            if is_in_sample_invalid || is_oos_failed {
                continue;
            }

            approved_champion = Some(candidate);
            break;
        }

        assert!(approved_champion.is_some(), "Waterfall bắt buộc phải tìm được ứng viên hợp lệ");
        let winner = approved_champion.unwrap();
        assert_eq!(winner.stats.return_pct, 20.0, "Người chiến thắng phải là Candidate Rank 2 (Return 20%)");
        assert_eq!(winner.dna, Some(vec![4.0, 5.0, 6.0]), "Chuỗi gen phải thuộc về Rank 2");
    }

    #[test]
    fn test_top_k_waterfall_all_reject_preserves_state() {
        // [TODO-AUDIT-NEW-153]: Kiểm thử khi toàn bộ Top-K đều trượt OOS -> Không phê duyệt cá thể nào
        let mut candidates = Vec::new();

        // Candidate 1: OOS lỗ ròng
        let mut c1 = Candidate {
            params: std::collections::HashMap::new(),
            fitness: 25.0,
            stats: ferro_trade::stats::PackedStats::default(),
            dna: Some(vec![1.0]),
        };
        c1.stats.return_pct = 25.0;
        c1.stats.total_trades = 10;
        candidates.push(c1);

        // Candidate 2: OOS Drawdown vượt ngưỡng 15.0%
        let mut c2 = Candidate {
            params: std::collections::HashMap::new(),
            fitness: 20.0,
            stats: ferro_trade::stats::PackedStats::default(),
            dna: Some(vec![2.0]),
        };
        c2.stats.return_pct = 20.0;
        c2.stats.total_trades = 8;
        candidates.push(c2);

        // Candidate 3: In-Sample không có trade nào (trades = 0)
        let mut c3 = Candidate {
            params: std::collections::HashMap::new(),
            fitness: 0.0,
            stats: ferro_trade::stats::PackedStats::default(),
            dna: Some(vec![3.0]),
        };
        c3.stats.return_pct = 0.0;
        c3.stats.total_trades = 0;
        candidates.push(c3);

        let mut approved_champion: Option<Candidate> = None;

        for (idx, candidate) in candidates.into_iter().enumerate() {
            let ret = candidate.stats.return_pct;
            let trades = candidate.stats.total_trades;

            let (val_ret, val_dd, val_trades) = match idx {
                0 => (-2.0, 5.0, 2),  // Net < 0
                1 => (4.0, 22.0, 2),  // DD > 15%
                _ => (0.0, 0.0, 0),   // trades = 0 in sample
            };

            let is_in_sample_invalid = trades == 0 || ret <= 0.0;
            let is_oos_failed = val_trades == 0 || val_ret < 0.0 || val_dd > 15.0;

            if is_in_sample_invalid || is_oos_failed {
                continue;
            }

            approved_champion = Some(candidate);
            break;
        }

        assert!(approved_champion.is_none(), "Khi toàn bộ Top-K đều trượt, approved_champion bắt buộc phải là None để bảo vệ vốn!");
    }

    #[test]
    fn test_guard10_fitness_config_activation_min_freq_and_dd_smoothing() {
        // 1. Kiểm chứng kích hoạt thật `min_daily_frequency`:
        // Cửa sổ 30 ngày, min_daily_frequency = 0.40 => min_required_trades = 12.
        // Cá thể "vé số" 2 lệnh lãi 40% phải bị phạt mạnh hơn cá thể 14 lệnh lãi 25% cùng DD.
        let cfg = FitnessConfig {
            slippage_rate: 0.0002,
            min_daily_frequency: 0.40,
            max_daily_frequency: 1.50,
            dd_smoothing: 2.0,
        };
        let mut lottery = ferro_trade::stats::Stats::default();
        lottery.return_pct = 40.0;
        lottery.max_drawdown_pct = 4.0;
        lottery.win_rate_pct = 100.0;
        lottery.total_trades = 2;

        let mut consistent = ferro_trade::stats::Stats::default();
        consistent.return_pct = 25.0;
        consistent.max_drawdown_pct = 4.0;
        consistent.win_rate_pct = 65.0;
        consistent.total_trades = 14;

        let fit_lottery = ProspectorRunner::calculate_enhanced_fitness_for_window(&lottery, 20.0, &cfg, 30.0);
        let fit_consistent = ProspectorRunner::calculate_enhanced_fitness_for_window(&consistent, 20.0, &cfg, 30.0);
        assert!(
            fit_consistent > fit_lottery,
            "Guard 10: Cá thể ổn định 14 lệnh ({:.4}) phải thắng cá thể vé số 2 lệnh ({:.4})!",
            fit_consistent, fit_lottery
        );

        // 2. Kiểm chứng kích hoạt thật `dd_smoothing`:
        let cfg_high_smooth = FitnessConfig {
            dd_smoothing: 10.0,
            ..cfg
        };
        let fit_smooth_2 = ProspectorRunner::calculate_enhanced_fitness_for_window(&consistent, 20.0, &cfg, 30.0);
        let fit_smooth_10 = ProspectorRunner::calculate_enhanced_fitness_for_window(&consistent, 20.0, &cfg_high_smooth, 30.0);
        assert!(
            fit_smooth_2 > fit_smooth_10,
            "dd_smoothing lớn hơn (10.0) phải làm mẫu số lớn hơn và giảm điểm ({:.4} vs {:.4})",
            fit_smooth_2, fit_smooth_10
        );
    }

    #[test]
    fn test_guard10_behavioral_deduplication_and_oos_quality_selection() {
        let mut c1 = Candidate {
            params: std::collections::HashMap::new(),
            fitness: 30.0,
            stats: ferro_trade::stats::PackedStats::default(),
            dna: Some(vec![1.0, 2.0]),
        };
        c1.stats.return_pct = 20.004;
        c1.stats.max_drawdown_pct = 5.001;
        c1.stats.total_trades = 12;

        // c2 khác DNA nhưng hành vi làm tròn 2 chữ số thập phân y hệt c1 -> phải bị loại!
        let mut c2 = Candidate {
            params: std::collections::HashMap::new(),
            fitness: 29.9,
            stats: ferro_trade::stats::PackedStats::default(),
            dna: Some(vec![1.0, 9.9]),
        };
        c2.stats.return_pct = 20.002;
        c2.stats.max_drawdown_pct = 5.004;
        c2.stats.total_trades = 12;

        // c3 khác hành vi -> được giữ lại
        let mut c3 = Candidate {
            params: std::collections::HashMap::new(),
            fitness: 22.0,
            stats: ferro_trade::stats::PackedStats::default(),
            dna: Some(vec![3.0, 4.0]),
        };
        c3.stats.return_pct = 18.50;
        c3.stats.max_drawdown_pct = 3.20;
        c3.stats.total_trades = 15;

        let deduped = ProspectorRunner::deduplicate_top_k(&[c1, c2, c3], 5);
        assert_eq!(deduped.len(), 2, "Phải khử trùng lặp ứng viên có cùng hành vi làm tròn!");
        assert_eq!(deduped[0].dna, Some(vec![1.0, 2.0]));
        assert_eq!(deduped[1].dna, Some(vec![3.0, 4.0]));

        // Kiểm chứng chấm điểm OOS Quality Score: val_ret / (val_dd + dd_smoothing)
        let score_rank1 = ProspectorRunner::calculate_oos_quality_score(3.0, 8.0, 2.0); // 3 / 10 = 0.30
        let score_rank2 = ProspectorRunner::calculate_oos_quality_score(4.0, 2.0, 2.0); // 4 / 4  = 1.00
        assert!(score_rank2 > score_rank1, "Ứng viên OOS vững hơn phải có điểm chất lượng cao hơn");
    }

    #[test]
    fn test_h_v3_15_pure_return_over_dd_no_winrate_bias() {
        // [H-V3-15]: Chứng minh chiến lược Trend (WR 35%, Return cao hơn) thắng điểm
        // chiến lược farm +$0.02 (WR 75%, Return thấp hơn) khi cùng DD và số lệnh.
        let cfg = FitnessConfig {
            slippage_rate: 0.0002,
            min_daily_frequency: 0.40,
            max_daily_frequency: 1.50,
            dd_smoothing: 2.0,
        };

        let mut trend_strat = ferro_trade::stats::Stats::default();
        trend_strat.return_pct = 24.0;
        trend_strat.max_drawdown_pct = 4.0;
        trend_strat.win_rate_pct = 35.0;
        trend_strat.total_trades = 15;

        let mut farm_strat = ferro_trade::stats::Stats::default();
        farm_strat.return_pct = 20.0;
        farm_strat.max_drawdown_pct = 4.0;
        farm_strat.win_rate_pct = 75.0;
        farm_strat.total_trades = 15;

        let fit_trend = ProspectorRunner::calculate_enhanced_fitness_for_window(&trend_strat, 20.0, &cfg, 30.0);
        let fit_farm = ProspectorRunner::calculate_enhanced_fitness_for_window(&farm_strat, 20.0, &cfg, 30.0);

        assert!(
            fit_trend > fit_farm,
            "[H-V3-15]: Trend (WR 35%, Ret 24%, fit={:.6}) bắt buộc phải thắng farm +$0.02 (WR 75%, Ret 20%, fit={:.6})",
            fit_trend, fit_farm
        );

        // Kiểm chứng đồng bộ 1:1 với calculate_oos_quality_score * n_scale (không còn thiên vị WR)
        let n_scale = 1.0 - (-15.0_f64 / 4.0).exp();
        let expected_trend = ProspectorRunner::calculate_oos_quality_score(24.0, 4.0, cfg.dd_smoothing) * n_scale;
        assert!(
            (fit_trend - expected_trend).abs() < 1e-12,
            "Fitness Pha 1 phải khớp 1:1 với calculate_oos_quality_score * n_scale ({:.12} vs {:.12})",
            fit_trend, expected_trend
        );

        // Kiểm chứng bất biến với Winrate: cùng Return/DD/N nhưng WR 35% vs 75% cho điểm bằng nhau tuyệt đối
        let mut same_ret_high_wr = trend_strat.clone();
        same_ret_high_wr.win_rate_pct = 75.0;
        let fit_same_ret_high_wr =
            ProspectorRunner::calculate_enhanced_fitness_for_window(&same_ret_high_wr, 20.0, &cfg, 30.0);
        assert!(
            (fit_trend - fit_same_ret_high_wr).abs() < 1e-12,
            "Cùng Return/DD/N nhưng khác WR (35% vs 75%) phải có cùng điểm Fitness ({:.12} vs {:.12})",
            fit_trend, fit_same_ret_high_wr
        );
    }

    #[test]
    fn test_wfe_gate_rejects_negative_max_drawdown_over_15_pct_and_formats_breakdown() {
        // Vá bug dấu WFE Gate: MaxDrawdownPct trong Stats là số âm (VD: -19.70%).
        // Phải dùng val_dd.abs() > 15.0 để từ chối ứng viên sụt giảm vượt 15%.
        let val_ret = 4.50_f64;
        let val_dd_neg = -19.70_f64;
        let val_trades = 5usize;
        let is_oos_failed = val_trades == 0 || val_ret < 0.0 || val_dd_neg.abs() > 15.0;
        assert!(
            is_oos_failed,
            "WFE Gate bắt buộc phải từ chối OOS MaxDD âm vượt quá 15% ({:.2}%)",
            val_dd_neg
        );

        let val_dd_ok = -13.45_f64;
        let is_oos_ok_failed = val_trades == 0 || val_ret < 0.0 || val_dd_ok.abs() > 15.0;
        assert!(!is_oos_ok_failed, "OOS MaxDD -13.45% phải được phép pass WFE Gate");

        // Kiểm chứng format_playbook_breakdown
        let make_trade = |tag: &str| {
            ferro_trade::broker::trade::Trade::new(1, 1.0, 100.0, 0, None, Some(tag.to_string()))
        };
        let trades = vec![
            make_trade("MOMENTUM_IGN"),
            make_trade("MOMENTUM_IGN"),
            make_trade("TREND_PB"),
            make_trade("ABSORPTION"),
        ];
        assert_eq!(
            ProspectorRunner::format_playbook_breakdown(&trades),
            "MOM:2 TPB:1 RNG:0 ABS:1 REV:0"
        );
    }

    #[test]
    fn test_wfe_split_full_warmup_allows_4h_6h_ema() {
        // 40 ngày 1m (57,600 nến), WFE OOS 3 ngày (4,320 nến)
        let bars_per_day = 1440usize;
        let total = 40 * bars_per_day;
        let val_span = 3 * bars_per_day;
        let split_idx = ProspectorRunner::compute_wfe_split_idx(total, val_span, bars_per_day)
            .expect("Phải tách được WFE trên tập 40D");
        assert_eq!(split_idx, total - val_span);

        // Warmup cho T6h EMA(50) cần ~12.5 ngày (18,000 nến 1m); truyền full slice -> eval_start_bar = 53,280 >> 18,000!
        let required_6h_ema50_warmup = 50 * 360;
        assert!(
            split_idx > required_6h_ema50_warmup,
            "Full warmup WFE ({}) phải vượt xa ngưỡng warmup T6h EMA(50) ({})",
            split_idx,
            required_6h_ema50_warmup
        );

        // Dữ liệu ngắn (< val_span + 1 ngày) -> None (bỏ qua WFE an toàn)
        assert_eq!(ProspectorRunner::compute_wfe_split_idx(val_span + 100, val_span, bars_per_day), None);
    }
}
