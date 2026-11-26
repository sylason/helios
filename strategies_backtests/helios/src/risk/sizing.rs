use crate::config::RiskBaseParams;
use crate::risk::liquidation::effective_friction;

/// Tính toán Size ký quỹ động theo PA 3-Safe (`[H-V2-11]`):
/// - Đánh trực tiếp theo `% cọc` người dùng chọn (`max_margin_pct`, Fail-Closed `[H-V2-05]` nếu `<= 0 / NaN`).
/// - Hỗ trợ van phanh lỗ tùy chọn `max_margin_loss_ratio` tính theo `%` của chính tiền cọc đã chọn:
///   * `0.0`: TẮT (đánh đúng `equity * max_margin_pct * defense_scale * leverage`).
///   * `0.0 < val < 1.0`: bóp `target_notional` sao cho tổng lỗ tại SL + ma sát không vượt `(equity * max_margin_pct * defense_scale) * val`.
///   * `NaN / < 0.0 / >= 1.0`: Fail-Closed trả về `0.0`.
/// - Không đủ `min_order_usd` -> trả `0.0`.
/// Trả về tỷ lệ ký quỹ nằm trong `(0.0, 0.99]` để `ferro_trade` hiểu là phần trăm equity
/// (khóa cứng `<= 0.99` vì `ferro_trade` dùng khoảng nửa mở `(-1.0..1.0)`).
pub fn calculate_dynamic_size(
    equity: f64,
    entry_price: f64,
    sl_price: f64,
    risk_base: &RiskBaseParams,
) -> f64 {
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
        && risk_base.min_order_usd.is_finite()
        && risk_base.min_order_usd >= 0.0
        && risk_base.max_margin_loss_ratio.is_finite()
        && risk_base.max_margin_loss_ratio >= 0.0
        && risk_base.max_margin_loss_ratio < 1.0)
    {
        return 0.0;
    }

    let leverage = risk_base.leverage;
    let max_margin = risk_base.max_margin_pct.min(0.99);
    let defense_scale = if risk_base.defense_scale.is_finite() && risk_base.defense_scale > 0.0 {
        risk_base.defense_scale.min(1.0)
    } else {
        return 0.0;
    };

    let sl_dist_pct = (entry_price - sl_price).abs() / entry_price;
    if !sl_dist_pct.is_finite() || sl_dist_pct <= 1e-12 {
        return 0.0;
    }

    let allocated_margin = equity * max_margin * defense_scale;
    let mut target_notional = allocated_margin * leverage;

    if risk_base.max_margin_loss_ratio > 0.0 {
        let friction = effective_friction(risk_base);
        let total_risk_dist = sl_dist_pct + friction;
        if !total_risk_dist.is_finite() || total_risk_dist <= 1e-12 {
            return 0.0;
        }
        let max_loss_usd = allocated_margin * risk_base.max_margin_loss_ratio;
        target_notional = target_notional.min(max_loss_usd / total_risk_dist);
    }

    if risk_base.max_effective_leverage.is_finite() && risk_base.max_effective_leverage > 0.0 {
        target_notional = target_notional.min(equity * risk_base.max_effective_leverage);
    }
    if risk_base.max_notional_usd.is_finite() && risk_base.max_notional_usd > 0.0 {
        target_notional = target_notional.min(risk_base.max_notional_usd);
    }

    if !target_notional.is_finite() || target_notional <= 0.0 {
        return 0.0;
    }

    if risk_base.min_order_usd > 0.0 && target_notional < (risk_base.min_order_usd - 1e-4) {
        return 0.0;
    }

    let size_fraction = target_notional / (equity * leverage);
    if size_fraction.is_finite() && size_fraction > 0.0 {
        size_fraction.min(0.99)
    } else {
        0.0
    }
}
