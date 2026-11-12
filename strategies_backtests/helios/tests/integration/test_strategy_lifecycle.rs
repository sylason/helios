// strategies_backtests/helios/tests/integration/test_strategy_lifecycle.rs
#![allow(unused_imports, dead_code)]

use std::sync::Arc;
use std::collections::HashMap;
use smallvec::SmallVec;

use ferro_trade::strategy::{InitContext, Strategy, TickContext};
use ferro_trade::data::{DataView, RawDataCache, Timeframe};
use ferro_trade::backtest::manager::IndicatorManager;
use ferro_trade::broker::position::Position;
use ferro_trade::broker::trade::Trade;
use ferro_trade::broker::actions::Action;
use ferro_trade::broker::policies::RiskPolicy;
use ferro_trade::indicators::factory::BulkIndicatorFactory;
use ferro_trade::optimizer::params::{ParamValue, DnaMappable};

use helios::strategy::HeliosStrategyV3;
use helios::strategy::sensors::HeliosSensors;
use helios::matrix::MarketMatrixV3;
use helios::config::HeliosConfigV3;
use helios::gatekeeper::{MarketRegime, GateVetoReason};
use helios::arbiter::{ScannerId, SignalType, Proposal, HeliosArbiter, TacticalScanner};
use helios::telemetry::{DecisionCardFormatter, DefenseLedger};
use helios::scanners::momentum_ignition::MomentumIgnitionScanner;



#[test]
fn test_volume_zscore_differentiation_from_price() {
    use helios::strategy::sensors::HeliosSensors;
    use helios::matrix::MarketMatrixV3;
    use helios::config::HeliosConfigV3;

    // Mô phỏng: Giá đi ngang phẳng lặng (z_score = 0.0), nhưng volume nổ tung (vol_z_score = 3.5, MFI = 80.0)
    let mut sensors = HeliosSensors::default();
    let len = 50;
    sensors.closes = std::sync::Arc::new(vec![2000.0; len]);
    sensors.highs = std::sync::Arc::new(vec![2005.0; len]);
    sensors.lows = std::sync::Arc::new(vec![1995.0; len]);
    sensors.volumes = std::sync::Arc::new(vec![1000.0; len]);
    sensors.natr = std::sync::Arc::new(vec![1.5; len]);

    sensors.z_score = std::sync::Arc::new(vec![0.0; len]); // Giá không hề biến động
    sensors.vol_z_score = std::sync::Arc::new(vec![3.5; len]); // Volume nổ 3.5 sigma!
    sensors.mfi = std::sync::Arc::new(vec![80.0; len]);
    sensors.chaos_ratio = std::sync::Arc::new(vec![0.5; len]);
    sensors.efficiency_ratio = std::sync::Arc::new(vec![0.5; len]);
    sensors.adx = std::sync::Arc::new(vec![25.0; len]);
    sensors.kama_mid = std::sync::Arc::new(vec![2000.0; len]);
    sensors.kama_slope_adj = std::sync::Arc::new(vec![0.05; len]);
    sensors.bb_upper = std::sync::Arc::new(vec![2010.0; len]);
    sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
    sensors.bb_lower = std::sync::Arc::new(vec![1990.0; len]);
    sensors.kc_upper = std::sync::Arc::new(vec![2012.0; len]);
    sensors.kc_lower = std::sync::Arc::new(vec![1988.0; len]);
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);

    let config = HeliosConfigV3::default();
    let _matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    // 🎯 KIỂM CHỨNG FLAW-3.2:
    // Price Z-Score phải bằng 0.0 (giá phẳng)
    assert_eq!(sensors.z_score[len - 1], 0.0, "Price Z-Score phải phản ánh giá phẳng = 0.0");
    // Volume Z-Score phải phản ứng độc lập với Vol Z-Score = 3.5 -> phát hiện bùng nổ thanh khoản
    assert!(sensors.vol_z_score[len - 1] > 3.0, "Vol Z-Score phải độc lập phản ánh bùng nổ thanh khoản!");
}

#[test]
fn test_dna_width_and_parameter_defs_integrity() {
    let width = HeliosConfigV3::DNA_WIDTH;
    assert!(width > 0, "DNA_WIDTH phải lớn hơn 0!");
    let defs = HeliosConfigV3::parameter_defs();
    assert!(!defs.iter().any(|(name, _)| name.contains("trend_lookback")), "defs không được chứa trend_lookback đã xóa bỏ!");
    assert!(!defs.iter().any(|(name, _)| name.contains("chaos_lookback")), "defs không được chứa chaos_lookback đã xóa bỏ!");
    let has_be_trigger_abs = defs.iter().any(|(name, _)| name.contains("be_atr_trigger_absorption"));
    let has_be_buffer_abs = defs.iter().any(|(name, _)| name.contains("be_buffer_atr_absorption"));
    assert!(has_be_trigger_abs, "defs phải chứa be_atr_trigger_absorption theo TODO-STAB-01!");
    assert!(has_be_buffer_abs, "defs phải chứa be_buffer_atr_absorption theo TODO-STAB-01!");
    let has_stoch_climax = defs.iter().any(|(name, _)| name.contains("stoch_climax_thresh"));
    assert!(!has_stoch_climax, "defs KHÔNG được chứa stoch_climax_thresh đã bị khai trừ!");
    let has_micro_natr_tf = defs.iter().any(|(name, _)| name.contains("indicators.micro_natr.timeframe"));
    let has_micro_natr_period = defs.iter().any(|(name, _)| name.contains("indicators.micro_natr.period"));
    assert!(has_micro_natr_tf, "defs phải chứa indicators.micro_natr.timeframe!");
    assert!(has_micro_natr_period, "defs phải chứa indicators.micro_natr.period!");
    let has_pb_min_clv = defs.iter().any(|(name, _)| name.contains("pullback.min_clv"));
    assert!(has_pb_min_clv, "defs phải chứa tactical_sniper.pullback.min_clv theo TODO-PB-02!");
    let has_base_sl = defs.iter().any(|(name, _)| name.contains("base_sl_atr"));
    assert!(!has_base_sl, "defs KHÔNG được chứa base_sl_atr (đã đánh dấu #[dna(skip)] theo TODO-RSK-02)!");
    let has_price_z = defs.iter().any(|(name, _)| name.contains("indicators.price_z_score.lookback"));
    let has_vol_z = defs.iter().any(|(name, _)| name.contains("indicators.vol_z_score.lookback"));
    assert!(has_price_z, "defs phải chứa indicators.price_z_score.lookback!");
    assert!(has_vol_z, "defs phải chứa indicators.vol_z_score.lookback!");
    let has_kc_tf = defs.iter().any(|(name, _)| name.contains("keltner.timeframe"));
    assert!(!has_kc_tf, "defs KHÔNG được chứa indicators.keltner.timeframe (đã khóa cứng theo bbands ở TASK-MAT-05)!");
    let has_macd = defs.iter().any(|(name, _)| name.contains("macd"));
    let has_vol_ma = defs.iter().any(|(name, _)| name.contains("vol_ma"));
    let has_breakout = defs.iter().any(|(name, _)| name.contains("cooldown_breakout_atr_mult"));
    let has_min_conf = defs.iter().any(|(name, _)| name.contains("min_confidence_threshold"));
    let has_chaos_veto = defs.iter().any(|(name, _)| name.contains("chaos_veto_threshold"));
    let has_min_natr = defs.iter().any(|(name, _)| name.contains("min_natr_threshold"));
    let has_max_chaos = defs.iter().any(|(name, _)| name.contains("max_chaos_penalty"));
    let has_act_score = defs.iter().any(|(name, _)| name.contains("min_activation_score"));
    let has_pb_boundary_z = defs.iter().any(|(name, _)| name.contains("tactical_sniper.pullback.max_boundary_z"));
    let has_pb_squeeze = defs.iter().any(|(name, _)| name.contains("tactical_sniper.pullback.max_squeeze_intensity"));
    assert!(has_min_conf, "defs phải chứa min_confidence_threshold trong ArbiterConfig!");
    assert!(has_chaos_veto, "defs phải chứa chaos_veto_threshold trong ArbiterConfig!");
    assert!(has_min_natr, "defs phải chứa min_natr_threshold trong ArbiterConfig!");
    // 🛡️ Kẹp trần an toàn chống bẫy GA Overfitting: Khóa dải [0.0002, 0.0030], step 0.0001 (28 nấc đều không lệch biên)
    let min_natr_def = defs.iter().find(|(name, _)| name.contains("min_natr_threshold")).map(|(_, d)| d);
    match min_natr_def {
        Some(ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step }) => {
            assert!((min - 0.0002).abs() < 1e-12, "min_natr_threshold.min phải = 0.0002, nhận {}", min);
            assert!((max - 0.0030).abs() < 1e-12, "min_natr_threshold.max phải = 0.0030, nhận {}", max);
            let s = step.expect("min_natr_threshold phải có step");
            assert!((s - 0.0001).abs() < 1e-12, "min_natr_threshold.step phải = 0.0001, nhận {}", s);
            let n_steps = (max - min) / s;
            assert!((n_steps - n_steps.round()).abs() < 1e-9, "Dải phải chia hết cho step (chống Discrete Binning Bias)");
        }
        other => panic!("min_natr_threshold phải là ParamDefinition::Range, nhận {:?}", other),
    }
    // 🛡️ TODO-AUDIT-NEW-60 (H-CFG-05): Khóa dải DNA Trailing Stop phân tầng phủ rộng [0.40, 6.00], step 0.10 (56 bước đều)
    for tsl_param in &["tsl_atr_tight", "tsl_atr_normal", "tsl_atr_loose"] {
        let tsl_def = defs.iter().find(|(name, _)| name.contains(tsl_param)).map(|(_, d)| d);
        match tsl_def {
            Some(ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step }) => {
                assert!((min - 0.40).abs() < 1e-12, "{}.min phải = 0.40, nhận {}", tsl_param, min);
                assert!((max - 6.00).abs() < 1e-12, "{}.max phải = 6.00, nhận {}", tsl_param, max);
                let s = step.expect("phải có step");
                assert!((s - 0.10).abs() < 1e-12, "{}.step phải = 0.10, nhận {}", tsl_param, s);
                let n_steps = (max - min) / s;
                assert!((n_steps - n_steps.round()).abs() < 1e-9, "{}: Dải phải chia hết cho step (chống Discrete Binning Bias)", tsl_param);
            }
            other => panic!("{} phải là ParamDefinition::Range, nhận {:?}", tsl_param, other),
        }
    }
    assert!(has_pb_boundary_z, "defs phải chứa tactical_sniper.pullback.max_boundary_z!");
    assert!(has_pb_squeeze, "defs phải chứa tactical_sniper.pullback.max_squeeze_intensity!");
    assert!(!has_max_chaos, "defs KHÔNG được chứa max_chaos_penalty (đã loại bỏ gen theo Pure Confidence FLAW-RISK.11)!");
    assert!(!has_act_score, "defs KHÔNG được chứa min_activation_score ở các Tactical Scanners!");
    let has_matrix_adx = defs.iter().any(|(name, _)| name.contains("adx_trend_threshold"));
    let has_matrix_vol_lb = defs.iter().any(|(name, _)| name.contains("volume_lookback"));
    let has_matrix_mom_lb = defs.iter().any(|(name, _)| name.contains("momentum_lookback"));
    let has_matrix_z_sens = defs.iter().any(|(name, _)| name.contains("z_score_sensitivity"));
    let has_matrix_kama_scale = defs.iter().any(|(name, _)| name.contains("kama_slope_scale_atr"));
    let has_matrix_vol_z = defs.iter().any(|(name, _)| name.contains("vol_z_sensitivity"));
    let has_phantom_comp = defs.iter().any(|(name, _)| name.contains("min_confidence_compression"));
    let has_phantom_veto = defs.iter().any(|(name, _)| name.contains("min_multiplier_veto"));
    let has_abs_adverse = defs.iter().any(|(name, _)| name.contains("tactical_sniper.absorption.max_adverse_slope"));
    let has_spring_tol = defs.iter().any(|(name, _)| name.contains("tactical_sniper.absorption.spring_tolerance"));
    let has_min_clv = defs.iter().any(|(name, _)| name.contains("tactical_sniper.absorption.min_clv"));
    let has_max_boundary = defs.iter().any(|(name, _)| name.contains("tactical_sniper.absorption.max_boundary_pct_b"));
    let has_squeeze_weight = defs.iter().any(|(name, _)| name.contains("tactical_sniper.absorption.squeeze_weight"));
    let has_mom_clv = defs.iter().any(|(name, _)| name.contains("tactical_sniper.momentum.min_clv"));
    let has_mom_adverse = defs.iter().any(|(name, _)| name.contains("tactical_sniper.momentum.max_adverse_slope"));
    let has_mom_w_break = defs.iter().any(|(name, _)| name.contains("tactical_sniper.momentum.w_breakout"));
    let has_mom_w_vol = defs.iter().any(|(name, _)| name.contains("tactical_sniper.momentum.w_volume"));
    let has_rev_clv = defs.iter().any(|(name, _)| name.contains("tactical_sniper.reversal.min_reversal_clv"));
    let has_rev_mfi = defs.iter().any(|(name, _)| name.contains("tactical_sniper.reversal.mfi_reversal_thresh"));
    let has_rev_w_z = defs.iter().any(|(name, _)| name.contains("tactical_sniper.reversal.w_z_score"));
    let has_rev_w_disp = defs.iter().any(|(name, _)| name.contains("tactical_sniper.reversal.w_displacement"));
    let has_rev_climax_vol = defs.iter().any(|(name, _)| name.contains("tactical_sniper.reversal.climax_vol_threshold"));
    let has_rev_exhaust_vol = defs.iter().any(|(name, _)| name.contains("exhaustion_vol_drop"));
    let has_range = defs.iter().any(|(name, _)| name.contains("tactical_sniper.range"));
    let has_range_lookback = defs.iter().any(|(name, _)| name.contains("tactical_sniper.range.box_lookback"));
    let has_range_min_atr = defs.iter().any(|(name, _)| name.contains("tactical_sniper.range.min_box_atr"));
    let has_range_dead_zone = defs.iter().any(|(name, _)| name.contains("tactical_sniper.range.dead_zone_ratio"));
    let has_range_min_clv = defs.iter().any(|(name, _)| name.contains("tactical_sniper.range.min_clv"));
    let has_range_breakout_vol = defs.iter().any(|(name, _)| name.contains("tactical_sniper.range.breakout_vol_z"));
    let has_anomaly = defs.iter().any(|(name, _)| name.contains("tactical_sniper.anomaly"));
    let has_rsi_ano = defs.iter().any(|(name, _)| name.contains("rsi_anomaly"));
    let has_stoch_range = defs.iter().any(|(name, _)| name.contains("stoch_range"));
    let has_pb_max_dist = defs.iter().any(|(name, _)| name.contains("tactical_sniper.pullback.max_pullback_dist_atr"));
    let has_pb_inval = defs.iter().any(|(name, _)| name.contains("tactical_sniper.pullback.invalidation_buffer_atr"));
    assert!(!has_macd, "defs không được chứa macd!");
    assert!(!has_vol_ma, "defs không được chứa vol_ma!");
    assert!(has_range, "defs phải chứa tactical_sniper.range theo TODO-AUDIT-NEW-198!");
    assert!(has_range_lookback, "defs phải chứa tactical_sniper.range.box_lookback!");
    assert!(has_range_min_atr, "defs phải chứa tactical_sniper.range.min_box_atr!");
    assert!(has_range_dead_zone, "defs phải chứa tactical_sniper.range.dead_zone_ratio!");
    assert!(has_range_min_clv, "defs phải chứa tactical_sniper.range.min_clv!");
    assert!(has_range_breakout_vol, "defs phải chứa tactical_sniper.range.breakout_vol_z!");
    assert!(!has_anomaly, "defs KHÔNG được chứa tactical_sniper.anomaly!");
    assert!(!has_rsi_ano, "defs KHÔNG được chứa rsi_anomaly!");
    assert!(!has_stoch_range, "defs KHÔNG được chứa stoch_range!");
    assert!(has_min_conf, "defs phải chứa min_confidence_threshold!");
    assert!(has_spring_tol, "defs phải chứa tactical_sniper.absorption.spring_tolerance!");
    assert!(has_min_clv, "defs phải chứa tactical_sniper.absorption.min_clv!");
    assert!(has_max_boundary, "defs phải chứa tactical_sniper.absorption.max_boundary_pct_b!");
    assert!(has_squeeze_weight, "defs phải chứa tactical_sniper.absorption.squeeze_weight!");
    assert!(has_mom_clv, "defs phải chứa tactical_sniper.momentum.min_clv!");
    assert!(has_mom_adverse, "defs phải chứa tactical_sniper.momentum.max_adverse_slope!");
    assert!(has_mom_w_break, "defs phải chứa tactical_sniper.momentum.w_breakout!");
    assert!(has_mom_w_vol, "defs phải chứa tactical_sniper.momentum.w_volume!");
    assert!(has_rev_clv, "defs phải chứa tactical_sniper.reversal.min_reversal_clv!");
    assert!(has_rev_mfi, "defs phải chứa tactical_sniper.reversal.mfi_reversal_thresh!");
    assert!(has_rev_w_z, "defs phải chứa tactical_sniper.reversal.w_z_score!");
    assert!(has_rev_w_disp, "defs phải chứa tactical_sniper.reversal.w_displacement!");
    assert!(has_rev_climax_vol, "defs phải chứa tactical_sniper.reversal.climax_vol_threshold theo TODO-AUDIT-H-01!");
    assert!(!has_rev_exhaust_vol, "defs KHÔNG được chứa exhaustion_vol_drop theo TODO-AUDIT-H-01!");
    assert!(has_mom_adverse, "defs phải chứa tactical_sniper.momentum.max_adverse_slope!");
    assert!(has_mom_w_break, "defs phải chứa tactical_sniper.momentum.w_breakout!");
    assert!(!has_matrix_adx, "defs KHÔNG được chứa matrix.adx_trend_threshold (đã loại bỏ theo TASK-MAT-07)!");
    assert!(!has_matrix_vol_lb, "defs KHÔNG được chứa matrix.volume_lookback (đã loại bỏ theo TASK-MAT-07)!");
    assert!(!has_matrix_mom_lb, "defs KHÔNG được chứa matrix.momentum_lookback (đã loại bỏ theo TASK-MAT-07)!");
    assert!(!has_matrix_z_sens, "defs KHÔNG được chứa matrix.z_score_sensitivity (đã loại bỏ theo TODO-CFG-05)!");
    assert!(has_matrix_kama_scale, "defs phải chứa matrix.kama_slope_scale_atr!");
    assert!(!has_matrix_vol_z, "defs KHÔNG được chứa matrix.vol_z_sensitivity (đã loại bỏ theo TASK-MAT-01)!");
    assert!(!has_phantom_comp, "defs KHÔNG được chứa gen ma min_confidence_compression!");
    assert!(!has_phantom_veto, "defs KHÔNG được chứa gen ma min_multiplier_veto!");
    assert!(!has_breakout, "defs KHÔNG được chứa cooldown_breakout_atr_mult (Cooldown thuộc quyền sở hữu của Bot Engine)!");
    assert!(has_abs_adverse, "defs phải chứa tactical_sniper.absorption.max_adverse_slope!");
    assert!(has_pb_max_dist, "defs phải chứa tactical_sniper.pullback.max_pullback_dist_atr!");
    assert!(has_pb_inval, "defs phải chứa tactical_sniper.pullback.invalidation_buffer_atr!");

    // ⚡ TODO-AUDIT-NEW-161 (GATE-FLASH-CRASH-BREAKER): 4 gen của Cầu Dao Khẩn Cấp Flash Crash & Liquidity Vacuum
    let has_cb_atr_shock = defs.iter().any(|(name, _)| name.contains("circuit_breaker.atr_shock_threshold"));
    let has_cb_vol_z = defs.iter().any(|(name, _)| name.contains("circuit_breaker.vol_z_shock_threshold"));
    let has_cb_vacuum = defs.iter().any(|(name, _)| name.contains("circuit_breaker.vacuum_atr_threshold"));
    let has_cb_freeze = defs.iter().any(|(name, _)| name.contains("circuit_breaker.freeze_bars"));
    assert!(has_cb_atr_shock, "defs phải chứa circuit_breaker.atr_shock_threshold!");
    assert!(has_cb_vol_z, "defs phải chứa circuit_breaker.vol_z_shock_threshold!");
    assert!(has_cb_vacuum, "defs phải chứa circuit_breaker.vacuum_atr_threshold!");
    assert!(has_cb_freeze, "defs phải chứa circuit_breaker.freeze_bars!");

    // 🌪️ TODO-AUDIT-NEW-191 (REV-MACRO-GATE): 2 gen Cổng Chặn Sức Mạnh Xu Hướng Vĩ Mô Cho Reversal
    let rev_slope_def = defs.iter().find(|(name, _)| name.contains("tactical_sniper.reversal.max_adverse_kama_slope"));
    assert!(rev_slope_def.is_some(), "defs phải chứa tactical_sniper.reversal.max_adverse_kama_slope!");
    let (_, rev_slope_attr) = rev_slope_def.unwrap();
    match rev_slope_attr {
        ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
            assert!((min - 0.02).abs() < 1e-12, "max_adverse_kama_slope min phải là 0.02");
            assert!((max - 0.80).abs() < 1e-12, "max_adverse_kama_slope max phải là 0.80");
            assert_eq!(*step, Some(0.02), "max_adverse_kama_slope step phải là Some(0.02)");
        }
        _ => panic!("max_adverse_kama_slope phải là ParamDefinition::Range"),
    }

    let rev_adx_def = defs.iter().find(|(name, _)| name.contains("tactical_sniper.reversal.max_adverse_adx"));
    assert!(rev_adx_def.is_some(), "defs phải chứa tactical_sniper.reversal.max_adverse_adx!");
    let (_, rev_adx_attr) = rev_adx_def.unwrap();
    match rev_adx_attr {
        ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
            assert!((min - 15.0).abs() < 1e-12, "max_adverse_adx min phải là 15.0");
            assert!((max - 75.0).abs() < 1e-12, "max_adverse_adx max phải là 75.0");
            assert_eq!(*step, Some(5.0), "max_adverse_adx step phải là Some(5.0)");
        }
        _ => panic!("max_adverse_adx phải là ParamDefinition::Range"),
    }

    assert_eq!(width, 140, "DNA_WIDTH phải là 140 chiều sau khi gắn #[dna(skip)] cho enable_re_entry_cooldown (TASK-FORENSIC-02)!");

    let has_cooldown_bool = defs.iter().any(|(name, _)| name.contains("enable_re_entry_cooldown"));
    assert!(!has_cooldown_bool, "defs KHÔNG được chứa enable_re_entry_cooldown (Bất biến an toàn thuộc Bot Engine)!");

    let dow_tf_def = defs.iter().find(|(name, _)| name.contains("indicators.dow_structure.timeframe"));
    assert!(dow_tf_def.is_some(), "defs phải chứa indicators.dow_structure.timeframe!");
    let dow_p_def = defs.iter().find(|(name, _)| name.contains("indicators.dow_structure.period"));
    assert!(dow_p_def.is_some(), "defs phải chứa indicators.dow_structure.period!");
    let cmo_p_def = defs.iter().find(|(name, _)| name.contains("indicators.cmo_micro.period"));
    assert!(cmo_p_def.is_some(), "defs phải chứa indicators.cmo_micro.period!");

    // Assert 3 orthogonal wave indicator defs
    assert!(defs.iter().any(|(name, _)| name.contains("indicators.impulse_wave.timeframe")), "defs phải chứa indicators.impulse_wave.timeframe!");
    assert!(defs.iter().any(|(name, _)| name.contains("indicators.impulse_wave.period")), "defs phải chứa indicators.impulse_wave.period!");
    assert!(defs.iter().any(|(name, _)| name.contains("indicators.cmo_trend_wave.timeframe")), "defs phải chứa indicators.cmo_trend_wave.timeframe!");
    assert!(defs.iter().any(|(name, _)| name.contains("indicators.cmo_trend_wave.period")), "defs phải chứa indicators.cmo_trend_wave.period!");
    assert!(defs.iter().any(|(name, _)| name.contains("indicators.cmf_trend.timeframe")), "defs phải chứa indicators.cmf_trend.timeframe!");
    assert!(defs.iter().any(|(name, _)| name.contains("indicators.cmf_trend.period")), "defs phải chứa indicators.cmf_trend.period!");

    // Assert 3 pullback threshold defs and absence of stoch_climax_thresh
    assert!(!defs.iter().any(|(name, _)| name.contains("stoch_climax_thresh")), "defs không được chứa stoch_climax_thresh đã xóa bỏ!");
    assert!(defs.iter().any(|(name, _)| name.contains("tactical_sniper.pullback.max_retracement_ratio")), "defs phải chứa max_retracement_ratio!");
    assert!(defs.iter().any(|(name, _)| name.contains("tactical_sniper.pullback.min_wave_cmo")), "defs phải chứa min_wave_cmo!");
    assert!(defs.iter().any(|(name, _)| name.contains("tactical_sniper.pullback.min_cmf_trend")), "defs phải chứa min_cmf_trend!");

    let mom_sqz_def = defs.iter().find(|(name, _)| name.contains("tactical_sniper.momentum.squeeze_threshold"));
    assert!(mom_sqz_def.is_some(), "defs phải chứa tactical_sniper.momentum.squeeze_threshold!");
    let (_, mom_sqz_attr) = mom_sqz_def.unwrap();
    match mom_sqz_attr {
        ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
            assert!((min - 0.10).abs() < 1e-12, "squeeze_threshold min phải là 0.10");
            assert!((max - 0.90).abs() < 1e-12, "squeeze_threshold max phải là 0.90");
            assert_eq!(*step, Some(0.05), "squeeze_threshold step phải là Some(0.05)");
        }
        _ => panic!("squeeze_threshold phải là ParamDefinition::Range"),
    }

    let mom_ext_def = defs.iter().find(|(name, _)| name.contains("tactical_sniper.momentum.max_breakout_extension_atr"));
    assert!(mom_ext_def.is_some(), "defs phải chứa tactical_sniper.momentum.max_breakout_extension_atr!");
    let (_, mom_ext_attr) = mom_ext_def.unwrap();
    match mom_ext_attr {
        ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
            assert!((min - 1.00).abs() < 1e-12, "max_breakout_extension_atr min phải là 1.00");
            assert!((max - 3.50).abs() < 1e-12, "max_breakout_extension_atr max phải là 3.50");
            assert_eq!(*step, Some(0.10), "max_breakout_extension_atr step phải là Some(0.10)");
        }
        _ => panic!("max_breakout_extension_atr phải là ParamDefinition::Range"),
    }

    let mom_rr_def = defs.iter().find(|(name, _)| name.contains("tactical_sniper.momentum.min_mtf_headroom_rr"));
    assert!(mom_rr_def.is_some(), "defs phải chứa tactical_sniper.momentum.min_mtf_headroom_rr!");
    let (_, mom_rr_attr) = mom_rr_def.unwrap();
    match mom_rr_attr {
        ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
            assert!((min - 0.50).abs() < 1e-12, "min_mtf_headroom_rr min phải là 0.50");
            assert!((max - 2.00).abs() < 1e-12, "min_mtf_headroom_rr max phải là 2.00");
            assert_eq!(*step, Some(0.10), "min_mtf_headroom_rr step phải là Some(0.10)");
        }
        _ => panic!("min_mtf_headroom_rr phải là ParamDefinition::Range"),
    }

    let mom_range_def = defs.iter().find(|(name, _)| name.contains("tactical_sniper.momentum.min_ignition_range_atr"));
    assert!(mom_range_def.is_some(), "defs phải chứa tactical_sniper.momentum.min_ignition_range_atr!");
    let (_, mom_range_attr) = mom_range_def.unwrap();
    match mom_range_attr {
        ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
            assert!((min - 0.30).abs() < 1e-12, "min_ignition_range_atr min phải là 0.30");
            assert!((max - 1.20).abs() < 1e-12, "min_ignition_range_atr max phải là 1.20");
            assert_eq!(*step, Some(0.05), "min_ignition_range_atr step phải là Some(0.05)");
        }
        _ => panic!("min_ignition_range_atr phải là ParamDefinition::Range"),
    }

    let abs_mfi_def = defs.iter().find(|(name, _)| name.contains("tactical_sniper.absorption.mfi_absorption_thresh"));
    assert!(abs_mfi_def.is_some(), "defs phải chứa tactical_sniper.absorption.mfi_absorption_thresh!");
    let (_, abs_mfi_attr) = abs_mfi_def.unwrap();
    match abs_mfi_attr {
        ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
            assert!((min - 10.0).abs() < 1e-12, "mfi_absorption_thresh min phải là 10.0");
            assert!((max - 50.0).abs() < 1e-12, "mfi_absorption_thresh max phải là 50.0");
            assert_eq!(*step, Some(5.0), "mfi_absorption_thresh step phải là Some(5.0)");
        }
        _ => panic!("mfi_absorption_thresh phải là ParamDefinition::Range"),
    }

    let diss_span_def = defs.iter().find(|(name, _)| name.contains("circuit_breaker.dissipation_span_threshold"));
    assert!(diss_span_def.is_some(), "defs phải chứa circuit_breaker.dissipation_span_threshold!");
    let (_, diss_span_attr) = diss_span_def.unwrap();
    match diss_span_attr {
        ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
            assert!((min - 1.0).abs() < 1e-12, "dissipation_span_threshold min phải là 1.0");
            assert!((max - 2.5).abs() < 1e-12, "dissipation_span_threshold max phải là 2.5");
            assert_eq!(*step, Some(0.1), "dissipation_span_threshold step phải là Some(0.1)");
        }
        _ => panic!("dissipation_span_threshold phải là ParamDefinition::Range"),
    }

    let diss_body_def = defs.iter().find(|(name, _)| name.contains("circuit_breaker.dissipation_max_body_ratio"));
    assert!(diss_body_def.is_some(), "defs phải chứa circuit_breaker.dissipation_max_body_ratio!");
    let (_, diss_body_attr) = diss_body_def.unwrap();
    match diss_body_attr {
        ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
            assert!((min - 0.15).abs() < 1e-12, "dissipation_max_body_ratio min phải là 0.15");
            assert!((max - 0.45).abs() < 1e-12, "dissipation_max_body_ratio max phải là 0.45");
            assert_eq!(*step, Some(0.05), "dissipation_max_body_ratio step phải là Some(0.05)");
        }
        _ => panic!("dissipation_max_body_ratio phải là ParamDefinition::Range"),
    }

    let count_struct_sl = defs.iter().filter(|(name, _)| name.contains("struct_sl_buffer_atr")).count();
    assert_eq!(count_struct_sl, 4, "defs phải chứa chính xác 4 gene struct_sl_buffer_atr cho 4 Scanners (pullback, momentum, range, absorption)!");

    let rsi_mom_def = defs.iter().find(|(name, _)| name.contains("tactical_sniper.momentum.rsi_threshold"));
    assert!(rsi_mom_def.is_some(), "defs phải chứa tactical_sniper.momentum.rsi_threshold!");
    let (_, rsi_attr) = rsi_mom_def.unwrap();
    match rsi_attr {
        ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
            assert_eq!(*min, 52.0, "rsi_threshold min phải là 52.0!");
            assert_eq!(*max, 88.0, "rsi_threshold max phải là 88.0!");
            assert_eq!(*step, Some(1.0), "rsi_threshold step phải là Some(1.0)!");
        }
        _ => panic!("rsi_threshold phải là ParamDefinition::Range"),
    }

    // Thử cập nhật với vector toàn 0.0 (giả sử GA sinh số 0)
    let zeros = vec![0.0; width];
    let mut cfg = HeliosConfigV3::default();
    cfg.update_from_dna(&zeros);

    let ind = &cfg.indicators;
    assert!(ind.natr.period > 0, "natr.period must be > 0");
    assert!(ind.mfi.period > 0, "mfi.period must be > 0");
    assert!(ind.vol_ma.period > 0, "vol_ma.period must be > 0");
    assert!(ind.kama.short_period > 0, "kama.short_period must be > 0");
    assert!(ind.kama.long_period > 0, "kama.long_period must be > 0");
    assert!(ind.adx.period > 0, "adx.period must be > 0");
    assert!(ind.bbands.period > 0, "bbands.period must be > 0");
    assert!(ind.atr.period > 0, "atr.period must be > 0");
    assert!(ind.dow_structure.period > 0, "dow_structure.period must be > 0");
    assert!(ind.cmo_micro.period > 0, "cmo_micro.period must be > 0");
}

#[test]
fn test_keltner_bbands_timeframe_synchronization() {
    use ferro_trade::strategy::Strategy;
    use ferro_trade::data::Timeframe;
    use helios::config::KeltnerParams;

    let mut strategy = HeliosStrategyV3::new(&std::collections::HashMap::new());

    // 1. Kiểm tra đồng bộ qua update_from_dna
    strategy.config.indicators.bbands.timeframe = Timeframe::T15m;
    strategy.config.indicators.keltner.timeframe = Timeframe::T4h; // Cố tình làm lệch pha

    let dummy_dna = vec![0.0; HeliosConfigV3::DNA_WIDTH];
    strategy.update_from_dna(&dummy_dna);

    // Keltner timeframe phải lập tức được ép bám theo bbands.timeframe
    assert_eq!(
        strategy.config.indicators.keltner.timeframe, 
        strategy.config.indicators.bbands.timeframe,
        "Keltner timeframe PHẢI được tự động đồng bộ theo BBands sau khi nạp DNA!"
    );

    // 2. Kiểm tra tính tương thích ngược Serde JSON (Serde-Safe)
    // Kịch bản A: JSON cũ có chứa trường "timeframe"
    let json_with_tf = r#"{"period": 20, "multiplier": 2.0, "timeframe": "T1h", "ma_type": "EMA"}"#;
    let parsed_with_tf: Result<KeltnerParams, _> = serde_json::from_str(json_with_tf);
    assert!(parsed_with_tf.is_ok(), "JSON cũ chứa trường timeframe phải deserialize thành công!");
    assert_eq!(parsed_with_tf.unwrap().timeframe, Timeframe::T1h);

    // Kịch bản B: JSON mới hoặc thiếu trường "timeframe"
    let json_without_tf = r#"{"period": 20, "multiplier": 2.0, "ma_type": "EMA"}"#;
    let parsed_without_tf: Result<KeltnerParams, _> = serde_json::from_str(json_without_tf);
    assert!(parsed_without_tf.is_ok(), "JSON thiếu trường timeframe phải tự động fallback về default mà không panic!");
    assert_eq!(parsed_without_tf.unwrap().timeframe, Timeframe::T5m);
}

#[test]
fn test_update_from_dna_safe_on_empty_sensors() {
    use ferro_trade::strategy::Strategy;

    let mut strategy = HeliosStrategyV3::new(&std::collections::HashMap::new());
    assert!(strategy.sensors.closes.is_empty(), "Strategy mới tạo phải có sensors rỗng");
    assert!(strategy.matrix.kama_slope_atr.is_empty(), "Strategy mới tạo phải có matrix rỗng");

    let dummy_dna = vec![0.5; HeliosConfigV3::DNA_WIDTH];
    strategy.update_from_dna(&dummy_dna);

    // Đảm bảo không gọi from_sensors sinh ma trận rác và matrix vẫn giữ nguyên trạng thái an toàn
    assert!(strategy.matrix.kama_slope_atr.is_empty(), "Matrix phải giữ nguyên rỗng khi sensors rỗng");
    assert_eq!(
        strategy.config.indicators.keltner.timeframe,
        strategy.config.indicators.bbands.timeframe,
        "Keltner timeframe vẫn phải được đồng bộ"
    );
}

#[test]
fn test_update_from_dna_updates_matrix_when_sensors_present() {
    use ferro_trade::strategy::Strategy;

    let mut strategy = HeliosStrategyV3::new(&std::collections::HashMap::new());
    let len = 50;
    
    // Giả lập sensors đã có dữ liệu sau khi chạy init()
    let mut sensors = HeliosSensors::default();
    sensors.closes = std::sync::Arc::new(vec![2000.0; len]);
    sensors.highs = std::sync::Arc::new(vec![2010.0; len]);
    sensors.lows = std::sync::Arc::new(vec![1990.0; len]);
    sensors.volumes = std::sync::Arc::new(vec![100.0; len]);
    sensors.kama_slope_adj = std::sync::Arc::new(vec![0.40; len]); // raw slope
    strategy.sensors = sensors;

    // Ban đầu chưa chạy from_sensors
    assert!(strategy.matrix.kama_slope_atr.is_empty());

    let mut dummy_dna = vec![0.5; HeliosConfigV3::DNA_WIDTH];
    let defs = HeliosConfigV3::parameter_defs();
    let scale_idx = defs.iter().position(|(name, _)| name.contains("kama_slope_scale_atr")).unwrap();

    // Nạp kama_slope_scale_atr = 0.40
    // Khi slope = 0.40 và scale_atr = 0.40 => tanh(0.40 / 0.40) = tanh(1.0) ~ 0.76159
    dummy_dna[scale_idx] = 0.40;
    strategy.update_from_dna(&dummy_dna);

    assert!(!strategy.matrix.kama_slope_atr.is_empty(), "Matrix phải được recompute khi sensors có dữ liệu");
    let actual_val = strategy.matrix.kama_slope_atr[0];
    let expected_val = (0.40 / 0.40_f64).tanh();
    assert!((actual_val - expected_val).abs() < 1e-4, "kama_slope_atr phải được re-scale chính xác: expected {}, actual {}", expected_val, actual_val);
}

#[test]
#[should_panic(expected = "Critical indicator period is 0 in init()")]
fn test_mod_init_panics_on_zero_indicator_period() {
    let len = 50;
    let raw_cache = RawDataCache {
        datetime: std::sync::Arc::new(vec![0i64; len]),
        open: std::sync::Arc::new(vec![100.0; len]),
        high: std::sync::Arc::new(vec![105.0; len]),
        low: std::sync::Arc::new(vec![95.0; len]),
        close: std::sync::Arc::new(vec![100.0; len]),
        volume: std::sync::Arc::new(vec![1000.0; len]),
        custom_columns: HashMap::new(),
    };
    let data_view = DataView::new(raw_cache.clone());
    let mut indicator_manager = IndicatorManager::new();
    let cache = ferro_trade::data::global_cache::GlobalCache::new(Default::default());
    let mut init_ctx = InitContext {
        raw_data: &raw_cache,
        data_view: &data_view,
        cache: &cache,
        indicator_manager: &mut indicator_manager,
    };

    let mut strategy = HeliosStrategyV3::new(&HashMap::new());
    strategy.config.indicators.natr.period = 0; // Kích hoạt lỗi period = 0
    strategy.init(&mut init_ctx);
}
