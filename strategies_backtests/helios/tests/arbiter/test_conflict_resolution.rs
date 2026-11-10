// strategies_backtests/helios/tests/arbiter/test_conflict_resolution.rs
#![allow(unused_imports, dead_code)]

use helios::strategy::core_v3::arbiter::{HeliosArbiter, Proposal, SignalType, ScannerId};


#[test]
fn test_zero_guard_prevents_false_signals() {
    // Scanner không có tín hiệu (raw_score <= 0.0) -> confidence = 0.0
    assert_eq!(HeliosArbiter::compute_confidence(0.0, 0.2, 0.50), 0.0);
    assert_eq!(HeliosArbiter::compute_confidence(-0.5, 0.2, 0.50), 0.0);
}

#[test]
fn test_nan_safety_in_confidence() {
    assert_eq!(HeliosArbiter::compute_confidence(f64::NAN, 0.2, 0.50), 0.0);
    assert_eq!(HeliosArbiter::compute_confidence(f64::NAN, f64::NAN, f64::NAN), 0.0);
}

#[test]
fn test_pure_confidence_score() {
    // Dưới mô hình Pure Confidence (FLAW-RISK.11), điểm tự tin phản ánh 100% Pattern Quality
    let conf_calm = HeliosArbiter::compute_confidence(0.80, 0.0, 0.50);
    assert_eq!(conf_calm, 0.80);

    let conf_choppy = HeliosArbiter::compute_confidence(0.80, 0.50, 0.50);
    assert_eq!(conf_choppy, 0.80);

    let conf_storm = HeliosArbiter::compute_confidence(0.80, 1.0, 0.50);
    assert_eq!(conf_storm, 0.80);

    // Kẹp trần 1.0
    let conf_over = HeliosArbiter::compute_confidence(1.20, 0.20, 0.50);
    assert_eq!(conf_over, 1.0);
}

#[test]
fn test_calibrated_confidence_dual_pillar_math() {
    // 1. Kiểm tra an toàn NaN và giá trị <= 0.0
    assert_eq!(HeliosArbiter::compute_calibrated_confidence(0.0, 0.40), 0.0);
    assert_eq!(HeliosArbiter::compute_calibrated_confidence(-0.5, 0.40), 0.0);
    assert_eq!(HeliosArbiter::compute_calibrated_confidence(f64::NAN, 0.40), 0.0);
    assert_eq!(HeliosArbiter::compute_calibrated_confidence(0.80, f64::NAN), 0.0);

    // 2. Điểm raw_score nằm dưới hoặc bằng ngưỡng sàn min_activation
    let conf_at_floor = HeliosArbiter::compute_calibrated_confidence(0.50, 0.50);
    assert!((conf_at_floor - 0.25).abs() < 1e-6);

    let conf_sub_floor = HeliosArbiter::compute_calibrated_confidence(0.60, 0.70);
    assert!((conf_sub_floor - 0.30).abs() < 1e-6);

    // 3. Absorption (S_min = 0.70) đạt raw = 0.85
    let conf_abs = HeliosArbiter::compute_calibrated_confidence(0.85, 0.70);
    assert!((conf_abs - 0.675).abs() < 1e-6);

    // 4. TrendPB (S_min = 0.40) đạt raw = 0.90 (Setup đỉnh cao)
    let conf_tpb = HeliosArbiter::compute_calibrated_confidence(0.90, 0.40);
    assert!((conf_tpb - 0.866667).abs() < 1e-4);
    assert!(conf_tpb > conf_abs, "TrendPB setup đỉnh cao phải thắng thầu Absorption trung bình!");
}

#[test]
fn test_fair_auction_excess_quality_prevents_playbook_monopoly() {
    let margin = 0.05;
    // Đề xuất 1: Absorption đạt raw = 0.75 (ngưỡng sàn 0.70 -> chớm sàn)
    let p_abs = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.75,
        scanner_id: ScannerId::AbsorptionScout,
        suggested_sl: Some(100.0),
        suggested_tp: None,
    };
    let c_abs = HeliosArbiter::compute_calibrated_confidence(p_abs.raw_score, 0.70);

    // Đề xuất 2: TrendPullback đạt raw = 0.75 (ngưỡng sàn 0.40 -> vượt xa sàn)
    let p_tpb = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.75,
        scanner_id: ScannerId::TrendPullback,
        suggested_sl: Some(98.0),
        suggested_tp: None,
    };
    let c_tpb = HeliosArbiter::compute_calibrated_confidence(p_tpb.raw_score, 0.40);

    // Dưới Dual-Pillar Harmonized Confidence, TrendPB vượt trội (0.6667 so với 0.4583)
    assert!(c_tpb > c_abs + margin, "TrendPB chất lượng thặng dư cao phải chiến thắng Absorption vừa chớm sàn!");

    let proposals = vec![(p_abs, c_abs), (p_tpb.clone(), c_tpb)];
    let winner = HeliosArbiter::resolve_conflicts(proposals, margin);
    assert!(winner.is_some());
    let (winning_prop, winning_conf) = winner.unwrap();
    assert_eq!(winning_prop.scanner_id, ScannerId::TrendPullback);
    assert!((winning_conf - c_tpb).abs() < 1e-6);
}

#[test]
fn test_conflict_resolution_higher_confidence_wins() {
    let margin = 0.15;
    // Đề xuất 1: TrendPB Long, confidence 0.85, SL xa ($2450)
    let p1 = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.85,
        scanner_id: ScannerId::TrendPullback,
        suggested_sl: Some(2450.0),
        suggested_tp: None,
    };
    // Đề xuất 2: Absorption Long, confidence 0.50, SL hẹp ($2480)
    let p2 = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.50,
        scanner_id: ScannerId::AbsorptionScout,
        suggested_sl: Some(2480.0),
        suggested_tp: None,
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
        suggested_sl: Some(2450.0),
        suggested_tp: None,
    };
    let p2 = Proposal {
        signal_type: SignalType::Long,
        raw_score: 0.88,
        scanner_id: ScannerId::AbsorptionScout,
        suggested_sl: Some(2480.0),
        suggested_tp: None,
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
        suggested_sl: Some(2450.0),
        suggested_tp: None,
    };
    let p_short = Proposal {
        signal_type: SignalType::Short,
        raw_score: 0.72,
        scanner_id: ScannerId::ClimaxReversal,
        suggested_sl: Some(2550.0),
        suggested_tp: None,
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
        suggested_sl: Some(2450.0),
        suggested_tp: None,
    };
    let p_short = Proposal {
        signal_type: SignalType::Short,
        raw_score: 0.60,
        scanner_id: ScannerId::ClimaxReversal,
        suggested_sl: Some(2550.0),
        suggested_tp: None,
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
        suggested_sl: Some(2450.0),
        suggested_tp: None,
    };
    let p_short = Proposal {
        signal_type: SignalType::Short,
        raw_score: 0.60,
        scanner_id: ScannerId::ClimaxReversal,
        suggested_sl: Some(2550.0),
        suggested_tp: None,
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
