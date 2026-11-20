use crate::config::RiskBaseParams;
use crate::risk::liquidation::effective_friction;

/// Tính toán Size ký quỹ động theo `$Risk Parity` có tính đủ ma sát giao dịch 2 chiều.
/// Đảm bảo nếu chạm SL + phí + trượt giá/spread, tổng thiệt hại không vượt `equity * risk_per_trade_pct * defense_scale`.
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
        && risk_base.risk_per_trade_pct.is_finite()
        && risk_base.risk_per_trade_pct > 0.0
        && risk_base.min_order_usd.is_finite()
        && risk_base.min_order_usd >= 0.0)
    {
        return 0.0;
    }

    let leverage = risk_base.leverage;
    let max_margin = if risk_base.max_margin_pct.is_finite() && risk_base.max_margin_pct > 0.0 {
        risk_base.max_margin_pct.min(0.99)
    } else {
        0.10
    };
    let defense_scale = if risk_base.defense_scale.is_finite() && risk_base.defense_scale > 0.0 {
        risk_base.defense_scale.min(1.0)
    } else {
        return 0.0;
    };

    let sl_dist_pct = (entry_price - sl_price).abs() / entry_price;
    if !sl_dist_pct.is_finite() || sl_dist_pct <= 1e-12 {
        return 0.0;
    }

    let friction = effective_friction(risk_base);
    let total_risk_dist = sl_dist_pct + friction;
    let risk_usd = equity * risk_base.risk_per_trade_pct * defense_scale;

    let mut target_notional = (risk_usd / total_risk_dist).min(equity * max_margin * leverage);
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
