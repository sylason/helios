// strategies_backtests/helios/src/config/mod.rs

pub mod indicators;
pub mod gatekeeper;
pub mod arbiter;
pub mod tactical;
pub mod risk;

pub use indicators::*;
pub use gatekeeper::*;
pub use arbiter::*;
pub use tactical::*;
pub use risk::*;

pub use crate::matrix::MatrixConfig;

use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};
use serde::Deserialize;

/// CẤU TRÚC TỔNG THỂ (Root Config V3.3)
#[derive(Debug, Clone, Deserialize, Default, DnaMappableMacro)]
pub struct HeliosConfigV3 {
    #[dna(nest)]
    pub indicators: IndicatorsConfig,
    #[dna(nest)]
    pub matrix: MatrixConfig,
    #[dna(nest)]
    pub arbiter: ArbiterConfig,
    #[dna(nest)]
    pub tactical_sniper: TacticalSniperConfig,
    #[dna(nest)]
    pub risk_management: RiskManagementConfig,
    #[serde(default)]
    #[dna(nest)]
    pub macro_regime: MacroRegimeConfig,
    #[dna(nest)]
    #[serde(default)]
    pub circuit_breaker: FlashCrashBreakerConfig,
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_trade::optimizer::DnaMappable;

    #[test]
    fn test_helios_config_v3_default_has_no_zero_periods() {
        let config = HeliosConfigV3::default();
        assert!(config.indicators.kama.short_period > 0);
        assert!(config.indicators.kama.long_period > 0);
        assert!(config.indicators.kama.short_period < config.indicators.kama.long_period);
        assert!(config.indicators.adx.period > 0);
        assert!(config.indicators.bbands.period > 0);
        assert!(config.indicators.bbands.nbdev > 0.0);
        assert!(config.indicators.atr.period > 0);
        assert!(config.indicators.natr.period > 0);
        assert!(config.indicators.vol_ma.period > 0);
        assert!(config.indicators.price_z_score.lookback > 0);
        assert!(config.indicators.vol_z_score.lookback > 0);
        assert_eq!(MatrixConfig::DNA_WIDTH, 0);
        assert!(config.risk_management.risk_base.risk_per_trade_pct > 0.0);
        assert!(config.risk_management.risk_base.max_margin_pct > 0.0);
        assert!(config.risk_management.risk_base.defense_scale > 0.0);
        assert!(config.risk_management.stop_management.max_stagnant_hold_bars > 0);
        assert!(
            config.risk_management.stop_management.be_trigger_r
                < config.risk_management.stop_management.mega_trend_r
        );
    }

    #[test]
    fn test_price_and_vol_zscore_params_dna_independence() {
        // Tiểu chặng 5C-1 & 5C-3: PriceZScoreParams và VolZScoreParams đều chạy realtime trên base_tf (DNA_WIDTH = 1: chỉ lookback 15..300 step 15)
        assert_eq!(PriceZScoreParams::DNA_WIDTH, 1);
        assert_eq!(VolZScoreParams::DNA_WIDTH, 1);
        assert_eq!(AtrParams::DNA_WIDTH, 2);

        // Kiểm tra parameter definitions
        let p_defs = PriceZScoreParams::parameter_defs();
        assert_eq!(p_defs.len(), 1);
        assert_eq!(p_defs[0].0, "lookback");

        let v_defs = VolZScoreParams::parameter_defs();
        assert_eq!(v_defs.len(), 1);
        assert_eq!(v_defs[0].0, "lookback");

        // Kiểm tra IndicatorsConfig có chứa các khóa độc lập
        let ind_defs = IndicatorsConfig::parameter_defs();
        let has_price_lookback = ind_defs.iter().any(|(k, _)| k == "price_z_score.lookback");
        let has_price_tf = ind_defs.iter().any(|(k, _)| k == "price_z_score.timeframe");
        let has_vol_lookback = ind_defs.iter().any(|(k, _)| k == "vol_z_score.lookback");
        let has_vol_tf = ind_defs.iter().any(|(k, _)| k == "vol_z_score.timeframe");

        assert!(has_price_lookback, "Phải có indicators.price_z_score.lookback");
        assert!(!has_price_tf, "Tiểu chặng 5C-1: PriceZScore chạy realtime trên base_tf, không còn gen timeframe!");
        assert!(has_vol_lookback, "Phải có indicators.vol_z_score.lookback");
        assert!(!has_vol_tf, "Tiểu chặng 5C-3: VolZScore chạy realtime trên base_tf, không còn gen timeframe!");
    }

    #[test]
    fn test_micro_sensors_timeframe_subset() {
        // Tiểu chặng 5C-1: PriceZScoreParams không còn gen timeframe (luôn chạy realtime trên base_tf),
        // kiểm tra dải lookback (15..300, step 15 -> 19 bước chẵn)
        let p_defs = PriceZScoreParams::parameter_defs();
        match &p_defs[0].1 {
            ferro_trade::optimizer::ParamDefinition::Range { min, max, step } => {
                assert!((*min - 15.0).abs() < 1e-12);
                assert!((*max - 300.0).abs() < 1e-12);
                assert!((step.unwrap() - 15.0).abs() < 1e-12);
            }
            _ => panic!("PriceZScoreParams.lookback phải là ParamDefinition::Range"),
        }

        // Tiểu chặng 5C-3: VolZScoreParams không còn gen timeframe (luôn chạy realtime trên base_tf),
        // kiểm tra dải lookback (15..300, step 15 -> 19 bước chẵn)
        let v_defs = VolZScoreParams::parameter_defs();
        match &v_defs[0].1 {
            ferro_trade::optimizer::ParamDefinition::Range { min, max, step } => {
                assert!((*min - 15.0).abs() < 1e-12);
                assert!((*max - 300.0).abs() < 1e-12);
                assert!((step.unwrap() - 15.0).abs() < 1e-12);
            }
            _ => panic!("VolZScoreParams.lookback phải là ParamDefinition::Range"),
        }

        // Tiểu chặng 5C-4: BbandsParams cắt điểm mù 4h -> chỉ giữ 5m, 15m, 1h
        let bb_defs = BbandsParams::parameter_defs();
        if let ferro_trade::optimizer::ParamDefinition::Options { values } = &bb_defs[2].1 {
            let str_values: Vec<&str> = values.iter().filter_map(|v| v.as_str()).collect();
            assert!(str_values.contains(&"5m"));
            assert!(str_values.contains(&"15m"));
            assert!(str_values.contains(&"1h"));
            assert!(!str_values.contains(&"4h"), "BbandsParams không được chứa 4h (Tiểu chặng 5C-4 cắt điểm mù 239m)");
            assert_eq!(str_values.len(), 3);
        } else {
            panic!("BbandsParams::timeframe phải là ParamDefinition::Options");
        }

        // Tiểu chặng 5C-4: AtrParams.period (8..60, step 2) & subset 1m, 3m, 5m
        let atr_defs = AtrParams::parameter_defs();
        match &atr_defs[0].1 {
            ferro_trade::optimizer::ParamDefinition::Range { min, max, step } => {
                assert!((*min - 8.0).abs() < 1e-12);
                assert!((*max - 60.0).abs() < 1e-12);
                assert!((step.unwrap() - 2.0).abs() < 1e-12);
            }
            _ => panic!("AtrParams.period phải là ParamDefinition::Range"),
        }
        let atr_tf_def = &atr_defs[1].1;
        if let ferro_trade::optimizer::ParamDefinition::Options { values } = atr_tf_def {
            let str_values: Vec<&str> = values.iter().filter_map(|v| v.as_str()).collect();
            assert!(str_values.contains(&"1m"));
            assert!(str_values.contains(&"3m"));
            assert!(str_values.contains(&"5m"));
            assert!(!str_values.contains(&"1h"), "AtrParams không được chứa 1h");
            assert!(!str_values.contains(&"4h"), "AtrParams không được chứa 4h");
        } else {
            panic!("timeframe phải là ParamDefinition::Options");
        }

        let natr_defs = NAtrParams::parameter_defs();
        let natr_tf_def = &natr_defs[1].1;
        if let ferro_trade::optimizer::ParamDefinition::Options { values } = natr_tf_def {
            let str_values: Vec<&str> = values.iter().filter_map(|v| v.as_str()).collect();
            assert!(str_values.contains(&"15m"));
            assert!(str_values.contains(&"1h"));
            assert!(!str_values.contains(&"4h"), "NAtrParams không được chứa 4h (Tiểu chặng 5B-Final cắt điểm mù 239m)");
            assert!(!str_values.contains(&"1m"), "NAtrParams không được chứa 1m");
            assert!(!str_values.contains(&"5m"), "NAtrParams không được chứa 5m");
        } else {
            panic!("timeframe phải là ParamDefinition::Options");
        }

        // 🧭 Tiểu chặng 5B-Final: Neo Vĩ mô đồng nhất cho AdxParams (15m, 1h — không chứa 1m/5m và cắt điểm mù 4h)
        let adx_defs = AdxParams::parameter_defs();
        let adx_tf_def = &adx_defs[1].1;
        if let ferro_trade::optimizer::ParamDefinition::Options { values } = adx_tf_def {
            let str_values: Vec<&str> = values.iter().filter_map(|v| v.as_str()).collect();
            assert!(str_values.contains(&"15m"));
            assert!(str_values.contains(&"1h"));
            assert!(!str_values.contains(&"4h"), "AdxParams không được chứa 4h (Tiểu chặng 5B-Final cắt điểm mù 239m)");
            assert!(!str_values.contains(&"1m"), "AdxParams không được chứa 1m");
            assert!(!str_values.contains(&"5m"), "AdxParams không được chứa 5m");
        } else {
            panic!("AdxParams::timeframe phải là ParamDefinition::Options");
        }

        // Bất biến KamaParams: short_period.max (18) < long_period.min (20) & neo Vĩ mô 15m, 1h (Tiểu chặng 5C-2 cắt điểm mù 4h)
        let kama_defs = KamaParams::parameter_defs();
        match (&kama_defs[0].1, &kama_defs[1].1) {
            (
                ferro_trade::optimizer::ParamDefinition::Range { min: s_min, max: s_max, step: s_step },
                ferro_trade::optimizer::ParamDefinition::Range { min: l_min, .. },
            ) => {
                assert!((*s_min - 6.0).abs() < 1e-12);
                assert!((*s_max - 18.0).abs() < 1e-12);
                assert!((s_step.unwrap() - 2.0).abs() < 1e-12);
                assert!(*s_max < *l_min, "KamaParams::short_period.max phải nhỏ hơn long_period.min");
            }
            other => panic!("KamaParams period phải là Range, nhận {:?}", other),
        }
        if let ferro_trade::optimizer::ParamDefinition::Options { values } = &kama_defs[2].1 {
            let str_values: Vec<&str> = values.iter().filter_map(|v| v.as_str()).collect();
            assert!(str_values.contains(&"15m"));
            assert!(str_values.contains(&"1h"));
            assert!(!str_values.contains(&"4h"), "KamaParams không được chứa 4h (Tiểu chặng 5C-2 đồng bộ 15m/1h với Adx & NAtr)");
            assert!(!str_values.contains(&"1m"), "KamaParams không được chứa 1m");
            assert!(!str_values.contains(&"5m"), "KamaParams không được chứa 5m");
        } else {
            panic!("KamaParams::timeframe phải là ParamDefinition::Options");
        }
    }

    #[test]
    fn test_legacy_kama_slope_json_aliases_deserialize_cleanly() {
        // Hỗ trợ ngược các file JSON champion cũ chứa kama_slope_scale_atr & tên biến slope cũ
        let raw_json = serde_json::json!({
            "matrix": { "kama_slope_scale_atr": 0.20 },
            "tactical_sniper": {
                "pullback": {
                    "max_initial_sl_pct": 0.12,
                    "stoch_pullback_thresh": 30.0,
                    "kama_slope_threshold": 0.08
                },
                "momentum": {
                    "max_initial_sl_pct": 0.10,
                    "rsi_threshold": 55.0,
                    "vol_z_threshold": 1.2,
                    "max_adverse_slope": 0.12
                },
                "range": {
                    "max_initial_sl_pct": 0.08,
                    "max_adverse_slope": 0.22
                },
                "reversal": {
                    "max_initial_sl_pct": 0.15,
                    "z_score_threshold": 2.0,
                    "min_reversal_displacement": 0.5,
                    "wick_sl_buffer_atr": 0.5,
                    "max_adverse_kama_slope": 0.45
                },
                "anomaly": {
                    "max_initial_sl_pct": 0.10,
                    "wick_atr_threshold": 2.0,
                    "z_score_threshold": 2.0,
                    "wick_sl_buffer_atr": 0.5,
                    "min_activation_score": 0.1
                },
                "absorption": {
                    "max_initial_sl_pct": 0.15,
                    "squeeze_threshold": 0.5,
                    "vol_z_threshold": 2.0,
                    "max_adverse_slope": 0.18
                }
            }
        });
        let parsed: TacticalSniperConfig =
            serde_json::from_value(raw_json["tactical_sniper"].clone()).unwrap();
        let parsed_matrix: MatrixConfig =
            serde_json::from_value(raw_json["matrix"].clone()).unwrap();
        assert_eq!(MatrixConfig::DNA_WIDTH, 0);
        let _ = parsed_matrix;
        assert!((parsed.pullback.min_directional_force - 0.08).abs() < 1e-12);
        assert!((parsed.momentum.max_adverse_force - 0.12).abs() < 1e-12);
        assert!((parsed.range.max_adverse_force - 0.22).abs() < 1e-12);
        assert!((parsed.reversal.max_adverse_force - 0.45).abs() < 1e-12);
        assert!((parsed.absorption.max_adverse_force - 0.18).abs() < 1e-12);
    }

    #[test]
    fn test_legacy_risk_base_json_backward_compatibility() {
        let legacy_json = serde_json::json!({
            "percent_per_trade": 0.20,
            "max_cap_fraction": 0.25,
            "nuke_leverage": 50.0,
            "sl_min_dist_pct": 0.005,
            "base_lot_size": 0.01,
            "leverage": 20.0,
            "min_order_usd": 21.0,
            "taker_fee_rate": 0.0004
        });
        let parsed: RiskBaseParams = serde_json::from_value(legacy_json).unwrap();
        assert!(
            (parsed.risk_per_trade_pct - 0.015).abs() < 1e-12,
            "Không được map nhầm percent_per_trade (0.20 ký quỹ) sang risk_per_trade_pct!"
        );
        assert!((parsed.max_margin_pct - 0.25).abs() < 1e-12);
        assert!((parsed.defense_scale - 1.0).abs() < 1e-12);
        assert_eq!(parsed.live_spread_pct, 0.0);
    }

    #[test]
    fn test_legacy_risk_stop_params_json_backward_compatibility() {
        let legacy_stop_json = serde_json::json!({
            "tsl_buffer_floor_atr": 1.0,
            "default_sl_roe_cap": 0.15,
            "time_countdown_bars": 120,
            "tighten_step_multiplier": 0.80,
            "base_be_roe_trigger": 0.10,
            "be_atr_trigger_trend": 2.0,
            "be_buffer_atr_trend": 1.0,
            "tsl_atr_tight": 1.25,
            "tsl_atr_normal": 2.25,
            "tsl_atr_loose": 3.75,
            "mega_trend_pnl_trigger": 0.05,
            "mega_trend_lock_ratio": 0.60,
            "mega_trend_min_lock_roe": 0.20,
            "max_stagnant_hold_bars": 240,
            "stagnant_min_profit_pct": 0.01,
            "ttp_activation_roe": 0.20,
            "ttp_callback_atr": 0.80,
            "dynamic_tp_min_gain_pct": 0.002
        });
        let parsed: RiskStopParams = serde_json::from_value(legacy_stop_json).unwrap();
        assert_eq!(RiskStopParams::DNA_WIDTH, 8);
        assert!((parsed.be_trigger_r - 1.20).abs() < 1e-12);
        assert!((parsed.range_be_trigger_r - 0.70).abs() < 1e-12);
        // Xác minh alias tương thích ngược từ `tp_be_ratio` sang `range_be_trigger_r`
        let alias_parsed: RiskStopParams =
            serde_json::from_value(serde_json::json!({ "tp_be_ratio": 0.65 })).unwrap();
        assert!((alias_parsed.range_be_trigger_r - 0.65).abs() < 1e-12);
        assert!((parsed.mega_trend_r - 3.50).abs() < 1e-12);
        assert!((parsed.mega_trend_lock_ratio - 0.60).abs() < 1e-12);
        assert!((parsed.tsl_atr_tight - 1.25).abs() < 1e-12);
        assert!((parsed.tsl_atr_normal - 2.25).abs() < 1e-12);
        assert!((parsed.tsl_atr_loose - 3.75).abs() < 1e-12);
        assert_eq!(parsed.max_stagnant_hold_bars, 240);

        for id in [
            crate::types::ScannerId::TrendPullback,
            crate::types::ScannerId::MomentumIgnition,
            crate::types::ScannerId::RangeOscillator,
            crate::types::ScannerId::ClimaxReversal,
            crate::types::ScannerId::AbsorptionScout,
        ] {
            assert_eq!(crate::types::ScannerId::from_tag(id.as_str()), Some(id));
        }
        assert_eq!(crate::types::ScannerId::from_tag("UNKNOWN"), None);
    }
}
