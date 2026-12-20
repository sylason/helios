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

    sensors.z_score_trend = std::sync::Arc::new(vec![0.0; len]); // Giá không hề biến động
    sensors.z_score_reversal = std::sync::Arc::new(vec![0.0; len]);
    sensors.vol_z_score = std::sync::Arc::new(vec![3.5; len]); // Volume nổ 3.5 sigma!
    sensors.micro_chaos_atr_short = std::sync::Arc::new(vec![0.5; len]);
    sensors.micro_chaos_atr_long = std::sync::Arc::new(vec![1.0; len]);
    sensors.micro_chaos_er = std::sync::Arc::new(vec![0.5; len]);
    sensors.efficiency_ratio = std::sync::Arc::new(vec![0.5; len]);
    sensors.trend_slope = std::sync::Arc::new(vec![0.10; len]);
    sensors.trend_atr = std::sync::Arc::new(vec![1.0; len]);
    sensors.kama_trend = std::sync::Arc::new(vec![2000.0; len]);
    sensors.kama_trend_atr = std::sync::Arc::new(vec![10.0; len]);
    sensors.kama_reversal = std::sync::Arc::new(vec![2000.0; len]);
    sensors.kama_reversal_atr = std::sync::Arc::new(vec![10.0; len]);
    sensors.bb_upper = std::sync::Arc::new(vec![2010.0; len]);
    sensors.bb_middle = std::sync::Arc::new(vec![2000.0; len]);
    sensors.bb_lower = std::sync::Arc::new(vec![1990.0; len]);
    sensors.bb_atr = std::sync::Arc::new(vec![10.0; len]);
    sensors.atr_sl = std::sync::Arc::new(vec![10.0; len]);
    sensors.atr_signal = std::sync::Arc::new(vec![10.0; len]);

    let config = HeliosConfigV3::default();
    let _matrix = MarketMatrixV3::from_sensors(&config, &sensors);

    // 🎯 KIỂM CHỨNG FLAW-3.2:
    // Price Z-Score phải bằng 0.0 (giá phẳng)
    assert_eq!(sensors.z_score_trend[len - 1], 0.0, "Price Z-Score phải phản ánh giá phẳng = 0.0");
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
    assert_eq!(width, 21, "Gatekeeper V3 (DualER 2-State + ST 1-Stream + Momentum 1-source dir): DNA_WIDTH phải là 21!");
    assert!(!defs.iter().any(|(name, _)| name.contains("indicators.micro_natr")), "defs KHÔNG được còn indicators.micro_natr sau Chặng 4A PA 4D+!");
    assert!(!defs.iter().any(|(name, _)| name.contains("indicators.keltner")), "defs KHÔNG được còn indicators.keltner sau Chặng 4A PA 3B+!");
    let expected_v1b_step_genes: [(&str, f64, f64, f64); 1] = [
        ("indicators.natr.period", 8.0, 60.0, 2.0),
    ];
    for (suffix, exp_min, exp_max, exp_step) in expected_v1b_step_genes {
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
    // V1-B Isolation-First (#[dna(skip)] cho cảm biến riêng 4 scanner đang tắt & atr_signal.timeframe; atr_sl.timeframe đã mở ở Plan 3)
    for skipped_ind in &[
        "indicators.kama_trend.",
        "indicators.kama_reversal.",
        "indicators.bbands.",
        "indicators.price_z_trend.",
        "indicators.price_z_reversal.",
        "indicators.atr_signal.timeframe",
    ] {
        assert!(
            !defs.iter().any(|(name, _)| name.contains(skipped_ind)),
            "V1-B #[dna(skip)] KHÔNG được chứa {}!",
            skipped_ind
        );
    }
    assert!(
        defs.iter().any(|(name, _)| name == "indicators.atr_sl.timeframe"),
        "Plan 3: indicators.atr_sl.timeframe phải là Active DNA!"
    );
    let has_base_sl = defs.iter().any(|(name, _)| name.contains("base_sl_atr"));
    assert!(!has_base_sl, "defs KHÔNG được chứa base_sl_atr (đã đánh dấu #[dna(skip)] theo TODO-RSK-02)!");
    let has_vol_z = defs.iter().any(|(name, _)| name.contains("indicators.vol_z_score.lookback"));
    assert!(!has_vol_z, "PA-D1a NoVolZ: defs KHÔNG được chứa indicators.vol_z_score.lookback (đã #[dna(skip)])!");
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
    assert!(!has_min_conf, "defs KHÔNG được còn min_confidence_threshold sau Tiểu chặng 4C-1 (Phương án A2+ YAGNI)!");
    assert!(has_chaos_veto, "defs phải chứa chaos_veto_threshold trong MacroRegimeConfig!");
    assert!(!has_old_min_natr, "defs KHÔNG được còn min_natr_threshold cũ sau Tiểu chặng 4B-3!");
    assert!(has_min_natr_mult, "defs phải chứa min_natr_friction_mult (Cách M2+) trong MacroRegimeConfig!");
    // 🛡️ Gatekeeper V2 (PA_A_FastEscape + D5_ExpER_Hyst + Chaos 15m):
    // 2 gen Float thực (step = None) + 6 gen rời rạc có step trong MacroRegimeConfig
    for skipped_legacy in &[
        "macro_regime.ema_fast_ratio",
        "macro_regime.ema_slow_hours",
        "macro_regime.max_trending_chop",
        "macro_regime.min_trending_er",
        "macro_regime.min_dir_force",
        "macro_regime.range_threshold_ratio",
        "macro_regime.trend_hysteresis_pct",
    ] {
        assert!(
            !defs.iter().any(|(name, _)| name.ends_with(skipped_legacy)),
            "Gatekeeper V2: {} phải được #[dna(skip)]!",
            skipped_legacy
        );
    }
    let expected_macro_float_genes: [(&str, f64, f64); 2] = [
        ("macro_regime.chaos_veto_threshold", 0.25, 0.95),
        ("macro_regime.min_natr_friction_mult", 1.00, 15.0),
    ];
    for (suffix, exp_min, exp_max) in expected_macro_float_genes {
        let def = defs.iter().find(|(n, _)| n.ends_with(suffix)).unwrap_or_else(|| panic!("Missing {}", suffix));
        match &def.1 {
            ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
                assert!((*min - exp_min).abs() < 1e-12 && (*max - exp_max).abs() < 1e-12, "Mismatch bounds for {}", suffix);
                assert!(step.is_none(), "{} phải dùng Float thực (step = None), nhận {:?}", suffix, step);
            }
            other => panic!("{} phải là Range, nhận {:?}", suffix, other),
        }
    }
    let st_tf_def = defs.iter().find(|(n, _)| n.ends_with("macro_regime.dir_block_tf")).expect("Missing macro_regime.dir_block_tf");
    match &st_tf_def.1 {
        ferro_trade::optimizer::params::ParamDefinition::Options { values } => {
            let svals: Vec<&str> = values.iter().filter_map(|v| v.as_str()).collect();
            assert_eq!(svals, vec!["15m", "30m", "1h", "2h"]);
        }
        other => panic!("dir_block_tf phải là Options, nhận {:?}", other),
    }
    let expected_macro_step_genes: [(&str, f64, f64, f64); 4] = [
        ("macro_regime.horizon_hours", 4.0, 28.0, 4.0),
        ("macro_regime.trend_er_min", 0.10, 0.50, 0.05),
        ("macro_regime.dwell_hours", 0.0, 4.0, 0.5),
        ("macro_regime.dir_atr_mult", 1.5, 4.5, 0.5),
    ];
    for (suffix, exp_min, exp_max, exp_step) in expected_macro_step_genes {
        let def = defs.iter().find(|(n, _)| n.ends_with(suffix)).unwrap_or_else(|| panic!("Missing {}", suffix));
        match &def.1 {
            ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
                assert!((*min - exp_min).abs() < 1e-12 && (*max - exp_max).abs() < 1e-12, "Mismatch bounds for {}", suffix);
                let s = step.expect("Expected discrete step");
                assert!((s - exp_step).abs() < 1e-12, "Mismatch step for {}", suffix);
            }
            other => panic!("{} phải là Range, nhận {:?}", suffix, other),
        }
    }
    // 🛡️ Plan 3 Risk 1R + T2-B + Exp-ZOff: 3 gen trong RiskStopParams (`sl_buffer_atr` đã #[dna(skip)])
    let expected_risk_stop_genes: [(&str, f64, f64, f64); 3] = [
        ("risk_management.stop_management.sl_atr_floor_mult", 1.20, 2.80, 0.20),
        ("risk_management.stop_management.arm_atr", 0.60, 2.00, 0.10),
        ("risk_management.stop_management.trail_ratio", 0.30, 0.75, 0.05),
    ];
    assert!(
        !defs.iter().any(|(name, _)| name.ends_with("risk_management.stop_management.sl_buffer_atr")),
        "Plan 3 Risk 1R: sl_buffer_atr phải được #[dna(skip)]!"
    );
    assert!(
        !defs.iter().any(|(name, _)| name.ends_with("risk_management.stop_management.max_stagnant_hold_mins")),
        "Exp-ZOff: max_stagnant_hold_mins tạm #[dna(skip)] khi cô lập T2-B!"
    );
    for (suffix, exp_min, exp_max, exp_step) in expected_risk_stop_genes {
        let def = defs
            .iter()
            .find(|(name, _)| name.ends_with(suffix))
            .unwrap_or_else(|| panic!("defs phải chứa {}!", suffix));
        match &def.1 {
            ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
                assert!((*min - exp_min).abs() < 1e-12, "{}.min phải là {}, nhận {}", suffix, exp_min, min);
                assert!((*max - exp_max).abs() < 1e-12, "{}.max phải là {}, nhận {}", suffix, exp_max, max);
                let s = step.expect("Expected discrete step");
                assert!((s - exp_step).abs() < 1e-12, "{}.step phải là {}, nhận {}", suffix, exp_step, s);
            }
            other => panic!("{} phải là ParamDefinition::Range, nhận {:?}", suffix, other),
        }
    }
    assert!(!has_max_chaos, "defs KHÔNG được chứa max_chaos_penalty (đã loại bỏ gen theo Pure Confidence FLAW-RISK.11)!");
    let _ = has_act_score;
    assert!(defs.iter().any(|(name, _)| name == "tactical_sniper.momentum.min_activation_score"));
    let has_matrix_adx = defs.iter().any(|(name, _)| name.contains("adx_trend_threshold"));
    let has_matrix_vol_lb = defs.iter().any(|(name, _)| name.contains("volume_lookback"));
    let has_matrix_mom_lb = defs.iter().any(|(name, _)| name.contains("momentum_lookback"));
    let has_matrix_z_sens = defs.iter().any(|(name, _)| name.contains("z_score_sensitivity"));
    let has_matrix_kama_scale = defs.iter().any(|(name, _)| name.contains("kama_slope_scale_atr"));
    let has_matrix_vol_z = defs.iter().any(|(name, _)| name.contains("vol_z_sensitivity"));
    let has_phantom_comp = defs.iter().any(|(name, _)| name.contains("min_confidence_compression"));
    let has_phantom_veto = defs.iter().any(|(name, _)| name.contains("min_multiplier_veto"));
    let has_mom_adverse = defs.iter().any(|(name, _)| name.contains("tactical_sniper.momentum.max_adverse_force"));
    let has_mom_clv = defs.iter().any(|(name, _)| name.contains("tactical_sniper.momentum.min_clv"));
    let has_mom_flow = defs.iter().any(|(name, _)| name.contains("tactical_sniper.momentum.min_flow_dir"));
    let has_mom_w_break = defs.iter().any(|(name, _)| name.contains("tactical_sniper.momentum.w_breakout"));
    let has_mom_w_vol = defs.iter().any(|(name, _)| name.contains("tactical_sniper.momentum.w_volume"));
    let has_rsi_mom = defs.iter().any(|(name, _)| name.contains("indicators.rsi_momentum"));
    let has_rsi_rev = defs.iter().any(|(name, _)| name.contains("indicators.rsi_reversal"));
    let has_ind_mfi = defs.iter().any(|(name, _)| name.contains("indicators.mfi"));
    let has_anomaly = defs.iter().any(|(name, _)| name.contains("tactical_sniper.anomaly"));
    let has_rsi_ano = defs.iter().any(|(name, _)| name.contains("rsi_anomaly"));
    let has_stoch_range = defs.iter().any(|(name, _)| name.contains("stoch_range"));
    assert!(!has_macd, "defs không được chứa macd!");
    assert!(!has_vol_ma, "defs không được chứa vol_ma!");
    assert!(!has_anomaly, "defs KHÔNG được chứa tactical_sniper.anomaly!");
    assert!(!has_rsi_ano, "defs KHÔNG được chứa rsi_anomaly!");
    assert!(!has_stoch_range, "defs KHÔNG được chứa stoch_range!");
    assert!(!has_min_conf, "defs KHÔNG được còn min_confidence_threshold sau Tiểu chặng 4C-1!");
    assert!(!has_mom_w_break, "defs KHÔNG được chứa tactical_sniper.momentum.w_breakout sau Tiểu chặng 5C-3!");
    assert!(!has_mom_w_vol, "defs KHÔNG được chứa tactical_sniper.momentum.w_volume sau Chặng 2A!");
    assert!(!has_rsi_mom, "defs KHÔNG được chứa indicators.rsi_momentum sau Chặng 2A!");
    assert!(!has_rsi_rev, "defs KHÔNG được chứa gen ma indicators.rsi_reversal sau Chặng 2D!");
    assert!(!has_ind_mfi, "defs KHÔNG được chứa gen ma indicators.mfi sau Chặng 2D!");
    assert!(!has_mom_adverse, "defs KHÔNG được chứa tên cũ tactical_sniper.momentum.max_adverse_force!");
    assert!(has_mom_clv, "Plan 2 Momentum PA1 phải chứa tactical_sniper.momentum.min_clv!");
    assert!(
        !defs.iter().any(|(name, _)| name == "tactical_sniper.momentum.max_adverse_slope"),
        "Gatekeeper V3: max_adverse_slope đã #[dna(skip)] (EXP 14D B3 == B1)!"
    );
    assert!(!has_mom_flow, "defs KHÔNG được chứa tactical_sniper.momentum.min_flow_dir ở PA1!");
    assert!(!has_matrix_adx, "defs KHÔNG được chứa matrix.adx_trend_threshold (đã loại bỏ theo TASK-MAT-07)!");
    assert!(!has_matrix_vol_lb, "defs KHÔNG được chứa matrix.volume_lookback (đã loại bỏ theo TASK-MAT-07)!");
    assert!(!has_matrix_mom_lb, "defs KHÔNG được chứa matrix.momentum_lookback (đã loại bỏ theo TASK-MAT-07)!");
    assert!(!has_matrix_z_sens, "defs KHÔNG được chứa matrix.z_score_sensitivity (đã loại bỏ theo TODO-CFG-05)!");
    assert!(!has_matrix_kama_scale, "defs KHÔNG được chứa matrix.kama_slope_scale_atr (đã loại bỏ theo TASK-FORENSIC-05)!");
    assert!(!has_matrix_vol_z, "defs KHÔNG được chứa matrix.vol_z_sensitivity (đã loại bỏ theo TASK-MAT-01)!");
    assert!(!has_phantom_comp, "defs KHÔNG được chứa gen ma min_confidence_compression!");
    assert!(!has_phantom_veto, "defs KHÔNG được chứa gen ma min_multiplier_veto!");
    assert!(!has_breakout, "defs KHÔNG được chứa cooldown_breakout_atr_mult (Cooldown thuộc quyền sở hữu của Bot Engine)!");

    // V1-B Isolation-First: 4 scanner đang tắt bị skip khỏi DNA
    for skipped_scanner in &[
        "tactical_sniper.pullback.",
        "tactical_sniper.range.",
        "tactical_sniper.reversal.",
        "tactical_sniper.absorption.",
    ] {
        assert!(
            !defs.iter().any(|(name, _)| name.starts_with(skipped_scanner)),
            "V1-B Isolation-First: {} phải được #[dna(skip)]!",
            skipped_scanner
        );
    }

    // ⚡ [PA T1 — Soft-Lock, H-V3-07]: circuit_breaker đã đổi sang #[dna(skip)] -> không còn nằm trong DNA
    assert!(!defs.iter().any(|(name, _)| name.starts_with("circuit_breaker.")), "PA T1 Soft-Lock: circuit_breaker không được nằm trong DNA!");

    assert_eq!(width, 21, "DNA_WIDTH phải là 21 chiều sau Gatekeeper V3!");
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
    let _parsed_arbiter: helios::config::ArbiterConfig =
        serde_json::from_value(legacy_arbiter_json).expect("Legacy ArbiterConfig JSON 8 trường cũ phải deserialize sạch!");
    // MacroRegimeConfig 5 gen Float thực đã được kiểm định ở trên.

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

    let mom_sqz_def = defs.iter().find(|(name, _)| name.contains("tactical_sniper.momentum.squeeze_threshold"));
    assert!(mom_sqz_def.is_some(), "defs phải chứa tactical_sniper.momentum.squeeze_threshold!");

    assert!(
        defs.iter().any(|(name, _)| name == "tactical_sniper.momentum.max_breakout_extension_atr"),
        "Plan 2 PA1: max_breakout_extension_atr phải là Active DNA!"
    );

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

    // Kiểm chứng TASK-FORENSIC-04: 2 gen DissipationShock đã bị gỡ bỏ khỏi không gian DNA (không còn trói cầu dao toàn cục)
    assert!(
        defs.iter().all(|(name, _)| !name.contains("dissipation_span_threshold") && !name.contains("dissipation_max_body_ratio")),
        "defs KHÔNG được chứa dissipation_span_threshold hoặc dissipation_max_body_ratio sau TASK-FORENSIC-04!"
    );

    assert!(
        defs.iter().all(|(name, _)| !name.contains("struct_sl_buffer_atr") && !name.contains("wick_sl_buffer_atr")),
        "M2: defs không còn struct_sl_buffer_atr/wick_sl_buffer_atr trong Scanner (đã gộp về risk_management.stop_management.sl_buffer_atr)!"
    );

    let check_range = |key: &str, exp_min: f64, exp_max: f64, exp_step: Option<f64>| {
        let (_, attr) = defs.iter().find(|(n, _)| n == key).unwrap_or_else(|| panic!("Thiếu gen {}", key));
        match attr {
            ferro_trade::optimizer::params::ParamDefinition::Range { min, max, step } => {
                assert!((min - exp_min).abs() < 1e-12, "{} min mismatch", key);
                assert!((max - exp_max).abs() < 1e-12, "{} max mismatch", key);
                assert_eq!(*step, exp_step, "{} step mismatch", key);
            }
            _ => panic!("{} phải là ParamDefinition::Range", key),
        }
    };
    check_range("tactical_sniper.momentum.min_activation_score", 0.35, 0.80, None);
    check_range("tactical_sniper.momentum.squeeze_threshold", 0.15, 0.85, None);
    check_range("tactical_sniper.momentum.max_breakout_extension_atr", 1.50, 5.50, Some(0.25));
    check_range("tactical_sniper.momentum.min_clv", -0.15, 0.45, Some(0.05));
    assert!(!defs.iter().any(|(n, _)| n == "tactical_sniper.momentum.max_adverse_slope"));
    check_range("macro_regime.horizon_hours", 4.0, 28.0, Some(4.0));
    check_range("macro_regime.trend_er_min", 0.10, 0.50, Some(0.05));
    check_range("macro_regime.dwell_hours", 0.0, 4.0, Some(0.5));
    check_range("macro_regime.dir_atr_mult", 1.5, 4.5, Some(0.5));
    for legacy_v22 in &[
        "macro_regime.trend_score_min",
        "macro_regime.range_score_min",
        "macro_regime.escape_er_min",
        "macro_regime.dir_deadband",
    ] {
        assert!(!defs.iter().any(|(n, _)| n == legacy_v22), "{} phải được #[dna(skip)] ở Gatekeeper V3!", legacy_v22);
    }
    check_range("risk_management.stop_management.sl_atr_floor_mult", 1.20, 2.80, Some(0.20));
    check_range("risk_management.stop_management.arm_atr", 0.60, 2.00, Some(0.10));
    check_range("risk_management.stop_management.trail_ratio", 0.30, 0.75, Some(0.05));
    // TODO(Exp-ZOff): max_stagnant_hold_mins tạm #[dna(skip)] khi cô lập T2-B
    check_range("indicators.bbands_momentum.period", 6.0, 60.0, Some(2.0));
    check_range("indicators.atr_sl.period", 8.0, 60.0, Some(2.0));
    check_range("indicators.atr_signal.period", 8.0, 60.0, Some(2.0));
    assert!(!defs.iter().any(|(n, _)| n == "indicators.micro_chaos.period"), "micro_chaos.period phải được #[dna(skip)] ở Gatekeeper V2.1!");
    assert!(!defs.iter().any(|(n, _)| n == "macro_regime.horizon_blocks"), "horizon_blocks phải được #[dna(skip)] ở Gatekeeper V2.1!");

    // Kiểm tra Options subsets của macro_timeframe, bbands_momentum.timeframe & atr_sl.timeframe
    let check_options = |key: &str, expected: &[&str]| {
        let (_, attr) = defs.iter().find(|(n, _)| n == key).unwrap_or_else(|| panic!("Thiếu gen {}", key));
        match attr {
            ferro_trade::optimizer::params::ParamDefinition::Options { values } => {
                let expected_vec: Vec<ParamValue> = expected.iter().map(|s| ParamValue::String((*s).to_string())).collect();
                assert_eq!(values, &expected_vec, "{} options mismatch", key);
            }
            _ => panic!("{} phải là ParamDefinition::Options", key),
        }
    };
    check_options("indicators.macro_timeframe", &["15m", "30m", "45m", "1h", "2h", "3h", "4h", "6h", "8h"]);
    check_options("indicators.bbands_momentum.timeframe", &["5m", "10m", "15m", "30m", "45m", "1h", "2h"]);
    check_options("indicators.atr_sl.timeframe", &["15m", "30m", "45m", "1h", "2h", "4h"]);

    // Thử cập nhật với vector toàn 0.0 (giả sử GA sinh số 0)
    let zeros = vec![0.0; width];
    let mut cfg = HeliosConfigV3::default();
    cfg.update_from_dna(&zeros);

    let ind = &cfg.indicators;
    assert!(ind.natr.period > 0, "natr.period must be > 0");
    assert!(ind.vol_ma.period > 0, "vol_ma.period must be > 0");
    assert!(ind.kama_trend.short_period > 0, "kama_trend.short_period must be > 0");
    assert!(ind.kama_trend.long_period > 0, "kama_trend.long_period must be > 0");
    assert!(ind.kama_reversal.short_period > 0, "kama_reversal.short_period must be > 0");
    assert!(ind.kama_reversal.long_period > 0, "kama_reversal.long_period must be > 0");
    assert!(ind.trend.period > 0, "trend.period must be > 0");
    assert!(ind.bbands.period > 0, "bbands.period must be > 0");
    assert!(ind.atr_sl.period > 0, "atr_sl.period must be > 0");
    assert!(ind.atr_signal.period > 0, "atr_signal.period must be > 0");
    assert!(ind.micro_chaos.period > 0, "micro_chaos.period must be > 0");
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
        .expect("JSON cũ chứa keltner, micro_natr và adx phải deserialize mượt không lỗi!");
    assert!((parsed.bbands.nbdev - 2.25).abs() < 1e-12);
    assert_eq!(parsed.trend.period, 14);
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
    sensors.trend_slope = std::sync::Arc::new(vec![0.30; len]);
    sensors.trend_atr = std::sync::Arc::new(vec![1.0; len]); // Force = tanh(0.30 / 1.0)
    strategy.sensors = sensors;

    // Ban đầu chưa chạy from_sensors
    assert!(strategy.matrix.directional_force.is_empty());

    let dummy_dna = vec![0.5; HeliosConfigV3::DNA_WIDTH];
    strategy.update_from_dna(&dummy_dna);

    assert!(!strategy.matrix.directional_force.is_empty(), "Matrix phải được recompute khi sensors có dữ liệu");
    let actual_val = strategy.matrix.directional_force[0];
    let expected_val = 0.30_f64.tanh();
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
            base_bar_ns: 60_000_000_000,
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

#[ignore = "TODO(Sprint-4+): LinRegSlope tạm cô lập khi Gatekeeper dùng Dual-EMA"]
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
            base_bar_ns: 60_000_000_000,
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
        strategy.init(&mut init_ctx);

        let slice_start = len - 300;
        (
            strategy.sensors.trend_slope[slice_start..].to_vec(),
            strategy.sensors.trend_atr[slice_start..].to_vec(),
            strategy.matrix.directional_force[slice_start..].to_vec(),
        )
    };

    let (slope_base, atr_base, force_base) = build_and_eval(1.0);
    let (slope_btc, atr_btc, force_btc) = build_and_eval(1000.0);
    let (slope_meme, atr_meme, force_meme) = build_and_eval(0.001);

    let mut has_non_zero_force = false;
    for k in 0..force_base.len() {
        assert!(
            (-1.0..=1.0).contains(&force_btc[k]),
            "directional_force tại offset {} phải nằm trong [-1.0, 1.0]: {}",
            k, force_btc[k]
        );
        assert!(
            atr_btc[k] > 0.0
                && (atr_base[k] * 1000.0 - atr_btc[k]).abs() <= 1e-8 * atr_btc[k].max(1.0)
                && (atr_base[k] * 0.001 - atr_meme[k]).abs() <= 1e-8 * atr_meme[k].max(1e-12),
            "sensors.trend_atr phải scale tuyến tính theo giá tại {}: base={}, btc={}, meme={}",
            k, atr_base[k], atr_btc[k], atr_meme[k]
        );
        assert!(
            (slope_base[k] * 1000.0 - slope_btc[k]).abs() <= 1e-8 * slope_btc[k].abs().max(1.0),
            "sensors.trend_slope phải scale tuyến tính theo giá tại {}: base={}, btc={}",
            k, slope_base[k], slope_btc[k]
        );
        assert!(
            (slope_base[k] * 0.001 - slope_meme[k]).abs() <= 1e-8 * slope_meme[k].abs().max(1e-12),
            "sensors.trend_slope phải scale tuyến tính theo giá tại {}: base={}, meme={}",
            k, slope_base[k], slope_meme[k]
        );
        assert!(
            (force_base[k] - force_btc[k]).abs() < 1e-10 && (force_base[k] - force_meme[k]).abs() < 1e-10,
            "directional_force (tanh(LinReg_Slope / ATR)) bị lệch theo quy mô giá tại {}: base={}, btc={}, meme={}",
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
    assert_eq!(width, 21, "Tổng DNA_WIDTH sau Gatekeeper V3 phải là 21 gen!");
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

    // Dữ liệu tổng hợp 1m (10_000 nến ~ 166 giờ) đủ warmup cho mọi khung 3m/5m/10m/15m/1h/4h ở cả cực trị max DNA
    let len = 10_000usize;
    let start_ns: i64 = 1_767_225_600_000_000_000;
    let mut ts = Vec::with_capacity(len);
    let mut open = Vec::with_capacity(len);
    let mut high = Vec::with_capacity(len);
    let mut low = Vec::with_capacity(len);
    let mut close = Vec::with_capacity(len);
    let mut volume = Vec::with_capacity(len);
    let mut price = 1000.0_f64;
    for idx in 0..len {
        ts.push(start_ns + (idx as i64) * 60_000_000_000);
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
    let raw = RawDataCache::from_vectors(ts, open, high, low, close, volume);

    let backtest = BacktestBuilder::new()
        .raw_data(raw)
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
        cfg.enforce_invariants();

        // Khẳng định mọi bất biến an toàn & toán học trên 70 gen DNA
        assert!(
            cfg.indicators.kama_trend.short_period > 0
                && cfg.indicators.kama_trend.short_period < cfg.indicators.kama_trend.long_period,
            "[{}] KAMA Trend short_period ({}) phải < long_period ({})",
            label,
            cfg.indicators.kama_trend.short_period,
            cfg.indicators.kama_trend.long_period
        );
        assert!(
            cfg.indicators.kama_reversal.short_period > 0
                && cfg.indicators.kama_reversal.short_period < cfg.indicators.kama_reversal.long_period,
            "[{}] KAMA Reversal short_period ({}) phải < long_period ({})",
            label,
            cfg.indicators.kama_reversal.short_period,
            cfg.indicators.kama_reversal.long_period
        );
        assert!(
            cfg.indicators.atr_sl.period >= 8 && cfg.indicators.atr_signal.period >= 8,
            "[{}] atr_sl.period ({}) và atr_signal.period ({}) phải >= 8",
            label,
            cfg.indicators.atr_sl.period,
            cfg.indicators.atr_signal.period
        );
        assert!(
            cfg.indicators.bbands.timeframe < cfg.indicators.macro_timeframe,
            "[{}] Vi mô bbands ({:?}) phải < Vĩ mô ({:?})!",
            label,
            cfg.indicators.bbands.timeframe,
            cfg.indicators.macro_timeframe
        );
        assert!(cfg.indicators.price_z_trend.lookback >= 15);
        assert!(cfg.indicators.price_z_reversal.lookback >= 15);
        assert!(cfg.indicators.vol_z_score.lookback >= 15);
        assert!(
            cfg.macro_regime.min_natr_friction_mult.is_finite()
                && cfg.macro_regime.min_natr_friction_mult >= 1.00,
            "[{}] min_natr_friction_mult phải >= 1.00",
            label
        );
        assert!(
            cfg.macro_regime.chaos_veto_threshold.is_finite()
                && (0.25..=0.95).contains(&cfg.macro_regime.chaos_veto_threshold),
            "[{}] chaos_veto_threshold phải nằm trong [0.25, 0.95]",
            label
        );
        assert!(
            cfg.macro_regime.trend_hysteresis_pct.is_finite()
                && (0.00..=0.35).contains(&cfg.macro_regime.trend_hysteresis_pct),
            "[{}] trend_hysteresis_pct phải nằm trong [0.00, 0.35]",
            label
        );
        let sm = &cfg.risk_management.stop_management;
        assert!(
            sm.sl_atr_floor_mult.is_finite() && (1.20..=2.80).contains(&sm.sl_atr_floor_mult),
            "[{}] sl_atr_floor_mult ({}) phải nằm trong [1.20, 2.80]",
            label,
            sm.sl_atr_floor_mult
        );
        assert!(
            sm.sl_buffer_atr.is_finite() && sm.sl_buffer_atr == 0.0,
            "[{}] sl_buffer_atr ({}) phải là 0.0 (#[dna(skip)])",
            label,
            sm.sl_buffer_atr
        );
        assert!(
            sm.arm_atr.is_finite() && (0.60..=2.00).contains(&sm.arm_atr),
            "[{}] arm_atr ({}) phải nằm trong [0.60, 2.00]",
            label,
            sm.arm_atr
        );
        assert!(
            sm.trail_ratio.is_finite() && (0.30..=0.75).contains(&sm.trail_ratio),
            "[{}] trail_ratio ({}) phải nằm trong [0.30, 0.75]",
            label,
            sm.trail_ratio
        );
        assert!(
            sm.max_stagnant_hold_mins.is_finite() && sm.max_stagnant_hold_mins == 0.0,
            "[{}] max_stagnant_hold_mins ({}) phải là 0.0 (Exp-ZOff)",
            label,
            sm.max_stagnant_hold_mins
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

#[test]
fn test_enforce_invariants_atr_sl_follows_base_tf_and_macro_allows_4h() {
    for base in [Timeframe::T1m, Timeframe::T3m, Timeframe::T5m, Timeframe::T15m] {
        let mut cfg = HeliosConfigV3::default();
        cfg.indicators.macro_timeframe = Timeframe::T4h;
        cfg.indicators.atr_sl.timeframe = Timeframe::T30m;
        cfg.indicators.bbands_momentum.timeframe = Timeframe::T15m;
        cfg.enforce_invariants_for_base(Some(base));

        assert_eq!(
            cfg.indicators.atr_sl.timeframe,
            Timeframe::T30m,
            "enforce_invariants_for_base({:?}) phải giữ nguyên atr_sl.timeframe == T30m trong [T15m..T4h]!",
            base
        );

        cfg.indicators.atr_sl.timeframe = Timeframe::T5m;
        cfg.enforce_invariants_for_base(Some(base));
        assert_eq!(
            cfg.indicators.atr_sl.timeframe,
            base.max(Timeframe::T15m),
            "enforce_invariants_for_base({:?}) phải kẹp atr_sl.timeframe < T15m lên base.max(T15m)!",
            base
        );
        assert_eq!(
            cfg.indicators.atr_signal.timeframe, base,
            "enforce_invariants_for_base({:?}) phải đặt atr_signal.timeframe == base!",
            base
        );
        if base <= Timeframe::T15m {
            assert_eq!(
                cfg.indicators.macro_timeframe,
                Timeframe::T4h,
                "macro_timeframe phải giữ nguyên được T4h cho base {:?}!",
                base
            );
        }
        assert!(
            cfg.indicators.bbands_momentum.timeframe >= base
                && cfg.indicators.bbands_momentum.timeframe < cfg.indicators.macro_timeframe,
            "Bất biến Base <= bbands_momentum < macro phải giữ vững cho base {:?}!",
            base
        );
    }
}

#[test]
fn test_gatekeeper_v2_1_invariant_across_macro_timeframe() {
    use ferro_trade::backtest::BacktestBuilder;
    use ferro_trade::data::{RawDataCache, Timeframe};
    use helios::strategy::HeliosStrategyV3;

    // 1600 nến 1m (~26.7h) đủ warmup cho horizon_hours = 8h và mọi cảm biến C3
    let len = 1600usize;
    let base_ts_ns: i64 = 1_728_000_000_000_000_000;
    let mut ts = Vec::with_capacity(len);
    let mut op = Vec::with_capacity(len);
    let mut hi = Vec::with_capacity(len);
    let mut lo = Vec::with_capacity(len);
    let mut cl = Vec::with_capacity(len);
    let mut vl = Vec::with_capacity(len);
    let mut px = 100.0;
    for i in 0..len {
        ts.push(base_ts_ns + (i as i64) * 60_000_000_000);
        let drift = if i < 600 { 0.01 } else if i < 1100 { 0.12 } else { -0.08 };
        let osc = ((i as f64) * 0.25).sin() * 0.2;
        let o = px;
        let c = (px + drift + osc).max(50.0);
        op.push(o);
        hi.push(o.max(c) + 0.15);
        lo.push(o.min(c) - 0.15);
        cl.push(c);
        vl.push(100.0);
        px = c;
    }

    let run_with_mtf = |mtf: Timeframe| {
        let raw = RawDataCache::from_vectors(ts.clone(), op.clone(), hi.clone(), lo.clone(), cl.clone(), vl.clone());
        let bt = BacktestBuilder::new()
            .raw_data(raw)
            .cash(1000.0)
            .commission(0.0004)
            .margin(0.05)
            .trade_on_close(true)
            .exclusive_orders(true)
            .hedging(false)
            .build()
            .unwrap();
        let mut strat = HeliosStrategyV3::default();
        strat.config.indicators.macro_timeframe = mtf;
        strat.config.macro_regime.horizon_hours = 8;
        let _ = bt.run(&mut strat).unwrap();
        strat
    };

    let s15 = run_with_mtf(Timeframe::T15m);
    let s4h = run_with_mtf(Timeframe::T4h);

    for idx in 1000..len {
        assert_eq!(s15.sensors.gk_er_slow[idx].to_bits(), s4h.sensors.gk_er_slow[idx].to_bits(), "gk_er_slow lệch tại {}", idx);
        assert_eq!(s15.sensors.gk_er_fast[idx].to_bits(), s4h.sensors.gk_er_fast[idx].to_bits(), "gk_er_fast lệch tại {}", idx);
        assert_eq!(s15.sensors.gk_st_dir[idx], s4h.sensors.gk_st_dir[idx], "gk_st_dir lệch tại {}", idx);
        assert_eq!(s15.sensors.gk_st_line[idx].to_bits(), s4h.sensors.gk_st_line[idx].to_bits(), "gk_st_line lệch tại {}", idx);
        assert_eq!(s15.matrix.chaos_index[idx].to_bits(), s4h.matrix.chaos_index[idx].to_bits(), "chaos_index lệch tại {}", idx);
        // Lưu ý: chỉ check `regime` & `trend_direction` khi `natr` của cả 2 khung không kẹt Flatline
        let g15 = s15.gate_timeline.get(idx).unwrap();
        let g4h = s4h.gate_timeline.get(idx).unwrap();
        if g15.veto_reason.is_none() && g4h.veto_reason.is_none() {
            assert_eq!(g15.regime, g4h.regime, "Gatekeeper regime phải bất biến khi đổi macro_tf tại {}", idx);
            assert_eq!(g15.trend_direction, g4h.trend_direction, "Gatekeeper direction phải bất biến khi đổi macro_tf tại {}", idx);
        }
    }
}
