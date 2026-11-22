// strategies_backtests/helios/src/gatekeeper/floor.rs

use crate::types::GateVetoReason;

/// 2.2: Kiểm tra Chốt Chặn Sàn Kinh Tế Vĩ Mô (Macro Economic Floor — Tiểu chặng 4B-3 Cách M2+)
///
/// - `market_natr_pct` lưu giá trị phần trăm (%) từ `sensors.natr` khung Vĩ mô.
/// - `required_min_natr_pct = effective_friction * min_natr_friction_mult * 100.0` (đã gồm `live_spread_pct`).
/// - Tự phòng vệ `NaN / ±Inf / < 0.0 -> DataAnomaly` kể cả khi gọi trực tiếp bên ngoài `Gatekeeper::evaluate`.
/// - Chặn mở vị thế khi biến động vĩ mô không đủ bù đắp bội số chi phí ma sát 2 chiều hiệu dụng.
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

    if market_natr_pct < required_min_natr_pct {
        return Some(GateVetoReason::MacroFlatline);
    }

    None
}
