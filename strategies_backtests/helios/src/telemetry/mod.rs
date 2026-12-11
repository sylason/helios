// strategies_backtests/helios/src/telemetry/mod.rs

//! # 📡 Telemetry & Observability Subsystem
//!
//! Tầng quan sát và kiểm toán toàn diện cho Helios Core V3:
//! - `cards`: Định dạng thẻ kiểm toán quyết định phê duyệt (`format_approved_card`) và thẻ từ chối (`format_veto_card`).
//! - `defense_ledger`: Sổ cái tích lũy và kiểm toán Ma Trận 3 Tầng Phòng Thủ Vốn.
//! - `dna_snapshot`: Giải mã và định dạng tự động toàn bộ gene DNA đang mở (Zero-Maintenance).

pub mod cards;
pub mod defense_ledger;
pub mod dna_snapshot;

pub use cards::DecisionCardFormatter;
pub use defense_ledger::DefenseLedger;
pub use dna_snapshot::{
    format_active_dna_log_lines, resolve_active_dna_fields, ActiveDnaField,
};

use crate::arbiter::eligibility::is_scanner_eligible_for_regime;
use crate::arbiter::ActiveScanners;
use crate::gatekeeper::MarketRegime;
use crate::types::ScannerId;

/// Định dạng giá & khoảng cách thích ứng đa tài sản (Tiểu chặng 4C-3):
/// - `>= 100.0`: 2 chữ số thập phân (BTC `68500.50`, ETH `2005.00`, Gold `2650.45`)
/// - `>= 10.0`: 4 chữ số thập phân (Altcoin tầm trung `15.4230`)
/// - `>= 0.01`: 5 chữ số thập phân (giữ trọn pip/pipette Forex `EUR/USD 1.08425`, DOGE `0.15234`)
/// - `>= 1e-6`: 8 chữ số thập phân (Memecoin sub-cent `PEPE 0.00001045`)
/// - `< 1e-6`: ký hiệu khoa học `3e` (siêu sub-cent `1.230e-10`)
/// - Chống `-0.00` và `NaN/±Inf` (`N/A`).
pub fn format_adaptive_price(v: f64) -> String {
    if !v.is_finite() {
        return "N/A".to_string();
    }
    let abs = v.abs();
    if abs == 0.0 {
        return "0.00".to_string();
    }
    if abs >= 100.0 {
        format!("{:.2}", v)
    } else if abs >= 10.0 {
        format!("{:.4}", v)
    } else if abs >= 0.01 {
        format!("{:.5}", v)
    } else if abs >= 1e-6 {
        format!("{:.8}", v)
    } else {
        format!("{:.3e}", v)
    }
}

/// Tạo danh sách Scanner hợp lệ theo `MarketRegime` bằng cách truy vấn trực tiếp
/// `is_scanner_eligible_for_regime` trên `ScannerId::ALL` (100% DRY, không hardcode ở Telemetry).
#[cfg(test)]
pub(crate) fn format_eligible_scanners(regime: MarketRegime) -> String {
    format_eligible_scanners_masked(regime, ActiveScanners::all())
}

/// Tạo danh sách Scanner hợp lệ theo giao giữa `MarketRegime` và công tắc cô lập `ActiveScanners`.
pub(crate) fn format_eligible_scanners_masked(
    regime: MarketRegime,
    active_scanners: ActiveScanners,
) -> String {
    let mut labels = Vec::with_capacity(ScannerId::ALL.len());
    for id in ScannerId::ALL {
        if active_scanners.allows(id) && is_scanner_eligible_for_regime(id, regime).0 {
            labels.push(id.short_label());
        }
    }
    if labels.is_empty() {
        "[] (All Blocked)".to_string()
    } else {
        format!("[{}]", labels.join(", "))
    }
}
