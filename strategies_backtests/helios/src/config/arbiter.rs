use serde::Deserialize;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};

/// ============================================================================
/// PHẦN 3: BỘ TRỌNG TÀI & ĐẤU GIÁ TÍN HIỆU (ARBITER CONFIDENCE AUCTION CONFIG)
/// ============================================================================
/// [H-V3-23]: Đã dời 3 trường Gatekeeper (`chaos_veto_threshold`, `min_natr_friction_mult`,
/// `chaos_hysteresis_delta`) về đúng `MacroRegimeConfig` (`GatekeeperConfig`).
/// `ArbiterConfig` giờ chỉ sở hữu đúng 2 bất biến kinh tế/đấu thầu của Arbiter (`DNA_WIDTH = 0`).
/// Không gắn `deny_unknown_fields` để JSON champion cũ vẫn deserialize sạch 100%.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct ArbiterConfig {
    /// ⚖️ BIÊN ĐỘ PHÂN XỬ XUNG ĐỘT LONG VS SHORT (Bất biến mặc định 0.15)
    #[serde(default = "default_conflict_confidence_margin")]
    pub conflict_confidence_margin: f64,

    /// 💰 HỆ SỐ NGƯỠNG LỢI NHUẬN KỲ VỌNG TRÊN CHI PHÍ MA SÁT SÀN (TODO-AUDIT-NEW-30 / TODO-ARB-05)
    /// Yêu cầu biên độ lợi nhuận tối thiểu phải gấp min_ev_hurdle_ratio lần chi phí ma sát 2 chiều hiệu dụng.
    /// Bất biến kinh tế mặc định 2.50 (tương đương 0.25% biên độ giá khi effective_friction = 0.10%).
    #[serde(default = "default_min_ev_hurdle_ratio")]
    pub min_ev_hurdle_ratio: f64,
}

impl Default for ArbiterConfig {
    fn default() -> Self {
        Self {
            conflict_confidence_margin: default_conflict_confidence_margin(),
            min_ev_hurdle_ratio: default_min_ev_hurdle_ratio(),
        }
    }
}

fn default_conflict_confidence_margin() -> f64 { 0.15 }
fn default_min_ev_hurdle_ratio() -> f64 { 2.50 }
