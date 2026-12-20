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

use ferro_trade::data::Timeframe;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};
use serde::Deserialize;

/// Thang khung thời gian tăng dần dùng cho khóa bất biến `Vi mô (>= Base) < Vĩ mô` (PA A1.5).
const ORDERED_TIMEFRAMES: &[Timeframe] = &[
    Timeframe::T1s,
    Timeframe::T5s,
    Timeframe::T15s,
    Timeframe::T1m,
    Timeframe::T3m,
    Timeframe::T5m,
    Timeframe::T10m,
    Timeframe::T15m,
    Timeframe::T30m,
    Timeframe::T45m,
    Timeframe::T1h,
    Timeframe::T2h,
    Timeframe::T3h,
    Timeframe::T4h,
    Timeframe::T6h,
    Timeframe::T8h,
    Timeframe::T12h,
    Timeframe::T1d,
];

/// Trả về khung thời gian lớn nhất nhỏ hơn nghiêm ngặt `upper` (fallback `Timeframe::T1s`).
#[inline]
fn prev_timeframe_strictly_below(upper: Timeframe) -> Timeframe {
    ORDERED_TIMEFRAMES
        .iter()
        .rev()
        .copied()
        .find(|&tf| tf < upper)
        .unwrap_or(Timeframe::T1s)
}

/// Trả về khung thời gian nhỏ nhất lớn hơn nghiêm ngặt `lower` (fallback `Timeframe::T1d`).
#[inline]
fn next_timeframe_strictly_above(lower: Timeframe) -> Timeframe {
    ORDERED_TIMEFRAMES
        .iter()
        .copied()
        .find(|&tf| tf > lower)
        .unwrap_or(Timeframe::T1d)
}

/// CẤU TRÚC TỔNG THỂ (Root Config V3.4 — PA A1.5 & Soft-Lock FlashCrash PA T1)
#[derive(Debug, Clone, Deserialize, Default, DnaMappableMacro)]
pub struct HeliosConfigV3 {
    #[dna(nest)]
    #[serde(default)]
    pub indicators: IndicatorsConfig,
    #[dna(nest)]
    #[serde(default)]
    pub matrix: MatrixConfig,
    #[dna(nest)]
    #[serde(default)]
    pub arbiter: ArbiterConfig,
    #[dna(nest)]
    #[serde(default)]
    pub tactical_sniper: TacticalSniperConfig,
    #[dna(nest)]
    #[serde(default)]
    pub risk_management: RiskManagementConfig,
    #[serde(default)]
    #[dna(nest)]
    pub macro_regime: MacroRegimeConfig,
    /// [PA T1 — Soft-Lock, H-V3-07]: Tạm ngắt khỏi DNA (giải phóng 2 gen thừa), giữ vỏ cho khiên Live `[FUTURE-LIVE-01]`
    #[dna(skip)]
    #[serde(default)]
    pub circuit_breaker: FlashCrashBreakerConfig,
}

impl HeliosConfigV3 {
    /// 🛡️ PA A1.5 — Hàm khóa bất biến tập trung (gọi tại `update_from_dna()`, `init()`, và `AssetActor::apply_dna()`):
    /// 1. Khóa `macro_timeframe >= T15m` và ép toàn bộ khung Vi mô (`bbands`, `bbands_momentum`, `atr_sl`, `atr_signal`)
    ///    luôn nhỏ hơn nghiêm ngặt `macro_timeframe`.
    /// 2. Khóa `short_period < long_period` cho cả `kama_trend` và `kama_reversal`.
    pub fn enforce_invariants(&mut self) {
        self.enforce_invariants_for_base(None);
    }

    /// 🛡️ PA A1.5, Bước 1 A+ & Bước 2 G-Clean 3 — Khóa bất biến đầy đủ kèm khung dữ liệu cơ sở `base_tf`:
    /// 1. Khóa `macro_timeframe` trong `[T15m .. T8h]` và luôn lớn hơn nghiêm ngặt `base_tf` (nếu biết `base_tf`).
    /// 2. Khóa `atr_sl.timeframe` trong `[T15m.max(base_tf) .. T4h]` (tách độc lập khỏi `T1h` & `mom_tf`), và đồng bộ `atr_signal.timeframe = base_tf`.
    /// 3. Ép `bbands.timeframe` thỏa mãn `Base <= tf < macro_timeframe`, và `bbands_momentum.timeframe` thỏa mãn `Base <= tf <= macro_timeframe`.
    /// 4. Khóa bất biến KAMA: `short_period < long_period` cho cả `kama_trend` và `kama_reversal`.
    pub fn enforce_invariants_for_base(&mut self, base_tf: Option<Timeframe>) {
        // 1. Bảo đảm Vĩ mô nằm trong [base.max(T15m) .. T8h] và luôn lớn hơn nghiêm ngặt Base (nếu biết Base < T8h)
        let macro_min = base_tf
            .map(|b| b.max(Timeframe::T15m))
            .unwrap_or(Timeframe::T15m)
            .min(Timeframe::T8h);
        self.indicators.macro_timeframe = self
            .indicators
            .macro_timeframe
            .clamp(macro_min, Timeframe::T8h);
        if let Some(base) = base_tf {
            if self.indicators.macro_timeframe <= base {
                self.indicators.macro_timeframe =
                    next_timeframe_strictly_above(base).clamp(macro_min, Timeframe::T8h);
            }
        }

        let macro_tf = self.indicators.macro_timeframe;
        let max_micro_tf = prev_timeframe_strictly_below(macro_tf);

        // 2. Kẹp `atr_sl.timeframe` trong [T15m.max(base) .. T4h] (Plan 3: tháo khóa cứng T1h, giữ 15m/30m/45m) và đồng bộ `atr_signal` về `base`
        if let Some(base) = base_tf {
            let atr_sl_min = Timeframe::T15m.max(base);
            let atr_sl_max = Timeframe::T4h.max(atr_sl_min);
            self.indicators.atr_sl.timeframe = self
                .indicators
                .atr_sl
                .timeframe
                .clamp(atr_sl_min, atr_sl_max);
            self.indicators.atr_signal.timeframe = base;
        } else {
            self.indicators.atr_sl.timeframe = self
                .indicators
                .atr_sl
                .timeframe
                .clamp(Timeframe::T15m, Timeframe::T4h);
        }

        // 3. Ép khung Vi mô: bbands `< macro_tf`; bbands_momentum `<= macro_tf` (bảo toàn cặp đồng khung 15m+15m, 30m+30m, 1h+1h)
        let clamp_micro_strict = |tf: &mut Timeframe| {
            if let Some(base) = base_tf {
                if *tf < base {
                    *tf = base;
                }
            }
            if *tf >= macro_tf {
                *tf = max_micro_tf;
            }
            if let Some(base) = base_tf {
                if *tf < base {
                    *tf = base;
                }
            }
        };

        let clamp_micro_inclusive = |tf: &mut Timeframe| {
            if *tf > macro_tf {
                *tf = macro_tf;
            }
            if let Some(base) = base_tf {
                if *tf < base {
                    *tf = base;
                }
            }
        };

        clamp_micro_strict(&mut self.indicators.bbands.timeframe);
        clamp_micro_inclusive(&mut self.indicators.bbands_momentum.timeframe);

        // 4. Phòng vệ bất biến KAMA: short_period < long_period
        if self.indicators.kama_trend.short_period >= self.indicators.kama_trend.long_period {
            self.indicators.kama_trend.long_period = self.indicators.kama_trend.short_period + 2;
        }
        if self.indicators.kama_reversal.short_period >= self.indicators.kama_reversal.long_period {
            self.indicators.kama_reversal.long_period = self.indicators.kama_reversal.short_period + 2;
        }

        // 5. Phòng vệ bất biến Macro EMA_Hours (12.0..72.0h) & fast_ratio (0.25..0.60)
        if self.macro_regime.ema_slow_hours.is_finite() {
            self.macro_regime.ema_slow_hours = self.macro_regime.ema_slow_hours.clamp(12.0, 72.0);
        }
        if self.macro_regime.ema_fast_ratio.is_finite() {
            self.macro_regime.ema_fast_ratio = self.macro_regime.ema_fast_ratio.clamp(0.25, 0.60);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_trade::optimizer::DnaMappable;

    #[test]
    fn test_helios_config_v3_default_has_no_zero_periods() {
        let config = HeliosConfigV3::default();
        assert!(config.indicators.kama_trend.short_period > 0);
        assert!(config.indicators.kama_trend.long_period > 0);
        assert!(config.indicators.kama_trend.short_period < config.indicators.kama_trend.long_period);
        assert!(config.indicators.kama_reversal.short_period > 0);
        assert!(config.indicators.kama_reversal.long_period > 0);
        assert!(config.indicators.kama_reversal.short_period < config.indicators.kama_reversal.long_period);
        assert!(config.indicators.trend.period > 0);
        assert!(config.indicators.bbands.period > 0);
        assert!(config.indicators.bbands.nbdev > 0.0);
        assert!(config.indicators.atr_sl.period > 0);
        assert!(config.indicators.atr_signal.period > 0);
        assert!(config.indicators.natr.period > 0);
        assert!(config.indicators.micro_chaos.period > 0);
        assert!(config.indicators.vol_ma.period > 0);
        assert!(config.indicators.price_z_trend.lookback > 0);
        assert!(config.indicators.price_z_reversal.lookback > 0);
        assert!(config.indicators.vol_z_score.lookback > 0);
        assert_eq!(MatrixConfig::DNA_WIDTH, 0);
        assert_eq!(ArbiterConfig::DNA_WIDTH, 0);
        assert_eq!(MacroRegimeConfig::DNA_WIDTH, 7);
        assert_eq!(IndicatorsConfig::DNA_WIDTH, 7);
        assert_eq!(TacticalSniperConfig::DNA_WIDTH, 4);
        assert_eq!(RiskManagementConfig::DNA_WIDTH, 3);
        assert_eq!(HeliosConfigV3::DNA_WIDTH, 21);
        assert!((config.macro_regime.trend_hysteresis_pct - 0.15).abs() < 1e-12);
        assert!((config.macro_regime.ema_fast_ratio - 0.40).abs() < 1e-12);
        assert!((config.macro_regime.ema_slow_hours - 24.0).abs() < 1e-12);
        assert!((config.macro_regime.max_trending_chop - 60.0).abs() < 1e-12);
        assert_eq!(config.macro_regime.horizon_blocks, 10);
        assert_eq!(config.macro_regime.horizon_hours, 12);
        assert!((config.macro_regime.trend_er_min - 0.25).abs() < 1e-12);
        assert!((config.macro_regime.trend_score_min - 0.50).abs() < 1e-12);
        assert!((config.macro_regime.range_score_min - 0.50).abs() < 1e-12);
        assert!((config.macro_regime.dwell_hours - 1.0).abs() < 1e-12);
        assert_eq!(config.macro_regime.dir_block_tf, Timeframe::T15m);
        assert!((config.macro_regime.dir_atr_mult - 2.5).abs() < 1e-12);
        assert!((config.macro_regime.escape_er_min - 0.35).abs() < 1e-12);
        assert!((config.macro_regime.dir_deadband - 0.16).abs() < 1e-12);
        assert!(config.indicators.bbands.timeframe < config.indicators.macro_timeframe);
        assert!(config.indicators.bbands_momentum.timeframe <= config.indicators.macro_timeframe);
        assert_eq!(config.indicators.atr_sl.timeframe, Timeframe::T1h);
        assert!(config.indicators.atr_signal.timeframe < config.indicators.macro_timeframe);
        assert!((config.risk_management.risk_base.risk_per_trade_pct - 0.015).abs() < 1e-12);
        assert!((config.risk_management.risk_base.max_margin_pct - 0.10).abs() < 1e-12);
        assert!((config.risk_management.risk_base.sl_floor_atr_mult - 1.0).abs() < 1e-12);
        assert!((config.risk_management.risk_base.sl_floor_friction_mult - 2.5).abs() < 1e-12);
        assert!((config.risk_management.risk_base.sl_ceiling_atr_mult - 4.5).abs() < 1e-12);
        assert!((config.risk_management.risk_base.max_sl_price_pct - 0.06).abs() < 1e-12);
        assert!((config.risk_management.stop_management.sl_atr_floor_mult - 1.80).abs() < 1e-12);
        assert!((config.risk_management.stop_management.sl_buffer_atr - 0.0).abs() < 1e-12);
        assert!((config.risk_management.stop_management.arm_atr - 2.00).abs() < 1e-12);
        assert!((config.risk_management.stop_management.trail_ratio - 0.55).abs() < 1e-12);
        assert!((config.risk_management.stop_management.max_stagnant_hold_mins - 0.0).abs() < 1e-12);
        assert!((config.risk_management.stop_management.base_sl_atr - 2.0).abs() < 1e-12);
    }

    #[test]
    fn test_enforce_invariants_micro_below_macro_for_1m_5m_15m() {
        // 1. Base 1m: macro = 15m, bbands = 1h -> < 15m, bbands_momentum = 1h -> ép <= 15m (15m); atr_sl giữ 30m/45m trong [15m..4h], atr_signal = 1m
        let mut cfg_1m = HeliosConfigV3::default();
        cfg_1m.indicators.macro_timeframe = Timeframe::T15m;
        cfg_1m.indicators.atr_sl.timeframe = Timeframe::T30m;
        cfg_1m.indicators.bbands.timeframe = Timeframe::T1h;
        cfg_1m.indicators.bbands_momentum.timeframe = Timeframe::T1h;
        cfg_1m.enforce_invariants_for_base(Some(Timeframe::T1m));
        assert_eq!(cfg_1m.indicators.macro_timeframe, Timeframe::T15m);
        assert_eq!(cfg_1m.indicators.atr_sl.timeframe, Timeframe::T30m);
        assert_eq!(cfg_1m.indicators.atr_signal.timeframe, Timeframe::T1m);
        assert!(cfg_1m.indicators.bbands.timeframe >= Timeframe::T1m);
        assert!(cfg_1m.indicators.bbands.timeframe < cfg_1m.indicators.macro_timeframe);
        assert_eq!(cfg_1m.indicators.bbands_momentum.timeframe, Timeframe::T15m);

        // 1b. Bảo toàn cặp đồng khung 30m + 30m & atr_sl = 45m
        let mut cfg_eq = HeliosConfigV3::default();
        cfg_eq.indicators.macro_timeframe = Timeframe::T30m;
        cfg_eq.indicators.atr_sl.timeframe = Timeframe::T45m;
        cfg_eq.indicators.bbands_momentum.timeframe = Timeframe::T30m;
        cfg_eq.enforce_invariants_for_base(Some(Timeframe::T1m));
        assert_eq!(cfg_eq.indicators.atr_sl.timeframe, Timeframe::T45m);
        assert_eq!(cfg_eq.indicators.bbands_momentum.timeframe, Timeframe::T30m);

        // 2. Base 5m: atr_sl = 1m -> kẹp về 15m (không còn nuốt về 1h), atr_signal -> 5m, bbands_momentum = 1m (< Base) -> ép về [5m, 15m]
        let mut cfg_5m = HeliosConfigV3::default();
        cfg_5m.indicators.macro_timeframe = Timeframe::T15m;
        cfg_5m.indicators.atr_sl.timeframe = Timeframe::T1m;
        cfg_5m.indicators.atr_signal.timeframe = Timeframe::T3m;
        cfg_5m.indicators.bbands.timeframe = Timeframe::T1h;
        cfg_5m.indicators.bbands_momentum.timeframe = Timeframe::T1m;
        cfg_5m.enforce_invariants_for_base(Some(Timeframe::T5m));
        assert_eq!(cfg_5m.indicators.macro_timeframe, Timeframe::T15m);
        assert_eq!(cfg_5m.indicators.atr_sl.timeframe, Timeframe::T15m);
        assert_eq!(cfg_5m.indicators.atr_signal.timeframe, Timeframe::T5m);
        assert!(cfg_5m.indicators.bbands.timeframe >= Timeframe::T5m);
        assert!(cfg_5m.indicators.bbands.timeframe < cfg_5m.indicators.macro_timeframe);
        assert!(cfg_5m.indicators.bbands_momentum.timeframe >= Timeframe::T5m);
        assert!(cfg_5m.indicators.bbands_momentum.timeframe <= cfg_5m.indicators.macro_timeframe);

        // 3. Base 15m: macro = 15m (== Base) -> nâng lên 30m; atr_sl = 5m -> 15m, atr_signal = 15m, bbands* == 15m (< 30m)
        let mut cfg_15m = HeliosConfigV3::default();
        cfg_15m.indicators.macro_timeframe = Timeframe::T15m;
        cfg_15m.indicators.atr_sl.timeframe = Timeframe::T5m;
        cfg_15m.indicators.atr_signal.timeframe = Timeframe::T5m;
        cfg_15m.indicators.bbands.timeframe = Timeframe::T1h;
        cfg_15m.indicators.bbands_momentum.timeframe = Timeframe::T5m;
        cfg_15m.enforce_invariants_for_base(Some(Timeframe::T15m));
        assert_eq!(cfg_15m.indicators.macro_timeframe, Timeframe::T30m);
        assert_eq!(cfg_15m.indicators.atr_sl.timeframe, Timeframe::T15m);
        assert_eq!(cfg_15m.indicators.atr_signal.timeframe, Timeframe::T15m);
        assert_eq!(cfg_15m.indicators.bbands.timeframe, Timeframe::T15m);
        assert_eq!(cfg_15m.indicators.bbands_momentum.timeframe, Timeframe::T15m);

        // 3b. Base 4h: atr_sl tự nâng lên T4h theo T15m.max(base_tf) và T1d bị kẹp xuống T4h tại Base 1m
        let mut cfg_4h = HeliosConfigV3::default();
        cfg_4h.enforce_invariants_for_base(Some(Timeframe::T4h));
        assert_eq!(cfg_4h.indicators.atr_sl.timeframe, Timeframe::T4h);

        let mut cfg_atr_cap = HeliosConfigV3::default();
        cfg_atr_cap.indicators.atr_sl.timeframe = Timeframe::T1d;
        cfg_atr_cap.enforce_invariants_for_base(Some(Timeframe::T1m));
        assert_eq!(cfg_atr_cap.indicators.atr_sl.timeframe, Timeframe::T4h);

        // 4. Giới hạn trần macro_timeframe trong [base.max(T15m) .. T8h] (T45m/T8h giữ nguyên, T1d -> T8h)
        let mut cfg_cap = HeliosConfigV3::default();
        cfg_cap.indicators.macro_timeframe = Timeframe::T45m;
        cfg_cap.enforce_invariants_for_base(Some(Timeframe::T1m));
        assert_eq!(cfg_cap.indicators.macro_timeframe, Timeframe::T45m);

        cfg_cap.indicators.macro_timeframe = Timeframe::T8h;
        cfg_cap.enforce_invariants_for_base(Some(Timeframe::T1m));
        assert_eq!(cfg_cap.indicators.macro_timeframe, Timeframe::T8h);

        cfg_cap.indicators.macro_timeframe = Timeframe::T1d;
        cfg_cap.enforce_invariants_for_base(Some(Timeframe::T1m));
        assert_eq!(cfg_cap.indicators.macro_timeframe, Timeframe::T8h);
    }

    #[test]
    fn test_price_and_vol_zscore_params_dna_independence() {
        assert_eq!(PriceZScoreParams::DNA_WIDTH, 1);
        assert_eq!(VolZScoreParams::DNA_WIDTH, 1);
        assert_eq!(AtrSlParams::DNA_WIDTH, 2);
        assert_eq!(AtrSignalParams::DNA_WIDTH, 1);
        assert_eq!(MicroChaosParams::DNA_WIDTH, 0);
        assert_eq!(KamaParams::DNA_WIDTH, 2);
        assert_eq!(TrendParams::DNA_WIDTH, 1);
        assert_eq!(NAtrParams::DNA_WIDTH, 1);
        assert_eq!(BbandsMomentumParams::DNA_WIDTH, 2);
        assert_eq!(TacticalMomentumParams::DNA_WIDTH, 4);
        assert_eq!(TacticalSniperConfig::DNA_WIDTH, 4);
        assert_eq!(RiskStopParams::DNA_WIDTH, 3);
        assert_eq!(RiskManagementConfig::DNA_WIDTH, 3);
        assert_eq!(IndicatorsConfig::DNA_WIDTH, 7);
        assert_eq!(MacroRegimeConfig::DNA_WIDTH, 7);
        assert_eq!(HeliosConfigV3::DNA_WIDTH, 21);

        let ind_defs = IndicatorsConfig::parameter_defs();
        assert_eq!(ind_defs.len(), IndicatorsConfig::DNA_WIDTH);
        assert!(ind_defs.iter().any(|(k, _)| k == "macro_timeframe"));
        assert!(!ind_defs.iter().any(|(k, _)| k.starts_with("trend.")));
        assert!(ind_defs.iter().any(|(k, _)| k == "bbands_momentum.period"));
        assert!(!ind_defs.iter().any(|(k, _)| k == "bbands_momentum.nbdev"));
        assert!(ind_defs.iter().any(|(k, _)| k == "bbands_momentum.timeframe"));
        assert!(ind_defs.iter().any(|(k, _)| k == "atr_sl.period"));
        assert!(ind_defs.iter().any(|(k, _)| k == "atr_sl.timeframe"));
        assert!(ind_defs.iter().any(|(k, _)| k == "atr_signal.period"));
        assert!(ind_defs.iter().any(|(k, _)| k == "natr.period"));
        assert!(!ind_defs.iter().any(|(k, _)| k == "micro_chaos.period"));
        assert!(!ind_defs.iter().any(|(k, _)| k == "vol_z_score.lookback"));

        // Vòng 1 #[dna(skip)]: loại sạch các cảm biến của 4 scanner đang tắt & atr_signal.timeframe
        assert!(!ind_defs.iter().any(|(k, _)| k.starts_with("kama_trend.")));
        assert!(!ind_defs.iter().any(|(k, _)| k.starts_with("kama_reversal.")));
        assert!(!ind_defs.iter().any(|(k, _)| k.starts_with("bbands.")));
        assert!(!ind_defs.iter().any(|(k, _)| k.starts_with("price_z_trend.")));
        assert!(!ind_defs.iter().any(|(k, _)| k.starts_with("price_z_reversal.")));
        assert!(!ind_defs.iter().any(|(k, _)| k == "atr_signal.timeframe"));
        assert!(!ind_defs.iter().any(|(k, _)| k == "trend.timeframe"));
        assert!(!ind_defs.iter().any(|(k, _)| k == "natr.timeframe"));

        // Kiểm tra Plan 1+2+3 DNA membership
        let root_defs = HeliosConfigV3::parameter_defs();
        assert_eq!(root_defs.len(), HeliosConfigV3::DNA_WIDTH);
        assert!(!root_defs.iter().any(|(k, _)| k.starts_with("circuit_breaker.")));
        assert!(!root_defs.iter().any(|(k, _)| k == "macro_regime.ema_fast_ratio"));
        assert!(!root_defs.iter().any(|(k, _)| k == "macro_regime.ema_slow_hours"));
        assert!(!root_defs.iter().any(|(k, _)| k == "macro_regime.max_trending_chop"));
        assert!(!root_defs.iter().any(|(k, _)| k == "macro_regime.min_trending_er"));
        assert!(!root_defs.iter().any(|(k, _)| k == "macro_regime.min_dir_force"));
        assert!(!root_defs.iter().any(|(k, _)| k == "macro_regime.range_threshold_ratio"));
        assert!(!root_defs.iter().any(|(k, _)| k == "macro_regime.trend_hysteresis_pct"));
        assert!(!root_defs.iter().any(|(k, _)| k == "macro_regime.horizon_blocks"));
        assert!(root_defs.iter().any(|(k, _)| k == "macro_regime.horizon_hours"));
        assert!(root_defs.iter().any(|(k, _)| k == "macro_regime.trend_er_min"));
        assert!(!root_defs.iter().any(|(k, _)| k == "macro_regime.trend_score_min"));
        assert!(!root_defs.iter().any(|(k, _)| k == "macro_regime.range_score_min"));
        assert!(root_defs.iter().any(|(k, _)| k == "macro_regime.dwell_hours"));
        assert!(root_defs.iter().any(|(k, _)| k == "macro_regime.dir_block_tf"));
        assert!(root_defs.iter().any(|(k, _)| k == "macro_regime.dir_atr_mult"));
        assert!(!root_defs.iter().any(|(k, _)| k == "macro_regime.escape_er_min"));
        assert!(!root_defs.iter().any(|(k, _)| k == "macro_regime.dir_deadband"));
        assert!(root_defs.iter().any(|(k, _)| k == "macro_regime.chaos_veto_threshold"));
        assert!(root_defs.iter().any(|(k, _)| k == "macro_regime.min_natr_friction_mult"));
        assert!(!root_defs.iter().any(|(k, _)| k.starts_with("arbiter.")));
        assert!(!root_defs.iter().any(|(k, _)| k.starts_with("tactical_sniper.pullback.")));
        assert!(!root_defs.iter().any(|(k, _)| k.starts_with("tactical_sniper.range.")));
        assert!(!root_defs.iter().any(|(k, _)| k.starts_with("tactical_sniper.reversal.")));
        assert!(!root_defs.iter().any(|(k, _)| k.starts_with("tactical_sniper.absorption.")));
        assert!(!root_defs.iter().any(|(k, _)| k == "tactical_sniper.momentum.struct_sl_buffer_atr"));
        assert!(root_defs.iter().any(|(k, _)| k == "tactical_sniper.momentum.min_clv"));
        assert!(!root_defs.iter().any(|(k, _)| k == "tactical_sniper.momentum.max_adverse_slope"));
        assert!(!root_defs.iter().any(|(k, _)| k == "tactical_sniper.momentum.vol_z_threshold"));
        assert!(root_defs.iter().any(|(k, _)| k == "tactical_sniper.momentum.squeeze_threshold"));
        assert!(root_defs.iter().any(|(k, _)| k == "tactical_sniper.momentum.min_activation_score"));
        assert!(root_defs.iter().any(|(k, _)| k == "tactical_sniper.momentum.max_breakout_extension_atr"));
        assert!(!root_defs.iter().any(|(k, _)| k == "tactical_sniper.momentum.min_flow_dir"));
        assert!(root_defs.iter().any(|(k, _)| k == "risk_management.stop_management.sl_atr_floor_mult"));
        assert!(!root_defs.iter().any(|(k, _)| k == "risk_management.stop_management.sl_buffer_atr"));
        assert!(root_defs.iter().any(|(k, _)| k == "risk_management.stop_management.arm_atr"));
        assert!(root_defs.iter().any(|(k, _)| k == "risk_management.stop_management.trail_ratio"));
        assert!(!root_defs.iter().any(|(k, _)| k == "risk_management.stop_management.trail_buffer_r"));
        // TODO(Exp-ZOff): max_stagnant_hold_mins tạm #[dna(skip)] khi cô lập T2-B
        assert!(!root_defs.iter().any(|(k, _)| k == "risk_management.stop_management.max_stagnant_hold_mins"));
    }

    #[test]
    fn test_risk_stop_params_true_float_dna_ranges() {
        let stop_defs = RiskStopParams::parameter_defs();
        assert_eq!(stop_defs.len(), RiskStopParams::DNA_WIDTH);
        assert_eq!(RiskStopParams::DNA_WIDTH, 3);
        let expected = [
            ("sl_atr_floor_mult", 1.20, 2.80, 0.20),
            ("arm_atr", 0.60, 2.00, 0.10),
            ("trail_ratio", 0.30, 0.75, 0.05),
        ];
        assert!(!stop_defs.iter().any(|(k, _)| k == "sl_buffer_atr"));
        assert!(!stop_defs.iter().any(|(k, _)| k == "max_stagnant_hold_mins"));
        for (field, exp_min, exp_max, exp_step) in expected {
            let def = stop_defs.iter().find(|(k, _)| k == field).unwrap();
            match &def.1 {
                ferro_trade::optimizer::ParamDefinition::Range { min, max, step } => {
                    assert!((*min - exp_min).abs() < 1e-12, "Mismatch min for {}", field);
                    assert!((*max - exp_max).abs() < 1e-12, "Mismatch max for {}", field);
                    let s = step.expect("Expected discrete step for RiskStopParams");
                    assert!((s - exp_step).abs() < 1e-12, "Mismatch step for {}", field);
                }
                _ => panic!("{} phải là ParamDefinition::Range", field),
            }
        }
    }

    #[test]
    fn test_macro_and_micro_sensors_timeframe_subsets() {
        let ind_defs = IndicatorsConfig::parameter_defs();

        // 1. macro_timeframe chung phải gồm 15m, 30m, 45m, 1h, 2h, 3h, 4h, 6h, 8h
        let macro_tf_def = ind_defs.iter().find(|(k, _)| k == "macro_timeframe").unwrap();
        if let ferro_trade::optimizer::ParamDefinition::Options { values } = &macro_tf_def.1 {
            let str_values: Vec<&str> = values.iter().filter_map(|v| v.as_str()).collect();
            assert_eq!(str_values, vec!["15m", "30m", "45m", "1h", "2h", "3h", "4h", "6h", "8h"]);
        } else {
            panic!("macro_timeframe phải là ParamDefinition::Options");
        }

        // 1b. bbands_momentum.timeframe gồm 5m..2h; atr_sl.timeframe gồm 15m..4h; bbands.timeframe giữ 1m..15m
        let bbm_tf_def = ind_defs.iter().find(|(k, _)| k == "bbands_momentum.timeframe").unwrap();
        if let ferro_trade::optimizer::ParamDefinition::Options { values } = &bbm_tf_def.1 {
            let str_values: Vec<&str> = values.iter().filter_map(|v| v.as_str()).collect();
            assert_eq!(str_values, vec!["5m", "10m", "15m", "30m", "45m", "1h", "2h"]);
        } else {
            panic!("bbands_momentum.timeframe phải là ParamDefinition::Options");
        }
        let atr_sl_tf_def = ind_defs.iter().find(|(k, _)| k == "atr_sl.timeframe").unwrap();
        if let ferro_trade::optimizer::ParamDefinition::Options { values } = &atr_sl_tf_def.1 {
            let str_values: Vec<&str> = values.iter().filter_map(|v| v.as_str()).collect();
            assert_eq!(str_values, vec!["15m", "30m", "45m", "1h", "2h", "4h"]);
        } else {
            panic!("atr_sl.timeframe phải là ParamDefinition::Options");
        }
        let bb_defs = BbandsParams::parameter_defs();
        let bb_tf_def = bb_defs.iter().find(|(k, _)| k == "timeframe").unwrap();
        if let ferro_trade::optimizer::ParamDefinition::Options { values } = &bb_tf_def.1 {
            let str_values: Vec<&str> = values.iter().filter_map(|v| v.as_str()).collect();
            assert_eq!(str_values, vec!["1m", "3m", "5m", "10m", "15m"]);
        } else {
            panic!("BbandsParams.timeframe phải là ParamDefinition::Options");
        }

        // 2. TrendParams: period [6..36, step 2]
        let trend_defs = TrendParams::parameter_defs();
        assert_eq!(trend_defs.len(), 1);
        match &trend_defs[0].1 {
            ferro_trade::optimizer::ParamDefinition::Range { min, max, step } => {
                assert!((*min - 6.0).abs() < 1e-12);
                assert!((*max - 36.0).abs() < 1e-12);
                assert!((step.unwrap() - 2.0).abs() < 1e-12);
            }
            _ => panic!("TrendParams.period phải là ParamDefinition::Range"),
        }

        // 3. MicroChaosParams: đã #[dna(skip)] (chuyển sang C3_0Dwell_30mBlk cố định EXP 13F)
        let mc_defs = MicroChaosParams::parameter_defs();
        assert_eq!(mc_defs.len(), 0);

        // 4. BbandsMomentumParams.nbdev đã #[dna(skip)] (cố định 2.0)
        let bbm_defs = BbandsMomentumParams::parameter_defs();
        assert!(!bbm_defs.iter().any(|(k, _)| k == "nbdev"));

        // 5. MacroRegimeConfig: 7 gen Gatekeeper V3 (DualER 2-State + SuperTrend 1-Stream)
        let mr_defs = MacroRegimeConfig::parameter_defs();
        assert_eq!(mr_defs.len(), 7);
        let st_tf_def = mr_defs.iter().find(|(k, _)| k == "dir_block_tf").unwrap();
        if let ferro_trade::optimizer::ParamDefinition::Options { values } = &st_tf_def.1 {
            let str_values: Vec<&str> = values.iter().filter_map(|v| v.as_str()).collect();
            assert_eq!(str_values, vec!["15m", "30m", "1h", "2h"]);
        } else {
            panic!("dir_block_tf phải là ParamDefinition::Options");
        }
        let expected_mr_f64 = [
            ("horizon_hours", 4.0, 28.0, Some(4.0)),
            ("trend_er_min", 0.10, 0.50, Some(0.05)),
            ("dwell_hours", 0.0, 4.0, Some(0.5)),
            ("dir_atr_mult", 1.5, 4.5, Some(0.5)),
            ("chaos_veto_threshold", 0.25, 0.95, None),
            ("min_natr_friction_mult", 1.00, 15.0, None),
        ];
        for (field, exp_min, exp_max, exp_step) in expected_mr_f64 {
            let def = mr_defs.iter().find(|(k, _)| k == field).unwrap();
            match &def.1 {
                ferro_trade::optimizer::ParamDefinition::Range { min, max, step } => {
                    assert!((*min - exp_min).abs() < 1e-12, "Mismatch min for {}", field);
                    assert!((*max - exp_max).abs() < 1e-12, "Mismatch max for {}", field);
                    match (step, exp_step) {
                        (Some(s), Some(es)) => assert!((*s - es).abs() < 1e-12, "Mismatch step for {}", field),
                        (None, None) => {}
                        _ => panic!("Mismatch step Some/None for {}: {:?} vs {:?}", field, step, exp_step),
                    }
                }
                _ => panic!("{} phải là ParamDefinition::Range", field),
            }
        }

        // 6. TacticalMomentumParams: 4 gen PA 1 / V3 (max_adverse_slope đã #[dna(skip)])
        let mom_defs = TacticalMomentumParams::parameter_defs();
        assert_eq!(mom_defs.len(), TacticalMomentumParams::DNA_WIDTH);
        assert_eq!(TacticalMomentumParams::DNA_WIDTH, 4);
        let expected_mom_float = [
            ("min_activation_score", 0.35, 0.80),
            ("squeeze_threshold", 0.15, 0.85),
        ];
        for (field, exp_min, exp_max) in expected_mom_float {
            let def = mom_defs.iter().find(|(k, _)| k == field).unwrap();
            match &def.1 {
                ferro_trade::optimizer::ParamDefinition::Range { min, max, step } => {
                    assert!((*min - exp_min).abs() < 1e-12, "Mismatch min for {}", field);
                    assert!((*max - exp_max).abs() < 1e-12, "Mismatch max for {}", field);
                    assert!(step.is_none(), "Expected step = None (true float) for {}", field);
                }
                _ => panic!("{} phải là ParamDefinition::Range", field),
            }
        }
        let expected_mom_stepped = [
            ("max_breakout_extension_atr", 1.50, 5.50, 0.25),
            ("min_clv", -0.15, 0.45, 0.05),
        ];
        for (field, exp_min, exp_max, exp_step) in expected_mom_stepped {
            let def = mom_defs.iter().find(|(k, _)| k == field).unwrap();
            match &def.1 {
                ferro_trade::optimizer::ParamDefinition::Range { min, max, step } => {
                    assert!((*min - exp_min).abs() < 1e-12, "Mismatch min for {}", field);
                    assert!((*max - exp_max).abs() < 1e-12, "Mismatch max for {}", field);
                    let s = step.expect("Expected discrete step");
                    assert!((s - exp_step).abs() < 1e-12, "Mismatch step for {}", field);
                }
                _ => panic!("{} phải là ParamDefinition::Range", field),
            }
        }
    }

    #[test]
    fn test_legacy_kama_slope_json_aliases_deserialize_cleanly() {
        // Hỗ trợ ngược các file JSON champion cũ chứa kama_slope_scale_atr, anomaly & tên biến cũ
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
                    "climax_vol_threshold": 2.25,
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
        assert!((parsed.momentum.vol_z_threshold - 1.2).abs() < 1e-12);
        assert!((parsed.momentum.min_flow_dir - (-0.30)).abs() < 1e-12);
        assert!((parsed.range.max_adverse_force - 0.22).abs() < 1e-12);
        assert!((parsed.reversal.max_adverse_force - 0.45).abs() < 1e-12);
        assert!((parsed.reversal.climax_vol_z_threshold - 2.25).abs() < 1e-12);
        assert!((parsed.absorption.max_adverse_force - 0.18).abs() < 1e-12);

        let mom_alias: TacticalMomentumParams = serde_json::from_value(serde_json::json!({
            "min_vol_z_score": 1.75
        }))
        .unwrap();
        assert!((mom_alias.vol_z_threshold - 1.75).abs() < 1e-12);
        assert!((mom_alias.min_flow_dir - (-0.30)).abs() < 1e-12);
    }

    #[test]
    fn test_legacy_risk_base_json_backward_compatibility() {
        let legacy_json = serde_json::json!({
            "percent_per_trade": 0.20,
            "risk_per_trade_pct": 0.015,
            "max_cap_fraction": 0.25,
            "nuke_leverage": 50.0,
            "sl_min_dist_pct": 0.005,
            "base_lot_size": 0.01,
            "leverage": 20.0,
            "min_order_usd": 21.0,
            "taker_fee_rate": 0.0004
        });
        let parsed: RiskBaseParams = serde_json::from_value(legacy_json).unwrap();
        assert!((parsed.risk_per_trade_pct - 0.015).abs() < 1e-12);
        assert!((parsed.max_margin_pct - 0.25).abs() < 1e-12);
        assert!((parsed.sl_floor_atr_mult - 1.0).abs() < 1e-12);
        assert!((parsed.sl_floor_friction_mult - 2.5).abs() < 1e-12);
        assert!((parsed.sl_ceiling_atr_mult - 4.5).abs() < 1e-12);
        assert!((parsed.max_sl_price_pct - 0.06).abs() < 1e-12);
        assert_eq!(parsed.live_spread_pct, 0.0);

        let alias_cap: RiskBaseParams = serde_json::from_value(serde_json::json!({
            "max_capital_pct": 0.30
        }))
        .unwrap();
        assert!((alias_cap.max_margin_pct - 0.30).abs() < 1e-12);
        assert!((alias_cap.risk_per_trade_pct - 0.015).abs() < 1e-12);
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
            "be_trigger_r": 1.35,
            "range_be_trigger_r": 0.65,
            "tsl_atr_tight": 1.25,
            "tsl_atr_normal": 2.25,
            "tsl_atr_loose": 3.75,
            "mega_trend_r": 4.25,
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
        assert_eq!(RiskStopParams::DNA_WIDTH, 3);
        assert!((parsed.sl_atr_floor_mult - 1.80).abs() < 1e-12);
        assert!((parsed.sl_buffer_atr - 0.0).abs() < 1e-12);
        assert!((parsed.arm_atr - 2.00).abs() < 1e-12);
        assert!((parsed.trail_ratio - 0.55).abs() < 1e-12);
        assert!((parsed.max_stagnant_hold_mins - 240.0).abs() < 1e-12);
        assert!((parsed.base_sl_atr - 2.0).abs() < 1e-12);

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
