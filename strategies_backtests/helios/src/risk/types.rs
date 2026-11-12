
/// 🛡️ TRẦN RỦI RO ROE TỐI ĐA TOÀN CỤC BẤT KHẢ XÂM PHẠM (70.0% ROE)
/// Đại diện cho trần an toàn thanh lý sàn sau khi khấu trừ MMR và vùng đệm 15% buffer.
pub const GLOBAL_HARD_MAX_ROE: f64 = 0.70;

/// 🛡️ Kết quả thẩm định Stop Loss của Risk Manager
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SlValidationResult {
    /// Hợp lệ: Thỏa mãn cả trần ROE chiến thuật lẫn vùng an toàn thanh lý sàn
    Acceptable,
    /// Bị VETO do vượt trần ROE chiến thuật (playbook_max_sl_roe hoặc GLOBAL_HARD_MAX_ROE)
    StructuralRiskVeto {
        suggested_roe: f64,
        max_roe: f64,
    },
    /// Bị VETO do vi phạm khoảng cách thanh lý sàn (quá sát hoặc vượt qua P_liq)
    LiquidationRiskVeto {
        suggested_dist_pct: f64,
        safe_liq_dist_pct: f64,
        mmr: f64,
    },
    /// Giá hoặc Stop Loss không hợp lệ (NaN hoặc <= 0)
    InvalidPrice,
    /// 🛑 [TODO-AUDIT-NEW-05]: Stop Loss bị ngược chiều vị thế (Long có SL >= Price, hoặc Short có SL <= Price)
    InvertedPrice,
}
