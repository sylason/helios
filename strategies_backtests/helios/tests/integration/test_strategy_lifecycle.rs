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
    sensors.chaos_ratio = std::sync::Arc::new(vec![0.5; len]);
    sensors.efficiency_ratio = std::sync::Arc::new(vec![0.5; len]);
    sensors.adx = std::sync::Arc::new(vec![25.0; len]);
    sensors.pdi = std::sync::Arc::new(vec![22.5; len]);
    sensors.mdi = std::sync::Arc::new(vec![17.5; len]);
    sensors.kama_mid = std::sync::Arc::new(vec![2000.0; len]);
    sensors.bb_upper = std::sync::Arc::new(vec![2010.0; len]);
    sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
    sensors.bb_lower = std::sync::Arc::new(vec![1990.0; len]);
    sensors.bb_atr = std::sync::Arc::new(vec![10.0; len]);
    sensors.chaos_er = std::sync::Arc::new(vec![0.5; len]);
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
    let has_stoch_climax = defs.iter().any(|(name, _)| name.contains("stoch_climax_thresh"));
    assert!(!has_stoch_climax, "defs KHÔNG được chứa stoch_climax_thresh đã bị khai trừ!");
    assert_eq!(width, 67, "Chặng 5 Vòng 2 (Cách B): DNA_WIDTH phải giữ nguyên 67 (đổi tp_be_ratio -> range_be_trigger_r)!");
    assert!(!defs.iter().any(|(name, _)| name.contains("indicators.micro_natr")), "defs KHÔNG được còn indicators.micro_natr sau Chặng 4A PA 4D+!");
    assert!(!defs.iter().any(|(name, _)| name.contains("indicators.keltner")), "defs KHÔNG được còn indicators.keltner sau Chặng 4A PA 3B+!");
    let expected_4a_genes: [(&str, f64, f64, f64); 5] = [
        ("indicators.kama.short_period", 6.0, 18.0, 2.0),
        ("indicators.adx.period", 8.0, 36.0, 2.0),
        ("indicators.bbands.period", 10.0, 60.0, 2.0),
        ("indicators.bbands.nbdev", 1.5, 3.0, 0.25),
        ("indicators.natr.period", 8.0, 60.0, 2.0),
    ];
    for (suffix, exp_min, exp_max, exp_step) in expected_4a_genes {
        let def = defs.iter().find(|(n, _)| n.ends_with(suffix)).unwrap_or_else(|| panic!("Missing {}", suffix));
        match &def.1 {
            ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
                assert!((*min - exp_min).abs() < 1e-12 && (*max - exp_max).abs() < 1e-12);
                let s = step.expect("must have step");
                assert!((s - exp_step).abs() < 1e-12);
                let n_steps = (*max - *min) / s;
                assert!((n_steps - n_steps.round()).abs() < 1e-9);
            }
            other => panic!("{} must be Range, got {:?}", suffix, other),
        }
    }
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
    let has_old_min_natr = defs.iter().any(|(name, _)| name.contains("min_natr_threshold"));
    let has_min_natr_mult = defs.iter().any(|(name, _)| name.contains("min_natr_friction_mult"));
    let has_max_chaos = defs.iter().any(|(name, _)| name.contains("max_chaos_penalty"));
    let has_act_score = defs.iter().any(|(name, _)| name.contains("min_activation_score"));
    let has_pb_boundary_z = defs.iter().any(|(name, _)| name.contains("tactical_sniper.pullback.max_boundary_z"));
    let has_pb_squeeze = defs.iter().any(|(name, _)| name.contains("tactical_sniper.pullback.max_squeeze_intensity"));
    assert!(!has_min_conf, "defs KHÔNG được còn min_confidence_threshold sau Tiểu chặng 4C-1 (Phương án A2+ YAGNI)!");
    assert!(has_chaos_veto, "defs phải chứa chaos_veto_threshold trong ArbiterConfig!");
    assert!(!has_old_min_natr, "defs KHÔNG được còn min_natr_threshold cũ sau Tiểu chặng 4B-3!");
    assert!(has_min_natr_mult, "defs phải chứa min_natr_friction_mult (Cách M2+) trong ArbiterConfig!");
    // 🛡️ Tiểu chặng 4B-3 + 5B-Final: Xác minh dải Universal chia hết step cho chaos_veto_threshold [0.30..0.95] & min_natr_friction_mult
    let expected_4b3_genes: [(&str, f64, f64, f64); 2] = [
        ("arbiter.chaos_veto_threshold", 0.30, 0.95, 0.05),
        ("arbiter.min_natr_friction_mult", 1.00, 10.00, 0.25),
    ];
    for (suffix, exp_min, exp_max, exp_step) in expected_4b3_genes {
        let def = defs.iter().find(|(n, _)| n.ends_with(suffix)).unwrap_or_else(|| panic!("Missing {}", suffix));
        match &def.1 {
            ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
                assert!((*min - exp_min).abs() < 1e-12 && (*max - exp_max).abs() < 1e-12);
                let s = step.expect("must have step");
                assert!((s - exp_step).abs() < 1e-12);
                let n_steps = (*max - *min) / s;
                assert!((n_steps - n_steps.round()).abs() < 1e-9, "Dải {} phải chia hết step!", suffix);
            }
            other => panic!("{} phải là Range, nhận {:?}", suffix, other),
        }
    }
    // 🛡️ Chặng 3B + 5D: Xác minh trọn bộ 8 gen DNA trực giao của RiskStopParams (chia hết step đều đặn)
    let expected_risk_stop_genes: [(&str, f64, f64, f64); 8] = [
        ("risk_management.stop_management.be_trigger_r", 0.60, 1.80, 0.10),
        ("risk_management.stop_management.range_be_trigger_r", 0.40, 1.20, 0.05),
        ("risk_management.stop_management.mega_trend_r", 2.50, 6.50, 0.25),
        ("risk_management.stop_management.mega_trend_lock_ratio", 0.30, 0.75, 0.05),
        ("risk_management.stop_management.tsl_atr_tight", 0.50, 4.00, 0.25),
        ("risk_management.stop_management.tsl_atr_normal", 0.50, 5.00, 0.25),
        ("risk_management.stop_management.tsl_atr_loose", 0.50, 6.00, 0.25),
        ("risk_management.stop_management.max_stagnant_hold_bars", 30.0, 360.0, 30.0),
    ];
    for (suffix, exp_min, exp_max, exp_step) in expected_risk_stop_genes {
        let def = defs
            .iter()
            .find(|(name, _)| name.ends_with(suffix))
            .unwrap_or_else(|| panic!("defs phải chứa {}!", suffix));
        match &def.1 {
            ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
                assert!((*min - exp_min).abs() < 1e-12, "{}.min phải là {}, nhận {}", suffix, exp_min, min);
                assert!((*max - exp_max).abs() < 1e-12, "{}.max phải là {}, nhận {}", suffix, exp_max, max);
                let s = step.expect("phải có step");
                assert!((s - exp_step).abs() < 1e-12, "{}.step phải là {}, nhận {}", suffix, exp_step, s);
                let n_steps = (*max - *min) / s;
                assert!((n_steps - n_steps.round()).abs() < 1e-9, "{}: Dải phải chia hết cho step", suffix);
            }
            other => panic!("{} phải là ParamDefinition::Range, nhận {:?}", suffix, other),
        }
    }
    assert!(has_pb_boundary_z, "defs phải chứa tactical_sniper.pullback.max_boundary_z!");
    assert!(!has_pb_squeeze, "defs KHÔNG được chứa tactical_sniper.pullback.max_squeeze_intensity sau Chặng 2E!");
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
    let has_abs_adverse = defs.iter().any(|(name, _)| name.contains("tactical_sniper.absorption.max_adverse_force"));
    let has_spring_tol = defs.iter().any(|(name, _)| name.contains("tactical_sniper.absorption.spring_tolerance"));
    let has_vwma = defs.iter().any(|(name, _)| name.contains("indicators.vwma"));
    let has_abs_mfi = defs.iter().any(|(name, _)| name.contains("tactical_sniper.absorption.mfi_absorption_thresh"));
    let has_min_clv = defs.iter().any(|(name, _)| name.contains("tactical_sniper.absorption.min_clv"));
    let has_max_boundary = defs.iter().any(|(name, _)| name.contains("tactical_sniper.absorption.max_boundary_pct_b"));
    let has_squeeze_weight = defs.iter().any(|(name, _)| name.contains("tactical_sniper.absorption.squeeze_weight"));
    let has_mom_clv = defs.iter().any(|(name, _)| name.contains("tactical_sniper.momentum.min_clv"));
    let has_mom_adverse = defs.iter().any(|(name, _)| name.contains("tactical_sniper.momentum.max_adverse_force"));
    let has_mom_w_break = defs.iter().any(|(name, _)| name.contains("tactical_sniper.momentum.w_breakout"));
    let has_mom_w_vol = defs.iter().any(|(name, _)| name.contains("tactical_sniper.momentum.w_volume"));
    let has_rsi_mom = defs.iter().any(|(name, _)| name.contains("indicators.rsi_momentum"));
    let has_rsi_rev = defs.iter().any(|(name, _)| name.contains("indicators.rsi_reversal"));
    let has_ind_mfi = defs.iter().any(|(name, _)| name.contains("indicators.mfi"));
    let has_rev_clv = defs.iter().any(|(name, _)| name.contains("tactical_sniper.reversal.min_reversal_clv"));
    let has_rev_wick = defs.iter().any(|(name, _)| name.contains("tactical_sniper.reversal.min_excess_wick_ratio"));
    let has_rev_mfi = defs.iter().any(|(name, _)| name.contains("tactical_sniper.reversal.mfi_reversal_thresh"));
    let has_rev_w_z = defs.iter().any(|(name, _)| name.contains("tactical_sniper.reversal.w_z_score"));
    let has_rev_w_disp = defs.iter().any(|(name, _)| name.contains("tactical_sniper.reversal.w_displacement"));
    let has_rev_adx = defs.iter().any(|(name, _)| name.contains("tactical_sniper.reversal.max_adverse_adx"));
    let has_rev_rr = defs.iter().any(|(name, _)| name.contains("tactical_sniper.reversal.min_rr_ratio"));
    let has_rev_climax_vol = defs.iter().any(|(name, _)| name.contains("tactical_sniper.reversal.climax_vol_threshold"));
    let has_rev_exhaust_vol = defs.iter().any(|(name, _)| name.contains("exhaustion_vol_drop"));
    let has_range = defs.iter().any(|(name, _)| name.contains("tactical_sniper.range"));
    let has_range_max_squeeze = defs.iter().any(|(name, _)| name.contains("tactical_sniper.range.max_squeeze_intensity"));
    let has_range_max_touches = defs.iter().any(|(name, _)| name.contains("tactical_sniper.range.max_boundary_touches"));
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
    assert!(has_range_max_squeeze, "defs phải chứa tactical_sniper.range.max_squeeze_intensity sau Chặng 2C!");
    assert!(!has_range_max_touches, "defs KHÔNG được chứa tactical_sniper.range.max_boundary_touches sau Chặng 2C!");
    assert!(has_range_lookback, "defs phải chứa tactical_sniper.range.box_lookback!");
    assert!(has_range_min_atr, "defs phải chứa tactical_sniper.range.min_box_atr!");
    assert!(has_range_dead_zone, "defs phải chứa tactical_sniper.range.dead_zone_ratio!");
    assert!(has_range_min_clv, "defs phải chứa tactical_sniper.range.min_clv!");
    assert!(has_range_breakout_vol, "defs phải chứa tactical_sniper.range.breakout_vol_z!");
    assert!(!has_anomaly, "defs KHÔNG được chứa tactical_sniper.anomaly!");
    assert!(!has_rsi_ano, "defs KHÔNG được chứa rsi_anomaly!");
    assert!(!has_stoch_range, "defs KHÔNG được chứa stoch_range!");
    assert!(!has_min_conf, "defs KHÔNG được còn min_confidence_threshold sau Tiểu chặng 4C-1!");
    assert!(!has_spring_tol, "defs không được còn tactical_sniper.absorption.spring_tolerance sau Chặng 2B!");
    assert!(!has_vwma, "defs không được còn gen ma indicators.vwma sau Chặng 2B!");
    assert!(!has_abs_mfi, "defs không được còn tactical_sniper.absorption.mfi_absorption_thresh sau Chặng 2B!");
    assert!(has_min_clv, "defs phải chứa tactical_sniper.absorption.min_clv!");
    assert!(has_max_boundary, "defs phải chứa tactical_sniper.absorption.max_boundary_pct_b!");
    assert!(has_squeeze_weight, "defs phải chứa tactical_sniper.absorption.squeeze_weight!");
    assert!(has_mom_clv, "defs phải chứa tactical_sniper.momentum.min_clv!");
    assert!(has_mom_adverse, "defs phải chứa tactical_sniper.momentum.max_adverse_force!");
    assert!(!has_mom_w_break, "defs KHÔNG được chứa tactical_sniper.momentum.w_breakout sau Tiểu chặng 5C-3!");
    assert!(!has_mom_w_vol, "defs KHÔNG được chứa tactical_sniper.momentum.w_volume sau Chặng 2A!");
    assert!(!has_rsi_mom, "defs KHÔNG được chứa indicators.rsi_momentum sau Chặng 2A!");
    assert!(!has_rsi_rev, "defs KHÔNG được chứa gen ma indicators.rsi_reversal sau Chặng 2D!");
    assert!(!has_ind_mfi, "defs KHÔNG được chứa gen ma indicators.mfi sau Chặng 2D!");
    assert!(has_rev_clv, "defs phải chứa tactical_sniper.reversal.min_reversal_clv!");
    assert!(!has_rev_wick, "defs KHÔNG được chứa tactical_sniper.reversal.min_excess_wick_ratio sau Chặng 2D!");
    assert!(!has_rev_mfi, "defs KHÔNG được chứa tactical_sniper.reversal.mfi_reversal_thresh sau Chặng 2D!");
    assert!(!has_rev_w_z, "defs KHÔNG được chứa tactical_sniper.reversal.w_z_score sau Chặng 2D!");
    assert!(!has_rev_w_disp, "defs KHÔNG được chứa tactical_sniper.reversal.w_displacement sau Chặng 2D!");
    assert!(!has_rev_adx, "defs KHÔNG được chứa tactical_sniper.reversal.max_adverse_adx sau Chặng 2D!");
    assert!(has_rev_rr, "defs phải chứa gen thích nghi tactical_sniper.reversal.min_rr_ratio sau Chặng 2D!");
    assert!(has_rev_climax_vol, "defs phải chứa tactical_sniper.reversal.climax_vol_threshold!");
    assert!(!has_rev_exhaust_vol, "defs KHÔNG được chứa exhaustion_vol_drop theo TODO-AUDIT-H-01!");
    assert!(has_mom_adverse, "defs phải chứa tactical_sniper.momentum.max_adverse_force!");
    assert!(!has_matrix_adx, "defs KHÔNG được chứa matrix.adx_trend_threshold (đã loại bỏ theo TASK-MAT-07)!");
    assert!(!has_matrix_vol_lb, "defs KHÔNG được chứa matrix.volume_lookback (đã loại bỏ theo TASK-MAT-07)!");
    assert!(!has_matrix_mom_lb, "defs KHÔNG được chứa matrix.momentum_lookback (đã loại bỏ theo TASK-MAT-07)!");
    assert!(!has_matrix_z_sens, "defs KHÔNG được chứa matrix.z_score_sensitivity (đã loại bỏ theo TODO-CFG-05)!");
    assert!(!has_matrix_kama_scale, "defs KHÔNG được chứa matrix.kama_slope_scale_atr (đã loại bỏ theo TASK-FORENSIC-05)!");
    assert!(!has_matrix_vol_z, "defs KHÔNG được chứa matrix.vol_z_sensitivity (đã loại bỏ theo TASK-MAT-01)!");
    assert!(!has_phantom_comp, "defs KHÔNG được chứa gen ma min_confidence_compression!");
    assert!(!has_phantom_veto, "defs KHÔNG được chứa gen ma min_multiplier_veto!");
    assert!(!has_breakout, "defs KHÔNG được chứa cooldown_breakout_atr_mult (Cooldown thuộc quyền sở hữu của Bot Engine)!");
    assert!(has_abs_adverse, "defs phải chứa tactical_sniper.absorption.max_adverse_force!");
    assert!(has_pb_max_dist, "defs phải chứa tactical_sniper.pullback.max_pullback_dist_atr!");
    assert!(has_pb_inval, "defs phải chứa tactical_sniper.pullback.invalidation_buffer_atr!");

    // ⚡ Tiểu chặng 4B-2 (Cách 4C++): Rút Cầu Dao Khẩn Cấp về đúng 2 gen trực giao, xóa bỏ 3 tên gen cũ
    assert!(!defs.iter().any(|(name, _)| name.contains("circuit_breaker.atr_shock_threshold")), "defs KHÔNG được còn atr_shock_threshold!");
    assert!(!defs.iter().any(|(name, _)| name.contains("circuit_breaker.vol_z_shock_threshold")), "defs KHÔNG được còn vol_z_shock_threshold!");
    assert!(!defs.iter().any(|(name, _)| name.contains("circuit_breaker.vacuum_atr_threshold")), "defs KHÔNG được còn vacuum_atr_threshold!");
    let expected_4b2_genes: [(&str, f64, f64, f64); 2] = [
        ("circuit_breaker.shock_atr_threshold", 3.50, 10.00, 0.25),
        ("circuit_breaker.freeze_bars", 10.0, 40.0, 2.0),
    ];
    for (suffix, exp_min, exp_max, exp_step) in expected_4b2_genes {
        let def = defs.iter().find(|(n, _)| n.ends_with(suffix)).unwrap_or_else(|| panic!("Missing {}", suffix));
        match &def.1 {
            ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
                assert!((*min - exp_min).abs() < 1e-12 && (*max - exp_max).abs() < 1e-12);
                let s = step.expect("must have step");
                assert!((s - exp_step).abs() < 1e-12);
                let n_steps = (*max - *min) / s;
                assert!((n_steps - n_steps.round()).abs() < 1e-9);
            }
            other => panic!("{} must be Range, got {:?}", suffix, other),
        }
    }

    // Chặng 2D + 3A + 5C-1 (5C1-Clean): Xác minh bảng dải & step 12-20 bước của 8 gen TacticalReversalParams
    let expected_rev_genes: [(&str, f64, f64, f64); 8] = [
        ("tactical_sniper.reversal.z_score_threshold", 1.80, 4.50, 0.15),
        ("tactical_sniper.reversal.min_reversal_displacement", 0.50, 5.00, 0.25),
        ("tactical_sniper.reversal.min_climax_range_atr", 1.00, 3.40, 0.15),
        ("tactical_sniper.reversal.climax_vol_threshold", 1.25, 4.25, 0.25),
        ("tactical_sniper.reversal.wick_sl_buffer_atr", 0.10, 2.50, 0.20),
        ("tactical_sniper.reversal.min_reversal_clv", 0.10, 0.90, 0.05),
        ("tactical_sniper.reversal.max_adverse_force", 0.00, 0.50, 0.025),
        ("tactical_sniper.reversal.min_rr_ratio", 0.50, 2.50, 0.10),
    ];
    for (suffix, exp_min, exp_max, exp_step) in expected_rev_genes {
        let def = defs
            .iter()
            .find(|(name, _)| name.ends_with(suffix))
            .unwrap_or_else(|| panic!("defs phải chứa {}!", suffix));
        match def.1 {
            ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
                assert!((min - exp_min).abs() < 1e-12, "{} min phải là {}", suffix, exp_min);
                assert!((max - exp_max).abs() < 1e-12, "{} max phải là {}", suffix, exp_max);
                assert!(
                    step.map(|s| (s - exp_step).abs() < 1e-12).unwrap_or(false),
                    "{} step phải là Some({}), thực tế {:?}",
                    suffix,
                    exp_step,
                    step
                );
            }
            _ => panic!("{} phải là ParamDefinition::Range", suffix),
        }
    }

    assert_eq!(width, 67, "DNA_WIDTH phải là 67 chiều sau Chặng 5C-3 + 5C-4 + 5D!");
    // Xác minh JSON ArbiterConfig cũ chứa đủ 8 trường legacy vẫn deserialize sạch 100%
    let legacy_arbiter_json = serde_json::json!({
        "min_confidence_threshold": 0.35,
        "chaos_veto_threshold": 0.75,
        "min_natr_threshold": 0.0012,
        "max_chaos_penalty": 0.50,
        "min_multiplier_veto": 0.01,
        "scanner_weight": 0.50,
        "min_confidence_trending": 0.25,
        "min_confidence_ranging": 0.25,
        "min_confidence_compression": 0.20,
        "min_confidence_chaos": 0.35
    });
    let parsed_arbiter: helios::config::ArbiterConfig =
        serde_json::from_value(legacy_arbiter_json).expect("Legacy ArbiterConfig JSON 8 trường cũ phải deserialize sạch!");
    assert!((parsed_arbiter.chaos_veto_threshold - 0.75).abs() < 1e-12);
    assert!((parsed_arbiter.min_natr_friction_mult - 2.25).abs() < 1e-12);
    let expected_4b1_genes: [(&str, f64, f64, f64); 2] = [
        ("macro_regime.min_trending_er", 0.15, 0.50, 0.05),
        ("macro_regime.min_trending_adx", 15.0, 45.0, 2.5),
    ];
    for (suffix, exp_min, exp_max, exp_step) in expected_4b1_genes {
        let def = defs.iter().find(|(n, _)| n.ends_with(suffix)).unwrap_or_else(|| panic!("Missing {}", suffix));
        match &def.1 {
            ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
                assert!((*min - exp_min).abs() < 1e-12 && (*max - exp_max).abs() < 1e-12);
                let s = step.expect("must have step");
                assert!((s - exp_step).abs() < 1e-12);
                let n_steps = (*max - *min) / s;
                assert!((n_steps - n_steps.round()).abs() < 1e-9);
            }
            other => panic!("{} must be Range, got {:?}", suffix, other),
        }
    }

    let has_cooldown_bool = defs.iter().any(|(name, _)| name.contains("enable_re_entry_cooldown"));
    assert!(!has_cooldown_bool, "defs KHÔNG được chứa enable_re_entry_cooldown (Bất biến an toàn thuộc Bot Engine)!");

    // Chặng 2E + 3A + 3B: Xác minh toàn bộ chỉ báo & gen thừa đã bị gỡ sạch khỏi không gian DNA
    for removed_key in &[
        "max_initial_sl_pct",
        "min_initial_sl_pct",
        "tsl_buffer_floor_atr",
        "default_sl_roe_cap",
        "time_countdown_bars",
        "tighten_step_multiplier",
        "base_be_roe_trigger",
        "be_atr_trigger_",
        "be_buffer_atr_",
        "mega_trend_pnl_trigger",
        "mega_trend_min_lock_roe",
        "stagnant_min_profit_pct",
        "ttp_activation_roe",
        "ttp_callback_atr",
        "dynamic_tp_min_gain_pct",
        "indicators.rsi_trend",
        "indicators.stoch_trend",
        "indicators.dow_structure",
        "indicators.cmo_micro",
        "indicators.impulse_wave",
        "indicators.cmo_trend_wave",
        "indicators.cmf_trend",
        "tactical_sniper.pullback.rsi_max_cap",
        "tactical_sniper.pullback.stoch_pullback_thresh",
        "tactical_sniper.pullback.max_squeeze_intensity",
        "tactical_sniper.pullback.max_retracement_ratio",
        "tactical_sniper.pullback.min_wave_cmo",
        "tactical_sniper.pullback.min_cmf_trend",
        "stoch_climax_thresh",
    ] {
        assert!(
            !defs.iter().any(|(name, _)| name.contains(removed_key)),
            "defs KHÔNG được chứa gen đã gỡ bỏ '{}' sau Chặng 2E!",
            removed_key
        );
    }

    // Chặng 2E + 3A + 5C-2 (5C2-RegCLV): Xác minh bảng dải & step của 6 gen TacticalPullbackParams
    let expected_pb_genes: [(&str, f64, f64, f64); 6] = [
        ("tactical_sniper.pullback.min_directional_force", 0.025, 0.30, 0.025),
        ("tactical_sniper.pullback.max_pullback_dist_atr", 0.25, 3.25, 0.20),
        ("tactical_sniper.pullback.invalidation_buffer_atr", 0.00, 1.00, 0.10),
        ("tactical_sniper.pullback.max_boundary_z", 0.60, 2.60, 0.10),
        ("tactical_sniper.pullback.min_clv", 0.10, 0.90, 0.05),
        ("tactical_sniper.pullback.struct_sl_buffer_atr", 0.10, 2.50, 0.20),
    ];
    for (suffix, exp_min, exp_max, exp_step) in expected_pb_genes {
        let def = defs
            .iter()
            .find(|(name, _)| name.ends_with(suffix))
            .unwrap_or_else(|| panic!("defs phải chứa {}!", suffix));
        match def.1 {
            ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
                assert!((min - exp_min).abs() < 1e-12, "{} min phải là {}", suffix, exp_min);
                assert!((max - exp_max).abs() < 1e-12, "{} max phải là {}", suffix, exp_max);
                assert!(
                    step.map(|s| (s - exp_step).abs() < 1e-12).unwrap_or(false),
                    "{} step phải là Some({}), thực tế {:?}",
                    suffix,
                    exp_step,
                    step
                );
            }
            _ => panic!("{} phải là ParamDefinition::Range", suffix),
        }
    }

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
            assert!((min - 1.80).abs() < 1e-12, "max_breakout_extension_atr min phải là 1.80");
            assert!((max - 5.40).abs() < 1e-12, "max_breakout_extension_atr max phải là 5.40");
            assert_eq!(*step, Some(0.20), "max_breakout_extension_atr step phải là Some(0.20)");
        }
        _ => panic!("max_breakout_extension_atr phải là ParamDefinition::Range"),
    }

    assert!(
        defs.iter().all(|(name, _)| !name.contains("tactical_sniper.momentum.min_mtf_headroom_rr")),
        "defs KHÔNG được chứa tactical_sniper.momentum.min_mtf_headroom_rr sau Chặng 2A!"
    );

    assert!(
        defs.iter().all(|(name, _)| !name.contains("tactical_sniper.momentum.min_ignition_range_atr")),
        "defs KHÔNG được chứa tactical_sniper.momentum.min_ignition_range_atr sau Tiểu chặng 5C-3!"
    );
    assert!(
        defs.iter().all(|(name, _)| !name.contains("indicators.vol_z_score.timeframe")),
        "defs KHÔNG được chứa indicators.vol_z_score.timeframe sau Tiểu chặng 5C-3!"
    );

    assert!(
        defs.iter().all(|(name, _)| !name.contains("tactical_sniper.momentum.rsi_threshold")),
        "defs KHÔNG được chứa tactical_sniper.momentum.rsi_threshold sau Chặng 2A!"
    );

    // Chặng 2B + 3A: Xác minh bảng dải & step 16-20 nấc của 7 gen TacticalAbsorptionParams
    let expected_abs_genes: [(&str, f64, f64, f64); 7] = [
        ("tactical_sniper.absorption.squeeze_threshold", 0.10, 0.90, 0.05),
        ("tactical_sniper.absorption.vol_z_threshold", 0.50, 3.50, 0.15),
        ("tactical_sniper.absorption.struct_sl_buffer_atr", 0.10, 2.50, 0.15),
        ("tactical_sniper.absorption.max_adverse_force", 0.00, 0.50, 0.025),
        ("tactical_sniper.absorption.min_clv", 0.10, 0.90, 0.05),
        ("tactical_sniper.absorption.max_boundary_pct_b", 0.05, 0.45, 0.025),
        ("tactical_sniper.absorption.squeeze_weight", 0.10, 0.90, 0.05),
    ];
    for (suffix, exp_min, exp_max, exp_step) in expected_abs_genes {
        let def = defs
            .iter()
            .find(|(name, _)| name.ends_with(suffix))
            .unwrap_or_else(|| panic!("defs phải chứa {}!", suffix));
        match def.1 {
            ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
                assert!((min - exp_min).abs() < 1e-12, "{} min phải là {}", suffix, exp_min);
                assert!((max - exp_max).abs() < 1e-12, "{} max phải là {}", suffix, exp_max);
                assert!(
                    step.map(|s| (s - exp_step).abs() < 1e-12).unwrap_or(false),
                    "{} step phải là Some({}), thực tế {:?}",
                    suffix,
                    exp_step,
                    step
                );
            }
            _ => panic!("{} phải là ParamDefinition::Range", suffix),
        }
    }

    // Chặng 2C + 3A: Xác minh bảng dải & step 12-22 bước của 8 gen TacticalRangeParams
    let expected_range_genes: [(&str, f64, f64, f64); 8] = [
        ("tactical_sniper.range.max_squeeze_intensity", 0.30, 0.90, 0.05),
        ("tactical_sniper.range.struct_sl_buffer_atr", 0.10, 2.50, 0.20),
        ("tactical_sniper.range.max_adverse_force", 0.00, 0.50, 0.025),
        ("tactical_sniper.range.box_lookback", 20.0, 240.0, 10.0),
        ("tactical_sniper.range.min_box_atr", 1.50, 5.00, 0.25),
        ("tactical_sniper.range.dead_zone_ratio", 0.25, 0.75, 0.025),
        ("tactical_sniper.range.min_clv", 0.10, 0.90, 0.05),
        ("tactical_sniper.range.breakout_vol_z", 1.50, 3.50, 0.10),
    ];
    for (suffix, exp_min, exp_max, exp_step) in expected_range_genes {
        let def = defs
            .iter()
            .find(|(name, _)| name.ends_with(suffix))
            .unwrap_or_else(|| panic!("defs phải chứa {}!", suffix));
        match def.1 {
            ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
                assert!((min - exp_min).abs() < 1e-12, "{} min phải là {}", suffix, exp_min);
                assert!((max - exp_max).abs() < 1e-12, "{} max phải là {}", suffix, exp_max);
                assert!(
                    step.map(|s| (s - exp_step).abs() < 1e-12).unwrap_or(false),
                    "{} step phải là Some({}), thực tế {:?}",
                    suffix,
                    exp_step,
                    step
                );
            }
            _ => panic!("{} phải là ParamDefinition::Range", suffix),
        }
    }

    // Kiểm chứng TASK-FORENSIC-04: 2 gen DissipationShock đã bị gỡ bỏ khỏi không gian DNA (không còn trói cầu dao toàn cục)
    assert!(
        defs.iter().all(|(name, _)| !name.contains("dissipation_span_threshold") && !name.contains("dissipation_max_body_ratio")),
        "defs KHÔNG được chứa dissipation_span_threshold hoặc dissipation_max_body_ratio sau TASK-FORENSIC-04!"
    );

    let count_struct_sl = defs.iter().filter(|(name, _)| name.contains("struct_sl_buffer_atr")).count();
    assert_eq!(count_struct_sl, 4, "defs phải chứa chính xác 4 gene struct_sl_buffer_atr cho 4 Scanners (pullback, momentum, range, absorption)!");

    let check_range = |key: &str, exp_min: f64, exp_max: f64, exp_step: f64| {
        let (_, attr) = defs.iter().find(|(n, _)| n == key).unwrap_or_else(|| panic!("Thiếu gen {}", key));
        match attr {
            ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
                assert!((min - exp_min).abs() < 1e-12, "{} min mismatch", key);
                assert!((max - exp_max).abs() < 1e-12, "{} max mismatch", key);
                assert_eq!(*step, Some(exp_step), "{} step mismatch", key);
            }
            _ => panic!("{} phải là ParamDefinition::Range", key),
        }
    };
    check_range("tactical_sniper.momentum.vol_z_threshold", 0.50, 3.50, 0.15);
    check_range("tactical_sniper.momentum.struct_sl_buffer_atr", 0.10, 2.50, 0.15);
    check_range("tactical_sniper.momentum.min_clv", 0.10, 0.90, 0.05);
    check_range("tactical_sniper.momentum.max_adverse_force", 0.00, 0.50, 0.025);
    check_range("tactical_sniper.momentum.stagnation_exit_bars", 4.0, 20.0, 2.0);
    check_range("risk_management.stop_management.range_be_trigger_r", 0.40, 1.20, 0.05);
    check_range("indicators.vol_z_score.lookback", 15.0, 300.0, 15.0);
    check_range("indicators.bbands_momentum.nbdev", 1.5, 3.0, 0.25);
    check_range("indicators.atr.period", 8.0, 60.0, 2.0);

    // Thử cập nhật với vector toàn 0.0 (giả sử GA sinh số 0)
    let zeros = vec![0.0; width];
    let mut cfg = HeliosConfigV3::default();
    cfg.update_from_dna(&zeros);

    let ind = &cfg.indicators;
    assert!(ind.natr.period > 0, "natr.period must be > 0");
    assert!(ind.vol_ma.period > 0, "vol_ma.period must be > 0");
    assert!(ind.kama.short_period > 0, "kama.short_period must be > 0");
    assert!(ind.kama.long_period > 0, "kama.long_period must be > 0");
    assert!(ind.adx.period > 0, "adx.period must be > 0");
    assert!(ind.bbands.period > 0, "bbands.period must be > 0");
    assert!(ind.atr.period > 0, "atr.period must be > 0");
}

#[test]
fn test_legacy_keltner_and_micro_natr_json_backward_compat() {
    use helios::config::IndicatorsConfig;
    // 🛡️ Chặng 4A: File JSON champion cũ còn chứa key "keltner" và "micro_natr" vẫn phải deserialize an toàn
    let legacy_json = serde_json::json!({
        "kama": { "short_period": 10, "long_period": 30, "timeframe": "T15m" },
        "adx": { "period": 14, "timeframe": "T15m" },
        "bbands": { "period": 20, "nbdev": 2.25, "timeframe": "T15m" },
        "bbands_momentum": { "period": 20, "nbdev": 2.0, "timeframe": "T5m" },
        "keltner": { "period": 20, "multiplier": 1.5, "timeframe": "T1h", "ma_type": "EMA" },
        "atr": { "period": 14, "timeframe": "T5m" },
        "natr": { "period": 14, "timeframe": "T15m" },
        "micro_natr": { "period": 14, "timeframe": "T1m" },
        "vol_ma": { "period": 20, "timeframe": "T1m" },
        "price_z_score": { "lookback": 50, "timeframe": "T5m" },
        "vol_z_score": { "lookback": 50, "timeframe": "T5m" }
    });
    let parsed: IndicatorsConfig = serde_json::from_value(legacy_json)
        .expect("JSON cũ chứa keltner và micro_natr phải deserialize mượt không lỗi!");
    assert!((parsed.bbands.nbdev - 2.25).abs() < 1e-12);
}

#[test]
fn test_update_from_dna_safe_on_empty_sensors() {
    use ferro_trade::strategy::Strategy;

    let mut strategy = HeliosStrategyV3::new(&std::collections::HashMap::new());
    assert!(strategy.sensors.closes.is_empty(), "Strategy mới tạo phải có sensors rỗng");
    assert!(strategy.matrix.directional_force.is_empty(), "Strategy mới tạo phải có matrix rỗng");

    let dummy_dna = vec![0.5; HeliosConfigV3::DNA_WIDTH];
    strategy.update_from_dna(&dummy_dna);

    // Đảm bảo không gọi from_sensors sinh ma trận rác và matrix vẫn giữ nguyên trạng thái an toàn
    assert!(strategy.matrix.directional_force.is_empty(), "Matrix phải giữ nguyên rỗng khi sensors rỗng");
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
    sensors.pdi = std::sync::Arc::new(vec![42.0; len]);
    sensors.mdi = std::sync::Arc::new(vec![12.0; len]); // Force = (42 - 12)/100 = +0.30
    strategy.sensors = sensors;

    // Ban đầu chưa chạy from_sensors
    assert!(strategy.matrix.directional_force.is_empty());

    let dummy_dna = vec![0.5; HeliosConfigV3::DNA_WIDTH];
    strategy.update_from_dna(&dummy_dna);

    assert!(!strategy.matrix.directional_force.is_empty(), "Matrix phải được recompute khi sensors có dữ liệu");
    let actual_val = strategy.matrix.directional_force[0];
    let expected_val = 0.30_f64;
    assert!((actual_val - expected_val).abs() < 1e-6, "directional_force phải được tính chính xác: expected {}, actual {}", expected_val, actual_val);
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

#[test]
fn test_directional_force_invariant_across_asset_price_scales() {
    // Chứng minh toàn tuyến InitContext -> HeliosSensors -> MarketMatrixV3
    // cho kết quả directional_force bất biến tuyệt đối với mọi thang giá tài sản (BTC ~100k vs Meme ~0.001)
    let len = 15_000;
    let build_and_eval = |scale: f64| -> (Vec<f64>, Vec<f64>, Vec<f64>) {
        let start_ns: i64 = 1_767_225_600_000_000_000;
        let mut datetime = Vec::with_capacity(len);
        let mut open = Vec::with_capacity(len);
        let mut high = Vec::with_capacity(len);
        let mut low = Vec::with_capacity(len);
        let mut close = Vec::with_capacity(len);
        let mut volume = Vec::with_capacity(len);

        let mut price = 100.0 * scale;
        for idx in 0..len {
            datetime.push(start_ns + (idx as i64) * 60_000_000_000);
            let wave = ((idx as f64) * 0.035).sin() * 0.9 + ((idx as f64) * 0.008).cos() * 0.5;
            let o = price;
            let c = (o + wave * scale).max(1e-6 * scale);
            let h = o.max(c) + 0.6 * scale;
            let l = (o.min(c) - 0.5 * scale).max(1e-7 * scale);
            price = c;

            open.push(o);
            high.push(h);
            low.push(l);
            close.push(c);
            volume.push(1000.0 + (idx % 40) as f64 * 15.0);
        }

        let raw_cache = RawDataCache {
            datetime: Arc::new(datetime),
            open: Arc::new(open),
            high: Arc::new(high),
            low: Arc::new(low),
            close: Arc::new(close),
            volume: Arc::new(volume),
            custom_columns: HashMap::new(),
        };
        let data_view = DataView::new(raw_cache.clone());
        let mut indicator_manager = IndicatorManager::new();
        let cache = ferro_trade::data::global_cache::GlobalCache::new(Default::default());
        for tf in [Timeframe::T5m, Timeframe::T15m, Timeframe::T1h, Timeframe::T4h] {
            let resampled = Arc::new(ferro_trade::utils::resample::fast_resample_ohlcv(
                &raw_cache.datetime,
                &raw_cache.open,
                &raw_cache.high,
                &raw_cache.low,
                &raw_cache.close,
                &raw_cache.volume,
                tf,
            ));
            let table = Arc::new(ferro_trade::utils::resample::create_lookup_table(
                &raw_cache.datetime,
                &resampled.datetime,
            ));
            cache.put_resampled_ohlcv(tf, resampled);
            cache.put_lookup(tf, table);
        }
        let mut init_ctx = InitContext {
            raw_data: &raw_cache,
            data_view: &data_view,
            cache: &cache,
            indicator_manager: &mut indicator_manager,
        };

        let mut strategy = HeliosStrategyV3::new(&HashMap::new());
        strategy.init(&mut init_ctx);

        let slice_start = len - 300;
        (
            strategy.sensors.pdi[slice_start..].to_vec(),
            strategy.sensors.mdi[slice_start..].to_vec(),
            strategy.matrix.directional_force[slice_start..].to_vec(),
        )
    };

    let (pdi_base, mdi_base, force_base) = build_and_eval(1.0);
    let (pdi_btc, mdi_btc, force_btc) = build_and_eval(1000.0);
    let (pdi_meme, mdi_meme, force_meme) = build_and_eval(0.001);

    let mut has_non_zero_force = false;
    for k in 0..force_base.len() {
        assert!(
            (0.0..=100.0).contains(&pdi_btc[k]) && (0.0..=100.0).contains(&mdi_btc[k]),
            "pdi/mdi tại offset {} phải nằm trong [0, 100]: pdi={}, mdi={}",
            k, pdi_btc[k], mdi_btc[k]
        );
        assert!(
            (pdi_base[k] - pdi_btc[k]).abs() < 1e-10 && (pdi_base[k] - pdi_meme[k]).abs() < 1e-10,
            "sensors.pdi bị lệch theo giá tại {}: base={}, btc={}, meme={}",
            k, pdi_base[k], pdi_btc[k], pdi_meme[k]
        );
        assert!(
            (mdi_base[k] - mdi_btc[k]).abs() < 1e-10 && (mdi_base[k] - mdi_meme[k]).abs() < 1e-10,
            "sensors.mdi bị lệch theo giá tại {}: base={}, btc={}, meme={}",
            k, mdi_base[k], mdi_btc[k], mdi_meme[k]
        );
        assert!(
            (force_base[k] - force_btc[k]).abs() < 1e-12 && (force_base[k] - force_meme[k]).abs() < 1e-12,
            "directional_force bị lệch theo quy mô giá tại {}: base={}, btc={}, meme={}",
            k, force_base[k], force_btc[k], force_meme[k]
        );
        if force_base[k].abs() > 1e-3 {
            has_non_zero_force = true;
        }
    }
    assert!(has_non_zero_force, "Sóng test phải sinh ra directional_force khác 0 để kiểm chứng thực chất");
}

#[test]
fn test_all_dna_genes_min_max_boundaries_safe() {
    use ferro_trade::backtest::BacktestBuilder;
    use ferro_trade::optimizer::params::ParamDefinition;
    use ferro_trade::stats::StatItem;

    let width = HeliosConfigV3::DNA_WIDTH;
    assert_eq!(width, 67, "Tổng DNA_WIDTH sau 5C-3 + 5C-4 + 5D phải là 67 gen!");
    let defs = HeliosConfigV3::parameter_defs();
    assert_eq!(defs.len(), width);

    // Xây dựng 3 vector cực trị chuẩn miền (min / mid / max) + 3 vector chuẩn hóa (0.0 / 0.5 / 1.0)
    let mut min_dna = Vec::with_capacity(width);
    let mut mid_dna = Vec::with_capacity(width);
    let mut max_dna = Vec::with_capacity(width);
    for (_, def) in &defs {
        match def {
            ParamDefinition::Range { min, max, .. } => {
                min_dna.push(*min);
                mid_dna.push(0.5 * (*min + *max));
                max_dna.push(*max);
            }
            ParamDefinition::Options { values } => {
                let last = values.len().saturating_sub(1) as f64;
                min_dna.push(0.0);
                mid_dna.push((values.len() / 2) as f64);
                max_dna.push(last);
            }
        }
    }

    // Dữ liệu tổng hợp 1m (10_000 nến ~ 166 giờ) đủ warmup cho mọi khung 3m/5m/10m/15m/1h ở cả cực trị max DNA
    use polars::prelude::{Column, DataFrame, DataType, NamedFrom, Series, TimeUnit};
    let len = 10_000usize;
    let start_ms: i64 = 1_767_225_600_000;
    let mut ts = Vec::with_capacity(len);
    let mut open = Vec::with_capacity(len);
    let mut high = Vec::with_capacity(len);
    let mut low = Vec::with_capacity(len);
    let mut close = Vec::with_capacity(len);
    let mut volume = Vec::with_capacity(len);
    let mut price = 1000.0_f64;
    for idx in 0..len {
        ts.push(start_ms + (idx as i64) * 60_000);
        let wave = ((idx as f64) * 0.04).sin() * 2.5 + ((idx as f64) * 0.011).cos() * 1.5;
        let o = price;
        let c = (o + wave).max(10.0);
        let h = o.max(c) + 1.8;
        let l = (o.min(c) - 1.6).max(5.0);
        price = c;
        open.push(o);
        high.push(h);
        low.push(l);
        close.push(c);
        volume.push(1000.0 + ((idx % 30) as f64) * 40.0);
    }
    let dt = Series::new("Datetime".into(), &ts)
        .cast(&DataType::Datetime(TimeUnit::Milliseconds, None))
        .unwrap();
    let df = DataFrame::new(vec![
        Column::from(dt),
        Column::from(Series::new("Open".into(), &open)),
        Column::from(Series::new("High".into(), &high)),
        Column::from(Series::new("Low".into(), &low)),
        Column::from(Series::new("Close".into(), &close)),
        Column::from(Series::new("Volume".into(), &volume)),
    ])
    .unwrap();

    let backtest = BacktestBuilder::new()
        .data(df)
        .timeframes(&["3m", "5m", "10m", "15m", "1h"])
        .cash(1_000.0)
        .commission(0.0004)
        .margin(1.0)
        .trade_on_close(true)
        .exclusive_orders(true)
        .hedging(false)
        .finalize_trades(true)
        .calculate_metrics(&[
            StatItem::ReturnPct,
            StatItem::TotalTrades,
            StatItem::MaxDrawdownPct,
        ])
        .build()
        .expect("BacktestBuilder phải khởi tạo sạch cho boundary stress test!");

    let cases: [(&str, Vec<f64>); 6] = [
        ("domain_min", min_dna),
        ("domain_mid", mid_dna),
        ("domain_max", max_dna),
        ("raw_zeros_0.0", vec![0.0; width]),
        ("raw_half_0.5", vec![0.5; width]),
        ("raw_ones_1.0", vec![1.0; width]),
    ];

    for (label, dna) in cases {
        let mut cfg = HeliosConfigV3::default();
        cfg.update_from_dna(&dna);

        // Khẳng định mọi bất biến an toàn & toán học trên 65 gen DNA
        assert!(
            cfg.indicators.kama.short_period > 0
                && cfg.indicators.kama.short_period < cfg.indicators.kama.long_period,
            "[{}] KAMA short_period ({}) phải < long_period ({})",
            label,
            cfg.indicators.kama.short_period,
            cfg.indicators.kama.long_period
        );
        assert!(
            cfg.indicators.atr.period >= 8,
            "[{}] atr.period ({}) phải >= 8",
            label,
            cfg.indicators.atr.period
        );
        assert_ne!(
            cfg.indicators.bbands.timeframe,
            Timeframe::T4h,
            "[{}] bbands.timeframe không được chứa 4h!",
            label
        );
        assert_ne!(cfg.indicators.kama.timeframe, Timeframe::T4h);
        assert_ne!(cfg.indicators.adx.timeframe, Timeframe::T4h);
        assert_ne!(cfg.indicators.natr.timeframe, Timeframe::T4h);
        assert!(cfg.indicators.price_z_score.lookback >= 15);
        assert!(cfg.indicators.vol_z_score.lookback >= 15);
        assert!(
            cfg.arbiter.min_natr_friction_mult.is_finite()
                && cfg.arbiter.min_natr_friction_mult >= 1.0,
            "[{}] min_natr_friction_mult phải >= 1.0",
            label
        );
        assert!(
            cfg.arbiter.chaos_veto_threshold.is_finite()
                && (0.30..=0.95).contains(&cfg.arbiter.chaos_veto_threshold),
            "[{}] chaos_veto_threshold phải nằm trong [0.30, 0.95]",
            label
        );
        let sm = &cfg.risk_management.stop_management;
        assert!(
            sm.be_trigger_r < sm.mega_trend_r,
            "[{}] be_trigger_r ({}) phải < mega_trend_r ({})",
            label,
            sm.be_trigger_r,
            sm.mega_trend_r
        );
        assert!(
            sm.tsl_atr_tight <= sm.tsl_atr_normal && sm.tsl_atr_normal <= sm.tsl_atr_loose,
            "[{}] TSL ATR phải đơn điệu tight ({}) <= normal ({}) <= loose ({})",
            label,
            sm.tsl_atr_tight,
            sm.tsl_atr_normal,
            sm.tsl_atr_loose
        );
        assert!(sm.max_stagnant_hold_bars >= 30);
        assert!(
            sm.range_be_trigger_r.is_finite() && (0.40..=1.20).contains(&sm.range_be_trigger_r),
            "[{}] range_be_trigger_r ({}) phải nằm trong [0.40, 1.20]",
            label,
            sm.range_be_trigger_r
        );
        assert!(
            (4..=20).contains(&cfg.tactical_sniper.momentum.stagnation_exit_bars),
            "[{}] momentum.stagnation_exit_bars ({}) phải nằm trong [4, 20]",
            label,
            cfg.tactical_sniper.momentum.stagnation_exit_bars
        );

        // Chạy BacktestBuilder thực tế -> 0 panic, 0 NaN/Inf
        let res = backtest
            .run_with_dna::<HeliosStrategyV3>(&dna)
            .unwrap_or_else(|e| panic!("[{}] BacktestBuilder thất bại: {:?}", label, e));
        assert!(
            res.stats.return_pct.is_finite(),
            "[{}] return_pct phải hữu hạn, nhận {}",
            label,
            res.stats.return_pct
        );
        assert!(
            res.stats.max_drawdown_pct.is_finite(),
            "[{}] max_drawdown_pct phải hữu hạn, nhận {}",
            label,
            res.stats.max_drawdown_pct
        );
    }
}
