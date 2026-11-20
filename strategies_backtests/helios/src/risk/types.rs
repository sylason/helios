use crate::arbiter::SignalType;
use ferro_trade::broker::policies::RiskPolicy;

/// 🛡️ Kết quả thẩm định Stop Loss của Risk Manager (Pure Liquidation & Direction Guard)
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SlValidationResult {
    /// Hợp lệ: Đúng hướng và nằm trong vùng an toàn thanh lý sàn
    Acceptable,
    /// Bị VETO do vi phạm khoảng cách thanh lý sàn (quá sát hoặc vượt qua P_liq)
    LiquidationRiskVeto {
        suggested_dist_pct: f64,
        safe_liq_dist_pct: f64,
        mmr: f64,
    },
    /// Giá hoặc Stop Loss không hợp lệ (NaN hoặc <= 0)
    InvalidPrice,
    /// 🛑 Stop Loss bị ngược chiều vị thế (Long có SL >= Price, hoặc Short có SL <= Price)
    InvertedPrice,
}

/// 📦 Kế hoạch vào lệnh hoàn chỉnh đã qua thẩm định Thanh lý & Định cỡ `$Risk Parity`
#[derive(Debug, Clone)]
pub struct EntryPlan {
    pub signal: SignalType,
    pub is_long: bool,
    pub entry_price: f64,
    pub initial_sl: f64,
    pub size_fraction: f64,
    pub leverage: f64,
    pub was_sl_clamped_to_liq: bool,
    pub policy: RiskPolicy,
    pub tag: Option<String>,
}
