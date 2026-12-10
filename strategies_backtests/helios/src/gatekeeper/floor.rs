// strategies_backtests/helios/src/gatekeeper/floor.rs

use ferro_trade::data::Timeframe;
use crate::types::GateVetoReason;

/// Wrapper tương thích mỏng đọc trực tiếp `NATR` (%) đã nằm sẵn trên chuẩn `Timeframe::T15m` Rolling
/// (loại bỏ hoàn toàn phép chia `sqrt(T_macro / 900.0)` của MTF cũ; giữ chữ ký để Wave 1C dọn callers).
#[inline]
pub fn normalize_natr_to_15m(raw_natr_pct: f64, _macro_tf: Timeframe) -> f64 {
    if !raw_natr_pct.is_finite() || raw_natr_pct < 0.0 {
        return f64::NAN;
    }
    raw_natr_pct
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
