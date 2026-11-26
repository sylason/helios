use crate::config::RiskBaseParams;
use crate::risk::types::SlValidationResult;

/// 💰 Tính tổng ma sát giao dịch 2 chiều hiệu dụng (% giá):
///   effective_friction = 2 * taker_fee_rate + max(slippage_allowance_pct, live_spread_pct)
#[inline]
pub fn effective_friction(risk_base: &RiskBaseParams) -> f64 {
    let fee = if risk_base.taker_fee_rate.is_finite() && risk_base.taker_fee_rate >= 0.0 {
        risk_base.taker_fee_rate
    } else {
        0.0004
    };
    let slippage = if risk_base.slippage_allowance_pct.is_finite() && risk_base.slippage_allowance_pct >= 0.0 {
        risk_base.slippage_allowance_pct
    } else {
        0.0002
    };
    let spread = if risk_base.live_spread_pct.is_finite() && risk_base.live_spread_pct >= 0.0 {
        risk_base.live_spread_pct
    } else {
        0.0
    };
    (2.0 * fee + slippage.max(spread)).max(0.0)
}

/// 🛡️ Nguồn sự thật duy nhất (Single Source of Truth) cho sàn khoảng cách SL tối thiểu (% giá):
///   min_sl_dist_pct = max(effective_friction, exchange_min_sl_pct, 1e-6)
#[inline]
pub fn min_sl_dist_pct(risk_base: &RiskBaseParams) -> f64 {
    let friction = effective_friction(risk_base);
    let exchange_min = if risk_base.exchange_min_sl_pct.is_finite() && risk_base.exchange_min_sl_pct >= 0.0 {
        risk_base.exchange_min_sl_pct
    } else {
        0.0
    };
    friction.max(exchange_min).max(1e-6)
}

/// 🛡️ Xác định tỷ lệ ký quỹ duy trì hiệu dụng (Effective MMR) cho đa thị trường (1x..2000x):
/// - Nếu caller truyền MMR tường minh (> 0.0 và hữu hạn) -> tôn trọng 100%.
/// - Nếu `lev <= 1.0` -> `0.0` (Spot / Cổ phiếu 1x không có thanh lý cưỡng bức).
/// - Nếu `lev > 125.0` -> `0.50 / lev` (Quy chuẩn Stop-Out 50% của Forex/CFD 200x..2000x).
/// - Nếu `1.0 < lev <= 125.0` -> Bảng Tier 1 Binance Futures chuẩn.
pub fn resolve_effective_mmr(configured_mmr: f64, leverage: f64) -> f64 {
    let lev = if !leverage.is_finite() || leverage <= 0.0 { 1.0 } else { leverage };

    if configured_mmr.is_finite() && configured_mmr > 0.0 {
        return configured_mmr;
    }

    if lev <= 1.0 {
        return 0.0;
    }

    if lev > 125.0 {
        return 0.50 / lev;
    }

    if lev > 100.0 {
        0.0040 // BTCUSDT Tier 1: 0.40% MMR tại 125x
    } else if lev > 50.0 {
        0.0050 // ETHUSDT Tier 1: 0.50% MMR tại 100x
    } else if lev > 20.0 {
        0.0065 // Top Altcoins Tier 1: 0.65% MMR tại 50x
    } else {
        0.0100 // Chuẩn an toàn 1.00% cho đòn bẩy <= 20x
    }
}

/// 🛡️ Tính khoảng cách Stop Loss tối đa cho phép (% giá) đảm bảo không chạm giá thanh lý sàn.
/// Hỗ trợ từ Spot 1x (`Some(0.99)`) tới Crypto Futures (`2x..125x`) và Forex (`200x..2000x`).
/// Trả về `None` nếu đòn bẩy không hợp lệ (`<= 0 / NaN`, Fail-Closed [H-V2-05]) hoặc quá cao so với MMR/ma sát
/// khiến `safe_liq_dist <= min_sl_dist_pct`.
pub fn calculate_safe_sl_distance(risk_base: &RiskBaseParams) -> Option<f64> {
    if !risk_base.leverage.is_finite() || risk_base.leverage <= 0.0 {
        return None;
    }
    let lev = risk_base.leverage;

    if lev <= 1.0 {
        return Some(0.99);
    }

    let effective_mmr = resolve_effective_mmr(risk_base.maintenance_margin_rate, lev);
    let friction = effective_friction(risk_base);
    let buf_ratio = if risk_base.liquidation_buffer_ratio.is_finite() && risk_base.liquidation_buffer_ratio > 0.0 {
        risk_base.liquidation_buffer_ratio.min(0.50)
    } else {
        0.15
    };
    let min_pct = min_sl_dist_pct(risk_base);

    let raw_liq_dist = (1.0 / lev) - effective_mmr - friction;
    if !raw_liq_dist.is_finite() || raw_liq_dist <= 0.0 {
        return None;
    }

    let safe_liq_dist = raw_liq_dist * (1.0 - buf_ratio);
    if !safe_liq_dist.is_finite() || safe_liq_dist <= min_pct {
        return None;
    }

    Some(safe_liq_dist.min(0.99))
}

/// Thẩm định Stop Loss đề xuất từ Scanner theo hướng vị thế và khoảng cách thanh lý an toàn.
pub fn validate_structural_sl(
    is_long: bool,
    price: f64,
    sl: f64,
    risk_base: &RiskBaseParams,
) -> SlValidationResult {
    if !price.is_finite() || !sl.is_finite() || price <= 0.0 || sl <= 0.0 {
        return SlValidationResult::InvalidPrice;
    }

    if (is_long && sl >= price) || (!is_long && sl <= price) {
        return SlValidationResult::InvertedPrice;
    }

    let dist_pct = if is_long {
        (price - sl) / price
    } else {
        (sl - price) / price
    };

    if !risk_base.leverage.is_finite() || risk_base.leverage <= 0.0 {
        return SlValidationResult::LiquidationRiskVeto {
            suggested_dist_pct: dist_pct,
            safe_liq_dist_pct: 0.0,
            mmr: 0.0,
        };
    }
    let lev = risk_base.leverage;

    let effective_mmr = resolve_effective_mmr(risk_base.maintenance_margin_rate, lev);
    let Some(safe_liq_dist) = calculate_safe_sl_distance(risk_base) else {
        return SlValidationResult::LiquidationRiskVeto {
            suggested_dist_pct: dist_pct,
            safe_liq_dist_pct: 0.0,
            mmr: effective_mmr,
        };
    };

    if dist_pct > safe_liq_dist {
        return SlValidationResult::LiquidationRiskVeto {
            suggested_dist_pct: dist_pct,
            safe_liq_dist_pct: safe_liq_dist,
            mmr: effective_mmr,
        };
    }

    SlValidationResult::Acceptable
}

/// Kiểm tra xem mức Stop Loss cấu trúc đề xuất có nằm trong giới hạn thanh lý an toàn không.
pub fn is_structural_sl_acceptable(
    is_long: bool,
    price: f64,
    sl: f64,
    risk_base: &RiskBaseParams,
) -> bool {
    validate_structural_sl(is_long, price, sl, risk_base) == SlValidationResult::Acceptable
}
