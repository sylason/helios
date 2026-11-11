use crate::types::ScannerId;
use crate::strategy::core_v3::config::HeliosConfigV3;

/// [LEVEL 4: PURE CONFIDENCE (FLAW-RISK.11 Refactor)]
/// Sau khi Cầu Dao Gatekeeper (Tầng 1) đã thẩm định thị trường an toàn (Tradable Regime),
/// điểm tự tin phản ánh 100% độ hoàn hảo của mẫu hình (Pattern Quality) từ chính Scanner.
/// Loại bỏ hình phạt mềm (quadratic chaos penalty) cũ để tránh tình trạng "phạt 2 lần"
/// và ngăn chặn các setup kém chất lượng lọt qua cửa khi bão bùng phát.
/// 
/// - An toàn tuyệt đối với NaN: Trả về 0.0 nếu raw_score là NaN hoặc <= 0.0.
#[inline]
pub fn compute_confidence(raw_score: f64, _chaos_index: f64, _max_chaos_penalty: f64) -> f64 {
    if raw_score.is_nan() || raw_score <= 0.0 {
        0.0
    } else {
        raw_score.clamp(0.0, 1.0)
    }
}

/// 🎯 [TODO-AUDIT-H-03] Chuẩn Hóa Điểm Tự Tin Đấu Thầu (Dual-Pillar Harmonized Confidence)
/// Trụ 1: Điểm chất lượng tuyệt đối (Absolute Pattern Quality) = raw_score.clamp(0.0, 1.0)
/// Trụ 2: Điểm chất lượng thặng dư (Excess Quality Ratio) = (raw_score - S_min) / (1.0 - S_min)
/// C_final = 0.5 * raw_score + 0.5 * excess_ratio
/// - Miễn nhiễm hoàn toàn với NaN, chia cho 0, hoặc raw_score < min_activation.
#[inline]
pub fn compute_calibrated_confidence(raw_score: f64, min_activation: f64) -> f64 {
    if raw_score.is_nan() || min_activation.is_nan() || raw_score <= 0.0 {
        return 0.0;
    }
    let clamped_score = raw_score.clamp(0.0, 1.0);
    let s_min = min_activation.clamp(0.0, 0.99);

    let excess_ratio = if clamped_score <= s_min {
        0.0
    } else {
        ((clamped_score - s_min) / (1.0 - s_min)).clamp(0.0, 1.0)
    };

    0.5 * clamped_score + 0.5 * excess_ratio
}

/// Đọc ngưỡng kích hoạt tối thiểu (S_min) của scanner từ cấu hình chiến lược
#[inline]
pub fn get_scanner_min_activation(id: ScannerId, config: &HeliosConfigV3) -> f64 {
    match id {
        ScannerId::TrendPullback => config.tactical_sniper.pullback.min_activation_score,
        ScannerId::MomentumIgnition => config.tactical_sniper.momentum.min_activation_score,
        ScannerId::RangeOscillator => config.tactical_sniper.range.min_activation_score,
        ScannerId::ClimaxReversal => config.tactical_sniper.reversal.min_activation_score,
        ScannerId::AnomalyFade => config.tactical_sniper.anomaly.min_activation_score,
        ScannerId::AbsorptionScout => config.tactical_sniper.absorption.min_activation_score,
    }
}
