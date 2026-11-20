use ferro_trade::strategy::TickContext;
use crate::config::RiskBaseParams;
use crate::risk::liquidation::{calculate_safe_sl_distance, min_sl_dist_pct};
use crate::sensors::HeliosSensors;

/// 🛡️ Chuẩn hóa và nắn Stop Loss cấu trúc đề xuất từ Scanner.
/// - Long: luôn nằm dưới `entry_price` một khoảng tối thiểu `min_dist_pct`.
/// - Short: luôn nằm trên `entry_price` một khoảng tối thiểu `min_dist_pct`.
/// - Hỗ trợ cả token mệnh giá siêu nhỏ ($0.000010) lẫn Forex/Indices.
pub fn sanitize_structural_sl(
    is_long: bool,
    entry_price: f64,
    raw_sl: f64,
    min_dist_pct: f64,
    fallback_buffer: f64,
) -> f64 {
    if !entry_price.is_finite() || entry_price <= 0.0 {
        return 0.0;
    }

    let min_dist = if !min_dist_pct.is_finite() || min_dist_pct <= 0.0 {
        1e-6
    } else {
        min_dist_pct.min(0.99)
    };

    let safe_buffer = if !fallback_buffer.is_finite() || fallback_buffer <= 0.0 {
        entry_price * min_dist
    } else {
        fallback_buffer.max(entry_price * min_dist)
    };

    if is_long {
        let max_allowed_sl = entry_price * (1.0 - min_dist);
        let candidate_sl = if !raw_sl.is_finite() || raw_sl <= 0.0 || raw_sl >= entry_price {
            entry_price - safe_buffer
        } else {
            raw_sl.min(max_allowed_sl)
        };

        let floor = (entry_price * 1e-6).min(max_allowed_sl * 0.5).max(f64::MIN_POSITIVE);
        candidate_sl.clamp(floor, max_allowed_sl)
    } else {
        let min_allowed_sl = entry_price * (1.0 + min_dist);
        let candidate_sl = if !raw_sl.is_finite() || raw_sl <= 0.0 || raw_sl <= entry_price {
            entry_price + safe_buffer
        } else {
            raw_sl.max(min_allowed_sl)
        };

        candidate_sl.max(min_allowed_sl)
    }
}

/// Kẹp giá Stop Loss ban đầu trong biên [min_sl_dist_pct, safe_liq_dist].
/// Trả về `None` ngay lập tức nếu đòn bẩy không còn vùng thanh lý an toàn (tuyệt đối không bịa SL tự sát).
pub fn clamp_sl_price(
    price: f64,
    sl_price: f64,
    is_long: bool,
    risk_base: &RiskBaseParams,
) -> Option<f64> {
    if !price.is_finite() || price <= 0.0 || !sl_price.is_finite() || sl_price <= 0.0 {
        return None;
    }

    let safe_liq_dist = calculate_safe_sl_distance(risk_base)?;
    let min_pct = min_sl_dist_pct(risk_base).min(safe_liq_dist);

    if is_long {
        let max_allowed_sl = price * (1.0 - min_pct);
        let min_allowed_sl = price * (1.0 - safe_liq_dist);
        Some(sl_price.min(max_allowed_sl).max(min_allowed_sl))
    } else {
        let min_allowed_sl = price * (1.0 + min_pct);
        let max_allowed_sl = price * (1.0 + safe_liq_dist);
        Some(sl_price.max(min_allowed_sl).min(max_allowed_sl))
    }
}

/// Tính giá cắt lỗ khởi tạo dựa trên `atr_sl * multiplier` và kẹp an toàn thanh lý sàn.
pub fn get_initial_sl(
    tick: &TickContext,
    sensors: &HeliosSensors,
    is_long: bool,
    multiplier: f64,
    risk_base: &RiskBaseParams,
) -> Option<f64> {
    let i = tick.i;
    let current_atr = sensors.atr_sl.get(i).copied()?;
    let price = tick.closes().get(i).copied()?;
    if !current_atr.is_finite() || current_atr <= 0.0 || !price.is_finite() || price <= 0.0 {
        return None;
    }

    let safe_mult = if multiplier.is_finite() && multiplier > 0.0 {
        multiplier
    } else {
        2.0
    };
    let raw_sl = if is_long {
        price - (current_atr * safe_mult)
    } else {
        price + (current_atr * safe_mult)
    };

    clamp_sl_price(price, raw_sl, is_long, risk_base)
}
