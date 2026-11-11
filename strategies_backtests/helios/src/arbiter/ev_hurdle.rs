use crate::arbiter::types::{Proposal, AuctionStatus};
use crate::types::SignalType;
use crate::strategy::core_v3::config::HeliosConfigV3;

/// 💰 [EV HURDLE GATE: BỘ LỌC CHI PHÍ MA SÁT SÀN NHẬN THỨC KỲ VỌNG TOÁN HỌC] (TODO-AUDIT-NEW-30 / TODO-ARB-05)
/// Thẩm định biên độ lợi nhuận tiềm năng của đề xuất (Proposal) có vượt qua rào cản ma sát sàn 2 chiều:
///   Required_Hurdle = (2.0 * taker_fee_rate + slippage_allowance_pct) * min_ev_hurdle_ratio
///
/// Phân tách 2 luồng (Dual-Track Evaluation):
/// - Track 1 (Explicit TP): Đối với các chiến lược có mục tiêu chốt lời rõ ràng (ClimaxReversal, RangeOscillator):
///   + Kiểm tra tính nhất quán phương hướng: Long đòi hỏi TP > Price, Short đòi hỏi TP < Price.
///   + Kiểm tra biên độ: |TP - Price| / Price >= Required_Hurdle.
/// - Track 2 (Dynamic Trend): Đối với các chiến lược gồng lãi theo xu hướng mở rộng (TrendPullback, MomentumIgnition, AbsorptionScout):
///   + Kiểm tra dư địa biến động vi mô: ATR_micro / Price >= Required_Hurdle.
#[inline]
pub fn validate_ev_hurdle(
    proposal: &Proposal,
    current_price: f64,
    current_atr_sl: f64,
    config: &HeliosConfigV3,
) -> Result<(), (AuctionStatus, String)> {
    if !current_price.is_finite() || current_price <= 1e-9 {
        return Err((
            AuctionStatus::FrictionalHurdleVeto,
            "Invalid current price (non-positive or NaN)".to_string(),
        ));
    }

    let risk_base = &config.risk_management.risk_base;
    let roundtrip_friction = 2.0 * risk_base.taker_fee_rate + risk_base.slippage_allowance_pct;
    let hurdle_ratio = config.arbiter.min_ev_hurdle_ratio.max(1.0);
    let required_hurdle = roundtrip_friction * hurdle_ratio;

    if let Some(tp) = proposal.suggested_tp {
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
    } else {
        // Track 2: Dynamic Trend (Không có explicit TP, đánh giá qua micro-volatility expansion room)
        if !current_atr_sl.is_finite() || current_atr_sl <= 0.0 {
            return Err((
                AuctionStatus::FrictionalHurdleVeto,
                "Invalid micro ATR (non-positive or NaN)".to_string(),
            ));
        }

        let micro_vol_pct = current_atr_sl / current_price;
        if micro_vol_pct < required_hurdle {
            return Err((
                AuctionStatus::FrictionalHurdleVeto,
                format!(
                    "Micro volatility room {:.3}% < required hurdle {:.3}% ({:.1}x friction {:.3}%)",
                    micro_vol_pct * 100.0,
                    required_hurdle * 100.0,
                    hurdle_ratio,
                    roundtrip_friction * 100.0
                ),
            ));
        }
    }

    Ok(())
}
