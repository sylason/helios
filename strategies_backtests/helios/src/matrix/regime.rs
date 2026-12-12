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

/// 🚀 2. LỰC ĐỊNH HƯỚNG RÒNG CHUẨN HÓA = tanh(LinReg_Slope / ATR_macro) ∈ [-1.0, +1.0] (G-Clean 3 & HONEST NaN)
/// - Phi thứ nguyên, không trễ EMA, không phụ thuộc đơn vị giá hay `period`.
/// - Nếu `ATR_macro == 0.0` (nến phẳng) và `slope` hữu hạn: trả về `0.0` (trung tính an toàn).
/// - Trả về `f64::NAN` trung thực khi `slope` hoặc `atr` không hữu hạn (`NaN`/`±Inf`) hoặc `atr < 0.0`.
#[inline]
pub fn compute_directional_force_point(slope: f64, atr: f64) -> f64 {
    if !slope.is_finite() || !atr.is_finite() || atr < 0.0 {
        return f64::NAN;
    }
    if atr == 0.0 {
        return 0.0;
    }
    (slope / atr).tanh().clamp(-1.0, 1.0)
}

/// Tính mảng lực định hướng ròng `directional_force ∈ [-1.0, +1.0]` từ cặp `(trend_slope, trend_atr)`.
pub fn compute_directional_force(sensors: &HeliosSensors) -> Vec<f64> {
    let len = sensors.closes.len().max(sensors.trend_slope.len().min(sensors.trend_atr.len()));
    (0..len)
        .map(|i| {
            let slope = sensors.trend_slope.get(i).copied().unwrap_or(f64::NAN);
            let atr = sensors.trend_atr.get(i).copied().unwrap_or(f64::NAN);
            compute_directional_force_point(slope, atr)
        })
        .collect()
}

/// 🚀 3A. TÍNH 1 ĐIỂM CHỈ SỐ BÃO VI MÔ `MicroChaos` (H-V3-08 — 0 `SMA50`, 0 `sqrt`, chống chia `0` / `NaN`):
/// - `raw_chaos = atr_short / atr_long.max(effective_friction * close)`
/// - `chaos_index = tanh((raw_chaos - 1.0).max(0.0) * (1.0 - er_short.clamp(0.0, 1.0)))`
/// - Miễn nhiễm 100% chia `0` / `NaN` trên 50 nến phẳng (kể cả khi `effective_friction == 0.0`).
/// - Chỉ chặn bão giật 2 chiều (`er_short -> 0`), không chặn sóng bứt phá thẳng 1 chiều (`er_short -> 1`).
#[inline]
pub fn compute_chaos_point(
    atr_short: f64,
    atr_long: f64,
    er_short: f64,
    close: f64,
    effective_friction: f64,
) -> f64 {
    if !atr_short.is_finite()
        || atr_short < 0.0
        || !atr_long.is_finite()
        || atr_long < 0.0
        || !er_short.is_finite()
        || !close.is_finite()
        || close <= 0.0
    {
        return f64::NAN;
    }

    let friction_floor = if effective_friction.is_finite() && effective_friction > 0.0 {
        effective_friction * close
    } else {
        0.0
    };
    let denom = atr_long.max(friction_floor);
    let noise = (1.0 - er_short.clamp(0.0, 1.0)).clamp(0.0, 1.0);

    if denom <= 0.0 {
        // Trường hợp biên: fee == 0 VÀ 50 nến phẳng hoàn toàn (atr_long == 0.0)
        // - Nếu atr_short == 0.0 (đang phẳng) hoặc noise == 0.0 (sóng thẳng 1 chiều) -> 0.0 (không NaN, không chia 0)
        // - Nếu atr_short > 0.0 và giật 2 chiều -> bão cực đại 1.0
        if atr_short <= 0.0 || noise <= 0.0 {
            0.0
        } else {
            1.0
        }
    } else {
        let raw_chaos = atr_short / denom;
        let excess_vol = (raw_chaos - 1.0).max(0.0);
        let energy = excess_vol * noise;
        if energy.is_finite() {
            energy.tanh().clamp(0.0, 1.0)
        } else {
            f64::NAN
        }
    }
}

/// 🚀 3. CHỈ SỐ BÃO HỖN LOẠN VI MÔ `MicroChaos` O(1) (H-V3-08):
/// - Tầng 1 (`Sensors`) tính thuần 3 mảng OHLC trên khung `Base`: `micro_chaos_atr_short`, `micro_chaos_atr_long`, `micro_chaos_er`.
/// - Tầng 2 (`MarketMatrixV3`) gắn sàn bảo vệ `effective_friction * close` chống chia `0` / `NaN` trên coin mỏng & nến phẳng.
pub fn compute_chaos_index(sensors: &HeliosSensors, effective_friction: f64) -> Vec<f64> {
    let len = sensors.closes.len();
    let mut chaos_index = Vec::with_capacity(len);

    for i in 0..len {
        let atr_short = sensors.micro_chaos_atr_short.get(i).copied().unwrap_or(f64::NAN);
        let atr_long = sensors.micro_chaos_atr_long.get(i).copied().unwrap_or(f64::NAN);
        let er_short = sensors.micro_chaos_er.get(i).copied().unwrap_or(f64::NAN);
        let close = sensors.closes.get(i).copied().unwrap_or(f64::NAN);

        chaos_index.push(compute_chaos_point(
            atr_short,
            atr_long,
            er_short,
            close,
            effective_friction,
        ));
    }

    chaos_index
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_directional_force_point_g_clean3_and_edge_cases() {
        assert_eq!(compute_directional_force_point(0.0, 0.0), 0.0);
        assert_eq!(compute_directional_force_point(5.0, 0.0), 0.0);
        assert!(compute_directional_force_point(f64::NAN, 1.0).is_nan());
        assert!(compute_directional_force_point(1.0, f64::NAN).is_nan());
        assert!(compute_directional_force_point(f64::INFINITY, 1.0).is_nan());
        assert!(compute_directional_force_point(1.0, -0.1).is_nan());

        let pos = compute_directional_force_point(0.5, 1.0);
        assert!((pos - 0.5_f64.tanh()).abs() < 1e-12);

        let neg = compute_directional_force_point(-1.2, 1.0);
        assert!((neg - (-1.2_f64).tanh()).abs() < 1e-12);
    }
}
