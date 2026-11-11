use crate::risk::types::{GLOBAL_HARD_MAX_ROE, SlValidationResult};

/// 🛡️ [TODO-AUDIT-NEW-32]: Xác định tỷ lệ ký quỹ duy trì hiệu dụng (Effective MMR)
/// dựa trên mức MMR cấu hình và đòn bẩy thực tế của vị thế theo quy chuẩn Binance Futures Tier 1.
pub fn resolve_effective_mmr(configured_mmr: f64, leverage: f64) -> f64 {
    let lev = if leverage <= 0.0 || leverage.is_nan() { 1.0 } else { leverage };

    // 1. Trường hợp caller không truyền MMR (<= 0.0 hoặc NaN):
    // Tự động suy luận MMR sàn Binance chuẩn theo Tier 1 của mức đòn bẩy đó:
    if configured_mmr <= 0.0 || configured_mmr.is_nan() {
        return if lev > 100.0 {
            0.0040 // BTCUSDT Tier 1: 0.40% MMR tại 125x
        } else if lev > 50.0 {
            0.0050 // ETHUSDT Tier 1: 0.50% MMR tại 100x
        } else if lev > 20.0 {
            0.0065 // Top Altcoins Tier 1: 0.65% MMR tại 50x
        } else {
            0.0100 // Chuẩn an toàn 1.00% cho đòn bẩy <= 20x
        };
    }

    // 2. Tôn trọng 100% giá trị cấu hình tường minh của sàn/người dùng truyền vào
    configured_mmr
}

/// 🛡️ Tính toán khoảng cách Stop Loss tối đa cho phép (% giá) đảm bảo đồng thời 2 lớp phòng vệ:
/// 1. Trần ROE chiến thuật (playbook_max_sl_roe.min(GLOBAL_HARD_MAX_ROE)).
/// 2. Chốt chặn khoảng cách thanh lý sàn Binance (Isolated Margin MMR & Fee Guard).
///
/// Trả về Some(effective_cap_pct) nếu thỏa mãn vùng an toàn,
/// hoặc None nếu đòn bẩy quá cao dẫn đến khoảng cách thanh lý âm hoặc hẹp hơn min_initial_sl_pct.
pub fn calculate_safe_sl_distance(
    leverage: f64,
    max_roe_cap: f64,
    mmr: f64,
    taker_fee_rate: f64,
    buffer_ratio: f64,
    min_initial_sl_pct: f64,
) -> Option<f64> {
    let lev = if leverage <= 0.0 { 1.0 } else { leverage };
    let roe_cap = if max_roe_cap <= 0.0 {
        GLOBAL_HARD_MAX_ROE
    } else {
        max_roe_cap.min(GLOBAL_HARD_MAX_ROE)
    };
    let cap_price_pct = roe_cap / lev;

    let effective_mmr = resolve_effective_mmr(mmr, lev);
    let fee = if taker_fee_rate < 0.0 { 0.0004 } else { taker_fee_rate };
    let buf_ratio = if buffer_ratio <= 0.0 { 0.15 } else { buffer_ratio.min(0.50) };
    let min_pct = if min_initial_sl_pct <= 0.0 { 0.0015 } else { min_initial_sl_pct };

    // Khoảng cách thanh lý thô sau khi khấu trừ 2 chiều phí Taker
    let raw_liq_dist = (1.0 / lev) - effective_mmr - (2.0 * fee);
    if raw_liq_dist <= 0.0 {
        // Đòn bẩy quá cao so với MMR: Vừa mở lệnh là chạm hoặc vượt giá thanh lý ngay!
        return None;
    }

    // Khoảng cách an toàn sau khi giữ lại vùng đệm sinh tử buffer_ratio (15%)
    let safe_liq_dist = raw_liq_dist * (1.0 - buf_ratio);
    if safe_liq_dist < min_pct {
        // Không gian thanh lý còn lại quá hẹp, không đủ chỗ cho mức SL tối thiểu chống spread
        return None;
    }

    // Trần hiệu dụng là giá trị nhỏ nhất giữa Trần ROE và Vùng an toàn thanh lý
    let effective_cap = cap_price_pct.min(safe_liq_dist);
    if effective_cap < min_pct {
        return None;
    }

    Some(effective_cap)
}

/// Thẩm định Stop Loss đề xuất từ Scanner với nhận thức đầy đủ về MMR và Giá Thanh Lý.
pub fn validate_structural_sl(
    is_long: bool,
    price: f64,
    sl: f64,
    max_roe_cap: f64,
    leverage: f64,
    mmr: f64,
    taker_fee_rate: f64,
    buffer_ratio: f64,
    min_initial_sl_pct: f64,
) -> SlValidationResult {
    if price <= 0.0 || sl <= 0.0 || price.is_nan() || sl.is_nan() {
        return SlValidationResult::InvalidPrice;
    }

    // 🛡️ [TODO-AUDIT-NEW-05]: Kiểm tra hình học có hướng - Triệt tiêu lỗi Inverted SL
    if (is_long && sl >= price) || (!is_long && sl <= price) {
        return SlValidationResult::InvertedPrice;
    }

    let lev = if leverage <= 0.0 { 1.0 } else { leverage };
    // Tính khoảng cách có hướng thuần khiết, loại bỏ hoàn toàn phép tính .abs() che giấu sai lệch
    let dist_pct = if is_long {
        (price - sl) / price
    } else {
        (sl - price) / price
    };

    let effective_mmr = resolve_effective_mmr(mmr, lev);
    let fee = if taker_fee_rate < 0.0 { 0.0004 } else { taker_fee_rate };
    let buf_ratio = if buffer_ratio <= 0.0 { 0.15 } else { buffer_ratio.min(0.50) };
    let min_pct = if min_initial_sl_pct <= 0.0 { 0.0015 } else { min_initial_sl_pct };

    let raw_liq_dist = (1.0 / lev) - effective_mmr - (2.0 * fee);
    if raw_liq_dist <= 0.0 {
        return SlValidationResult::LiquidationRiskVeto {
            suggested_dist_pct: dist_pct,
            safe_liq_dist_pct: 0.0,
            mmr: effective_mmr,
        };
    }

    let safe_liq_dist = raw_liq_dist * (1.0 - buf_ratio);
    if safe_liq_dist < min_pct || dist_pct > safe_liq_dist {
        return SlValidationResult::LiquidationRiskVeto {
            suggested_dist_pct: dist_pct,
            safe_liq_dist_pct: safe_liq_dist.max(0.0),
            mmr: effective_mmr,
        };
    }

    let roe = dist_pct * lev;
    let effective_cap_roe = if max_roe_cap <= 0.0 {
        GLOBAL_HARD_MAX_ROE
    } else {
        max_roe_cap.min(GLOBAL_HARD_MAX_ROE)
    };

    if roe > effective_cap_roe {
        return SlValidationResult::StructuralRiskVeto {
            suggested_roe: roe,
            max_roe: effective_cap_roe,
        };
    }

    SlValidationResult::Acceptable
}

/// Kiểm tra xem mức Stop Loss cấu trúc đề xuất (suggested_sl) có nằm trong giới hạn an toàn không.
pub fn is_structural_sl_acceptable(
    is_long: bool,
    price: f64,
    sl: f64,
    max_roe_cap: f64,
    leverage: f64,
    mmr: f64,
    taker_fee_rate: f64,
    buffer_ratio: f64,
    min_initial_sl_pct: f64,
) -> bool {
    validate_structural_sl(
        is_long, price, sl, max_roe_cap, leverage, mmr, taker_fee_rate, buffer_ratio, min_initial_sl_pct,
    ) == SlValidationResult::Acceptable
}
