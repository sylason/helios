// strategies_backtests/helios/examples/v3_run_helios.rs

mod common;

use std::env;
use std::time::Instant;

use ferro_trade::backtest::BacktestBuilder;
use ferro_trade::data::load_csv_raw;
use ferro_trade::optimizer::DnaMappable;
use ferro_trade::stats::StatItem;
use helios::config::HeliosConfigV3;
use helios::strategy::HeliosStrategyV3;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Kích hoạt DEBUG MODE cho V3
    env::set_var("HELIOS_DEBUG", "1");

    println!("=== HELIOS STRATEGY V3: DIAGNOSTIC RUN ===");

    // V3 PA-D1a DNA_WIDTH = 17 (Indicators 7 + Momentum 2 + RiskStopParams 3 + MacroRegime 5)
    // Ghi chú: ví dụ cũ bên dưới giữ làm mốc tham khảo, cần cập nhật vector DNA theo DnaMappable mới khi chạy.
    let rank_1_dna = vec![
        // Indicators (10): macro_tf="15m", trend.period, bb_mom.period, bb_mom.nbdev, bb_mom.tf="5m", atr_sl.period, atr_signal.period, natr.period, micro_chaos.period, vol_z.lookback
        0.0, 14.0, 20.0, 2.0, 2.0, 14.0, 14.0, 14.0, 5.0, 60.0,
        // TacticalMomentum (4): vol_z_threshold, squeeze_threshold, max_breakout_extension_atr, min_flow_dir
        0.50, 0.40, 2.80, -0.30,
        // RiskStopParams (3): sl_buffer_atr, arm_r, trail_buffer_r
        0.50, 1.50, 1.00,
        // MacroRegimeConfig (5): min_trending_er, min_dir_force, trend_hysteresis_pct, chaos_veto_threshold, min_natr_friction_mult
        0.35, 0.20, 0.15, 0.65, 2.25,
    ];
    assert_eq!(rank_1_dna.len(), HeliosConfigV3::DNA_WIDTH);

    let raw = load_csv_raw(common::DATA_PATH).expect("Failed to load data");
    println!("Loaded {} bars.", raw.close.len());

    let backtest = BacktestBuilder::new()
        .raw_data(raw)
        .cash(1000.0)
        .commission(0.0004)
        .margin(1.0)
        .trade_on_close(true)
        .exclusive_orders(true)
        .hedging(false)
        .finalize_trades(true)
        .fractional_unit(Some(common::FRACTIONAL_UNIT))
        .calculate_metrics(&[
            StatItem::ReturnPct, 
            StatItem::TotalTrades, 
            StatItem::MaxDrawdownPct,
        ])
        .build()?;

    let start_time = Instant::now();
    let result = backtest.run_with_dna::<HeliosStrategyV3>(&rank_1_dna)?;
    let elapsed = start_time.elapsed();

    println!("\n=== BACKTEST RESULTS V3 ===");
    println!("Time: {:?}", elapsed);
    println!("Return: {:.2}%", result.stats.return_pct);
    println!("Trades: {}", result.stats.total_trades);
    println!("Max DD: {:.2}%", result.stats.max_drawdown_pct);

    Ok(())
}
