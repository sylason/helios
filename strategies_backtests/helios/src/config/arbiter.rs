use serde::Deserialize;
use ferro_trade::optimizer::{DnaMappable, DnaMappableMacro};

/// ============================================================================
/// PHẦN 3: BỘ TRỌNG TÀI & ĐẤU GIÁ TÍN HIỆU (ARBITER CONFIDENCE AUCTION CONFIG)
/// ============================================================================
/// Đã được De-overengineer sang mô hình chấm điểm tuyến tính O(1).
/// Loại bỏ 5 gen ma và 7 Multipliers phi tuyến.
#[derive(Debug, Clone, Deserialize, DnaMappableMacro)]
pub struct ArbiterConfig {
    /// 🎯 NGƯỠNG PHÊ DUYỆT TỰ TIN TUYẾN TÍNH DUY NHẤT (0.05 -> 0.50, Step 0.01 -> 46 nấc)
    #[dna(min = 0.05, max = 0.50, step = 0.01)]
    #[serde(default = "default_min_confidence_threshold")]
    pub min_confidence_threshold: f64,

    /// 🌪️ NGƯỠNG CẮT CẦU DAO BÃO HỖN LOẠN (0.50 -> 0.85, Step 0.05 -> 8 nấc)
    #[dna(min = 0.50, max = 0.85, step = 0.05)]
    #[serde(default = "default_chaos_veto_threshold")]
    pub chaos_veto_threshold: f64,

    /// 📉 BIÊN LỢI NHUẬN RÒNG VI MÔ TỐI THIỂU (DNA Net Alpha) VƯỢT TRÊN SÀN CHI PHÍ SINH TỒN (0.0002 -> 0.0030, Step 0.0001 -> 28 nấc)
    /// Effective_Min_NATR = 2 * taker_fee_rate + slippage_allowance_pct + min_natr_threshold
    /// 🛡️ Kẹp trần an toàn chống bẫy GA Overfitting (lạm dụng Gatekeeper làm phanh lách luật khóa 74%-96% thời gian).
    /// Dải [0.0002, 0.0030] (tương đương Alpha 0.02% -> 0.30%) phủ trọn phổ biến động:
    /// - Forex: ~0.02% - 0.03%
    /// - BTC: ~0.05% - 0.20%
    /// - ETH: ~0.10% - 0.30%
    /// - Altcoins/Memecoin: ~0.20% - 0.30% (Sàn chi phí thực tế roundtrip_fee_pct luôn bảo vệ độc lập).
    #[dna(min = 0.0002, max = 0.0030, step = 0.0001)]
    #[serde(default = "default_min_natr_threshold")]
    pub min_natr_threshold: f64,

    /// 🛡️ BIÊN ĐỘ HỒI PHỤC AN TOÀN HYSTERESIS (Mặc định 0.10)
    #[serde(default = "default_chaos_hysteresis_delta")]
    pub chaos_hysteresis_delta: f64,

    /// 🌪️ TRẦN PHẠT BÃO HỖN LOẠN CŨ (ĐÃ BỎ GEN DNA ĐỂ DE-OVERENGINEER SANG HARD GATE)
    #[serde(default = "default_max_chaos_penalty")]
    pub max_chaos_penalty: f64,

    /// ⚖️ BIÊN ĐỘ PHÂN XỬ XUNG ĐỘT LONG VS SHORT (Mặc định 0.15)
    #[serde(default = "default_conflict_confidence_margin")]
    pub conflict_confidence_margin: f64,

    /// 💰 HỆ SỐ NGƯỠNG LỢI NHUẬN KỲ VỌNG TRÊN CHI PHÍ MA SÁT SÀN (TODO-AUDIT-NEW-30 / TODO-ARB-05)
    /// Yêu cầu biên độ lợi nhuận tối thiểu phải gấp min_ev_hurdle_ratio lần chi phí ma sát 2 chiều (2 * fee + slippage).
    /// Mặc định 2.50 (tương đương 0.25% biên độ giá cơ sở hay 5.0% ROE ở 20x đòn bẩy khi fee = 0.04%, slippage = 0.02%).
    #[serde(default = "default_min_ev_hurdle_ratio")]
    pub min_ev_hurdle_ratio: f64,

    // =========================================================================
    // 🧹 CÁC TRƯỜNG CŨ ĐÃ BỎ GEN DNA (COMMENT OUT #[dna(...)]) ĐỂ DE-OVERENGINEER
    // Tạm thời giữ lại để tương thích mã nguồn cho đến khi Bước 4 (Arbiter) hoàn tất.
    // =========================================================================
    #[serde(default = "default_min_multiplier_veto")]
    pub min_multiplier_veto: f64,
    
    #[serde(default = "default_scanner_weight")]
    pub scanner_weight: f64,

    #[serde(default = "default_min_confidence_trending")]
    pub min_confidence_trending: f64,
    
    #[serde(default = "default_min_confidence_ranging")]
    pub min_confidence_ranging: f64,
    
    #[serde(default = "default_min_confidence_compression")]
    pub min_confidence_compression: f64,

    #[serde(default = "default_min_confidence_chaos", alias = "min_confidence_volatile")]
    pub min_confidence_chaos: f64,
}

impl Default for ArbiterConfig {
    fn default() -> Self {
        Self {
            min_confidence_threshold: default_min_confidence_threshold(),
            chaos_veto_threshold: default_chaos_veto_threshold(),
            min_natr_threshold: default_min_natr_threshold(),
            chaos_hysteresis_delta: default_chaos_hysteresis_delta(),
            max_chaos_penalty: default_max_chaos_penalty(),
            conflict_confidence_margin: default_conflict_confidence_margin(),
            min_ev_hurdle_ratio: default_min_ev_hurdle_ratio(),
            min_multiplier_veto: default_min_multiplier_veto(),
            scanner_weight: default_scanner_weight(),
            min_confidence_trending: default_min_confidence_trending(),
            min_confidence_ranging: default_min_confidence_ranging(),
            min_confidence_compression: default_min_confidence_compression(),
            min_confidence_chaos: default_min_confidence_chaos(),
        }
    }
}

fn default_min_confidence_threshold() -> f64 { 0.20 }
fn default_chaos_veto_threshold() -> f64 { 0.65 }
fn default_min_natr_threshold() -> f64 { 0.0012 }
fn default_chaos_hysteresis_delta() -> f64 { 0.10 }
fn default_max_chaos_penalty() -> f64 { 0.50 }
fn default_conflict_confidence_margin() -> f64 { 0.15 }
fn default_min_ev_hurdle_ratio() -> f64 { 2.50 }
fn default_min_multiplier_veto() -> f64 { 0.01 }
fn default_scanner_weight() -> f64 { 0.50 }
fn default_min_confidence_trending() -> f64 { 0.25 }
fn default_min_confidence_ranging() -> f64 { 0.25 }
fn default_min_confidence_compression() -> f64 { 0.20 }
fn default_min_confidence_chaos() -> f64 { 0.35 }
