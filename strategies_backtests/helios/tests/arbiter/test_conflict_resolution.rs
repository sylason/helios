// strategies_backtests/helios/tests/arbiter/test_conflict_resolution.rs
#![allow(unused_imports, dead_code)]

use helios::arbiter::{HeliosArbiter, Proposal, SignalType, ScannerId};


#[test]
fn test_zero_guard_prevents_false_signals() {
    // Scanner không có tín hiệu (raw_score <= 0.0) -> confidence = 0.0
    assert_eq!(HeliosArbiter::compute_calibrated_confidence(0.0, 0.05), 0.0);
    assert_eq!(HeliosArbiter::compute_calibrated_confidence(-0.5, 0.05), 0.0);
}

#[test]
fn test_nan_safety_in_confidence() {
    assert_eq!(HeliosArbiter::compute_calibrated_confidence(f64::NAN, 0.05), 0.0);
    assert_eq!(HeliosArbiter::compute_calibrated_confidence(f64::NAN, f64::NAN), 0.0);
}

#[test]
fn test_pure_confidence_score() {
    // Dưới mô hình Pure Confidence (FLAW-RISK.11), điểm tự tin phản ánh 100% Pattern Quality khi đạt >= min_activation
    let conf_zero_floor = HeliosArbiter::compute_calibrated_confidence(0.80, 0.0);
    assert_eq!(conf_zero_floor, 0.80);

    let conf_low_floor = HeliosArbiter::compute_calibrated_confidence(0.80, 0.05);
    assert_eq!(conf_low_floor, 0.80);

    let conf_exact_floor = HeliosArbiter::compute_calibrated_confidence(0.80, 0.80);
    assert_eq!(conf_exact_floor, 0.80);

    // Kẹp trần 1.0
    let conf_over = HeliosArbiter::compute_calibrated_confidence(1.20, 0.05);
    assert_eq!(conf_over, 1.0);
}

#[test]
fn test_calibrated_confidence_direct_threshold_math() {
    // 1. Kiểm tra an toàn NaN và giá trị <= 0.0
    assert_eq!(HeliosArbiter::compute_calibrated_confidence(0.0, 0.40), 0.0);
    assert_eq!(HeliosArbiter::compute_calibrated_confidence(-0.5, 0.40), 0.0);
    assert_eq!(HeliosArbiter::compute_calibrated_confidence(f64::NAN, 0.40), 0.0);
    assert_eq!(HeliosArbiter::compute_calibrated_confidence(0.80, f64::NAN), 0.0);

    // 2. Điểm raw_score nằm dưới ngưỡng sàn min_activation -> 0.0; chạm ngưỡng sàn -> giữ nguyên không chặt đôi 50%!
    let conf_sub_floor = HeliosArbiter::compute_calibrated_confidence(0.39, 0.40);
    assert_eq!(conf_sub_floor, 0.0);

    let conf_at_floor = HeliosArbiter::compute_calibrated_confidence(0.50, 0.50);
    assert!((conf_at_floor - 0.50).abs() < 1e-6, "Điểm chạm ngưỡng sàn phải được bảo toàn 0.50, không bị chặt đôi xuống 0.25!");

    // 3. Bảo toàn thang điểm thực tế khi vượt ngưỡng
    let conf_abs = HeliosArbiter::compute_calibrated_confidence(0.85, 0.05);
    assert!((conf_abs - 0.85).abs() < 1e-6);

    let conf_tpb = HeliosArbiter::compute_calibrated_confidence(0.90, 0.05);
    assert!((conf_tpb - 0.90).abs() < 1e-6);
    assert!(conf_tpb > conf_abs);
}

#[test]
fn test_breakout_vs_fakeout_duel_in_range_bound() {
    let margin = 0.15;

    // Kịch bản 1: MomentumIgnition (Long Breakout, conf = 0.72) đụng AbsorptionScout (Short Fakeout, conf = 0.68)
    // Chênh lệch |0.72 - 0.68| = 0.04 <= 0.15 -> Giằng co vùng xám -> Flat (None)
    let p_breakout = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.72,
        scanner_id: ScannerId::MomentumIgnition,
        sl_anchor: Some(98.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };
    let p_fakeout_close = Proposal {
        signal_type: SignalType::Short,
        raw_score: 0.68,
        scanner_id: ScannerId::AbsorptionScout,
        sl_anchor: Some(102.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };
    let c_bo = HeliosArbiter::compute_calibrated_confidence(p_breakout.raw_score, 0.05);
    let c_fo = HeliosArbiter::compute_calibrated_confidence(p_fakeout_close.raw_score, 0.05);
    let tie_res = HeliosArbiter::resolve_conflicts(vec![(p_breakout.clone(), c_bo), (p_fakeout_close, c_fo)], margin);
    assert!(tie_res.is_none(), "Breakout và Fakeout ngang sức (<= 0.15) bắt buộc phải Flat đứng ngoài!");

    // Kịch bản 2: Breakout áp đảo (0.85 vs 0.60, diff = 0.25 > 0.15) -> MomentumIgnition thắng
    let p_breakout_strong = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.85,
        scanner_id: ScannerId::MomentumIgnition,
        sl_anchor: Some(98.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };
    let p_fakeout_weak = Proposal {
        signal_type: SignalType::Short,
        raw_score: 0.60,
        scanner_id: ScannerId::AbsorptionScout,
        sl_anchor: Some(102.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };
    let win_res = HeliosArbiter::resolve_conflicts(
        vec![(p_breakout_strong, 0.85), (p_fakeout_weak, 0.60)],
        margin,
    );
    assert!(win_res.is_some());
    let (winner, conf) = win_res.unwrap();
    assert_eq!(winner.scanner_id, ScannerId::MomentumIgnition);
    assert_eq!(winner.signal_type, SignalType::Long);
    assert!((conf - 0.85).abs() < 1e-6);
}

#[test]
fn test_conflict_resolution_higher_confidence_wins() {
    let margin = 0.15;
    // Đề xuất 1: TrendPB Long, confidence 0.85, SL xa ($2450)
    let p1 = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.85,
        scanner_id: ScannerId::TrendPullback,
        sl_anchor: Some(2450.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };
    // Đề xuất 2: Absorption Long, confidence 0.50, SL hẹp ($2480)
    let p2 = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.50,
        scanner_id: ScannerId::AbsorptionScout,
        sl_anchor: Some(2480.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };

    // Theo nguyên tắc Confidence-First: p1 (0.85) phải thắng p2 (0.50) dù SL của p1 xa hơn!
    let winner = HeliosArbiter::resolve_conflicts(vec![(p1, 0.85), (p2, 0.50)], margin);
    assert!(winner.is_some());
    let (winning_prop, winning_conf) = winner.unwrap();
    assert_eq!(winning_prop.scanner_id, ScannerId::TrendPullback);
    assert_eq!(winning_conf, 0.85);
}

#[test]
fn test_conflict_resolution_tie_breaker_uses_raw_score() {
    let margin = 0.15;
    let p1 = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.82,
        scanner_id: ScannerId::TrendPullback,
        sl_anchor: Some(2450.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };
    let p2 = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.88,
        scanner_id: ScannerId::AbsorptionScout,
        sl_anchor: Some(2480.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };

    // Cả 2 cùng có confidence = 0.80 sau khi trừ penalty, nhưng p2 có raw_score cao hơn (0.88 > 0.82)
    let winner = HeliosArbiter::resolve_conflicts(vec![(p1, 0.80), (p2, 0.80)], margin);
    assert!(winner.is_some());
    let (winning_prop, _) = winner.unwrap();
    assert_eq!(winning_prop.scanner_id, ScannerId::AbsorptionScout);
}

#[test]
fn test_conflict_resolution_opposite_signals_flat() {
    let margin = 0.15;
    let p_long = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.70,
        scanner_id: ScannerId::TrendPullback,
        sl_anchor: Some(2450.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };
    let p_short = Proposal {
        signal_type: SignalType::Short,
        raw_score: 0.72,
        scanner_id: ScannerId::ClimaxReversal,
        sl_anchor: Some(2550.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };

    // Xung đột giằng co (0.72 - 0.70 = 0.02 <= 0.15) -> Triệt tiêu (Flat)
    let winner = HeliosArbiter::resolve_conflicts(vec![(p_long, 0.70), (p_short, 0.72)], margin);
    assert!(winner.is_none(), "Xung đột căng thẳng không vượt trội phải hủy lệnh để bảo toàn vốn!");
}

#[test]
fn test_conflict_resolution_opposite_signals_decisive_win() {
    let margin = 0.15;
    let p_long = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.85,
        scanner_id: ScannerId::TrendPullback,
        sl_anchor: Some(2450.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };
    let p_short = Proposal {
        signal_type: SignalType::Short,
        raw_score: 0.60,
        scanner_id: ScannerId::ClimaxReversal,
        sl_anchor: Some(2550.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };

    // Long vượt trội Short (0.85 - 0.60 = 0.25 > 0.15) -> Long chiến thắng
    let winner = HeliosArbiter::resolve_conflicts(vec![(p_long, 0.85), (p_short, 0.60)], margin);
    assert!(winner.is_some());
    let (winning_prop, winning_conf) = winner.unwrap();
    assert_eq!(winning_prop.signal_type, SignalType::Long);
    assert_eq!(winning_conf, 0.85);
}

#[test]
fn test_two_stage_auction_commutativity() {
    let margin = 0.15;
    let p_long = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.90,
        scanner_id: ScannerId::TrendPullback,
        sl_anchor: Some(2450.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };
    let p_short = Proposal {
        signal_type: SignalType::Short,
        raw_score: 0.60,
        scanner_id: ScannerId::ClimaxReversal,
        sl_anchor: Some(2550.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };

    // Thứ tự 1: [Long, Short]
    let w1 = HeliosArbiter::resolve_conflicts(vec![(p_long.clone(), 0.90), (p_short.clone(), 0.60)], margin);
    // Thứ tự 2: [Short, Long]
    let w2 = HeliosArbiter::resolve_conflicts(vec![(p_short, 0.60), (p_long, 0.90)], margin);

    assert!(w1.is_some());
    assert!(w2.is_some());
    assert_eq!(w1.as_ref().unwrap().0.scanner_id, w2.as_ref().unwrap().0.scanner_id);
    assert_eq!(w1.unwrap().0.scanner_id, ScannerId::TrendPullback);
}

#[test]
fn test_conflict_4c1_inf_confidence_nan_proposal_margin_sanitize_and_exact_tie_commutativity() {
    // 1. +Inf / -Inf ở confidence.rs PHẢI trả 0.0 (không được clamp thành 1.0!)
    assert_eq!(HeliosArbiter::compute_calibrated_confidence(f64::INFINITY, 0.2), 0.0);
    assert_eq!(HeliosArbiter::compute_calibrated_confidence(f64::NEG_INFINITY, 0.2), 0.0);
    assert_eq!(HeliosArbiter::compute_calibrated_confidence(0.8, f64::INFINITY), 0.0);

    // 2. Proposal NaN ở đầu danh sách KHÔNG được hất cẳng proposal hợp lệ phía sau
    let p_nan = Proposal {
        signal_type: SignalType::Long,
        raw_score: f64::NAN,
        scanner_id: ScannerId::TrendPullback,
        sl_anchor: Some(1990.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };
    let p_ok = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.80,
        scanner_id: ScannerId::MomentumIgnition,
        sl_anchor: Some(1990.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };
    let w_nan = HeliosArbiter::resolve_conflicts(vec![(p_nan, f64::NAN), (p_ok.clone(), 0.80)], 0.15);
    assert_eq!(w_nan.expect("Proposal hợp lệ phải thắng sau khi bỏ qua NaN").0.scanner_id, ScannerId::MomentumIgnition);

    // 3. conflict_margin âm hoặc NaN phải sanitize về 0.15 (không thiên vị Long khi hòa!)
    let p_short_tie = Proposal {
        signal_type: SignalType::Short,
        raw_score: 0.80,
        scanner_id: ScannerId::RangeOscillator,
        sl_anchor: Some(2010.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };
    assert!(
        HeliosArbiter::resolve_conflicts(vec![(p_ok.clone(), 0.80), (p_short_tie.clone(), 0.80)], -0.5).is_none(),
        "conflict_margin âm phải sanitize về 0.15 -> hòa phải trả Flat (None), không thiên vị Long!"
    );
    assert!(
        HeliosArbiter::resolve_conflicts(vec![(p_ok.clone(), 0.90), (p_short_tie, 0.50)], f64::NAN).is_some(),
        "conflict_margin = NaN phải fallback về 0.15 -> 0.90 vs 0.50 (diff 0.40 > 0.15) phải có người thắng!"
    );

    // 4. Giao hoán tuyệt đối (Commutative) khi 2 scanner cùng chiều hòa cả conf lẫn raw_score
    let p_a = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.80,
        scanner_id: ScannerId::TrendPullback,
        sl_anchor: Some(1990.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };
    let p_b = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.80,
        scanner_id: ScannerId::MomentumIgnition,
        sl_anchor: Some(1990.0),
        atr_ref: None,
        suggested_tp: None,
        min_rr_ratio: None,
    };
    let ab = HeliosArbiter::resolve_conflicts(vec![(p_a.clone(), 0.80), (p_b.clone(), 0.80)], 0.15).unwrap();
    let ba = HeliosArbiter::resolve_conflicts(vec![(p_b, 0.80), (p_a, 0.80)], 0.15).unwrap();
    assert_eq!(ab.0.scanner_id, ba.0.scanner_id, "Đảo thứ tự [A, B] và [B, A] khi hòa điểm tuyệt đối phải ra cùng 1 winner!");
}
