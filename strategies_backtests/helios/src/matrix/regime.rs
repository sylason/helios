// strategies_backtests/helios/src/matrix/regime.rs

use crate::sensors::HeliosSensors;

/// Tính toán cường độ nén Squeeze (BB/KC) và độ rộng dải Bollinger Band chuẩn hóa (bb_width_norm).
pub fn compute_squeeze_and_width(sensors: &HeliosSensors) -> (Vec<f64>, Vec<f64>) {
    let len = sensors.closes.len();
    let mut bb_width_norm = Vec::with_capacity(len);
    let mut squeeze_intensity = Vec::with_capacity(len);

    for i in 0..len {
        let bu = sensors.bb_upper.get(i).copied().unwrap_or(f64::NAN);
        let bl = sensors.bb_lower.get(i).copied().unwrap_or(f64::NAN);
        let bm = sensors.bb_middle.get(i).copied().unwrap_or(f64::NAN);
        let bb_w = bu - bl;

        // 🛡️ TASK-MAT-08: Kẹp trần 1.0 cho bb_width_norm chống bùng nổ vô tận khi flash crash
        let norm = if bm > 1e-9 && bb_w.is_finite() {
            (bb_w.max(0.0) / bm).clamp(0.0, 1.0)
        } else {
            0.0
        };
        bb_width_norm.push(norm);

        let ku = sensors.kc_upper.get(i).copied().unwrap_or(f64::NAN);
        let kl = sensors.kc_lower.get(i).copied().unwrap_or(f64::NAN);
        let kc_w = ku - kl;

        // 🚀 TASK-MAT-02 & TASK-MAT-06 (Safe Math Soft Squeeze):
        // - Mẫu số kc_w > 1e-9 và tử số bb_w hữu hạn
        // - Khi kc_w <= 1e-9 hoặc dữ liệu không hợp lệ -> sqz_raw = 0.0 (không nén)
        let sqz_continuous = if kc_w > 1e-9 && bb_w.is_finite() {
            let ratio = (bb_w.max(0.0) / kc_w).max(0.0);
            let val = 1.0 / (1.0 + ratio * ratio);
            val.clamp(0.0, 1.0)
        } else {
            0.0
        };
        squeeze_intensity.push(sqz_continuous);
    }

    (squeeze_intensity, bb_width_norm)
}

/// Tính toán sức mạnh xu hướng chuẩn hóa tuyến tính thuần khiết ADX / 100.0 (Occam's Scalpel).
pub fn compute_trend_strength(sensors: &HeliosSensors) -> Vec<f64> {
    let len = sensors.closes.len();
    let mut trend_strength = Vec::with_capacity(len);
    for i in 0..len {
        let adx_v = sensors.adx.get(i).copied().unwrap_or(f64::NAN);
        let val = if adx_v.is_finite() && adx_v > 0.0 {
            (adx_v / 100.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        trend_strength.push(val);
    }
    trend_strength
}

/// 🚀 1. LỰC ĐỊNH HƯỚNG RÒNG CHUẨN HÓA THEO ATR = (DI+ - DI-) / 100.0 ∈ [-1.0, +1.0] (TASK-FORENSIC-05)
/// Chuẩn hóa đơn vị điểm từ Wilder DI ([0, 100]): phi thứ nguyên tự nhiên, miễn nhiễm Double Lag và bẫy chia mẫu số nhỏ khi đi ngang.
#[inline]
pub fn compute_directional_force_point(pdi: f64, mdi: f64) -> f64 {
    if pdi.is_finite() && mdi.is_finite() {
        ((pdi - mdi) / 100.0).clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

/// Tính mảng lực định hướng ròng `directional_force ∈ [-1.0, +1.0]` từ cặp `(DI+, DI-)`.
pub fn compute_directional_force(sensors: &HeliosSensors) -> Vec<f64> {
    let len = sensors.closes.len().max(sensors.pdi.len().min(sensors.mdi.len()));
    (0..len)
        .map(|i| {
            let pdi = sensors.pdi.get(i).copied().unwrap_or(f64::NAN);
            let mdi = sensors.mdi.get(i).copied().unwrap_or(f64::NAN);
            compute_directional_force_point(pdi, mdi)
        })
        .collect()
}

/// 🚀 2. CHỈ SỐ BÃO HỖN LOẠN WHIPSAW O(1) LIÊN TỤC (TODO-AUDIT-NEW-157 & TODO-AUDIT-NEW-158)
/// Triệt tiêu hoàn toàn dị tật forward-fill MTF percentile và bẫy nhiễu sàn 0.25 khi flatline.
/// Hằng số vật lý: 1.0 đơn vị biến động vượt chuẩn (tương đương biến động tăng thêm 100% so với SMA50).
pub fn compute_chaos_index(sensors: &HeliosSensors) -> Vec<f64> {
    const CHAOS_EXCESS_BASE_SCALE: f64 = 1.0;
    let len = sensors.closes.len();
    let mut chaos_index = Vec::with_capacity(len);

    for i in 0..len {
        let raw_chaos = sensors.chaos_ratio.get(i).copied().unwrap_or(f64::NAN);
        let raw_er = sensors.efficiency_ratio.get(i).copied().unwrap_or(f64::NAN);

        let ch = if raw_chaos.is_finite() && raw_er.is_finite() {
            // c_r: Độ to của sóng vượt mức trung bình lịch sử 50 nến (chaos_ratio = NATR / SMA50)
            let excess_vol = (raw_chaos - 1.0).max(0.0);
            let c_r = (excess_vol / CHAOS_EXCESS_BASE_SCALE).tanh();

            // noise: Tỷ lệ giật lắc không định hướng (1.0 - Kaufman ER)
            let noise = (1.0 - raw_er.clamp(0.0, 1.0)).clamp(0.0, 1.0);

            // Bão Whipsaw = Sóng to vượt chuẩn * Hướng đi giật cục
            (c_r * noise).clamp(0.0, 1.0)
        } else {
            0.0
        };

        chaos_index.push(ch);
    }

    chaos_index
}

/// 🚀 3. ĐỘ DỐC TRỤC GIỮA BB MIDDLE (KẸP BIÊN [-2.0, 2.0] THEO TASK-MAT-08)
pub fn compute_bb_middle_slope_adj(sensors: &HeliosSensors) -> Vec<f64> {
    sensors.bb_middle_slope_adj.iter().map(|&s| {
        if s.is_finite() { s.clamp(-2.0, 2.0) } else { 0.0 }
    }).collect()
}
