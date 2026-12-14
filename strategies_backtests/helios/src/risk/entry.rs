use ferro_trade::broker::policies::RiskPolicy;
use ferro_trade::strategy::TickContext;
use tracing::{debug, warn};

use crate::arbiter::{ArbiterDecision, SignalType};
use crate::config::HeliosConfigV3;
use crate::risk::liquidation::validate_structural_sl;
use crate::risk::sizing::calculate_position_size_with_atr;
use crate::risk::types::{
    EntryPlan, EntryPreparationResult, EntryRejectReason, SizingResult, SlValidationResult,
};

/// 🛡️ Chuẩn bị kế hoạch vào lệnh hoàn chỉnh:
/// 1. Nhận trực tiếp `decision.final_sl` đã được `InitialSlResolver` thẩm định ở `Arbiter` (0 tính lại, 0 cắt cụt).
/// 2. Kiểm tra Fail-Closed cho `initial_sl` (hướng vị thế + khoảng cách thanh lý sàn) và `decision.final_tp` (`TP-A`).
/// 3. Định cỡ vị thế thuần Equity Risk-Parity qua `sizing::calculate_position_size` (không upsize `min_order_usd`).
/// 4. Đóng gói `EntryPlan` với `RiskPolicy::FixedPrice { sl_price: Some(initial_sl), tp_price: decision.final_tp }`.
pub fn prepare_entry_order(
    config: &HeliosConfigV3,
    decision: &ArbiterDecision,
    tick: &TickContext,
    debug_mode: bool,
) -> EntryPreparationResult {
    let Some(signal) = decision.final_signal else {
        return EntryPreparationResult::Rejected(EntryRejectReason::InvalidInputs);
    };
    let is_long = signal == SignalType::Long;

    let Some(price) = tick.closes().get(tick.i).copied() else {
        return EntryPreparationResult::Rejected(EntryRejectReason::InvalidInputs);
    };
    if !price.is_finite() || price <= 0.0 {
        return EntryPreparationResult::Rejected(EntryRejectReason::InvalidInputs);
    }

    let risk_base = &config.risk_management.risk_base;
    // Fail-Closed [H-V2-05]: Từ chối sạch nếu thông số đòn bẩy hoặc cấu hình vốn không hợp lệ.
    if !risk_base.leverage.is_finite()
        || risk_base.leverage < 1.0
        || !risk_base.max_margin_pct.is_finite()
        || risk_base.max_margin_pct <= 0.0
        || risk_base.max_margin_pct >= 1.0
        || !risk_base.risk_per_trade_pct.is_finite()
        || risk_base.risk_per_trade_pct <= 0.0
        || risk_base.risk_per_trade_pct >= 1.0
    {
        return EntryPreparationResult::Rejected(EntryRejectReason::InvalidInputs);
    }
    let leverage = risk_base.leverage;

    // Nhận trực tiếp `decision.final_sl` từ Arbiter (InitialSlResolver); không tính lại hay clamp.
    let Some(initial_sl) = decision.final_sl else {
        return EntryPreparationResult::Rejected(EntryRejectReason::InvalidInputs);
    };
    if validate_structural_sl(is_long, price, initial_sl, risk_base) != SlValidationResult::Acceptable
    {
        return EntryPreparationResult::Rejected(EntryRejectReason::InvalidInputs);
    }

    // TP-A: Kiểm tra Fail-Closed cho `decision.final_tp` trước khi đóng gói RiskPolicy.
    if let Some(tp) = decision.final_tp {
        let valid_dir = if is_long { tp > price } else { tp < price };
        if !tp.is_finite() || tp <= 0.0 || !valid_dir {
            return EntryPreparationResult::Rejected(EntryRejectReason::InvalidInputs);
        }
    }

    let (size_fraction, target_notional, was_capped_by_margin) =
        match calculate_position_size_with_atr(tick.equity, price, initial_sl, decision.final_atr_ref, risk_base) {
            SizingResult::Sized {
                size_fraction,
                target_notional,
                was_capped_by_margin,
            } => (size_fraction, target_notional, was_capped_by_margin),
            SizingResult::Rejected(reason) => {
                if debug_mode {
                    match reason {
                        EntryRejectReason::BelowMinNotional {
                            target_notional,
                            min_order_usd,
                        } => {
                            warn!(
                                "🛑 [BELOW MIN NOTIONAL VETO] Bar: {} | Equity: {:.2} | Target: ${:.2} < Min: ${:.2} | Signal: {:?}",
                                tick.i, tick.equity, target_notional, min_order_usd, signal
                            );
                        }
                        EntryRejectReason::InvalidInputs => {
                            warn!(
                                "🛑 [CAPITAL STARVATION VETO] Bar: {} | Equity: {:.2} | Lev: {:.1}x | Signal: {:?} -> InvalidInputs (Order Aborted)",
                                tick.i, tick.equity, leverage, signal
                            );
                        }
                    }
                }
                return EntryPreparationResult::Rejected(reason);
            }
        };

    if debug_mode && was_capped_by_margin {
        debug!(
            "🛡️ [MARGIN FUSE CAP] Bar: {} | SL_dist={:.3}% | Notional capped at ${:.2} (max_margin_pct={:.1}%, lev={:.1}x)",
            tick.i,
            ((price - initial_sl).abs() / price) * 100.0,
            target_notional,
            risk_base.max_margin_pct * 100.0,
            leverage
        );
    }

    let tag = decision.winning_scanner.map(|s| s.as_str().to_string());
    // TP-A: Scanner thả nổi (`MomentumIgnition`, `TrendPB`, `Absorption`) giữ `None`;
    // Scanner mục tiêu tĩnh (`RangeOsc`, `ClimaxReversal`) truyền trung thực `Some(tp)`.
    let policy = RiskPolicy::FixedPrice {
        sl_price: Some(initial_sl),
        tp_price: decision.final_tp,
    };

    EntryPreparationResult::Approved(EntryPlan {
        signal,
        is_long,
        entry_price: price,
        initial_sl,
        size_fraction,
        leverage,
        was_sl_widened_to_floor: false,
        policy,
        tag,
    })
}
