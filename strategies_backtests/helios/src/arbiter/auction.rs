use crate::arbiter::types::Proposal;
use crate::types::SignalType;

/// ⚔️ TWO-STAGE AUCTION: Giải quyết xung đột tín hiệu O(N), Commutative 100%, Confidence-First
/// - Tầng 1: Đấu thầu nội bộ từng chiều (Intra-Side Auction: tìm Long mạnh nhất và Short mạnh nhất),
///   bỏ qua mọi proposal không hữu hạn và dùng tie-breaker tất định theo `scanner_id` khi hòa tuyệt đối.
/// - Tầng 2: Phân xử đối đầu liên chiều (Inter-Side Face-Off: Long vs Short) với `conflict_margin` đã sanitize.
pub fn resolve_conflicts(
    approved_proposals: impl IntoIterator<Item = (Proposal, f64)>,
    conflict_margin: f64,
) -> Option<(Proposal, f64)> {
    let margin = if conflict_margin.is_finite() && conflict_margin >= 0.0 {
        conflict_margin.min(1.0)
    } else {
        0.15
    };

    let mut best_long: Option<(Proposal, f64)> = None;
    let mut best_short: Option<(Proposal, f64)> = None;

    // TẦNG 1: ĐẤU THẦU NỘI BỘ TỪNG CHIỀU (INTRA-SIDE AUCTION)
    for (proposal, conf) in approved_proposals {
        if !conf.is_finite() || conf <= 0.0 || !proposal.raw_score.is_finite() {
            continue;
        }
        let target_slot = match proposal.signal_type {
            SignalType::Long => &mut best_long,
            SignalType::Short => &mut best_short,
        };

        match target_slot {
            None => {
                *target_slot = Some((proposal, conf));
            }
            Some((current_prop, current_conf)) => {
                // Ưu tiên 1: Confidence cao hơn (vượt sai số 1e-6)
                if conf > *current_conf + 1e-6 {
                    *target_slot = Some((proposal, conf));
                } else if (conf - *current_conf).abs() <= 1e-6 {
                    // Ưu tiên 2: raw_score cao hơn (vượt 1e-12)
                    if proposal.raw_score > current_prop.raw_score + 1e-12 {
                        *target_slot = Some((proposal, conf));
                    } else if (proposal.raw_score - current_prop.raw_score).abs() <= 1e-12
                        && proposal.scanner_id.as_str() < current_prop.scanner_id.as_str()
                    {
                        // Ưu tiên 3 (Tie-breaking tất định): bảo toàn 100% tính giao hoán Commutative
                        *target_slot = Some((proposal, conf));
                    }
                }
            }
        }
    }

    // TẦNG 2: PHÂN XỬ LIÊN CHIỀU (INTER-SIDE FACE-OFF: LONG VS SHORT)
    match (best_long, best_short) {
        (Some(long_candidate), None) => Some(long_candidate),
        (None, Some(short_candidate)) => Some(short_candidate),
        (Some((l_prop, l_conf)), Some((s_prop, s_conf))) => {
            let diff = l_conf - s_conf;
            if diff > margin {
                Some((l_prop, l_conf))
            } else if diff < -margin {
                Some((s_prop, s_conf))
            } else {
                // Xung đột giằng co không bên nào vượt trội (|diff| <= margin):
                // Triệt tiêu cả 2 (Flat - Cash is King để bảo vệ tài khoản)
                None
            }
        }
        (None, None) => None,
    }
}
