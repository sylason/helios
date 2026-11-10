// strategies_backtests/helios/tests/normalization.rs
#![allow(unused_imports, dead_code)]

use helios::strategy::core_v3::normalization::{
    sat_unbounded, sat_proximity, sat_ratio_damped, sat_penetration, convex_combine
};


#[test]
fn test_sat_unbounded_benchmarks() {
    let thresh = 2.0;
    // Điểm 0
    assert_eq!(sat_unbounded(0.0, thresh), 0.0);
    assert_eq!(sat_unbounded(-1.0, thresh), 0.0);
    assert_eq!(sat_unbounded(f64::NAN, thresh), 0.0);

    // Tier B: x = thresh -> tanh(1.0) ~ 0.7616
    let score_b = sat_unbounded(2.0, thresh);
    assert!((score_b - 1.0_f64.tanh()).abs() < 1e-6);

    // Tier A: x = 2 * thresh -> tanh(2.0) ~ 0.9640
    let score_a = sat_unbounded(4.0, thresh);
    assert!((score_a - 2.0_f64.tanh()).abs() < 1e-6);
}

#[test]
fn test_sat_proximity_benchmarks() {
    let max_dist = 1.0;
    // dist = 0.0 -> closeness = 1.0 -> tanh(2.0) ~ 0.9640 (Tier A)
    let at_support = sat_proximity(0.0, max_dist);
    assert!((at_support - 2.0_f64.tanh()).abs() < 1e-6);

    // dist = 0.5 -> closeness = 0.5 -> tanh(1.0) ~ 0.7616 (Tier B)
    let halfway = sat_proximity(0.5, max_dist);
    assert!((halfway - 1.0_f64.tanh()).abs() < 1e-6);

    // dist = 1.0 -> closeness = 0.0 -> 0.0
    let at_boundary = sat_proximity(1.0, max_dist);
    assert_eq!(at_boundary, 0.0);

    // dist > 1.0 -> clamp 0.0
    assert_eq!(sat_proximity(1.5, max_dist), 0.0);
}

#[test]
fn test_sat_ratio_damped_prevents_explosion() {
    let thresh = 2.0;
    // 🛡️ TODO-AUDIT-NEW-36: norm_spread rất nhỏ (0.10) và volume bình thường (1.8 sigma)
    // ratio = 1.8 / (1.0 + 0.10) = 1.636 -> tanh(1.636 / 2.0) = tanh(0.818) ~ 0.674
    // Không còn bị thổi phồng lên > 0.90 như công thức cũ!
    let score = sat_ratio_damped(1.8, 0.10, thresh);
    assert!(score >= 0.60 && score <= 0.75, "Score phải nằm trong vùng cân bằng 0.60..0.75, thực tế: {}", score);
}

#[test]
fn test_sat_ratio_damped_rejects_sub_normal_volume() {
    let thresh = 2.0;
    // Volume thấp (0.8 sigma) trong nến nén thân hẹp (0.10 ATR)
    // ratio = 0.8 / 1.10 = 0.727 -> tanh(0.727 / 2.0) = tanh(0.364) ~ 0.348 (< 0.40)
    let score = sat_ratio_damped(0.8, 0.10, thresh);
    assert!(score < 0.40, "Volume thấp phải bị dập tắt điểm < 0.40, thực tế: {}", score);
}

#[test]
fn test_sat_ratio_damped_rewards_genuine_wyckoff_spring() {
    let thresh = 2.0;
    // Cá mập gom thật sự: Volume bùng nổ (3.6 sigma) trên nến rút chân hẹp (0.30 ATR)
    // ratio = 3.6 / (1.0 + 0.30) = 2.769 -> tanh(2.769 / 2.0) = tanh(1.385) ~ 0.882 (Tier A)
    let score = sat_ratio_damped(3.6, 0.30, thresh);
    assert!(score >= 0.85, "Volume cá mập gom thật phải đạt điểm cao Tier A >= 0.85, thực tế: {}", score);
}

#[test]
fn test_convex_combine_robustness() {
    let scores = [0.80, 0.60, f64::NAN];
    let weights = [0.50, 0.50, 0.20];
    let res = convex_combine(&scores, &weights);
    // Bỏ qua NaN: (0.80 * 0.50 + 0.60 * 0.50) / (0.50 + 0.50) = 0.70
    assert!((res - 0.70).abs() < 1e-6);
}
