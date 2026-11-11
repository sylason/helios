// strategies_backtests/helios/src/gatekeeper/regime.rs

use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::strategy::core_v3::config::MacroRegimeConfig;
use crate::types::{GateVetoReason, MarketRegime};

/// Phân loại chế độ thị trường vĩ mô khách quan dựa trên KER, ADX và Squeeze Intensity.
pub fn classify_macro_regime(
    tick: &TickContext,
    sensors: &HeliosSensors,
    matrix: &MarketMatrixV3,
    cfg: &MacroRegimeConfig,
    veto_reason: Option<GateVetoReason>,
) -> MarketRegime {
    if let Some(reason) = veto_reason {
        return match reason {
            GateVetoReason::FlashCrashFreeze | GateVetoReason::DissipationShock => MarketRegime::TurbulentChaos,
            GateVetoReason::MacroFlatline | GateVetoReason::MicroFlatline => MarketRegime::VolatilityFlatline,
            GateVetoReason::ChaosWhipsaw => MarketRegime::TurbulentChaos,
            GateVetoReason::DataAnomaly => MarketRegime::DataAnomaly,
        };
    }

    let i = tick.i;
    let opt_er = sensors.efficiency_ratio.get(i).copied();
    let opt_adx = sensors.adx.get(i).copied();
    let opt_sq = matrix.squeeze_intensity.get(i).copied();

    // 🛑 PHÁT HIỆN DỊ TẬT SỐ HỌC: Nếu có mảng cảm biến mà giá trị là NaN -> DataAnomaly
    if opt_er.map(|v| v.is_nan()).unwrap_or(false)
        || opt_adx.map(|v| v.is_nan()).unwrap_or(false)
        || opt_sq.map(|v| v.is_nan()).unwrap_or(false)
    {
        return MarketRegime::DataAnomaly;
    }

    let er = opt_er.unwrap_or(0.0);
    let adx = opt_adx.unwrap_or(0.0);
    let squeeze = opt_sq.unwrap_or(0.5);

    // 🧭 ĐỒNG THUẬN KÉP XU HƯỚNG & NÉN CHẶT BIÊN ĐỘ (TODO-AUDIT-NEW-07):
    // Khi thị trường chưa bị nén (squeeze < threshold): Chỉ cần 1 trong 2 chỉ số ER hoặc ADX đạt chuẩn.
    // Khi thị trường nén chặt (squeeze >= threshold): Đòi hỏi ĐỒNG THUẬN KÉP cả ER và ADX để phân biệt
    // mô hình Cờ Tiếp Diễn dốc mạnh (Continuation Flag) với Cối xay thịt vô hướng (Chop Zone).
    let is_mature_trend = if squeeze < cfg.range_squeeze_threshold {
        er >= cfg.min_trending_er || adx >= cfg.min_trending_adx
    } else {
        er >= cfg.min_trending_er && adx >= cfg.min_trending_adx
    };

    if is_mature_trend {
        MarketRegime::Trending
    } else if squeeze <= cfg.breakout_squeeze_threshold && adx >= cfg.min_breakout_adx {
        MarketRegime::Breakout
    } else {
        MarketRegime::RangeBound
    }
}
