// strategies_backtests/helios/tests/normalization.rs

use helios::sensors::normalizer::{sat_unbounded, sat_proximity, convex_combine};

#[test]
fn test_sat_unbounded_benchmarks_and_inf_guards() {
    let thresh = 2.0;
    // Điểm 0 & dữ liệu bất thường (<= 0, NaN, ±Inf)
    assert_eq!(sat_unbounded(0.0, thresh), 0.0);
    assert_eq!(sat_unbounded(-1.0, thresh), 0.0);
    assert_eq!(sat_unbounded(f64::NAN, thresh), 0.0);
    assert_eq!(sat_unbounded(f64::INFINITY, thresh), 0.0);
    assert_eq!(sat_unbounded(f64::NEG_INFINITY, thresh), 0.0);
    assert_eq!(sat_unbounded(2.0, 0.0), 0.0);
    assert_eq!(sat_unbounded(2.0, -1.0), 0.0);
    assert_eq!(sat_unbounded(2.0, f64::INFINITY), 0.0);

    // Tier B: x = thresh -> tanh(1.0) ~ 0.7616
    let score_b = sat_unbounded(2.0, thresh);
    assert!((score_b - 1.0_f64.tanh()).abs() < 1e-6);

    // Tier A: x = 2 * thresh -> tanh(2.0) ~ 0.9640
    let score_a = sat_unbounded(4.0, thresh);
    assert!((score_a - 2.0_f64.tanh()).abs() < 1e-6);

    // Token / đại lượng siêu nhỏ < 1e-5 vẫn tính chính xác không bị kẹp sàn cứng 1e-5
    let micro_score = sat_unbounded(1e-8, 1e-8);
    assert!((micro_score - 1.0_f64.tanh()).abs() < 1e-6);
}

#[test]
fn test_sat_proximity_benchmarks_and_inf_guards() {
    let max_dist = 1.0;
    // dist = 0.0 -> closeness = 1.0 -> tanh(2.0) ~ 0.9640 (Tier A)
    let at_support = sat_proximity(0.0, max_dist);
    assert!((at_support - 2.0_f64.tanh()).abs() < 1e-6);

    // dist = 0.5 -> closeness = 0.5 -> tanh(1.0) ~ 0.7616 (Tier B)
    let halfway = sat_proximity(0.5, max_dist);
    assert!((halfway - 1.0_f64.tanh()).abs() < 1e-6);

    // dist = 1.0 -> closeness = 0.0 -> 0.0
    assert_eq!(sat_proximity(1.0, max_dist), 0.0);

    // dist > 1.0 -> clamp 0.0
    assert_eq!(sat_proximity(1.5, max_dist), 0.0);

    // Chặn NaN, ±Inf (đặc biệt -Inf không còn bị trả 0.964!) và max_dist <= 0
    assert_eq!(sat_proximity(f64::NAN, max_dist), 0.0);
    assert_eq!(sat_proximity(f64::INFINITY, max_dist), 0.0);
    assert_eq!(sat_proximity(f64::NEG_INFINITY, max_dist), 0.0);
    assert_eq!(sat_proximity(0.2, 0.0), 0.0);
    assert_eq!(sat_proximity(0.2, -1.0), 0.0);
    assert_eq!(sat_proximity(0.2, f64::INFINITY), 0.0);

    // Đại lượng siêu nhỏ < 1e-5 vẫn tính chính xác
    let micro_half = sat_proximity(0.5e-8, 1.0e-8);
    assert!((micro_half - 1.0_f64.tanh()).abs() < 1e-6);
}

#[test]
fn test_convex_combine_robustness() {
    let scores = [0.80, 0.60, f64::NAN, f64::INFINITY, 0.90];
    let weights = [0.50, 0.50, 0.20, 0.30, f64::INFINITY];
    let res = convex_combine(&scores, &weights);
    // Bỏ qua mọi phần tử NaN / +Inf (cả score lẫn weight): (0.80 * 0.50 + 0.60 * 0.50) / 1.0 = 0.70
    assert!((res - 0.70).abs() < 1e-6);

    // Trọng số siêu nhỏ nhưng dương hợp lệ không bị sàn 1e-9 cắt về 0.0
    let tiny = convex_combine(&[0.80, 0.40], &[1e-12, 1e-12]);
    assert!((tiny - 0.60).abs() < 1e-6);

    // Mảng rỗng hoặc lệch độ dài hoặc toàn trọng số <= 0
    assert_eq!(convex_combine(&[], &[]), 0.0);
    assert_eq!(convex_combine(&[0.5], &[0.5, 0.5]), 0.0);
    assert_eq!(convex_combine(&[0.5], &[0.0]), 0.0);
}
