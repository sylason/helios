// trading_bot/bot_engine/examples/test_fast_resample_binance.rs
//
// 🧪 REAL DATA RESAMPLE BENCHMARK (PURE-RUST ZERO-POLARS):
// Nạp nến thực tế từ Binance / SQLite và đo hiệu năng + toàn vẹn Pure-Rust `fast_resample_ohlcv`.

use std::time::Instant;
use tracing::info;

use bot_engine::data_engine::binance_rest::InitialSync;
use bot_engine::models::repository::CandleRepository;
use ferro_trade::data::Timeframe;
use ferro_trade::utils::resample::fast_resample_ohlcv;

#[path = "common/mod.rs"]
mod common;

const SYMBOL: &str = "ETHUSDT";
const STRATEGY_ID: &str = "test_fast_resample_binance";
const FETCH_DAYS: i64 = 30; // 30 ngày dữ liệu (~43,200 nến 1m)

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _guard = common::init_logging(STRATEGY_ID)?;

    info!("================================================================================");
    info!("🧪 BENCHMARK PURE-RUST RESAMPLE TRÊN DỮ LIỆU NẾN THỰC TẾ BINANCE: {}", SYMBOL);
    info!("================================================================================");

    let (db_store, monitor) = common::setup_sqlite_and_monitor(STRATEGY_ID, 2400)?;

    info!("📥 Đang đồng bộ dữ liệu {} ngày từ Binance Futures...", FETCH_DAYS);
    let syncer = InitialSync::new(db_store.clone(), monitor.clone());
    let _ = syncer.ensure_history(SYMBOL, FETCH_DAYS).await;

    let candles = db_store.get_candles_by_range(SYMBOL, 0, i64::MAX).await?;
    if candles.is_empty() {
        info!("❌ Không có nến nào trong DB để kiểm thử.");
        return Ok(());
    }

    info!("📊 Đã nạp {} nến 1m thực tế từ Binance.", candles.len());

    let n = candles.len();
    let mut dt_vec = Vec::with_capacity(n);
    let mut open_vec = Vec::with_capacity(n);
    let mut high_vec = Vec::with_capacity(n);
    let mut low_vec = Vec::with_capacity(n);
    let mut close_vec = Vec::with_capacity(n);
    let mut vol_vec = Vec::with_capacity(n);

    for c in &candles {
        dt_vec.push(c.timestamp * 1_000_000); // ms -> ns
        open_vec.push(c.open);
        high_vec.push(c.high);
        low_vec.push(c.low);
        close_vec.push(c.close);
        vol_vec.push(c.volume);
    }

    let test_timeframes = [
        (Timeframe::T5m, "5m"),
        (Timeframe::T15m, "15m"),
        (Timeframe::T1h, "1h"),
        (Timeframe::T4h, "4h"),
    ];

    for (tf, rule) in test_timeframes {
        info!("--------------------------------------------------------------------------------");
        info!("🔍 KHUNG THỜI GIAN: {}", rule);

        let start_fast = Instant::now();
        let fast_res = fast_resample_ohlcv(
            &dt_vec, &open_vec, &high_vec, &low_vec, &close_vec, &vol_vec, tf
        );
        let dur_fast = start_fast.elapsed();

        let count = fast_res.close.len();
        assert!(count > 0, "Resampled output rỗng cho khung {}", rule);
        assert!(
            fast_res.datetime.windows(2).all(|w| w[0] < w[1]),
            "Datetime phải đơn điệu tăng nghiêm ngặt cho khung {}",
            rule
        );

        info!("   ⚡ Pure-Rust Execution Time: {:.3} ms | Tổng số nến MTF: {} ✅", dur_fast.as_secs_f64() * 1000.0, count);
    }

    info!("================================================================================");
    info!("🎉 HOÀN TẤT BENCHMARK PURE-RUST RESAMPLE TRÊN DỮ LIỆU THẬT!");
    info!("================================================================================");

    Ok(())
}
