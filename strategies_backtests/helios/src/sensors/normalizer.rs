// strategies_backtests/helios/src/sensors/normalizer.rs
//! # UNIFIED QUANT NORMALIZATION ENGINE
//!
//! Module toán học chuẩn hóa phi thứ nguyên dùng chung cho toàn bộ các Tactical Scanners trong Helios V3.
//!
//! ## Nguyên tắc thiết kế (First-Principles):
//! 1. **Thước đo phi thứ nguyên thuần túy (Dimensionless):** Sử dụng hàm bão hòa Tanh Half-Saturation.
//! 2. **Neo chuẩn đồng nhất (Uniform Benchmarks):**
//!    - Khi $x = x_{\text{thresh}}$ (đạt chuẩn cấu hình): Điểm luôn bằng $\tanh(1.0) \approx 0.7616$ (Tier B).
//!    - Khi $x = 2 \cdot x_{\text{thresh}}$ (vượt trội hoàn hảo): Điểm đạt $\tanh(2.0) \approx 0.9640$ (Tier A).
//!    - Khi $x \le 0$ hoặc không hữu hạn (`NaN`, `±Inf`): Điểm bằng $0.0$.
//! 3. **Tổ hợp lồi an toàn (Convex Combination):** Tổng trọng số luôn được chuẩn hóa về 1.0,
//!    miễn nhiễm hoàn toàn với `NaN`, `±Inf` và không dùng ngưỡng tuyệt đối `1e-5`/`1e-9`.

/// Chuẩn hóa đại lượng dương không chặn trên (Z-Score, Directional Force, Volume Force, Displacement)
/// Công thức: $\tanh(\text{val} / \text{thresh})$ với `val > 0`, `thresh > 0` đều hữu hạn.
#[inline]
pub fn sat_unbounded(val: f64, thresh: f64) -> f64 {
    if !val.is_finite() || !thresh.is_finite() || val <= 0.0 || thresh <= 0.0 {
        return 0.0;
    }
    (val / thresh).tanh().clamp(0.0, 1.0)
}

/// Chuẩn hóa độ gần của giá tới vùng hỗ trợ/kháng cự (Pullback Proximity)
/// - Khi `dist <= 0.0` (ngay tại hỗ trợ): Điểm đạt $\tanh(2.0) \approx 0.964$ (Tier A).
/// - Khi `dist == 0.5 * max_dist` (nửa đường): Điểm đạt $\tanh(1.0) \approx 0.762$ (Tier B).
/// - Khi `dist >= max_dist` (chạm ngưỡng vi phạm): Điểm về $0.0$.
/// - Khi bất kỳ đầu vào nào là `NaN`/`±Inf` hoặc `max_dist <= 0.0`: Điểm về $0.0$.
#[inline]
pub fn sat_proximity(dist: f64, max_dist: f64) -> f64 {
    if !dist.is_finite() || !max_dist.is_finite() || max_dist <= 0.0 {
        return 0.0;
    }
    let ratio = (dist.max(0.0) / max_dist).clamp(0.0, 1.0);
    let closeness = 1.0 - ratio;
    // Nhân 2.0 để khi closeness = 0.5 (nửa đường) thì đạt tanh(1.0) = 0.762
    (2.0 * closeness).tanh().clamp(0.0, 1.0)
}

/// Tổ hợp lồi an toàn tuyệt đối cho N thành phần điểm
/// Công thức: $\frac{\sum w_i \cdot s_i}{\sum w_i}$
/// Đảm bảo luôn nằm trong $[0.0, 1.0]$ và miễn nhiễm hoàn toàn với `NaN` và `±Inf`.
#[inline]
pub fn convex_combine(scores: &[f64], weights: &[f64]) -> f64 {
    if scores.is_empty() || weights.is_empty() || scores.len() != weights.len() {
        return 0.0;
    }

    let mut weighted_sum = 0.0;
    let mut sum_w = 0.0;

    for (&s, &w) in scores.iter().zip(weights.iter()) {
        if !s.is_finite() || !w.is_finite() || w <= 0.0 {
            continue;
        }
        let valid_s = s.clamp(0.0, 1.0);
        weighted_sum += valid_s * w;
        sum_w += w;
    }

    if !sum_w.is_finite() || !weighted_sum.is_finite() || sum_w <= 0.0 {
        0.0
    } else {
        (weighted_sum / sum_w).clamp(0.0, 1.0)
    }
}
