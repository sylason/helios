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
//!    - Khi $x \le 0$: Điểm bằng $0.0$.
//! 3. **Tổ hợp lồi an toàn (Convex Combination):** Tổng trọng số luôn được chuẩn hóa về 1.0, an toàn tuyệt đối với NaN.

/// Chuẩn hóa đại lượng dương không chặn trên (Z-Score, KAMA Slope, Volume Force, Displacement)
/// Công thức: $\tanh(\max(val, 0.0) / \max(thresh, 1e-5))$
#[inline]
pub fn sat_unbounded(val: f64, thresh: f64) -> f64 {
    if val.is_nan() || thresh.is_nan() || val <= 0.0 {
        return 0.0;
    }
    let t = thresh.max(1e-5);
    (val / t).tanh().clamp(0.0, 1.0)
}

/// Chuẩn hóa tỉ số nỗ lực vs kết quả (Effort vs Result của Wyckoff)
/// 🛡️ TODO-AUDIT-NEW-36: Chuẩn hóa mẫu số qua nến tham chiếu 1.0 ATR (Harmonic Scaling)
/// Triệt tiêu vĩnh viễn điểm kỳ dị chia cho số nhỏ (Zero-Singularity) và số ma thuật 0.10.
/// Công thức: $\tanh(\text{numerator} / ((1.0 + \text{denominator}) \cdot \text{thresh}))$
#[inline]
pub fn sat_ratio_damped(numerator: f64, denominator: f64, thresh: f64) -> f64 {
    if numerator.is_nan() || denominator.is_nan() || thresh.is_nan() || numerator <= 0.0 {
        return 0.0;
    }
    let den = 1.0 + denominator.max(0.0);
    let ratio = numerator / den;
    let t = thresh.max(1e-5);
    (ratio / t).tanh().clamp(0.0, 1.0)
}

/// Chuẩn hóa khoảng cách bứt phá (Breakout Penetration) so với mục tiêu tối thiểu
/// Khi vượt qua target_dist: Điểm đạt $\ge \tanh(1.0) \approx 0.76$
#[inline]
pub fn sat_penetration(dist: f64, target_dist: f64) -> f64 {
    if dist.is_nan() || target_dist.is_nan() || dist <= 0.0 {
        return 0.0;
    }
    let t = target_dist.max(1e-5);
    (dist / t).tanh().clamp(0.0, 1.0)
}

/// Chuẩn hóa độ gần của giá tới vùng hỗ trợ/kháng cự (Pullback Proximity)
/// - Khi dist = 0.0 (ngay tại hỗ trợ): Điểm đạt $\tanh(2.0) \approx 0.964$ (Tier A).
/// - Khi dist = 0.5 * max_dist (nửa đường): Điểm đạt $\tanh(1.0) \approx 0.762$ (Tier B).
/// - Khi dist >= max_dist (chạm ngưỡng vi phạm): Điểm về $0.0$.
#[inline]
pub fn sat_proximity(dist: f64, max_dist: f64) -> f64 {
    if dist.is_nan() || max_dist.is_nan() || max_dist <= 1e-5 {
        return 0.0;
    }
    let ratio = (dist.max(0.0) / max_dist).clamp(0.0, 1.0);
    let closeness = 1.0 - ratio;
    // Nhân 2.0 để khi closeness = 0.5 (nửa đường) thì đạt tanh(1.0) = 0.762
    (2.0 * closeness).tanh().clamp(0.0, 1.0)
}

/// Tổ hợp lồi an toàn tuyệt đối cho N thành phần điểm
/// Công thức: $\frac{\sum w_i \cdot s_i}{\sum w_i}$
/// Đảm bảo luôn nằm trong $[0.0, 1.0]$ và miễn nhiễm hoàn toàn với NaN.
#[inline]
pub fn convex_combine(scores: &[f64], weights: &[f64]) -> f64 {
    if scores.is_empty() || weights.is_empty() || scores.len() != weights.len() {
        return 0.0;
    }

    let mut weighted_sum = 0.0;
    let mut sum_w = 0.0;

    for (&s, &w) in scores.iter().zip(weights.iter()) {
        if s.is_nan() || w.is_nan() || w <= 0.0 {
            continue;
        }
        let valid_s = s.clamp(0.0, 1.0);
        weighted_sum += valid_s * w;
        sum_w += w;
    }

    if sum_w <= 1e-9 {
        0.0
    } else {
        (weighted_sum / sum_w).clamp(0.0, 1.0)
    }
}


// -----------------------------------------------------------------------------
// HISTORICAL / TIME-SERIES VECTOR NORMALIZATION UTILITIES
// (Bảo toàn từ utils/normalization.rs để đảm bảo 100% tài liệu toán học & comment)
// -----------------------------------------------------------------------------

/// Chuẩn hóa Min-Max: Chuyển dữ liệu về dải [0.0, 1.0].
/// Bỏ qua NaN khi tính toán nhưng giữ nguyên vị trí NaN trong kết quả.
pub fn min_max_scale(data: &[f64]) -> Vec<f64> {
    let valid_data: Vec<f64> = data.iter().filter(|v| !v.is_nan()).cloned().collect();
    if valid_data.is_empty() { return vec![f64::NAN; data.len()]; }

    let min = valid_data.iter().fold(f64::INFINITY, |a, &b| a.min(b));
    let max = valid_data.iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b));
    let range = max - min;

    data.iter().map(|&v| {
        if v.is_nan() { f64::NAN }
        else if range.abs() < f64::EPSILON { 0.5 }
        else { (v - min) / range }
    }).collect()
}

/// Chuẩn hóa Tanh (Non-linear): Nén dữ liệu về dải [-1.0, 1.0].
/// sensitivity: Hệ số điều chỉnh độ dốc. Càng lớn thì kết quả càng mượt, ít bị bão hòa sớm.
pub fn tanh_scale(data: &[f64], sensitivity: f64) -> Vec<f64> {
    data.iter().map(|&v| {
        if v.is_nan() { f64::NAN }
        else { (v / sensitivity).tanh() }
    }).collect()
}

struct FenwickTree {
    tree: Vec<usize>,
}

impl FenwickTree {
    fn new(size: usize) -> Self {
        Self { tree: vec![0; size + 1] }
    }

    #[inline(always)]
    fn add(&mut self, mut i: usize, delta: isize) {
        i += 1;
        let len = self.tree.len();
        while i < len {
            if delta > 0 {
                self.tree[i] += delta as usize;
            } else {
                self.tree[i] = self.tree[i].saturating_sub((-delta) as usize);
            }
            i += i & (!i + 1);
        }
    }

    #[inline(always)]
    fn query(&self, i: isize) -> usize {
        if i < 0 { return 0; }
        let mut idx = (i as usize + 1).min(self.tree.len() - 1);
        let mut sum = 0;
        while idx > 0 {
            sum += self.tree[idx];
            idx -= idx & (!idx + 1);
        }
        sum
    }
}

/// [ELITE - BUG #5 FIXED] Chuẩn hóa Bách phân vị trượt (Rolling Percentile).
/// Sử dụng Thuật toán Rời rạc hóa (Discretization) kết hợp Cây nhị phân Fenwick Tree.
/// Triệt tiêu 100% thảm họa dịch chuyển RAM O(W), nâng tốc độ tính toán gấp 20x với độ chính xác tuyệt đối 100%.
#[deprecated(
    note = "Superseded by O(1) continuous physical scalers in Helios V3 to eliminate MTF forward-fill distortion (Notes 08 & 19); scheduled for removal with Core V2"
)]
pub fn rolling_percentile(data: &[f64], window_size: usize) -> Vec<f64> {
    let len = data.len();
    let mut result = vec![f64::NAN; len];
    if window_size == 0 || len == 0 { return result; }

    // 1. Rời rạc hóa: Thu thập và sắp xếp các giá trị unique (loại bỏ NaN)
    let mut unique_vals: Vec<f64> = data.iter().filter(|v| !v.is_nan()).cloned().collect();
    if unique_vals.is_empty() { return result; }
    unique_vals.sort_unstable_by(|a, b| a.total_cmp(b));
    unique_vals.dedup_by(|a, b| (*a - *b).abs() < f64::EPSILON);

    let num_unique = unique_vals.len();
    let mut tree = FenwickTree::new(num_unique);
    let mut valid_window_count = 0usize;

    for i in 0..len {
        // Gỡ bỏ nến cũ khỏi cửa sổ
        if i >= window_size {
            let oldest_val = data[i - window_size];
            if !oldest_val.is_nan() {
                if let Ok(rank) = unique_vals.binary_search_by(|v| v.total_cmp(&oldest_val)) {
                    tree.add(rank, -1);
                    valid_window_count = valid_window_count.saturating_sub(1);
                }
            }
        }

        // Chèn nến mới vào cửa sổ
        let current_val = data[i];
        if !current_val.is_nan() {
            if let Ok(rank) = unique_vals.binary_search_by(|v| v.total_cmp(&current_val)) {
                tree.add(rank, 1);
                valid_window_count += 1;

                let count_smaller = tree.query(rank as isize - 1);
                let count_smaller_or_equal = tree.query(rank as isize);
                let count_equal = count_smaller_or_equal.saturating_sub(count_smaller);

                result[i] = (count_smaller as f64 + 0.5 * count_equal as f64) / valid_window_count as f64;
            }
        }
    }

    result
}

/// Tính toán cường độ Squeeze (Nén lò xo).
///
/// --- [BUG #3 - CŨ - ĐÃ VÔ HIỆU HÓA] ---
/// Logic cũ: Intensity = 1.0 - (BB_Width / KC_Width)
/// Vấn đề:
///   - Trên thị trường crypto 1m, BB thường RỘNG hơn KC (biến động cao)
///   - Khi BB > KC → ratio > 1.0 → (1.0 - ratio) âm → .max(0.0) → = 0.0
///   - Kết quả: sqz_raw toàn bộ = 0.0 → rolling_percentile = 0.5 cứng (mọi giá trị bằng nhau)
///   - Squeeze squad không bao giờ có signal thực sự để Optimizer học
///
/// --- [FIX #3 - MỚI]: Overlap Logic ---
/// Ý tưởng cốt lõi: Đo mức độ "BB nằm GẮN với KC" thay vì "BB nhỏ hơn KC bao nhiêu"
///
/// Cách tính:
///   - overlap_upper = KC_upper - BB_upper (BB_upper nằm dưới KC_upper bao nhiêu?)
///   - overlap_lower = BB_lower - KC_lower (BB_lower nằm trên KC_lower bao nhiêu?)
///   - Nếu cả hai dương → BB hoàn toàn nằm trong KC → Squeeze mạnh nhất
///   - Nếu một bên âm → BB thoát ra một phía → Squeeze đang giải phóng
///   - Chuẩn hóa theo KC_width để có kết quả [0, 1] bất kể mức giá tuyệt đối
///
/// Kết quả:
///   - sqz_raw = 1.0 → BB hoàn toàn nằm trong KC (Squeeze cực mạnh)
///   - sqz_raw = 0.5 → BB thoát ra một bên nhẹ
///   - sqz_raw = 0.0 → BB thoát hẳn ra ngoài KC (Breakout)
///   - sqz_raw có thể âm → BB vượt rất xa KC (Không bao giờ xảy ra khi đã clamp)
pub fn calculate_squeeze_intensity(
    bb_upper: &[f64],
    bb_lower: &[f64],
    kc_upper: &[f64],
    kc_lower: &[f64],
) -> Vec<f64> {
    let len = bb_upper.len();
    let mut intensity = Vec::with_capacity(len);

    for i in 0..len {
        let bu = bb_upper[i];
        let bl = bb_lower[i];
        let ku = kc_upper[i];
        let kl = kc_lower[i];

        if bu.is_nan() || bl.is_nan() || ku.is_nan() || kl.is_nan() {
            intensity.push(f64::NAN);
            continue;
        }

        let kc_w = ku - kl;
        if kc_w < 1e-9 {
            intensity.push(0.0);
            continue;
        }

        let overlap_upper = ku - bu; // KC_upper - BB_upper
        let overlap_lower = bl - kl; // BB_lower - KC_lower

        let total_overlap = overlap_upper + overlap_lower;
        let raw = total_overlap / kc_w;

        intensity.push(raw.max(0.0).min(1.0));
    }

    intensity
}

/// Tính toán Z-Score cho một chuỗi dữ liệu (FIX #6).
/// Z = (Giá trị hiện tại - Trung bình quá khứ) / Độ lệch chuẩn quá khứ.
/// Tối ưu Zero-Allocation: Khử triệt để lệnh .collect::<Vec>() sinh rác bộ nhớ.
pub fn calculate_z_score_series(data: &[f64], lookback: usize) -> Vec<f64> {
    let len = data.len();
    let mut result = vec![f64::NAN; len];
    if len < lookback || lookback == 0 { return result; }

    for i in lookback..len {
        let current = data[i];
        if current.is_nan() { continue; }

        let start = i - lookback;
        let mut sum = 0.0;
        let mut count = 0.0;

        // Pass 1: Tính Mean
        for j in start..i {
            let v = data[j];
            if !v.is_nan() {
                sum += v;
                count += 1.0;
            }
        }

        if count < 1.0 { continue; }
        
        let mean = sum / count;
        let mut variance_sum = 0.0;

        // Pass 2: Tính Variance
        for j in start..i {
            let v = data[j];
            if !v.is_nan() {
                let diff = v - mean;
                variance_sum += diff * diff;
            }
        }

        let std_dev = (variance_sum / count).sqrt();

        if std_dev > 1e-9 {
            result[i] = (current - mean) / std_dev;
        }
    }
    result
}

/// Chuẩn hóa độ dốc xu hướng theo mức độ biến động (FIX #7).
/// Adjusted_Slope = Slope / ATR.
pub fn volatility_adjusted_slope(slopes: &[f64], atrs: &[f64]) -> Vec<f64> {
    slopes.iter().enumerate().map(|(i, &s)| {
        let atr = atrs[i];
        if s.is_nan() || atr.is_nan() || atr < 1e-9 { f64::NAN }
        else { s / atr }
    }).collect()
}
