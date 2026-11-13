use crate::arbiter::types::{Proposal, AuctionStatus};
use crate::types::SignalType;
use crate::config::HeliosConfigV3;

/// 💰 [EV HURDLE GATE: BỘ LỌC CHI PHÍ MA SÁT SÀN NHẬN THỨC KỲ VỌNG TOÁN HỌC] (TODO-AUDIT-NEW-30 / TASK-FORENSIC-03)
/// Thẩm định biên độ lợi nhuận tiềm năng của đề xuất (Proposal) có vượt qua rào cản ma sát sàn 2 chiều:
///   Required_Hurdle = (2.0 * taker_fee_rate + slippage_allowance_pct) * min_ev_hurdle_ratio
///
/// Phân tách 2 luồng (Dual-Track Evaluation):
/// - Track 1 (Explicit TP): Đối với các chiến lược có mục tiêu chốt lời cố định (ClimaxReversal, RangeOscillator):
///   + Kiểm tra tính nhất quán phương hướng: Long đòi hỏi TP > Price, Short đòi hỏi TP < Price.
///   + Kiểm tra biên độ: |TP - Price| / Price >= Required_Hurdle.
/// - Track 2 (Dynamic TP / `suggested_tp == None`): Các chiến lược thả nổi TP để Trailing Stop quản lý
///   (TrendPullback, MomentumIgnition, AbsorptionScout, AnomalyFade) không có trần TP cố định để kẹp EV.
///   Sàn biến động kinh tế (NATR MTF & Micro NATR) và tính hợp lệ của `atr_sl` đã được `Gatekeeper` bảo chứng ở tuyến trước.
#[inline]
pub fn validate_ev_hurdle(
    proposal: &Proposal,
    current_price: f64,
    config: &HeliosConfigV3,
) -> Result<(), (AuctionStatus, String)> {
    if !current_price.is_finite() || current_price <= 1e-9 {
        return Err((
            AuctionStatus::FrictionalHurdleVeto,
            "Invalid current price (non-positive or NaN)".to_string(),
        ));
    }

    // Track 2 (Dynamic TP / suggested_tp == None): Các chiến lược thả nổi TP để Trailing Stop quản lý
    // không có trần chốt lời cố định để kẹp EV. Sàn biến động kinh tế (MTF & Micro NATR) đã được Gatekeeper bảo chứng ở tuyến trước.
    let Some(tp) = proposal.suggested_tp else {
        return Ok(());
    };

    let risk_base = &config.risk_management.risk_base;
    let roundtrip_friction = 2.0 * risk_base.taker_fee_rate + risk_base.slippage_allowance_pct;
    let hurdle_ratio = config.arbiter.min_ev_hurdle_ratio.max(1.0);
    let required_hurdle = roundtrip_friction * hurdle_ratio;

    if !tp.is_finite() || tp <= 1e-9 {
        return Err((
            AuctionStatus::FrictionalHurdleVeto,
            format!("Invalid suggested TP ({:.2}) for scanner {:?}", tp, proposal.scanner_id),
        ));
    }

    // Kiểm tra tính nhất quán phương hướng
    match proposal.signal_type {
        SignalType::Long => {
            if tp <= current_price {
                return Err((
                    AuctionStatus::FrictionalHurdleVeto,
                    format!(
                        "Directional contradiction: Long TP ({:.2}) <= current price ({:.2})",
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
                        "Directional contradiction: Short TP ({:.2}) >= current price ({:.2})",
                        tp, current_price
                    ),
                ));
            }
        }
    }

    let expected_move_pct = (tp - current_price).abs() / current_price;
    if expected_move_pct < required_hurdle {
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
