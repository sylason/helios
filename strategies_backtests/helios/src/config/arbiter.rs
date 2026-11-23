use serde::Deserialize;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};

/// ============================================================================
/// PHẦN 3: BỘ TRỌNG TÀI & ĐẤU GIÁ TÍN HIỆU (ARBITER CONFIDENCE AUCTION CONFIG)
/// ============================================================================
/// Đã dọn sạch 8 trường legacy/trùng lặp (Tiểu chặng 4C-1 — Phương án A2+):
/// - Ngưỡng tự tin được quản lý trực giao 100% bởi 5 gen `min_activation_score` tại 5 Scanner.
/// - Giữ đúng 5 trường sống: 2 gen DNA Gatekeeper + 3 bất biến an toàn/kinh tế.
/// - Không gắn `deny_unknown_fields` để JSON champion cũ vẫn deserialize sạch 100%.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct ArbiterConfig {
    /// 🌪️ NGƯỠNG CẮT CẦU DAO BÃO HỖN LOẠN (Tiểu chặng 5B-Final: 0.30 -> 0.95, Step 0.05 -> 14 nấc)
    /// Khớp 1:1 phân phối thực nghiệm `NATR(5)/SMA50(NATR(5))` + `ER(5)` (`P75=0.078`, `P90=0.236`, `Max=0.848`).
    /// Tại đáy 0.30: `t_exit = 0.20 > 2.5x P75` (0 kẹt hysteresis) và không bóp nghẹt Trailing Stop trên sóng lớn.
    #[dna(min = 0.30, max = 0.95, step = 0.05)]
    #[serde(default = "default_chaos_veto_threshold")]
    pub chaos_veto_threshold: f64,

    /// 📉 BỘI SỐ SÀN KINH TẾ VĨ MÔ TRÊN CHI PHÍ MA SÁT HIỆU DỤNG (Tiểu chặng 4B-3 — Cách M2+)
    /// Required_Min_NATR = effective_friction * min_natr_friction_mult * 100.0
    /// Phi thứ nguyên 100%, tự co giãn theo phí từng sàn (Forex 0.015%..0.15%, Stock 0.02%..0.20%,
    /// Crypto BTC/ETH 0.10%..1.00%, Memecoin 0.15%..1.50%), luôn bảo toàn sàn tối thiểu >= 1.0x chi phí sàn.
    /// Cố tình không gắn serde(alias = "min_natr_threshold") để tránh map sai thứ nguyên % cũ sang bội số.
    #[dna(min = 1.00, max = 10.00, step = 0.25)]
    #[serde(default = "default_min_natr_friction_mult")]
    pub min_natr_friction_mult: f64,

    /// 🛡️ BIÊN ĐỘ HỒI PHỤC AN TOÀN HYSTERESIS (Bất biến mặc định 0.10)
    #[serde(default = "default_chaos_hysteresis_delta")]
    pub chaos_hysteresis_delta: f64,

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
            chaos_veto_threshold: default_chaos_veto_threshold(),
            min_natr_friction_mult: default_min_natr_friction_mult(),
            chaos_hysteresis_delta: default_chaos_hysteresis_delta(),
            conflict_confidence_margin: default_conflict_confidence_margin(),
            min_ev_hurdle_ratio: default_min_ev_hurdle_ratio(),
        }
    }
}

fn default_chaos_veto_threshold() -> f64 { 0.65 }
fn default_min_natr_friction_mult() -> f64 { 2.25 }
fn default_chaos_hysteresis_delta() -> f64 { 0.10 }
fn default_conflict_confidence_margin() -> f64 { 0.15 }
fn default_min_ev_hurdle_ratio() -> f64 { 2.50 }
