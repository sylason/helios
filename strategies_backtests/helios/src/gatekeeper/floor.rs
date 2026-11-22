// strategies_backtests/helios/src/gatekeeper/floor.rs

use crate::types::GateVetoReason;

/// 2.1: Kiểm tra Chốt Chặn Sàn Kinh Tế Vĩ Mô (Macro Economic Floor — Chặng 4A PA 4D+)
///
/// - `market_natr_pct` lưu giá trị phần trăm (%) từ `sensors.natr` khung Vĩ mô (`15m..4h`).
/// - `required_min_natr_pct = effective_friction * 100.0 + min_alpha_pct` (đã gồm `live_spread_pct`).
/// - Chặn mở vị thế khi biến động vĩ mô không đủ bù đắp chi phí ma sát 2 chiều + biên alpha tối thiểu.
#[inline]
pub fn check_economic_floor(
    market_natr_pct: f64,
    required_min_natr_pct: f64,
) -> Option<GateVetoReason> {
    if market_natr_pct < required_min_natr_pct {
        return Some(GateVetoReason::MacroFlatline);
    }

    None
}
