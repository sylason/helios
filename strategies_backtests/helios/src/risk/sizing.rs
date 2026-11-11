
/// Tính toán Size ký quỹ động theo $Risk Parity (Dynamic De-leverage - TODO-AUDIT-NEW-37).
/// Đảm bảo nếu chạm SL, số tiền thực tế tài khoản bị mất luôn luôn cố định bằng đúng (equity * risk_pct).
/// Trả về một giá trị < 1.0 (ví dụ 0.1 = 10% ký quỹ) để `ferro_trade` dùng làm Initial Margin.
pub fn calculate_dynamic_size(
    equity: f64,
    risk_pct: f64,
    entry_price: f64,
    sl_price: f64,
    leverage: f64,
    min_order_usd: f64,
    max_cap_fraction: f64,
) -> f64 {
    // 🛡️ TIỀN ĐIỀU KIỆN (PRE-CONDITION WHITELIST):
    // Bắt buộc tất cả biến số cốt lõi phải là số thực dương hữu hạn (> 0.0 và không phải NaN / Inf)
    if !(equity.is_finite() && equity > 0.0 
        && risk_pct.is_finite() && risk_pct > 0.0 
        && entry_price.is_finite() && entry_price > 0.0 
        && sl_price.is_finite() && sl_price > 0.0
        && leverage.is_finite() && leverage >= 1.0 
        && min_order_usd.is_finite() && min_order_usd > 0.0) 
    {
        return 0.0;
    }

    // Xử lý cap fraction an toàn: nếu cap lỗi hoặc <= 0.0 thì fallback về mức an toàn 25%
    let cap = if max_cap_fraction.is_finite() && max_cap_fraction > 0.0 {
        max_cap_fraction.min(1.0)
    } else {
        0.25
    };

    // Khoảng cách SL phần trăm với sàn bảo vệ epsilon 0.1% (0.001) chống chia cho 0 hoặc SL trùng Entry
    let sl_dist_pct = ((entry_price - sl_price).abs() / entry_price).max(0.001);

    // $Risk Parity Formula:
    // Position_USD = (equity * risk_pct) / sl_dist_pct
    // Margin_USD = Position_USD / leverage = (equity * risk_pct) / (sl_dist_pct * leverage)
    // Size_Fraction = Margin_USD / equity = risk_pct / (sl_dist_pct * leverage)
    let target_margin_fraction = (risk_pct / (sl_dist_pct * leverage)).min(cap);

    // 🛡️ HẬU ĐIỀU KIỆN (POST-CONDITION WHITELIST):
    // Giá trị danh nghĩa thực tế phải đạt sàn min_order_usd kèm đệm epsilon 1e-4 chống sai số làm tròn float
    let nominal_value = equity * target_margin_fraction * leverage;
    if nominal_value.is_finite() && nominal_value >= (min_order_usd - 1e-4) {
        target_margin_fraction
    } else {
        0.0
    }
}

/// Tính toán Size dựa trên Fixed Percentage (Fraction của Ký quỹ) nhưng đảm bảo Min Order Size.
/// Trả về một giá trị < 1.0 (ví dụ 0.1 = 10%) để `ferro_trade` dùng làm Initial Margin.
#[deprecated(
    since = "3.0.0",
    note = "Sử dụng RiskManager::calculate_dynamic_size để định cỡ vị thế theo $Risk Parity chuẩn Quant (TODO-AUDIT-NEW-118)"
)]
pub fn calculate_size(equity: f64, risk_pct: f64, min_order_usd: f64, leverage: f64, max_cap_fraction: f64) -> f64 {
    // 🛡️ TIỀN ĐIỀU KIỆN (PRE-CONDITION WHITELIST - TODO-MATH-03):
    // Bắt buộc 4 biến số cốt lõi phải là số thực dương hữu hạn (> 0.0 và không phải NaN / Inf)
    if !(equity.is_finite() && equity > 0.0 
        && risk_pct.is_finite() && risk_pct > 0.0 
        && leverage.is_finite() && leverage > 0.0 
        && min_order_usd.is_finite() && min_order_usd > 0.0) 
    {
        return 0.0;
    }

    // Xử lý cap fraction an toàn: nếu cap lỗi hoặc <= 0.0 thì fallback về mức an toàn 25%
    let cap = if max_cap_fraction.is_finite() && max_cap_fraction > 0.0 {
        max_cap_fraction
    } else {
        0.25
    };

    let target_margin = equity * risk_pct;
    let order_size_usd = (target_margin * leverage).max(min_order_usd);
    let size_fraction = (order_size_usd / leverage) / equity;
    let final_fraction = size_fraction.min(cap);

    // 🛡️ HẬU ĐIỀU KIỆN (POST-CONDITION WHITELIST):
    // Giá trị danh nghĩa thực tế phải đạt sàn min_order_usd kèm đệm epsilon 1e-4 chống sai số làm tròn float
    let nominal_value = equity * final_fraction * leverage;
    if nominal_value.is_finite() && nominal_value >= (min_order_usd - 1e-4) {
        final_fraction
    } else {
        0.0
    }
}
