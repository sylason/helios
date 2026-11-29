// strategies_backtests/helios/src/gatekeeper/floor.rs

use ferro_trade::data::Timeframe;
use crate::types::GateVetoReason;

/// Quy đổi NATR (%) từ `macro_timeframe` (`15m, 30m, 1h, 2h, 4h`) về cùng 1 khung tham chiếu chuẩn `15m`
/// theo căn bậc hai thời gian: `natr_15m = raw_natr / sqrt(T_macro_secs / 900.0)` ([H-V3-03]).
/// Bảo đảm sàn kinh tế `MacroFlatline` giữ đúng 1 thang đo công bằng bất kể GA chọn `15m` hay `4h`.
#[inline]
pub fn normalize_natr_to_15m(raw_natr_pct: f64, macro_tf: Timeframe) -> f64 {
    if !raw_natr_pct.is_finite() || raw_natr_pct < 0.0 {
        return f64::NAN;
    }
    const REF_15M_SECS: f64 = 15.0 * 60.0;
    let macro_secs = macro_tf.to_seconds().max(1) as f64;
    let scale = (macro_secs / REF_15M_SECS).max(1e-6).sqrt();
    raw_natr_pct / scale
}

/// 2.2: Kiểm tra Chốt Chặn Sàn Kinh Tế Vĩ Mô (Macro Economic Floor — H-V3-03 & H-V3-10)
///
/// - `market_natr_pct` là giá trị NATR (%) đã quy đổi về chuẩn `15m`.
/// - `required_min_natr_pct = effective_friction * min_natr_friction_mult * 100.0` (đã gồm `live_spread_pct`).
/// - Tự phòng vệ `NaN / ±Inf / < 0.0 -> DataAnomaly` kể cả khi gọi trực tiếp bên ngoài `Gatekeeper::evaluate`.
/// - Vá lỗ hổng `fee == 0`: nếu `market_natr_pct <= 0.0` (thị trường chết phẳng hoàn toàn) LUÔN trả `MacroFlatline`
///   kể cả khi `required_min_natr_pct == 0.0`.
#[inline]
pub fn check_economic_floor(
    market_natr_pct: f64,
    required_min_natr_pct: f64,
) -> Option<GateVetoReason> {
    if !market_natr_pct.is_finite()
        || market_natr_pct < 0.0
        || !required_min_natr_pct.is_finite()
        || required_min_natr_pct < 0.0
    {
        return Some(GateVetoReason::DataAnomaly);
    }

    if market_natr_pct <= 0.0 || market_natr_pct < required_min_natr_pct {
        return Some(GateVetoReason::MacroFlatline);
    }

    None
}
