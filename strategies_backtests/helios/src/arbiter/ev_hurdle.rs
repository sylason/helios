use crate::arbiter::types::{Proposal, AuctionStatus};
use crate::types::SignalType;
use crate::config::HeliosConfigV3;

/// 💰 [EV HURDLE GATE: BỘ LỌC CHI PHÍ MA SÁT SÀN NHẬN THỨC KỲ VỌNG TOÁN HỌC] (TODO-AUDIT-NEW-30 / TASK-FORENSIC-03)
/// Thẩm định biên độ lợi nhuận tiềm năng của đề xuất có mục tiêu chốt lời tường minh (`suggested_tp = Some(tp)`)
/// có vượt qua rào cản ma sát sàn 2 chiều:
///   Required_Hurdle = effective_friction * min_ev_hurdle_ratio
///
/// - Khi `suggested_tp == Some(tp)`:
///   + Kiểm tra tính nhất quán phương hướng: Long đòi hỏi TP > Price, Short đòi hỏi TP < Price.
///   + Kiểm tra biên độ: |TP - Price| / Price >= Required_Hurdle.
/// - Khi `suggested_tp == None`: `Arbiter` bỏ qua bước gọi `ev_hurdle` trực tiếp (các chiến lược thả nổi TP
///   để Trailing Stop `G1+` quản lý); nhánh `None => Ok(())` dưới đây chỉ là đường thoát an toàn khi gọi trực tiếp.
// TODO(Sprint-4+): Đánh giá lại vai trò chồng chéo giữa min_ev_hurdle_ratio và min_rr_ratio (cũng như TP tĩnh kama_mid của ClimaxReversal) khi mở RangeOsc/ClimaxReversal.
#[inline]
pub fn validate_ev_hurdle(
    proposal: &Proposal,
    current_price: f64,
    config: &HeliosConfigV3,
) -> Result<(), (AuctionStatus, String)> {
    if !current_price.is_finite() || current_price <= 0.0 {
        return Err((
            AuctionStatus::FrictionalHurdleVeto,
            "Invalid current price (non-positive or NaN)".to_string(),
        ));
    }

    // Đường thoát an toàn khi gọi trực tiếp `validate_ev_hurdle` với `suggested_tp == None`.
    let Some(tp) = proposal.suggested_tp else {
        return Ok(());
    };

    let risk_base = &config.risk_management.risk_base;
    let roundtrip_friction = crate::risk::RiskManager::effective_friction(risk_base);
    let raw_ratio = config.arbiter.min_ev_hurdle_ratio;
    let hurdle_ratio = if raw_ratio.is_finite() && raw_ratio > 0.0 {
        raw_ratio.max(1.0)
    } else {
        2.50
    };
    let required_hurdle = roundtrip_friction * hurdle_ratio;

    if !tp.is_finite() || tp <= 0.0 {
        return Err((
            AuctionStatus::FrictionalHurdleVeto,
            format!("Invalid suggested TP ({}) for scanner {:?}", tp, proposal.scanner_id),
        ));
    }

    // Kiểm tra tính nhất quán phương hướng
    match proposal.signal_type {
        SignalType::Long => {
            if tp <= current_price {
                return Err((
                    AuctionStatus::FrictionalHurdleVeto,
                    format!(
                        "Directional contradiction: Long TP ({}) <= current price ({})",
                        tp, current_price
                    ),
                ));
            }
        }
        SignalType::Short => {
            if tp >= current_price {
                return Err((
                    AuctionStatus::FrictionalHurdleVeto,
                    format!(
                        "Directional contradiction: Short TP ({}) >= current price ({})",
                        tp, current_price
                    ),
                ));
            }
        }
    }

    let expected_move_pct = (tp - current_price).abs() / current_price;
    if !expected_move_pct.is_finite() || !required_hurdle.is_finite() || expected_move_pct < required_hurdle {
        return Err((
            AuctionStatus::FrictionalHurdleVeto,
            format!(
                "Explicit TP move {:.3}% < required hurdle {:.3}% ({:.1}x friction {:.3}%)",
                expected_move_pct * 100.0,
                required_hurdle * 100.0,
                hurdle_ratio,
                roundtrip_friction * 100.0
            ),
        ));
    }

    Ok(())
}
