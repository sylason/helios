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

/// 🛡️ Kết quả giải quyết Initial Stop Loss chuẩn hóa từ `InitialSlResolver` (`risk/initial_sl.rs`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedSl {
    pub sl_price: f64,
    pub sl_dist_pct: f64,
    pub floor_dist_pct: f64,
    pub ceiling_dist_pct: f64,
    pub was_widened_to_floor: bool,
}

/// 🛑 Lý do VETO khi `InitialSlResolver` từ chối cấu trúc SL (không cắt cụt SL vượt trần).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InitialSlVetoReason {
    /// Giá, `atr_sl` hoặc `sl_anchor` không hợp lệ / nằm sai phía vị thế (`Long: anchor > entry_price`, `Short: anchor < entry_price`).
    InvalidPriceOrAnchor,
    /// Sàn bảo vệ `SL_Floor` vượt quá trần `SL_Ceiling` (`SL_Floor > SL_Ceiling`).
    StormFloorExceedsCeiling {
        floor_dist_pct: f64,
        ceiling_dist_pct: f64,
    },
    /// Khoảng cách SL thô vượt trần `SL_Ceiling` (`sl_ceiling_atr_mult * atr_pct` hoặc `max_sl_price_pct`).
    ChasingExceedsCeiling {
        raw_dist_pct: f64,
        ceiling_dist_pct: f64,
    },
    /// Khoảng cách SL thô vượt quá khoảng cách thanh lý an toàn `safe_liq_dist` của sàn.
    LiquidationRisk {
        raw_dist_pct: f64,
        safe_liq_dist_pct: f64,
        mmr: f64,
    },
}

/// 🛑 Lý do từ chối khi định cỡ vị thế (`sizing.rs`) hoặc chuẩn bị kế hoạch vào lệnh (`entry.rs`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EntryRejectReason {
    /// Tổng giá trị lệnh (`target_notional`) sau định cỡ theo `risk_per_trade_pct` và cầu chì `max_margin_pct`
    /// nhỏ hơn ngưỡng tối thiểu sàn `min_order_usd`.
    BelowMinNotional {
        target_notional: f64,
        min_order_usd: f64,
    },
    /// Đầu vào không hợp lệ hoặc Fail-Closed (`equity`, `entry_price`, `sl_price`, `leverage`,
    /// `risk_per_trade_pct` ngoài `(0, 1)`, `max_margin_pct` ngoài `(0, 1)`, hoặc thiếu `final_signal`/`final_sl`).
    InvalidInputs,
}

/// 📐 Kết quả định cỡ vị thế thuần từ `sizing.rs` (Equity Risk-Parity + cầu chì `max_margin_pct`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SizingResult {
    Sized {
        size_fraction: f64,
        target_notional: f64,
        was_capped_by_margin: bool,
    },
    Rejected(EntryRejectReason),
}

/// 📦 Kế hoạch vào lệnh hoàn chỉnh đã qua `InitialSlResolver` & Định cỡ `Equity Risk-Parity`.
#[derive(Debug, Clone)]
pub struct EntryPlan {
    pub signal: SignalType,
    pub is_long: bool,
    pub entry_price: f64,
    pub initial_sl: f64,
    pub size_fraction: f64,
    pub leverage: f64,
    /// `true` khi `InitialSlResolver` nới SL quá hẹp ra sàn bảo vệ `SL_Floor` (không còn cơ chế kẹp cắt cụt SL vượt trần).
    pub was_sl_widened_to_floor: bool,
    pub policy: RiskPolicy,
    pub tag: Option<String>,
}

/// 📦 Kết quả chuẩn bị kế hoạch vào lệnh từ `entry.rs` (`Approved` hoặc `Rejected` có lý do rõ ràng cho `DefenseLedger`).
#[derive(Debug, Clone)]
pub enum EntryPreparationResult {
    Approved(EntryPlan),
    Rejected(EntryRejectReason),
}
