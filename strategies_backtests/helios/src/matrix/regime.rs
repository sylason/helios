// strategies_backtests/helios/src/matrix/regime.rs

use crate::sensors::HeliosSensors;

/// 🚀 1A. TÍNH 1 ĐIỂM CƯỜNG ĐỘ NÉN SQUEEZE TRỰC GIAO (DRY giữa `MarketMatrixV3` & `MomentumIgnitionScanner` — Tiểu chặng 5C-3)
/// Chuẩn hóa hoàn toàn độc lập với `nbdev`:
///   ratio = ((bu - bl) / nbdev) / (1.5 * atr) = (2 * sigma) / (1.5 * ATR)
///   squeeze = 1.0 / (1.0 + ratio * ratio) ∈ [0.0, 1.0]
/// - Khớp 1:1 chuẩn Carter BB(2.0) / KC(1.5): tại ratio = 1.0 -> squeeze = 0.50.
/// - Honest NaN Policy: trả `f64::NAN` trung thực khi dữ liệu đầu vào `NaN`/`±Inf`, `nbdev <= 0`,
///   `bu < bl`, hoặc `atr < 0` để tầng `Gatekeeper` nhận diện đúng `DataAnomaly`.
/// - Nến phẳng hợp lệ (`atr == 0.0`, hữu hạn): trả `0.0` (không chia cho 0, không bịa nén giả).
#[inline]
pub fn compute_squeeze_point(bu: f64, bl: f64, atr: f64, nbdev: f64) -> f64 {
    if !nbdev.is_finite()
        || nbdev <= 0.0
        || !bu.is_finite()
        || !bl.is_finite()
        || !atr.is_finite()
        || bu < bl
        || atr < 0.0
    {
        return f64::NAN;
    }
    if atr == 0.0 {
        return 0.0;
    }
    let ratio = ((bu - bl) / nbdev) / (1.5 * atr);
    if ratio.is_finite() {
        (1.0 / (1.0 + ratio * ratio)).clamp(0.0, 1.0)
    } else {
        f64::NAN
    }
}

/// 🚀 1. CƯỜNG ĐỘ NÉN SQUEEZE TRỰC GIAO (CHẶNG 4A — PA 3B+ & HONEST NaN POLICY)
/// Chuẩn hóa hoàn toàn độc lập với `bbands.nbdev` (khử nhiễu chéo với `AbsorptionScout`):
///   ratio = ((bb_upper - bb_lower) / bb_nbdev) / (1.5 * bb_atr) = (2 * sigma) / (1.5 * ATR)
///   squeeze = 1.0 / (1.0 + ratio * ratio) ∈ [0.0, 1.0]
/// - Khớp 1:1 chuẩn Carter BB(2.0) / KC(1.5): tại ratio = 1.0 -> squeeze = 0.50.
/// - Honest NaN Policy: trả `f64::NAN` trung thực khi dữ liệu đầu vào `NaN`/`±Inf`, `bb_nbdev <= 0`,
///   `bu < bl`, hoặc `atr < 0` để tầng `Gatekeeper` nhận diện đúng `DataAnomaly`.
/// - Nến phẳng hợp lệ (`atr == 0.0`, hữu hạn): trả `0.0` (không chia cho 0, không bịa nén giả).
pub fn compute_squeeze_intensity(sensors: &HeliosSensors) -> Vec<f64> {
    let len = sensors.closes.len();
    let mut squeeze_intensity = Vec::with_capacity(len);

    if !sensors.bb_nbdev.is_finite() || sensors.bb_nbdev <= 0.0 {
        squeeze_intensity.resize(len, f64::NAN);
        return squeeze_intensity;
    }

    for i in 0..len {
        let bu = sensors.bb_upper.get(i).copied().unwrap_or(f64::NAN);
        let bl = sensors.bb_lower.get(i).copied().unwrap_or(f64::NAN);
        let atr = sensors.bb_atr.get(i).copied().unwrap_or(f64::NAN);

        squeeze_intensity.push(compute_squeeze_point(bu, bl, atr, sensors.bb_nbdev));
    }

    squeeze_intensity
}

/// 🚀 2. LỰC ĐỊNH HƯỚNG RÒNG CHUẨN HÓA = (DI+ - DI-) / 100.0 ∈ [-1.0, +1.0] (TASK-FORENSIC-05 & HONEST NaN)
/// Chuẩn hóa đơn vị điểm từ Wilder DI ([0, 100]): phi thứ nguyên tự nhiên, miễn nhiễm Double Lag và bẫy chia mẫu số nhỏ khi đi ngang.
/// Trả về `f64::NAN` trung thực khi `pdi` hoặc `mdi` không hữu hạn (`NaN`/`±Inf`).
#[inline]
pub fn compute_directional_force_point(pdi: f64, mdi: f64) -> f64 {
    if pdi.is_finite() && mdi.is_finite() {
        ((pdi - mdi) / 100.0).clamp(-1.0, 1.0)
    } else {
        f64::NAN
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

/// 🚀 3. CHỈ SỐ BÃO HỖN LOẠN WHIPSAW O(1) LIÊN TỤC KHÔNG SỐ MA THUẬT (CHẶNG 4A PA B + TIỂU CHẶNG 5B-FINAL)
/// - Dùng `sensors.chaos_er` đồng khung & đồng chu kỳ 5 nến với `sensors.chaos_ratio` (`NATR(5)/SMA50(NATR(5))`
///   trên `NAtrParams.timeframe`), tách biệt hoàn toàn khỏi `NAtrParams.period` (khử double-smoothing & lệch pha sóng nổ).
/// - Đảo thứ tự `tanh` ra ngoài phép nhân: `energy = (raw_chaos - 1.0).max(0.0) * (1.0 - er.clamp(0, 1))`,
///   `chaos_index = energy.tanh().clamp(0.0, 1.0)`. Phủ trọn dải DNA `chaos_veto_threshold [0.30..0.95]`.
/// - Honest NaN Policy: trả `f64::NAN` khi `raw_chaos` hoặc `raw_er` không hữu hạn hoặc `raw_chaos < 0.0`.
pub fn compute_chaos_index(sensors: &HeliosSensors) -> Vec<f64> {
    let len = sensors.closes.len();
    let mut chaos_index = Vec::with_capacity(len);

    for i in 0..len {
        let raw_chaos = sensors.chaos_ratio.get(i).copied().unwrap_or(f64::NAN);
        let raw_er = sensors.chaos_er.get(i).copied().unwrap_or(f64::NAN);

        let ch = if raw_chaos.is_finite() && raw_er.is_finite() && raw_chaos >= 0.0 {
            let excess_vol = (raw_chaos - 1.0).max(0.0);
            let noise = (1.0 - raw_er.clamp(0.0, 1.0)).clamp(0.0, 1.0);
            let energy = excess_vol * noise;
            energy.tanh().clamp(0.0, 1.0)
        } else {
            f64::NAN
        };

        chaos_index.push(ch);
    }

    chaos_index
}
