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

    // V1-B Isolation-First DNA_WIDTH = 28 (IndicatorsConfig 10 + Momentum 6 + Risk 7 + MacroRegime 5)
    let rank_1_dna = vec![
        // Indicators (10): macro_tf="15m", adx.period, bb_mom.period, bb_mom.nbdev, bb_mom.tf="5m", atr_sl.period, atr_signal.period, natr.period, micro_chaos.period, vol_z.lookback
        0.0, 14.0, 20.0, 2.0, 2.0, 14.0, 14.0, 14.0, 5.0, 60.0,
        // TacticalMomentum (6): vol_z_threshold, struct_sl_buffer_atr, min_clv, max_adverse_force, squeeze_threshold, max_breakout_extension_atr
        2.0, 0.50, 0.20, 0.15, 0.40, 2.80,
        // RiskStopParams (7): trend_be_trigger_r, reversion_be_trigger_r, trend_lock_r, reversion_lock_r, max_profit_lock_ratio, chaos_tighten_strength, max_stagnant_hold_mins
        1.20, 0.70, 3.50, 1.00, 0.55, 0.40, 180.0,
        // MacroRegimeConfig (5): min_trending_er, min_trending_adx, trend_hysteresis_pct, chaos_veto_threshold, min_natr_friction_mult
        0.35, 25.0, 0.15, 0.65, 2.25,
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
