// trading_bot/bot_engine/examples/benchmark_ferro_flamegraph.rs
//
// 🔥 BENCHMARK & FLAMEGRAPH HARNESS CHO BACKTEST ĐƠN LẺ (SINGLE-THREADED FERRO_TRADE + HELIOS V3)
// Thiết kế bám sát 1:1 cấu hình dữ liệu và tài khoản của `walk_forward_smart_seed.rs`,
// nhưng chỉ chạy Backtest đơn lẻ (không chạy GA Optimizer, không đa luồng) trên 1 bộ DNA duy nhất:
//   1. Đo 1 lần Cold Run (100% Cache Miss: Tính toàn bộ chỉ báo + Vòng lặp khớp lệnh + Stats).
//   2. Đo 1 lần Warm Run (100% Cache Hit: Lấy chỉ báo từ GlobalCache + Vòng lặp khớp lệnh + Stats).
//   3. Vòng lặp thu mẫu Flamegraph trên cùng 1 bộ DNA:
//      - 50 vòng Cold (`clear_indicators()` trước mỗi vòng)
//      - 200 vòng Warm (giữ nguyên `GlobalCache`)

use std::hint::black_box;
use std::time::Instant;

use chrono::{TimeZone, Utc};
use tracing::{error, info};

use bot_engine::data_engine::binance_rest::InitialSync;
use bot_engine::models::repository::{CandleRepository, StrategyRepository};
use bot_engine::optimizer::helios_bridge::{HeliosBridge, HELIOS_REQUIRED_TIMEFRAMES};
use ferro_trade::backtest::BacktestBuilder;
use ferro_trade::optimizer::params::{DnaMappable, ParamDefinition};
use ferro_trade::stats::StatItem;
use helios::config::HeliosConfigV3;
use helios::strategy::HeliosStrategyV3;

#[path = "common/mod.rs"]
mod common;

// ============================================================================
// ⚙️ CẤU HÌNH ĐỒNG BỘ 1:1 VỚI `walk_forward_smart_seed.rs`
// ============================================================================
const SYMBOL: &str = "ETHUSDT";
const SOURCE_STRATEGY_ID: &str = "walk_forward_smart_seed";

const TOTAL_FETCH_DAYS: i64 = 45;
const TRAIN_WINDOW_DAYS: i64 = 40; // 40 ngày = 57.600 nến 1m
const TRAIN_WINDOW_BARS: usize = (TRAIN_WINDOW_DAYS * 24 * 60) as usize;

const INITIAL_CASH: f64 = 60.0;
const LEVERAGE: f64 = 20.0;
const COMMISSION_RATE: f64 = 0.0004;
const FRACTIONAL_UNIT: f64 = 0.0001;
const WEIGHT_LIMIT: u32 = 2400;

// Số vòng lặp thu mẫu CPU cho Flamegraph & thống kê độ trễ trung bình
const COLD_LOOP_ITERATIONS: usize = 50;
const WARM_LOOP_ITERATIONS: usize = 200;

/// Sinh 1 bộ DNA tất định (Deterministic) đúng chiều dài `HeliosConfigV3::DNA_WIDTH`
/// (Ưu tiên nạp Champion DNA từ DB của `walk_forward_smart_seed` nếu khớp chiều dài;
/// nếu chưa có thì sinh tất định từ `parameter_defs()` đảm bảo có phát sinh giao dịch).
fn build_deterministic_single_dna(
    backtest: &ferro_trade::backtest::engine::Backtest,
    db_dna: Option<Vec<f64>>,
) -> (Vec<f64>, &'static str) {
    if let Some(dna) = db_dna {
        if dna.len() == HeliosConfigV3::DNA_WIDTH {
            return (dna, "Champion DNA từ SQLite (walk_forward_smart_seed)");
        }
    }

    let defs = HeliosConfigV3::parameter_defs();
    // Thử một số điểm chia tất định trong không gian tham số để chọn bộ DNA có phát sinh lệnh (TotalTrades > 0)
    // nhằm đảm bảo cả Broker (open/close/SL/TP) lẫn Stats Engine đều được đo đầy đủ.
    let candidate_ratios = [0.35_f64, 0.25, 0.45, 0.50, 0.20, 0.60, 0.15];
    let mut fallback_dna = Vec::with_capacity(defs.len());

    for (idx, &ratio) in candidate_ratios.iter().enumerate() {
        let mut dna = Vec::with_capacity(defs.len());
        for (i, (_, def)) in defs.iter().enumerate() {
            // Tạo độ lệch pha nhẹ tất định giữa các gen để tránh các chu kỳ bằng nhau
            let phase = ((i * 7 + idx * 13) % 11) as f64 / 50.0; // 0.00 .. 0.20
            let r = (ratio + phase).clamp(0.10, 0.85);
            let gene = match def {
                ParamDefinition::Range { min, max, step } => {
                    let mut val = min + (max - min) * r;
                    if let Some(st) = step {
                        if *st > 1e-9 {
                            let steps = ((val - min) / st).round();
                            val = (min + steps * st).clamp(*min, *max);
                        }
                    }
                    val
                }
                ParamDefinition::Options { values } => {
                    let max_idx = values.len().saturating_sub(1);
                    ((max_idx as f64) * r).round().clamp(0.0, max_idx as f64)
                }
            };
            dna.push(gene);
        }

        if idx == 0 {
            fallback_dna = dna.clone();
        }

        backtest.cache.clear_indicators();
        if let Ok(res) = backtest.run_with_dna::<HeliosStrategyV3>(&dna) {
            if res.stats.get(StatItem::TotalTrades) > 0.0 {
                backtest.cache.clear_indicators();
                return (dna, "Deterministic Active DNA (Fixed Ratio)");
            }
        }
    }

    backtest.cache.clear_indicators();
    (fallback_dna, "Deterministic Midpoint DNA")
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Lưu ý: Không bật biến môi trường HELIOS_DEBUG để log không làm nhiễu thời gian đo và Flamegraph
    let log_guards = common::init_logging("benchmark_ferro_flamegraph")?;

    info!("================================================================================");
    info!("🔥 BENCHMARK & FLAMEGRAPH: SINGLE BACKTEST (FERRO_TRADE + HELIOS V3)");
    info!("   Symbol: {} | Window: {} days ({} bars 1m)", SYMBOL, TRAIN_WINDOW_DAYS, TRAIN_WINDOW_BARS);
    info!("   Cash: ${:.2} | Leverage: {:.0}x | Comm: {:.4}", INITIAL_CASH, LEVERAGE, COMMISSION_RATE);
    info!("   Loop Config: 1 Cold + 1 Warm | Flamegraph Batch: {} Cold + {} Warm", COLD_LOOP_ITERATIONS, WARM_LOOP_ITERATIONS);
    info!("================================================================================");

    // 1. Mở lại DB của `walk_forward_smart_seed` để tận dụng dữ liệu nến có sẵn trên ổ cứng
    let (db_store, monitor) = common::setup_sqlite_and_monitor(SOURCE_STRATEGY_ID, WEIGHT_LIMIT)?;

    let mut candles = db_store.get_candles_by_range(SYMBOL, 0, i64::MAX).await?;
    if candles.len() < TRAIN_WINDOW_BARS {
        info!(
            "📥 [Data Ingestion] DB hiện có {} nến (< {}), đang đồng bộ {} ngày từ Binance...",
            candles.len(),
            TRAIN_WINDOW_BARS,
            TOTAL_FETCH_DAYS
        );
        let syncer = InitialSync::new(db_store.clone(), monitor.clone());
        let _ = syncer.ensure_history(SYMBOL, TOTAL_FETCH_DAYS).await;
        let _ = syncer.fill_gap(SYMBOL, TOTAL_FETCH_DAYS).await;
        candles = db_store.get_candles_by_range(SYMBOL, 0, i64::MAX).await?;
    }

    if candles.is_empty() {
        error!("❌ Không tìm thấy dữ liệu nến trong Database!");
        return Ok(());
    }

    // Cắt đúng cửa sổ 40 ngày đầu tiên (57.600 nến 1m) giống hệt pha Train đầu của `walk_forward_smart_seed.rs`
    let slice_len = candles.len().min(TRAIN_WINDOW_BARS);
    let window_candles = &candles[..slice_len];

    let min_ts = window_candles.first().unwrap().timestamp;
    let max_ts = window_candles.last().unwrap().timestamp;
    let start_str = Utc.timestamp_millis_opt(min_ts).unwrap().format("%Y-%m-%d %H:%M UTC");
    let end_str = Utc.timestamp_millis_opt(max_ts).unwrap().format("%Y-%m-%d %H:%M UTC");
    info!(
        "📊 [Dataset] Số nến đưa vào Backtest: {} nến 1m ({} -> {})",
        window_candles.len(),
        start_str,
        end_str
    );

    // ========================================================================
    // ⏱️ PHA 0: ĐO THỜI GIAN KHỞI TẠO DATAFRAME & PRECOMPUTE 9 KHUNG MTF
    // ========================================================================
    let t_setup_start = Instant::now();
    let df = HeliosBridge::candles_to_df(window_candles)?;
    let t_df_elapsed = t_setup_start.elapsed();

    let available_tfs: Vec<String> = HELIOS_REQUIRED_TIMEFRAMES
        .iter()
        .map(|tf| tf.as_polars_rule().to_string())
        .collect();

    // Đúng 11 StatItem thực tế trong ProspectorRunner
    let benchmark_metrics = [
        StatItem::ReturnPct,
        StatItem::BuyAndHoldReturnPct,
        StatItem::MaxDrawdownPct,
        StatItem::ProfitFactor,
        StatItem::TotalTrades,
        StatItem::WinRatePct,
        StatItem::Expectancy,
        StatItem::Sqn,
        StatItem::SharpeRatio,
        StatItem::SortinoRatio,
        StatItem::CalmarRatio,
    ];

    let t_build_start = Instant::now();
    let backtest = BacktestBuilder::new()
        .data(df)
        .timeframes(&available_tfs)
        .cash(INITIAL_CASH)
        .commission(COMMISSION_RATE)
        .margin(1.0 / LEVERAGE)
        .fractional_unit(Some(FRACTIONAL_UNIT))
        .trade_on_close(false)
        .exclusive_orders(true)
        .hedging(false)
        .finalize_trades(true)
        .calculate_metrics(&benchmark_metrics)
        .build()?;
    let t_build_elapsed = t_build_start.elapsed();

    // Chuẩn bị 1 bộ DNA duy nhất (và xóa trắng GlobalCache trước khi bắt đầu đo)
    let stored_dna = db_store
        .get_best_dna(SYMBOL, SOURCE_STRATEGY_ID)
        .await
        .ok()
        .flatten()
        .map(|d| d.dna);
    let (single_dna, dna_source_label) = build_deterministic_single_dna(&backtest, stored_dna);
    backtest.cache.clear_indicators();

    // ========================================================================
    // ⏱️ PHA 1: ĐO 1 LẦN COLD RUN (100% CACHE MISS) & 1 LẦN WARM RUN (100% CACHE HIT)
    // ========================================================================
    let t_single_cold_start = Instant::now();
    let cold_res = black_box(backtest.run_with_dna::<HeliosStrategyV3>(black_box(&single_dna))?);
    let t_single_cold = t_single_cold_start.elapsed();

    let t_single_warm_start = Instant::now();
    let warm_res = black_box(backtest.run_with_dna::<HeliosStrategyV3>(black_box(&single_dna))?);
    let t_single_warm = t_single_warm_start.elapsed();

    let total_trades = warm_res.stats.get(StatItem::TotalTrades);
    let return_pct = warm_res.stats.get(StatItem::ReturnPct);
    let max_dd_pct = warm_res.stats.get(StatItem::MaxDrawdownPct);

    // Kiểm chứng tính nhất quán 1:1 giữa Cold Run và Warm Run
    assert_eq!(
        cold_res.trades.len(),
        warm_res.trades.len(),
        "Cold Run và Warm Run phải có số lệnh khớp 1:1!"
    );

    // ========================================================================
    // 🔥 PHA 2: VÒNG LẶP THU MẪU FLAMEGRAPH (50 VÒNG COLD + 200 VÒNG WARM)
    // ========================================================================
    // 2A. 50 vòng Cold (xóa cache chỉ báo trước mỗi vòng để đo trọn vẹn tầng tính toán Indicators)
    let mut cold_loop_total_ns: u128 = 0;
    for _ in 0..COLD_LOOP_ITERATIONS {
        backtest.cache.clear_indicators();
        let t0 = Instant::now();
        let res = black_box(backtest.run_with_dna::<HeliosStrategyV3>(black_box(&single_dna))?);
        cold_loop_total_ns += t0.elapsed().as_nanos();
        black_box(res.trades.len());
    }

    // 2B. 200 vòng Warm (giữ nguyên GlobalCache để đo tầng Cache Hit + Matrix + Broker + Stats)
    let mut warm_loop_total_ns: u128 = 0;
    for _ in 0..WARM_LOOP_ITERATIONS {
        let t0 = Instant::now();
        let res = black_box(backtest.run_with_dna::<HeliosStrategyV3>(black_box(&single_dna))?);
        warm_loop_total_ns += t0.elapsed().as_nanos();
        black_box(res.trades.len());
    }

    let avg_cold_ms = (cold_loop_total_ns as f64 / COLD_LOOP_ITERATIONS as f64) / 1_000_000.0;
    let avg_warm_ms = (warm_loop_total_ns as f64 / WARM_LOOP_ITERATIONS as f64) / 1_000_000.0;
    let indicator_calc_overhead_ms = (avg_cold_ms - avg_warm_ms).max(0.0);

    let report = format!(
        "\n================================================================================\n\
         📊 KẾT QUẢ BASELINE BENCHMARK — FERRO_TRADE SINGLE BACKTEST ({} BARS 1M)\n\
         ================================================================================\n\
         🧬 Nguồn DNA ({} genes): {}\n\
         📈 Kết quả Strategy      : Trades = {:.0} | Return = {:+.2}% | MaxDD = {:.2}%\n\
         --------------------------------------------------------------------------------\n\
         🛠️  [PHA 0 - KHỞI TẠO]   candles_to_df: {:>8.2} ms | build + MTF (9 TFs): {:>8.2} ms\n\
         ❄️  [PHA 1 - 1 LẦN ĐƠN]  Cold Run #1  : {:>8.3} ms | Warm Run #2        : {:>8.3} ms\n\
         🔥 [PHA 2 - TRUNG BÌNH] Avg Cold ({:>2}x): {:>8.3} ms | Avg Warm ({:>3}x)    : {:>8.3} ms\n\
         🧮 [PHÂN RÃ CHI PHÍ]    Tính Indicator (Cold - Warm): ~{:.3} ms ({:.1}% của Cold Run)\n\
         ⚡ [PHÂN RÃ CHI PHÍ]    Hot Loop (Init Hit + Matrix + 57.6k Bars Broker + Stats): ~{:.3} ms\n\
         ================================================================================\n",
        window_candles.len(),
        single_dna.len(),
        dna_source_label,
        total_trades,
        return_pct,
        max_dd_pct,
        t_df_elapsed.as_secs_f64() * 1000.0,
        t_build_elapsed.as_secs_f64() * 1000.0,
        t_single_cold.as_secs_f64() * 1000.0,
        t_single_warm.as_secs_f64() * 1000.0,
        COLD_LOOP_ITERATIONS,
        avg_cold_ms,
        WARM_LOOP_ITERATIONS,
        avg_warm_ms,
        indicator_calc_overhead_ms,
        if avg_cold_ms > 0.0 {
            (indicator_calc_overhead_ms / avg_cold_ms) * 100.0
        } else {
            0.0
        },
        avg_warm_ms
    );

    println!("{}", report);
    let report_path = format!("{}/benchmark_report.txt", log_guards.log_dir);
    let _ = std::fs::write(&report_path, &report);
    info!(target: "quant_telemetry", "{}", report);

    Ok(())
}
