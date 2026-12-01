// trading_bot/bot_engine/examples/helios_stage_check.rs
//
// 🔬 FAST DIAGNOSTIC RUNNER CHO QUY TRÌNH BOTTOM-UP (CHẶNG A -> B -> C)
// - Chạy backtest tĩnh (< 2 giây sau lần tải data đầu tiên), KHÔNG chạy GA Optimizer.
// - Dùng công tắc `ActiveScanners` để cô lập từng thành phần:
//   + Chặng A: `ActiveScanners::all_disabled()` -> Soi thuần Gatekeeper (Xanh=Trending, Đỏ=RangeBound, Cam=Chaos).
//   + Chặng B: `ActiveScanners::only(ScannerId::MomentumIgnition)` -> Soi riêng Momentum.
//   + Chặng C: Bật thêm 1 Scanner RangeBound -> Soi chồng chéo & Arbiter.

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use std::time::Instant;
use ferro_trade::backtest::BacktestBuilder;
use ferro_trade::strategy::{RuntimeMarketContext, Strategy};
use bot_engine::data_engine::binance_rest::InitialSync;
use bot_engine::execution::paper_trader::{ExitReason, PaperTradeRecord, PositionType};
use bot_engine::models::repository::CandleRepository;
use bot_engine::optimizer::helios_bridge::HeliosBridge;
use bot_engine::telemetry::visual_report::VisualReportGenerator;
use helios::arbiter::{ActiveRegimes, ActiveScanners, ScannerId};
use helios::strategy::HeliosStrategyV3;

#[path = "common/mod.rs"]
mod common;

const SYMBOL: &str = "ETHUSDT";
const STRATEGY_ID: &str = "helios_stage_check";
const FETCH_DAYS: i64 = 15; // 15 ngày (~21,600 nến 1m: đủ warmup 4h + 10+ ngày soi trực quan)
const INITIAL_CASH: f64 = 60.0;
const LEVERAGE: f64 = 20.0;
const COMMISSION_RATE: f64 = 0.0004;
const FRACTIONAL_UNIT: f64 = 0.0001;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let guard = common::init_logging(STRATEGY_ID)?;
    let (db_store, monitor) = common::setup_sqlite_and_monitor(STRATEGY_ID, 2400)?;

    let mut candles = db_store.get_candles_by_range(SYMBOL, 0, i64::MAX).await?;
    let expected_min_bars = (FETCH_DAYS * 24 * 60) as usize * 80 / 100;
    if candles.len() < expected_min_bars {
        println!("📥 [Data] Đang tải {} ngày {} từ Binance (chỉ tải 1 lần, lưu cache SQLite)...", FETCH_DAYS, SYMBOL);
        let syncer = InitialSync::new(db_store.clone(), monitor);
        let _ = syncer.ensure_history(SYMBOL, FETCH_DAYS).await;
        let _ = syncer.fill_gap(SYMBOL, FETCH_DAYS).await;
        candles = db_store.get_candles_by_range(SYMBOL, 0, i64::MAX).await?;
    } else {
        println!("⚡ [Data Cache] Nạp sẵn {} nến {} từ SQLite cache.", candles.len(), SYMBOL);
    }

    if candles.is_empty() {
        eprintln!("❌ Không có dữ liệu nến để chạy diagnostic!");
        return Ok(());
    }

    let raw = HeliosBridge::candles_to_raw_cache(&candles);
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

    // 🔌 CÔNG TẮC CÔ LẬP CHẶNG A: Tắt sạch cả 5 Scanner để soi thuần Gatekeeper
    let stage_mask = ActiveScanners::all_disabled();
    // Chặng B: let stage_mask = ActiveScanners::only(ScannerId::MomentumIgnition);
    strategy.set_active_scanners(stage_mask);
    strategy.set_active_regimes(ActiveRegimes::all_enabled());

    strategy.update_market_context(&RuntimeMarketContext {
        leverage: Some(LEVERAGE),
        max_capital_pct: Some(0.10),
        risk_per_trade_pct: Some(0.015),
        min_order_usd: Some(21.0),
        taker_fee_rate: Some(COMMISSION_RATE),
        ..Default::default()
    });

    let t0 = Instant::now();
    let result = backtest.run(&mut strategy)?;
    let elapsed = t0.elapsed();

    println!("\n=== HELIOS STAGE A DIAGNOSTIC ({:?}) ===", elapsed);
    println!("ActiveScanners: {:?}", stage_mask);
    println!("Trades: {} | Return: {:+.2}% | Max DD: {:.2}%",
        result.stats.total_trades, result.stats.return_pct, result.stats.max_drawdown_pct);

    if let Some(ref ledger) = strategy.defense_ledger {
        let n = candles.len().max(1) as f64;
        println!("\n📊 PHÂN BỔ REGIME GATEKEEPER ({} nến):", candles.len());
        println!("  🟢 TRENDING     : {:>6} bars ({:>5.1}%)", ledger.trending_bars, ledger.trending_bars as f64 * 100.0 / n);
        println!("  🔴 RANGE_BOUND  : {:>6} bars ({:>5.1}%)", ledger.range_bound_bars, ledger.range_bound_bars as f64 * 100.0 / n);
        println!("  🟠 CHAOS_WHIPSAW: {:>6} bars ({:>5.1}%)", ledger.chaos_whipsaw_bars, ledger.chaos_whipsaw_bars as f64 * 100.0 / n);
        println!("  ⚪ FLATLINE     : {:>6} bars ({:>5.1}%)", ledger.volatility_flatline_bars, ledger.volatility_flatline_bars as f64 * 100.0 / n);
        println!("  🟡 FLASH_CRASH  : {:>6} bars ({:>5.1}%)", ledger.flash_crash_freeze_bars, ledger.flash_crash_freeze_bars as f64 * 100.0 / n);
        println!("  🟣 DATA_ANOMALY : {:>6} bars ({:>5.1}%)", ledger.data_anomaly_bars, ledger.data_anomaly_bars as f64 * 100.0 / n);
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
                pos_type: if is_long { PositionType::Long } else { PositionType::Short },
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
    println!("\n🎨 [VISUAL REPORT] Mở file HTML sau để soi trực quan Gatekeeper:\n   {}", html_path);

    Ok(())
}
