// strategies_backtests/helios/src/gatekeeper/regime.rs

use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::config::MacroRegimeConfig;
use crate::types::{GateVetoReason, MarketRegime, TrendDirection};

/// Đọc và kiểm định lực định hướng ròng `directional_force ∈ [-1.0, +1.0]` tại bar `i` (DRY giữa `Gatekeeper` & `regime`):
/// - Nếu `matrix.directional_force` có phần tử: đọc trực tiếp tại `i` (thiếu/NaN -> `None` => `DataAnomaly`).
/// - Nếu `matrix.directional_force` rỗng nhưng `pdi`/`mdi` có dữ liệu: tính trực tiếp từ `(pdi, mdi)` (thiếu/NaN/âm -> `None` => `DataAnomaly`).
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
    } else if !sensors.pdi.is_empty() || !sensors.mdi.is_empty() {
        let pdi = sensors.pdi.get(i).copied()?;
        let mdi = sensors.mdi.get(i).copied()?;
        if !pdi.is_finite() || pdi < 0.0 || !mdi.is_finite() || mdi < 0.0 {
            None
        } else {
            let force = crate::matrix::regime::compute_directional_force_point(pdi, mdi);
            if force.is_finite() {
                Some(force)
            } else {
                None
            }
        }
    } else {
        Some(0.0)
    }
}

/// Phân loại `Trending` vs `MarketRegime::Neutral` + `TrendDirection` cho `Gatekeeper 1C-Final` (Vòng 1, không có `RangeBound`):
/// - Vào `Trending`: `er >= min_er && adx.max(impulse) >= min_adx`.
/// - Giữ `Trending` khi `*is_in_trending == true`:
///   `er >= (1.0 - hyst_pct) * min_er && adx.max(impulse) >= (1.0 - hyst_pct) * min_adx`
///   với `hyst_pct = cfg.trend_hysteresis_pct.clamp(0.0, 0.35)`.
/// - Hướng vĩ mô `TrendDirection`:
///   - Khi `Trending`: `Bullish` nếu `dir_force >= 0.0`, `Bearish` nếu `dir_force < 0.0`.
///   - Mọi chế độ != `Trending`: luôn trả `TrendDirection::Neutral`.
#[inline]
pub fn classify_trending_or_neutral_with_state(
    er: f64,
    adx: f64,
    dir_force: f64,
    cfg: &MacroRegimeConfig,
    is_in_trending: &mut bool,
) -> (MarketRegime, TrendDirection) {
    if !er.is_finite()
        || er < 0.0
        || !adx.is_finite()
        || adx < 0.0
        || !dir_force.is_finite()
    {
        return (MarketRegime::DataAnomaly, TrendDirection::Neutral);
    }

    // Sanitize ngưỡng config chống NaN/ngoài biên làm tê liệt phân loại
    let min_er = if cfg.min_trending_er.is_finite() {
        cfg.min_trending_er.clamp(0.0, 1.0)
    } else {
        0.35
    };
    let min_adx = if cfg.min_trending_adx.is_finite() {
        cfg.min_trending_adx.clamp(0.0, 100.0)
    } else {
        25.0
    };
    let hyst_pct = if cfg.trend_hysteresis_pct.is_finite() {
        cfg.trend_hysteresis_pct.clamp(0.0, 0.35)
    } else {
        0.15
    };

    // Đọc xung lực định hướng 1-lớp smoothing |DI+ - DI-| = |directional_force| * 100.0:
    // - `ADX` (2 lớp EMA) giữ vững Trending qua nhịp hồi ngắn.
    // - `impulse_power` (1 lớp EMA) cắt độ trễ ADX ở nến 1-2 khi phá biên/sập mạnh.
    let impulse_power = dir_force.abs() * 100.0;
    let trend_power = adx.max(impulse_power);

    let (eff_er, eff_adx) = if *is_in_trending {
        let scale = 1.0 - hyst_pct;
        (min_er * scale, min_adx * scale)
    } else {
        (min_er, min_adx)
    };

    if er >= eff_er && trend_power >= eff_adx {
        *is_in_trending = true;
        let trend_direction = if dir_force >= 0.0 {
            TrendDirection::Bullish
        } else {
            TrendDirection::Bearish
        };
        (MarketRegime::Trending, trend_direction)
    } else {
        *is_in_trending = false;
        (MarketRegime::Neutral, TrendDirection::Neutral)
    }
}

/// Phân loại chế độ thị trường vĩ mô khách quan (`1C-Final`: `Trending` vs `Neutral`, không `RangeBound` ở Vòng 1).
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
    let (Some(er), Some(adx)) = (
        sensors.efficiency_ratio.get(i).copied(),
        sensors.adx.get(i).copied(),
    ) else {
        return MarketRegime::DataAnomaly;
    };

    let Some(dir_force) = resolve_directional_force(i, sensors, matrix) else {
        return MarketRegime::DataAnomaly;
    };

    let mut stateless_trending = false;
    let (regime, _) = classify_trending_or_neutral_with_state(
        er,
        adx,
        dir_force,
        cfg,
        &mut stateless_trending,
    );
    regime
}
