use crate::arbiter::types::Proposal;
use crate::types::SignalType;

/// ⚔️ TWO-STAGE AUCTION: Giải quyết xung đột tín hiệu O(N), Commutative, Confidence-First
/// Tầng 1: Đấu thầu nội bộ từng chiều (Intra-Side Auction: tìm Long mạnh nhất và Short mạnh nhất)
/// Tầng 2: Phân xử đối đầu liên chiều (Inter-Side Face-Off: Long vs Short)
pub fn resolve_conflicts(approved_proposals: Vec<(Proposal, f64)>, conflict_margin: f64) -> Option<(Proposal, f64)> {
    let mut best_long: Option<(Proposal, f64)> = None;
    let mut best_short: Option<(Proposal, f64)> = None;

    // TẦNG 1: ĐẤU THẦU NỘI BỘ TỪNG CHIỀU (INTRA-SIDE AUCTION)
    for (proposal, conf) in approved_proposals {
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
                } else if (conf - *current_conf).abs() <= 1e-6 && proposal.raw_score > current_prop.raw_score {
                    // Ưu tiên 2 (Tie-breaking): raw_score cao hơn nếu confidence hòa
                    *target_slot = Some((proposal, conf));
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
            if diff > conflict_margin {
                Some((l_prop, l_conf))
            } else if diff < -conflict_margin {
                Some((s_prop, s_conf))
            } else {
                // Xung đột giằng co không bên nào vượt trội (|diff| <= conflict_margin):
                // Triệt tiêu cả 2 (Flat - Cash is King để bảo vệ tài khoản)
                None
            }
        }
        (None, None) => None,
    }
}
