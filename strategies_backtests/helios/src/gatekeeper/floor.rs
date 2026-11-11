// strategies_backtests/helios/src/gatekeeper/floor.rs

use crate::types::GateVetoReason;

/// 2.1 & 2.2: Kiểm tra Chốt Chặn Sàn Kinh Tế Vĩ Mô & Sàn Thanh Khoản Vi Mô
/// 
/// - sensors.natr lưu giá trị phần trăm (%) từ khung MTF chiến thuật (vd: 0.45 tức 0.45%)
/// - Nến vi mô không được phép là nến que tăm có biên độ nhỏ hơn phí vào lệnh Taker (0.04%)
pub fn check_economic_floors(
    market_natr_pct: f64,
    micro_natr_pct: f64,
    required_min_natr_pct: f64,
    micro_fee_floor_pct: f64,
) -> Option<GateVetoReason> {
    // 2.1. Chốt chặn Sàn Kinh Tế Vĩ Mô (Macro Economic Floor)
    if market_natr_pct < required_min_natr_pct {
        return Some(GateVetoReason::MacroFlatline);
    }

    // 2.2. Chốt chặn Sàn Thanh Khoản Khớp Lệnh Vi Mô (Micro Execution Liquidity Floor)
    if micro_natr_pct < micro_fee_floor_pct {
        return Some(GateVetoReason::MicroFlatline);
    }

    None
}
