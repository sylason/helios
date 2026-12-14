use crate::config::RiskBaseParams;
use crate::risk::liquidation::effective_friction;
use crate::risk::types::{EntryRejectReason, SizingResult};

/// 📐 Định cỡ vị thế chuẩn Equity Risk-Parity (một nguồn sự thật duy nhất):
/// 1. Kiểm soát rủi ro ví bằng `risk_per_trade_pct`:
///    `total_risk_dist = sl_dist_pct.max(1.5 * atr_dist_pct) + friction` (`RP_max(1R, 1.5*ATR)`),
///    chống nổ size ảo ở các lệnh có SL hẹp hơn biến động ATR chuẩn; Fail-Closed `[H-V2-05]` khi ngoài `(0.0, 1.0)`.
/// 2. Kẹp cầu chì ký quỹ `max_margin_pct` (`equity * max_margin_pct * leverage`) và các trần sàn
///    (`max_effective_leverage`, `max_notional_usd`).
/// 3. Không bao giờ tự đẩy size lên `min_order_usd`: nếu `target_notional < min_order_usd - 1e-4`,
///    trả về `SizingResult::Rejected(EntryRejectReason::BelowMinNotional { .. })`.
/// 4. Trả về `size_fraction` nằm trong `(0.0, 0.99]` để `ferro_trade` hiểu là tỷ lệ ký quỹ trên equity.
pub fn calculate_position_size_with_atr(
    equity: f64,
    entry_price: f64,
    sl_price: f64,
    atr_ref: Option<f64>,
    risk_base: &RiskBaseParams,
) -> SizingResult {
    if !(equity.is_finite()
        && equity > 0.0
        && entry_price.is_finite()
        && entry_price > 0.0
        && sl_price.is_finite()
        && sl_price > 0.0
        && risk_base.leverage.is_finite()
        && risk_base.leverage >= 1.0
        && risk_base.max_margin_pct.is_finite()
        && risk_base.max_margin_pct > 0.0
        && risk_base.max_margin_pct < 1.0
        && risk_base.risk_per_trade_pct.is_finite()
        && risk_base.risk_per_trade_pct > 0.0
        && risk_base.risk_per_trade_pct < 1.0
        && risk_base.min_order_usd.is_finite()
        && risk_base.min_order_usd >= 0.0)
    {
        return SizingResult::Rejected(EntryRejectReason::InvalidInputs);
    }

    let sl_dist_pct = (entry_price - sl_price).abs() / entry_price;
    if !sl_dist_pct.is_finite() || sl_dist_pct <= 1e-12 {
        return SizingResult::Rejected(EntryRejectReason::InvalidInputs);
    }

    let atr_dist_pct = match atr_ref {
        Some(atr) if atr.is_finite() && atr > 0.0 => atr / entry_price,
        _ => 0.0,
    };
    let effective_risk_dist = sl_dist_pct.max(1.5 * atr_dist_pct);

    let friction = effective_friction(risk_base);
    let total_risk_dist = effective_risk_dist + friction;
    if !total_risk_dist.is_finite() || total_risk_dist <= 1e-12 {
        return SizingResult::Rejected(EntryRejectReason::InvalidInputs);
    }

    let leverage = risk_base.leverage;
    let max_margin = risk_base.max_margin_pct.min(0.99);

    let risk_budget_usd = equity * risk_base.risk_per_trade_pct;
    let risk_based_notional = risk_budget_usd / total_risk_dist;
    let max_margin_notional = equity * max_margin * leverage;

    let was_capped_by_margin = risk_based_notional > max_margin_notional;
    let mut target_notional = risk_based_notional.min(max_margin_notional);

    if risk_base.max_effective_leverage.is_finite() && risk_base.max_effective_leverage > 0.0 {
        target_notional = target_notional.min(equity * risk_base.max_effective_leverage);
    }
    if risk_base.max_notional_usd.is_finite() && risk_base.max_notional_usd > 0.0 {
        target_notional = target_notional.min(risk_base.max_notional_usd);
    }

    if !target_notional.is_finite() || target_notional <= 0.0 {
        return SizingResult::Rejected(EntryRejectReason::InvalidInputs);
    }

    if risk_base.min_order_usd > 0.0 && target_notional < (risk_base.min_order_usd - 1e-4) {
        return SizingResult::Rejected(EntryRejectReason::BelowMinNotional {
            target_notional,
            min_order_usd: risk_base.min_order_usd,
        });
    }

    let size_fraction = target_notional / (equity * leverage);
    if size_fraction.is_finite() && size_fraction > 0.0 {
        SizingResult::Sized {
            size_fraction: size_fraction.min(0.99),
            target_notional,
            was_capped_by_margin,
        }
    } else {
        SizingResult::Rejected(EntryRejectReason::InvalidInputs)
    }
}

/// Wrapper tương thích ngược không truyền `atr_ref` (sử dụng thuần `sl_dist_pct + friction`).
#[inline]
pub fn calculate_position_size(
    equity: f64,
    entry_price: f64,
    sl_price: f64,
    risk_base: &RiskBaseParams,
) -> SizingResult {
    calculate_position_size_with_atr(equity, entry_price, sl_price, None, risk_base)
}

/// Wrapper tiện ích trả về `size_fraction` (`0.0` nếu bị từ chối).
#[inline]
pub fn calculate_dynamic_size(
    equity: f64,
    entry_price: f64,
    sl_price: f64,
    risk_base: &RiskBaseParams,
) -> f64 {
    match calculate_position_size(equity, entry_price, sl_price, risk_base) {
        SizingResult::Sized { size_fraction, .. } => size_fraction,
        SizingResult::Rejected(_) => 0.0,
    }
}
