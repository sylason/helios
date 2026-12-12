// strategies_backtests/helios/src/gatekeeper/regime.rs

use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::config::MacroRegimeConfig;
use crate::types::{GateVetoReason, MarketRegime, TrendDirection};

/// Đọc và kiểm định lực định hướng ròng `directional_force ∈ [-1.0, +1.0]` tại bar `i` (DRY giữa `Gatekeeper` & `regime`):
/// - Nếu `matrix.directional_force` có phần tử: đọc trực tiếp tại `i` (thiếu/NaN -> `None` => `DataAnomaly`).
/// - Nếu `matrix.directional_force` rỗng nhưng `trend_slope`/`trend_atr` có dữ liệu: tính trực tiếp `tanh(slope / atr)`
///   (thiếu/NaN/`atr < 0` -> `None` => `DataAnomaly`).
/// - Chỉ fallback `Some(0.0)` khi cả 3 mảng đều rỗng trong mock unit test tối giản.
#[inline]
pub fn resolve_directional_force(
    i: usize,
    sensors: &HeliosSensors,
    matrix: &MarketMatrixV3,
) -> Option<f64> {
    if !matrix.directional_force.is_empty() {
        let force = matrix.directional_force.get(i).copied()?;
        if force.is_finite() {
            Some(force)
        } else {
            None
        }
    } else if !sensors.trend_slope.is_empty() || !sensors.trend_atr.is_empty() {
        let slope = sensors.trend_slope.get(i).copied()?;
        let atr = sensors.trend_atr.get(i).copied()?;
        let force = crate::matrix::regime::compute_directional_force_point(slope, atr);
        if force.is_finite() {
            Some(force)
        } else {
            None
        }
    } else {
        Some(0.0)
    }
}

/// Phân loại `Trending` vs `MarketRegime::Neutral` + `TrendDirection` cho `Gatekeeper G-Clean 3` (Vòng 1, không có `RangeBound`):
/// - Vào `Trending`: `er >= min_er && dir_force.abs() >= min_dir_force`.
/// - Giữ `Trending` khi `*is_in_trending == true`:
///   `er >= (1.0 - hyst_pct) * min_er && dir_force.abs() >= (1.0 - hyst_pct) * min_dir_force`
///   với `hyst_pct = cfg.trend_hysteresis_pct.clamp(0.0, 0.35)`.
/// - Hướng vĩ mô `TrendDirection` (`Neutral Deadband`):
///   - Đạt ngưỡng + `dir_force > 0.0` -> `(MarketRegime::Trending, TrendDirection::Bullish)`.
///   - Đạt ngưỡng + `dir_force < 0.0` -> `(MarketRegime::Trending, TrendDirection::Bearish)`.
///   - Mọi trường hợp khác (bao gồm `dir_force == 0.0` hoặc trong Deadband) -> `(MarketRegime::Neutral, TrendDirection::Neutral)`.
#[inline]
pub fn classify_trending_or_neutral_with_state(
    er: f64,
    dir_force: f64,
    cfg: &MacroRegimeConfig,
    is_in_trending: &mut bool,
) -> (MarketRegime, TrendDirection) {
    if !er.is_finite() || er < 0.0 || !dir_force.is_finite() {
        return (MarketRegime::DataAnomaly, TrendDirection::Neutral);
    }

    // Sanitize ngưỡng config chống NaN/ngoài biên làm tê liệt phân loại
    let min_er = if cfg.min_trending_er.is_finite() {
        cfg.min_trending_er.clamp(0.0, 1.0)
    } else {
        0.35
    };
    let min_dir_force = if cfg.min_dir_force.is_finite() {
        cfg.min_dir_force.clamp(0.0, 1.0)
    } else {
        0.20
    };
    let hyst_pct = if cfg.trend_hysteresis_pct.is_finite() {
        cfg.trend_hysteresis_pct.clamp(0.0, 0.35)
    } else {
        0.15
    };

    let (eff_er, eff_dir_force) = if *is_in_trending {
        let scale = 1.0 - hyst_pct;
        (min_er * scale, min_dir_force * scale)
    } else {
        (min_er, min_dir_force)
    };

    if er >= eff_er && dir_force.abs() >= eff_dir_force {
        if dir_force > 0.0 {
            *is_in_trending = true;
            (MarketRegime::Trending, TrendDirection::Bullish)
        } else if dir_force < 0.0 {
            *is_in_trending = true;
            (MarketRegime::Trending, TrendDirection::Bearish)
        } else {
            *is_in_trending = false;
            (MarketRegime::Neutral, TrendDirection::Neutral)
        }
    } else {
        *is_in_trending = false;
        (MarketRegime::Neutral, TrendDirection::Neutral)
    }
}

/// Phân loại chế độ thị trường vĩ mô khách quan (`G-Clean 3`: `Trending` vs `Neutral`, không `RangeBound` ở Vòng 1).
/// Wrapper không trạng thái dùng cho unit test đơn lẻ; chuỗi liên hoàn dùng `PrecomputedGateSeries` để giữ Hysteresis.
pub fn classify_macro_regime(
    tick: &TickContext,
    sensors: &HeliosSensors,
    matrix: &MarketMatrixV3,
    cfg: &MacroRegimeConfig,
    veto_reason: Option<GateVetoReason>,
) -> MarketRegime {
    if let Some(reason) = veto_reason {
        return match reason {
            GateVetoReason::FlashCrashFreeze => MarketRegime::TurbulentChaos,
            GateVetoReason::MacroFlatline => MarketRegime::VolatilityFlatline,
            GateVetoReason::ChaosWhipsaw => MarketRegime::TurbulentChaos,
            GateVetoReason::DataAnomaly => MarketRegime::DataAnomaly,
        };
    }

    let i = tick.i;
    let Some(er) = sensors.efficiency_ratio.get(i).copied() else {
        return MarketRegime::DataAnomaly;
    };

    let Some(dir_force) = resolve_directional_force(i, sensors, matrix) else {
        return MarketRegime::DataAnomaly;
    };

    let mut stateless_trending = false;
    let (regime, _) = classify_trending_or_neutral_with_state(
        er,
        dir_force,
        cfg,
        &mut stateless_trending,
    );
    regime
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn test_g_clean3_deadband_hysteresis_and_anomaly() {
        let mut cfg = MacroRegimeConfig::default();
        cfg.min_trending_er = 0.35;
        cfg.min_dir_force = 0.20;
        cfg.trend_hysteresis_pct = 0.20;

        let mut in_trending = false;

        // 1. Neutral Deadband: ER đạt nhưng |dir_force| < 0.20 (kể cả 0.0) -> Neutral
        assert_eq!(
            classify_trending_or_neutral_with_state(0.50, 0.0, &cfg, &mut in_trending),
            (MarketRegime::Neutral, TrendDirection::Neutral)
        );
        assert!(!in_trending);
        assert_eq!(
            classify_trending_or_neutral_with_state(0.50, 0.19, &cfg, &mut in_trending),
            (MarketRegime::Neutral, TrendDirection::Neutral)
        );
        assert!(!in_trending);

        // 2. Entry Bullish & giữ pha nhờ Hysteresis (eff_er = 0.28, eff_dir = 0.16)
        assert_eq!(
            classify_trending_or_neutral_with_state(0.36, 0.21, &cfg, &mut in_trending),
            (MarketRegime::Trending, TrendDirection::Bullish)
        );
        assert!(in_trending);
        assert_eq!(
            classify_trending_or_neutral_with_state(0.29, 0.17, &cfg, &mut in_trending),
            (MarketRegime::Trending, TrendDirection::Bullish)
        );
        assert!(in_trending);

        // 3. Rớt dưới ngưỡng giữ -> thoát về Neutral
        assert_eq!(
            classify_trending_or_neutral_with_state(0.29, 0.15, &cfg, &mut in_trending),
            (MarketRegime::Neutral, TrendDirection::Neutral)
        );
        assert!(!in_trending);

        // 4. Entry Bearish
        assert_eq!(
            classify_trending_or_neutral_with_state(0.40, -0.25, &cfg, &mut in_trending),
            (MarketRegime::Trending, TrendDirection::Bearish)
        );
        assert!(in_trending);

        // 5. DataAnomaly khi ER/dir_force bất thường
        assert_eq!(
            classify_trending_or_neutral_with_state(f64::NAN, 0.30, &cfg, &mut in_trending),
            (MarketRegime::DataAnomaly, TrendDirection::Neutral)
        );
    }

    #[test]
    fn test_resolve_directional_force_from_slope_atr_and_fallback() {
        let mut sensors = HeliosSensors::default();
        let matrix = MarketMatrixV3::default();
        assert_eq!(resolve_directional_force(0, &sensors, &matrix), Some(0.0));

        sensors.trend_slope = Arc::new(vec![0.5, -1.0, 0.0]);
        sensors.trend_atr = Arc::new(vec![1.0, 1.0, 0.0]);
        let f0 = resolve_directional_force(0, &sensors, &matrix).unwrap();
        let f1 = resolve_directional_force(1, &sensors, &matrix).unwrap();
        let f2 = resolve_directional_force(2, &sensors, &matrix).unwrap();
        assert!((f0 - 0.5_f64.tanh()).abs() < 1e-12);
        assert!((f1 - (-1.0_f64).tanh()).abs() < 1e-12);
        assert_eq!(f2, 0.0);

        // Mismatched length -> None (DataAnomaly)
        sensors.trend_atr = Arc::new(vec![1.0]);
        assert_eq!(resolve_directional_force(1, &sensors, &matrix), None);
    }
}
