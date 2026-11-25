use ferro_trade::broker::policies::RiskPolicy;
use ferro_trade::strategy::TickContext;
use tracing::warn;

use crate::arbiter::{ArbiterDecision, SignalType};
use crate::config::HeliosConfigV3;
use crate::risk::clamp::{clamp_sl_price, get_initial_sl};
use crate::risk::sizing::calculate_dynamic_size;
use crate::risk::types::EntryPlan;
use crate::sensors::HeliosSensors;

/// 🛡️ Chuẩn bị kế hoạch vào lệnh hoàn chỉnh:
/// 1. Lấy giá khớp & SL thô (hoặc fallback từ ATR).
/// 2. Kiểm tra hình học hướng vị thế + kẹp an toàn thanh lý sàn.
/// 3. Định cỡ vị thế `$Risk Parity` có tính đủ ma sát giao dịch.
/// 4. Đóng gói `EntryPlan` hoặc từ chối sạch sẽ (`None`).
pub fn prepare_entry_order(
    config: &HeliosConfigV3,
    decision: &ArbiterDecision,
    tick: &TickContext,
    sensors: &HeliosSensors,
    debug_mode: bool,
) -> Option<EntryPlan> {
    let signal = decision.final_signal?;
    let is_long = signal == SignalType::Long;
    let price = tick.closes().get(tick.i).copied()?;
    if !price.is_finite() || price <= 0.0 {
        return None;
    }

    let risk_base = &config.risk_management.risk_base;
    let leverage = if risk_base.leverage.is_finite() && risk_base.leverage > 1.0 {
        risk_base.leverage
    } else {
        1.0
    };

    let raw_sl = match decision.final_sl {
        Some(sl) => sl,
        None => get_initial_sl(
            tick,
            sensors,
            is_long,
            config.risk_management.stop_management.base_sl_atr,
            risk_base,
        )?,
    };

    if !raw_sl.is_finite() || raw_sl <= 0.0 {
        return None;
    }
    if (is_long && raw_sl >= price) || (!is_long && raw_sl <= price) {
        return None;
    }

    let initial_sl = clamp_sl_price(price, raw_sl, is_long, risk_base)?;
    let was_sl_clamped_to_liq = ((raw_sl - initial_sl).abs() / price) > 1e-6;

    let size_fraction = calculate_dynamic_size(tick.equity, price, initial_sl, risk_base);
    if size_fraction <= 0.0 || !size_fraction.is_finite() {
        if debug_mode {
            warn!(
                "🛑 [CAPITAL STARVATION VETO] Bar: {} | Equity: {:.2} | Lev: {:.1}x | Signal: {:?} -> Size <= 0.0 (Order Aborted)",
                tick.i, tick.equity, leverage, signal
            );
        }
        return None;
    }

    let sanitized_tp = decision.final_tp.filter(|&tp| {
        tp.is_finite() && tp > 0.0 && ((is_long && tp > price) || (!is_long && tp < price))
    });
    let tag = decision.winning_scanner.map(|s| s.as_str().to_string());
    let policy = RiskPolicy::FixedPrice {
        sl_price: Some(initial_sl),
        tp_price: sanitized_tp,
    };

    Some(EntryPlan {
        signal,
        is_long,
        entry_price: price,
        initial_sl,
        size_fraction,
        leverage,
        was_sl_clamped_to_liq,
        policy,
        tag,
    })
}
