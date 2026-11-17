// strategies_backtests/helios/src/gatekeeper/regime.rs

use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::matrix::MarketMatrixV3;
use crate::config::MacroRegimeConfig;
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
            GateVetoReason::FlashCrashFreeze => MarketRegime::TurbulentChaos,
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

    // 🧭 PHÂN LOẠI 2 PHA NỀN ĐỒNG THUẬN KÉP (CHẶNG 1):
    // Chỉ khi CẢ độ mượt định hướng (ER >= min_trending_er) VÀ cường độ xu hướng (ADX >= min_trending_adx)
    // cùng xác nhận mới phân loại là Trending (mở TrendPullback + MomentumIgnition, khóa nhóm Đánh biên/Fakeout).
    // Mọi trạng thái đang nén hoặc chớm chuyển tiếp giữ ở RangeBound để cả Breakout (MomentumIgnition)
    // lẫn Fakeout (RangeOscillator, AbsorptionScout, ClimaxReversal) đều được phép cạnh tranh công bằng.
    if er >= cfg.min_trending_er && adx >= cfg.min_trending_adx {
        MarketRegime::Trending
    } else {
        MarketRegime::RangeBound
    }
}
