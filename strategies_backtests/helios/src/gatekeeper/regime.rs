// strategies_backtests/helios/src/gatekeeper/regime.rs

use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::config::MacroRegimeConfig;
use crate::types::{GateVetoReason, MarketRegime};

/// Phân loại chế độ thị trường vĩ mô khách quan (Tiểu chặng 4B-1 — Cách 4B+):
/// - Dùng đồng thuận kép `ER >= min_trending_er && max(ADX, |DI+ - DI-|) >= min_trending_adx`.
/// - Kiểm định đồng thời tính hợp lệ dữ liệu của `ER`, `ADX`, `Squeeze Intensity` và `directional_force`.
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
    let (Some(er), Some(adx), Some(sq)) = (
        sensors.efficiency_ratio.get(i).copied(),
        sensors.adx.get(i).copied(),
        matrix.squeeze_intensity.get(i).copied(),
    ) else {
        return MarketRegime::DataAnomaly;
    };

    // 🛑 PHÁT HIỆN DỊ TẬT SỐ HỌC: Bất kỳ cảm biến vĩ mô nào NaN/±Inf/âm -> DataAnomaly
    if !er.is_finite()
        || er < 0.0
        || !adx.is_finite()
        || adx < 0.0
        || !sq.is_finite()
        || sq < 0.0
    {
        return MarketRegime::DataAnomaly;
    }

    // Đọc xung lực định hướng 1-lớp smoothing |DI+ - DI-| = |directional_force| * 100.0 (DRY từ Matrix/Sensors):
    // - Nếu `matrix.directional_force` có phần tử tại `i`: dùng trực tiếp (kể cả NaN tường minh -> DataAnomaly).
    // - Nếu `matrix.directional_force` rỗng nhưng `pdi`/`mdi` có dữ liệu: tính trực tiếp (lệch độ dài/NaN -> DataAnomaly).
    // - Chỉ fallback `0.0` (rơi về ADX thuần) khi cả 3 mảng đều rỗng trong mock unit test tối giản.
    let impulse_power = if let Some(force) = matrix.directional_force.get(i).copied() {
        if !force.is_finite() {
            return MarketRegime::DataAnomaly;
        }
        force.abs() * 100.0
    } else if !sensors.pdi.is_empty() || !sensors.mdi.is_empty() {
        let pdi = sensors.pdi.get(i).copied().unwrap_or(f64::NAN);
        let mdi = sensors.mdi.get(i).copied().unwrap_or(f64::NAN);
        if !pdi.is_finite() || pdi < 0.0 || !mdi.is_finite() || mdi < 0.0 {
            return MarketRegime::DataAnomaly;
        }
        crate::matrix::regime::compute_directional_force_point(pdi, mdi).abs() * 100.0
    } else {
        0.0
    };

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

    // 🧭 PHÂN LOẠI 2 PHA NỀN ĐỒNG THUẬN KÉP (CHẶNG 1 + TIỂU CHẶNG 4B-1 CÁCH 4B+):
    // - `ADX` (2 lớp EMA) giữ vững Trending qua nhịp hồi ngắn (Pullback) cho TrendPullback.
    // - `impulse_power = |DI+ - DI-|` (1 lớp EMA) cắt độ trễ ADX ở nến 1-2 khi phá biên/sập mạnh (-6%/1h).
    // - Chốt đồng thuận kép `ER >= min_er` vẫn bảo vệ 100% cho V-shape rút râu và Chop Zone ở lại RangeBound.
    let trend_power = adx.max(impulse_power);
    if er >= min_er && trend_power >= min_adx {
        MarketRegime::Trending
    } else {
        MarketRegime::RangeBound
    }
}
