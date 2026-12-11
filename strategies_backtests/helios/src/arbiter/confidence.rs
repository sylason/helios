use crate::types::ScannerId;
use crate::config::HeliosConfigV3;

/// 🎯 [TASK-FORENSIC-08] Chuẩn Hóa Điểm Tự Tin Đấu Thầu Trực Tiếp (Direct Calibrated Confidence)
/// - Nếu `raw_score` đạt từ ngưỡng sàn `min_activation` trở lên -> giữ nguyên `raw_score.clamp(0.0, 1.0)`
///   (triệt tiêu lỗi chặt cụt 50% điểm tự tin ngay tại ngưỡng kích hoạt).
/// - Nếu `raw_score < min_activation`, không hữu hạn (`NaN`/`±Inf`), hoặc `<= 0.0` -> trả về `0.0`.
#[inline]
pub fn compute_calibrated_confidence(raw_score: f64, min_activation: f64) -> f64 {
    if !raw_score.is_finite() || !min_activation.is_finite() || raw_score <= 0.0 {
        return 0.0;
    }
    let clamped_score = raw_score.clamp(0.0, 1.0);
    let s_min = min_activation.clamp(0.0, 0.99);

    if clamped_score < s_min {
        0.0
    } else {
        clamped_score
    }
}

/// Đọc ngưỡng kích hoạt tối thiểu (S_min) của scanner từ cấu hình chiến lược
#[inline]
pub fn get_scanner_min_activation(id: ScannerId, config: &HeliosConfigV3) -> f64 {
    match id {
        ScannerId::TrendPullback => config.tactical_sniper.pullback.min_activation_score,
        ScannerId::MomentumIgnition => config.tactical_sniper.momentum.min_activation_score,
        ScannerId::RangeOscillator => config.tactical_sniper.range.min_activation_score,
        ScannerId::ClimaxReversal => config.tactical_sniper.reversal.min_activation_score,
        ScannerId::AbsorptionScout => config.tactical_sniper.absorption.min_activation_score,
    }
}
