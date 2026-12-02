// trading_bot/bot_engine/examples/helios_stage_check.rs
//
// 🔬 FAST DIAGNOSTIC RUNNER CHO QUY TRÌNH BOTTOM-UP (CHẶNG A -> B -> C)
// - Dữ liệu 30 ngày (~43,200 nến 1m) lưu cache SQLite dùng lại nhiều lần.
// - Hỗ trợ 2 chế độ qua công tắc `ENABLE_GA`:
//   + `ENABLE_GA = false` (hoặc tắt sạch 5 Scanner ở Chặng A): Backtest tĩnh cực nhanh (< 100ms)
//     để soi thuần màu nền Gatekeeper (Xanh=Trending, Đỏ=RangeBound, Cam=Chaos).
//   + `ENABLE_GA = true` (Chặng B/C khi bật >= 1 Scanner): Chạy 1 vòng GA Optimizer (Prospector)
//     trên 30 ngày (KHÔNG OOS, KHÔNG Walk-Forward), ép GA tôn trọng đúng `ActiveScanners` &
//     `ActiveRegimes`, rồi lấy Champion chạy lại 1 lượt xuất duy nhất 1 báo cáo HTML.

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

use ferro_trade::backtest::{BacktestBuilder, EarlyTermination, TerminationReason};
use ferro_trade::optimizer::params::{DnaMappable, ParamValue};
use ferro_trade::optimizer::prospector::Prospector;
use ferro_trade::stats::StatItem;
use ferro_trade::strategy::{InitContext, RuntimeMarketContext, Strategy, TickContext};

use bot_engine::data_engine::binance_rest::InitialSync;
use bot_engine::execution::paper_trader::{ExitReason, PaperTradeRecord, PositionType};
use bot_engine::models::repository::CandleRepository;
use bot_engine::optimizer::helios_bridge::HeliosBridge;
use bot_engine::optimizer::prospector_runner::{FullOptimizerConfig, ProspectorRunner};
use bot_engine::telemetry::visual_report::VisualReportGenerator;

use helios::arbiter::{ActiveRegimes, ActiveScanners, ScannerId};
use helios::strategy::HeliosStrategyV3;

#[path = "common/mod.rs"]
mod common;

const SYMBOL: &str = "ETHUSDT";
const STRATEGY_ID: &str = "helios_stage_check";
const FETCH_DAYS: i64 = 30; // 30 ngày (~43,200 nến 1m, đồng bộ với walk_forward_smart_seed)
const INITIAL_CASH: f64 = 60.0;
const LEVERAGE: f64 = 20.0;
const COMMISSION_RATE: f64 = 0.0004;
const FRACTIONAL_UNIT: f64 = 0.0001;

// 🧬 CÔNG TẮC CHẠY GA OPTIMIZER TRÊN 30 NGÀY (KHÔNG OOS / KHÔNG WALK-FORWARD):
// - Chặng A (0 Scanner — chỉ soi Gatekeeper): để `false` (nếu quên để `true`, hệ thống tự bỏ qua).
// - Chặng B (bật 1 Scanner `MomentumIgnition`) / Chặng C (bật 2 Scanner): đổi thành `true`.
const ENABLE_GA: bool = false;

static STAGE_ACTIVE_SCANNERS: OnceLock<ActiveScanners> = OnceLock::new();
static STAGE_ACTIVE_REGIMES: OnceLock<ActiveRegimes> = OnceLock::new();

/// Lớp bọc mỏng giúp `Prospector::run::<StageHeliosStrategy, _>` áp dụng đúng công tắc cô lập
/// `ActiveScanners` & `ActiveRegimes` cho mọi cá thể GA mà không sửa lõi `ferro_trade`.
#[derive(Clone, Debug)]
struct StageHeliosStrategy(HeliosStrategyV3);

impl Strategy for StageHeliosStrategy {
    fn new(params: &HashMap<String, ParamValue>) -> Self {
        let mut inner = HeliosStrategyV3::new(params);
        if let Some(&scanners) = STAGE_ACTIVE_SCANNERS.get() {
            inner.set_active_scanners(scanners);
        }
        if let Some(&regimes) = STAGE_ACTIVE_REGIMES.get() {
            inner.set_active_regimes(regimes);
        }
        Self(inner)
    }

    fn init(&mut self, ctx: &mut InitContext) {
        self.0.init(ctx);
    }

    fn next(&mut self, tick: &mut TickContext) {
        self.0.next(tick);
    }

    fn update_from_dna(&mut self, dna: &[f64]) {
        self.0.update_from_dna(dna);
    }

    fn update_market_context(&mut self, ctx: &RuntimeMarketContext) {
        self.0.update_market_context(ctx);
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let guard = common::init_logging(STRATEGY_ID)?;
    let (db_store, monitor) = common::setup_sqlite_and_monitor(STRATEGY_ID, 2400)?;

    let mut candles = db_store.get_candles_by_range(SYMBOL, 0, i64::MAX).await?;
    let expected_min_bars = (FETCH_DAYS * 24 * 60) as usize * 80 / 100;
    if candles.len() < expected_min_bars {
        println!(
            "📥 [Data] Đang tải {} ngày {} từ Binance (chỉ tải 1 lần, lưu cache SQLite)...",
            FETCH_DAYS, SYMBOL
        );
        let syncer = InitialSync::new(db_store.clone(), monitor);
        let _ = syncer.ensure_history(SYMBOL, FETCH_DAYS).await;
        let _ = syncer.fill_gap(SYMBOL, FETCH_DAYS).await;
        candles = db_store.get_candles_by_range(SYMBOL, 0, i64::MAX).await?;
    } else {
        println!(
            "⚡ [Data Cache] Nạp sẵn {} nến {} ({:.1} ngày) từ SQLite cache.",
            candles.len(),
            SYMBOL,
            candles.len() as f64 / 1440.0
        );
    }

    if candles.is_empty() {
        eprintln!("❌ Không có dữ liệu nến để chạy diagnostic!");
        return Ok(());
    }

    // 🔌 CÔNG TẮC CÔ LẬP SCANNER & REGIME:
    // - Chặng A (chỉ soi Gatekeeper): ActiveScanners::all_disabled()
    // - Chặng B (soi riêng Momentum): ActiveScanners::only(ScannerId::MomentumIgnition)
    // - Chặng C (Momentum + 1 RangeBound): bật thêm range_osc hoặc absorption
    let _ = ScannerId::MomentumIgnition; // Giữ import sẵn cho Chặng B/C
    let stage_scanners = ActiveScanners::all_disabled();
    let stage_regimes = ActiveRegimes::all_enabled();

    let _ = STAGE_ACTIVE_SCANNERS.set(stage_scanners);
    let _ = STAGE_ACTIVE_REGIMES.set(stage_regimes);

    let market_ctx = RuntimeMarketContext {
        leverage: Some(LEVERAGE),
        max_capital_pct: Some(0.10),
        risk_per_trade_pct: Some(0.015),
        min_order_usd: Some(21.0),
        taker_fee_rate: Some(COMMISSION_RATE),
        ..Default::default()
    };

    let raw = HeliosBridge::candles_to_raw_cache(&candles);
    let train_window_days = (candles.len() as f64 / 1440.0).max(1.0);

    // 🧬 PHA TỐI ƯU NHANH (TÙY CHỌN QUA ENABLE_GA, KHÔNG OOS / KHÔNG WALK-FORWARD)
    let has_active_scanner = stage_scanners != ActiveScanners::all_disabled();
    let best_dna: Option<Vec<f64>> = if ENABLE_GA && !has_active_scanner {
        println!(
            "⚠️ [GA SKIPPED] ENABLE_GA = true nhưng đang tắt sạch cả 5 Scanner (Chặng A -> 0 lệnh). \
             Tự động bỏ qua GA và chạy kiểm tra tĩnh nhanh!"
        );
        None
    } else if ENABLE_GA {
        let config_path = common::resolve_strategy_config_path("helios");
        let file = File::open(&config_path)?;
        let reader = BufReader::new(file);
        let full_config: FullOptimizerConfig = serde_json::from_reader(reader)?;

        let prospector_db = format!("examples/storage/{}_prospector.db", STRATEGY_ID);
        let db_path = Path::new(&prospector_db);
        if db_path.exists() {
            if db_path.is_dir() {
                let _ = std::fs::remove_dir_all(db_path);
            } else {
                let _ = std::fs::remove_file(db_path);
            }
        }

        let mut prospector_config = full_config.prospector;
        prospector_config.db_path = prospector_db;
        let fitness_cfg = full_config.fitness.unwrap_or_default();
        let et_cfg = full_config.early_termination.unwrap_or_default();

        let ga_backtest = BacktestBuilder::new()
            .raw_data(raw.clone())
            .cash(INITIAL_CASH)
            .commission(COMMISSION_RATE)
            .margin(1.0 / LEVERAGE)
            .trade_on_close(true)
            .exclusive_orders(true)
            .hedging(false)
            .finalize_trades(true)
            .fractional_unit(Some(FRACTIONAL_UNIT))
            .cache_config(full_config.cache_config.unwrap_or_default())
            .calculate_metrics(&[
                StatItem::ReturnPct,
                StatItem::TotalTrades,
                StatItem::WinRatePct,
                StatItem::MaxDrawdownPct,
                StatItem::SharpeRatio,
                StatItem::SortinoRatio,
                StatItem::ProfitFactor,
                StatItem::AvgTradePct,
            ])
            .early_termination(EarlyTermination::Any(vec![
                EarlyTermination::MaxDrawdown(et_cfg.max_drawdown_pct),
                EarlyTermination::WarmupMinTrades {
                    after_bars: et_cfg.warmup_bars,
                    min_trades: et_cfg.min_trades,
                },
            ]))
            .early_termination_penalty(|term_info| match &term_info.reason {
                TerminationReason::MaxDrawdownExceeded { current_pct, .. } => -5000.0 - current_pct,
                TerminationReason::WarmupStagnant {
                    bars_checked,
                    trades_count,
                    ..
                } => {
                    let days = (*bars_checked as f64 / 1440.0).max(1.0);
                    let trades_per_day = *trades_count as f64 / days;
                    -2000.0 * (1.0 - trades_per_day)
                }
                _ => -5000.0 - (term_info.total_bars - term_info.bar_index) as f64 * 0.1,
            })
            .market_context(market_ctx.clone())
            .build()?;

        let mut prospector = Prospector::new(prospector_config)?;
        prospector.add_initial_job(helios::config::HeliosConfigV3::parameter_defs());

        println!(
            "🧬 [STAGE GA] Chạy 1 vòng GA Optimizer trên {:.1} ngày (ActiveScanners={:?}, ActiveRegimes={:?})...",
            train_window_days, stage_scanners, stage_regimes
        );
        let ga_t0 = Instant::now();
        let objective = move |stats: &ferro_trade::stats::Stats| {
            ProspectorRunner::calculate_enhanced_fitness_for_window(
                stats,
                LEVERAGE,
                &fitness_cfg,
                train_window_days,
            )
        };
        prospector.run::<StageHeliosStrategy, _>(ga_backtest, objective);
        println!("✅ [STAGE GA] Hoàn tất tối ưu nhanh sau {:?}.", ga_t0.elapsed());

        let champs = prospector.champions.read();
        if let Some(best) = champs.first() {
            println!(
                "🏆 [CHAMPION IN-SAMPLE] Fitness: {:.4} | Return: {:+.2}% | MaxDD: {:.2}% | Trades: {} | WR: {:.1}%",
                best.fitness,
                best.stats.return_pct,
                best.stats.max_drawdown_pct,
                best.stats.total_trades,
                best.stats.win_rate_pct
            );
            best.dna.clone()
        } else {
            println!("⚠️ [STAGE GA] Không tìm thấy Champion hợp lệ -> dùng DNA mặc định.");
            None
        }
    } else {
        None
    };

    // 🔬 CHẠY LẠI 1 LƯỢT BACKTEST CÓ TELEMETRY ĐỂ XUẤT 1 FILE HTML BÁO CÁO DUY NHẤT
    let backtest = BacktestBuilder::new()
        .raw_data(raw)
        .cash(INITIAL_CASH)
        .commission(COMMISSION_RATE)
        .margin(1.0 / LEVERAGE)
        .trade_on_close(true)
        .exclusive_orders(true)
        .hedging(false)
        .finalize_trades(true)
        .fractional_unit(Some(FRACTIONAL_UNIT))
        .build()?;

    let mut strategy = HeliosStrategyV3::default();
    strategy.set_telemetry_enabled(true);
    strategy.set_active_scanners(stage_scanners);
    strategy.set_active_regimes(stage_regimes);
    strategy.update_market_context(&market_ctx);
    if let Some(ref dna) = best_dna {
        strategy.update_from_dna(dna);
    }

    let t0 = Instant::now();
    let result = backtest.run(&mut strategy)?;
    let elapsed = t0.elapsed();

    println!("\n=== HELIOS STAGE CHECK DIAGNOSTIC ({:?}) ===", elapsed);
    println!(
        "Mode: {} | ActiveScanners: {:?} | ActiveRegimes: {:?}",
        if best_dna.is_some() { "GA_CHAMPION_30D" } else { "STATIC_DEFAULT" },
        stage_scanners,
        stage_regimes
    );
    println!(
        "Trades: {} | Return: {:+.2}% | Max DD: {:.2}% | WinRate: {:.1}%",
        result.stats.total_trades,
        result.stats.return_pct,
        result.stats.max_drawdown_pct,
        result.stats.win_rate_pct
    );

    if let Some(ref ledger) = strategy.defense_ledger {
        let n = candles.len().max(1) as f64;
        println!("\n📊 PHÂN BỔ REGIME GATEKEEPER ({} nến):", candles.len());
        println!(
            "  🟢 TRENDING     : {:>6} bars ({:>5.1}%)",
            ledger.trending_bars,
            ledger.trending_bars as f64 * 100.0 / n
        );
        println!(
            "  🔴 RANGE_BOUND  : {:>6} bars ({:>5.1}%)",
            ledger.range_bound_bars,
            ledger.range_bound_bars as f64 * 100.0 / n
        );
        println!(
            "  🟠 CHAOS_WHIPSAW: {:>6} bars ({:>5.1}%)",
            ledger.chaos_whipsaw_bars,
            ledger.chaos_whipsaw_bars as f64 * 100.0 / n
        );
        println!(
            "  ⚪ FLATLINE     : {:>6} bars ({:>5.1}%)",
            ledger.volatility_flatline_bars,
            ledger.volatility_flatline_bars as f64 * 100.0 / n
        );
        println!(
            "  🟡 FLASH_CRASH  : {:>6} bars ({:>5.1}%)",
            ledger.flash_crash_freeze_bars,
            ledger.flash_crash_freeze_bars as f64 * 100.0 / n
        );
        println!(
            "  🟣 DATA_ANOMALY : {:>6} bars ({:>5.1}%)",
            ledger.data_anomaly_bars,
            ledger.data_anomaly_bars as f64 * 100.0 / n
        );
    }

    let mut running_eq = INITIAL_CASH;
    let paper_trades: Vec<PaperTradeRecord> = result
        .trades
        .iter()
        .enumerate()
        .map(|(idx, t)| {
            let is_long = t.size >= 0.0;
            let exit_price = t.exit_price.unwrap_or(t.entry_price);
            let raw_pnl = if is_long {
                (exit_price - t.entry_price) * t.size.abs()
            } else {
                (t.entry_price - exit_price) * t.size.abs()
            };
            let net_pnl = raw_pnl - t.commission;
            running_eq += net_pnl;
            let margin_used = (t.entry_price * t.size.abs() / LEVERAGE).max(1e-9);
            let pnl_pct = (net_pnl / margin_used) * 100.0;
            PaperTradeRecord {
                id: idx + 1,
                pos_type: if is_long {
                    PositionType::Long
                } else {
                    PositionType::Short
                },
                entry_price: t.entry_price,
                exit_price,
                entry_timestamp: t.entry_time_ns.unwrap_or(0) / 1_000_000,
                exit_timestamp: t.exit_time_ns.unwrap_or(0) / 1_000_000,
                bars_held: t.exit_bar.unwrap_or(t.entry_bar).saturating_sub(t.entry_bar),
                exit_reason: ExitReason::StrategySignalClose,
                opening_playbook_tag: t.tag.clone(),
                net_pnl,
                pnl_pct,
                equity_after: running_eq,
                mfe_pct: 0.0,
                mae_pct: 0.0,
            }
        })
        .collect();

    let zones_json = strategy.get_gatekeeper_zones_json();
    let html_path = VisualReportGenerator::generate(
        SYMBOL,
        &candles,
        &paper_trades,
        &[],
        zones_json.as_deref(),
        INITIAL_CASH,
        &guard.log_dir,
    )?;
    println!(
        "\n🎨 [VISUAL REPORT] Mở file HTML sau để soi trực quan Gatekeeper/Scanners:\n   {}",
        html_path
    );

    Ok(())
}
