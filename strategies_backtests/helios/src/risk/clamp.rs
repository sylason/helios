use ferro_trade::strategy::TickContext;
use crate::sensors::HeliosSensors;
use crate::risk::types::GLOBAL_HARD_MAX_ROE;
use crate::risk::liquidation::calculate_safe_sl_distance;

/// 🛡️ [TODO-AUDIT-NEW-05 BƯỚC 2]: Chuẩn hóa và nắn Stop Loss cấu trúc đề xuất từ Scanner.
/// Đảm bảo tính nhất quán hình học vi mô tuyệt đối trên toàn bộ 6 Tactical Scanners:
/// - Long: Luôn nằm dưới entry_price một khoảng tối thiểu min_dist_pct.
/// - Short: Luôn nằm trên entry_price một khoảng tối thiểu min_dist_pct.
/// - Triệt tiêu 100% nguy cơ Inverted SL do nến Doji, râu ngắn, ATR âm hoặc dữ liệu NaN.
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
        0.0015 // Sàn an toàn tối thiểu 0.15% giá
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

        // Chốt chặn an toàn tuyệt đối tỷ lệ theo mệnh giá tài sản (hỗ trợ cả token $0.00001):
        // Đảm bảo SL > 0 và floor <= max_allowed_sl để tránh panic `min > max` từ số ma thuật 0.0001.
        let floor = (entry_price * 1e-6).min(max_allowed_sl * 0.5).max(f64::MIN_POSITIVE);
        candidate_sl.clamp(floor, max_allowed_sl)
    } else {
        let min_allowed_sl = entry_price * (1.0 + min_dist);
        let candidate_sl = if !raw_sl.is_finite() || raw_sl <= 0.0 || raw_sl <= entry_price {
            entry_price + safe_buffer
        } else {
            raw_sl.max(min_allowed_sl)
        };

        // Chốt chặn an toàn tuyệt đối: không để giá rơi xuống dưới min_allowed_sl
        candidate_sl.max(min_allowed_sl)
    }
}

/// Hàm khống chế trần SL ban đầu theo % ROE tối đa cho phép và khoảng cách thanh lý an toàn (FLAW-TSL.8 & TODO-RSK-01)
/// Min Distance Floor Guard bảo vệ chống kẹp ngược khi đòn bẩy cao.
pub fn clamp_sl_price(
    price: f64,
    sl_price: f64,
    is_long: bool,
    max_sl_roe_cap: f64,
    min_initial_sl_pct: f64,
    leverage: f64,
    mmr: f64,
    taker_fee_rate: f64,
    buffer_ratio: f64,
) -> f64 {
    let lev = if leverage <= 0.0 { 1.0 } else { leverage };
    let min_pct = if min_initial_sl_pct <= 0.0 { 0.0015 } else { min_initial_sl_pct };

    // 1. Trần khoảng cách giá tối đa kết hợp giữa ROE cap và Liquidation Guard
    let effective_cap = match calculate_safe_sl_distance(
        lev,
        max_sl_roe_cap,
        mmr,
        taker_fee_rate,
        buffer_ratio,
        min_pct,
    ) {
        Some(cap) => cap,
        None => {
            // Fallback an toàn nếu đòn bẩy quá cao không đủ khoảng trống
            (max_sl_roe_cap.min(GLOBAL_HARD_MAX_ROE) / lev).min(min_pct)
        }
    };

    // 2. Sàn khoảng cách tối thiểu chống quét spread/noise (PHẢI LUÔN NẰM DƯỚI TRẦN)
    // Bảo toàn sàn chống nhiễu min_pct lên tới 80% trần an toàn thanh lý.
    let effective_min_pct = min_pct.min(effective_cap * 0.80);

    if is_long {
        let max_allowed_sl = price * (1.0 - effective_min_pct); // SL gần nhất (chống cắn spread)
        let min_allowed_sl = price * (1.0 - effective_cap);     // SL xa nhất (khống chế lỗ tối đa & né thanh lý)
        sl_price.min(max_allowed_sl).max(min_allowed_sl)
    } else {
        let min_allowed_sl = price * (1.0 + effective_min_pct); // SL gần nhất
        let max_allowed_sl = price * (1.0 + effective_cap);     // SL xa nhất
        sl_price.max(min_allowed_sl).min(max_allowed_sl)
    }
}

/// Tính giá cắt lỗ khởi tạo với Hard Max Cap ROE và Liquidation Guard
pub fn get_initial_sl(
    tick: &TickContext,
    sensors: &HeliosSensors,
    is_long: bool,
    multiplier: f64,
    max_sl_roe_cap: f64,
    min_initial_sl_pct: f64,
    leverage: f64,
    mmr: f64,
    taker_fee_rate: f64,
    buffer_ratio: f64,
) -> f64 {
    let i = tick.i;
    let current_atr = sensors.atr_sl[i];
    let price = tick.closes()[i];
    let raw_sl = if is_long {
        price - (current_atr * multiplier)
    } else {
        price + (current_atr * multiplier)
    };

    clamp_sl_price(
        price, raw_sl, is_long, max_sl_roe_cap, min_initial_sl_pct, leverage, mmr, taker_fee_rate, buffer_ratio,
    )
}
